//! The track header column left of the time area, which FilmCraft draws: the line that sets its width, the timer, the
//! toolbar, a header per track in the Classic, Compact or Ultra Compact look that width calls for, the Mix row, and the
//! Customize window that takes buttons off, puts them back and moves them.

mod blur;
mod keys;
mod layout;
mod tracks;
mod window;

use craft::behavior::IconId;
use craft::theme::variant::{Emphasis, Tone};
use craft::timeline::TrackKind;
use craft::timeline::ui::{TimelineRow, TrackSwitch};
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::primitives::{IconSpec, paint_icon};
use craft::ui::runtime::env::Env;
use craft::ui::style::{StyleCx, Variant};
use craft::ui::text::{FieldLook, NumberField};
use egui::{Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use filmcraft_project::mixer::{FADER_MAX_DB, FADER_MIN_DB, LANE_VOLUME, MASTER_STRIP};
use filmcraft_project::{Sequence, TrackId};
use serde_json::json;

use super::scrollbars::{self, TimerHost, Tokens};
use super::toolbar::{self, ToolButton};
use crate::FilmcraftApp;
use keys::KeyTarget;
use layout::Look;
pub(super) use layout::{Part, shows};
pub(super) use tracks::track_fill;
pub(super) use window::window;

/// The widest the header column goes, and where it starts.
pub(crate) const FULL: f32 = 198.0;
/// The width asked of the widget's own headers, which stay under the column, out of sight.
pub(super) const NATIVE_LEAST: f32 = 180.0;
/// The narrowest the column goes.
pub(crate) const LEAST: f32 = 70.0;

/// A toolbar button's size and its mark's, whatever the column's width: the buttons move, they do not shrink.
const SIDE: f32 = 24.0;
const ICON: f32 = 16.0;
/// The box behind a toolbar button or a switch that is on, and its corners.
const BOX: Vec2 = vec2(20.0, 18.0);
const CORNER: f32 = 2.0;
/// The room above the timer, between it and the toolbar, and under the toolbar: the three are equal.
pub(super) const HEAD_GAP: f32 = 7.0;
/// The room over the ruler's numbers while the column is off the panel and the ruler stands alone.
const ALONE_GAP: f32 = 10.0;
/// From one row of a two-row toolbar to the next.
const TOOL_PITCH: f32 = 19.0;
/// The least room between two toolbar buttons in one row.
const TOOL_GAP: f32 = 4.0;
/// The narrowest column whose six toolbar buttons still stand in one row; under it they stand in two rows of three.
const ROW_LEAST: f32 = 2.0 * 4.0 + 6.0 * SIDE + 5.0 * TOOL_GAP;
/// The width of a narrowed column's track button, whose halves are the source patch and the targeting switch.
const SPLIT_W: f32 = 34.0;
/// From the column's left edge to its first button, with the track colour strip and without it.
const STRIP_LEAD: f32 = 6.0;
const BARE_LEAD: f32 = 2.0;
/// How near a width where the column changes the dragged line catches on it.
const CATCH: f32 = 4.0;
/// The narrowest width holds the dragged line much harder: from this far past it, and until it is pulled this far under.
const HOLD_OVER: f32 = 14.0;
const HOLD_UNDER: f32 = 40.0;
/// How long, in seconds, a column let go under its narrowest takes to draw back off the panel.
const RETRACT: f64 = 0.16;
/// The translucent orange of what the Customize window can take off, put back and move.
const ORANGE: Color32 = Color32::from_rgb(0xf5, 0x93, 0x2f);
/// The toolbar's buttons in the order they stand until one is moved, as the view settings name them.
const TOOLS: [&str; 6] = ["nest", "snap", "linked", "marker", "length", "settings"];

/// The room the toolbar of a column `width` wide takes over the tracks, the gap under it included.
pub(super) fn toolbar_height(width: f32) -> f32 {
    let rows = if width >= ROW_LEAST { BOX.y } else { BOX.y + TOOL_PITCH };
    rows + HEAD_GAP
}

/// Whether a column `width` wide holds the large timer; true before the timer was first measured.
pub(super) fn large_timer_fits(ctx: &egui::Context, width: f32) -> bool {
    scrollbars::large_timer_place(ctx).is_none_or(|(_, size)| width >= size.x + 8.0)
}

/// What the column keeps between passes.
#[derive(Default)]
pub struct State {
    /// How wide the widget's own headers came out.
    pub(super) native: Option<f32>,
    /// Where the line was taken, from the line to the pointer, and the column's set width then.
    grab: Option<(f32, f32)>,
    /// The line pulled under the column's narrowest: the width left showing, and the set width to come back to.
    over: Option<(f32, f32)>,
    /// The column drawing back off the panel: since when, and from what width.
    retract: Option<(f64, f32)>,
    /// The column's blurred picture, while it is pulled off.
    blur: blur::Blur,
    /// The Customize window is open.
    pub(super) customize: bool,
    /// The track whose Ultra Compact drop-down is open, with its button.
    row_menu: Option<(u64, Rect)>,
    /// The track whose colour picker is open, with its strip and the press that asked for it.
    color_menu: Option<(u64, Rect, scrollbars::StripClick)>,
    /// The switch a drag sets on each track it crosses, and the value it sets.
    sweep: Option<(Part, bool)>,
    /// The button picked in the Customize window, which Delete takes off the headers.
    selected: Option<Part>,
    /// The button being dragged in the Customize window.
    drag: Option<window::Drag>,
    /// The sample track whose drop-down is open in the window's picture.
    clone_menu: Option<TrackKind>,
    /// What the window's choices changed, newest last: its undo.
    undo: Vec<window::Change>,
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
    Arm(u64, bool),
    Jump(filmcraft_time::Tick),
    Key(KeyTarget, bool),
    Menu(Option<TrackId>, Pos2),
    Tool(ToolButton),
}

/// What a pass over the column leaves.
#[derive(Default)]
struct Drawn {
    acts: Vec<Act>,
    /// Where each button of the track headers was drawn.
    spots: Vec<(Part, Rect)>,
    /// Where each toolbar button was drawn.
    tools: Vec<(u8, Rect)>,
    /// The drop-down buttons of the window's picture, and the one whose list is open.
    chevrons: Vec<Rect>,
    clone_menu: Option<Rect>,
    /// Where the track just drawn has its buttons, and each shown track's row with its own.
    header: Option<layout::Header>,
    headers: Vec<(TrackKind, Rect, layout::Header)>,
}

fn rows_of(rows: &[TimelineRow]) -> Vec<Row> {
    rows.iter().map(|r| Row { track: r.track.0, kind: r.kind, top: r.rect.min.y, bottom: r.rect.max.y, shown: (r.visible.min.y, r.visible.max.y) }).collect()
}

/// What the widget's pass left for the column: the shown rows, where they start, and the Mix row.
pub(super) struct Widget<'a> {
    pub rows: &'a [TimelineRow],
    pub rows_top: f32,
    pub mix: Option<Rect>,
}

