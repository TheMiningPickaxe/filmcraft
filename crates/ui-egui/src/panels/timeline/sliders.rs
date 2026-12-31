//! Attaches FilmCraft's zoom bar and track-height sliders to the framework Timeline: their bands are reserved around
//! the widget's rect, the shown view is clamped to the zoom limits, and the sliders' Controls actions (wheel, zoom
//! keys, track-height keys) are applied to the app's view each pass.

use super::scrollbars::{self, Tokens, geometry};
use super::{FilmcraftApp, Rect, pos2};
use craft::timeline::ui::TimelineRow;
use filmcraft_project::Sequence;

/// The height of the toolbar and the ruler above the track panes, as the widget lays them out.
pub(super) const TOP_H: f32 = 64.0;
/// The gap the widget leaves between its video and audio panes, and the Mix row under the audio pane.
const PANE_DIVIDER_H: f32 = 4.0;
/// How far past the black line's own band `divider_line` reaches each way.
const DIVIDER_REACH: f32 = 3.0;
/// The black line is 6 physical pixels thick (the widget's gap is 6 too), centred on that gap, so it takes nothing of the
/// last video clip row or the first audio clip row, and the sliders keep 4 physical pixels from each edge of it.
const BAND_PIXELS: f32 = 6.0;
const SLIDER_GAP_PIXELS: f32 = 4.0;
/// The colour of the line between the video and audio tracks (#303030).
pub(super) const DIVIDER_FILL: egui::Color32 = egui::Color32::from_rgb(0x30, 0x30, 0x30);
const PANE_MASTER_H: f32 = 29.0;
/// How near a line between two tracks the pointer takes it.
const LINE_REACH: f32 = 3.0;
/// The least and most a track dragged at its line can be tall.
const LINE_MIN_H: f32 = 22.0;
const LINE_MAX_H: f32 = 600.0;

/// The height of a track whose line was dragged to `scale` times the shared height `base`.
pub(super) fn line_height(base: f32, scale: f32) -> f32 {
    (base * scale).clamp(LINE_MIN_H.min(base), LINE_MAX_H.max(base))
}
/// The room past the clip for the widget's own bars: their thickness (the theme's medium icon size) and a point.
pub(super) fn widget_bar(ui: &egui::Ui) -> f32 {
    craft::ui::runtime::env::Env::of(ui).tokens.size.icon.md + 1.0
}

/// The rects the sliders leave and take around the widget.
#[derive(Clone, Copy)]
pub(super) struct Bands {
    /// The whole Timeline panel.
    pub full: Rect,
    /// What the widget gets: the panel less the bar's band and the side column.
    pub widget: Rect,
    pub place: scrollbars::TimelineScrollbarPlacement,
    /// How far above the panel's top the widget is drawn this pass (a hidden or minimized timer gives its room back): the
    /// track panes begin that much higher than the widget's corner and the head's height say.
    pub shift: f32,
}

/// Reserve the bands: the zoom bar's at the bottom (or the top with Alternate Slider Position), the track sliders'
/// column at the right (or the left).
pub(super) fn bands(app: &FilmcraftApp, full: Rect) -> Bands {
    let place = scrollbars::timeline_scrollbar_placement(app);
    let (left, right) = if place.side_left { (place.side_off, 0.0) } else { (0.0, place.side_off) };
    let widget = Rect::from_min_max(pos2(full.min.x + left, full.min.y + place.top_off), pos2(full.max.x - right, full.max.y - place.bottom_off));
    Bands { full, widget, place, shift: 0.0 }
}

/// The popups and dialogs of the sliders, which show even while a slider is hidden, and the animations that run
/// before the widget is drawn.
pub(super) fn before(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    scrollbars::reconcile_track_slider_settings(app);
    // a slider being dragged moves the Timeline with it as it goes, not a moment behind
    if matches!(app.tl.drag, Some(super::Drag::ZoomBar { .. })) || app.tl.track_slider_dragging {
        instant_motion(&ctx, 2);
    }
    // the Hide Slider window: a dialog of its own, shown even after the bar itself is gone
    scrollbars::zoombar_hide_dialog(app, &ctx);
    // and the sliders' settings, reachable from the Timeline's own menu while they are hidden
    scrollbars::zoombar_settings_popup(app, ui);
    scrollbars::track_slider_settings_popup(app, ui);
}

/// Keep the zoom targets within the limits of the width the widget showed last, and run the track sliders' animation.
pub(super) fn limits(app: &mut FilmcraftApp, ctx: &egui::Context, seq: &Sequence) {
    let width = app.last_timeline_width;
    let seconds = seq.duration().seconds();
    geometry::clamp_zoom_to_width(&mut app.ui.timeline, seconds, width, app.session.state.timeline_ui.max_zoom_secs());
    // the view stays within the Timeline's length; a drag may carry it past, and the drop then lengthens the Timeline
    if width > 1.0 && !ctx.input(|i| i.pointer.any_down()) {
        // Playhead Centering holds a playhead near the end in the middle
        let centred = app.session.state.timeline_ui.playhead_centering.then(|| app.session.precise_playhead().seconds().min(seconds));
        let v = &mut app.ui.timeline;
        for (scroll, pps) in [(&mut v.scroll, v.pps), (&mut v.target_scroll, v.target_pps)] {
            let middle = centred.map_or(0.0, |playhead| playhead - f64::from(width) / (2.0 * pps.max(1e-6)));
            *scroll = scroll.min(geometry::max_scroll(seconds, width, pps).max(middle));
        }
    }
    scrollbars::animate_track_sliders(app, ctx);
}

fn instant_key() -> egui::Id {
    egui::Id::unique("timeline-instant-motion")
}

