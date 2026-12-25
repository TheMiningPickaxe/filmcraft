//! The track header column left of the time area: the line that makes it narrower, the Compact and Ultra Compact
//! looks FilmCraft draws itself once the line is past what the widget's own headers can do, the buttons a header
//! carries, and the Customize window that takes them off and puts them back.

use craft::behavior::IconId;
use craft::keymap::{Chord, Key, Mods};
use craft::theme::variant::{Emphasis, Tone};
use craft::timeline::TrackKind;
use craft::timeline::ui::{TimelineRow, TrackSwitch};
use craft::ui::contract::overlay::Anchor;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::menu::{Menu, MenuIcons, MenuItem};
use craft::ui::primitives::{Glyph, IconSpec, paint_icon};
use craft::ui::runtime::env::Env;
use craft::ui::style::{StyleCx, UiTokens, Variant};
use craft::ui::text::{FieldLook, NumberField};
use egui::{Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use filmcraft_project::mixer::{FADER_MAX_DB, FADER_MIN_DB, LANE_VOLUME, MASTER_STRIP};
use filmcraft_project::{Label, Sequence, TrackId};
use serde_json::json;

use super::scrollbars::{self, TimerHost, Tokens};
use super::toolbar::{self, ToolButton};
use crate::FilmcraftApp;

/// The widest the header column goes, and where it starts.
pub(crate) const FULL: f32 = 204.0;
/// The narrowest the widget's own headers go: past the microphone's right edge the column is FilmCraft's.
pub(super) const NATIVE_LEAST: f32 = 180.0;
/// The narrowest the column goes.
pub(crate) const LEAST: f32 = 70.0;
/// The column's width under each of the window's looks.
const COMPACT: f32 = 120.0;
const ULTRA: f32 = LEAST;

/// A toolbar button's size and its mark's, whatever the column's width: the buttons move, they do not shrink.
const SIDE: f32 = 24.0;
const ICON: f32 = 16.0;
/// The box behind a toolbar button or a switch that is on, and its corners.
pub(super) const BOX: Vec2 = vec2(20.0, 18.0);
pub(super) const CORNER: f32 = 2.0;
/// The least room between two toolbar buttons in one row.
const TOOL_GAP: f32 = 4.0;
/// The narrowest column whose six toolbar buttons still stand in one row; under it they stand in two rows of three.
const ROW_LEAST: f32 = 2.0 * 4.0 + 6.0 * SIDE + 5.0 * TOOL_GAP;
/// The width of a narrowed column's track button, whose halves are the source patch and the targeting switch.
const SPLIT_W: f32 = 34.0;
/// From the column's left edge to its first button, with the track colour strip and without it.
const STRIP_LEAD: f32 = 12.0;
const BARE_LEAD: f32 = 4.0;
/// The width of a column of the Classic look, and of the Compact one.
const CLASSIC_STEP: f32 = 24.0;
const COMPACT_STEP: f32 = 22.0;
/// How near a width where the column changes the dragged line catches on it.
const CATCH: f32 = 4.0;

/// How far above the first track the toolbar of a column `width` wide starts.
pub(super) fn toolbar_height(width: f32) -> f32 {
    if width >= ROW_LEAST { 32.0 } else { 40.0 }
}

/// What the track headers carry, which the Customize window takes off and puts back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Part {
    SourcePatch,
    Target,
    Lock,
    SyncLock,
    Output,
    Mute,
    Solo,
    Voiceover,
    Name,
    ColorStrip,
    MixLabel,
    MixTrack,
    CaptionsTrack,
}

impl Part {
    const ALL: [Self; 13] = [
        Self::SourcePatch,
        Self::Target,
        Self::Lock,
        Self::SyncLock,
        Self::Output,
        Self::Mute,
        Self::Solo,
        Self::Voiceover,
        Self::Name,
        Self::ColorStrip,
        Self::MixLabel,
        Self::MixTrack,
        Self::CaptionsTrack,
    ];

    /// What the settings and the automation ids call it.
    fn key(self) -> &'static str {
        match self {
            Self::SourcePatch => "sourcePatch",
            Self::Target => "target",
            Self::Lock => "locked",
            Self::SyncLock => "syncLock",
            Self::Output => "output",
            Self::Mute => "muted",
            Self::Solo => "solo",
            Self::Voiceover => "voiceover",
            Self::Name => "name",
            Self::ColorStrip => "colorStrip",
            Self::MixLabel => "mixLabel",
            Self::MixTrack => "mixTrack",
            Self::CaptionsTrack => "captionsTrack",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::SourcePatch => tl!("Source patch"),
            Self::Target => tl!("Track Targeting"),
            Self::Lock => tl!("Track Lock"),
            Self::SyncLock => tl!("Sync Lock"),
            Self::Output => tl!("Track Output"),
            Self::Mute => tl!("Mute Track"),
            Self::Solo => tl!("Solo Track"),
            Self::Voiceover => tl!("Voice-over Record"),
            Self::Name => tl!("Track Name"),
            Self::ColorStrip => tl!("Track Color Strip"),
            Self::MixLabel => tl!("Mix Label"),
            Self::MixTrack => tl!("Mix Track"),
            Self::CaptionsTrack => tl!("Captions Track"),
        }
    }

    /// The word under its tile in the button editor.
    fn short(self) -> &'static str {
        match self {
            Self::SourcePatch => tl!("Source"),
            Self::Target => tl!("Target"),
            Self::Lock => tl!("Lock"),
            Self::SyncLock => tl!("Sync"),
            Self::Output => tl!("Output"),
            Self::Mute => tl!("Mute"),
            Self::Solo => tl!("Solo"),
            Self::Voiceover => tl!("Voice"),
            Self::Name => tl!("Name"),
            Self::ColorStrip => tl!("Color"),
            Self::MixLabel => tl!("Label"),
            Self::MixTrack => tl!("Mix"),
            Self::CaptionsTrack => tl!("Captions"),
        }
    }
}

/// Whether the headers carry `part`.
pub(super) fn shows(app: &FilmcraftApp, part: Part) -> bool {
    let ui = &app.session.state.timeline_ui;
    match part {
        Part::MixTrack => !ui.mix_track_hidden,
        Part::CaptionsTrack => !ui.captions_hidden && app.session.active_sequence().is_some_and(|seq| !seq.caption_tracks.is_empty()),
        _ => !ui.header_hidden.iter().any(|key| key == part.key()),
    }
}

/// Takes `part` off the headers, or puts it back; `false` when it already was so.
fn apply_shown(app: &mut FilmcraftApp, part: Part, shown: bool) -> bool {
    if shows(app, part) == shown {
        return false;
    }
    match part {
        Part::MixTrack => app.session.state.timeline_ui.mix_track_hidden = !shown,
        Part::CaptionsTrack => {
            app.session.state.timeline_ui.captions_hidden = !shown;
            // as the display settings' switch does: a sequence with no captions track gets one
            if shown && app.session.active_sequence().is_some_and(|seq| seq.caption_tracks.is_empty()) {
                super::edits::exec(app, "captions.newTrack", json!({}));
            }
        }
        _ => {
            let hidden = &mut app.session.state.timeline_ui.header_hidden;
            if shown {
                hidden.retain(|key| key != part.key());
            } else {
                hidden.push(part.key().to_owned());
            }
        }
    }
    app.session.project_view_changed();
    true
}

/// [`apply_shown`] as a choice made in the Customize window, which its undo takes back.
fn set_shown(app: &mut FilmcraftApp, part: Part, shown: bool) {
    if apply_shown(app, part, shown) {
        app.tl.headers.undo.push((part, !shown));
    }
}

/// How many of `parts` the headers carry.
fn count(app: &FilmcraftApp, parts: &[Part]) -> f32 {
    parts.iter().filter(|part| shows(app, **part)).count() as f32
}

fn lead(app: &FilmcraftApp) -> f32 {
    if shows(app, Part::ColorStrip) { STRIP_LEAD } else { BARE_LEAD }
}

/// The narrowest column whose Classic look holds every button a track carries: the source patch, lock and track tile,
/// then the longest line of switches.
fn classic_least(app: &FilmcraftApp) -> f32 {
    let tiles = 1.0 + count(app, &[Part::SourcePatch, Part::Lock]);
    let video = count(app, &[Part::SyncLock, Part::Output]);
    let audio = count(app, &[Part::SyncLock, Part::Mute, Part::Solo, Part::Voiceover]);
    lead(app) + CLASSIC_STEP * (tiles + video.max(audio))
}

/// Where the Compact look's track button starts, from the column's left edge.
fn split_lead(app: &FilmcraftApp) -> f32 {
    if shows(app, Part::ColorStrip) { 6.0 } else { BARE_LEAD }
}

