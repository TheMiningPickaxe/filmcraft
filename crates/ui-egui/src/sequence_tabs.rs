//! Sequence tabs in the Timeline group header, each with its own × and menu button.

use craft::ui::runtime::windows::WindowHost;
use craft::ui::tabs::{DocumentTab, DocumentTabs, DocumentTabsEvent, TabAlign, TabCloses};
use egui::{Color32, Rect, Sense, Stroke, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::dock::{LayoutExt as _, PanelKind};
use crate::panels::timeline::{Tokens, close_color_picker, controls_arrow, label_swatch, pill_switch, popup_corner, popup_frame};

/// Room after a tab's name for its menu button.
const MENU_ROOM: &str = "\u{2003}\u{2002}\u{2009}";
/// Room before the name of a tab that is not shown, as wide as the × the strip itself gives only the shown one.
const CLOSE_ROOM: &str = "\u{2003}\u{2002}\u{2009}";
/// Room before the name of a labelled tab, and the side of the Label square standing in it.
const LABEL_ROOM: &str = "\u{2003}\u{2002}\u{2009}";
const LABEL_SIDE: f32 = 12.0;
/// The menu button's side.
const MENU_BUTTON: f32 = 14.0;
/// From a tab's right end to the middle of its menu button: far enough in that the shown tab's underline, which stops
/// short of the tab's end, reaches past the whole button mark.
const MENU_INSET: f32 = 20.0;
/// From a tab's left end to its ×, where the strip places the shown tab's own, and the side of the ×.
const CLOSE_INSET: f32 = 12.0;
const CLOSE_BUTTON: f32 = 16.0;
/// The colour of a tab's × and menu button.
const MARK: Color32 = Color32::from_rgb(0x8b, 0x8b, 0x8b);
/// How much lower than the dock's strip the sequence tabs' own header is; the Timeline's body takes the room.
pub(crate) const HEADER_TRIM: f32 = 5.0;
/// How much closer still the Timeline's body comes to the tabs while its timer is hidden and no readout stands there,
/// less [`HIDDEN_TIMER_ROOM`] screen pixels of room left under the tabs.
const HIDDEN_TIMER_TRIM: f32 = 3.0;
const HIDDEN_TIMER_ROOM: f32 = 4.0;

/// How far up into the header the Timeline's body reaches.
pub(crate) fn body_trim(app: &FilmcraftApp, ppp: f32) -> f32 {
    let hidden = crate::panels::timeline::timer_hidden(app, crate::panels::timeline::TimerHost::Timeline);
    HEADER_TRIM + if hidden { HIDDEN_TIMER_TRIM - HIDDEN_TIMER_ROOM / ppp } else { 0.0 }
}

/// The room left at the header's end for the dock's band, which drags the whole Timeline panel.
const DRAG_ROOM: f32 = 60.0;

/// A window that opens beside a sequence tab's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Flyout {
    Group,
    Sync,
}

/// The open menu of a sequence tab: whose tab, where it opens, the frame it opened in, which window is open beside it
/// and when the pointer last kept it so.
#[derive(Clone, Copy, Debug)]
pub struct TabMenu {
    id: u64,
    at: egui::Pos2,
    opened: u64,
    flyout: Option<Flyout>,
    flyout_stamp: f64,
}

impl TabMenu {
    fn new(ctx: &egui::Context, id: u64, at: egui::Pos2) -> Self {
        close_color_picker(ctx);
        Self { id, at, opened: ctx.cumulative_frame_nr(), flyout: None, flyout_stamp: 0.0 }
    }
}

