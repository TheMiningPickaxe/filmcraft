//! Panel Group Settings: the panels that share a panel's group, stacking the group into an accordion and back, a stack
//! that shows one panel at a time, and the rows these give the panels' menus.

use craft::behavior::dock::Node;
use craft::keymap::CommandRef;
use craft::ui::menu::PanelRow;
use craft::ui::runtime::commands::{CommandState, CommandStates};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::dock::{Layout, LayoutExt as _, PanelKind};

/// The group of a layout tree that holds `panel`: its panels, and whether it is a stack.
fn find(node: &Node<PanelKind>, panel: PanelKind) -> Option<(Vec<PanelKind>, bool)> {
    match node {
        Node::Tabs { panels, .. } => panels.contains(&panel).then(|| (panels.clone(), false)),
        Node::Stack { entries, .. } => entries.iter().any(|e| e.panel == panel).then(|| (entries.iter().map(|e| e.panel).collect(), true)),
        Node::Split { first, second, .. } => find(first, panel).or_else(|| find(second, panel)),
        Node::Dock { columns, .. } => columns.iter().flat_map(|c| c.groups.iter()).find(|g| g.panels.contains(&panel)).map(|g| (g.panels.clone(), false)),
        _ => None,
    }
}

/// The panels of the group holding `panel`, docked or floating.
pub(crate) fn members(layout: &Layout, panel: PanelKind) -> Vec<PanelKind> {
    if let Some((panels, _)) = layout.root.as_ref().and_then(|root| find(root, panel)) {
        return panels;
    }
    layout
        .floating
        .iter()
        .flat_map(|window| window.column.groups.iter())
        .find(|group| group.panels.contains(&panel))
        .map(|group| group.panels.clone())
        .unwrap_or_default()
}

/// Whether `panel` stands in a stacked group.
pub(crate) fn stacked(layout: &Layout, panel: PanelKind) -> bool {
    layout.root.as_ref().and_then(|root| find(root, panel)).is_some_and(|(_, stacked)| stacked)
}

/// Whether `panel`'s group can be stacked: only the groups of the main window's frames can, not a floating window's.
pub(crate) fn can_stack(layout: &Layout, panel: PanelKind) -> bool {
    fn in_frame(node: &Node<PanelKind>, panel: PanelKind) -> bool {
        match node {
            Node::Split { first, second, .. } => in_frame(first, panel) || in_frame(second, panel),
            Node::Tabs { .. } | Node::Stack { .. } => find(node, panel).is_some(),
            _ => false,
        }
    }
    layout.root.as_ref().is_some_and(|root| in_frame(root, panel))
}

/// Turns `panel`'s tab group into a stack, its shown panel open, or its stack back into tabs.
fn restack(node: &mut Node<PanelKind>, panel: PanelKind, on: bool) -> Result<bool, String> {
    let replacement = match node {
        Node::Split { first, second, .. } => return Ok(restack(first, panel, on)? || restack(second, panel, on)?),
        Node::Tabs { panels, active, .. } if panels.contains(&panel) => {
            if !on {
                return Ok(true);
            }
            let shown = panels.get(*active).copied();
            let entries: Vec<Value> = panels.iter().map(|p| json!({"panel": p, "open": Some(*p) == shown, "height": null})).collect();
            serde_json::from_value(json!({"Stack": {"entries": entries}})).map_err(|error| error.to_string())?
        }
        Node::Stack { entries, .. } if entries.iter().any(|e| e.panel == panel) => {
            if on {
                return Ok(true);
            }
            let shown = entries.iter().position(|e| e.open).unwrap_or(0);
            Node::tabs(entries.iter().map(|e| e.panel).collect(), shown)
        }
        _ => return Ok(false),
    };
    *node = replacement;
    Ok(true)
}

/// The panels a stack shows open.
fn open_panels(node: &Node<PanelKind>, found: &mut Vec<PanelKind>) {
    match node {
        Node::Stack { entries, .. } => found.extend(entries.iter().filter(|e| e.open).map(|e| e.panel)),
        Node::Split { first, second, .. } => {
            open_panels(first, found);
            open_panels(second, found);
        }
        _ => {}
    }
}

/// In each stack holding one of `solo`, closes all sections but one: the one that was not open in `was`, else the first.
fn close_all_but_one(node: &mut Node<PanelKind>, was: &[PanelKind], solo: &[PanelKind]) {
    match node {
        Node::Split { first, second, .. } => {
            close_all_but_one(first, was, solo);
            close_all_but_one(second, was, solo);
        }
        Node::Stack { entries, .. } if entries.iter().any(|e| solo.contains(&e.panel)) => {
            let kept = entries.iter().find(|e| e.open && !was.contains(&e.panel)).or_else(|| entries.iter().find(|e| e.open)).map(|e| e.panel);
            for entry in entries.iter_mut() {
                entry.open &= Some(entry.panel) == kept;
            }
        }
        _ => {}
    }
}

/// Keeps `after`'s solo stacks to one open panel after a change from `before`.
pub(crate) fn keep_solo(before: &Layout, after: &mut Layout, solo: &[PanelKind]) {
    let mut was = Vec::new();
    if let Some(root) = &before.root {
        open_panels(root, &mut was);
    }
    if let Some(root) = &mut after.root {
        close_all_but_one(root, &was, solo);
    }
}