/// The narrowest column whose Compact look holds every switch beside its track button; under it they give way to the
/// drop-down menu. An audio track stands its sync lock apart and the rest two to a line.
fn compact_least(app: &FilmcraftApp) -> f32 {
    let video = count(app, &[Part::SyncLock, Part::Lock, Part::Output]);
    let audio = count(app, &[Part::SyncLock]) + count(app, &[Part::Lock, Part::Mute, Part::Solo, Part::Voiceover]).min(2.0);
    let columns = video.max(audio);
    if columns == 0.0 { LEAST } else { split_lead(app) + SPLIT_W + 14.0 + (columns - 1.0) * COMPACT_STEP + BOX.x / 2.0 + 2.0 }
}

/// How the column lays out its switches.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Look {
    Classic,
    Compact,
    Ultra,
}

fn look(app: &FilmcraftApp, width: f32) -> Look {
    if width >= classic_least(app) {
        Look::Classic
    } else if width >= compact_least(app) {
        Look::Compact
    } else {
        Look::Ultra
    }
}

/// What the column keeps between passes.
#[derive(Default)]
pub struct State {
    /// How wide the widget's own headers came out, while FilmCraft draws over their place.
    pub(super) native: Option<f32>,
    /// Where the line was taken, from the line to the pointer.
    grab: Option<f32>,
    /// The Customize window is open.
    pub(super) customize: bool,
    /// The track whose Ultra Compact drop-down is open, with its button.
    row_menu: Option<(u64, Rect)>,
    /// The button picked in the Customize window, which Delete takes off the headers.
    selected: Option<Part>,
    /// The button being dragged out of the window's button editor.
    dragging: Option<Part>,
    /// What the window's choices changed, each with what it was before, newest last: its undo.
    undo: Vec<(Part, bool)>,
    /// The track whose colour menu is open, with its strip.
    color_menu: Option<(u64, Rect)>,
}

/// One track's row: its height range and the part of it that shows.
#[derive(Clone, Copy)]
struct Row {
    track: u64,
    kind: TrackKind,
    top: f32,
    bottom: f32,
    shown: (f32, f32),
}

/// Where the column is drawn.
struct Column {
    left: f32,
    width: f32,
    top: f32,
    rows_top: f32,
    bottom: f32,
    look: Look,
    rows: Vec<Row>,
    mix: Option<Rect>,
    /// Takes clicks. The window's picture does not: it shows sample tracks.
    live: bool,
}

/// What a click on the column asked for, run after it is drawn.
enum Act {
    Switch(u64, TrackSwitch, bool),
    Voice(u64),
    VoiceSettings,
    Menu(Option<TrackId>, Pos2),
    Tool(ToolButton),
}

/// What a pass over the column leaves: what was asked for, and where each button of the track headers was drawn.
#[derive(Default)]
struct Drawn {
    acts: Vec<Act>,
    spots: Vec<(Part, Rect)>,
}

fn rows_of(rows: &[TimelineRow]) -> Vec<Row> {
    rows.iter().map(|r| Row { track: r.track.0, kind: r.kind, top: r.rect.min.y, bottom: r.rect.max.y, shown: (r.visible.min.y, r.visible.max.y) }).collect()
}

/// What the widget's pass left for the column: the shown rows, where they and the lanes start, and the Mix row.
pub(super) struct Widget<'a> {
    pub rows: &'a [TimelineRow],
    pub rows_top: f32,
    pub lanes: Option<f32>,
    pub mix: Option<Rect>,
}

/// Draws the column over the room at the panel's left while it is too narrow for the widget's own headers (`narrow`);
/// else only the Mix row's header, whose level the widget would set at the far end of the column.
pub(super) fn show(app: &mut FilmcraftApp, ui: &mut Ui, panel: Rect, widget: Widget<'_>, narrow: bool) {
    let Widget { rows, rows_top, lanes, mix } = widget;
    let width = match lanes {
        Some(lanes) if !narrow => lanes - panel.min.x,
        _ => app.ui.timeline.header_w.clamp(LEAST, FULL),
    };
    let rows = rows_of(rows);
    let column = Column { left: panel.min.x, width, top: panel.min.y, rows_top, bottom: panel.max.y, look: look(app, width), rows, mix, live: true };
    let ctx = ui.ctx().clone();
    if !narrow {
        if let Some(mix) = mix
            && let Some(seq_id) = app.session.state.active_sequence
            && let Some(seq) = app.session.project.clone().sequence(seq_id)
        {
            // takes the pointer from the widget's own level under it
            let rect = Rect::from_min_max(pos2(column.left, mix.min.y), pos2(column.left + width, mix.max.y));
            ui.interact(rect, egui::Id::unique("timeline-header-mix-cover"), Sense::click_and_drag());
            mix_row(app, ui, &column, Some(seq), mix, &mut Vec::new());
        }
        return;
    }
    let drawn = draw(app, ui, &column);
    for act in drawn.acts {
        match act {
            Act::Switch(track, switch, value) => {
                let exclusive = ctx.input(|i| i.modifiers.alt);
                super::edits::switch_track(app, craft::timeline::TrackId(track), switch, value, exclusive);
            }
            Act::Voice(track) => {
                crate::panels::voiceover::on_action(app, &ctx, TrackId(track), craft::timeline::ActionId::new("voiceover"));
            }
            Act::VoiceSettings => {
                crate::panels::voiceover::on_action(app, &ctx, TrackId(0), craft::timeline::ActionId::new("voiceover.settings"));
            }
            Act::Menu(track, at) => super::menus::open_track_menu(app, track, at),
            Act::Tool(button) => toolbar::press(app, &ctx, button),
        }
    }
}

/// The line between the column and the time area: dragged left the column narrows, dragged right it widens up to where
/// it started, catching on each width where the column changes, and a double click puts it back there. A right click
/// over the widget's own header block opens the header column's menu.
pub(super) fn line(app: &mut FilmcraftApp, ui: &mut Ui, panel: Rect, lane_left: f32, rows_top: f32, narrow: bool) {
    let ctx = ui.ctx().clone();
    let width = app.ui.timeline.header_w.clamp(LEAST, FULL);
    let x = if narrow { panel.min.x + width } else { lane_left };
    let handle = Rect::from_min_max(pos2(x - 5.0, panel.min.y), pos2(x, panel.max.y));
    let response = ui.interact(handle, egui::Id::unique("timeline-header-line"), Sense::click_and_drag());
    app.auto.add("timeline.headerLine", handle, tl!("Track header width"));
    if response.hovered() || response.dragged() {
        scrollbars::slider_cursor(&ctx, CursorIcon::ResizeHorizontal);
    }
    if response.drag_started_by(egui::PointerButton::Primary) {
        app.tl.headers.grab = ctx.input(|i| i.pointer.press_origin()).map(|p| p.x - (panel.min.x + width.min(x - panel.min.x)));
    }
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(grab) = app.tl.headers.grab
        && let Some(pointer) = ctx.input(|i| i.pointer.latest_pos())
    {
        let to = (pointer.x - grab - panel.min.x).clamp(LEAST, FULL);
        // each the narrowest width before something changes to the left of the line
        let points = [
            Some(FULL),
            Some(app.tl.headers.native.unwrap_or(NATIVE_LEAST).max(NATIVE_LEAST)),
            Some(classic_least(app)).filter(|least| *least < NATIVE_LEAST),
            Some(ROW_LEAST),
            scrollbars::large_timer_reach(&ctx).map(f32::ceil),
            Some(compact_least(app)).filter(|least| *least < classic_least(app)),
        ];
        let caught = points.into_iter().flatten().filter(|p| (to - p).abs() <= CATCH).min_by(|a, b| (to - a).abs().total_cmp(&(to - b).abs()));
        app.ui.timeline.header_w = caught.unwrap_or_else(|| to.round());
        ctx.request_repaint();
    }
    if response.double_clicked() {
        app.ui.timeline.header_w = FULL;
        ctx.request_repaint();
    }
    if !narrow {
        let secondary = ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary).then(|| i.pointer.interact_pos()).flatten());
        let timecode = crate::control::keyed_rect(&ctx, "timeline.timecode").ok();
        let head = Rect::from_min_max(panel.min, pos2(x, rows_top));
        if let Some(at) =
            secondary.filter(|p| head.contains(*p) && timecode.is_none_or(|t| !t.expand(16.0).contains(*p)) && ctx.layer_id_at(*p) == Some(ui.layer_id()))
        {
            super::menus::open_track_menu(app, None, at);
        }
    }
}

