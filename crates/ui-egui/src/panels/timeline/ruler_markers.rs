//! The ruler's compact marker look: each marker is a small pin in the ruler instead of a flag in a row of
//! its own. The widget still lays out its flags, so this takes their paint out of the pass, covers the places where
//! they would still take the pointer, and draws the pins over the ruler's ticks with a press, a drag, a double click and
//! a right click of their own. The ruler's menu rows are here too.

use egui::{CursorIcon, Rect, Shape, pos2, vec2};
use filmcraft_project::Marker;
use filmcraft_time::Tick;

use super::FilmcraftApp;

/// A marker's pin: the width and height of its head and the width of the stem under it, in points.
const HEAD_W: f32 = 10.0;
const HEAD_H: f32 = 9.0;
const STEM_W: f32 = 3.0;
/// How far the flags' outline reaches under their row.
const FLAG_SPILL: f32 = 3.0;
/// What the Work Area Bar takes off the bottom of the ruler's rows, and how far it lifts the ticks.
const WORK_BAR_PAD: f32 = 12.0;
const WORK_BAR_LIFT: f32 = 8.0;

/// The height, from the ruler's top, of the row the widget keeps for its marker flags.
const FLAG_ROW: f32 = 30.0;

/// Where a line starts below the ruler's top (the tick row, under the time labels) and how far above its bottom it ends
/// (the work area's bar).
const LINE_TOP: f32 = 43.0;
const LINE_BOTTOM_PAD: f32 = 2.0;

/// A compact marker being dragged: its end, or the whole of it, from where it was to where it is now.
#[derive(Clone, Copy)]
struct PinDrag {
    marker: u64,
    length: bool,
    was: (Tick, Tick),
    now: (Tick, Tick),
}

fn drag_key() -> egui::Id {
    egui::Id::unique("timeline-compact-marker-drag")
}

/// How far each side of a pin's middle it takes the pointer.
const PIN_REACH: f32 = 6.0;

/// The time axis the pins stand on, and the sequence whose markers they are.
struct Track<'a> {
    axis: &'a craft::timeline::ui::TimeAxis,
    lane_left: f32,
    seq: &'a filmcraft_project::Sequence,
}

/// Draws the sequence's markers as pins in place of the widget's flags, taking those out of the shapes it painted from
/// `from` on, and gives the pins what the flags answer to. `lane_left` is where the time axis starts.
pub(super) fn show(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    layer: egui::LayerId,
    from: usize,
    axis: &craft::timeline::ui::TimeAxis,
    lane_left: f32,
    seq: &filmcraft_project::Sequence,
) {
    let ctx = ui.ctx().clone();
    let Ok(ruler) = crate::control::keyed_rect(&ctx, "timeline.ruler") else { return };
    let flags = Rect::from_min_max(ruler.min, pos2(ruler.max.x, ruler.min.y + FLAG_ROW));
    // the flags: whatever the widget painted entirely inside the marker row
    let readout = playhead_readout(app, seq);
    let mut label: Option<Rect> = None;
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let inside: Vec<usize> = list
            .all_entries()
            .enumerate()
            .skip(from)
            .filter(|(_, clipped)| {
                let bounds = clipped.shape.visual_bounding_rect();
                bounds.is_positive()
                    && bounds.min.y >= flags.min.y
                    && bounds.max.y <= flags.max.y + FLAG_SPILL
                    && bounds.intersects(flags)
                    && !matches!(clipped.shape, Shape::Text(_))
            })
            .map(|(at, _)| at)
            .collect();
        for at in inside {
            list.reset_shape(egui::layers::ShapeIdx(at));
        }
        for (_, clipped) in list.all_entries().enumerate().skip(from) {
            if let Shape::Text(text) = &clipped.shape
                && text.galley.text() == readout
            {
                label = Some(clipped.shape.visual_bounding_rect());
            }
        }
    });
    let view = Track { axis, lane_left, seq };
    cover_flags(app, ui, &view);
    pins(app, ui, layer, ruler, label, &view);
}