/// Shows the strip of the `open` sequences (id and name) with `active` selected, and returns what the user did.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, open: &[(u64, String)], active: Option<u64>) -> Vec<DocumentTabsEvent<u64>> {
    let titles: Vec<String> = open
        .iter()
        .map(|(id, name)| {
            let lead = if active == Some(*id) { "" } else { CLOSE_ROOM };
            let label = if app.session.state.timeline_ui.tab_labels.get(id).is_some_and(|label| label.shown) { LABEL_ROOM } else { "" };
            format!("{lead}{label}{name}{MENU_ROOM}")
        })
        .collect();
    let tabs: Vec<DocumentTab<u64>> = open
        .iter()
        .zip(&titles)
        .map(|((id, _), title)| DocumentTab::new(*id, title.clone()).closable(true).key(format!("timeline.tab.{id}")).list_key(id.to_string()))
        .collect();
    // The × and menu marks and the line under the shown tab are placed from the last pass's access tree. When the tabs
    // change, this pass only lays them out and is run again, so none of them is ever seen where its tab was.
    if !ui.is_sizing_pass() {
        let key = ui.scope_id().with("timeline-tab-titles");
        let across = ui.max_rect().x_range();
        let drawn = (titles, active, across.min, across.max);
        if ui.data(|d| d.get_temp::<(Vec<String>, Option<u64>, f32, f32)>(key)).as_ref() != Some(&drawn) {
            ui.data_mut(|d| d.insert_temp(key, drawn));
            ui.ctx().request_discard("sequence tabs changed");
        }
    }
    // The strip gives only the shown tab a ×, before its name; `tab_buttons` shows one on every tab.
    // where the strip's shapes begin in this layer
    let painted = ui.ctx().graphics(|g| g.get(ui.layer_id()).map_or(0, |list| list.next_idx().0));
    let strip = DocumentTabs::new(tl!("Sequences"), &tabs)
        .automation_key("timeline.tabs")
        .reorderable(true)
        .wheel_selects(true)
        .closes(TabCloses::ShownBeforeTitle)
        .align(TabAlign::Start);
    let mut events = match active {
        Some(active) => strip.selected(active),
        None => strip,
    }
    .show(ui)
    .events;
    // A right click asks for the tab's menu and nothing else: the shown sequence stays.
    if ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_released()) {
        events.retain(|event| {
            !matches!(
                event,
                DocumentTabsEvent::Selected(_) | DocumentTabsEvent::Activated(_) | DocumentTabsEvent::Picked(_) | DocumentTabsEvent::DragStarted(_)
            )
        });
    }
    tab_buttons(app, ui, open, active, &mut events, painted);
    events
}

/// Where the name of the tab drawn at `tab` starts, read from the text the strip painted this pass: the text whose
/// title begins with the `lead` before the name.
fn name_left(ui: &egui::Ui, tab: Rect, lead: &str) -> Option<f32> {
    fn find(shape: &egui::Shape, tab: Rect, lead: &str) -> Option<f32> {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, tab, lead)),
            egui::Shape::Text(text) if text.galley.text().starts_with(lead) => {
                let cursor = egui::text::CCursor::new(lead.chars().count());
                let x = text.pos.x + text.galley.pos_from_cursor(cursor).min.x;
                tab.x_range().contains(x).then_some(x)
            }
            _ => None,
        }
    }
    let layer = ui.layer_id();
    ui.ctx().graphics(|layers| layers.get(layer)?.all_entries().find_map(|clipped| find(&clipped.shape, tab, lead)))
}

/// What the tab buttons were last placed from: the tabs, the shown one, the header and the places found for them.
pub type TabPlaces = (Vec<(u64, String)>, Option<u64>, Rect, Vec<Rect>);

/// Takes away the filled boxes painted since `from` in `layer` that lie inside `area`. A focus ring, which has no fill,
/// stays.
fn remove_fills(ctx: &egui::Context, layer: egui::LayerId, from: usize, area: Rect) {
    fn boxed(shape: &egui::Shape, area: Rect) -> bool {
        matches!(shape, egui::Shape::Rect(back) if back.fill != Color32::TRANSPARENT && area.contains_rect(back.rect))
    }
    fn clear(shape: &mut egui::Shape, area: Rect) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| clear(shape, area)),
            _ if boxed(shape, area) => *shape = egui::Shape::Noop,
            _ => {}
        }
    }
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let found: Vec<usize> = list
            .all_entries()
            .enumerate()
            .skip(from)
            .filter(|(_, clipped)| matches!(clipped.shape, egui::Shape::Vec(_)) || boxed(&clipped.shape, area))
            .map(|(at, _)| at)
            .collect();
        for at in found {
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| clear(&mut clipped.shape, area));
        }
    });
}

