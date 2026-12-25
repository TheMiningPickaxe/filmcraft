use craft::keymap::CommandRef;
use craft::menu::{Item, Node};
use craft::timeline::ui::{ContextTarget, LineOwner, TimelineEdit};
use craft::timeline::{ClipEdge, TrimKind};
use craft::ui::contract::overlay::Anchor;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::menu::{Menu, MenuItem};

use super::FilmcraftApp;
use super::model::track_label;
use crate::i18n::{I18N, lang};
use filmcraft_project::{ClipId, MarkerId, Sequence, TrackId, TrackItem};
use filmcraft_time::Tick;
use serde_json::json;

/// The Timeline's open context menu: one target per request, so no state of an earlier menu survives.
pub struct TimelineMenus {
    target: Option<MenuTarget>,
    anchor: Anchor,
    open: bool,
}

impl Default for TimelineMenus {
    fn default() -> Self {
        Self { target: None, anchor: Anchor::Pointer, open: false }
    }
}

/// What a Timeline menu request is about.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuTarget {
    /// A clip's body, the selection holding the clip; with none, the time area away from any track, where the menu acts
    /// on the selection as it is.
    Clip(Option<ClipId>),
    /// A cut between two clips.
    EditPoint(EditPointTarget),
    /// A selected gap (`gap_selection` of the session).
    Gap,
    /// The ruler, away from a marker.
    Ruler,
    /// The Mix row under the audio tracks.
    MixTrack,
    /// A marker of the ruler.
    Marker(MarkerId),
    /// A track header, or the header column away from any track.
    Track(Option<TrackId>),
    /// A key of a clip's Volume line or of a track's automation line, at the time the line shows it.
    Key {
        /// The line.
        line: LineOwner,
        /// The key's time on the line.
        at: Tick,
    },
}

/// Takes a `ContextMenu`, `RulerMenu` or `MarkerMenu` edit as the menu to draw.
pub fn request(app: &mut FilmcraftApp, edit: &TimelineEdit) {
    let (target, anchor, pointer) = match edit {
        TimelineEdit::ContextMenu { track, target, anchor, pointer, .. } => {
            let track = track.map(|t| TrackId(t.0));
            // Away from every track and header (the room under the last track) the click is on the time area: the
            // Timeline's menu, not the header column's.
            let in_time_area = track.is_none() && pointer.is_some_and(|p| app.tl.layout.as_ref().is_some_and(|l| l.content.contains(p)));
            let menu = if target.is_none() && in_time_area { Some(MenuTarget::Clip(None)) } else { context_target(app, track, target.as_ref()) };
            let Some(menu) = menu else { return };
            (menu, *anchor, *pointer)
        }
        TimelineEdit::RulerMenu { anchor, pointer, .. } => (MenuTarget::Ruler, *anchor, *pointer),
        TimelineEdit::MarkerMenu { marker, anchor, pointer, .. } => {
            let marker = MarkerId(marker.0);
            let Some(start) = app.session.active_sequence().and_then(|q| q.markers.iter().find(|m| m.id == marker)).map(|m| m.start) else { return };
            // Clear Selected Marker looks for the marker under the playhead (#695).
            app.session.set_playhead(start.max(Tick::ZERO));
            (MenuTarget::Marker(marker), *anchor, *pointer)
        }
        _ => return,
    };
    let anchor = match pointer {
        Some(point) => Anchor::Point(point),
        None => Anchor::Rect(anchor),
    };
    app.tl.menus = TimelineMenus { target: Some(target), anchor, open: true };
}

/// Opens the Timeline's menu (the clip menu, its rows off, with the hidden sliders' rows under it) at `point`: for a
/// click on the black line, where the widget's own divider handle takes the click and asks for no menu.
pub fn open_room_menu(app: &mut FilmcraftApp, point: egui::Pos2) {
    app.tl.menus = TimelineMenus { target: Some(MenuTarget::Clip(None)), anchor: Anchor::Point(point), open: true };
}

/// Opens the ruler's menu at `point`: for a click on the Work Area Bar's band, which takes the click from the widget.
pub fn open_ruler_menu(app: &mut FilmcraftApp, point: egui::Pos2) {
    app.tl.menus = TimelineMenus { target: Some(MenuTarget::Ruler), anchor: Anchor::Point(point), open: true };
}

/// Opens `marker`'s menu at `point`, with the playhead moved to it: for the compact pins, which FilmCraft draws itself.
pub(super) fn open_marker_menu(app: &mut FilmcraftApp, marker: MarkerId, start: Tick, point: egui::Pos2) {
    // Clear Selected Marker looks for the marker under the playhead (#695).
    app.session.set_playhead(start.max(Tick::ZERO));
    app.tl.menus = TimelineMenus { target: Some(MenuTarget::Marker(marker)), anchor: Anchor::Point(point), open: true };
}