/// The widget's flags are not drawn, yet still take the pointer where they were: there the ruler scrubs and opens its
/// menu as it does beside them.
fn cover_flags(app: &mut FilmcraftApp, ui: &mut egui::Ui, view: &Track<'_>) {
    let &Track { axis, lane_left, seq } = view;
    let ctx = ui.ctx().clone();
    for marker in &seq.markers {
        let Ok(flag) = crate::control::keyed_rect(&ctx, &format!("timeline.marker.{}", marker.id.0)) else { continue };
        let end = (marker.duration > Tick::ZERO).then(|| {
            let x = axis.x_of(marker.start + marker.duration, lane_left);
            Rect::from_min_max(pos2(x - flag.width() / 2.0, flag.top()), pos2(x + flag.width() / 2.0, flag.bottom()))
        });
        for (part, rect) in [Some(flag), end].into_iter().enumerate() {
            let Some(rect) = rect.filter(|rect| rect.right() > lane_left) else { continue };
            let rect = rect.with_min_x(rect.min.x.max(lane_left));
            let response = ui.interact(rect, egui::Id::unique(("timeline-flag-cover", marker.id.0, part)), egui::Sense::click_and_drag());
            if response.is_pointer_button_down_on()
                && ctx.input(|i| i.pointer.primary_down())
                && let Some(pointer) = ctx.input(|i| i.pointer.latest_pos())
            {
                let rate = seq.settings.frame_rate;
                let to = rate.snap_nearest(axis.tick_at(pointer.x, lane_left)).max(Tick::ZERO);
                app.stop_for_scrub();
                app.session.set_playhead(to);
            }
            if response.secondary_clicked()
                && let Some(point) = response.interact_pointer_pos()
            {
                super::menus::open_ruler_menu(app, point);
            }
        }
    }
}

fn pins(app: &mut FilmcraftApp, ui: &mut egui::Ui, layer: egui::LayerId, ruler: Rect, label: Option<Rect>, view: &Track<'_>) {
    let &Track { axis, lane_left, seq } = view;
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let painter = egui::Painter::new(ctx.clone(), layer, ruler.with_min_x(ruler.min.x.max(lane_left)));
    let (lift, pad) = if seq.work_area.is_some() { (WORK_BAR_LIFT, WORK_BAR_PAD) } else { (0.0, LINE_BOTTOM_PAD) };
    let (top, bottom) = (ruler.min.y + LINE_TOP - lift, ruler.max.y - pad);
    let mut drag = ctx.data(|d| d.get_temp::<PinDrag>(drag_key()));
    // a drag ends with the button, wherever that is let go, and Escape drops it
    if drag.is_some() && (crate::framework::take_window_cancel(&ctx) || !ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released())) {
        drag = None;
    }
    for marker in &seq.markers {
        let id = marker.id.0;
        let (start, duration) = drag.filter(|drag| drag.marker == id).map_or((marker.start, marker.duration), |drag| drag.now);
        let x_of = |time: Tick| (axis.x_of(time, lane_left) * ppp).round() / ppp;
        let middle = x_of(start);
        let end = (duration > Tick::ZERO).then(|| x_of(start + duration));
        let fill = bright(marker.custom_color.map_or_else(|| app.session.prefs.labels.rgb(marker.color), |c| c.0));
        let head = Rect::from_min_max(pos2(middle - HEAD_W / 2.0, top), pos2(middle + HEAD_W / 2.0, top + HEAD_H));
        let under_label = drag.is_none_or(|drag| drag.marker != id) && label.is_some_and(|label| head.intersects(label.expand2(vec2(4.0, 0.0))));
        // a marker with a length: a band to its end, which a drag of the end changes
        if let Some(end) = end {
            painter.rect_filled(Rect::from_min_max(pos2(middle, top), pos2(end, top + 3.0)), 0.0, fill.gamma_multiply(0.6));
            painter.rect_filled(Rect::from_min_max(pos2(end - 1.0, top), pos2(end + 1.0, top + HEAD_H)), 0.0, fill);
        }
        if !under_label {
            // a solid pin: a pointed head over a stem, unlike the thin upright ticks around it
            let shoulder = head.min.y + HEAD_H * 0.6;
            let points = vec![head.left_top(), head.right_top(), pos2(head.max.x, shoulder), head.center_bottom(), pos2(head.min.x, shoulder)];
            painter.add(Shape::convex_polygon(points, fill, egui::Stroke::NONE));
            painter.rect_filled(Rect::from_min_max(pos2(middle - STEM_W / 2.0, shoulder), pos2(middle + STEM_W / 2.0, bottom)), 0.0, fill);
        }
        // the end first: where the two overlap the pin takes the pointer
        for (is_end, x) in [(true, end), (false, (!under_label).then_some(middle))] {
            let Some(x) = x.filter(|x| *x > lane_left - 1.0 && *x < ruler.max.x + PIN_REACH) else { continue };
            let hit = Rect::from_min_max(pos2((x - PIN_REACH).max(lane_left - 1.0), top), pos2(x + PIN_REACH, bottom));
            let response = ui.interact(hit, egui::Id::unique(("timeline-compact-marker", id, is_end)), egui::Sense::click_and_drag());
            if !is_end {
                app.auto.add(&format!("timeline.compactMarker.{id}"), hit, &marker.name);
            }
            pin_events(app, &ctx, &response, marker, is_end, &mut drag, view);
            if response.hovered() || response.dragged() {
                super::scrollbars::slider_cursor(&ctx, if is_end { CursorIcon::ResizeHorizontal } else { CursorIcon::PointingHand });
            }
            let tip = [marker.name.as_str(), marker.comment.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
            if !tip.is_empty() && drag.is_none() {
                response.on_hover_text(tip);
            }
        }
    }
    ctx.data_mut(|d| match drag {
        Some(drag) => {
            d.insert_temp(drag_key(), drag);
        }
        None => d.remove::<PinDrag>(drag_key()),
    });
}