/// Draws and runs the × before each tab's name and the menu button after it. A click on a × the strip does not have
/// itself is added to `events`.
fn tab_buttons(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    open: &[(u64, String)],
    active: Option<u64>,
    events: &mut Vec<DocumentTabsEvent<u64>>,
    painted: usize,
) {
    if ui.is_sizing_pass() {
        return;
    }
    // The tabs' places come from the access tree of the last pass.
    let host = WindowHost::of(ui.ctx());
    host.keep_access_tree();
    let Some(tree) = host.access_tree_view(ui.ctx().viewport_id()) else {
        ui.ctx().request_repaint();
        return;
    };
    let env = craft::ui::runtime::env::Env::of(ui);
    let sx = craft::ui::style::StyleCx::of_env(ui.ctx(), &env);
    let back = sx.color(sx.tokens.color.surface.panel).egui();
    let bright = sx.color(sx.tokens.color.text.normal).egui();
    let mut places = Vec::new();
    for (id, _) in open {
        let key = format!("timeline.tab.{id}");
        // A tab folded into the overflow list has no place, and no button.
        let Some(tab) = tree.find_key(&key).first().and_then(|node| tree.bounds_of(*node)).filter(|r| r.is_finite() && r.width() > MENU_BUTTON) else {
            continue;
        };
        places.push(tab);
        let label = app.session.state.timeline_ui.tab_labels.get(id).filter(|label| label.shown);
        // without a Label square between them, the × stands six screen pixels nearer the name
        let close_left = tab.left() + CLOSE_INSET + if label.is_none() { 6.0 / ui.ctx().pixels_per_point() } else { 0.0 };
        if active == Some(*id) {
            // the line takes in the × and the menu button's mark
            crate::tab_underline::reach(ui.ctx(), tab, close_left + CLOSE_BUTTON * 0.5 - 3.5, tab.right() - MENU_INSET + 5.0);
        }
        let close = Rect::from_center_size(pos2(close_left + CLOSE_BUTTON * 0.5, tab.center().y), Vec2::splat(CLOSE_BUTTON));
        // The shown tab's × is the strip's own, which takes its clicks: it is only drawn over, and the light box the
        // strip lays under it on hover is taken away.
        let hovered = if active == Some(*id) {
            let own = tree.find_key(&format!("{key}.close")).first().and_then(|node| tree.bounds_of(*node));
            if let Some(own) = own.filter(|own| own.is_finite()) {
                remove_fills(ui.ctx(), ui.layer_id(), painted, own.expand(1.0));
            }
            ui.rect_contains_pointer(close)
        } else {
            let response = ui.interact(close, ui.scope_id().with(("timeline-tab-close", *id)), Sense::click());
            app.auto.add_response(&format!("{key}.close"), &response, tl!("Close Sequence"));
            if response.clicked() {
                events.push(DocumentTabsEvent::CloseRequested(*id));
            }
            response.hovered()
        };
        if let Some(label) = label {
            // as far from the × mark as from the name
            let mark_end = close.center().x + 4.1;
            let lead = if active == Some(*id) { LABEL_ROOM.to_owned() } else { format!("{CLOSE_ROOM}{LABEL_ROOM}") };
            let center = name_left(ui, tab, &lead).map_or(close.right() + 4.0 + LABEL_SIDE * 0.5, |name| (mark_end + name) * 0.5);
            let square = Rect::from_center_size(pos2(center, tab.center().y), Vec2::splat(LABEL_SIDE));
            ui.painter().rect_filled(square, 0.0, Color32::from_hex(&label.color).unwrap_or(MARK));
            ui.painter().rect_stroke(square, 0.0, egui::Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
        }
        ui.painter().rect_filled(close, 0.0, back);
        let stroke = Stroke::new(1.2, if hovered { bright } else { MARK });
        for dy in [-3.5, 3.5] {
            ui.painter().line_segment([close.center() + vec2(-3.5, -dy), close.center() + vec2(3.5, dy)], stroke);
        }
        let button = Rect::from_center_size(pos2(tab.right() - MENU_INSET, tab.center().y), Vec2::splat(MENU_BUTTON));
        let response = ui.interact(button, ui.scope_id().with(("timeline-tab-menu", *id)), Sense::click());
        app.auto.add_response(&format!("{key}.menu"), &response, tl!("Sequence Menu"));
        crate::menu_mark::paint(ui.painter(), button.center(), 10.0, 3.5, if response.hovered() { bright } else { MARK });
        if response.clicked() {
            app.tl.tab_menu = Some(TabMenu::new(ui.ctx(), *id, button.left_bottom()));
            app.ui.focused = PanelKind::Timeline;
        }
    }
    // The places lag a pass behind the tabs: draw again until they stop changing, so no button stays where its tab was.
    let found = (open.to_vec(), active, ui.max_rect(), places);
    if app.tl.tab_places.as_ref() != Some(&found) {
        app.tl.tab_places = Some(found);
        ui.ctx().request_repaint();
    }
}

/// The Timeline's header while it is the only panel of its group: the sequence tabs alone, drawn over the dock's
/// `strip` and [`HEADER_TRIM`] lower than it.
pub(crate) fn header(app: &mut FilmcraftApp, ui: &mut egui::Ui, strip: Rect, open: &[(u64, String)], active: Option<u64>) -> Vec<DocumentTabsEvent<u64>> {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip).id_salt("timeline-header"));
    child.set_clip_rect(strip.intersect(child.ctx().content_rect()));
    let env = craft::ui::runtime::env::Env::of(ui);
    let sx = craft::ui::style::StyleCx::of_env(ui.ctx(), &env);
    child.painter().rect_filled(strip, 0.0, sx.color(sx.tokens.color.surface.panel).egui());
    // The dock's own "Timeline" tab lies under this fill and takes no click.
    let end = (strip.right() - DRAG_ROOM).max(strip.left());
    let cover = Rect::from_min_max(strip.min, pos2(end, strip.bottom()));
    if child.interact(cover, child.scope_id().with("cover"), Sense::click()).clicked() {
        app.ui.focused = PanelKind::Timeline;
    }
    let line = Rect::from_min_max(strip.min, pos2(end, strip.bottom() - HEADER_TRIM));
    let mut tabs = child.new_child(egui::UiBuilder::new().max_rect(line).layout(egui::Layout::left_to_right(egui::Align::Min)));
    show(app, &mut tabs, open, active)
}