fn saved_animation_time_key() -> egui::Id {
    egui::Id::unique("timeline-saved-animation-time")
}

/// Asks for the next `frames` frames to run with no easing anywhere: the Timeline widget eases the zoom it shows toward
/// the zoom it is given, which would trail behind a slider that is being dragged and make a key's zoom glide in. The
/// runtime reads egui's animation time at the start of a pass, so the switch is made before the pass, in [`WheelHook`].
pub(super) fn instant_motion(ctx: &egui::Context, frames: u8) {
    let now = ctx.data(|d| d.get_temp::<u8>(instant_key())).unwrap_or(0);
    ctx.data_mut(|d| d.insert_temp(instant_key(), now.max(frames)));
    ctx.request_repaint();
}

fn apply_motion(ctx: &egui::Context) {
    let frames = ctx.data(|d| d.get_temp::<u8>(instant_key())).unwrap_or(0);
    let saved = ctx.data(|d| d.get_temp::<f32>(saved_animation_time_key()));
    if frames > 0 {
        ctx.data_mut(|d| d.insert_temp(instant_key(), frames - 1));
        if saved.is_none() {
            let time = ctx.global_style().animation_time;
            ctx.data_mut(|d| d.insert_temp(saved_animation_time_key(), time));
            ctx.global_style_mut(|style| style.animation_time = 0.0);
        }
        // the frame after the last instant one runs at the normal speed again: it needs a pass to say so
        ctx.request_repaint();
    } else if let Some(time) = saved {
        ctx.data_mut(|d| d.remove_temp::<f32>(saved_animation_time_key()));
        ctx.global_style_mut(|style| style.animation_time = time);
    }
}

fn wheel_rect_key() -> egui::Id {
    egui::Id::unique("timeline-wheel-rect")
}

fn wheel_heights_key() -> egui::Id {
    egui::Id::unique("timeline-wheel-heights")
}

/// What the wheel hook needs to know about the Timeline, written by [`wheel`] each frame.
#[derive(Clone)]
struct WheelSettings {
    widget: Rect,
    inverted: bool,
    binding: String,
    fast_scroll: Option<String>,
    /// A slider is grabbed: the wheel belongs to it.
    blocked: bool,
}

/// The wheel over the Timeline, in the frame's raw input, after the runtime has merged the injected events and before
/// it reads the wheel (it reads it once, at the start of the frame). The widget scrolls and zooms by the wheel as it
/// comes; the two things the sliders add are done here: Shift + wheel (or the Controls binding for it) changes the
/// height of the tracks under the pointer, which the widget would otherwise read as a scroll in time, and Invert
/// Scrolling turns every other turn of the wheel around. The height changes are kept for [`wheel`], which has the
/// sequence at hand.
pub(super) struct WheelHook;

impl egui::Plugin for WheelHook {
    fn debug_name(&self) -> &'static str {
        "filmcraft-timeline-wheel"
    }

    fn input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        apply_motion(ctx);
        wheel_raw(ctx, raw);
    }
}

fn wheel_raw(ctx: &egui::Context, raw: &mut egui::RawInput) {
    if !raw.events.iter().any(|event| matches!(event, egui::Event::MouseWheel { .. })) {
        return;
    }
    let Some(settings) = ctx.data(|d| d.get_temp::<WheelSettings>(wheel_rect_key())) else { return };
    let moved = raw.events.iter().rev().find_map(|event| if let egui::Event::PointerMoved(at) = event { Some(*at) } else { None });
    let Some(pointer) = moved.or_else(|| ctx.pointer_latest_pos()).filter(|p| settings.widget.contains(*p)) else { return };
    // While a slider is grabbed the wheel belongs to it: the tracks below must not scroll underneath the grab.
    if settings.blocked {
        return;
    }
    let mut heights = Vec::new();
    for event in &mut raw.events {
        let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
        let points = match unit {
            egui::MouseWheelUnit::Point => 1.0,
            egui::MouseWheelUnit::Line => 24.0,
            egui::MouseWheelUnit::Page => 240.0,
        };
        let name = format!(
            "{}{}{}Scroll",
            if modifiers.ctrl || modifiers.mac_cmd { "Ctrl + " } else { "" },
            if modifiers.shift { "Shift + " } else { "" },
            if modifiers.alt { "Alt + " } else { "" },
        );
        // macOS delivers Shift + wheel sideways: the wheel's own axis is whichever one moved
        let turn = if delta.y == 0.0 { delta.x } else { delta.y } * points;
        if settings.binding == name && settings.fast_scroll.as_deref() != Some(name.as_str()) && turn != 0.0 {
            heights.push((turn, pointer.y));
            *delta = egui::Vec2::ZERO;
        } else if settings.inverted {
            *delta = -*delta;
        }
    }
    if !heights.is_empty() {
        ctx.data_mut(|d| d.insert_temp(wheel_heights_key(), heights));
    }
}