/// What the pointer does to a pin, or to the end of a marker with a length: as the flags answer it.
fn pin_events(
    app: &mut FilmcraftApp,
    ctx: &egui::Context,
    response: &egui::Response,
    marker: &Marker,
    is_end: bool,
    drag: &mut Option<PinDrag>,
    view: &Track<'_>,
) {
    let mods = ctx.input(|i| i.modifiers);
    if response.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed()) && !mods.command {
        app.stop_for_scrub();
        app.session.set_playhead(marker.start.max(Tick::ZERO));
    }
    if response.clicked()
        && mods.command
        && !is_end
        && let Err(error) = app.session.execute("markers.delete", serde_json::json!({"marker": marker.id.0}))
    {
        app.ui.status = error.to_string();
    }
    if response.double_clicked() && !mods.command {
        crate::panels::marker_properties::open(app, ctx, marker);
    }
    if response.secondary_clicked()
        && let Some(point) = response.interact_pointer_pos()
    {
        super::menus::open_marker_menu(app, marker.id, marker.start, point);
    }
    if response.drag_started_by(egui::PointerButton::Primary) {
        let was = (marker.start, marker.duration);
        *drag = Some(PinDrag { marker: marker.id.0, length: is_end || mods.alt, was, now: was });
    }
    let Some(held) = drag.as_mut().filter(|drag| drag.marker == marker.id.0) else { return };
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(pointer) = ctx.input(|i| i.pointer.latest_pos())
    {
        let at = settle(app, view, pointer.x, marker.id.0);
        held.now = if held.length { (held.was.0, (at - held.was.0).max(Tick::ZERO)) } else { (at, held.was.1) };
    }
    if response.drag_stopped_by(egui::PointerButton::Primary) {
        if held.now != held.was {
            super::edits::move_marker(app, held.marker, held.now.0, held.now.1);
        }
        *drag = None;
    }
}