/// An action row of a sequence tab's menu: its key, its label and the command it runs.
struct Row {
    key: &'static str,
    label: &'static str,
    command: &'static str,
    params: Value,
}

/// The action rows of the menu of sequence `id`'s tab: those above Sequence Group Settings, and Reveal Sequence in
/// Project below it. Closing acts on that sequence.
fn menu_rows(app: &FilmcraftApp, id: u64) -> (Vec<Row>, Row) {
    let row = |key, label, command, params| Row { key, label, command, params };
    let sequence = json!({"item": id});
    let panel = json!({"panel": "timeline"});
    let (undock_key, undock, float) = if app.ui.dock.is_docked(PanelKind::Timeline) {
        ("float", tl!("Undock Sequence"), "window.panel.float")
    } else {
        ("dock", tl!("Dock Sequence"), "window.panel.dock")
    };
    let mut first = vec![row("close", tl!("Close Sequence"), "sequence.close", sequence.clone()), row(undock_key, undock, float, panel)];
    // gone, not greyed, while there is no other sequence to close
    if app.session.state.open_sequences.len() > 1 {
        first.push(row("closeOthers", tl!("Close All Other Timeline Sequences"), "sequence.closeOthers", sequence.clone()));
    }
    (first, row("revealSequence", tl!("Reveal Sequence in Project"), "sequence.revealInProject", sequence))
}

/// The label of a Panel Group Settings row in a sequence tab's menu, where the panels are sequences.
fn group_label(row: &crate::panel_group::GroupRow, maximized: bool) -> &'static str {
    match row.key {
        "closeGroup" => tl!("Close Sequence Group"),
        "closeOthers" => tl!("Close All Other Sequences in Group"),
        "maximize" if maximized => tl!("Restore Sequence Group"),
        "maximize" => tl!("Maximize Sequence Group"),
        "stacked" => tl!("Stacked Sequence Group"),
        "solo" => tl!("Solo Sequences in Stack"),
        _ => row.label,
    }
}

/// A menu row's height, the menu's least width, and the width of the windows beside it.
const ROW_H: f32 = 30.0;
const MENU_W: f32 = 236.0;
const SYNC_W: f32 = 250.0;
/// A toggle's switch, the room after it, and the Label row's colour rectangle with the room before it.
const SWITCH_W: f32 = 34.0;
const SWITCH_GAP: f32 = 10.0;
const SWATCH: Vec2 = Vec2::new(40.0, 18.0);
const SWATCH_GAP: f32 = 8.0;

fn text_width(ui: &egui::Ui, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_owned(), Tokens::ui(11.5), Color32::WHITE).size().x
}

/// The width of a window whose rows read `labels`, at least `least`.
fn menu_width<'a>(ui: &egui::Ui, least: f32, labels: impl Iterator<Item = &'a str>) -> f32 {
    labels.map(|label| text_width(ui, label) + 48.0).fold(least, f32::max).ceil()
}

/// One row of the menu, as the sliders' settings menus draw theirs: its label in the middle and the highlight under the
/// pointer or the keyboard focus.
fn menu_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, width: f32, key: &str, label: &str, enabled: bool, checked: Option<bool>) -> egui::Response {
    let response = ui.add_enabled_ui(enabled, |ui| ui.allocate_exact_size(vec2(width, ROW_H), Sense::click()).1).inner;
    response.widget_info(|| match checked {
        Some(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, label),
    });
    app.auto.add_response(&format!("panel.menu.Timeline.{key}"), &response, label);
    let row = response.rect;
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(row, 4.0, t.switch_border.gamma_multiply(0.35));
    }
    let ink = if !enabled {
        t.text_faint
    } else if checked == Some(true) {
        t.accent
    } else {
        t.text
    };
    ui.painter().text(row.center(), egui::Align2::CENTER_CENTER, label, Tokens::ui(11.5), ink);
    response
}