/// The column: its background, the timer, the toolbar, one header per shown track and the Mix row.
fn draw(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column) -> Drawn {
    let mut out = Drawn::default();
    let t = Tokens::for_dark(app.ui.dark);
    let area = Rect::from_min_max(pos2(c.left, c.top), pos2(c.left + c.width, c.bottom));
    ui.painter().rect_filled(area, 0.0, t.panel_bg);
    if c.live {
        // under everything else: takes the presses the controls do not, so none reaches what lies under the column
        ui.interact(area, egui::Id::unique("timeline-header-column"), Sense::click_and_drag());
        timer(app, ui, c);
    }
    tools(app, ui, c, &mut out.acts);
    let project = app.session.project.clone();
    let seq = app.session.state.active_sequence.and_then(|id| project.sequence(id));
    // the Mix row lies over what of the last tracks reaches under it
    let floor = c.mix.map_or(c.bottom, |mix| mix.min.y.min(c.bottom));
    for row in &c.rows {
        let shown = Rect::from_min_max(pos2(c.left, row.shown.0.max(c.rows_top)), pos2(c.left + c.width, row.shown.1.min(floor)));
        if shown.height() <= 0.5 {
            continue;
        }
        // the window's picture shows sample tracks, whatever the sequence holds
        let switches = if c.live { seq.and_then(|seq| switches(app, seq, *row)) } else { Some(sample(app, row.kind)) };
        let Some(switches) = switches else { continue };
        if row.kind == TrackKind::Caption {
            out.spots.push((Part::CaptionsTrack, shown));
        }
        let drawn = out.spots.len();
        track(app, ui, c, &switches, *row, shown, &mut out);
        for (_, spot) in out.spots.iter_mut().skip(drawn) {
            *spot = spot.intersect(shown);
        }
        if !c.live {
            // the lines between the tracks, and the heavier one between video and audio
            let bottom = pos2(c.left, row.bottom);
            let height = if row.kind == TrackKind::Video { 4.0 } else { 1.33 };
            let top = if row.kind == TrackKind::Video { bottom.y } else { bottom.y - height };
            ui.painter().rect_filled(Rect::from_min_size(pos2(c.left, top), vec2(c.width, height)), 0.0, super::sliders::DIVIDER_FILL);
        }
    }
    if let Some(mix) = c.mix {
        out.spots.push((Part::MixTrack, Rect::from_min_max(pos2(c.left, mix.min.y), pos2(c.left + c.width, mix.max.y))));
        mix_row(app, ui, c, seq, mix, &mut out.spots);
    }
    if c.live {
        color_menu(app, ui, c);
    }
    if c.live
        && let Some(at) = right_click(ui, c, area, scrollbars::timer_hidden(app, TimerHost::Timeline))
    {
        // the microphone has a right click of its own
        if !out.acts.iter().any(|act| matches!(act, Act::VoiceSettings)) {
            let row = c.rows.iter().find(|row| at.y >= row.shown.0.max(c.rows_top) && at.y < row.shown.1);
            out.acts.push(Act::Menu(row.map(|row| TrackId(row.track)), at));
        }
    }
    // the line beside the time area
    let x = c.left + c.width - 0.7;
    ui.painter().line_segment([pos2(x, c.top), pos2(x, c.bottom)], Stroke::new(1.33, Color32::from_gray(if app.ui.dark { 0x2b } else { 0xc8 })));
    out
}

/// Where a right click on the column asks for its menu: anywhere on it, its switches included, but not on the timer
/// (which has its own menu) or the Mix row (whose menu the panel opens).
fn right_click(ui: &Ui, c: &Column, area: Rect, timer_hidden: bool) -> Option<Pos2> {
    let at = ui.ctx().input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary).then(|| i.pointer.interact_pos()).flatten())?;
    let timer = !timer_hidden && at.y < c.rows_top - toolbar_height(c.width);
    let mix = c.mix.is_some_and(|mix| mix.contains(at));
    (area.contains(at) && !timer && !mix && ui.ctx().layer_id_at(at) == Some(ui.layer_id())).then_some(at)
}

/// The playhead's time at the top of the column: large while the column holds it and its cog, else small; none while
/// the timer is hidden.
fn timer(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column) {
    if scrollbars::timer_hidden(app, TimerHost::Timeline) {
        return;
    }
    let large = !scrollbars::timer_minimized(app, TimerHost::Timeline) && scrollbars::large_timer_reach(ui.ctx()).is_some_and(|reach| c.width >= reach.ceil());
    if large {
        scrollbars::column_timer(app, ui, pos2(c.left, c.top));
        return;
    }
    // the head is short under the small readout: it sits just over the toolbar
    let y = (c.rows_top - toolbar_height(c.width) - 13.5).min(c.top + 6.0).max(c.top + 1.0);
    let at = pos2(c.left + if c.look == Look::Ultra { 4.0 } else { 8.0 }, y);
    let band = scrollbars::compact_readout(app, ui, at);
    // no room for the cog at the narrowest: a right click on the readout still opens its menu
    let cog = band.right() + 11.0 <= c.left + c.width;
    scrollbars::timer_menu(app, ui, TimerHost::Timeline, band, true, cog);
}

/// A small control of the column: hit in `rect`, named and reachable by keyboard while the column is live. Under the
/// pointer its own box `face` lights up.
fn control(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, id: &str, (rect, face): (Rect, Rect), label: &str, on: Option<bool>) -> Option<Response> {
    if !c.live {
        return None;
    }
    let response = ui.interact(rect, egui::Id::unique(("timeline-header", id)), Sense::click());
    response.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, true, label),
    });
    app.auto.add_response(id, &response, label);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(face, CORNER, Color32::from_white_alpha(22));
    }
    Some(response.on_hover_text(label))
}

/// Paints the set icon `name` in `rect`, faded when off.
fn icon(ui: &Ui, painter: &Painter, rect: Rect, name: &'static str, lit: bool) {
    let env = Env::of(ui);
    let mut painter = painter.clone();
    if !lit {
        painter.multiply_opacity(0.4);
    }
    paint_icon(&painter, &env.tokens, craft::i18n::Direction::Ltr, rect, &IconSpec::svg(IconId::new(name)));
}

/// The fill and ink of a switch tile, as the widget's own headers paint them: neutral while off; while on, the tone of
/// what it switches.
fn tile_colors(ui: &Ui, on: Option<Tone>) -> (Color32, Color32) {
    let env = Env::of(ui);
    let cx = StyleCx::of_env(ui.ctx(), &env);
    let variant = on.map_or(Variant::look(Emphasis::Filled, Tone::Neutral), |tone| Variant::look(Emphasis::Solid, tone));
    let look = cx.with_variant(variant).variant_look();
    (look.fill.off.rest.egui(), look.text.off.rest.egui())
}

/// A filled tile with `text` in `colors` (fill, ink).
fn tile(painter: &Painter, rect: Rect, text: &str, (fill, ink): (Color32, Color32)) {
    painter.rect_filled(rect, CORNER, fill);
    let size = (rect.height() - 2.0).clamp(7.0, 11.0);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(size), ink);
}

/// The fill of a captions track's badge, the colour its clips take.
fn caption_color(ui: &Ui) -> Color32 {
    let env = Env::of(ui);
    let cx = StyleCx::of_env(ui.ctx(), &env);
    cx.color(cx.tokens.color.data.clip_caption).egui()
}

/// The fill behind a toolbar button that is on, as the widget's own toolbar paints it.
fn toolbar_on(ui: &Ui) -> Color32 {
    let env = Env::of(ui);
    let cx = StyleCx::of_env(ui.ctx(), &env);
    cx.color(cx.tokens.color.state.pressed).egui()
}

/// The toolbar's six buttons: one row while they fit, else two rows of three with the display settings bottom right.
fn tools(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, acts: &mut Vec<Act>) {
    let t = Tokens::for_dark(app.ui.dark);
    let nest = !app.session.state.sequences_as_clips;
    let snap = app.session.state.snapping;
    let linked = app.session.state.linked_selection;
    let seq = app.session.state.active_sequence.map_or(0, |id| id.0);
    let one_row = c.width >= ROW_LEAST;
    let first = c.rows_top - toolbar_height(c.width);
    let place = |at: u8| {
        if one_row {
            // where the widget's own buttons stand at the width where it takes over, then drawn together
            let pad = ((c.width - 6.0 * SIDE - 5.0 * TOOL_GAP) / 2.0).clamp(4.0, 8.0);
            let gap = (c.width - 2.0 * pad - 6.0 * SIDE) / 5.0;
            let center = pos2(c.left + pad + f32::from(at) * (SIDE + gap) + SIDE / 2.0, first + SIDE / 2.0);
            Rect::from_center_size(center, vec2(SIDE, SIDE))
        } else {
            let cell = ((c.width - 2.0) / 3.0).min(30.0);
            let start = c.left + (c.width - cell * 3.0) / 2.0;
            let center = pos2(start + cell * (f32::from(at % 3) + 0.5), first + f32::from(at / 3) * 20.0 + 10.0);
            Rect::from_center_size(center, vec2(cell.min(SIDE), 20.0))
        }
    };
    let buttons: [(u8, &str, &str, Option<bool>); 6] = [
        (0, "timeline.toggle.nest", tl!("Insert and overwrite sequences as nests or individual clips"), Some(nest)),
        (1, "timeline.toggle.snap", tl!("Snap in Timeline"), Some(snap)),
        (2, "timeline.toggle.linked", tl!("Linked Selection"), Some(linked)),
        (3, "timeline.toggle.marker", tl!("Add Marker"), None),
        (4, "timeline.toggle.length", tl!("Add or reset Timeline length."), None),
        (5, "timeline.toggle.settings", tl!("Timeline Display Settings"), None),
    ];
    let mut openers: [Option<Response>; 2] = [None, None];
    for (at, id, label, on) in buttons {
        let rect = place(at);
        let face = Rect::from_center_size(rect.center(), BOX);
        if on == Some(true) {
            ui.painter().rect_filled(face, CORNER, toolbar_on(ui));
        }
        let response = control(app, ui, c, id, (rect, face), label, on);
        let inner = Rect::from_center_size(rect.center(), vec2(ICON, ICON));
        match at {
            0 => toolbar::paint_nest_mark(ui.painter(), rect.center(), t.text),
            1 => icon(ui, ui.painter(), inner, "snap", snap),
            2 => icon(ui, ui.painter(), inner, "linked_selection", linked),
            3 => icon(ui, ui.painter(), inner, "marker", true),
            4 => toolbar::paint_plus(ui.painter(), rect.center(), t.text),
            _ => icon(ui, ui.painter(), inner, "wrench", true),
        }
        match (at, response) {
            (0..=3, Some(r)) if r.clicked() => {
                acts.push(Act::Tool([ToolButton::Nest, ToolButton::Snap, ToolButton::Linked, ToolButton::Marker][usize::from(at)]))
            }
            (4, r) => openers[0] = r,
            (5, r) => openers[1] = r,
            _ => {}
        }
    }
    if let [Some(length), Some(settings)] = &openers {
        toolbar::popups(app, ui, length, settings, false, seq);
    }
}

