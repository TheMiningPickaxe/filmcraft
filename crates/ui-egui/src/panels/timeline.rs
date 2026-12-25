//! The Timeline panel host.
//!
//! The panel itself is the framework's `Timeline`; this module maps the app's sequence, saved view
//! values and settings onto it each pass and applies the edits it reports, as engine commands.

use craft::behavior::columns::ColumnWidth;
use craft::timeline::FollowMode;
use craft::timeline::ui::LabelPalette;
use craft::timeline::ui::ruler::SplitMarks as UiSplitMarks;
use craft::timeline::ui::ruler::{RenderBarState, RenderSpan};
use craft::timeline::ui::stack;
use craft::timeline::ui::view::WheelScroll;
use craft::timeline::ui::{Timeline, TimelineTool};
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_project::{ItemId, Label, Sequence};
use filmcraft_time::TimeRange;

use crate::FilmcraftApp;
use crate::panels::labels;
use crate::state::Tool;

mod clips;
pub mod display;
mod drops;
mod edits;
mod empty;
pub(crate) mod headers;
pub(super) mod lines;
mod menus;
pub(super) mod model;
mod preview;
mod probe;
mod ruler_markers;
mod scrollbars;
mod sliders;
mod toolbar;
mod waveforms;
mod work_bar;

#[cfg(test)]
pub(crate) use menus::{CLIP_MENU, EDIT_POINT_TYPES};
pub(crate) use probe::{hit_json, locate};
pub use scrollbars::geometry::{max_pps, max_scroll, min_pps, scroll_to_reveal, timeline_extent, zoom_about};
pub(crate) use scrollbars::{
    BarHost, BarSpec, HostView, TimerHost, Tokens, bar_on_top, capture_controls, close_label_picker, column_x, controls_arrow, draw_host_bar,
    flyout_to_the_right, label_swatch, pill_switch, popup_corner, popup_frame, position_indicator_on, reconcile_controls_capture, set_timer_hidden,
    small_readout, timer_hidden, timer_minimized, timer_settings,
};
pub use scrollbars::{
    controls_listening, flush_pending_zoombar_view_change, route_forwarded_slider_shortcut, route_slider_shortcut, set_track_slider_hidden, set_zoombar_hidden,
    sync_slider_bindings, zoombar_cursor_watchdog,
};
pub(crate) use waveforms::request_peaks;

/// A pointer gesture on the Timeline that the slider code needs to know about.
#[derive(Clone, Debug)]
pub enum Drag {
    /// A clip move (`copy` when it duplicates).
    Move { copy: bool },
    /// The zoom bar's thumb or edge (`mode` 0 middle, 1 and 2 the edges) from where it was grabbed.
    ZoomBar { grab: f32, start: f64, start_pps: f64, mode: u8 },
}

/// The vertical space between the video and audio panes' divider and the Mix row (points).
pub const DIVIDER_H: f32 = 5.0;
/// The Mix row's height (points).
pub const MASTER_H: f32 = 34.0;

/// One shown track row of the last pass.
#[derive(Clone, Debug)]
pub struct LayoutRow {
    pub track: filmcraft_project::TrackId,
    pub kind: filmcraft_project::TrackKind,
    /// The track's place among the tracks of its kind.
    pub index: usize,
    pub rect: Rect,
}

/// Geometry of the Timeline body as the last pass laid it out, for the sliders and the control channel.
#[derive(Clone, Debug)]
pub struct Layout {
    pub content: Rect,
    pub ruler: Rect,
    /// The track rows the widget showed, each with its index among the tracks of its kind.
    pub rows: Vec<LayoutRow>,
    pub pps: f64,
    pub scroll: f64,
    pub split_y: f32,
    /// The audio pane: its top and its bottom.
    pub audio_top: f32,
    pub audio_bottom: f32,
    pub v_scroll: f32,
    pub a_scroll: f32,
}

/// Waveform peaks are kept per audio stream: (item, index into the media's `audio_streams`).
pub type PeakKey = (ItemId, usize);