/// Remembers where the Timeline's wheel is read and applies the track-height turns [`wheel_raw`] took from the wheel.
pub(super) fn wheel(app: &mut FilmcraftApp, ctx: &egui::Context, widget: Rect, seq: &Sequence) {
    let ui_settings = &app.session.state.timeline_ui;
    let settings = WheelSettings {
        widget,
        inverted: ui_settings.inverted_controls,
        binding: ui_settings.timeline_control_bindings.first().filter(|binding| !binding.is_empty()).cloned().unwrap_or_else(|| "Shift + Scroll".to_owned()),
        fast_scroll: ui_settings.timeline_control_bindings.get(1).filter(|binding| !binding.is_empty()).cloned(),
        blocked: matches!(app.tl.drag, Some(super::Drag::ZoomBar { .. })) || app.tl.track_slider_dragging,
    };
    ctx.data_mut(|d| d.insert_temp(wheel_rect_key(), settings));
    let Some(heights) = ctx.data_mut(|d| d.remove_temp::<Vec<(f32, f32)>>(wheel_heights_key())) else { return };
    let Some((split_y, content_top, audio_height)) = app.tl.layout.as_ref().map(|l| (l.split_y, l.content.min.y, l.audio_bottom - l.audio_top)) else { return };
    let inverted = app.session.state.timeline_ui.inverted_controls;
    let (video_slots, audio_slots) = pane_slots(app, seq);
    for (turn, y) in heights {
        let video = y < split_y;
        let tv = &mut app.ui.timeline;
        let (height, scroll, window, (slots, count)) = if video {
            (&mut tv.video_track_h, &mut tv.v_scroll, (split_y - content_top).max(1.0), video_slots)
        } else {
            (&mut tv.audio_track_h, &mut tv.a_scroll, audio_height.max(1.0), audio_slots)
        };
        let min = scrollbars::track_min_height(window, slots.max(count));
        let max = 220.0f32.max(min * 2.0);
        let factor = (turn / 600.0).clamp(-0.3, 0.3) * if inverted { -1.0 } else { 1.0 };
        let old_max = (slots * *height - window).max(0.0);
        let fraction = if old_max > 0.0 { (*scroll / old_max).clamp(0.0, 1.0) } else { 0.0 };
        *height = (*height * (1.0 + factor)).clamp(min, max);
        *scroll = fraction * (slots * *height - window).max(0.0);
    }
    app.tl.track_anim = None;
}

/// The room the widget has for its video and audio panes, the Mix row under the audio pane and the gap between them
/// included: from the top of the tracks to the bottom of the widget (the rect the widget is shown at, timer room
/// already taken out).
pub(super) fn pane_room(widget: Rect) -> f32 {
    (widget.max.y - (widget.min.y + TOP_H)).max(0.0)
}

/// Where the track panes begin, under the toolbar and the ruler of the widget shown at `widget`.
pub(super) fn rows_top(widget: Rect) -> f32 {
    widget.min.y + TOP_H
}

/// The height of the Mix row under the audio pane: none while it is hidden.
pub(super) fn master_h(app: &FilmcraftApp) -> f32 {
    if app.session.state.timeline_ui.mix_track_shown { PANE_MASTER_H } else { 0.0 }
}

/// The Mix row itself, across the headers and the lanes, while it is shown.
pub(super) fn mix_row(app: &FilmcraftApp, bands: &Bands) -> Option<Rect> {
    let height = master_h(app);
    (height > 0.0).then(|| Rect::from_min_max(pos2(bands.full.min.x, bands.widget.max.y - height), bands.widget.max))
}

/// Each pane's content in track heights, video then audio: the sum of its tracks' height factors (1 each unless its
/// line was dragged) and the number of its tracks, both with the third of a height left free for a new track.
fn pane_slots(app: &FilmcraftApp, seq: &Sequence) -> ((f32, f32), (f32, f32)) {
    let scales = &app.session.state.timeline_ui.track_scales;
    let of = |tracks: &[filmcraft_project::Track]| {
        let sum: f32 = tracks.iter().map(|t| scales.get(&t.id.0).copied().unwrap_or(1.0)).sum();
        (sum + 1.0 / 3.0, tracks.len() as f32 + 1.0 / 3.0)
    };
    (of(&seq.video_tracks), of(&seq.audio_tracks))
}

/// The share the widget's divider needs for the video and audio tracks to show `split` (a half is the same height each)
/// of what the two panes leave once the Mix row and the gap are taken out. The widget itself shares all the room, the Mix
/// row included, so a plain half would show more video than audio.
pub(super) fn widget_share(split: f32, room: f32, master: f32) -> f32 {
    let tracks = room - master - PANE_DIVIDER_H;
    if room <= 0.0 || tracks <= 0.0 { split } else { (split * tracks / room).clamp(0.0, 1.0) }
}

/// The reverse of `widget_share`: the split a share the widget landed on shows.
pub(super) fn split_of_widget_share(share: f32, room: f32, master: f32) -> f32 {
    let tracks = room - master - PANE_DIVIDER_H;
    if room <= 0.0 || tracks <= 0.0 { share } else { (share * room / tracks).clamp(0.0, 1.0) }
}

/// The track panes as the sliders need them, read from the widget's shown rows and the panel's geometry.
struct Panes {
    video: Rect,
    audio: Rect,
    tracks: Rect,
    split_y: f32,
    content: Rect,
    /// The room the caption tracks take above the video pane.
    captions: f32,
}