/// Opens the menu of `track`'s header, or of the header column, at `point`: for a click on the column FilmCraft draws.
pub fn open_track_menu(app: &mut FilmcraftApp, track: Option<TrackId>, point: egui::Pos2) {
    app.tl.menus = TimelineMenus { target: Some(MenuTarget::Track(track)), anchor: Anchor::Point(point), open: true };
}

/// Opens the Mix row's menu at `point`: Hide Track, with the hidden rows under it.
pub fn open_mix_menu(app: &mut FilmcraftApp, point: egui::Pos2) {
    app.tl.menus = TimelineMenus { target: Some(MenuTarget::MixTrack), anchor: Anchor::Point(point), open: true };
}

/// The menu a secondary click on `target` opens, after the selection steps the click implies; `None` when the click
/// opens nothing here.
fn context_target(app: &mut FilmcraftApp, track: Option<TrackId>, target: Option<&ContextTarget>) -> Option<MenuTarget> {
    let Some(target) = target else { return Some(MenuTarget::Track(track)) };
    // Where no menu opens by itself (an empty stretch of a track, past the last clip, empty room) the Timeline's menu
    // still opens, so a right click works anywhere on the Timeline: the clip menu with its rows disabled, as the room
    // offers it, and the hidden sliders' rows under it while a slider is hidden.
    let empty_stretch = |_: &FilmcraftApp| Some(MenuTarget::Clip(None));
    match target {
        ContextTarget::Clip(clip) => Some(clip_target(app, ClipId(clip.0))),
        ContextTarget::Edge { clip, edge, kind, .. } => {
            let clip = ClipId(clip.0);
            let edge = match edge {
                ClipEdge::In => filmcraft_edit::Edge::In,
                ClipEdge::Out => filmcraft_edit::Edge::Out,
            };
            let Some(point) = edit_point_at(app, clip, edge) else { return Some(clip_target(app, clip)) };
            let on_it = app.session.state.edit_points.iter().any(|ep| (ep.out && Some(ep.clip) == point.left) || (!ep.out && Some(ep.clip) == point.right));
            if !on_it {
                let kind = match kind {
                    TrimKind::Ripple => "ripple",
                    TrimKind::Roll => "roll",
                    // The lane resolves Trim, Ripple or Roll for an edge.
                    _ => "trim",
                };
                let edge = if edge == filmcraft_edit::Edge::In { "in" } else { "out" };
                if let Err(e) = app.session.execute("trim.selectEditPoint", json!({"clip": clip.0, "edge": edge, "kind": kind})) {
                    app.ui.status = e.to_string();
                }
            }
            Some(MenuTarget::EditPoint(point))
        }
        ContextTarget::Gap { track, at, .. } => {
            // A gap menu opens only on a bounded gap: past the last clip there is none (#648).
            match app.session.execute("timeline.selectGap", json!({"track": track.0, "time": at.0})) {
                Ok(_) => Some(MenuTarget::Gap),
                Err(_) => empty_stretch(app),
            }
        }
        ContextTarget::Key { line, at, .. } => Some(MenuTarget::Key { line: *line, at: *at }),
        // Production opens the selection's clip menu there; with nothing selected its rows are disabled.
        ContextTarget::Room => Some(MenuTarget::Clip(None)),
        _ => empty_stretch(app),
    }
}

/// A right click on a clip's body selects an unselected clip first, then opens the clip menu.
fn clip_target(app: &mut FilmcraftApp, clip: ClipId) -> MenuTarget {
    if !app.session.state.selection.contains(&clip)
        && let Err(e) = app.session.execute("timeline.select", json!({"clips": [clip.0]}))
    {
        app.ui.status = e.to_string();
    }
    MenuTarget::Clip(Some(clip))
}

/// The cut at `clip`'s `edge`.
fn edit_point_at(app: &FilmcraftApp, clip: ClipId, edge: filmcraft_edit::Edge) -> Option<EditPointTarget> {
    let seq = app.session.active_sequence()?;
    let (track, _) = seq.find_item(clip)?;
    EditPointTarget::at(seq, track, clip, edge)
}