/// A small downward mark: a drop-down.
fn chevron(painter: &Painter, at: Pos2, color: Color32) {
    painter.line_segment([at + vec2(-3.0, -1.5), at + vec2(0.0, 1.5)], Stroke::new(1.3, color));
    painter.line_segment([at + vec2(0.0, 1.5), at + vec2(3.0, -1.5)], Stroke::new(1.3, color));
}

/// What a track's switches show; a switch taken off the headers is none.
struct Switches {
    label: String,
    name: Option<String>,
    color: Option<Color32>,
    locked: Option<bool>,
    sync: Option<bool>,
    output: Option<bool>,
    muted: Option<bool>,
    solo: Option<bool>,
    targeted: Option<bool>,
    patched: Option<bool>,
    recording: Option<bool>,
}

fn label_color(app: &FilmcraftApp, label: Label) -> Color32 {
    let c = crate::panels::labels::rgba(&app.session.prefs.labels, label, None);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(c.r), byte(c.g), byte(c.b))
}

/// The switches of a track of `kind` in the state given by `patch` (the label, the name, the colour and whether it is a
/// destination and targeted), less what was taken off the headers.
fn switches_of(app: &FilmcraftApp, kind: TrackKind, label: String, name: String, color: Option<Color32>) -> Switches {
    let kept = |part: Part| shows(app, part);
    let (video, audio) = (kind == TrackKind::Video, kind == TrackKind::Audio);
    let caption = kind == TrackKind::Caption;
    Switches {
        label,
        name: kept(Part::Name).then_some(name),
        color: color.filter(|_| kept(Part::ColorStrip)),
        locked: kept(Part::Lock).then_some(false),
        sync: (!caption && kept(Part::SyncLock)).then_some(true),
        output: (!audio && kept(Part::Output)).then_some(true),
        muted: (audio && kept(Part::Mute)).then_some(false),
        solo: (audio && kept(Part::Solo)).then_some(false),
        targeted: (!caption && kept(Part::Target)).then_some(true),
        patched: ((video || audio) && kept(Part::SourcePatch)).then_some(true),
        recording: (audio && kept(Part::Voiceover)).then_some(false),
    }
}

/// The sample track of `kind` in the window's picture.
fn sample(app: &FilmcraftApp, kind: TrackKind) -> Switches {
    let (label, name, color) = match kind {
        TrackKind::Video => ("V1", tl!("Video 1"), Some(label_color(app, Label::ALL[0]))),
        TrackKind::Caption => ("C1", tl!("Subtitles"), None),
        _ => ("A1", tl!("Audio 1"), Some(label_color(app, Label::ALL[1]))),
    };
    switches_of(app, kind, label.to_owned(), name.to_owned(), color)
}

fn switches(app: &FilmcraftApp, seq: &Sequence, row: Row) -> Option<Switches> {
    let id = TrackId(row.track);
    if let Some(at) = seq.caption_tracks.iter().position(|t| t.id == id) {
        let track = &seq.caption_tracks[at];
        let mut s = switches_of(app, TrackKind::Caption, format!("C{}", at + 1), track.name.clone(), None);
        s.locked = s.locked.map(|_| track.locked);
        s.output = s.output.map(|_| track.enabled);
        return Some(s);
    }
    let track = seq.track(id)?;
    let targeting = app.session.targeting();
    let dest = if row.kind == TrackKind::Video { targeting.video_dest } else { targeting.audio_dest };
    let color = track.label.map(|label| label_color(app, label));
    let mut s = switches_of(app, row.kind, super::model::track_label(seq, id)?, track.name.clone(), color);
    s.locked = s.locked.map(|_| track.locked);
    s.sync = s.sync.map(|_| track.sync_lock);
    s.output = s.output.map(|_| track.enabled);
    s.muted = s.muted.map(|_| track.muted);
    s.solo = s.solo.map(|_| track.solo);
    s.targeted = s.targeted.map(|_| targeting.targeted.contains(&id));
    s.patched = s.patched.map(|_| dest == Some(id));
    s.recording = s.recording.map(|_| crate::panels::voiceover::track_action(app, id).and_then(|a| a.on) == Some(true));
    Some(s)
}

/// A narrowed column's track button: the left half is the source patch, the right half the targeting switch, each lit
/// while on. With one of the two taken off the headers, the other has the whole button.
fn split_button(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, rect: Rect, s: &Switches, track: u64, out: &mut Drawn) {
    let t = Tokens::for_dark(app.ui.dark);
    let painter = ui.painter().clone();
    let halves: Vec<(Part, TrackSwitch, bool)> = [(Part::SourcePatch, TrackSwitch::SourcePatch, s.patched), (Part::Target, TrackSwitch::Targeted, s.targeted)]
        .into_iter()
        .filter_map(|(part, switch, on)| Some((part, switch, on?)))
        .collect();
    let off = tile_colors(ui, None);
    if halves.is_empty() {
        tile(&painter, rect, &s.label, off);
        return;
    }
    let wide = rect.width() / halves.len() as f32;
    let font = FontId::proportional((rect.height() - 2.0).clamp(7.0, 11.0));
    for (at, (part, _, on)) in halves.iter().copied().enumerate() {
        let half = Rect::from_min_size(pos2(rect.left() + at as f32 * wide, rect.top()), vec2(wide, rect.height()));
        // the whole button, showing through this half of it only
        painter.with_clip_rect(half.intersect(painter.clip_rect())).rect_filled(rect, CORNER, if on { t.accent } else { off.0 });
        out.spots.push((part, half));
    }
    if halves.len() == 2 {
        // the halves are parted by a line above and below the label, and joined by grey where the label crosses
        let x = painter.round_to_pixel_center(rect.center().x);
        let line = |top: f32, bottom: f32| Rect::from_x_y_ranges(x - 0.75..=x + 0.75, top..=bottom);
        let middle = rect.center().y;
        let (above, below) = ((middle - 8.0).max(rect.top()), (middle + 8.0).min(rect.bottom()));
        painter.rect_filled(line(rect.top(), above), 0.0, t.panel_bg);
        painter.rect_filled(line(above, below), 0.0, off.0);
        painter.rect_filled(line(below, rect.bottom()), 0.0, t.panel_bg);
    }
    let lit = halves.iter().any(|&(_, _, on)| on);
    painter.text(rect.center(), Align2::CENTER_CENTER, &s.label, font, if lit { Color32::WHITE } else { off.1 });
    for (at, (part, switch, on)) in halves.iter().copied().enumerate() {
        let half = Rect::from_min_size(pos2(rect.left() + at as f32 * wide, rect.top()), vec2(wide, rect.height()));
        let (key, label) = match part {
            Part::SourcePatch => ("sourcePatch", tl!("Source patch")),
            _ => ("target", tl!("Toggle track targeting")),
        };
        if control(app, ui, c, &format!("timeline.track.{}.{key}", s.label), (half, half), label, Some(on)).is_some_and(|r| r.clicked()) {
            out.acts.push(Act::Switch(track, switch, !on));
        }
    }
}

/// Writes the track's name on its second line in `room`, if it fits; where it stands.
fn track_name(painter: &Painter, name: &str, room: Rect, color: Color32) -> Option<Rect> {
    let middle = room.top() + 38.0;
    let name = painter.layout_no_wrap(name.to_owned(), FontId::proportional(11.0), color);
    if room.left() + name.size().x > room.right() || middle + 6.0 > room.bottom() {
        return None;
    }
    let corner = pos2(room.left(), middle - name.size().y / 2.0);
    let rect = Rect::from_min_size(corner, name.size());
    painter.galley(corner, name, color);
    Some(rect)
}

