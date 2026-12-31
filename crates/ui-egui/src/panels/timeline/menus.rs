use craft::keymap::CommandRef;
use craft::menu::{Item, Node};
use craft::timeline::ui::{ContextTarget, LineOwner, TimelineEdit};
use craft::timeline::{ClipEdge, TrimKind};
use craft::ui::contract::overlay::Anchor;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::menu::{Menu, MenuItem};

mod marker_popup;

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
    /// The frame the menu was first drawn in.
    since: Option<u64>,
}

impl Default for TimelineMenus {
    fn default() -> Self {
        Self { target: None, anchor: Anchor::Pointer, open: false, since: None }
    }
}

impl TimelineMenus {
    /// A menu about `target`, to open at `anchor`.
    fn opened(target: MenuTarget, anchor: Anchor) -> Self {
        Self { target: Some(target), anchor, open: true, since: None }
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
            // the stand-in row under the last audio track is no track: a click there is one on the room past them
            let past = track.is_some_and(|t| t.0 == super::model::FREE_ROW);
            let track = track.filter(|_| !past).map(|t| TrackId(t.0));
            let target = if past { &None } else { target };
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
    app.tl.menus = TimelineMenus::opened(target, anchor);
}

/// Opens the Timeline's menu (the clip menu, its rows off, with the hidden sliders' rows under it) at `point`: for a
/// click on the black line, where the widget's own divider handle takes the click and asks for no menu.
pub fn open_room_menu(app: &mut FilmcraftApp, point: egui::Pos2) {
    app.tl.menus = TimelineMenus::opened(MenuTarget::Clip(None), Anchor::Point(point));
}

/// Opens the ruler's menu at `point`: for a click on the Work Area Bar's band, which takes the click from the widget.
pub fn open_ruler_menu(app: &mut FilmcraftApp, point: egui::Pos2) {
    app.tl.menus = TimelineMenus::opened(MenuTarget::Ruler, Anchor::Point(point));
}

/// Opens `marker`'s menu at `point`, with the playhead moved to it: for the compact pins, which FilmCraft draws itself.
pub(super) fn open_marker_menu(app: &mut FilmcraftApp, marker: MarkerId, start: Tick, point: egui::Pos2) {
    // Clear Selected Marker looks for the marker under the playhead (#695).
    app.session.set_playhead(start.max(Tick::ZERO));
    app.tl.menus = TimelineMenus::opened(MenuTarget::Marker(marker), Anchor::Point(point));
}

/// Opens the menu of `track`'s header, or of the header column, at `point`: for a click on the column FilmCraft draws.
pub fn open_track_menu(app: &mut FilmcraftApp, track: Option<TrackId>, point: egui::Pos2) {
    app.tl.menus = TimelineMenus::opened(MenuTarget::Track(track), Anchor::Point(point));
}

/// Opens the Mix row's menu at `point`: Hide Track, with the hidden rows under it.
pub fn open_mix_menu(app: &mut FilmcraftApp, point: egui::Pos2) {
    app.tl.menus = TimelineMenus::opened(MenuTarget::MixTrack, Anchor::Point(point));
}

/// The menu a secondary click on `target` opens, after the selection steps the click implies; `None` when the click
/// opens nothing here.
fn context_target(app: &mut FilmcraftApp, track: Option<TrackId>, target: Option<&ContextTarget>) -> Option<MenuTarget> {
    let Some(target) = target else { return Some(MenuTarget::Track(track)) };
    // Where no menu opens by itself (an empty stretch of a track, past the last clip, empty room) the Timeline's menu
    // still opens, so a right click works anywhere on the Timeline: the clip menu with its rows disabled, as the room
    // offers it, and the hidden sliders' rows under it while a slider is hidden.
    // A captions track has its own short menu there, as the Mix row does.
    let empty_stretch = |app: &FilmcraftApp| match track.filter(|id| caption_track(app, *id).is_some()) {
        Some(captions) => Some(MenuTarget::Track(Some(captions))),
        None => Some(MenuTarget::Clip(None)),
    };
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
    if let MenuTarget::Marker(marker) = target {
        let since = *app.tl.menus.since.get_or_insert(ui.ctx().cumulative_frame_nr());
        if !marker_popup::show(app, ui, marker, &anchor, since) {
            app.tl.menus = TimelineMenus::default();
            super::scrollbars::close_color_picker(ui.ctx());
        }
        return;
    }
    let mut open = app.tl.menus.open;
    let nodes = if open { nodes_for(app, &target) } else { Vec::new() };
    // the header column's menus end in Customize..., which the time area's do not offer
    let on_header = !matches!(anchor, Anchor::Point(point) if app.tl.layout.as_ref().is_some_and(|l| l.content.contains(point)));
    let captions = match target {
        MenuTarget::Track(Some(track)) => caption_track(app, track),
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
        if let Some(caption) = &captions {
            caption_rows(app, ui, caption);
        }
        if target == MenuTarget::Ruler {
            super::ruler_markers::remember_menu_width(ui);
        }
        // every Timeline context menu offers the hidden parts' rows that belong to where it was opened
        let offered = match target {
            MenuTarget::Ruler => HiddenRows::Ruler,
            MenuTarget::Track(_) | MenuTarget::MixTrack if on_header => HiddenRows::Header,
            _ => HiddenRows::All,
        };
        let on_column = on_header && matches!(target, MenuTarget::Track(_) | MenuTarget::MixTrack);
        hidden_rows(app, ui, offered, mix || captions.is_some() || !nodes.is_empty(), on_column);
    });
    app.tl.menus.open = open;
    if !open {
        app.tl.menus.target = None;
    }
}