/// Draws the requested menu on the Timeline's response.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, response: &egui::Response) {
    let Some(target) = app.tl.menus.target.clone() else { return };
    let anchor = app.tl.menus.anchor.clone();
    let mut open = app.tl.menus.open;
    let nodes = if open { nodes_for(app, &target) } else { Vec::new() };
    // An audio track's header also picks the keyframes its lane shows.
    let lanes_of = match target {
        MenuTarget::Track(Some(track)) => {
            app.session.active_sequence().filter(|q| q.audio_tracks.iter().any(|t| t.id == track)).and_then(|q| Some((track, track_label(q, track)?)))
        }
        _ => None,
    };
    // A context menu (its rows show no shortcut in FilmCraft) the Timeline's own requests open and place. It is built
    // only while a request's target is open, so the opener's own secondary clicks never open a stale target.
    Menu::context(tl!("Timeline"), response).anchor(anchor).open(Bind::bound(&mut open)).show(ui, |ui, _| {
        if target == MenuTarget::Ruler {
            // the marker look and the time units, above the ruler's own rows
            super::ruler_markers::menu_row(app, ui);
            ui.separator();
        }
        let from = ui.painter().add(egui::Shape::Noop);
        craft::menu::context::rows(ui, &nodes);
        if matches!(target, MenuTarget::Clip(_)) {
            let to = ui.painter().add(egui::Shape::Noop);
            colour_rows(app, ui, from, to);
        }
        if let Some((track, label)) = &lanes_of {
            ui.separator();
            let key = format!("timeline.track.{label}.menu.showKeyframes");
            Menu::submenu_row_keyed(ui, tl!("Show Keyframes"), key, true, None, |ui, _| crate::panels::timeline_automation::header_menu(app, ui, *track));
        }
        let mix = target == MenuTarget::MixTrack;
        if mix {
            let row = MenuItem::new(tl!("Hide Track")).id_salt(placed_salt(ui, "mix-hide")).show(ui);
            app.auto.add("timeline.mix.menu.hide", row.response.rect, "Hide Track");
            if row.ran {
                set_mix_hidden(app, true);
                app.tl.mix_hide_dialog_open = true;
                ui.close();
            }
        }
        if target == MenuTarget::Ruler {
            super::ruler_markers::remember_menu_width(ui);
        }
        // every Timeline context menu offers the hidden sliders' rows, wherever it was opened
        hidden_slider_rows(app, ui, mix || !nodes.is_empty());
        // at the very bottom of the header column's menus, under a line of its own
        if matches!(target, MenuTarget::Track(_) | MenuTarget::MixTrack) {
            ui.separator();
            let row = MenuItem::new(tl!("Customize...")).id_salt(placed_salt(ui, "headers-customize")).show(ui);
            app.auto.add("timeline.headers.menu.customize", row.response.rect, "Customize");
            if row.ran {
                app.tl.headers.customize = true;
                ui.close();
            }
        }
    });
    app.tl.menus.open = open;
    if !open {
        app.tl.menus.target = None;
    }
}

fn nodes_for(app: &FilmcraftApp, target: &MenuTarget) -> Vec<Node> {
    match target {
        MenuTarget::Clip(clip) => clip_nodes(app, *clip),
        MenuTarget::EditPoint(point) => edit_point_nodes(app, *point),
        MenuTarget::Gap => gap_nodes(app),
        MenuTarget::MixTrack => Vec::new(),
        MenuTarget::Ruler => ruler_nodes(app),
        MenuTarget::Marker(marker) => marker_nodes(app, *marker),
        MenuTarget::Track(track) => track_menu(app, *track),
        MenuTarget::Key { line, at } => key_nodes(app, *line, *at),
    }
}

/// The menu of a right-clicked line key: Delete, keyed `<line>.kf.<n>.delete` after the key's part. The engine names
/// a clip's key by its media time, a track's by its time on the line.
fn key_nodes(app: &FilmcraftApp, owner: LineOwner, at: Tick) -> Vec<Node> {
    let (line, command, params) = match owner {
        LineOwner::Clip(clip) => {
            let clip = ClipId(clip.0);
            let Some(it) = app.session.active_sequence().and_then(|seq| seq.find_item(clip)).map(|(_, it)| it) else { return Vec::new() };
            let Some(&(media, _)) = crate::panels::timeline_volume::keys_at(it, &[at]).first() else { return Vec::new() };
            let params = json!({"clip": clip.0, "effect": "volume", "param": "level", "mediaTime": media.0});
            (super::lines::clip_line(app, clip), "effects.deleteKeyframe", params)
        }
        LineOwner::Track(track) => {
            let track = TrackId(track.0);
            let Some(seq) = app.session.active_sequence() else { return Vec::new() };
            let (Some(tr), Some(lane)) = (seq.track(track), app.ui.timeline.track_lanes.get(&track.0)) else { return Vec::new() };
            // the track by its id: a name can be another strip's ("Mix", "A2")
            let params = json!({"strip": tr.id.0, "lane": lane, "time": at.0});
            (super::lines::track_line(app, track), "mixer.deleteKeyframe", params)
        }
        _ => return Vec::new(),
    };
    let Some(line) = line else { return Vec::new() };
    let Some(n) = line.keys.iter().position(|key| key.at == at) else { return Vec::new() };
    let item = Item::new(CommandRef::with_params(command, params), tl!("Delete").to_string()).key(format!("{}.kf.{n}.delete", line.key));
    vec![Node::from(item)]
}