/// A row with a switch before its label, the switch at the column's place for `widest`. The row, the place right after
/// the label, and whether it was clicked.
fn toggle_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, width: f32, widest: f32, key: &str, label: &str, on: bool) -> (Rect, f32, bool) {
    let (row, response) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    app.auto.add_response(&format!("panel.menu.Timeline.{key}"), &response, label);
    let x = row.left() + ((width - (SWITCH_W + SWITCH_GAP + widest)) / 2.0).max(0.0);
    let switch = Rect::from_min_size(pos2(x, row.center().y - 8.0), vec2(SWITCH_W, 16.0));
    let pill = pill_switch(ui, switch, on, t, egui::Id::unique(("timeline-tab-toggle", key)), label);
    let at = pos2(x + SWITCH_W + SWITCH_GAP, row.center().y);
    let text = ui.painter().text(at, egui::Align2::LEFT_CENTER, label, Tokens::ui(11.5), t.text);
    (row, text.right(), response.clicked() || pill.clicked())
}

/// The toggle of a tab's menu: Label with its colour rectangle, which picks the colour of the square on the tab.
/// Returns the colour picker's rect while it is open.
fn toggle_rows(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, width: f32, menu_rect: Rect, id: u64) -> Option<Rect> {
    let label = app.session.state.timeline_ui.tab_labels.get(&id).cloned().unwrap_or_default();
    let widest = text_width(ui, tl!("Label")) + SWATCH_GAP + SWATCH.x;
    let (row, text_end, clicked) = toggle_row(app, ui, t, width, widest, "tabLabel", tl!("Label"), label.shown);
    let swatch = Rect::from_min_size(pos2(text_end + SWATCH_GAP, row.center().y - SWATCH.y / 2.0), SWATCH);
    let mut color = label.color.clone();
    let (changed, picker) = label_swatch(ui, &mut app.auto, menu_rect, &mut color, swatch);
    // the menu stays open: the colour is usually picked right after the label is switched on
    let params = if changed { Some(json!({"item": id, "shown": true, "color": color})) } else { clicked.then(|| json!({"item": id})) };
    if let Some(params) = params {
        if let Err(error) = app.session.execute("sequence.tabLabel", params) {
            app.ui.status = error.to_string();
        }
        ui.ctx().request_repaint();
    }
    picker
}

/// A sequence in the Sync list: its name in `rect`, clipped to it.
fn sequence_entry(ui: &mut egui::Ui, t: &Tokens, rect: Rect, name: &str) {
    let clip = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top()), rect.right_bottom());
    ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).text(clip.left_center(), egui::Align2::LEFT_CENTER, name, Tokens::ui(11.5), t.text);
}

/// Sync Visual Settings With: all other sequences, the open ones, or one picked from the list of them all. Returns the
/// sequences to give this one's settings to, once one of these was asked for. The tab menu and the wrench menu show
/// these rows.
pub(crate) fn sync_rows(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, id: u64, width: f32) -> Option<Vec<u64>> {
    let mut others: Vec<(u64, String)> = app.session.project.sequences().filter(|item| item.id.0 != id).map(|item| (item.id.0, item.name.clone())).collect();
    others.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
    let open: Vec<u64> = app.session.state.open_sequences.iter().map(|item| item.0).filter(|other| *other != id).collect();
    let mut targets = None;
    let all = menu_row(app, ui, t, width, "syncAll", tl!("All Other Sequences"), !others.is_empty(), None);
    if all.clicked() {
        targets = Some(others.iter().map(|(id, _)| *id).collect());
    }
    if menu_row(app, ui, t, width, "syncOpen", tl!("Open Sequences"), !open.is_empty(), None).clicked() {
        targets = Some(open);
    }
    let choice = app.tl.sync_choice.filter(|choice| others.iter().any(|(id, _)| id == choice)).or_else(|| others.first().map(|(id, _)| *id));
    let (row, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let button = Rect::from_min_max(pos2(row.right() - 58.0, row.top() + 3.0), pos2(row.right() - 4.0, row.bottom() - 3.0));
    let list = Rect::from_min_max(pos2(row.left() + 4.0, button.top()), pos2(button.left() - 6.0, button.bottom()));
    let response = ui.interact(list, egui::Id::unique("timeline-sync-list"), Sense::click());
    app.auto.add_response("panel.menu.Timeline.syncList", &response, tl!("Sequence to sync with"));
    ui.painter().rect_filled(list, 3.0, Color32::from_gray(16));
    let name = choice.and_then(|choice| others.iter().find(|(id, _)| *id == choice));
    match name {
        Some((_, name)) => sequence_entry(ui, t, Rect::from_min_max(list.min, pos2(list.right() - 18.0, list.bottom())), name),
        None => {
            ui.painter().text(list.center(), egui::Align2::CENTER_CENTER, tl!("No other sequences"), Tokens::ui(11.5), t.text_faint);
        }
    }
    let arrow = if app.tl.sync_list_open { "\u{25b2}" } else { "\u{25bc}" };
    ui.painter().text(pos2(list.right() - 10.0, list.center().y), egui::Align2::CENTER_CENTER, arrow, Tokens::ui(8.0), t.text_dim);
    if response.clicked() {
        app.tl.sync_list_open = !app.tl.sync_list_open;
    }
    let sync = ui.interact(button, egui::Id::unique("timeline-sync-button"), Sense::click());
    app.auto.add_response("panel.menu.Timeline.syncButton", &sync, tl!("Sync"));
    ui.painter().rect_filled(button, 3.0, if choice.is_none() { Color32::from_gray(70) } else { t.accent });
    ui.painter().text(button.center(), egui::Align2::CENTER_CENTER, tl!("Sync"), Tokens::ui(11.5), Color32::WHITE);
    if sync.clicked()
        && let Some(choice) = choice
    {
        targets = Some(vec![choice]);
    }
    if app.tl.sync_list_open {
        let height = (others.len() as f32 * 24.0).min(192.0);
        egui::ScrollArea::vertical().id_salt("timeline-sync-sequences").max_height(height).min_scrolled_height(height).show(ui, |ui| {
            for (other, name) in &others {
                let (row, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, Some(*other) == choice, name));
                app.auto.add_response(&format!("panel.menu.Timeline.syncSequence.{other}"), &response, name);
                if response.hovered() || Some(*other) == choice {
                    ui.painter().rect_filled(row, 4.0, t.switch_border.gamma_multiply(0.35));
                }
                sequence_entry(ui, t, row, name);
                if response.clicked() {
                    app.tl.sync_choice = Some(*other);
                    app.tl.sync_list_open = false;
                }
            }
        });
    }
    targets
}