/// Where a marker dragged to screen x `x` lands: with snapping on, on the playhead, a clip's edge or another marker
/// close by; else on the frame there.
fn settle(app: &FilmcraftApp, view: &Track<'_>, x: f32, moving: u64) -> Tick {
    const SNAP: f32 = 8.0;
    let &Track { axis, lane_left, seq } = view;
    if app.session.state.snapping {
        let clips = seq.all_tracks().flat_map(|track| track.items.iter().flat_map(|item| [item.start, item.end()]));
        let marks = seq.markers.iter().filter(|marker| marker.id.0 != moving).map(|marker| marker.start);
        let near = clips
            .chain(marks)
            .chain([app.shown_playhead()])
            .map(|time| ((axis.x_of(time, lane_left) - x).abs(), time))
            .filter(|(far, _)| *far <= SNAP)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, time)) = near {
            return time;
        }
    }
    seq.settings.frame_rate.snap_nearest(axis.tick_at(x, lane_left)).max(Tick::ZERO)
}

/// The marker's colour at full strength, so a dark one still stands out on the ruler.
fn bright([r, g, b]: [u8; 3]) -> egui::Color32 {
    const PEAK: f32 = 240.0;
    let gain = (PEAK / f32::from(r.max(g).max(b).max(1))).max(1.0);
    let lift = |c: u8| (f32::from(c) * gain).round().min(255.0) as u8;
    egui::Color32::from_rgb(lift(r), lift(g), lift(b))
}

fn playhead_readout(app: &FilmcraftApp, seq: &filmcraft_project::Sequence) -> String {
    craft::timeline::format_time(app.shown_playhead() + app.start_offset(), &app.time_format(seq))
}

/// The rows at the top of the ruler's menu: Classic or Compact markers, and under a line what time counts in, chosen right
/// in the menu.
pub(super) fn menu_row(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    // as wide as the menu's other rows: the width they gave it last pass (a menu lays out as wide as its widest row, so
    // asking the menu for its width would make it as wide as the window)
    let width = ui.data(|d| d.get_temp::<f32>(width_key())).unwrap_or(0.0).max(UNITS_ROW_W);
    look_row(app, ui, width);
    ui.separator();
    units_row(app, ui, width, "timeline.rulerMenu.units");
    ui.separator();
    work_area_row(app, ui, width);
}

/// Classic or Compact markers, each on a card with a little picture of the ruler as it draws them.
fn look_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, width: f32) {
    const GAP: f32 = 6.0;
    const HEIGHT: f32 = 50.0;
    let compact = app.session.state.timeline_ui.compact_markers;
    let (row, _) = ui.allocate_exact_size(vec2(width, HEIGHT + 8.0), egui::Sense::hover());
    let card_w = (UNITS_ROW_W - GAP) / 2.0;
    let left = row.center().x - UNITS_ROW_W / 2.0;
    for (index, (label, name, value)) in [(tl!("Classic"), "classic", false), (tl!("Compact"), "compact", true)].into_iter().enumerate() {
        let card = Rect::from_min_size(pos2(left + index as f32 * (card_w + GAP), row.center().y - HEIGHT / 2.0), vec2(card_w, HEIGHT));
        let drawn = choice_card(app, ui, card, &format!("timeline.rulerMenu.markers.{name}"), label, compact == value);
        marker_picture(ui, card, value, drawn.ink);
        if drawn.clicked && compact != value {
            app.session.state.timeline_ui.compact_markers = value;
            app.session.project_view_changed();
        }
    }
}

/// A little ruler with two markers on `card`: classic flags stand in a row of their own over the ticks, compact pins
/// stand among them.
fn marker_picture(ui: &egui::Ui, card: Rect, compact: bool, ink: egui::Color32) {
    let marker = egui::Color32::from_rgb(0x6c, 0xd6, 0x64);
    let base = card.top() + 31.0;
    ruler_lines(ui, pos2(card.center().x, base), 7.5, ink.gamma_multiply(0.7));
    let painter = ui.painter();
    for x in [card.center().x - 18.0, card.center().x + 15.0] {
        // the head's top, its height and, for a pin, the stem under it
        let (top, height) = if compact { (base - 13.0, 7.0) } else { (card.top() + 6.0, 10.0) };
        let half = if compact { 3.5 } else { 5.0 };
        let shoulder = top + height * 0.6;
        let points = vec![pos2(x - half, top), pos2(x + half, top), pos2(x + half, shoulder), pos2(x, top + height), pos2(x - half, shoulder)];
        painter.add(Shape::convex_polygon(points, marker, egui::Stroke::NONE));
        if compact {
            painter.rect_filled(Rect::from_min_max(pos2(x - 1.0, shoulder), pos2(x + 1.0, base)), 0.0, marker);
        }
    }
}