/// A row that runs `command` with no parameters.
fn plain(command: &str, label: &str, key: String) -> Item {
    Item::new(CommandRef::new(command), I18N.t(lang(), label).to_string()).key(key)
}

/// Groups of nodes with a separator between them.
fn separated(groups: Vec<Vec<Node>>) -> Vec<Node> {
    let mut out = Vec::new();
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            out.push(Node::Separator);
        }
        out.extend(group);
    }
    out
}

pub(crate) const CLIP_MENU: &[&[(&str, &str)]] = &[
    &[
        ("Cut", "edit.cut"),
        ("Copy", "edit.copy"),
        ("Paste Attributes…", "edit.pasteAttributes"),
        ("Remove Attributes…", "edit.removeAttributes"),
        ("Clear", "edit.clear"),
        ("Ripple Delete", "edit.rippleDelete"),
    ],
    &[("Edit Original", "edit.editOriginal"), ("Replace With Clip From Source Monitor", "clip.replaceFromSource")],
    &[
        ("Enable", "clip.enable"),
        ("Link", "clip.link"),
        ("Group", "clip.group"),
        ("Ungroup", "clip.ungroup"),
        ("Synchronize…", "clip.synchronize"),
        ("Merge Clips…", "clip.mergeClips"),
        ("Nest…", "clip.nest"),
        ("Make Subsequence", "sequence.makeSubsequence"),
        ("Reveal Nested Sequence", "sequence.revealNested"),
        ("Multi-Camera", "clip.multicam"),
    ],
    &[("Label", "edit.label")],
    &[("Add Marker", "markers.add")],
    &[("Speed/Duration…", "clip.speedDuration"), ("Scene Edit Detection…", "clip.sceneEditDetection")],
    &[
        ("Frame Hold Options…", "clip.frameHoldOptions"),
        ("Add Frame Hold", "clip.frameHold"),
        ("Insert Frame Hold Segment", "clip.insertFrameHoldSegment"),
        ("Field Options…", "clip.fieldOptions"),
        ("Scale to Frame Size", "clip.scaleToFrameSize"),
        ("Fit to frame", "clip.fitToFrame"),
        ("Fill frame", "clip.fillFrame"),
    ],
    &[("Reveal in Project", "clip.revealInProject"), ("Join Through Edits", "sequence.joinThroughEdits")],
];

/// The clip menu for the right-clicked `clip`, or for the time area away from the clips: every row of [`CLIP_MENU`]
/// acts on the selection.
fn clip_nodes(app: &FilmcraftApp, clip: Option<ClipId>) -> Vec<Node> {
    let selection = &app.session.state.selection;
    let picked: Vec<&TrackItem> =
        app.session.active_sequence().map(|seq| selection.iter().filter_map(|c| seq.find_item(*c).map(|(_, it)| it)).collect()).unwrap_or_default();
    let all_enabled = !picked.is_empty() && picked.iter().all(|it| it.enabled);
    // Unlink when any selected clip is linked, as the command and the Clip menu say (#1103)
    let linked = filmcraft_engine::commands::link_unlinks(&app.session, selection);
    let any = !selection.is_empty();
    let groups = CLIP_MENU
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|&(label, cmd)| match cmd {
                    "edit.label" => label_node(app, label, any),
                    "clip.multicam" => multicam_nodes(app, label, &picked),
                    _ => {
                        let key = format!("timeline.clipMenu.{cmd}");
                        let enabled = any && app.session.is_enabled(cmd);
                        let item = match cmd {
                            "clip.enable" => plain(cmd, label, key).check(all_enabled),
                            // One command links and unlinks, and leaves the right-clicked clip selected after an Unlink.
                            "clip.link" => {
                                let label = if linked { tl!("Unlink") } else { I18N.t(lang(), label) };
                                let command = match clip {
                                    Some(clip) => CommandRef::with_params("timeline.linkClip", json!({"clip": clip.0})),
                                    None => CommandRef::new(cmd),
                                };
                                Item::new(command, label.to_string()).key(key)
                            }
                            _ => plain(cmd, label, key),
                        };
                        Node::from(item.enabled(enabled))
                    }
                })
                .collect()
        })
        .collect();
    separated(groups)
}

/// Nest’s colour in the clip menu. Unlink and Link take those of the Hide Slider and Unhide Slider rows.
const NEST: egui::Color32 = egui::Color32::from_rgb(0x3d, 0x4a, 0x00);
const UNLINK: egui::Color32 = egui::Color32::from_rgb(0xf8, 0x7e, 0x7a);