fn panes(app: &FilmcraftApp, bands: &Bands, rows: &[TimelineRow], seq: &Sequence) -> Panes {
    use craft::timeline::TrackKind;
    let tv = &app.ui.timeline;
    let widget = bands.widget;
    let left = rows.first().map_or(widget.min.x + tv.header_w, |row| row.lane_left);
    let top = widget.min.y + TOP_H - bands.shift;
    let bottom = widget.max.y - master_h(app);
    // The audio pane starts where its first track would with no scroll; the video pane ends a divider above it. With
    // no audio track shown, the video pane's first track ends where the video pane does.
    let first = |kind: TrackKind, index: usize| {
        let track = |id: filmcraft_project::TrackId| rows.iter().find(|row| row.track.0 == id.0);
        match kind {
            TrackKind::Video => seq.video_tracks.get(index).and_then(|t| track(t.id)),
            _ => seq.audio_tracks.get(index).and_then(|t| track(t.id)),
        }
    };
    let split_y = match (first(TrackKind::Audio, 0), first(TrackKind::Video, 0)) {
        (Some(audio), _) => audio.rect.min.y + tv.a_scroll - PANE_DIVIDER_H,
        (None, Some(video)) => video.rect.max.y - tv.v_scroll,
        (None, None) => app.tl.layout.as_ref().map_or(top + (bottom - top - PANE_DIVIDER_H).max(0.0) * tv.split, |l| l.split_y),
    };
    let tracks = Rect::from_min_max(pos2(left, top), widget.max);
    // The caption tracks stand above the video tracks in room of their own, which these never scroll into: the video pane
    // starts under them, as the audio pane ends above the Mix row.
    let under_captions = rows.iter().filter(|row| row.kind == TrackKind::Caption).map(|row| row.rect.max.y).fold(top, f32::max).min(split_y).max(top);
    let video = Rect::from_min_max(pos2(widget.min.x, under_captions), pos2(widget.max.x, split_y));
    let audio = Rect::from_min_max(pos2(widget.min.x, split_y + PANE_DIVIDER_H), pos2(widget.max.x, bottom));
    let content = Rect::from_min_max(pos2(left, top), pos2(widget.max.x, widget.max.y));
    Panes { video, audio, tracks, split_y, content, captions: under_captions - top }
}

/// Draw the bar and the side sliders over their bands and apply what their Controls bindings asked for.
pub(super) fn after(app: &mut FilmcraftApp, ui: &mut egui::Ui, bands: &Bands, seq: &Sequence, rows: &[TimelineRow]) {
    let ctx = ui.ctx().clone();
    let tokens = Tokens::for_dark(app.ui.dark);
    let (nv, na) = (seq.video_tracks.len(), seq.audio_tracks.len());
    let panes = panes(app, bands, rows, seq);
    app.tl.audio_room = panes.audio.height();
    app.tl.layout = Some(super::Layout {
        content: panes.content,
        ruler: Rect::from_min_max(pos2(panes.content.min.x, bands.widget.min.y + TOP_H - bands.shift - 24.0), pos2(panes.content.max.x, panes.content.min.y)),
        rows: rows
            .iter()
            .filter_map(|row| {
                let track = filmcraft_project::TrackId(row.track.0);
                let (kind, index) = if let Some(i) = seq.video_tracks.iter().position(|t| t.id == track) {
                    (filmcraft_project::TrackKind::Video, i)
                } else {
                    (filmcraft_project::TrackKind::Audio, seq.audio_tracks.iter().position(|t| t.id == track)?)
                };
                Some(super::LayoutRow { track, kind, index, rect: row.rect })
            })
            .collect(),
        pps: app.ui.timeline.target_pps,
        scroll: app.ui.timeline.target_scroll,
        split_y: panes.split_y,
        audio_top: panes.audio.min.y,
        audio_bottom: panes.audio.max.y,
        v_scroll: app.ui.timeline.v_scroll,
        a_scroll: app.ui.timeline.a_scroll,
    });
    track_lines(app, ui, &panes, rows);
    for (at, (row, y)) in track_edges(&panes, rows).into_iter().enumerate() {
        let line = Rect::from_x_y_ranges(row.rect.min.x..=panes.content.max.x, y - 1.0..=y + 1.0);
        app.auto.add(&format!("timeline.trackLine.{at}"), line, "Track line");
    }
    paint_track_lines(app, ui, &panes, rows, mix_row(app, bands));
    divider_reset(app, ui, &panes, rows, nv > 0 && na > 0, bands);
    let ((video_slots, video_count), (audio_slots, audio_count)) = pane_slots(app, seq);
    let min_v = scrollbars::track_min_height(panes.video.height(), video_slots.max(video_count));
    let min_a = scrollbars::track_min_height(panes.audio.height(), audio_slots.max(audio_count));
    app.ui.timeline.video_track_h = app.ui.timeline.video_track_h.max(min_v);
    app.ui.timeline.audio_track_h = app.ui.timeline.audio_track_h.max(min_a);
    let Bands { full, place, .. } = *bands;
    // The widget's own bars lie under the sliders, past its clip; whatever cursor it asks for there is not the sliders'.
    if ctx.pointer_hover_pos().is_some_and(|p| full.contains(p) && !bands.widget.contains(p)) {
        scrollbars::slider_cursor(&ctx, egui::CursorIcon::Default);
    }

    // the zoom bar is not even called while hidden: nothing of it may run
    app.tl.zoombar_point_cursor = false;
    if !place.bar_hidden {
        let bar = if place.bar_top {
            Rect::from_min_max(pos2(full.min.x + 7.0, full.min.y + 2.0), pos2(full.max.x - 7.0, full.min.y + scrollbars::SCROLLBAR_H - 2.0))
        } else {
            Rect::from_min_max(pos2(full.min.x + 7.0, full.max.y - scrollbars::SCROLLBAR_H + 2.0), pos2(full.max.x - 7.0, full.max.y - 2.0))
        };
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("timeline-zoom-slider-rect"), bar));
        let frame_seconds = seq.settings.frame_rate.frame_duration().seconds();
        scrollbars::draw_zoom_scrollbar(app, ui, bar, panes.content.width(), seq, frame_seconds, &tokens);
    }
    if let Some(dy) = ui.data_mut(|d| d.remove_temp::<f32>(egui::Id::unique("timeline-control-tracks-dy"))) {
        scrollbars::resize_track_heights_from_control(
            app,
            &ctx,
            scrollbars::TrackHeightControlLayout {
                video_area: panes.video,
                audio_area: panes.audio,
                band_bottom: slider_room(divider_band(&panes, rows, ctx.pixels_per_point()), ctx.pixels_per_point()).1,
                video_slots,
                audio_slots,
                bar_top: place.bar_top,
            },
            dy,
        );
    }
    if let Some(slot) = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::unique("tl-controls-zoom-extra-action"))) {
        controls_action(app, &ctx, seq, &panes, slot, (min_v, min_a));
    }
    // Each side's rows as the sliders measure them: every track with its own height, drawn no shorter or taller than
    // the widget allows.
    let factors = |tracks: &[filmcraft_project::Track]| -> Vec<f32> {
        tracks.iter().map(|t| app.session.state.timeline_ui.track_scales.get(&t.id.0).copied().unwrap_or(1.0)).collect()
    };
    let (video_factors, audio_factors) = (factors(&seq.video_tracks), factors(&seq.audio_tracks));
    let sizes = craft::timeline::ui::stack::TrackSizes::of(&craft::ui::runtime::env::Env::of(ui).tokens);
    scrollbars::draw_track_sliders(
        app,
        ui,
        scrollbars::TrackSliderLayout {
            rect: full,
            video_area: panes.video,
            captions_h: panes.captions,
            audio_area: panes.audio,
            tracks_area: panes.tracks,
            band: slider_room(divider_band(&panes, rows, ctx.pixels_per_point()), ctx.pixels_per_point()),
            video_rows: scrollbars::Rows { scales: &video_factors, least: sizes.least, most: sizes.most, lead: true },
            audio_rows: scrollbars::Rows { scales: &audio_factors, least: sizes.least, most: sizes.most, lead: false },
            min_v,
            min_a,
            bar_top: place.bar_top,
            side_left: place.side_left,
            tracks_hidden: place.tracks_hidden,
        },
        &tokens,
    );
    scrollbars::promote_slider_dialogs(app, &ctx);
    if app.tl.zoombar_cursor_lock.is_some() && (app.tl.track_slider_dragging || matches!(app.tl.drag, Some(super::Drag::ZoomBar { .. }))) {
        scrollbars::hide_slider_cursor(&ctx);
    } else if app.tl.zoombar_cursor_lock.is_none() {
        // An edge drag that moves shows the resize cursor; the circles otherwise keep the normal arrow.
        if app.tl.zoombar_resize_cursor {
            scrollbars::slider_cursor(&ctx, egui::CursorIcon::ResizeHorizontal);
        }
    }
}