/// Session state of the Timeline.
#[derive(Default)]
pub struct TlState {
    /// The cached waveform peaks.
    pub peaks: waveforms::PeakCache,
    /// The Duplicate Frame Markers.
    pub duplicates: clips::DuplicateCache,
    /// The thumbnail tiles the clip painter wants and the textures `clips::pump` uploaded for them.
    pub thumbs: clips::ThumbWants,
    /// The live gesture preview.
    pub preview: preview::Preview,
    /// The open Timeline menu.
    pub menus: menus::TimelineMenus,
    /// The open menu of a sequence tab.
    pub tab_menu: Option<crate::sequence_tabs::TabMenu>,
    /// Where the tabs' menu buttons were last placed from.
    pub tab_places: Option<crate::sequence_tabs::TabPlaces>,
    /// The wrench switches last seen, for keeping them by sequence ([`display`]).
    pub display_seen: Option<display::Seen>,
    /// The tab menu's Sync Visual Settings With: the sequence picked in its list, and whether the list is open.
    pub sync_choice: Option<u64>,
    pub sync_list_open: bool,
    /// A track being made taller or shorter at its line.
    pub line_drag: Option<sliders::LineDrag>,
    /// The window that says how to bring the hidden Mix track back is open.
    pub mix_hide_dialog_open: bool,
    /// Last frame's rows, for the control channel's point queries.
    pub rows: Vec<craft::timeline::ui::TimelineRow>,
    /// Last frame's time axis.
    pub axis: Option<craft::timeline::ui::TimeAxis>,
    /// Last frame's edge zones, `None` before the first shown pass.
    pub zones: Option<craft::timeline::EdgeZones>,
    /// The sequence the cached rows, axis and zones lay out.
    pub laid_out: Option<ItemId>,
    /// The sequence and start a playback follow scrolled to, so it does not dirty the saved view.
    pub playback_auto_scroll: Option<(ItemId, f64)>,
    /// The sequence and playhead a playback stop left, for the next draw to reveal.
    pub playback_stop_reveal: Option<(ItemId, f64)>,
    /// Where the button of a running Slip or Slide went down, so its release can apply the pointer's last move.
    pub slip_press_x: Option<f32>,
    /// A track-height animation in flight: the video and audio heights it ends on, and their step.
    pub track_anim: Option<[f32; 4]>,
    pub drag: Option<Drag>,
    pub layout: Option<Layout>,
    /// The room the widget shared between its video and audio panes in the last pass (0 before the first).
    pub pane_room: f32,
    pub zoom_anchor: Option<(f64, f32)>,
    pub zoombar_cursor_lock: Option<Pos2>,
    pub zoombar_cursor_viewport: Option<egui::ViewportId>,
    pub zoombar_track_control: bool,
    pub zoombar_unlock_catchup: bool,
    pub track_slider_dragging: bool,
    /// The space between the toolbar's buttons that spreads them over the track headers.
    pub toolbar_gap: Option<f32>,
    /// The track header column: its line, its narrow looks and its Customize window.
    pub headers: headers::State,
    pub track_ring_w: [f32; 2],
    pub playhead_captured: bool,
    pub playhead_capture_vis: f64,
    pub playhead_capture_u: f64,
    pub zoombar_point_cursor: bool,
    pub zoombar_resize_cursor: bool,
    /// A zoom key was pressed: with Playhead Centering on, the playhead stays in the middle of the Timeline until this
    /// time on the clock (0 while no zoom key is easing), through the zoom's ease and the limits it runs into.
    pub center_zoom_until: f64,
    pub zoombar_hide_dialog_open: bool,
    pub track_hide_dialog_open: bool,
    pub track_slider_settings_pos: Option<Pos2>,
    pub zoombar_settings_pos: Option<Pos2>,
    pub zoombar_ring_w: f32,
    /// The gesture state of the zoom bars under the monitors and across Effect Controls (see `scrollbars::host`).
    pub bar_hosts: scrollbars::HostSlots,
}

impl TlState {
    /// Forget cached waveform peaks, duplicate markers and wanted thumbnails: they are keyed by item id, and ids repeat
    /// across projects (opening another project would otherwise show the old project's).
    pub fn reset_media_caches(&mut self) {
        self.peaks.clear();
        self.duplicates.clear();
        self.thumbs.clear();
    }

    /// Whether the cached rows, axis and zones lay out `sequence`: after a switch to another sequence
    /// they hold the old one's tracks and time mapping until the Timeline is shown again.
    pub fn lays_out(&self, sequence: Option<ItemId>) -> bool {
        sequence.is_some() && self.laid_out == sequence
    }
}