/// The width the header column is set to: as set, less the room of a colour strip taken off.
fn set_width(app: &FilmcraftApp) -> f32 {
    app.ui.timeline.header_w.clamp(LEAST, FULL) - layout::strip_room(app, layout::look(app))
}

/// The room the header column takes on the panel now: its set width, what is left of it while it is pulled off, or none.
pub(super) fn column_width(app: &FilmcraftApp) -> f32 {
    match app.tl.headers.over {
        Some((width, _)) => width,
        None if app.ui.timeline.headers_hidden => 0.0,
        None => set_width(app),
    }
}

/// Whether the header column is off the panel.
pub(super) fn gone(app: &FilmcraftApp) -> bool {
    app.ui.timeline.headers_hidden && app.tl.headers.over.is_none()
}

/// Brings a column that was pulled off the panel back, as wide as it was.
fn unhide(app: &mut FilmcraftApp) {
    app.ui.timeline.headers_hidden = false;
    (app.tl.headers.over, app.tl.headers.retract) = (None, None);
}

/// A column let go under its narrowest draws back off the panel and is hidden, to come back as wide as before the drag.
pub(super) fn retract(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Some((width, back)) = app.tl.headers.over else {
        app.tl.headers.retract = None;
        return;
    };
    if ctx.input(|i| i.pointer.primary_down()) {
        app.tl.headers.retract = None;
        return;
    }
    let now = ctx.input(|i| i.time);
    let (since, from) = *app.tl.headers.retract.get_or_insert((now, width));
    let left = 1.0 - ((now - since) / RETRACT) as f32;
    if left > 0.0 {
        app.tl.headers.over = Some((from * left * left, back));
    } else {
        (app.tl.headers.over, app.tl.headers.retract) = (None, None);
        app.ui.timeline.headers_hidden = true;
        app.ui.timeline.header_w = back;
    }
    ctx.request_repaint();
}