/// The black line between the video and audio tracks: its whole width, the gap the two panes leave between their last
/// visible rows, and a few points either side so it is easy to hit.
fn divider_line(panes: &Panes, rows: &[TimelineRow]) -> Rect {
    use craft::timeline::TrackKind;
    const REACH: f32 = DIVIDER_REACH;
    let shown = |video: bool| rows.iter().filter(move |row| (row.kind == TrackKind::Video) == video && row.visible.height() > 0.0);
    let video_bottom = shown(true).map(|row| row.visible.max.y).fold(f32::NEG_INFINITY, f32::max);
    let audio_top = shown(false).map(|row| row.visible.min.y).fold(f32::INFINITY, f32::min);
    let from_rows = video_bottom.is_finite() && audio_top.is_finite() && audio_top >= video_bottom && audio_top - video_bottom <= 30.0;
    let (top, bottom) = if from_rows {
        (video_bottom.min(panes.split_y), audio_top.max(panes.split_y + PANE_DIVIDER_H))
    } else {
        (panes.split_y, panes.split_y + PANE_DIVIDER_H)
    };
    Rect::from_min_max(pos2(panes.video.min.x, top - REACH), pos2(panes.video.max.x, bottom + REACH))
}

/// Where the widget's gap between the two panes begins and ends.
fn pane_gap(panes: &Panes, rows: &[TimelineRow]) -> (f32, f32) {
    let line = divider_line(panes, rows);
    (line.min.y + DIVIDER_REACH, line.max.y - DIVIDER_REACH)
}

/// The black line's top and bottom: whole physical pixels, centred on the widget's gap between the two panes.
fn divider_band(panes: &Panes, rows: &[TimelineRow], ppp: f32) -> (f32, f32) {
    let (top, bottom) = pane_gap(panes, rows);
    let first = ((top + bottom) / 2.0 * ppp - BAND_PIXELS / 2.0).round();
    (first / ppp, (first + BAND_PIXELS) / ppp)
}

/// The room the track sliders leave around the black line: the same whole pixels from both of its edges.
fn slider_room(band: (f32, f32), ppp: f32) -> (f32, f32) {
    (band.0 - SLIDER_GAP_PIXELS / ppp, band.1 + SLIDER_GAP_PIXELS / ppp)
}

/// Paint the black line across the whole Timeline, the track-slider column included, out to the outer edge: one band,
/// without the widget's thin rules above and along its foot. The playhead still crosses it.
fn paint_divider_band(app: &FilmcraftApp, ui: &egui::Ui, band: (f32, f32), bands: &Bands, rows: &[TimelineRow]) {
    let full = bands.full;
    let gap = Rect::from_min_max(pos2(full.min.x, band.0), pos2(full.max.x, band.1));
    if !gap.is_positive() {
        return;
    }
    let fill = DIVIDER_FILL;
    // keep the playhead's line over the band, as the widget draws it
    let hole = app.tl.axis.as_ref().zip(rows.first()).map(|(axis, row)| axis.x_of(app.session.precise_playhead(), row.lane_left)).filter(|x| x.is_finite());
    let painter = ui.painter();
    match hole {
        Some(x) if x > gap.min.x && x < gap.max.x => {
            const HALF: f32 = 1.0;
            painter.rect_filled(Rect::from_min_max(gap.min, pos2((x - HALF).max(gap.min.x), gap.max.y)), 0.0, fill);
            painter.rect_filled(Rect::from_min_max(pos2((x + HALF).min(gap.max.x), gap.min.y), gap.max), 0.0, fill);
        }
        _ => {
            painter.rect_filled(gap, 0.0, fill);
        }
    }
}