/// The framework tool for the app's tool; the monitor-only tools press as the Selection tool.
pub(super) fn timeline_tool(tool: Tool) -> TimelineTool {
    match tool {
        Tool::TrackSelectForward => TimelineTool::TrackSelectForward,
        Tool::TrackSelectBackward => TimelineTool::TrackSelectBackward,
        Tool::Ripple => TimelineTool::Ripple,
        Tool::Rolling => TimelineTool::Rolling,
        Tool::RateStretch => TimelineTool::RateStretch,
        Tool::Remix => TimelineTool::Remix,
        Tool::Razor => TimelineTool::Razor,
        Tool::Slip => TimelineTool::Slip,
        Tool::Slide => TimelineTool::Slide,
        Tool::Pen => TimelineTool::Pen,
        Tool::Hand => TimelineTool::Hand,
        Tool::Zoom => TimelineTool::Zoom,
        _ => TimelineTool::Selection,
    }
}

/// The user's label colours in `Label::ALL` order, which tracks and clips tint with.
fn label_palette(app: &FilmcraftApp) -> LabelPalette {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let prefs = &app.session.prefs.labels;
    LabelPalette::new(std::array::from_fn(|i| {
        let c = labels::rgba(prefs, Label::ALL[i], None);
        egui::Color32::from_rgb(byte(c.r), byte(c.g), byte(c.b))
    }))
}

/// The first clip into a sequence that was fitted while empty fits it again, unless the zoom was
/// changed in between; any other change of the zoom, or content, ends the wait.
fn refit_after_first_clip(v: &mut crate::state::TimelineView, empty: bool) {
    if let Some(fitted) = v.fit_empty
        && (!empty || v.time.points_per_second != fitted)
    {
        v.fit_requested |= v.time.points_per_second == fitted;
        v.fit_empty = None;
    }
}

/// Rewrites the ruler's time labels, painted since `from` inside `ruler`, to count from the sequence's Start Time:
/// the widget's own count from zero.
fn offset_ruler_labels(
    ctx: &egui::Context,
    layer: egui::LayerId,
    from: usize,
    ruler: Rect,
    format: &craft::timeline::TimeFormat,
    offset: filmcraft_time::Tick,
) {
    use craft::timeline::{format_time, parse_time};
    fn rewrite(ctx: &egui::Context, shape: &mut egui::Shape, ruler: Rect, to: &impl Fn(&str) -> Option<String>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| rewrite(ctx, shape, ruler, to)),
            // a label at the left end of the ruler starts left of it, half hidden
            egui::Shape::Text(text) if ruler.with_min_x(ruler.min.x - 60.0).contains(text.pos + vec2(0.0, 1.0)) => {
                let Some(new) = to(text.galley.text()) else { return };
                let Some(section) = text.galley.job.sections.first() else { return };
                let (font, colour) = (section.format.font_id.clone(), section.format.color);
                text.galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(new, font, colour));
            }
            _ => {}
        }
    }
    let shifted = |label: &str| {
        // only the labels themselves: absolute times, as the ruler writes them
        if label.starts_with(['+', '-']) || !label.chars().all(|c| c.is_ascii_digit() || ":;+.".contains(c)) {
            return None;
        }
        let at = parse_time(label, format, filmcraft_time::Tick::ZERO).ok()?;
        Some(format_time(at + offset, format))
    };
    let mut texts = Vec::new();
    ctx.graphics_mut(|graphics| {
        for (at, clipped) in graphics.entry(layer).all_entries().enumerate().skip(from) {
            if matches!(clipped.shape, egui::Shape::Text(_) | egui::Shape::Vec(_)) {
                texts.push((at, clipped.shape.clone()));
            }
        }
    });
    for (_, shape) in &mut texts {
        rewrite(ctx, shape, ruler, &shifted);
    }
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        for (at, shape) in texts {
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| clipped.shape = shape);
        }
    });
}

/// The fill of a selected gap: light, so it stands out from the empty lane.
const SELECTED_GAP: Color32 = Color32::from_gray(0xe2);

/// Repaints the widget's selected gap, which it fills in the theme's selected colour `drawn` from `left` to no further
/// than `right`, in [`SELECTED_GAP`].
fn light_selected_gap(ctx: &egui::Context, layer: egui::LayerId, from: usize, drawn: Color32, left: f32, right: f32) {
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let lit: Vec<usize> = list
            .all_entries()
            .enumerate()
            .skip(from)
            .filter_map(|(at, clipped)| match &clipped.shape {
                egui::Shape::Rect(fill) if fill.fill == drawn && (fill.rect.left() - left).abs() < 1.5 && fill.rect.right() < right + 1.5 => Some(at),
                _ => None,
            })
            .collect();
        for at in lit {
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| {
                if let egui::Shape::Rect(fill) = &mut clipped.shape {
                    fill.fill = SELECTED_GAP;
                }
            });
        }
    });
}