/// The way to the Customize window: in the header column's menus, and in every Timeline menu while the column is
/// `gone`, when it is the way to bring the column back.
fn customize_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, gone: bool) {
    let label = if gone { tl!("Customize Track Headings...") } else { tl!("Customize...") };
    let row = MenuItem::new(label).id_salt(placed_salt(ui, "headers-customize")).show(ui);
    app.auto.add("timeline.headers.menu.customize", row.response.rect, "Customize");
    if row.ran {
        app.tl.headers.customize = true;
        ui.close();
    }
}

fn nodes_for(app: &FilmcraftApp, target: &MenuTarget) -> Vec<Node> {
    match target {
        MenuTarget::Clip(clip) => clip_nodes(app, *clip),
        MenuTarget::EditPoint(point) => edit_point_nodes(app, *point),
        MenuTarget::Gap => gap_nodes(app),
        MenuTarget::MixTrack => Vec::new(),
        MenuTarget::Ruler => ruler_nodes(app),
        MenuTarget::Marker(_) => Vec::new(),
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

/// Unlink’s colour in the clip menu, that of the Hide Slider row. Link and Nest take that of Unhide Slider.
const UNLINK: egui::Color32 = egui::Color32::from_rgb(0xf8, 0x7e, 0x7a);

/// Writes Nest and Unlink or Link of the clip menu just drawn (its shapes are those between `from` and `to`) in their
/// own colours, while they can be run: the menu's rows have no text colour of their own.
fn colour_rows(app: &FilmcraftApp, ui: &egui::Ui, from: egui::layers::ShapeIdx, to: egui::layers::ShapeIdx) {
    let selection = &app.session.state.selection;
    if selection.is_empty() {
        return;
    }
    let unhide = super::Tokens::for_dark(app.ui.dark).accent;
    let mut colours = Vec::new();
    if app.session.is_enabled("clip.nest") {
        colours.push((I18N.t(lang(), "Nest…").to_string(), unhide));
    }
    if app.session.is_enabled("clip.link") {
        if filmcraft_engine::commands::link_unlinks(&app.session, selection) {
            colours.push((tl!("Unlink").to_string(), UNLINK));
        } else {
            colours.push((I18N.t(lang(), "Link").to_string(), unhide));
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

/// The menu of a right-clicked track header: add or delete tracks here, or through the dialogs of
/// Sequence ▸ Add Tracks… / Delete Tracks… (#1117). With no track (the header column's room) only the dialogs.
/// Automation ids `timeline.track.<V1|A1…>.menu.<item>`, or `timeline.tracks.menu.<item>` with no track.
fn track_menu(app: &FilmcraftApp, track: Option<TrackId>) -> Vec<Node> {
    // a captions track's menu has rows of its own, which change the view and run no command
    if track.is_some_and(|id| caption_track(app, id).is_some()) {
        return Vec::new();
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

/// A captions track as its menu needs it: its id, its label (`C1`) and the ids of the sequence's empty caption
/// tracks.
struct CaptionTrack {
    track: TrackId,
    label: String,
    empty: Vec<u64>,
}

/// The captions track `track`; `None` when it is none.
fn caption_track(app: &FilmcraftApp, track: TrackId) -> Option<CaptionTrack> {
    let seq = app.session.active_sequence()?;
    let at = seq.caption_tracks.iter().position(|t| t.id == track)?;
    let hidden = &app.session.state.timeline_ui.hidden_caption_tracks;
    let empty = seq.caption_tracks.iter().filter(|t| t.captions.is_empty() && !hidden.contains(&t.id.0)).map(|t| t.id.0).collect();
    Some(CaptionTrack { track, label: format!("C{}", at + 1), empty })
}

/// Takes the caption tracks `tracks` off the Timeline; the sequence keeps them.
fn hide_captions(app: &mut FilmcraftApp, tracks: &[u64]) {
    let hidden = &mut app.session.state.timeline_ui.hidden_caption_tracks;
    for track in tracks {
        if !hidden.contains(track) {
            hidden.push(*track);
        }
    }
    app.session.project_view_changed();
}

/// Hide Track and Hide Empty Tracks (greyed out while no shown track is empty) of a captions track's menu.
fn caption_rows(app: &mut FilmcraftApp, ui: &mut egui::Ui, caption: &CaptionTrack) {
    let label = &caption.label;
    let row = MenuItem::new(tl!("Hide Track")).id_salt(placed_salt(ui, "caption-hide")).show(ui);
    app.auto.add(&format!("timeline.captionTrack.{label}.menu.hide"), row.response.rect, "Hide Track");
    if row.ran {
        hide_captions(app, &[caption.track.0]);
        ui.close();
    }
    let row = MenuItem::new(tl!("Hide Empty Tracks")).id_salt(placed_salt(ui, "caption-hide-empty")).enabled(!caption.empty.is_empty()).show(ui);
    app.auto.add(&format!("timeline.captionTrack.{label}.menu.hideEmpty"), row.response.rect, "Hide Empty Tracks");
    if row.ran {
        hide_captions(app, &caption.empty);
        ui.close();
    }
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

/// Which of the hidden parts' rows a Timeline menu offers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HiddenRows {
    /// The sliders' rows and every Unhide row: the menus of the tracks' area.
    All,
    /// Unhide Timer, Unhide Mix Track and Unhide Captions Track: the track headers' menus.
    Header,
    /// Unhide Timer alone: the ruler's menus.
    Ruler,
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
    app.session.state.timeline_ui.set_mix_track_shown(!hidden);
    app.session.project_view_changed();
}

/// The Timeline menus' last rows under a divider: Timeline Slider Settings, Track Slider Settings and the Unhide rows,
/// each only while its own part is hidden and where `offered` has it, and Customize (`on_column`: in the header column's
/// menus, also while the column shows). Customize stands under the sliders' settings in the tracks' area, else last.
fn hidden_rows(app: &mut FilmcraftApp, ui: &mut egui::Ui, offered: HiddenRows, below_rows: bool, on_column: bool) {
    let ctx = ui.ctx().clone();
    let sliders = offered == HiddenRows::All;
    let unhide_bar = sliders && app.session.state.timeline_ui.zoom_bar_hidden;
    let unhide_tracks = sliders && app.session.state.timeline_ui.track_slider_hidden;
    let unhide_timer = super::scrollbars::timer_hidden(app, super::scrollbars::TimerHost::Timeline);
    let tracks = &app.session.state.timeline_ui;
    let unhide_mix = offered != HiddenRows::Ruler && tracks.mix_track_hidden && !tracks.mix_track_shown;
    let unhide_captions = offered != HiddenRows::Ruler && super::model::captions_off(app);
    let gone = super::headers::gone(app);
    let customize = gone || on_column;
    if !(unhide_bar || unhide_tracks || unhide_timer || unhide_mix || unhide_captions || customize) {
        return;
    }
    if below_rows {
        ui.separator();
    }
    if unhide_bar {
        let row = MenuItem::new(tl!("Timeline Slider Settings...")).id_salt(placed_salt(ui, "zoom-settings")).show(ui);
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
    if unhide_tracks {
        super::scrollbars::hidden_track_slider_settings_row(app, ui, &ctx);
    }
    if customize && offered == HiddenRows::All {
        customize_row(app, ui, gone);
    }
    if unhide_bar {
        let row = MenuItem::new(tl!("Unhide Timeline Slider")).id_salt(placed_salt(ui, "zoom-unhide")).show(ui);
        app.auto.add("timeline.unhideZoomBar", row.response.rect, "Unhide Timeline Slider");
        if row.ran {
            super::set_zoombar_hidden(app, &ctx, false);
            ui.close();
        }
    }
    if unhide_tracks {
        super::scrollbars::hidden_track_slider_unhide_row(app, ui, &ctx);
    }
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
    if unhide_captions {
        let row = MenuItem::new(tl!("Unhide Captions Track")).id_salt(placed_salt(ui, "captions-unhide")).show(ui);
        app.auto.add("timeline.unhideCaptionsTrack", row.response.rect, "Unhide Captions Track");
        if row.ran {
            super::model::show_captions(app);
            app.session.project_view_changed();
            ui.close();
        }
    }
    if customize && offered != HiddenRows::All {
        customize_row(app, ui, gone);
    }
}