/// The track colour strip at the column's left edge: a click on it opens the colour menu, as on the widget's headers.
fn color_strip(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, out: &mut Drawn) {
    if !shows(app, Part::ColorStrip) {
        return;
    }
    let strip = Rect::from_min_max(pos2(c.left, row.top), pos2(c.left + 4.0, row.bottom));
    out.spots.push((Part::ColorStrip, strip.with_max_x(c.left + 8.0)));
    if let Some(color) = s.color {
        ui.painter().rect_filled(strip, 0.0, color);
    }
    if !c.live || row.kind == TrackKind::Caption {
        return;
    }
    let label = tl!("Track color");
    let response = ui.interact(strip, egui::Id::unique(("timeline-header-color", row.track)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    app.auto.add_response(&format!("timeline.track.{}.color", s.label), &response, label);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(strip, 0.0, Color32::from_white_alpha(40));
    }
    if response.clicked() {
        app.tl.headers.color_menu = Some((row.track, strip));
        ui.ctx().request_repaint();
    }
}

/// The open colour menu of a track: none, then the labels.
fn color_menu(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column) {
    let Some((track, strip)) = app.tl.headers.color_menu else { return };
    let anchor = ui.interact(strip, egui::Id::unique("timeline-header-color-anchor"), Sense::hover());
    let current = app.session.active_sequence().and_then(|seq| seq.track(TrackId(track))).and_then(|t| t.label);
    let mut open = c.rows.iter().any(|row| row.track == track);
    let mut chosen = None;
    Menu::context(tl!("Track color"), &anchor).anchor(Anchor::Rect(strip)).open(Bind::bound(&mut open)).show(ui, |ui, _| {
        if MenuItem::new(tl!("None")).check(current.is_none()).show(ui).ran {
            chosen = Some("");
        }
        for label in Label::ALL {
            let prefs = &app.session.prefs.labels;
            let item = MenuItem::new(crate::panels::labels::menu_name(prefs, label)).swatch(crate::panels::labels::rgba(prefs, label, None));
            if item.check(current == Some(label)).show(ui).ran {
                chosen = Some(label.name());
            }
        }
    });
    if let Some(name) = chosen {
        super::edits::exec(app, "timeline.setTrack", json!({"track": track, "label": name}));
    }
    if !open || chosen.is_some() {
        app.tl.headers.color_menu = None;
    }
}

/// One track's header inside `shown`.
fn track(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, shown: Rect, out: &mut Drawn) {
    let t = Tokens::for_dark(app.ui.dark);
    let key = |part: &str| format!("timeline.track.{}.{part}", s.label);
    let saved = ui.clip_rect();
    ui.set_clip_rect(saved.intersect(shown));
    let painter = ui.painter().clone();
    let (x, top, bottom) = (c.left, row.top, row.bottom);
    let height = bottom - top;
    let cy = (top + bottom) / 2.0;
    color_strip(app, ui, c, s, row, out);
    let tall = |left: f32, width: f32| Rect::from_min_max(pos2(left, top + 3.0), pos2(left + width, (bottom - 3.0).max(top + 4.0)));
    let caption = row.kind == TrackKind::Caption;
    match c.look {
        Look::Ultra => {
            let button = tall(x + split_lead(app), SPLIT_W);
            if caption {
                tile(&painter, button, &s.label, (caption_color(ui), Color32::WHITE));
            } else {
                split_button(app, ui, c, button, s, row.track, out);
            }
            let side = height.clamp(10.0, 20.0);
            let button = Rect::from_center_size(pos2(x + split_lead(app) + SPLIT_W + 15.0, cy), vec2(side + 2.0, side));
            painter.rect_filled(button, CORNER, tile_colors(ui, None).0);
            chevron(&painter, button.center(), t.text);
            row_menu(app, ui, c, row, s, button, &mut out.acts);
        }
        Look::Compact | Look::Classic => {
            // where each switch stands (lock, sync lock, output, mute, solo, microphone), and the Classic name
            let (cells, name_x) = if c.look == Look::Classic {
                // as the widget's headers do, each column closes up where one before it was taken off
                let line = top + (height / 2.0).min(14.0);
                let mut at = x + lead(app);
                if caption {
                    let badge = Rect::from_center_size(pos2(at + 12.0, cy), vec2(CLASSIC_STEP, BOX.y));
                    tile(&painter, badge, &s.label, (caption_color(ui), Color32::WHITE));
                    at += CLASSIC_STEP;
                } else if shows(app, Part::SourcePatch) {
                    if let Some(on) = s.patched {
                        // an unpatched track's slot stays empty, and a click there still patches it
                        let rect = tall(at, CLASSIC_STEP);
                        if on {
                            tile(&painter, rect, &s.label, (t.accent, Color32::WHITE));
                        }
                        out.spots.push((Part::SourcePatch, rect));
                        if control(app, ui, c, &key("sourcePatch"), (rect, rect), tl!("Source patch"), Some(on)).is_some_and(|r| r.clicked()) {
                            out.acts.push(Act::Switch(row.track, TrackSwitch::SourcePatch, !on));
                        }
                    }
                    at += CLASSIC_STEP;
                }
                let mut next = |held: bool, y: f32| {
                    held.then(|| {
                        let cell = Rect::from_center_size(pos2(at + 12.0, y), BOX);
                        at += CLASSIC_STEP;
                        cell
                    })
                };
                let lock = next(s.locked.is_some(), cy);
                if !caption {
                    let rect = tall(at, CLASSIC_STEP);
                    let colors = if s.targeted == Some(true) { (t.accent, Color32::WHITE) } else { tile_colors(ui, None) };
                    tile(&painter, rect, &s.label, colors);
                    if let Some(on) = s.targeted {
                        out.spots.push((Part::Target, rect));
                        if control(app, ui, c, &key("target"), (rect, rect), tl!("Toggle track targeting"), Some(on)).is_some_and(|r| r.clicked()) {
                            out.acts.push(Act::Switch(row.track, TrackSwitch::Targeted, !on));
                        }
                    }
                    at += CLASSIC_STEP;
                }
                let name_x = at + 2.0;
                let mut next = |held: Option<bool>| {
                    held.map(|_| {
                        let cell = Rect::from_center_size(pos2(at + 12.0, line), BOX);
                        at += CLASSIC_STEP;
                        cell
                    })
                };
                ([lock, next(s.sync), next(s.output), next(s.muted), next(s.solo), next(s.recording)], Some(name_x))
            } else {
                let button = tall(x + split_lead(app), SPLIT_W);
                if caption {
                    tile(&painter, button, &s.label, (caption_color(ui), Color32::WHITE));
                } else {
                    split_button(app, ui, c, button, s, row.track, out);
                }
                // the switches close up where one was taken off
                let first = x + split_lead(app) + SPLIT_W + 14.0;
                let square =
                    |column: usize, center_y: f32, high: f32| Rect::from_center_size(pos2(first + column as f32 * COMPACT_STEP, center_y), vec2(BOX.x, high));
                let one = (height - 4.0).clamp(8.0, BOX.y);
                let two = ((height - 2.0) / 2.0).clamp(8.0, BOX.y);
                let mut cells = [None; 6];
                if row.kind == TrackKind::Audio {
                    let mut column = 0;
                    if s.sync.is_some() {
                        cells[1] = Some(square(column, cy, one));
                        column += 1;
                    }
                    let others: Vec<usize> =
                        [(0, s.locked), (3, s.muted), (4, s.solo), (5, s.recording)].iter().filter_map(|(at, on)| on.map(|_| *at)).collect();
                    for (at, cell) in others.iter().enumerate() {
                        cells[*cell] = Some(if others.len() > 2 {
                            square(column + at % 2, cy + if at < 2 { -two / 2.0 - 0.5 } else { two / 2.0 + 0.5 }, two)
                        } else {
                            square(column + at, cy, one)
                        });
                    }
                } else {
                    let held = [(1, s.sync), (0, s.locked), (2, s.output)].into_iter().filter_map(|(at, on)| on.map(|_| at));
                    for (column, cell) in held.enumerate() {
                        cells[cell] = Some(square(column, cy, one));
                    }
                }
                (cells, None)
            };
            draw_switches(app, ui, c, s, row, cells, out);
            // the name, in the Classic picture only: a narrower column does without
            if let (Some(name_x), Some(name)) = (name_x, &s.name) {
                let room = Rect::from_min_max(pos2(name_x, top), pos2(x + c.width - 2.0, bottom));
                out.spots.extend(track_name(&painter, name, room, t.text_dim).map(|rect| (Part::Name, rect)));
            }
        }
    }
    ui.set_clip_rect(saved);
}

/// A narrowed or classic column's switches, each in its cell (lock, sync lock, output, mute, solo, microphone).
fn draw_switches(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, cells: [Option<Rect>; 6], out: &mut Drawn) {
    let painter = ui.painter().clone();
    let key = |part: &str| format!("timeline.track.{}.{part}", s.label);
    let [lock, sync, output, mute, solo, mic] = cells;
    let inner = |rect: Rect| Rect::from_center_size(rect.center(), Vec2::splat(rect.height().min(ICON)));
    if let (Some(on), Some(cell)) = (s.locked, lock) {
        icon(ui, &painter, inner(cell), if on { "lock" } else { "track_lock_open" }, true);
        out.spots.push((Part::Lock, cell));
        if control(app, ui, c, &key("locked"), (cell, cell), tl!("Toggle Track Lock"), Some(on)).is_some_and(|r| r.clicked()) {
            out.acts.push(Act::Switch(row.track, TrackSwitch::Locked, !on));
        }
    }
    if let (Some(on), Some(cell)) = (s.sync, sync) {
        icon(ui, &painter, inner(cell), "track_sync_lock", on);
        out.spots.push((Part::SyncLock, cell));
        if control(app, ui, c, &key("syncLock"), (cell, cell), tl!("Toggle Sync Lock"), Some(on)).is_some_and(|r| r.clicked()) {
            out.acts.push(Act::Switch(row.track, TrackSwitch::SyncLock, !on));
        }
    }
    if let (Some(on), Some(cell)) = (s.output, output) {
        icon(ui, &painter, inner(cell), if on { "eye" } else { "eye_off" }, true);
        out.spots.push((Part::Output, cell));
        if control(app, ui, c, &key("enabled"), (cell, cell), tl!("Toggle Track Output"), Some(on)).is_some_and(|r| r.clicked()) {
            out.acts.push(Act::Switch(row.track, TrackSwitch::Enabled, !on));
        }
    }
    if let (Some(on), Some(cell)) = (s.muted, mute) {
        tile(&painter, cell, "M", tile_colors(ui, on.then_some(Tone::Good)));
        out.spots.push((Part::Mute, cell));
        if control(app, ui, c, &key("muted"), (cell, cell), tl!("Mute Track"), Some(on)).is_some_and(|r| r.clicked()) {
            out.acts.push(Act::Switch(row.track, TrackSwitch::Muted, !on));
        }
    }
    if let (Some(on), Some(cell)) = (s.solo, solo) {
        tile(&painter, cell, "S", tile_colors(ui, on.then_some(Tone::Warn)));
        out.spots.push((Part::Solo, cell));
        if control(app, ui, c, &key("solo"), (cell, cell), tl!("Solo Track"), Some(on)).is_some_and(|r| r.clicked()) {
            out.acts.push(Act::Switch(row.track, TrackSwitch::Solo, !on));
        }
    }
    if let (Some(on), Some(cell)) = (s.recording, mic) {
        if on {
            painter.rect_filled(cell, CORNER, tile_colors(ui, Some(Tone::Bad)).0);
        }
        icon(ui, &painter, inner(cell), "track_mic", true);
        out.spots.push((Part::Voiceover, cell));
        if let Some(r) = control(app, ui, c, &key("voiceover"), (cell, cell), tl!("Voice-over Record"), Some(on)) {
            if r.clicked() {
                out.acts.push(Act::Voice(row.track));
            }
            if r.secondary_clicked() {
                out.acts.push(Act::VoiceSettings);
            }
        }
    }
}

/// The symbol of a switch that has no icon of the set: the half of the track button, or its letter.
#[derive(Clone, Copy, PartialEq, Eq, Debug, craft::ui::contract::MemoProps)]
enum RowMark {
    Source,
    Target,
    Mute,
    Solo,
}

impl Glyph for RowMark {
    fn paint(&self, painter: &Painter, _tokens: &UiTokens, rect: Rect, color: Color32, _mirrored: bool) {
        let letter = |text: &str| {
            painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(rect.height() * 0.9), color);
        };
        let square = rect.shrink(rect.height() * 0.12);
        let half = |half: Rect| {
            painter.rect_stroke(square, CORNER, Stroke::new(1.2, color), StrokeKind::Inside);
            painter.rect_filled(half, 1.0, color);
        };
        match self {
            Self::Source => half(square.with_max_x(square.center().x)),
            Self::Target => half(square.with_min_x(square.center().x)),
            Self::Mute => letter("M"),
            Self::Solo => letter("S"),
        }
    }
}