/// The work area bar's tooltip: its start, end and duration in the sequence's time display, as production's said.
fn work_area_tip(seq: &Sequence, offset: filmcraft_time::Tick) -> String {
    let Some(area) = seq.work_area else { return tl!("Work Area Bar").into() };
    let settings = &seq.settings;
    let fmt = |tick| filmcraft_time::format_time(tick, settings.frame_rate, settings.drop_frame, settings.display, 48000);
    [tlf!("Start: {tc}", tc = fmt(area.start + offset)), tlf!("End: {tc}", tc = fmt(area.end() + offset)), tlf!("Duration: {tc}", tc = fmt(area.duration))]
        .join("\n")
}

/// The render bar under the ruler: the engine's render state of each stretch of `seq` (or the one a control hold
/// set), green for a rendered preview, yellow for one that should play in real time and red for one that needs
/// rendering. A stretch that plays natively draws nothing.
fn render_bar(app: &FilmcraftApp, seq: ItemId) -> Vec<RenderSpan> {
    use filmcraft_engine::previews::BarState;
    let bar = app.holds.render_bar.clone().unwrap_or_else(|| app.session.previews.bar(&app.session.project, seq));
    bar.iter()
        .filter_map(|span| {
            let (state, tooltip) = match span.state {
                BarState::None => return None,
                BarState::Yellow => (RenderBarState::RealTime, tl!("Unrendered: should play back in real time")),
                BarState::Red => (RenderBarState::NeedsRender, tl!("Unrendered: render to play back in real time")),
                BarState::Green => (RenderBarState::Rendered, tl!("Rendered preview")),
            };
            (span.end > span.start).then(|| RenderSpan::new(TimeRange::new(span.start, span.end - span.start), state, tooltip))
        })
        .collect()
}

/// Adds the wheel hook (Invert Scrolling and the track-height wheel). Call it after the runtime is installed: the hook
/// must run after the runtime has merged the injected input and before it reads the wheel.
pub fn install_wheel_hook(ctx: &egui::Context) {
    ctx.add_plugin(sliders::WheelHook);
}

/// A zoom key with Playhead Centering on: the playhead goes to the middle of the Timeline at once (wherever it is, even
/// off the screen), and stays there as the zoom eases to where it ends.
pub fn begin_centred_zoom(app: &mut FilmcraftApp, ctx: &egui::Context) {
    const EASE_SECONDS: f64 = 1.5;
    app.tl.center_zoom_until = ctx.input(|i| i.time) + EASE_SECONDS;
    let (ph, width) = (app.session.precise_playhead().seconds(), f64::from(app.last_timeline_width.max(1.0)));
    let v = &mut app.ui.timeline;
    if v.target_pps > 0.0 && v.target_pps.is_finite() {
        let scroll = (ph - width / (2.0 * v.target_pps)).max(0.0);
        v.scroll = scroll;
        v.target_scroll = scroll;
    }
    ctx.request_repaint();
}

/// Hand the zoom bar's and wheel's targets to the widget, which eases the shown view toward them itself.
fn ease_view(app: &mut FilmcraftApp, _ctx: &egui::Context) {
    let v = &mut app.ui.timeline;
    if v.time == v.mirror_time() {
        (v.pps, v.scroll) = (v.target_pps, v.target_scroll);
    }
    v.before_show();
}