/// The ruler menu's Work Area Bar switch, under the units.
fn work_area_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, width: f32) {
    use super::scrollbars::{Tokens, settings_pill_row};
    let shown = app.session.active_sequence().is_some_and(|q| q.work_area.is_some());
    let t = Tokens::for_dark(app.ui.dark);
    let pill = settings_pill_row(ui, &t, width, tl!("Work Area Bar"), egui::Id::unique("timeline-ruler-work-area"), shown, None);
    app.auto.add("timeline.rulerMenu.workAreaBar", pill.rect, "Work Area Bar");
    if pill.clicked()
        && let Err(error) = app.session.execute("sequence.workAreaBar", serde_json::json!({}))
    {
        app.ui.status = error.to_string();
    }
}

/// The room [`units_row`] takes.
pub(super) const UNITS_ROW_W: f32 = 260.0;

/// Frames, Milliseconds or Audio Samples: what the Timeline counts time in, chosen right in a menu, each on a card with
/// a little ruler whose lines stand closer together the finer the unit. `key` starts the automation ids of the three.
pub(super) fn units_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, width: f32, key: &str) {
    use filmcraft_project::TimeUnits;
    const GAP: f32 = 6.0;
    const HEIGHT: f32 = 42.0;
    let now = app.session.state.timeline_ui.time_units;
    let (row, _) = ui.allocate_exact_size(egui::vec2(width, HEIGHT + 8.0), egui::Sense::hover());
    let card_w = (UNITS_ROW_W - 2.0 * GAP) / 3.0;
    let left = row.center().x - UNITS_ROW_W / 2.0;
    // each with the room between two lines of its ruler
    let options = [
        (tl!("Frames"), "frames", TimeUnits::Frames, 10.0),
        (tl!("Milliseconds"), "milliseconds", TimeUnits::Milliseconds, 5.0),
        (tl!("Audio Samples"), "audioSamples", TimeUnits::AudioSamples, 2.5),
    ];
    for (index, (label, name, value, step)) in options.into_iter().enumerate() {
        let card = Rect::from_min_size(pos2(left + index as f32 * (card_w + GAP), row.center().y - HEIGHT / 2.0), egui::vec2(card_w, HEIGHT));
        let drawn = choice_card(app, ui, card, &format!("{key}.{name}"), label, now == value);
        ruler_lines(ui, pos2(card.center().x, card.top() + 20.0), step, drawn.ink);
        if drawn.clicked && now != value {
            app.session.state.timeline_ui.time_units = value;
            app.session.project_view_changed();
        }
    }
}

/// A little ruler 60 points wide standing on `base`, its lines `step` apart, every few of them taller.
fn ruler_lines(ui: &egui::Ui, base: egui::Pos2, step: f32, color: egui::Color32) {
    const WIDE: f32 = 60.0;
    let ppp = ui.ctx().pixels_per_point();
    let px = |points: f32| (points * ppp).round() / ppp;
    let left = base.x - WIDE / 2.0;
    let count = (WIDE / step).round() as u32;
    // the taller lines stand 20 points apart, or 30 where the lines are 10 apart
    let every = if step >= 10.0 { 3 } else { (20.0 / step).round() as u32 };
    let mut mesh = egui::Mesh::default();
    for at in 0..=count {
        let x = px(left + at as f32 * step);
        let tall = if at % every.max(1) == 0 { 10.0 } else { 5.0 };
        mesh.add_colored_rect(Rect::from_min_max(pos2(x, px(base.y - tall)), pos2(x + 1.0 / ppp, px(base.y))), color);
    }
    ui.painter().add(mesh);
}

/// What [`choice_card`] drew: whether it was clicked, and the colour its picture is drawn in.
pub(super) struct Card {
    pub clicked: bool,
    /// From 0 to 1 as the card becomes the chosen one.
    pub on: f32,
    pub ink: egui::Color32,
}

