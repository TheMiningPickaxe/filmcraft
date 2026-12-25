//! The Timeline's zoom slider on other panels: the one under the Program and Source monitors and the one across Effect
//! Controls draw the very same bar (its look, its drags, its settings menu), each over a view of its own.
//!
//! The bar's code works on the Timeline's view (`app.ui.timeline`) and gesture state (`app.tl`). A host bar swaps those
//! for its own while it draws, and swaps them back, so the three bars never share a drag, an easing or a menu. What each
//! host differs in is [`BarHost::variant`] (the rows its settings menu leaves out) and its extent (the Timeline reaches
//! ten minutes past its end; a monitor or Effect Controls only as far as its clip).

use std::cell::Cell;

use super::{Pos2, Rect, Sequence, Tokens, geometry, minimap, parse_hex_color, pos2, zoom_bar};
use crate::FilmcraftApp;
use crate::panels::timeline::{Drag, TlState};

/// The panel a zoom bar belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarHost {
    /// The Timeline's own bar.
    Timeline,
    /// The bar under the Program monitor.
    Program,
    /// The bar under the Source monitor.
    Source,
    /// The bar across Effect Controls.
    Effects,
}

/// Which parts of the Timeline bar's settings menu and behaviour a host keeps.
#[derive(Clone, Copy, Debug)]
pub(super) struct BarVariant {
    /// The Hide Slider row (and the bar being hideable at all).
    pub hide_slider: bool,
    /// The Invert Scrolling row, and the wheel being inverted while grabbing the bar.
    pub invert_scrolling: bool,
    /// The Control Track Sliders row, and a vertical drag of the bar's middle resizing tracks.
    pub control_tracks: bool,
    /// The Maximum Zoom Level section.
    pub max_zoom: bool,
}

impl BarHost {
    fn index(self) -> u8 {
        match self {
            Self::Timeline => 0,
            Self::Program => 1,
            Self::Source => 2,
            Self::Effects => 3,
        }
    }

    /// The rows of the settings menu this host keeps.
    pub(super) fn variant(self) -> BarVariant {
        match self {
            Self::Timeline => BarVariant { hide_slider: true, invert_scrolling: true, control_tracks: true, max_zoom: true },
            Self::Program | Self::Source => BarVariant { hide_slider: false, invert_scrolling: false, control_tracks: false, max_zoom: false },
            Self::Effects => BarVariant { hide_slider: false, invert_scrolling: false, control_tracks: false, max_zoom: true },
        }
    }

    /// The automation id the host's bar answers to (`<id>.zoomBar` and `<id>.zoomBar.track`).
    pub(super) fn automation_id(self) -> &'static str {
        match self {
            Self::Timeline => "timeline",
            Self::Program => "program",
            Self::Source => "source",
            Self::Effects => "effectControls",
        }
    }

    /// The name of the settings menu in the automation tree.
    pub(super) fn menu_label(self) -> String {
        match self {
            Self::Timeline => tl!("Timeline Slider Settings"),
            Self::Program | Self::Source => tl!("Viewport Slider Settings"),
            Self::Effects => tl!("Effect Controls Slider Settings"),
        }
        .to_owned()
    }
}

thread_local! {
    static CURRENT: Cell<BarHost> = const { Cell::new(BarHost::Timeline) };
    static PLAYHEAD: Cell<Option<f64>> = const { Cell::new(None) };
    static EXTRA_LENGTH: Cell<f64> = const { Cell::new(0.0) };
}

/// The time added past the shown sequence's end with the Timeline's length button, set by the Timeline each pass.
pub(crate) fn set_extra_length(seconds: f64) {
    EXTRA_LENGTH.with(|e| e.set(if seconds.is_finite() { seconds.max(0.0) } else { 0.0 }));
}

/// The host whose bar is drawing right now (the Timeline's outside any host bar).
pub(super) fn current() -> BarHost {
    CURRENT.with(Cell::get)
}

/// The playhead in seconds from the start of the range the drawing bar spans.
pub(super) fn playhead(session: &filmcraft_engine::Session) -> f64 {
    PLAYHEAD.with(Cell::get).unwrap_or_else(|| session.precise_playhead().seconds())
}

/// How far past the end of its range a host's view may reach.
pub(super) fn extent_pad() -> f64 {
    if current() == BarHost::Timeline { 600.0 + EXTRA_LENGTH.with(Cell::get) } else { 0.0 }
}