/// The black line between the video and audio tracks is not a handle (the widget's own divider handle is ignored in
/// `edits.rs`), and three clicks anywhere along it put it back in the middle.
fn divider_reset(app: &mut FilmcraftApp, ui: &mut egui::Ui, panes: &Panes, rows: &[TimelineRow], both: bool, bands: &Bands) {
    if !both {
        return;
    }
    paint_divider_band(app, ui, divider_band(panes, rows, ui.ctx().pixels_per_point()), bands, rows);
    let line = divider_line(panes, rows);
    // only a look, never a click target: a click target over the line would take the right-click that opens the
    // Timeline's menu from the widget under it
    ui.interact(line, egui::Id::unique("tl-divider-reset"), egui::Sense::hover());
    app.auto.add("timeline.divider", line, "Track divider");
    // the line reaches the Timeline's outer edge, through the track-slider column
    let whole = Rect::from_x_y_ranges(bands.full.min.x..=bands.full.max.x, line.min.y..=line.max.y);
    let triple = ui.input(|i| i.pointer.button_triple_clicked(egui::PointerButton::Primary) && i.pointer.interact_pos().is_some_and(|p| whole.contains(p)));
    if triple {
        app.ui.timeline.split = 0.5;
        ui.ctx().request_repaint();
    }
    // a right click on the line opens the Timeline's menu like one anywhere else on it
    let secondary = ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary).then(|| i.pointer.interact_pos()).flatten());
    if let Some(point) = secondary.filter(|p| whole.contains(*p)) {
        super::menus::open_room_menu(app, point);
    }
}

/// A zoom or track action a Controls binding asked for (`tl-controls-zoom-extra-action`'s slot).
fn controls_action(app: &mut FilmcraftApp, ctx: &egui::Context, seq: &Sequence, panes: &Panes, slot: usize, (min_v, min_a): (f32, f32)) {
    let view_w = panes.content.width();
    let (video_slots, audio_slots) = pane_slots(app, seq);
    let max_zoom = app.session.state.timeline_ui.max_zoom_secs();
    let wheel_delta = ctx.data_mut(|d| d.remove_temp::<f32>(egui::Id::unique("timeline-controls-wheel-delta"))).unwrap_or(0.0);
    match slot {
        4 => {
            let p = ctx.pointer_hover_pos().unwrap_or(panes.content.center());
            let video = p.y < panes.split_y;
            let (height, scroll, window, (slots, count)) = if video {
                (&mut app.ui.timeline.video_track_h, &mut app.ui.timeline.v_scroll, panes.video.height(), video_slots)
            } else {
                (&mut app.ui.timeline.audio_track_h, &mut app.ui.timeline.a_scroll, panes.audio.height(), audio_slots)
            };
            let min = scrollbars::track_min_height(window, slots.max(count));
            let max = 220.0f32.max(min * 2.0);
            let factor = (wheel_delta / 600.0).clamp(-0.3, 0.3);
            if factor != 0.0 {
                let old_max = (slots * *height - window).max(0.0);
                let fraction = if old_max > 0.0 { (*scroll / old_max).clamp(0.0, 1.0) } else { 0.0 };
                *height = (*height * (1.0 + factor)).clamp(min, max);
                let new_max = (slots * *height - window).max(0.0);
                *scroll = fraction * new_max;
            }
        }
        5 => {
            if wheel_delta != 0.0 {
                let sign = if app.session.state.timeline_ui.inverted_controls { 1.0 } else { -1.0 };
                let v = &mut app.ui.timeline;
                v.target_scroll = (v.target_scroll + sign * f64::from(wheel_delta * 10.0) / v.target_pps.max(1e-6)).max(0.0);
                v.scroll = v.target_scroll;
            }
        }
        6 => {
            if wheel_delta != 0.0 {
                if ctx.pointer_hover_pos().is_some_and(|p| p.y < panes.split_y) {
                    app.ui.timeline.v_scroll += wheel_delta;
                } else {
                    app.ui.timeline.a_scroll -= wheel_delta;
                }
            }
        }
        7 => {
            if wheel_delta != 0.0 {
                let p = ctx.pointer_hover_pos().unwrap_or(panes.content.center());
                let anchor = app.ui.timeline.target_scroll + f64::from(p.x - panes.content.min.x) / app.ui.timeline.target_pps.max(1e-6);
                let factor = (1.0 + f64::from(wheel_delta) * 0.01).clamp(0.5, 2.0);
                geometry::zoom_about(&mut app.ui.timeline, factor, anchor, view_w, max_zoom);
            }
        }
        8..=10 => {
            let factor = if slot == 10 { 1.0 / 1.6 } else { 1.6 };
            let centering = app.session.state.timeline_ui.playhead_centering;
            let ph = app.session.precise_playhead().seconds();
            let v = &app.ui.timeline;
            let anchor = if centering { ph } else { v.target_scroll + f64::from(view_w) / (2.0 * v.target_pps.max(1e-6)) };
            let was_visible = ph >= v.scroll && ph <= v.scroll + f64::from(view_w) / v.pps.max(1e-6);
            if centering {
                let v = &mut app.ui.timeline;
                v.scroll = (ph - f64::from(view_w) / (2.0 * v.pps.max(1e-6))).max(0.0);
                v.target_scroll = v.scroll;
            }
            app.tl.zoom_anchor = Some((anchor, panes.content.center().x));
            geometry::zoom_about(&mut app.ui.timeline, factor, anchor, view_w, max_zoom);
            if centering {
                let v = &mut app.ui.timeline;
                v.target_scroll = (ph - f64::from(view_w) / (2.0 * v.target_pps.max(1e-6))).max(0.0);
                if !was_visible {
                    v.pps = v.target_pps;
                    v.scroll = v.target_scroll;
                }
            }
        }
        11 | 12 => {
            app.tl.zoom_anchor = None;
            let duration = geometry::timeline_extent(seq.duration().seconds());
            let v = &mut app.ui.timeline;
            v.target_pps = (f64::from(view_w.max(1.0)) / duration.max(1e-9)).min(geometry::max_pps(view_w, max_zoom));
            v.target_scroll = 0.0;
        }
        13 => app.ui.tool = crate::state::Tool::Zoom,
        14 => {
            let v = &mut app.ui.timeline;
            v.video_track_h = v.video_track_h.max(min_v * 1.5).max(120.0);
            v.audio_track_h = v.audio_track_h.max(min_a * 1.5).max(120.0);
        }
        15 => {
            let v = &mut app.ui.timeline;
            (v.video_track_h, v.audio_track_h) = (min_v, min_a);
            (v.v_scroll, v.a_scroll) = (0.0, 0.0);
        }
        16 => app.ui.timeline.audio_track_h = (app.ui.timeline.audio_track_h * 1.25).clamp(min_a, 10000.0),
        17 => app.ui.timeline.audio_track_h = (app.ui.timeline.audio_track_h / 1.25).clamp(min_a, 10000.0),
        _ => {}
    }
}