/// One of a few choices shown as cards, the chosen one framed in the accent colour: the card's ground, its edge and
/// `label` along its bottom. The caller draws the picture above the label.
pub(super) fn choice_card(app: &mut FilmcraftApp, ui: &mut egui::Ui, card: Rect, key: &str, label: &str, chosen: bool) -> Card {
    use super::scrollbars::Tokens;
    let t = Tokens::for_dark(app.ui.dark);
    let id = egui::Id::unique(("timeline-choice-card", key));
    let response = ui.interact(card, id, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), chosen, label));
    app.auto.add(key, card, label);
    let on = ui.ctx().animate_bool_responsive(id.with("chosen"), chosen);
    let over = ui.ctx().animate_bool_responsive(id.with("over"), ui.is_enabled() && (response.hovered() || response.has_focus()));
    let [rest, lit, line, strong] = if app.ui.dark { [36, 50, 58, 255] } else { [240, 228, 206, 0] }.map(egui::Color32::from_gray);
    ui.painter().rect_filled(card, 7.0, rest.lerp_to_gamma(lit, over).lerp_to_gamma(t.accent, 0.2 * on));
    ui.painter().rect_stroke(card, 7.0, egui::Stroke::new(1.0 + 0.5 * on, line.lerp_to_gamma(t.accent, on)), egui::StrokeKind::Inside);
    let ink = t.text_dim.lerp_to_gamma(strong, on.max(over));
    ui.painter().text(pos2(card.center().x, card.bottom() - 10.0), egui::Align2::CENTER_CENTER, label, Tokens::ui(10.5), ink);
    Card { clicked: response.clicked(), on, ink }
}

/// A row of choices in one capsule, `now` filled; the clicked other one, if any. Each option is its label, the end of
/// its automation id, its value and its width.
pub(super) fn segments<T: Copy + PartialEq>(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    width: f32,
    key: &str,
    now: T,
    options: &[(&str, &str, T, f32)],
) -> Option<T> {
    use super::scrollbars::Tokens;
    const SEGMENT_H: f32 = 22.0;
    let t = Tokens::for_dark(app.ui.dark);
    let (row, _) = ui.allocate_exact_size(egui::vec2(width, 34.0), egui::Sense::hover());
    let group = Rect::from_center_size(row.center(), egui::vec2(options.iter().map(|o| o.3).sum(), SEGMENT_H));
    ui.painter().rect_filled(group, SEGMENT_H / 2.0, t.switch_border.gamma_multiply(0.3));
    let (mut chosen, mut x) = (None, group.min.x);
    for &(label, name, value, segment_w) in options {
        let cell = Rect::from_min_size(pos2(x, group.min.y), egui::vec2(segment_w, SEGMENT_H));
        x += segment_w;
        let response = ui.interact(cell, egui::Id::unique(("timeline-segment", key, name)), egui::Sense::click());
        app.auto.add(&format!("{key}.{name}"), cell, label);
        let on = now == value;
        if on {
            ui.painter().rect_filled(cell.shrink(1.0), (SEGMENT_H - 2.0) / 2.0, t.accent);
        } else if response.hovered() {
            ui.painter().rect_filled(cell.shrink(1.0), (SEGMENT_H - 2.0) / 2.0, t.switch_border.gamma_multiply(0.3));
        }
        let color = if on { egui::Color32::WHITE } else { t.text_dim };
        ui.painter().text(cell.center(), egui::Align2::CENTER_CENTER, label, Tokens::ui(11.5), color);
        if response.clicked() && !on {
            chosen = Some(value);
        }
    }
    chosen
}

fn width_key() -> egui::Id {
    egui::Id::unique("ruler-marker-row-width")
}

/// Remembers how wide the menu's rows came out, for [`menu_row`] to match next pass.
pub(super) fn remember_menu_width(ui: &egui::Ui) {
    let width = ui.min_rect().width();
    ui.data_mut(|d| d.insert_temp(width_key(), width));
}