/// The shortest extent a view can have: a monitor or clip with no length still has a bar to draw.
pub(super) fn extent_floor() -> f64 {
    if current() == BarHost::Timeline { 0.0 } else { 0.05 }
}

/// The id of a piece of bar state. The Timeline's keep their plain ids; every other host's bar has ids of its own.
pub(super) fn id(base: &str) -> egui::Id {
    id_of(current(), base)
}

/// [`id`] of one host's.
pub(super) fn id_of(host: BarHost, base: &str) -> egui::Id {
    if host == BarHost::Timeline { egui::Id::unique(base) } else { egui::Id::unique((base, host.index())) }
}

/// Close the settings menus of every host's bar but the current one: the menus are mutually exclusive.
pub(super) fn close_other_menus(ctx: &egui::Context) {
    let me = current();
    for host in [BarHost::Timeline, BarHost::Program, BarHost::Source, BarHost::Effects] {
        if host != me {
            ctx.data_mut(|d| d.insert_temp(id_of(host, "timeline-zoombar-settings-open"), false));
        }
    }
}

/// Restores the Timeline as the current host when a host bar is done drawing.
struct Entered {
    host: BarHost,
    playhead: Option<f64>,
}

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.with(|c| c.set(self.host));
        PLAYHEAD.with(|p| p.set(self.playhead));
    }
}

fn enter(host: BarHost, playhead: f64) -> Entered {
    let previous = Entered { host: CURRENT.with(Cell::get), playhead: PLAYHEAD.with(Cell::get) };
    CURRENT.with(|c| c.set(host));
    PLAYHEAD.with(|p| p.set(Some(playhead)));
    previous
}

/// The gesture state one host bar keeps while another bar (the Timeline's) is the one in `app.tl`.
#[derive(Default)]
pub struct BarSlots {
    drag: Option<Drag>,
    zoom_anchor: Option<(f64, f32)>,
    cursor_lock: Option<Pos2>,
    cursor_viewport: Option<egui::ViewportId>,
    track_control: bool,
    unlock_catchup: bool,
    playhead_captured: bool,
    playhead_capture_vis: f64,
    playhead_capture_u: f64,
    point_cursor: bool,
    resize_cursor: bool,
    ring_w: f32,
    settings_pos: Option<Pos2>,
}

/// The gesture state of every host bar but the Timeline's.
#[derive(Default)]
pub struct HostSlots {
    program: BarSlots,
    source: BarSlots,
    effects: BarSlots,
}

impl HostSlots {
    fn slot(&mut self, host: BarHost) -> &mut BarSlots {
        match host {
            BarHost::Program | BarHost::Timeline => &mut self.program,
            BarHost::Source => &mut self.source,
            BarHost::Effects => &mut self.effects,
        }
    }
}

/// Swap the bar's gesture fields of the Timeline state and `slots`; swapping twice puts them back.
fn exchange(tl: &mut TlState, slots: &mut BarSlots) {
    std::mem::swap(&mut tl.drag, &mut slots.drag);
    std::mem::swap(&mut tl.zoom_anchor, &mut slots.zoom_anchor);
    std::mem::swap(&mut tl.zoombar_cursor_lock, &mut slots.cursor_lock);
    std::mem::swap(&mut tl.zoombar_cursor_viewport, &mut slots.cursor_viewport);
    std::mem::swap(&mut tl.zoombar_track_control, &mut slots.track_control);
    std::mem::swap(&mut tl.zoombar_unlock_catchup, &mut slots.unlock_catchup);
    std::mem::swap(&mut tl.playhead_captured, &mut slots.playhead_captured);
    std::mem::swap(&mut tl.playhead_capture_vis, &mut slots.playhead_capture_vis);
    std::mem::swap(&mut tl.playhead_capture_u, &mut slots.playhead_capture_u);
    std::mem::swap(&mut tl.zoombar_point_cursor, &mut slots.point_cursor);
    std::mem::swap(&mut tl.zoombar_resize_cursor, &mut slots.resize_cursor);
    std::mem::swap(&mut tl.zoombar_ring_w, &mut slots.ring_w);
    std::mem::swap(&mut tl.zoombar_settings_pos, &mut slots.settings_pos);
}