/// Writes Nest and Unlink or Link of the clip menu just drawn (its shapes are those between `from` and `to`) in their
/// own colours, while they can be run: the menu's rows have no text colour of their own.
fn colour_rows(app: &FilmcraftApp, ui: &egui::Ui, from: egui::layers::ShapeIdx, to: egui::layers::ShapeIdx) {
    let selection = &app.session.state.selection;
    if selection.is_empty() {
        return;
    }
    let mut colours = Vec::new();
    if app.session.is_enabled("clip.nest") {
        colours.push((I18N.t(lang(), "Nest…").to_string(), NEST));
    }
    if app.session.is_enabled("clip.link") {
        if filmcraft_engine::commands::link_unlinks(&app.session, selection) {
            colours.push((tl!("Unlink").to_string(), UNLINK));
        } else {
            colours.push((I18N.t(lang(), "Link").to_string(), super::Tokens::for_dark(app.ui.dark).accent));
        }
    }
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|layers| {
        let list = layers.entry(layer);
        for index in from.0..to.0 {
            list.mutate_shape(egui::layers::ShapeIdx(index), |clipped| colour_text(&mut clipped.shape, &colours));
        }
    });
}

/// Gives each text in `shape` that reads as one of `colours` its colour.
fn colour_text(shape: &mut egui::Shape, colours: &[(String, egui::Color32)]) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| colour_text(shape, colours)),
        egui::Shape::Text(text) => {
            if let Some((_, colour)) = colours.iter().find(|(label, _)| text.galley.text() == label) {
                text.override_text_color = Some(*colour);
            }
        }
        _ => {}
    }
}

/// The Label submenu: the user's label names and colours, then the custom colours.
fn label_node(app: &FilmcraftApp, label: &str, enabled: bool) -> Node {
    let prefs = &app.session.prefs.labels;
    let sel = &app.session.state.selection;
    let mut children: Vec<Node> = filmcraft_project::Label::ALL
        .into_iter()
        .map(|l| {
            Node::from(
                Item::new(CommandRef::with_params("edit.label", json!({"label": l.name()})), crate::panels::labels::menu_name(prefs, l))
                    .swatch(crate::panels::labels::rgba(prefs, l, None))
                    .key(format!("timeline.clipMenu.label.{}", l.name())),
            )
        })
        .collect();
    let params = json!({"clips": sel.iter().map(|id| id.0).collect::<Vec<_>>(), "items": [], "sequence": app.session.state.active_sequence.map(|id| id.0)});
    children.extend(crate::panels::custom_colors::items(app, &params, "timeline.clipMenu.label"));
    Node::submenu(I18N.t(lang(), label).to_string(), children).keyed("timeline.clipMenu.edit.label").enabled(enabled)
}

/// The Multi-Camera submenu: Enable, Flatten, and the cameras of the first selected nested sequence.
fn multicam_nodes(app: &FilmcraftApp, label: &str, picked: &[&TrackItem]) -> Node {
    let nests: Vec<&TrackItem> = picked.iter().copied().filter(|it| app.session.project.sequence(it.item).is_some()).collect();
    let enabled = !nests.is_empty() && nests.iter().all(|it| it.multicam.is_some_and(|m| m.enabled));
    let cameras: Vec<(usize, String)> = nests
        .first()
        .and_then(|it| app.session.project.sequence(it.item))
        .map(|q| q.cameras().video_angles().map(|(i, c)| (i, c.name.clone())).collect())
        .unwrap_or_default();
    let shown = nests.first().and_then(|it| it.multicam).filter(|m| m.enabled).map(|m| m.angle as usize);
    let row = |cmd: &str, text: &str| plain(cmd, text, format!("timeline.clipMenu.{cmd}")).enabled(app.session.is_enabled(cmd));
    let mut children = vec![Node::from(row("clip.multicamEnable", "Enable").check(enabled)), Node::from(row("clip.multicamFlatten", "Flatten"))];
    if enabled && !cameras.is_empty() {
        children.push(Node::Separator);
        let clips: Vec<u64> = nests.iter().map(|it| it.id.0).collect();
        for (angle, name) in cameras {
            children.push(Node::from(
                Item::new(CommandRef::with_params("multicam.switchAngle", json!({"angle": angle, "clips": clips})), name)
                    .radio(shown == Some(angle))
                    .key(format!("timeline.clipMenu.multicam.camera.{angle}")),
            ));
        }
    }
    Node::submenu(I18N.t(lang(), label).to_string(), children).keyed("timeline.clipMenu.clip.multicam").enabled(!nests.is_empty())
}