/// Gives the `targets` the visual settings of sequence `source`, and says so.
pub(crate) fn sync_to(app: &mut FilmcraftApp, ctx: &egui::Context, source: u64, targets: &[u64]) {
    crate::panels::timeline::display::sync(app, source, targets);
    app.ui.status = tlf!("Visual settings copied to {count} sequences", count = targets.len());
    ctx.request_repaint();
}

/// Draws the open tab menu: a popup like the sliders' settings, with Sequence Group Settings and Sync Visual Settings
/// With in windows beside it that open on hover like theirs.
pub(crate) fn menu(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let Some(mut target) = app.tl.tab_menu else { return };
    if !app.session.state.open_sequences.iter().any(|item| item.0 == target.id) {
        app.tl.tab_menu = None;
        return;
    }
    let ctx = ui.ctx().clone();
    let t = Tokens::for_dark(app.ui.dark);
    let (first, reveal) = menu_rows(app, target.id);
    let group = crate::panel_group::group_rows(app, PanelKind::Timeline, false);
    let maximized = app.ui.keys.maximized == Some(PanelKind::Timeline);
    let group_title = tl!("Sequence Group Settings");
    let sync_title = tl!("Sync Visual Settings With");
    let labels = first.iter().map(|row| row.label).chain([reveal.label, group_title, sync_title]);
    let width = menu_width(ui, MENU_W, labels);
    let id = egui::Id::unique("timeline-tab-menu");
    let screen = ctx.content_rect();
    let frame = popup_frame(ui.style());
    let margin = frame.total_margin();
    let size = ctx
        .data(|d| d.get_temp::<Vec2>(id.with("size")))
        .unwrap_or_else(|| vec2(width + margin.left + margin.right, (first.len() + 5) as f32 * ROW_H + margin.top + margin.bottom + 16.0));
    let corner = popup_corner(target.at, size, screen);
    let group_width = menu_width(ui, 0.0, group.iter().map(|row| group_label(row, maximized)));
    let group_size = vec2(group_width + margin.left + margin.right, group.len() as f32 * ROW_H + margin.top + margin.bottom);
    let sync_size = ctx
        .data(|d| d.get_temp::<Vec2>(id.with("sync-size")))
        .unwrap_or_else(|| vec2(SYNC_W + margin.left + margin.right, 3.0 * ROW_H + margin.top + margin.bottom + 8.0));
    let to_the_right = |flyout_w: f32| corner.x + size.x + 4.0 + flyout_w <= screen.right();
    let mut ran = None;
    let mut group_row = Rect::NOTHING;
    let mut sync_row = Rect::NOTHING;
    let mut picker = None;
    let mut opened = None;
    let rows = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
    };
    let area = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(corner).fade_in(false).interactable(true).show(&ctx, |ui| {
        frame.show(ui, |ui| {
            rows(ui);
            ui.set_width(width);
            for row in first {
                if menu_row(app, ui, &t, width, row.key, row.label, true, None).clicked() {
                    ran = Some((row.command, row.params));
                }
            }
            let response = menu_row(app, ui, &t, width, "groupSettings", group_title, true, None);
            group_row = response.rect;
            if response.clicked() {
                opened = Some(Flyout::Group);
            }
            controls_arrow(ui, group_row, width, group_row.right(), to_the_right(group_size.x), t.text_dim);
            ui.separator();
            if menu_row(app, ui, &t, width, reveal.key, reveal.label, true, None).clicked() {
                ran = Some((reveal.command, reveal.params));
            }
            let response = menu_row(app, ui, &t, width, "syncVisualSettings", sync_title, true, None);
            sync_row = response.rect;
            if response.clicked() {
                opened = Some(Flyout::Sync);
            }
            controls_arrow(ui, sync_row, width, sync_row.right(), to_the_right(sync_size.x), t.text_dim);
            ui.separator();
            picker = toggle_rows(app, ui, &t, width, Rect::from_min_size(corner, size), target.id);
        });
    });
    let menu_rect = area.response.rect;
    if ctx.data(|d| d.get_temp::<Vec2>(id.with("size"))) != Some(menu_rect.size()) {
        ctx.data_mut(|d| d.insert_temp(id.with("size"), menu_rect.size()));
        ctx.request_repaint();
    }

    // The window beside the menu: to the right where the screen has room, else to the left. As the sliders' windows,
    // it opens as the pointer comes to its row, and stays while the pointer is on the menu, on the window, in the gap
    // between them or in a ring round the menu, and for a while after.
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let over = |rect: Rect| pointer.is_some_and(|p| rect.contains(p));
    let now = ctx.input(|i| i.time);
    let opening = opened.or_else(|| over(group_row).then_some(Flyout::Group)).or_else(|| over(sync_row).then_some(Flyout::Sync));
    if let Some(flyout) = opening {
        if target.flyout != Some(flyout) {
            app.tl.sync_list_open = false;
        }
        target.flyout = Some(flyout);
        target.flyout_stamp = now;
    }
    let mut flyout_rect = Rect::NOTHING;
    let mut targets = None;
    if let Some(flyout) = target.flyout {
        let (row, size) = match flyout {
            Flyout::Group => (group_row, group_size),
            Flyout::Sync => (sync_row, sync_size),
        };
        let right = to_the_right(size.x);
        let x = if right { menu_rect.right() + 4.0 } else { (menu_rect.left() - 4.0 - size.x).max(screen.left()) };
        let y = (row.center().y - size.y / 2.0).clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
        let panel = egui::Area::new(id.with(flyout)).order(egui::Order::Foreground).fixed_pos(pos2(x, y)).fade_in(false).interactable(true).show(&ctx, |ui| {
            popup_frame(ui.style()).show(ui, |ui| {
                rows(ui);
                match flyout {
                    Flyout::Group => {
                        ui.set_width(group_width);
                        for row in group {
                            let key = if row.key == "closeOthers" { "closeGroupOthers" } else { row.key };
                            if menu_row(app, ui, &t, group_width, key, group_label(&row, maximized), row.enabled, row.checked).clicked() {
                                ran = Some((row.command, row.params));
                            }
                        }
                    }
                    Flyout::Sync => {
                        ui.set_width(SYNC_W);
                        targets = sync_rows(app, ui, &t, target.id, SYNC_W);
                    }
                }
            });
        });
        flyout_rect = panel.response.rect;
        if flyout == Flyout::Sync && ctx.data(|d| d.get_temp::<Vec2>(id.with("sync-size"))) != Some(flyout_rect.size()) {
            ctx.data_mut(|d| d.insert_temp(id.with("sync-size"), flyout_rect.size()));
            ctx.request_repaint();
        }
        let gap = if right { (menu_rect.right(), flyout_rect.left()) } else { (flyout_rect.right(), menu_rect.left()) };
        let bridge = Rect::from_min_max(pos2(gap.0.min(gap.1), flyout_rect.top()), pos2(gap.0.max(gap.1), menu_rect.bottom().max(flyout_rect.bottom())));
        if opening.is_none() {
            if over(menu_rect.expand(24.0)) || over(flyout_rect) || over(bridge) {
                target.flyout_stamp = now;
            } else if now - target.flyout_stamp >= 3.0 {
                target.flyout = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
    }

    let outside = ctx
        .input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
        .is_some_and(|p| !menu_rect.contains(p) && !flyout_rect.contains(p) && !picker.is_some_and(|picker: Rect| picker.contains(p)));
    let escape = crate::framework::take_window_cancel(&ctx);
    if ran.is_some() || targets.is_some() || escape || (outside && ctx.cumulative_frame_nr() != target.opened) {
        app.tl.tab_menu = None;
        app.tl.sync_list_open = false;
    } else {
        app.tl.tab_menu = Some(target);
    }
    if let Some(targets) = targets {
        sync_to(app, &ctx, target.id, &targets);
    }
    if let Some((command, params)) = ran
        && let Err(error) = crate::menus::invoke(app, &ctx, command, params)
    {
        app.ui.status = error;
    }
}

/// The Timeline group's title: the active sequence's name, or a note that none is open.
pub fn label(open: &[(u64, String)], active: Option<u64>) -> String {
    active
        .and_then(|id| open.iter().find(|(open_id, _)| *open_id == id))
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| tl!("Timeline: No Sequences Open").into())
}