/// Every host but the Timeline keeps the slider settings (the ones that are not Controls) of its own: swap them with the
/// Timeline's fields for the length of its bar's pass, so the bar's code reads and writes its own.
fn exchange_look(host: BarHost, settings: &mut filmcraft_project::TimelineUiSettings) {
    match host {
        BarHost::Timeline => {}
        BarHost::Program | BarHost::Source => settings.swap_bar_look(false),
        BarHost::Effects => settings.swap_bar_look(true),
    }
}

fn alternate_position_of(app: &FilmcraftApp, host: BarHost) -> bool {
    let s = &app.session.state.timeline_ui;
    match host {
        BarHost::Timeline => s.alternate_slider_position,
        BarHost::Program | BarHost::Source => s.viewport_bar.alternate_slider_position,
        BarHost::Effects => s.effects_bar.alternate_slider_position,
    }
}

/// Whether `host`'s bar shows its position indicator (so keeps room for it beside the bar).
pub fn position_indicator_on(app: &FilmcraftApp, host: BarHost) -> bool {
    let s = &app.session.state.timeline_ui;
    match host {
        BarHost::Timeline => s.slider_minimap && s.show_position_indicator,
        BarHost::Program | BarHost::Source => s.viewport_bar.slider_minimap && s.viewport_bar.show_position_indicator,
        BarHost::Effects => s.effects_bar.slider_minimap && s.effects_bar.show_position_indicator,
    }
}

/// Alternate Slider Position of `host`'s bar: its strip is at the top edge instead of the bottom.
pub fn bar_on_top(app: &FilmcraftApp, host: BarHost) -> bool {
    alternate_position_of(app, host)
}

/// A host's view: how many points a second, and the seconds at the left edge (from the start of its range).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostView {
    pub pps: f64,
    pub scroll: f64,
}

/// What a host's bar is drawn over.
pub struct BarSpec<'a> {
    pub host: BarHost,
    /// Where the bar is drawn.
    pub bar: Rect,
    /// The width of the time area the view is a view of, in points.
    pub view_w: f32,
    /// The length of the range the bar spans, in seconds.
    pub seconds: f64,
    /// One frame, in seconds.
    pub frame_seconds: f64,
    /// The playhead, in seconds from the start of the range.
    pub playhead: f64,
    /// The view now.
    pub view: HostView,
    /// The sequence behind the range, when it is one (the minimap draws its clips).
    pub seq: Option<&'a Sequence>,
    /// Where the range has keyframes, in seconds from its start: Effect Controls' slider marks them.
    pub keys: &'a [f64],
}

/// Effect Controls' keyframe indicators: a diamond on the slider at each frame the selected clips have a keyframe, as
/// tall as the slider allows with a pixel to spare above and below, filled by how many keyframes stand on the frame.
fn draw_keyframe_indicators(app: &FilmcraftApp, ui: &egui::Ui, bar: Rect, seconds: f64, frame_seconds: f64, keys: &[f64], t: &Tokens) {
    let look = &app.session.state.timeline_ui.effects_bar;
    if !look.keyframe_indicators || !seconds.is_finite() || seconds <= 0.0 || bar.width() < 1.0 || !(frame_seconds > 0.0) {
        return;
    }
    let painter = ui.painter();
    let pixel = 1.0 / ui.ctx().pixels_per_point();
    // the outline is half in, half out of the diamond: leave its half and the pixel inside the slider
    let outline = 1.0;
    let half = (bar.height() / 2.0 - pixel - outline / 2.0).max(1.0);
    let mut frames: std::collections::BTreeMap<i64, usize> = std::collections::BTreeMap::new();
    for key in keys.iter().filter(|k| k.is_finite()) {
        *frames.entry((key.clamp(0.0, seconds) / frame_seconds).round() as i64).or_default() += 1;
    }
    let mut last = f32::NEG_INFINITY;
    // A key at a clip's edge is common: the clip's ends map onto the diamonds' outermost resting places, a half
    // diamond (and its outline) in from the bar's ends, so no diamond ever pokes out of the slider.
    let inset = (half + outline / 2.0).min(bar.width() / 2.0);
    for (frame, count) in frames {
        let x = bar.min.x + inset + (((frame as f64) * frame_seconds).min(seconds) / seconds) as f32 * (bar.width() - 2.0 * inset);
        // keys closer than a diamond's width would draw over one another
        if x - last < half {
            continue;
        }
        last = x;
        let fill = look.keyframe_colors.get(count.max(1) - 1).or(look.keyframe_colors.last()).map_or(KEYFRAME_MARK, |hex| parse_hex_color(hex, KEYFRAME_MARK));
        let c = pos2(x, bar.center().y);
        let diamond = vec![pos2(c.x, c.y - half), pos2(c.x + half, c.y), pos2(c.x, c.y + half), pos2(c.x - half, c.y)];
        painter.add(egui::Shape::convex_polygon(diamond, fill, egui::Stroke::new(outline, t.panel_bg)));
    }
}