/// The cut right-clicked on a track (#219): the clip ending there and the clip starting there,
/// either missing at the ends of a gap. Its menu offers the edit point's trim types, Apply Default
/// Transitions and Join Through Edits, like Premiere's edit point menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditPointTarget {
    /// The clip ending at the cut.
    pub left: Option<ClipId>,
    /// The clip starting at the cut.
    pub right: Option<ClipId>,
}

impl EditPointTarget {
    pub(super) fn at(seq: &Sequence, track: TrackId, clip: ClipId, edge: filmcraft_edit::Edge) -> Option<Self> {
        let tr = seq.track(track)?;
        let it = tr.item(clip)?;
        Some(match edge {
            filmcraft_edit::Edge::Out => Self { left: Some(clip), right: tr.items.iter().find(|x| x.start == it.end()).map(|x| x.id) },
            filmcraft_edit::Edge::In => Self { left: tr.items.iter().find(|x| x.end() == it.start).map(|x| x.id), right: Some(clip) },
        })
    }
}

/// The edit point menu's trim types: label, id (`timeline.editPointMenu.<id>`), trim kind, and
/// which side of the cut it selects (the incoming clip's In or the outgoing clip's Out).
pub(crate) const EDIT_POINT_TYPES: &[(&str, &str, &str, filmcraft_edit::Edge)] = &[
    ("Ripple Trim In", "rippleIn", "ripple", filmcraft_edit::Edge::In),
    ("Ripple Trim Out", "rippleOut", "ripple", filmcraft_edit::Edge::Out),
    ("Roll Edit", "roll", "roll", filmcraft_edit::Edge::Out),
    ("Trim In", "trimIn", "trim", filmcraft_edit::Edge::In),
    ("Trim Out", "trimOut", "trim", filmcraft_edit::Edge::Out),
];

/// The edit point context menu (#219).
fn edit_point_nodes(app: &FilmcraftApp, target: EditPointTarget) -> Vec<Node> {
    let selected = app.session.state.edit_points.first().copied();
    let types = EDIT_POINT_TYPES
        .iter()
        .map(|&(label, id, kind, edge)| {
            let clip = match edge {
                filmcraft_edit::Edge::In => target.right,
                filmcraft_edit::Edge::Out => target.left,
            };
            // a roll needs a clip on both sides of the cut
            let clip = clip.filter(|_| kind != "roll" || (target.left.is_some() && target.right.is_some()));
            let out = edge == filmcraft_edit::Edge::Out;
            let current = selected.is_some_and(|ep| Some(ep.clip) == clip && ep.out == out && serde_json::to_value(ep.kind).ok() == Some(json!(kind)));
            let params = clip.map_or_else(|| json!({}), |c| json!({"clip": c.0, "edge": if out { "out" } else { "in" }, "kind": kind}));
            Node::from(
                Item::new(CommandRef::with_params("trim.selectEditPoint", params), I18N.t(lang(), label).to_string())
                    .enabled(clip.is_some())
                    .check(current)
                    .key(format!("timeline.editPointMenu.{id}")),
            )
        })
        .collect();
    // only this cut (and its linked partners), and only when it is a through edit
    let through = app
        .session
        .active_sequence()
        .is_some_and(|seq| filmcraft_edit::through::through_edits(seq).iter().any(|e| Some(e.left) == target.left && Some(e.right) == target.right));
    let cut = match (target.left, target.right) {
        (Some(left), Some(right)) => json!({"cut": [left.0, right.0]}),
        _ => json!({}),
    };
    let apply = plain("trim.applyDefaultTransition", "Apply Default Transitions", "timeline.editPointMenu.applyDefaultTransitions".into())
        .enabled(app.session.is_enabled("trim.applyDefaultTransition"));
    let join = Item::new(CommandRef::with_params("sequence.joinThroughEdits", cut), tl!("Join Through Edits").to_string())
        .enabled(through)
        .key("timeline.editPointMenu.joinThroughEdits");
    separated(vec![types, vec![Node::from(apply), Node::from(join)]])
}

/// The menu of a right-clicked ruler (not on a marker): the In and Out points and the marker, at
/// the playhead. Groups of (label, command id); automation ids `timeline.rulerMenu.<command>`.
const RULER_MENU: &[&[(&str, &str)]] = &[
    &[("Mark In", "markers.markIn"), ("Mark Out", "markers.markOut"), ("Mark Clip", "markers.markClip"), ("Mark Selection", "markers.markSelection")],
    &[("Go to In", "markers.goToIn"), ("Go to Out", "markers.goToOut")],
    &[("Clear In", "markers.clearIn"), ("Clear Out", "markers.clearOut"), ("Clear In and Out", "markers.clearInOut")],
    &[("Add Marker", "markers.add")],
];