/// Whether `panel`'s stack shows one panel at a time.
pub(crate) fn solo(app: &FilmcraftApp, panel: PanelKind) -> bool {
    stacked(&app.ui.dock, panel) && members(&app.ui.dock, panel).iter().any(|p| app.ui.solo_stacks.contains(p))
}

/// Stacks `panel`'s group, or puts its panels back in tabs.
pub(crate) fn set_stacked(app: &mut FilmcraftApp, panel: PanelKind, on: bool) -> Result<(), String> {
    if !can_stack(&app.ui.dock, panel) {
        return Err("only a panel group in the main window can be stacked".into());
    }
    let before = app.ui.dock.clone();
    let mut layout = before.clone();
    if let Some(root) = &mut layout.root {
        restack(root, panel, on)?;
    }
    keep_solo(&before, &mut layout, &app.ui.solo_stacks);
    app.ui.dock = layout;
    app.sync_live();
    Ok(())
}

/// Lets `panel`'s stack show one panel at a time, `panel` itself at first, or any number again.
pub(crate) fn set_solo(app: &mut FilmcraftApp, panel: PanelKind, on: bool) -> Result<(), String> {
    if !stacked(&app.ui.dock, panel) {
        return Err("the panel group is not stacked".into());
    }
    let group = members(&app.ui.dock, panel);
    app.ui.solo_stacks.retain(|p| !group.contains(p));
    if on {
        app.ui.solo_stacks.extend(group);
        // `panel` stays the open one
        let mut before = app.ui.dock.clone();
        let mut layout = before.clone();
        if let Some(root) = &mut before.root {
            close_section(root, panel);
        }
        keep_solo(&before, &mut layout, &app.ui.solo_stacks);
        app.ui.dock = layout;
        app.sync_live();
    }
    Ok(())
}

/// Marks `panel`'s section closed.
fn close_section(node: &mut Node<PanelKind>, panel: PanelKind) {
    match node {
        Node::Split { first, second, .. } => {
            close_section(first, panel);
            close_section(second, panel);
        }
        Node::Stack { entries, .. } => entries.iter_mut().filter(|e| e.panel == panel).for_each(|e| e.open = false),
        _ => {}
    }
}

/// A row of Panel Group Settings: what a menu shows and the command it runs.
pub(crate) struct GroupRow {
    pub key: &'static str,
    pub command: &'static str,
    pub params: Value,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub label: &'static str,
}

/// The rows of Panel Group Settings for `panel`. With `keep_timeline`, as in another panel's menu, closing the group
/// closes the shown sequence rather than a Timeline that has sequences open, as the dock's own close does.
pub(crate) fn group_rows(app: &FilmcraftApp, panel: PanelKind, keep_timeline: bool) -> [GroupRow; 5] {
    let layout = &app.ui.dock;
    let on = json!({"panel": panel.id()});
    let closing = if keep_timeline { json!({"panel": panel.id(), "keepTimeline": true}) } else { on.clone() };
    let maximized = app.ui.keys.maximized == Some(panel);
    let row = |key, command, params: &Value, enabled, checked, label| GroupRow { key, command, params: params.clone(), enabled, checked, label };
    [
        row("closeGroup", "window.panel.closeGroup", &closing, true, None, tl!("Close Panel Group")),
        row("closeOthers", "window.panel.closeOthers", &closing, members(layout, panel).len() > 1, None, tl!("Close All Other Panels in Group")),
        row(
            "maximize",
            "window.maximizeFrameUnderCursor",
            &on,
            maximized || layout.is_docked(panel),
            None,
            if maximized { tl!("Restore Panel Group") } else { tl!("Maximize Panel Group") },
        ),
        row("stacked", "window.panel.stacked", &on, can_stack(layout, panel), Some(stacked(layout, panel)), tl!("Stacked Panel Group")),
        row("solo", "window.panel.solo", &on, stacked(layout, panel), Some(solo(app, panel)), tl!("Solo Panels in Stack")),
    ]
}

/// Close Panel and the Panel Group Settings submenu of `panel`'s menu.
pub(crate) fn panel_rows(app: &FilmcraftApp, panel: PanelKind) -> Vec<PanelRow> {
    let close = CommandRef::with_params("window.panel.close", json!({"panel": panel.id()}));
    let group = group_rows(app, panel, true)
        .into_iter()
        .map(|row| PanelRow::keyed(row.key, PanelRow::Labelled(row.label.into(), CommandRef::with_params(row.command, row.params))))
        .collect();
    vec![
        PanelRow::keyed("close", PanelRow::Labelled(tl!("Close Panel").into(), close)),
        PanelRow::keyed("groupSettings", PanelRow::Submenu(tl!("Panel Group Settings").into(), group)),
    ]
}

/// The enabled and checked state of the panel menus' rows.
pub(crate) fn command_states(app: &FilmcraftApp, states: &mut CommandStates) {
    for &panel in app.ui.dock.panels() {
        let close = CommandRef::with_params("window.panel.close", json!({"panel": panel.id()}));
        states.set(close, CommandState::new().enabled(true));
        for row in group_rows(app, panel, true) {
            let mut state = CommandState::new().enabled(row.enabled);
            if let Some(on) = row.checked {
                state = state.checked(on);
            }
            states.set(CommandRef::with_params(row.command, row.params), state);
        }
    }
}