/// The drop-down of an Ultra Compact track: every switch the track has, each by its symbol, on a lighter grey while on.
fn row_menu(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, row: Row, s: &Switches, button: Rect, acts: &mut Vec<Act>) {
    let track = row.track;
    let key = format!("timeline.track.{}.switches", s.label);
    let Some(response) = control(app, ui, c, &key, (button, button), tl!("Track switches"), None) else { return };
    if app.tl.headers.row_menu.is_some_and(|(open, _)| open == track) {
        let mut open = true;
        let mut chosen = None;
        let locked = s.locked == Some(true);
        let output = s.output == Some(true);
        let items: [(Option<bool>, Option<TrackSwitch>, &str, &str, IconSpec); 8] = [
            (s.patched, Some(TrackSwitch::SourcePatch), "sourcePatch", tl!("Source patch"), IconSpec::glyph(&RowMark::Source)),
            (s.targeted, Some(TrackSwitch::Targeted), "target", tl!("Track Targeting"), IconSpec::glyph(&RowMark::Target)),
            (s.locked, Some(TrackSwitch::Locked), "locked", tl!("Track Lock"), IconSpec::svg(IconId::new(if locked { "lock" } else { "track_lock_open" }))),
            (s.sync, Some(TrackSwitch::SyncLock), "syncLock", tl!("Sync Lock"), IconSpec::svg(IconId::new("track_sync_lock"))),
            (s.output, Some(TrackSwitch::Enabled), "enabled", tl!("Track Output"), IconSpec::svg(IconId::new(if output { "eye" } else { "eye_off" }))),
            (s.muted, Some(TrackSwitch::Muted), "muted", tl!("Mute Track"), IconSpec::glyph(&RowMark::Mute)),
            (s.solo, Some(TrackSwitch::Solo), "solo", tl!("Solo Track"), IconSpec::glyph(&RowMark::Solo)),
            (s.recording, None, "voiceover", tl!("Voice-over Record"), IconSpec::svg(IconId::new("track_mic"))),
        ];
        let lit = Env::of(ui).tokens.color.text.muted;
        craft::ui::runtime::env::with_env(
            ui,
            |scope| {
                scope.values.set(MenuIcons::Shown);
            },
            |ui| {
                Menu::context(tl!("Track switches"), &response).anchor(Anchor::Rect(button)).open(Bind::bound(&mut open)).show(ui, |ui, _| {
                    for (on, switch, part, label, symbol) in items.clone() {
                        let Some(on) = on else { continue };
                        let item = MenuItem::new(label.to_owned()).icon(symbol).automation_key(format!("timeline.track.{}.{part}", s.label));
                        let item = if on { item.tint(lit) } else { item };
                        let ran = item.show(ui);
                        ran.response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
                        if ran.ran {
                            chosen = Some(switch.map_or(Act::Voice(track), |switch| Act::Switch(track, switch, !on)));
                        }
                    }
                });
            },
        );
        if !open || chosen.is_some() {
            app.tl.headers.row_menu = None;
        }
        acts.extend(chosen);
    }
    if response.clicked() {
        let was = app.tl.headers.row_menu.is_some_and(|(open, _)| open == track);
        app.tl.headers.row_menu = (!was).then_some((track, button));
        ui.ctx().request_repaint();
    }
}

/// The Mix row: its name, while there is room for it, with the master volume right after it; without the name the
/// volume stands in the middle.
fn mix_row(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, seq: Option<&Sequence>, mix: Rect, spots: &mut Vec<(Part, Rect)>) {
    let t = Tokens::for_dark(app.ui.dark);
    let rect = Rect::from_min_max(pos2(c.left, mix.min.y), pos2(c.left + c.width, mix.max.y));
    ui.painter().rect_filled(rect, 0.0, t.panel_bg);
    // between the last track and the line along the top of the slider under the row
    let cy = rect.center().y - 1.0;
    let db = if c.live {
        let now = app.session.playhead();
        let live = app.session.previews.live.get(MASTER_STRIP, LANE_VOLUME).map(|o| o.value);
        let Some(db) = live.or_else(|| seq.map(|seq| seq.master_strip().lane_value(LANE_VOLUME, now))) else { return };
        db.max(FADER_MIN_DB)
    } else {
        0.0
    };
    let value = format!("{db:.1} dB");
    let text_w = |text: &str, size: f32| ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(size), t.text).size().x;
    // the room the longest level takes in the field, and the name before it
    let longest = text_w(&format!("{:.1} dB", FADER_MIN_DB), 13.0) + 8.0;
    let name = tl!("Mix:");
    let name_w = text_w(name, 11.0);
    let named = shows(app, Part::MixLabel) && c.width >= (6.0 + name_w + 3.0 + longest + 2.0).ceil();
    let left = if named {
        // where the widget sets the name at its narrowest, drawn in towards the edge as the column narrows
        let at = c.left + (c.width - 100.0).clamp(6.0, 18.0);
        let drawn = ui.painter().text(pos2(at, cy), Align2::LEFT_CENTER, name, FontId::proportional(11.0), t.text);
        spots.push((Part::MixLabel, drawn.expand(2.0)));
        at + name_w + 3.0
    } else {
        c.left + ((c.width - text_w(&value, 13.0)) / 2.0 - 4.0).max(2.0)
    };
    // the field sets its text a point lower than the name beside it
    let field = Rect::from_min_max(pos2(left, cy - 12.0), pos2((left + longest).min(rect.max.x - 2.0), cy + 10.0));
    if !c.live {
        ui.painter().text(pos2(left + 4.0, cy), Align2::LEFT_CENTER, value, FontId::proportional(13.0), t.hot_text);
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field).id_salt("timeline-header-mix"));
    child.set_clip_rect(child.clip_rect().intersect(rect));
    let out = NumberField::new(tl!("Mix"), Bind::given(Some(db)))
        .look(FieldLook::Inline)
        .range(FADER_MIN_DB..=FADER_MAX_DB)
        .step(0.1)
        .unit("dB")
        .automation_key("timeline.mix.volume")
        .show(&mut child);
    for event in out.edit.events.filter_map(|db| db.map(|db| db as f32)) {
        super::edits::master_volume(app, &event);
    }
}