fn ruler_nodes(app: &FilmcraftApp) -> Vec<Node> {
    let groups = RULER_MENU
        .iter()
        .map(|group| {
            group.iter().map(|&(label, cmd)| Node::from(plain(cmd, label, format!("timeline.rulerMenu.{cmd}")).enabled(app.session.is_enabled(cmd)))).collect()
        })
        .collect();
    separated(groups)
}

/// The menu of a right-clicked Timeline marker (automation ids `timeline.markerMenu.<command>`);
/// the marker is under the playhead, where Clear Selected Marker looks for it (#695).
fn marker_nodes(app: &FilmcraftApp, marker: MarkerId) -> Vec<Node> {
    let marker = app.session.active_sequence().and_then(|q| q.markers.iter().find(|m| m.id == marker));
    let owned = match (marker, crate::panels::marker_properties::Owner::current(app, false)) {
        (Some(marker), Some(owner)) => crate::panels::marker_menu::owned_nodes(app, marker, owner, "timeline.markerMenu"),
        _ => Vec::new(),
    };
    let clear = [("Clear Selected Marker", "markers.clearCurrent"), ("Clear Markers", "markers.clearAll")]
        .into_iter()
        .map(|(label, cmd)| {
            Node::from(
                Item::new(CommandRef::with_params(cmd, json!({"target": "program"})), I18N.t(lang(), label).to_string())
                    .key(format!("timeline.markerMenu.{cmd}")),
            )
        })
        .collect();
    if owned.is_empty() { clear } else { separated(vec![owned, clear]) }
}

/// The menu of a right-clicked track header: add or delete tracks here, or through the dialogs of
/// Sequence ▸ Add Tracks… / Delete Tracks… (#1117). With no track (the header column's room) only the dialogs.
/// Automation ids `timeline.track.<V1|A1…>.menu.<item>`, or `timeline.tracks.menu.<item>` with no track.
fn track_menu(app: &FilmcraftApp, track: Option<TrackId>) -> Vec<Node> {
    if let Some(nodes) = track.and_then(|id| caption_track_menu(app, id)) {
        return nodes;
    }
    let placed = track.and_then(|id| {
        let seq = app.session.active_sequence()?;
        let video = seq.video_tracks.iter().any(|t| t.id == id);
        Some((id, video, track_label(seq, id)?))
    });
    let item = |key: &str, text: &str, command: &str, params: serde_json::Value| {
        let key = match &placed {
            Some((_, _, label)) => format!("timeline.track.{label}.menu.{key}"),
            None => format!("timeline.tracks.menu.{key}"),
        };
        Node::from(Item::new(CommandRef::with_params(command, params), I18N.t(lang(), text).to_string()).enabled(app.session.is_enabled(command)).key(key))
    };
    let dialogs = |nodes: &mut Vec<Node>| {
        nodes.push(item("addTracks", "Add Tracks…", "sequence.addTracks", json!({})));
    };
    let Some((id, video, label)) = &placed else {
        let mut nodes = Vec::new();
        dialogs(&mut nodes);
        nodes.push(item("deleteTracks", "Delete Tracks…", "sequence.deleteTracks", json!({})));
        return nodes;
    };
    let after = if *video { json!({"video": 1, "audio": 0, "videoAfter": label}) } else { json!({"video": 0, "audio": 1, "audioAfter": label}) };
    let mut add = vec![item("addTrack", "Add Track", "sequence.addTracks", after)];
    dialogs(&mut add);
    let delete = vec![
        item("deleteTrack", "Delete Track", "sequence.deleteTrack", json!({"track": id.0})),
        item("deleteTracks", "Delete Tracks…", "sequence.deleteTracks", json!({})),
    ];
    separated(vec![add, delete])
}

/// The menu of a caption track's header: delete this track, or every empty caption track (greyed out while none is
/// empty). `None` when `track` is no caption track.
fn caption_track_menu(app: &FilmcraftApp, track: TrackId) -> Option<Vec<Node>> {
    let seq = app.session.active_sequence()?;
    let at = seq.caption_tracks.iter().position(|t| t.id == track)?;
    let label = format!("C{}", at + 1);
    let any_empty = seq.caption_tracks.iter().any(|t| t.captions.is_empty());
    let item = |key: &str, text: &str, command: &str, params: serde_json::Value, enabled: bool| {
        Node::from(
            Item::new(CommandRef::with_params(command, params), I18N.t(lang(), text).to_string())
                .enabled(enabled && app.session.is_enabled(command))
                .key(format!("timeline.captionTrack.{label}.menu.{key}")),
        )
    };
    Some(vec![
        item("delete", "Delete Caption Track", "captions.deleteTrack", json!({"track": track.0}), true),
        item("deleteEmpty", "Delete Empty Caption Tracks", "sequence.deleteTracks", json!({"captions": "empty"}), any_empty),
    ])
}