/// Draw the Timeline over `rect` and apply what the user did. With no (or a damaged) active
/// sequence it shows the empty state.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let setup_started = web_time::Instant::now();
    let ctx = ui.ctx().clone();
    clips::pump(app, &ctx);
    sliders::before(app, ui);
    let full = rect;
    let mut bands = sliders::bands(app, full);
    let rect = bands.widget;
    // The project snapshot is an `Arc` clone: the sequence stays readable while commands mutate the session.
    let project = app.session.project.clone();
    app.tl.preview.keep_for(app.session.state.active_sequence);
    let Some((seq_id, seq)) = app.session.state.active_sequence.and_then(|id| Some((id, project.sequence(id)?))) else {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| empty::show(app, ui));
        app.auto.publish(ui);
        return;
    };
    refit_after_first_clip(&mut app.ui.timeline, seq.duration().seconds() <= 0.0);
    let extra = app.session.state.timeline_ui.extra_lengths.get(&seq_id.0).copied().unwrap_or(0.0);
    scrollbars::set_extra_length(extra);
    sliders::limits(app, &ctx, seq);
    ease_view(app, &ctx);
    let scroll_before = app.ui.timeline.target_scroll;
    app.tl.playback_auto_scroll = None;
    let tip = app.tl.preview.tip();
    // The widget draws its own zoom bar and vertical bar along the bottom and right edges of what it is given. Give
    // it that room past the clip, so only the Timeline sliders show and take the pointer.
    // a hidden or minimized timer gives its room back: the widget is drawn that much higher, its top clipped away
    // a column narrower than the widget's own headers: the widget is drawn that much further left, its headers clipped
    // away, so the time area starts at the line and FilmCraft draws the column
    let header_w = app.ui.timeline.header_w.clamp(headers::LEAST, headers::FULL);
    // the widget's headers have a least width of their own, which can be more than where its toolbar ends. Without a
    // targeting switch the widget puts the track's name badge over its source patch, and it always has its colour strip,
    // so FilmCraft draws the column without either, at any width
    let narrow = header_w < app.tl.headers.native.unwrap_or(headers::NATIVE_LEAST).max(headers::NATIVE_LEAST)
        || !headers::shows(app, headers::Part::Target)
        || !headers::shows(app, headers::Part::ColorStrip);
    let tuck = if narrow { app.tl.headers.native.unwrap_or(headers::NATIVE_LEAST) - header_w } else { 0.0 };
    // the large timer gives way to the small one only where the column cannot hold it and its cog
    let small_timer = narrow && scrollbars::large_timer_reach(&ctx).is_none_or(|reach| header_w < reach.ceil());
    let timer_shift = scrollbars::timeline_shift(app, &ctx, rect.min - egui::vec2(tuck, 0.0), narrow.then(|| headers::toolbar_height(header_w)), small_timer);
    bands.shift = timer_shift;
    let bar = sliders::widget_bar(ui);
    let widget_rect = Rect::from_min_max(rect.min - egui::vec2(tuck, timer_shift), rect.max + egui::vec2(bar, bar));
    sliders::wheel(app, &ctx, rect, seq);
    let pane_room = sliders::pane_room(widget_rect);
    let master_h = sliders::master_h(app);
    app.tl.pane_room = pane_room;
    let zoom_before = app.ui.timeline.target_pps;
    let saved_clip = ui.clip_rect();
    let mut widget_clip = saved_clip.intersect(rect);
    if narrow {
        widget_clip.min.x = widget_clip.min.x.max(rect.min.x + header_w);
    }
    ui.set_clip_rect(widget_clip);
    let (shapes_layer, shapes_before) = (ui.layer_id(), ctx.graphics(|g| g.get(ui.layer_id()).map_or(0, |list| list.next_idx().0)));
    let palette = label_palette(app);
    let storage = model::Storage::new(app, seq);
    app.frame_timing.scope("tl.setup", setup_started.elapsed());
    let widget_started = web_time::Instant::now();
    let (output, (view, v_scroll, a_scroll)) = {
        let shared: &FilmcraftApp = app;
        let mut model = model::SequenceModel::new(shared, seq, &storage);
        let tv = &shared.ui.timeline;
        let prefs = &shared.session.prefs;
        let follow = match prefs.timeline.auto_scroll.as_str() {
            _ if !tv.follow => FollowMode::None,
            "noScroll" => FollowMode::None,
            "smoothScroll" => FollowMode::Center,
            _ => FollowMode::Page,
        };
        let wheel = if prefs.timeline.mouse_scrolling == "horizontal" { WheelScroll::Time } else { WheelScroll::Tracks };
        let mut split = UiSplitMarks::default();
        (split.video_in, split.video_out) = (seq.split.video_in, seq.split.video_out);
        (split.audio_in, split.audio_out) = (seq.split.audio_in, seq.split.audio_out);
        let render_bar = render_bar(shared, seq_id);
        let nest_on = !shared.session.state.sequences_as_clips;
        // A sequence with no saved view is fitted when it is first shown.
        let fit = tv.fit_requested;
        // fitting shows what the sequence holds, without the added time
        model.extra = if fit { filmcraft_time::Tick::ZERO } else { filmcraft_time::Tick::from_seconds_f64(extra.max(0.0)) };
        model.work_area = seq.work_area.filter(|_| work_bar::track_gesture(&ctx, sliders::rows_top(widget_rect)));
        // the widget's own toolbar is out of sight in a narrow column: its buttons keep the theme's spacing there
        let toolbar_gap = shared.tl.toolbar_gap.filter(|_| !narrow);
        let widget_header_w = if narrow { headers::NATIVE_LEAST } else { header_w };
        let output = craft::ui::runtime::env::with_env(
            ui,
            |scope| {
                scope.values.set(palette);
            },
            |ui| {
                let timeline = Timeline::new(tl!("Timeline"), &mut model)
                    .automation_key("timeline")
                    .fit(fit)
                    // The ids scripts read a track's lock, output and mute switches by (timeline.track.V1.locked).
                    .switch_parts([(stack::LOCK, "locked"), (stack::OUTPUT, "enabled"), (stack::MUTE, "muted")])
                    .tool(timeline_tool(shared.ui.tool))
                    .snap(shared.session.state.snapping)
                    .linked_selection(shared.session.state.linked_selection)
                    .no_modifier_trims(prefs.trim.selection_tool_roll_ripple)
                    .follow(follow, shared.playback.playing)
                    .header_width(ColumnWidth::Fixed(widget_header_w))
                    .divider(sliders::widget_share(tv.split, pane_room, master_h))
                    .content(move |cx, face, visible, info| clips::paint(shared, cx, face, visible, info))
                    .wheel_scroll(wheel)
                    .toolbar_lead(move |ui: &mut egui::Ui| vec![toolbar::nest(ui, nest_on, toolbar_gap)])
                    .split_marks(split)
                    .render_bar(&render_bar)
                    .work_area_tooltip(work_area_tip(seq, app.start_offset()))
                    .gesture_bands(drops::move_bands(shared.tl.preview.new_tracks()))
                    .drops::<crate::drag::DragPayload>(drops::rule(shared))
                    .drops::<craft::ui::runtime::drag::OsFiles>(drops::files_rule(shared));
                match tip {
                    Some(tip) => timeline.drag_tip(tip),
                    None => timeline,
                }
                .show_at(ui, widget_rect)
            },
        );
        (output, model.finish())
    };
    app.frame_timing.scope("tl.widget", widget_started.elapsed());
    let rest_started = web_time::Instant::now();
    // what is drawn over the widget from here shows over the whole panel again
    ui.set_clip_rect(saved_clip.intersect(rect));
    let mut output = output;
    // a widget that stayed wider than the line was set to is drawn again with its headers tucked under the column
    if let Some(row) = output.rows.first() {
        let native = row.lane_left - widget_rect.min.x;
        if (narrow || native > header_w + 0.5) && app.tl.headers.native.is_none_or(|old| (old - native).abs() > 0.5) {
            app.tl.headers.native = Some(native);
            ctx.request_discard("timeline header width");
        }
    }
    if narrow {
        for row in &mut output.rows {
            row.rect.min.x = rect.min.x;
            row.visible.min.x = rect.min.x;
        }
    }
    let handle = {
        let env = craft::ui::runtime::env::Env::of(ui);
        (craft::ui::style::rgba_color(env.tokens.color.accent.solid), env.tokens.stroke.thick)
    };
    remove_widget_shading(&ctx, shapes_layer, shapes_before, &output.rows, handle);
    if let (Some(gap), Some(axis), Some(row)) = (app.session.state.gap_selection, &output.axis, output.rows.first()) {
        let env = craft::ui::runtime::env::Env::of(ui);
        let style = craft::ui::style::StyleCx::of_env(&ctx, &env);
        let drawn = style.color(style.tokens.color.state.selected).egui();
        let (left, right) = (axis.x_of(gap.range.start, row.lane_left), axis.x_of(gap.range.end(), row.lane_left));
        light_selected_gap(&ctx, shapes_layer, shapes_before, drawn, left.max(row.lane_left), right);
    }
    let start_offset = app.start_offset();
    if start_offset != filmcraft_time::Tick::ZERO
        && let (Some(axis), Some(row)) = (&output.axis, output.rows.first())
    {
        let ruler = Rect::from_min_max(pos2(row.lane_left - 1.0, widget_rect.min.y), pos2(widget_rect.max.x, sliders::rows_top(widget_rect)));
        offset_ruler_labels(&ctx, shapes_layer, shapes_before, ruler, &axis.format, start_offset);
    }
    if let (Some(axis), Some(row)) = (&output.axis, output.rows.first()) {
        let place =
            work_bar::Place { layer: shapes_layer, from: shapes_before, lane_left: row.lane_left, right: rect.max.x, rows_top: sliders::rows_top(widget_rect) };
        work_bar::show(app, ui, seq, axis, place, &work_area_tip(seq, app.start_offset()));
    }
    if app.session.state.timeline_ui.compact_markers
        && let (Some(axis), Some(row)) = (&output.axis, output.rows.first())
    {
        ruler_markers::show(app, ui, shapes_layer, shapes_before, axis, row.lane_left, seq);
    }
    // a zoom key with Playhead Centering on keeps the playhead exactly in the middle of the Timeline while it zooms, up
    // to the zoom the limits allow
    let mut view = view;
    // a zoom the widget made by itself (its own zoom keys) with Playhead Centering on: the playhead goes to the middle
    // and stays there while it eases. A wheel or pinch zoom, a drag of a slider and the zoom commands that already
    // started one do not count.
    let wheel_or_pinch = ctx.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO || i.zoom_delta() != 1.0);
    let zoomed_by_widget = zoom_before > 0.0 && (view.points_per_second - zoom_before).abs() > 1e-6 * zoom_before;
    if zoomed_by_widget && !wheel_or_pinch && app.tl.drag.is_none() && !app.tl.track_slider_dragging && app.session.state.timeline_ui.playhead_centering {
        app.tl.center_zoom_until = ctx.input(|i| i.time) + 1.5;
    }
    if app.tl.center_zoom_until > ctx.input(|i| i.time) {
        if app.session.state.timeline_ui.playhead_centering && view.points_per_second > 0.0 {
            let half = f64::from(app.last_timeline_width.max(1.0)) / (2.0 * view.points_per_second);
            view.start = filmcraft_time::Tick::from_seconds_f64((app.session.precise_playhead().seconds() - half).max(0.0));
        }
        ctx.request_repaint();
    }
    let tv = &mut app.ui.timeline;
    ui.set_clip_rect(saved_clip);
    // a pan past a pane's home position clamps here, before the view is saved, so the next sync records no out-of-range value
    (tv.v_scroll, tv.a_scroll) = (v_scroll.max(0.0), a_scroll.max(0.0));
    tv.after_show(view);
    // following the playhead while it plays moves the view without the user: it is not an unsaved view change
    if app.playback.playing
        && app.ui.timeline.follow
        && app.session.prefs.timeline.auto_scroll != "noScroll"
        && app.ui.timeline.target_scroll != scroll_before
        && !ctx.input(|i| i.pointer.any_down())
    {
        app.tl.playback_auto_scroll = Some((seq_id, app.ui.timeline.target_scroll));
    }

    let response = output.response;
    if let Some(axis) = &output.axis {
        let _ = axis;
        app.last_timeline_width = output.rows.first().map_or(app.last_timeline_width, |row| rect.max.x - row.lane_left);
        app.last_timeline_center_x = output.rows.first().map_or(app.last_timeline_center_x, |row| (rect.max.x + row.lane_left) / 2.0);
    }
    let column = headers::Widget {
        rows: &output.rows,
        rows_top: sliders::rows_top(widget_rect),
        lanes: output.rows.first().map(|row| row.lane_left),
        mix: sliders::mix_row(app, &bands),
    };
    headers::show(app, ui, rect, column, narrow);
    let header_line = output.rows.first().map(|row| (row.lane_left, sliders::rows_top(widget_rect)));
    sliders::after(app, ui, &bands, seq, &output.rows);
    // after the track lines, whose pointer shape it takes over where they cross
    if let Some((lane_left, rows_top)) = header_line {
        headers::line(app, ui, rect, lane_left, rows_top, narrow);
    }
    if output.axis.is_some() {
        let tv = &mut app.ui.timeline;
        if tv.fit_requested {
            // An empty sequence fits its 1 s minimum: remember that zoom, so its first clip fits again.
            tv.fit_empty = (seq.duration().seconds() <= 0.0).then_some(tv.time.points_per_second);
        }
        app.ui.timeline.fit_requested = false;
        app.tl.rows = output.rows;
        app.tl.axis = output.axis;
        app.tl.zones = Some(output.zones);
        app.tl.laid_out = Some(seq_id);
    }
    if let Some(toolbar) = &output.toolbar {
        toolbar::after(app, ui.ctx(), toolbar);
        // the buttons spread over the width the column is set to, which the widget's head may not have reached yet
        let lanes_left = app.tl.rows.first().map(|_| widget_rect.left() + header_w);
        let place = toolbar::Place { layer: shapes_layer, from: shapes_before, clip: saved_clip.intersect(rect), left: widget_rect.left(), lanes_left };
        if !narrow {
            toolbar::places(app, ui, toolbar, seq_id.0, &place);
        }
    }
    if let Some(error) = &output.timecode_error {
        app.ui.status = craft::ui::runtime::env::Env::of(ui).words::<craft::timeline::ui::TimecodeWords>().message(error);
    }
    edits::apply(app, &ctx, output.edits);
    // a right click on the Mix row takes the menu there: its own, with Hide Track
    let secondary = ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary).then(|| i.pointer.interact_pos()).flatten());
    if let Some(point) = secondary.filter(|p| sliders::mix_row(app, &bands).is_some_and(|row| row.contains(*p)) && ctx.layer_id_at(*p) == Some(ui.layer_id())) {
        menus::open_mix_menu(app, point);
    }
    menus::show(app, ui, &response);
    headers::window(app, &ctx);
    if !narrow {
        scrollbars::timeline_timer(app, ui, rect.min, timer_shift);
    }
    app.auto.publish(ui);
    app.frame_timing.scope("tl.rest", rest_started.elapsed());
}