/// The translucent orange of what the Customize window can take off and put back.
const ORANGE: Color32 = Color32::from_rgb(0xf5, 0x93, 0x2f);

/// The box round a button that can be customized, stronger while it is picked. `open` leaves out the side a half of a
/// split button shares with the other half, where the line would cut through their label: `Some(true)` the right side,
/// `Some(false)` the left.
fn orange_box(painter: &Painter, rect: Rect, picked: bool, open: Option<bool>) {
    painter.rect_filled(rect, 3.0, ORANGE.gamma_multiply(if picked { 0.38 } else { 0.14 }));
    let stroke = Stroke::new(if picked { 2.0 } else { 1.0 }, ORANGE.gamma_multiply(if picked { 1.0 } else { 0.55 }));
    let Some(right) = open else {
        painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
        return;
    };
    let edge = rect.shrink(stroke.width / 2.0);
    let (outer, inner) = if right { (edge.left(), rect.right()) } else { (edge.right(), rect.left()) };
    let points = vec![pos2(inner, edge.top()), pos2(outer, edge.top()), pos2(outer, edge.bottom()), pos2(inner, edge.bottom())];
    painter.add(egui::Shape::line(points, stroke));
}

/// The window's width inside its margins.
const WINDOW_W: f32 = FULL + 36.0;

/// The window's name across its whole width, with the close button in its corner; `false` once that is clicked.
fn title_bar(app: &mut FilmcraftApp, ui: &mut Ui) -> bool {
    let t = Tokens::for_dark(app.ui.dark);
    let (row, _) = ui.allocate_exact_size(vec2(WINDOW_W, 20.0), Sense::hover());
    ui.painter().text(row.center(), Align2::CENTER_CENTER, tl!("Track Header Settings"), Tokens::ui(12.5), t.text);
    let close = Rect::from_center_size(pos2(row.right() - 9.0, row.center().y), Vec2::splat(18.0));
    let response = ui.interact(close, egui::Id::unique("timeline-customize-close"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Close")));
    app.auto.add_response("timeline.customizeHeaders.close", &response, tl!("Close"));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(close, CORNER, Color32::from_white_alpha(22));
    }
    let (c, r) = (close.center(), 4.0);
    ui.painter().line_segment([c + vec2(-r, -r), c + vec2(r, r)], Stroke::new(1.3, t.text));
    ui.painter().line_segment([c + vec2(-r, r), c + vec2(r, -r)], Stroke::new(1.3, t.text));
    !response.on_hover_text(tl!("Close")).clicked()
}

/// The window's keys: Delete and Backspace take the picked button off, so they are not the Timeline's meanwhile, and
/// Undo takes back the window's last change.
fn window_keys(app: &mut FilmcraftApp, ctx: &egui::Context, id: egui::Id) {
    if let Some(part) = app.tl.headers.selected {
        for key in [Key::Delete, Key::Backspace] {
            let chord = Chord::new(Mods::NONE, key);
            if craft::ui::runtime::keys::take_claimed(ctx, id, chord) {
                set_shown(app, part, false);
                ctx.request_repaint();
            }
            craft::ui::runtime::keys::capture(ctx, id, chord);
        }
    }
    if !app.tl.headers.undo.is_empty() {
        let chord = Chord::new(Mods::CMD, Key::Z);
        if craft::ui::runtime::keys::take_claimed(ctx, id, chord)
            && let Some((part, shown)) = app.tl.headers.undo.pop()
        {
            apply_shown(app, part, shown);
            ctx.request_repaint();
        }
        craft::ui::runtime::keys::capture(ctx, id, chord);
    }
}

/// The Customize window: the three looks, a picture of the column whose buttons can be picked, and the button editor.
pub(super) fn window(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !app.tl.headers.customize {
        app.tl.headers.selected = None;
        app.tl.headers.dragging = None;
        app.tl.headers.undo.clear();
        return;
    }
    let id = egui::Id::unique("timeline-customize-headers");
    window_keys(app, ctx, id);
    let mut open = !crate::framework::take_window_cancel(ctx);
    let width = app.ui.timeline.header_w.clamp(LEAST, FULL);
    let shown = egui::Window::new(tl!("Track Header Settings"))
        .id(id)
        .title_bar(false)
        .collapsible(false)
        .auto_sized()
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.set_width(WINDOW_W);
            open &= title_bar(app, ui);
            let looks = [
                (tl!("Classic"), "classic", Look::Classic, 70.0),
                (tl!("Compact"), "compact", Look::Compact, 70.0),
                (tl!("Ultra Compact"), "ultraCompact", Look::Ultra, 100.0),
            ];
            if let Some(chosen) = super::ruler_markers::segments(app, ui, WINDOW_W, "timeline.customizeHeaders", look(app, width), &looks) {
                app.ui.timeline.header_w = match chosen {
                    Look::Classic => FULL,
                    Look::Compact => COMPACT.min(classic_least(app) - 1.0).max(compact_least(app)),
                    Look::Ultra => ULTRA,
                };
                ui.ctx().request_repaint();
            }
            let frame = picture(app, ui, width);
            button_editor(app, ui);
            drop_dragged(app, ui.ctx(), frame);
        });
    // a press anywhere else gives Delete back to the Timeline
    if let Some(window) = shown
        && app.tl.headers.dragging.is_none()
        && ctx.input(|i| i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| !window.response.rect.contains(p)))
    {
        app.tl.headers.selected = None;
    }
    app.tl.headers.customize = open;
}

/// The heights of the window's picture: its tracks, the captions track, the Mix row and the room around the toolbar.
const SAMPLE_TRACK: f32 = 70.0;
const SAMPLE_CAPTIONS: f32 = 26.0;
const SAMPLE_MIX: f32 = 29.0;

/// The column over one video and one audio track, whatever the sequence holds, in a border. Returns the border's rect.
fn picture(app: &mut FilmcraftApp, ui: &mut Ui, width: f32) -> Rect {
    let t = Tokens::for_dark(app.ui.dark);
    let head = toolbar_height(width) + 8.0;
    let captions = shows(app, Part::CaptionsTrack).then_some(SAMPLE_CAPTIONS);
    let mix = shows(app, Part::MixTrack).then_some(SAMPLE_MIX);
    let height = head + captions.unwrap_or(0.0) + 2.0 * SAMPLE_TRACK + 4.0 + mix.unwrap_or(0.0);
    let (space, _) = ui.allocate_exact_size(vec2(WINDOW_W, height + 10.0), Sense::hover());
    let frame = Rect::from_center_size(space.center(), vec2(width + 2.0, height + 2.0));
    let inside = frame.shrink(1.0);
    let mut rows = Vec::new();
    let mut y = inside.min.y + head;
    let tracks = [captions.map(|h| (TrackKind::Caption, h, 0.0)), Some((TrackKind::Video, SAMPLE_TRACK, 4.0)), Some((TrackKind::Audio, SAMPLE_TRACK, 0.0))];
    for (kind, high, under) in tracks.into_iter().flatten() {
        rows.push(Row { track: 0, kind, top: y, bottom: y + high, shown: (y, y + high) });
        y += high + under;
    }
    let column = Column {
        left: inside.min.x,
        width,
        top: inside.min.y,
        rows_top: inside.min.y + head,
        bottom: inside.max.y,
        look: look(app, width),
        rows,
        mix: mix.map(|high| Rect::from_min_size(pos2(inside.min.x, y), vec2(width, high))),
        live: false,
    };
    let saved = ui.clip_rect();
    ui.set_clip_rect(saved.intersect(inside));
    let spots = draw(app, ui, &column).spots;
    for (at, (part, rect)) in spots.into_iter().enumerate() {
        let rect = rect.intersect(inside);
        if rect.width() < 4.0 || rect.height() < 4.0 {
            continue;
        }
        let response = ui.interact(rect, egui::Id::unique(("timeline-customize-spot", at)), Sense::click());
        let picked = app.tl.headers.selected == Some(part);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, part.label()));
        app.auto.add(&format!("timeline.customizeHeaders.spot.{}.{at}", part.key()), rect, part.label());
        if response.clicked() {
            app.tl.headers.selected = Some(part);
            ui.ctx().request_repaint();
        }
        let picked = app.tl.headers.selected == Some(part);
        // a whole row is marked only while picked, so it does not wash out the buttons in it
        if matches!(part, Part::MixTrack | Part::CaptionsTrack) && !picked {
            continue;
        }
        // half of the split button of a narrowed column
        let half = column.look != Look::Classic && rect.width() < SPLIT_W - 1.0;
        let open = match part {
            Part::SourcePatch if half => Some(true),
            Part::Target if half => Some(false),
            _ => None,
        };
        orange_box(ui.painter(), rect, picked, open);
    }
    ui.set_clip_rect(saved);
    let over = app.tl.headers.dragging.is_some() && ui.ctx().input(|i| i.pointer.latest_pos().is_some_and(|p| frame.contains(p)));
    let border = if over { Stroke::new(2.0, ORANGE) } else { Stroke::new(1.0, t.switch_border) };
    ui.painter().rect_stroke(frame, 3.0, border, StrokeKind::Outside);
    app.auto.add("timeline.customizeHeaders.picture", frame, tl!("Track headers"));
    frame
}