/// Draws the column over the room at the panel's left.
pub(super) fn show(app: &mut FilmcraftApp, ui: &mut Ui, panel: Rect, widget: Widget<'_>) {
    let Widget { rows, rows_top, mix } = widget;
    // once the line is let go and the column is back or gone, what the drag kept goes with it
    if app.tl.headers.over.is_none() && !ui.ctx().input(|i| i.pointer.primary_down()) {
        (app.tl.headers.grab, app.tl.headers.blur) = (None, blur::Blur::default());
    }
    if gone(app) {
        app.tl.headers.color_menu = None;
        return;
    }
    let width = set_width(app);
    let ctx = ui.ctx().clone();
    if !ctx.input(|i| i.pointer.primary_down()) {
        app.tl.headers.sweep = None;
    }
    let look = layout::look(app);
    let column = Column { left: panel.min.x, width, top: panel.min.y, rows_top, bottom: panel.max.y, look, rows: rows_of(rows), mix, live: true };
    if let Some((left_showing, _)) = app.tl.headers.over {
        // pulled under its narrowest: the column slides out past the panel's edge, blurred, and answers nothing
        pulled(app, ui, column, Rect::from_min_max(panel.min, pos2(panel.min.x + left_showing, panel.max.y)));
        return;
    }
    let drawn = draw(app, ui, &column);
    // held at its narrowest: its picture is taken now, ready for the moment it is pulled further
    if app.tl.headers.grab.is_some() && app.ui.timeline.header_w <= LEAST {
        app.tl.headers.blur.take_picture(&ctx, Rect::from_min_max(pos2(column.left, column.top), pos2(column.left + column.width, column.bottom)));
    }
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
            Act::Arm(track, armed) => super::edits::exec(app, "mixer.setStrip", json!({"strip": track, "recordArm": armed})),
            Act::Jump(to) => keys::jump(app, to),
            Act::Key(target, here) => keys::toggle(app, &target, here),
            Act::Menu(track, at) => super::menus::open_track_menu(app, track, at),
            Act::Tool(button) => toolbar::press(app, &ctx, button),
        }
    }
}

/// The column pulled under its narrowest, as far as it shows `within`: its blurred picture, sliding out with it.
fn pulled(app: &mut FilmcraftApp, ui: &mut Ui, mut column: Column, within: Rect) {
    app.tl.headers.color_menu = None;
    let ctx = ui.ctx().clone();
    // pulled past in one move, with no picture taken yet: it is drawn once more where it stood, and taken from there
    let home = Rect::from_min_max(pos2(column.left, column.top), pos2(column.left + column.width, column.bottom));
    app.tl.headers.blur.take_picture(&ctx, home);
    let taking = app.tl.headers.blur.taking(&ctx);
    if !taking {
        column.left = within.max.x - column.width;
    }
    ui.painter().rect_filled(within, 0.0, Tokens::for_dark(app.ui.dark).panel_bg);
    if taking || !app.tl.headers.blur.paint(ui, column.left, within) {
        let saved = ui.clip_rect();
        if !taking {
            ui.set_clip_rect(saved.intersect(within));
        }
        draw(app, ui, &column);
        ui.set_clip_rect(saved);
    }
    let x = within.max.x - 0.7;
    ui.painter().line_segment([pos2(x, within.min.y), pos2(x, within.max.y)], Stroke::new(1.33, Color32::from_gray(if app.ui.dark { 0x2b } else { 0xc8 })));
}

/// The widths, as they are set, where the line catches: each the narrowest before something changes to the left of it.
fn snap_points(app: &FilmcraftApp, ctx: &egui::Context) -> impl Iterator<Item = f32> {
    let room = layout::strip_room(app, layout::look(app));
    let classic = layout::classic_least(app);
    let points = [
        Some(FULL),
        Some(classic).filter(|least| *least < FULL),
        Some(ROW_LEAST + room),
        scrollbars::large_timer_reach(ctx).map(|reach| reach.ceil() + room),
        scrollbars::large_timer_place(ctx).map(|(_, size)| (size.x + 8.0).ceil() + room),
        Some(layout::compact_least(app)).filter(|least| *least < classic),
        Some(layout::compact_reach(window::COMPACT_PLACES)).filter(|width| *width < classic && *width > layout::compact_least(app)),
    ];
    points.into_iter().flatten()
}