/// The rows whose bottom edge shows a thin line, each with the height of that edge: every shown edge between two tracks
/// and along the outer edge of a pane, not the one against the black line, which has none.
fn track_edges<'a>(panes: &Panes, rows: &'a [TimelineRow]) -> Vec<(&'a TimelineRow, f32)> {
    let (gap_top, _) = pane_gap(panes, rows);
    rows.iter()
        .filter_map(|row| {
            let y = row.rect.max.y;
            let pane = if row.kind == craft::timeline::TrackKind::Video { panes.video } else { panes.audio };
            let shown = row.visible.height() > 0.0 && (row.visible.max.y - y).abs() < 0.5 && y >= pane.min.y && y <= pane.max.y;
            (shown && (y - gap_top).abs() >= 1.5).then_some((row, y))
        })
        .collect()
}

/// The thin line between two tracks, drawn across the headers and the lanes alike up to the end of the time area just
/// before the track sliders, centred on the edge between the two rows (the widget's own header rules sit inside the
/// row above and are taken out in `timeline.rs`). Not the one against the black line, which has none. The captions
/// tracks have the same line under each, and the Mix row (`mix`) along its top, so they show with the headers hidden.
fn paint_track_lines(app: &FilmcraftApp, ui: &egui::Ui, panes: &Panes, rows: &[TimelineRow], mix: Option<Rect>) {
    let env = craft::ui::runtime::env::Env::of(ui);
    let ink = craft::ui::style::rgba_color(env.tokens.color.line.divider);
    let ppp = ui.ctx().pixels_per_point();
    let width = (env.tokens.stroke.thin * ppp).round().max(1.0);
    // the playhead's line stays over them, as the widget draws it
    let hole = app.tl.axis.as_ref().zip(rows.first()).map(|(axis, row)| axis.x_of(app.session.precise_playhead(), row.lane_left)).filter(|x| x.is_finite());
    // one line from `from` at the height `y`, seen only within `within`
    let line = |from: f32, y: f32, within: egui::Rangef| {
        let painter = ui.painter().with_clip_rect(Rect::from_x_y_ranges(from..=panes.content.max.x, within));
        let top = (y * ppp - width / 2.0).round();
        let at = (top + width / 2.0) / ppp;
        let stroke = egui::Stroke::new(width / ppp, ink);
        let to = panes.content.max.x;
        match hole.filter(|x| *x > from && *x < to) {
            Some(x) => {
                const HALF: f32 = 1.0;
                painter.line_segment([pos2(from, at), pos2(x - HALF, at)], stroke);
                painter.line_segment([pos2(x + HALF, at), pos2(to, at)], stroke);
            }
            None => {
                painter.line_segment([pos2(from, at), pos2(to, at)], stroke);
            }
        }
    };
    for (row, y) in track_edges(panes, rows) {
        let pane = if row.kind == craft::timeline::TrackKind::Video { panes.video } else { panes.audio };
        line(row.rect.min.x, y, pane.y_range());
    }
    let captions = rows.iter().filter(|row| row.kind == craft::timeline::TrackKind::Caption && row.visible.height() > 0.0);
    for row in captions.filter(|row| (row.visible.max.y - row.rect.max.y).abs() < 0.5) {
        line(row.rect.min.x, row.rect.max.y, row.visible.y_range().expand(1.0));
    }
    if let Some(mix) = mix {
        line(mix.min.x, mix.min.y, mix.y_range().expand(1.0));
    }
}

/// A track being made taller or shorter at its line.
#[derive(Clone, Copy)]
pub struct LineDrag {
    track: filmcraft_project::TrackId,
    video: bool,
    /// The track's height when the line was taken, and where the pointer was.
    height: f32,
    from: f32,
}