/// Shows sequence `id` in the Timeline: activates the panel, focuses it, and opens the sequence unless it is shown.
fn show_sequence(app: &mut FilmcraftApp, id: u64) -> Result<Value, String> {
    if let Err(error) = app.apply_dock(craft::behavior::dock::Action::activate(PanelKind::Timeline)) {
        app.ui.status = error;
    }
    app.ui.focused = PanelKind::Timeline;
    if app.session.state.active_sequence.map(|item| item.0) == Some(id) {
        Ok(Value::Null)
    } else {
        app.session.execute("sequence.open", json!({"item": id})).map_err(|error| error.to_string())
    }
}

/// Moves `documents`, in display order, to sit before `before` (last when `None`). Each goes just before `before`
/// in turn, so they keep their order after the ones moved earlier. `sequence.moveTab` removes the tab and then
/// inserts it at the index, so the index is where `before` stands among the tabs without the moved one, in the
/// order as it is before that move.
fn move_tabs(app: &mut FilmcraftApp, documents: &[u64], before: Option<u64>) -> Result<Value, String> {
    for id in documents {
        let rest: Vec<u64> = app.session.state.open_sequences.iter().map(|item| item.0).filter(|other| other != id).collect();
        let index = before.and_then(|before| rest.iter().position(|other| *other == before)).unwrap_or(rest.len());
        app.session.execute("sequence.moveTab", json!({"item": id, "index": index})).map_err(|error| error.to_string())?;
    }
    Ok(Value::Null)
}