/// The colour of a keyframe indicator when its setting is unreadable.
const KEYFRAME_MARK: egui::Color32 = egui::Color32::from_rgb(0xff, 0xd2, 0x3f);

/// Draw `spec.host`'s bar and return the view it leaves (unchanged when nothing was done to the bar).
pub fn draw_host_bar(app: &mut FilmcraftApp, ui: &mut egui::Ui, spec: BarSpec<'_>) -> HostView {
    let BarSpec { host, bar, view_w, seconds, frame_seconds, playhead, view, seq, keys } = spec;
    if host == BarHost::Timeline || !(seconds.is_finite() && seconds > 0.0) || bar.width() < 1.0 {
        return view;
    }
    let entered = enter(host, playhead);
    let mut slots = std::mem::take(app.tl.bar_hosts.slot(host));
    // a drag whose buttons are up (the bar was not drawn for a while) must not come back to life
    if slots.drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
        slots.drag = None;
        slots.track_control = false;
        slots.unlock_catchup = false;
        if slots.cursor_lock.take().is_some() {
            super::release_slider_cursor(ui.ctx(), slots.cursor_viewport.take());
        }
    }
    exchange(&mut app.tl, &mut slots);
    let usable = |v: f64, fallback: f64| if v.is_finite() && v > 0.0 { v } else { fallback };
    let pps = usable(view.pps, f64::from(view_w.max(1.0)) / seconds);
    let scroll = if view.scroll.is_finite() { view.scroll.max(0.0) } else { 0.0 };
    let mut scratch = crate::state::TimelineView { pps, target_pps: pps, scroll, target_scroll: scroll, ..Default::default() };
    std::mem::swap(&mut app.ui.timeline, &mut scratch);
    exchange_look(host, &mut app.session.state.timeline_ui);
    let limit = |app: &mut FilmcraftApp| {
        let min_view = app.session.state.timeline_ui.max_zoom_secs();
        geometry::clamp_zoom_to_width(&mut app.ui.timeline, seconds, view_w, min_view);
        let v = &mut app.ui.timeline;
        let furthest = geometry::max_scroll(seconds, view_w, v.target_pps);
        v.target_scroll = v.target_scroll.clamp(0.0, furthest);
        v.scroll = v.scroll.clamp(0.0, geometry::max_scroll(seconds, view_w, v.pps));
    };
    limit(app);
    let tokens = Tokens::for_dark(app.ui.dark);
    match seq {
        Some(seq) if app.session.state.timeline_ui.slider_minimap => minimap::zoom_scrollbar_with_minimap(app, ui, bar, view_w, seq, frame_seconds, &tokens),
        _ => zoom_bar::zoom_scrollbar(app, ui, bar, view_w, seq, seconds, frame_seconds, &tokens),
    }
    limit(app);
    if host == BarHost::Effects {
        // the minimap here holds the indicators only, over the extent of the selected clips
        if app.session.state.timeline_ui.slider_minimap {
            let visible = f64::from(view_w.max(1.0)) / app.ui.timeline.pps.max(1e-9);
            minimap::draw_position_indicator(app, ui, bar, seconds, visible, &tokens);
            draw_keyframe_indicators(app, ui, bar, seconds, frame_seconds, keys, &tokens);
        }
    }
    let after = HostView { pps: app.ui.timeline.target_pps, scroll: app.ui.timeline.target_scroll };
    exchange_look(host, &mut app.session.state.timeline_ui);
    // what the host shows moves with the slider as it is dragged, not a moment behind it (as the Timeline's does)
    if matches!(app.tl.drag, Some(super::Drag::ZoomBar { .. })) {
        super::super::sliders::instant_motion(ui.ctx(), 2);
    }
    std::mem::swap(&mut app.ui.timeline, &mut scratch);
    exchange(&mut app.tl, &mut slots);
    *app.tl.bar_hosts.slot(host) = slots;
    drop(entered);
    after
}