/// What the widget paints that the Timeline shows differently, taken out of the layer's shapes:
/// - The track panes darken their top and bottom edge with a short fade while rows lie hidden past that edge. The
///   Timeline shows its rows with no such shading (the fades are a wide, short gradient that is clear at one end).
/// - Each row header ends in a thin rule on the pixels just inside its bottom edge. `sliders::after` draws the line
///   between two tracks again, centred on the edge between them and carried on through the lanes.
/// - The black line between the video and audio tracks shows a thick accent line across the whole Timeline under the
///   pointer and while it is dragged, at the place the widget has it (a step behind the pointer while it moves). The
///   Timeline shows the black line alone. `handle` is the colour and width of that line.
fn remove_widget_shading(
    ctx: &egui::Context,
    layer: egui::LayerId,
    from: usize,
    rows: &[craft::timeline::ui::TimelineRow],
    (accent, thick): (egui::Color32, f32),
) {
    fn is_edge_fade(shape: &egui::Shape) -> bool {
        let egui::Shape::Mesh(mesh) = shape else { return false };
        let [top_left, top_right, bottom_left, bottom_right] = mesh.vertices[..] else { return false };
        let (width, height) = (top_right.pos.x - top_left.pos.x, bottom_left.pos.y - top_left.pos.y);
        mesh.indices == [0, 1, 2, 2, 1, 3]
            && mesh.texture_id == egui::TextureId::default()
            && top_left.pos.x == bottom_left.pos.x
            && top_right.pos.x == bottom_right.pos.x
            && width >= 100.0
            && (0.0..=20.5).contains(&height)
            && top_left.color == top_right.color
            && bottom_left.color == bottom_right.color
            && (top_left.color.a() == 0) != (bottom_left.color.a() == 0)
    }
    let is_header_rule = |shape: &egui::Shape| {
        let egui::Shape::LineSegment { points: [start, end], .. } = shape else { return false };
        start.y == end.y
            && rows
                .iter()
                .any(|row| (end.x - row.lane_left).abs() < 1.0 && (start.x - row.rect.min.x).abs() < 1.0 && (0.0..3.0).contains(&(row.rect.max.y - start.y)))
    };
    let across = rows.iter().map(|row| row.rect.max.x).fold(0.0, f32::max) - rows.iter().map(|row| row.rect.min.x).fold(f32::INFINITY, f32::min);
    let top = rows.iter().filter(|row| row.visible.height() > 0.0).map(|row| row.visible.min.y).fold(f32::INFINITY, f32::min);
    let is_handle_line = |shape: &egui::Shape| {
        let (points, colour, width): (&[egui::Pos2], egui::Color32, f32) = match shape {
            egui::Shape::LineSegment { points, stroke } => (&points[..], stroke.color, stroke.width),
            egui::Shape::Path(path) => match path.stroke.color {
                egui::epaint::ColorMode::Solid(color) => (&path.points[..], color, path.stroke.width),
                _ => return false,
            },
            _ => return false,
        };
        let [start, end] = points else { return false };
        start.y == end.y
            && (colour.r(), colour.g(), colour.b()) == (accent.r(), accent.g(), accent.b())
            && (width - thick).abs() < 0.01
            && (end.x - start.x).abs() >= across * 0.9
            && start.y >= top - 1.0
    };
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let fades: Vec<usize> = list
            .all_entries()
            .enumerate()
            .skip(from)
            .filter(|(_, clipped)| is_edge_fade(&clipped.shape) || is_header_rule(&clipped.shape) || is_handle_line(&clipped.shape))
            .map(|(at, _)| at)
            .collect();
        for at in fades {
            list.reset_shape(egui::layers::ShapeIdx(at));
        }
    });
}