/// Applies the events the sequence tabs reported.
pub fn apply(app: &mut FilmcraftApp, ctx: &egui::Context, events: Vec<DocumentTabsEvent<u64>>) {
    for event in events {
        let result = match event {
            DocumentTabsEvent::Selected(id) | DocumentTabsEvent::Picked(id) | DocumentTabsEvent::DragStarted(id) => show_sequence(app, id),
            DocumentTabsEvent::CloseRequested(id) => app.session.execute("sequence.close", json!({"item": id})).map_err(|error| error.to_string()),
            DocumentTabsEvent::Reordered { documents, before, .. } => move_tabs(app, &documents, before),
            DocumentTabsEvent::ContextMenu(request) => {
                // The menu of that tab, with the shown sequence left as it is.
                app.tl.tab_menu = Some(TabMenu::new(ctx, request.key, request.at));
                app.ui.focused = PanelKind::Timeline;
                ctx.request_repaint();
                continue;
            }
            // The old strip had no such events: tabs neither activate, take drops, tear off nor take files.
            _ => continue,
        };
        if let Err(error) = result {
            app.ui.status = error;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reorder of several tabs puts them, in their order, just before the tab they were dropped on, or last.
    #[test]
    fn several_tabs_move_together_in_their_order() {
        let mut app = FilmcraftApp::new(filmcraft_engine::Session::default(), &egui::Context::default());
        let mut open =
            |name: &str| app.session.execute("file.newSequence", json!({"name": name})).ok().and_then(|r| r["sequence"].as_u64()).unwrap_or_default();
        let [a, b, c, d, e] = ["A", "B", "C", "D", "E"].map(&mut open);
        let order = |app: &FilmcraftApp| app.session.state.open_sequences.iter().map(|item| item.0).collect::<Vec<_>>();
        assert_eq!(order(&app), [a, b, c, d, e]);
        move_tabs(&mut app, &[a, b], Some(e)).unwrap();
        assert_eq!(order(&app), [c, d, a, b, e], "before E, in their order");
        move_tabs(&mut app, &[d, a], None).unwrap();
        assert_eq!(order(&app), [c, b, e, d, a], "last, in their order");
        move_tabs(&mut app, &[e, a], Some(c)).unwrap();
        assert_eq!(order(&app), [e, a, c, b, d], "first, from after the anchor");
    }
}