/// The mark of `part` on a tile of the button editor, centred on `at`.
fn part_mark(ui: &Ui, painter: &Painter, t: &Tokens, part: Part, at: Pos2) {
    let square = Rect::from_center_size(at, vec2(18.0, 18.0));
    let letters = Rect::from_center_size(at, vec2(20.0, 17.0));
    let text = |text: &str, size: f32| {
        painter.text(at, Align2::CENTER_CENTER, text, FontId::proportional(size), t.text);
    };
    match part {
        Part::SourcePatch => {
            painter.rect_filled(letters, CORNER, t.separator);
            painter.with_clip_rect(letters.with_max_x(at.x).intersect(painter.clip_rect())).rect_filled(letters, CORNER, t.accent);
            text("V1", 10.0);
        }
        Part::Target => tile(painter, letters, "V1", (t.accent, Color32::WHITE)),
        Part::Lock => icon(ui, painter, square, "track_lock_open", true),
        Part::SyncLock => icon(ui, painter, square, "track_sync_lock", true),
        Part::Output => icon(ui, painter, square, "eye", true),
        Part::Mute => tile(painter, letters, "M", tile_colors(ui, None)),
        Part::Solo => tile(painter, letters, "S", tile_colors(ui, None)),
        Part::Voiceover => icon(ui, painter, square, "track_mic", true),
        Part::Name => text("Aa", 13.0),
        Part::ColorStrip => {
            let strip = Rect::from_center_size(at, vec2(6.0, 18.0));
            painter.rect_filled(strip, 0.0, ORANGE);
            painter.rect_filled(strip.with_min_y(at.y - 3.0).with_max_y(at.y + 3.0), 0.0, t.accent);
        }
        Part::MixLabel => text(tl!("Mix:"), 11.0),
        Part::MixTrack => text("dB", 12.0),
        Part::CaptionsTrack => tile(painter, letters, "C1", (caption_color(ui), Color32::WHITE)),
    }
}

/// Everything the headers can carry, five to a row: a click picks one for Delete, a double click takes it off or puts
/// it back, and a drag onto the picture puts it back.
fn button_editor(app: &mut FilmcraftApp, ui: &mut Ui) {
    const TILE: f32 = 42.0;
    const GAP: f32 = 5.0;
    let t = Tokens::for_dark(app.ui.dark);
    let rows = (Part::ALL.len() + 1).div_ceil(5);
    let height = 24.0 + rows as f32 * (TILE + GAP) + 32.0;
    let (card, _) = ui.allocate_exact_size(vec2(WINDOW_W, height), Sense::hover());
    ui.painter().rect_filled(card, 8.0, t.switch_border.gamma_multiply(0.18));
    ui.painter().text(pos2(card.center().x, card.top() + 13.0), Align2::CENTER_CENTER, tl!("Header buttons"), Tokens::ui(11.5), t.text);
    let left = card.center().x - (5.0 * TILE + 4.0 * GAP) / 2.0;
    let place =
        |at: usize| Rect::from_min_size(pos2(left + (at % 5) as f32 * (TILE + GAP), card.top() + 24.0 + (at / 5) as f32 * (TILE + GAP)), vec2(TILE, TILE));
    for (at, part) in Part::ALL.into_iter().enumerate() {
        let rect = place(at);
        let response = ui.interact(rect, egui::Id::unique(("timeline-customize-button", part.key())), Sense::click_and_drag());
        let on_header = shows(app, part);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on_header, part.label()));
        app.auto.add_response(&format!("timeline.customizeHeaders.buttons.{}", part.key()), &response, part.label());
        if response.clicked() {
            app.tl.headers.selected = Some(part);
        }
        if response.double_clicked() {
            set_shown(app, part, !on_header);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            app.tl.headers.dragging = Some(part);
            app.tl.headers.selected = Some(part);
        }
        if app.tl.headers.selected == Some(part) {
            orange_box(ui.painter(), rect, true, None);
        } else {
            let edge = if response.hovered() || response.has_focus() { t.text_faint } else { t.separator };
            ui.painter().rect_stroke(rect, CORNER, Stroke::new(1.0, edge), StrokeKind::Inside);
        }
        let mut painter = ui.painter().clone();
        if !on_header {
            painter.multiply_opacity(0.35);
        }
        part_mark(ui, &painter, &t, part, pos2(rect.center().x, rect.top() + 15.0));
        painter.text(pos2(rect.center().x, rect.bottom() - 9.0), Align2::CENTER_CENTER, part.short(), Tokens::ui(9.0), t.text);
        let tip = if on_header { part.label().to_owned() } else { tlf!("{name}: double-click to add it", name = part.label()) };
        response.on_hover_text(tip);
    }
    // the keyframe buttons cannot be put on a header yet, so they have no box
    let rect = place(Part::ALL.len());
    let response = ui.interact(rect, egui::Id::unique(("timeline-customize-button", "keyframes")), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, tl!("Keyframe Buttons")));
    app.auto.add_response("timeline.customizeHeaders.buttons.keyframes", &response, tl!("Keyframe Buttons"));
    ui.painter().rect_stroke(rect, CORNER, Stroke::new(1.0, t.separator), StrokeKind::Inside);
    keyframe_marks(ui.painter(), pos2(rect.center().x, rect.top() + 15.0), t.text_faint);
    ui.painter().text(pos2(rect.center().x, rect.bottom() - 9.0), Align2::CENTER_CENTER, tl!("Keys"), Tokens::ui(9.0), t.text_faint);
    response.on_hover_text(format!("{} ({})", tl!("Keyframe Buttons"), tl!("not available yet")));
    for (up, hint) in [(23.0, tl!("Click a button, then press Delete to remove it.")), (9.0, tl!("Double-click one to add or remove it."))] {
        ui.painter().text(pos2(card.center().x, card.bottom() - up), Align2::CENTER_CENTER, hint, Tokens::ui(10.0), t.text_dim);
    }
}

/// The button dragged out of the editor follows the pointer, and goes back on the headers when let go over the picture.
fn drop_dragged(app: &mut FilmcraftApp, ctx: &egui::Context, frame: Rect) {
    let Some(part) = app.tl.headers.dragging else { return };
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    if ctx.input(|i| i.pointer.primary_down()) {
        if let Some(pointer) = pointer {
            let t = Tokens::for_dark(app.ui.dark);
            let ghost = egui::Area::new(egui::Id::unique("timeline-customize-ghost")).order(egui::Order::Tooltip).interactable(false);
            ghost.fixed_pos(pointer - vec2(14.0, 14.0)).show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                ui.painter().rect_filled(rect, CORNER, t.panel_bg);
                orange_box(ui.painter(), rect, true, None);
                part_mark(ui, ui.painter(), &t, part, rect.center());
            });
        }
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        ctx.request_repaint();
        return;
    }
    if pointer.is_some_and(|p| frame.contains(p)) {
        set_shown(app, part, true);
    }
    app.tl.headers.dragging = None;
    ctx.request_repaint();
}

/// The previous keyframe, keyframe and next keyframe marks.
fn keyframe_marks(painter: &Painter, center: Pos2, color: Color32) {
    let triangle = |tip: Pos2, back: f32| vec![tip, tip + vec2(back, -5.0), tip + vec2(back, 5.0)];
    painter.add(egui::Shape::convex_polygon(triangle(center + vec2(-16.0, 0.0), 6.0), color, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(triangle(center + vec2(16.0, 0.0), -6.0), color, Stroke::NONE));
    let diamond = vec![center + vec2(0.0, -5.0), center + vec2(5.0, 0.0), center + vec2(0.0, 5.0), center + vec2(-5.0, 0.0)];
    painter.add(egui::Shape::closed_line(diamond, Stroke::new(1.3, color)));
}