/// The line between the column and the time area: dragged left the column narrows, dragged right it widens up to where
/// it started, catching on each width where the column changes, and a double click puts it back there. The narrowest
/// width holds it; pulled on well under that, the column goes off the panel.
pub(super) fn line(app: &mut FilmcraftApp, ui: &mut Ui, panel: Rect) {
    if gone(app) {
        return;
    }
    let ctx = ui.ctx().clone();
    let x = panel.min.x + column_width(app);
    // it stays on the panel while the column is nearly off it
    let handle = Rect::from_min_max(pos2((x - 5.0).max(panel.min.x), panel.min.y), pos2(x.max(panel.min.x + 5.0), panel.max.y));
    let response = ui.interact(handle, egui::Id::unique("timeline-header-line"), Sense::click_and_drag());
    app.auto.add("timeline.headerLine", handle, tl!("Track header width"));
    if response.hovered() || response.dragged() {
        scrollbars::slider_cursor(&ctx, CursorIcon::ResizeHorizontal);
    }
    if response.drag_started_by(egui::PointerButton::Primary) {
        let set = app.ui.timeline.header_w.clamp(LEAST, FULL);
        app.tl.headers.grab = ctx.input(|i| i.pointer.press_origin()).map(|p| (p.x - x, set));
    }
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some((grab, back)) = app.tl.headers.grab
        && let Some(pointer) = ctx.input(|i| i.pointer.latest_pos())
    {
        // in widths as they are set, the strip's room included
        let room = layout::strip_room(app, layout::look(app));
        let pulled = pointer.x - grab - panel.min.x + room;
        if pulled < LEAST - HOLD_UNDER {
            // what the hold took up is given back, so the column slides on from its full width without a jump
            app.tl.headers.over = Some(((pulled + HOLD_UNDER - room).max(0.0), back));
            app.ui.timeline.header_w = LEAST;
            ctx.request_repaint();
            return;
        }
        app.tl.headers.over = None;
        let to = pulled.clamp(LEAST, FULL);
        let caught = snap_points(app, &ctx).filter(|p| (to - p).abs() <= CATCH).min_by(|a, b| (to - a).abs().total_cmp(&(to - b).abs()));
        app.ui.timeline.header_w = caught.unwrap_or_else(|| if to <= LEAST + HOLD_OVER { LEAST } else { to.round() });
        ctx.request_repaint();
    }
    if response.double_clicked() {
        app.ui.timeline.header_w = FULL;
        ctx.request_repaint();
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
    tools(app, ui, c, &mut out);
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
        let switches = if c.live { seq.and_then(|seq| tracks::switches(app, seq, *row)) } else { Some(tracks::sample(app, row.kind)) };
        let Some(switches) = switches else { continue };
        let drawn = out.spots.len();
        if let Some(fill) = seq.filter(|_| c.live).and_then(|seq| seq.track(TrackId(row.track))).and_then(|track| tracks::track_fill(app, track)) {
            ui.painter().rect_filled(shown, 0.0, fill);
        }
        tracks::track(app, ui, c, &switches, *row, shown, &mut out);
        for (_, spot) in out.spots.iter_mut().skip(drawn) {
            *spot = spot.intersect(shown);
        }
        out.headers.extend(out.header.take().map(|header| (row.kind, shown, header)));
    }
    if let Some(mix) = c.mix {
        mix_row(app, ui, c, seq, mix, &mut out.spots);
    }
    if c.live {
        tracks::color_menu(app, ui, c);
        if let Some(at) = right_click(ui, c, area, scrollbars::timer_hidden(app, TimerHost::Timeline)) {
            // the microphone has a right click of its own
            if !out.acts.iter().any(|act| matches!(act, Act::VoiceSettings)) {
                let row = c.rows.iter().find(|row| at.y >= row.shown.0.max(c.rows_top) && at.y < row.shown.1);
                out.acts.push(Act::Menu(row.map(|row| TrackId(row.track)), at));
            }
        }
    }
    // the line beside the time area, which the window's picture stands away from
    if c.live {
        let x = c.left + c.width - 0.7;
        ui.painter().line_segment([pos2(x, c.top), pos2(x, c.bottom)], Stroke::new(1.33, Color32::from_gray(if app.ui.dark { 0x2b } else { 0xc8 })));
    }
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

/// The room under the toolbar: as much as stands over and under the timer's digits, also where the head is taller than
/// asked for (classic marker flags can keep it so). With no timer the toolbar stands in the middle of its room.
fn under_tools(app: &FilmcraftApp, ctx: &egui::Context, c: &Column) -> f32 {
    if !c.live {
        return HEAD_GAP;
    }
    head_room(app, ctx, c.width, c.rows_top - c.top)
}

/// The room over, between and under what a column `width` wide shows in a head `head` high.
fn head_room(app: &FilmcraftApp, ctx: &egui::Context, width: f32, head: f32) -> f32 {
    let spare = head - (toolbar_height(width) - HEAD_GAP);
    if scrollbars::timer_hidden(app, TimerHost::Timeline) {
        return (spare / 2.0).max(0.0);
    }
    let small = scrollbars::timer_minimized(app, TimerHost::Timeline) || !large_timer_fits(ctx, width);
    ((spare - scrollbars::digits_height(small)) / 3.0).max(0.0)
}

/// Where what the column shows over the tracks begins: the top of the timer's digits, or of the toolbar's buttons while
/// the timer is hidden.
pub(super) fn head_top(app: &FilmcraftApp, ctx: &egui::Context, panel_top: f32, rows_top: f32) -> f32 {
    panel_top + if gone(app) { ALONE_GAP } else { head_room(app, ctx, set_width(app), rows_top - panel_top) }
}

/// The playhead's time at the top of the column: large while the column holds it, with its cog while there is room for
/// that too; minimized, or too narrow for the large one, small. Always in the middle once the cog is gone. None while
/// the timer is hidden.
fn timer(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column) {
    if scrollbars::timer_hidden(app, TimerHost::Timeline) {
        return;
    }
    let ctx = ui.ctx().clone();
    // in the middle of the room over the toolbar, so the same stands above and under the digits
    let middle = (c.top + c.rows_top - under_tools(app, &ctx, c) - (toolbar_height(c.width) - HEAD_GAP)) / 2.0;
    if !scrollbars::timer_minimized(app, TimerHost::Timeline)
        && let Some((offset, size)) = scrollbars::large_timer_place(&ctx)
        && c.width >= size.x + 8.0
    {
        let top = (middle - size.y / 2.0).round();
        if scrollbars::large_timer_reach(&ctx).is_some_and(|reach| c.width >= reach.ceil()) {
            scrollbars::column_timer(app, ui, pos2(c.left + offset.x, top), size, true);
        } else {
            let left = (c.left + (c.width - size.x) / 2.0).round();
            scrollbars::column_timer(app, ui, pos2(left, top), size, false);
        }
        return;
    }
    let top = (middle - scrollbars::SMALL_H / 2.0).round();
    let band = scrollbars::compact_readout(app, ui, c.left + c.width / 2.0, top, c.width - 4.0);
    // no room for the cog at the narrowest: a right click on the readout still opens its menu
    let cog = band.right() + 11.0 <= c.left + c.width;
    scrollbars::timer_menu(app, ui, TimerHost::Timeline, band, true, cog, large_timer_fits(&ctx, c.width));
}

/// A small control of the column: hit in `rect`, named and reachable by keyboard while the column is live. Under the
/// pointer its own box `face` lights up.
fn control(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, id: &str, (rect, face): (Rect, Rect), label: &str, on: Option<bool>) -> Option<Response> {
    if !c.live {
        return None;
    }
    // drags are taken too, so a drag across the tracks can set the same switch on each
    let response = ui.interact(rect, egui::Id::unique(("timeline-header", id)), Sense::click_and_drag());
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

/// The toolbar buttons of `look` in their order, each by its place in [`TOOLS`].
fn tool_order(app: &FilmcraftApp, look: Look) -> Vec<u8> {
    let stored = app.session.state.timeline_ui.header_orders.get(&tool_order_name(look));
    layout::arranged(&[0, 1, 2, 3, 4, 5], stored, |which: u8| TOOLS.get(usize::from(which)).copied().unwrap_or_default())
}

/// What the view settings call the toolbar's order in `look`.
fn tool_order_name(look: Look) -> String {
    format!("toolbar.{}", look.key())
}

/// The mark of the toolbar button `which` centred on `center`; `lit` fades a switch that is off.
fn tool_mark(app: &FilmcraftApp, ui: &Ui, painter: &Painter, which: u8, center: Pos2, lit: bool) {
    let t = Tokens::for_dark(app.ui.dark);
    let inner = Rect::from_center_size(center, vec2(ICON, ICON));
    match which {
        0 => toolbar::paint_nest_mark(painter, center, t.text),
        1 => icon(ui, painter, inner, "snap", lit),
        2 => icon(ui, painter, inner, "linked_selection", lit),
        3 => icon(ui, painter, inner, "marker", true),
        4 => toolbar::paint_plus(painter, center, t.text),
        _ => icon(ui, painter, inner, "wrench", true),
    }
}

/// The toolbar's six buttons: one row while they fit, else two rows of three.
fn tools(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, out: &mut Drawn) {
    let nest = !app.session.state.sequences_as_clips;
    let snap = app.session.state.snapping;
    let linked = app.session.state.linked_selection;
    let seq = app.session.state.active_sequence.map_or(0, |id| id.0);
    let one_row = c.width >= ROW_LEAST;
    // the middle of the lowest row's buttons
    let last = c.rows_top - under_tools(app, ui.ctx(), c) - BOX.y / 2.0;
    let place = |at: u8| {
        if one_row {
            // where the widget's own buttons stand at the widest, then drawn together
            let pad = ((c.width - 6.0 * SIDE - 5.0 * TOOL_GAP) / 2.0).clamp(4.0, 8.0);
            let gap = (c.width - 2.0 * pad - 6.0 * SIDE) / 5.0;
            let center = pos2(c.left + pad + f32::from(at) * (SIDE + gap) + SIDE / 2.0, last);
            Rect::from_center_size(center, vec2(SIDE, SIDE))
        } else {
            let cell = ((c.width - 2.0) / 3.0).min(30.0);
            let start = c.left + (c.width - cell * 3.0) / 2.0;
            let center = pos2(start + cell * (f32::from(at % 3) + 0.5), last - f32::from(1 - (at / 3).min(1)) * TOOL_PITCH);
            Rect::from_center_size(center, vec2(cell.min(SIDE), TOOL_PITCH))
        }
    };
    let buttons: [(&str, Option<bool>); 6] = [
        (tl!("Insert and overwrite sequences as nests or individual clips"), Some(nest)),
        (tl!("Snap in Timeline"), Some(snap)),
        (tl!("Linked Selection"), Some(linked)),
        (tl!("Add Marker"), None),
        (tl!("Add or reset Timeline length."), None),
        (tl!("Timeline Display Settings"), None),
    ];
    let mut openers: [Option<Response>; 2] = [None, None];
    for (at, which) in (0u8..).zip(tool_order(app, c.look)) {
        let Some(&(label, on)) = buttons.get(usize::from(which)) else { continue };
        let rect = place(at);
        out.tools.push((which, rect));
        let face = Rect::from_center_size(rect.center(), BOX);
        if on == Some(true) {
            ui.painter().rect_filled(face, CORNER, toolbar_on(ui));
        }
        let id = format!("timeline.toggle.{}", TOOLS.get(usize::from(which)).copied().unwrap_or_default());
        let response = control(app, ui, c, &id, (rect, face), label, on);
        tool_mark(app, ui, ui.painter(), which, rect.center(), on != Some(false));
        match (which, response) {
            (0..=3, Some(r)) if r.clicked() => {
                let button = match which {
                    0 => ToolButton::Nest,
                    1 => ToolButton::Snap,
                    2 => ToolButton::Linked,
                    _ => ToolButton::Marker,
                };
                out.acts.push(Act::Tool(button));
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
    // takes the pointer from the widget's own level under it
    ui.interact(rect, egui::Id::unique("timeline-header-mix-cover"), Sense::click_and_drag());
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