impl FilmcraftApp {
    /// The height of `track` among tracks `base` tall: its own once its line was dragged.
    pub(super) fn track_height(&self, base: f32, track: filmcraft_project::TrackId) -> f32 {
        match self.session.state.timeline_ui.track_scales.get(&track.0) {
            Some(scale) => line_height(base, *scale),
            None => base,
        }
    }
}

/// The lines a track's height is dragged at, each with its row: the one above a video track and the one below an audio
/// track, so the line stays under the pointer (video tracks grow upward, audio tracks downward).
fn line_handles<'a>(panes: &Panes, rows: &'a [TimelineRow]) -> Vec<(&'a TimelineRow, Rect)> {
    use craft::timeline::TrackKind;
    rows.iter()
        .filter_map(|row| {
            let (pane, y, seen) = match row.kind {
                TrackKind::Video => (panes.video, row.rect.min.y, row.visible.min.y),
                TrackKind::Audio => (panes.audio, row.rect.max.y, row.visible.max.y),
                _ => return None,
            };
            let shown = row.visible.height() > 0.0 && (seen - y).abs() < 0.5 && y >= pane.min.y - 0.5 && y <= pane.max.y + 0.5;
            shown.then(|| (row, Rect::from_x_y_ranges(row.rect.min.x..=panes.content.max.x, y - LINE_REACH..=y + LINE_REACH)))
        })
        .collect()
}

/// The lines between the tracks: dragging one makes the track beside it (`line_handles`) taller or shorter, and the
/// pointer is a vertical arrow over it. The widget's own edge handles do nothing (`edits.rs`), so everywhere else near a
/// row's edge the pointer stays the normal one.
fn track_lines(app: &mut FilmcraftApp, ui: &mut egui::Ui, panes: &Panes, rows: &[TimelineRow]) {
    let ctx = ui.ctx().clone();
    let mut over = false;
    for (row, handle) in line_handles(panes, rows) {
        let track = filmcraft_project::TrackId(row.track.0);
        let response = ui.interact(handle, ui.scope_id().with(("track-line", track.0)), egui::Sense::drag());
        over |= response.hovered();
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ctx.input(|i| i.pointer.press_origin())
        {
            let video = row.kind == craft::timeline::TrackKind::Video;
            let base = if video { app.ui.timeline.video_track_h } else { app.ui.timeline.audio_track_h };
            app.tl.line_drag = Some(LineDrag { track, video, height: app.track_height(base, track), from: origin.y });
        }
    }
    if let Some(drag) = app.tl.line_drag {
        match ctx.input(|i| i.pointer.latest_pos().filter(|_| i.pointer.primary_down())) {
            Some(pointer) => {
                let moved = if drag.video { drag.from - pointer.y } else { pointer.y - drag.from };
                let base = if drag.video { app.ui.timeline.video_track_h } else { app.ui.timeline.audio_track_h };
                let scale = (drag.height + moved).clamp(LINE_MIN_H, LINE_MAX_H) / base.max(1.0);
                app.session.state.timeline_ui.track_scales.insert(drag.track.0, scale);
                app.tl.track_anim = None;
                ctx.request_repaint();
            }
            None => {
                app.tl.line_drag = None;
                app.session.project_view_changed();
                ctx.request_repaint();
            }
        }
    }
    if app.tl.line_drag.is_some() || over {
        scrollbars::slider_cursor(&ctx, egui::CursorIcon::ResizeVertical);
    } else if near_row_edge(ui, panes, rows) {
        scrollbars::slider_cursor(&ctx, egui::CursorIcon::Default);
    }
}

/// Whether the pointer, or the press it still holds, is where the widget would take a grab of a row's edge: a reach each
/// side of a row's bottom edge, in the headers and along the lanes alike, and at the top of the highest video track.
fn near_row_edge(ui: &egui::Ui, panes: &Panes, rows: &[TimelineRow]) -> bool {
    use craft::timeline::TrackKind;
    let ctx = ui.ctx();
    let Some(pointer) = ctx.pointer_hover_pos() else { return false };
    let reach = craft::ui::runtime::env::Env::of(ui).tokens.size.hit.target / 2.0;
    let black_line = divider_line(panes, rows);
    let top_video =
        rows.iter().filter(|row| row.kind == TrackKind::Video && row.visible.height() > 0.0).map(|row| row.rect.min.y).fold(f32::INFINITY, f32::min);
    let near_line = |at: egui::Pos2| {
        !black_line.contains(at)
            && rows.iter().any(|row| {
                let video = row.kind == TrackKind::Video;
                let (left, right) = (row.rect.min.x, row.rect.max.x.max(panes.content.max.x));
                // beside the black line the bottom edge sits a little above it, as the widget keeps the line's own grab
                let bottom = row.rect.max.y - if video && (row.rect.max.y - pane_gap(panes, rows).0).abs() < 1.5 { DIVIDER_REACH } else { 0.0 };
                let below = if video { 0.0 } else { reach };
                let bottom_zone = row.visible.height() > 0.0
                    && (row.visible.max.y - row.rect.max.y).abs() < 0.5
                    && Rect::from_x_y_ranges(left..=right, bottom - reach..=bottom + below).contains(at);
                let top_zone = video
                    && (row.rect.min.y - top_video).abs() < 0.5
                    && Rect::from_x_y_ranges(left..=right, row.rect.min.y - reach..=row.rect.min.y + reach).contains(at);
                bottom_zone || top_zone
            })
    };
    // a press that began on a line keeps the normal pointer while it moves away from it
    let held = ctx.input(|i| i.pointer.any_down().then(|| i.pointer.press_origin()));
    match held {
        Some(origin) => origin.is_some_and(near_line),
        None => near_line(pointer),
    }
}