/// The menu of a right-clicked gap: Ripple Delete closes it, greyed out with the reason as its tooltip when the gap
/// can't close (a sync-locked track has a clip in the way, #2960).
fn gap_nodes(app: &FilmcraftApp) -> Vec<Node> {
    let why = filmcraft_engine::find_command("edit.rippleDelete").map_or(Ok(()), |c| (c.enabled)(&app.session)).err();
    let item = plain("edit.rippleDelete", "Ripple Delete", "timeline.gapMenu.edit.rippleDelete".into())
        .enabled(app.session.state.gap_selection.is_some() && why.is_none());
    vec![Node::from(match why {
        Some(why) => item.tooltip(why.to_string()),
        None => item,
    })]
}

/// Timeline Slider Settings, Track Slider Settings and the Unhide rows: the Timeline menus' last rows under a divider,
/// each only while its own sliders are hidden.
fn hidden_slider_rows(app: &mut FilmcraftApp, ui: &mut egui::Ui, below_rows: bool) {
    hidden_slider_rows_in(app, ui, below_rows);
}

/// The id salt of a row of the hidden sliders' rows. The menu draws its rows once to measure them and once to show them,
/// at different places: the salt follows the place, so the two drawings never share an id. (The rows are drawn straight in
/// the menu's body, not in a scope of their own, so each fills the menu's width as the rows above it do.)
pub(in crate::panels::timeline) fn placed_salt(ui: &egui::Ui, tag: &'static str) -> (&'static str, i32, i32) {
    let at = ui.cursor().min;
    (tag, at.x.round() as i32, at.y.round() as i32)
}

/// Hide or bring back the Mix row of the Timeline.
fn set_mix_hidden(app: &mut FilmcraftApp, hidden: bool) {
    app.session.state.timeline_ui.mix_track_hidden = hidden;
    app.session.project_view_changed();
}

fn hidden_slider_rows_in(app: &mut FilmcraftApp, ui: &mut egui::Ui, below_rows: bool) {
    let ctx = ui.ctx().clone();
    let unhide_bar = app.session.state.timeline_ui.zoom_bar_hidden;
    let unhide_tracks = app.session.state.timeline_ui.track_slider_hidden;
    let unhide_timer = super::scrollbars::timer_hidden(app, super::scrollbars::TimerHost::Timeline);
    let unhide_mix = app.session.state.timeline_ui.mix_track_hidden;
    if !(unhide_bar || unhide_tracks || unhide_timer || unhide_mix) {
        return;
    }
    if below_rows {
        ui.separator();
    }
    if unhide_bar {
        let row = MenuItem::new(tl!("Timeline Slider Settings")).id_salt(placed_salt(ui, "zoom-settings")).show(ui);
        let r = row.response.clone();
        app.auto.add("timeline.zoomBarSettings", r.rect, "Timeline Slider Settings");
        if row.ran {
            // the same settings popup as right-clicking the bar itself, in its default state
            super::scrollbars::zoombar_state_reset(&ctx);
            app.tl.zoombar_settings_pos = Some(r.rect.min);
            // the two settings menus are mutually exclusive
            app.tl.track_slider_settings_pos = None;
            ui.close();
        }
    }
    super::scrollbars::hidden_track_slider_settings_row(app, ui, &ctx);
    if unhide_bar {
        let row = MenuItem::new(tl!("Unhide Timeline Slider")).id_salt(placed_salt(ui, "zoom-unhide")).show(ui);
        app.auto.add("timeline.unhideZoomBar", row.response.rect, "Unhide Timeline Slider");
        if row.ran {
            super::set_zoombar_hidden(app, &ctx, false);
            ui.close();
        }
    }
    super::scrollbars::hidden_track_slider_unhide_row(app, ui, &ctx);
    if unhide_timer {
        let row = MenuItem::new(tl!("Unhide Timer")).id_salt(placed_salt(ui, "timer-unhide")).show(ui);
        app.auto.add("timeline.unhideTimer", row.response.rect, "Unhide Timer");
        if row.ran {
            super::scrollbars::set_timer_hidden(app, &ctx, super::scrollbars::TimerHost::Timeline, false);
            ui.close();
        }
    }
    if unhide_mix {
        let row = MenuItem::new(tl!("Unhide Mix Track")).id_salt(placed_salt(ui, "mix-unhide")).show(ui);
        app.auto.add("timeline.unhideMixTrack", row.response.rect, "Unhide Mix Track");
        if row.ran {
            set_mix_hidden(app, false);
            ui.close();
        }
    }
}
