//! The ruler's compact marker look: each marker is a small pin in the ruler instead of a flag in a row of
//! its own. The widget still lays out its flags, so this takes their paint out of the pass, covers the places where
//! they would still take the pointer, and draws the pins over the ruler's ticks with a press, a drag, a double click and
//! a right click of their own. A pin moves only once a double click has gone into it; a further click then opens its
//! Edit Marker dialog, and Delete removes it. Classic flags under the Work Area Bar are raised with the ticks, and take
//! the pointer where they are raised to. The ruler's menu rows are here too.

use egui::{CursorIcon, Rect, Shape, pos2, vec2};
use filmcraft_project::Marker;
use filmcraft_time::Tick;

use super::FilmcraftApp;

/// A marker's pin: the least and most height of its head, and its most height with the stem, in points. The pins are
/// bigger where there is room under the numbers.
const HEAD_H: (f32, f32) = (9.0, 13.0);
const PIN_H: f32 = 24.0;
/// The width of the stem under a pin's head.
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

/// The marker a double click went into: the only one a drag moves.
fn entered_key() -> egui::Id {
    egui::Id::unique("timeline-compact-marker-entered")
}

/// What the pins keep from pass to pass: the marker entered, and the drag of it under way.
#[derive(Clone, Copy)]
struct Hold {
    entered: Option<u64>,
    drag: Option<PinDrag>,
}

/// How much taller at its top a classic flag stands than the widget paints it.
pub(super) const FLAG_LIFT: f32 = 1.0;
/// The black line around every marker.
const EDGE: egui::Color32 = egui::Color32::BLACK;

/// How far down the ruler's top a classic flag's row starts, where the widget keeps it no rect of its own.
const FLAG_TOP: f32 = 16.0;

/// How far each side of a pin's middle it takes the pointer.
const PIN_REACH: f32 = 6.0;

/// The time axis the pins stand on, and the sequence whose markers they are.
struct Track<'a> {
    axis: &'a craft::timeline::ui::TimeAxis,
    lane_left: f32,
    seq: &'a filmcraft_project::Sequence,
}

/// The shapes the widget painted from `from` on that stand entirely inside its marker row `flags`: the flags.
fn flag_shapes(list: &egui::layers::PaintList, from: usize, flags: Rect) -> Vec<usize> {
    list.all_entries()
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
        .collect()
}

fn flag_row(ruler: Rect) -> Rect {
    Rect::from_min_max(ruler.min, pos2(ruler.max.x, ruler.min.y + FLAG_ROW))
}

/// The marker a drag holds, with the start and length it is dragged to, so the widget's flag follows it.
pub(super) fn dragged(ctx: &egui::Context) -> Option<(u64, Tick, Tick)> {
    if !ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
        return None;
    }
    ctx.data(|d| d.get_temp::<PinDrag>(drag_key())).map(|drag| (drag.marker, drag.now.0, drag.now.1))
}

/// Where the classic marker flags end, under which the ruler's numbers stand; none with compact markers.
pub(super) fn flags_end(app: &FilmcraftApp, ctx: &egui::Context, seq: &filmcraft_project::Sequence) -> Option<f32> {
    if app.session.state.timeline_ui.compact_markers {
        return None;
    }
    let raise = if seq.work_area.is_some() { WORK_BAR_LIFT } else { 0.0 };
    crate::control::keyed_rect(ctx, "timeline.markers").ok().map(|strip| strip.bottom() - raise)
}

/// Draws the sequence's markers over what the widget painted from `from` on: as pins in compact mode, else as its own
/// flags, raised where the Work Area Bar stands under them. `lane_left` is where the time axis starts.
pub(super) fn show(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    (layer, from): (egui::LayerId, usize),
    axis: &craft::timeline::ui::TimeAxis,
    lane_left: f32,
    seq: &filmcraft_project::Sequence,
    numbers_end: Option<f32>,
) {
    let ctx = ui.ctx().clone();
    let Ok(ruler) = crate::control::keyed_rect(&ctx, "timeline.ruler") else { return };
    let view = Track { axis, lane_left, seq };
    app.tl.scrubbing &= ctx.input(|i| i.pointer.primary_down());
    if !app.session.state.timeline_ui.compact_markers {
        classic_flags(app, ui, (layer, from), ruler, &view);
        return;
    }
    let flags = flag_row(ruler);
    let readout = playhead_readout(app, seq);
    let mut label: Option<Rect> = None;
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        for at in flag_shapes(list, from, flags) {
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
    cover_flags(app, ui, &view);
    pins(app, ui, layer, ruler, (label, numbers_end), &view);
}

/// Classic flags stand [`FLAG_LIFT`] taller at their tops than the widget paints them. Under the Work Area Bar the
/// ticks and their labels are raised to make room for it, so the flags are raised as far. Where they moved or grew, they
/// take the pointer as they did where the widget put them.
fn classic_flags(app: &mut FilmcraftApp, ui: &mut egui::Ui, (layer, from): (egui::LayerId, usize), ruler: Rect, view: &Track<'_>) {
    let &Track { axis, lane_left, seq } = view;
    let ctx = ui.ctx().clone();
    let raised = seq.work_area.is_some();
    let raise = vec2(0.0, if raised { -WORK_BAR_LIFT } else { 0.0 });
    let strip = crate::control::keyed_rect(&ctx, "timeline.markers").unwrap_or_else(|_| flag_row(ruler).with_min_y(ruler.min.y + FLAG_TOP)).translate(raise);
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        for at in flag_shapes(list, from, flag_row(ruler)) {
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| {
                clipped.shape.translate(raise);
                lengthen(&mut clipped.shape, strip.center().y);
                outline_flag(&mut clipped.shape);
                clipped.clip_rect = clipped.clip_rect.translate(raise);
                clipped.clip_rect.min.y -= FLAG_LIFT + 1.0;
                clipped.clip_rect.max.y += 1.0;
            });
        }
    });
    if raised {
        cover_flags(app, ui, view);
    }
    // the widget still takes the pointer on flags it painted where they are: only what grew above them needs a hit
    let top = strip.top() - FLAG_LIFT;
    let bottom = if raised { strip.bottom() } else { strip.top() };
    let mut hold = held(&ctx);
    hold.entered = None;
    drop_stale(&ctx, &mut hold);
    for marker in &seq.markers {
        let id = marker.id.0;
        let drag = hold.drag.filter(|drag| drag.marker == id);
        let (start, duration) = drag.map_or((marker.start, marker.duration), |drag| drag.now);
        let end = (duration > Tick::ZERO).then(|| axis.x_of(start + duration, lane_left));
        // the end first: where the two overlap the flag takes the pointer
        for (is_end, x) in [(true, end), (false, Some(axis.x_of(start, lane_left)))] {
            let Some(x) = x.filter(|x| drag.is_some() || (*x >= lane_left && *x < ruler.max.x + PIN_REACH)) else { continue };
            let left = (x - PIN_REACH).max(lane_left);
            let hit = Rect::from_min_max(pos2(left, top), pos2((x + PIN_REACH).max(left), bottom));
            let response = ui.interact(hit, egui::Id::unique(("timeline-classic-marker", id, is_end)), egui::Sense::click_and_drag());
            if raised && !is_end {
                app.auto.add(&format!("timeline.raisedMarker.{id}"), hit, &marker.name);
            }
            pin_events(app, &ctx, &response, marker, is_end, (false, &mut hold), view);
            // while the playhead is scrubbed no marker is hovered, so the one under it asks by where the pointer is
            if app.tl.scrubbing && ui.rect_contains_pointer(hit.with_max_y(strip.bottom())) {
                super::scrollbars::slider_cursor(&ctx, CursorIcon::PointingHand);
            } else if is_end && (response.hovered() || response.dragged()) {
                super::scrollbars::slider_cursor(&ctx, CursorIcon::ResizeHorizontal);
            }
            let tip = [marker.name.as_str(), marker.comment.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
            if !tip.is_empty() && hold.drag.is_none() {
                response.on_hover_text(tip);
            }
        }
    }
    keep_drag(&ctx, hold.drag);
}

/// Moves the points of a flag's paint that stand over `middle` up by [`FLAG_LIFT`].
fn lengthen(shape: &mut Shape, middle: f32) {
    let lift = |point: &mut egui::Pos2| {
        if point.y < middle {
            point.y -= FLAG_LIFT;
        }
    };
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| lengthen(shape, middle)),
        Shape::Path(path) => path.points.iter_mut().for_each(lift),
        Shape::Rect(rect) => lift(&mut rect.rect.min),
        Shape::LineSegment { points, .. } => points.iter_mut().for_each(lift),
        Shape::Mesh(mesh) => std::sync::Arc::make_mut(mesh).vertices.iter_mut().for_each(|vertex| lift(&mut vertex.pos)),
        _ => {}
    }
}

/// Puts the black line around a flag's paint.
fn outline_flag(shape: &mut Shape) {
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(outline_flag),
        Shape::Path(path) if path.closed => path.stroke = egui::epaint::PathStroke::new(1.0, EDGE).outside(),
        Shape::Mesh(mesh) => {
            if let Some(ring) = outline_of(mesh) {
                let line = Shape::closed_line(ring, egui::epaint::PathStroke::new(1.0, EDGE).outside());
                let fill = std::mem::replace(shape, Shape::Noop);
                *shape = Shape::Vec(vec![fill, line]);
            }
        }
        _ => {}
    }
}

/// The corners of the polygon `mesh` fills, as the framework builds one: round its soft edge an inked point just inside
/// each corner, each followed by a clear one just outside it.
fn outline_of(mesh: &egui::Mesh) -> Option<Vec<egui::Pos2>> {
    let vertices = &mesh.vertices;
    let (pairs, rest) = vertices.as_chunks::<2>();
    let soft = vertices.len() >= 6 && rest.is_empty() && pairs.iter().all(|[inner, outer]| inner.color.a() > 0 && outer.color.a() == 0);
    soft.then(|| pairs.iter().map(|[inner, outer]| inner.pos + (outer.pos - inner.pos) / 2.0).collect())
}

/// What the pointer holds of the markers, kept from the last pass.
fn held(ctx: &egui::Context) -> Hold {
    Hold { entered: ctx.data(|d| d.get_temp::<u64>(entered_key())), drag: ctx.data(|d| d.get_temp::<PinDrag>(drag_key())) }
}

/// A drag ends with the button, wherever that is let go, and Escape drops it.
fn drop_stale(ctx: &egui::Context, hold: &mut Hold) {
    if hold.drag.is_some() && (crate::framework::take_window_cancel(ctx) || !ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released())) {
        hold.drag = None;
    }
}

fn keep_drag(ctx: &egui::Context, drag: Option<PinDrag>) {
    ctx.data_mut(|d| match drag {
        Some(drag) => {
            d.insert_temp(drag_key(), drag);
        }
        None => d.remove::<PinDrag>(drag_key()),
    });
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
                app.tl.scrubbing = true;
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

fn pins(app: &mut FilmcraftApp, ui: &mut egui::Ui, layer: egui::LayerId, ruler: Rect, (label, numbers_end): (Option<Rect>, Option<f32>), view: &Track<'_>) {
    let &Track { axis, lane_left, seq } = view;
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let painter = egui::Painter::new(ctx.clone(), layer, ruler.with_min_x(ruler.min.x.max(lane_left)));
    let (lift, pad) = if seq.work_area.is_some() { (WORK_BAR_LIFT, WORK_BAR_PAD) } else { (0.0, LINE_BOTTOM_PAD) };
    // under the numbers, which stand as low as the header column's top; bigger where the room under them allows
    let highest = numbers_end.map_or(ruler.min.y + LINE_TOP - lift, |end| end + 2.0);
    let top = highest.max(ruler.max.y - pad - PIN_H);
    let bottom = (ruler.max.y - pad).max(top + HEAD_H.0 + 2.0);
    let head_h = ((bottom - top) * 0.5).clamp(HEAD_H.0, HEAD_H.1).round();
    let head_w = (head_h * 1.1).round();
    let mut hold = held(&ctx);
    // Escape leaves the entered marker (while it is dragged, it drops the drag instead), and so does a press anywhere else
    if hold.drag.is_none() && crate::framework::escape_pressed(&ctx) {
        hold.entered = None;
    }
    drop_stale(&ctx, &mut hold);
    delete_entered(app, &ctx, &mut hold, seq);
    let was_entered = hold.entered;
    let press = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
    let mut pressed_entered = false;
    for marker in &seq.markers {
        let id = marker.id.0;
        let (start, duration) = hold.drag.filter(|drag| drag.marker == id).map_or((marker.start, marker.duration), |drag| drag.now);
        let x_of = |time: Tick| (axis.x_of(time, lane_left) * ppp).round() / ppp;
        let middle = x_of(start);
        let end = (duration > Tick::ZERO).then(|| x_of(start + duration));
        let fill = bright(marker.custom_color.map_or_else(|| app.session.prefs.labels.rgb(marker.color), |c| c.0));
        let head = Rect::from_min_max(pos2(middle - head_w / 2.0, top), pos2(middle + head_w / 2.0, top + head_h));
        let entered = hold.entered == Some(id);
        // the pin stands aside for the playhead's readout, unless it is being worked on
        let under_label = !entered && label.is_some_and(|label| head.intersects(label.expand2(vec2(4.0, 0.0))));
        let outline = entered.then(|| super::Tokens::for_dark(app.ui.dark).text);
        paint_pin(&painter, head, (middle, bottom), end, fill, !under_label, outline);
        // the end first: where the two overlap the pin takes the pointer
        for (is_end, x) in [(true, end), (false, (!under_label).then_some(middle))] {
            let Some(x) = x.filter(|x| *x > lane_left - 1.0 && *x < ruler.max.x + PIN_REACH) else { continue };
            let hit = Rect::from_min_max(pos2((x - PIN_REACH).max(lane_left - 1.0), top), pos2(x + PIN_REACH, bottom));
            pressed_entered |= entered && press.is_some_and(|at| hit.contains(at));
            let response = ui.interact(hit, egui::Id::unique(("timeline-compact-marker", id, is_end)), egui::Sense::click_and_drag());
            if !is_end {
                app.auto.add(&format!("timeline.compactMarker.{id}"), hit, &marker.name);
            }
            pin_events(app, &ctx, &response, marker, is_end, (true, &mut hold), view);
            // while the playhead is scrubbed no marker is hovered, so the one under it asks by where the pointer is
            let scrubbed_over = app.tl.scrubbing && hold.drag.is_none() && ui.rect_contains_pointer(hit);
            if response.hovered() || response.dragged() || scrubbed_over {
                let movable = !scrubbed_over && hold.entered == Some(id);
                super::scrollbars::slider_cursor(&ctx, if movable { CursorIcon::ResizeHorizontal } else { CursorIcon::PointingHand });
            }
            let tip = [marker.name.as_str(), marker.comment.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
            if !tip.is_empty() && hold.drag.is_none() {
                response.on_hover_text(tip);
            }
        }
    }
    // the press that went into a marker is not one that leaves it
    if press.is_some() && !pressed_entered && hold.entered == was_entered {
        hold.entered = None;
    }
    if hold.entered != was_entered {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| match hold.entered {
        Some(id) => {
            d.insert_temp(entered_key(), id);
        }
        None => d.remove::<u64>(entered_key()),
    });
    keep_drag(&ctx, hold.drag);
}

/// Delete and Backspace remove the marker gone into, ahead of the Timeline's Clear; a text field keeps them.
fn delete_entered(app: &mut FilmcraftApp, ctx: &egui::Context, hold: &mut Hold, seq: &filmcraft_project::Sequence) {
    use craft::keymap::{Chord, Key, Mods};
    let Some(id) = hold.entered.filter(|id| seq.markers.iter().any(|marker| marker.id.0 == *id)) else { return };
    if ctx.text_edit_focused() || app.ui.marker_properties.is_some() {
        return;
    }
    let owner = egui::Id::unique("timeline-compact-marker-keys");
    for key in [Key::Delete, Key::Backspace] {
        let chord = Chord::new(Mods::NONE, key);
        if craft::ui::runtime::keys::take_claimed(ctx, owner, chord) && hold.entered.is_some() {
            if let Err(error) = app.session.execute("markers.delete", serde_json::json!({"marker": id})) {
                app.ui.status = error.to_string();
            }
            hold.entered = None;
            hold.drag = None;
            ctx.request_repaint();
        }
        craft::ui::runtime::keys::capture(ctx, owner, chord);
    }
}

/// Draws one marker: the band to the end of one with a length, the pin while it is `shown`, and `outline`, the 1px line
/// around the entered one.
fn paint_pin(
    painter: &egui::Painter,
    head: Rect,
    (middle, bottom): (f32, f32),
    end: Option<f32>,
    fill: egui::Color32,
    shown: bool,
    outline: Option<egui::Color32>,
) {
    let (top, height) = (head.min.y, head.height());
    let ink = outline.unwrap_or(EDGE);
    // a marker with a length: a band to its end, which a drag of the end changes
    if let Some(end) = end {
        let band = Rect::from_min_max(pos2(middle, top), pos2(end, top + 3.0));
        let stop = Rect::from_min_max(pos2(end - 1.0, top), pos2(end + 1.0, top + height));
        painter.rect_filled(band, 0.0, fill.gamma_multiply(0.6));
        painter.rect_filled(stop, 0.0, fill);
        for part in [band, stop] {
            painter.rect_stroke(part, 0.0, egui::Stroke::new(1.0, ink), egui::StrokeKind::Outside);
        }
    }
    if !shown {
        return;
    }
    // a solid pin: a pointed head over a stem, unlike the thin upright ticks around it
    let shoulder = head.min.y + height * 0.6;
    let points = vec![head.left_top(), head.right_top(), pos2(head.max.x, shoulder), head.center_bottom(), pos2(head.min.x, shoulder)];
    painter.add(Shape::convex_polygon(points, fill, egui::Stroke::NONE));
    let (left, right) = (middle - STEM_W / 2.0, middle + STEM_W / 2.0);
    painter.rect_filled(Rect::from_min_max(pos2(left, shoulder), pos2(right, bottom)), 0.0, fill);
    // where the head's slanting sides meet the stem's
    let notch = head.max.y - (head.max.y - shoulder) * (STEM_W / head.width());
    let around = vec![
        head.left_top(),
        head.right_top(),
        pos2(head.max.x, shoulder),
        pos2(right, notch),
        pos2(right, bottom),
        pos2(left, bottom),
        pos2(left, notch),
        pos2(head.min.x, shoulder),
    ];
    painter.add(Shape::closed_line(around, egui::Stroke::new(1.0, ink)));
}

/// What the pointer does to a pin or a raised flag, or to the end of a marker with a length. A double click goes into a
/// pin's marker, and only the one gone into is moved by a drag; a flag opens its marker on a double click and moves with
/// any drag, as the widget's flags do.
fn pin_events(
    app: &mut FilmcraftApp,
    ctx: &egui::Context,
    response: &egui::Response,
    marker: &Marker,
    is_end: bool,
    (pin, hold): (bool, &mut Hold),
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
    // a click on the marker already gone into opens its dialog: the third of a triple click
    if pin && response.clicked() && !response.double_clicked() && !mods.command && hold.entered == Some(marker.id.0) {
        hold.entered = None;
        crate::panels::marker_properties::open(app, ctx, marker);
        return;
    }
    if response.double_clicked() && !mods.command {
        if pin {
            hold.entered = Some(marker.id.0);
        } else {
            crate::panels::marker_properties::open(app, ctx, marker);
        }
    }
    if response.secondary_clicked()
        && let Some(point) = response.interact_pointer_pos()
    {
        super::menus::open_marker_menu(app, marker.id, marker.start, point);
    }
    if pin && hold.entered != Some(marker.id.0) {
        // not gone into, so it stays put: the drag scrubs, as it does on the bare ruler
        if response.dragged_by(egui::PointerButton::Primary)
            && !mods.command
            && let Some(pointer) = ctx.input(|i| i.pointer.latest_pos())
        {
            let &Track { axis, lane_left, .. } = view;
            app.tl.scrubbing = true;
            app.stop_for_scrub();
            app.session.set_playhead(app.session.playhead_rate().snap_nearest(axis.tick_at(pointer.x, lane_left)).max(Tick::ZERO));
        }
        return;
    }
    if response.drag_started_by(egui::PointerButton::Primary) {
        let was = (marker.start, marker.duration);
        hold.drag = Some(PinDrag { marker: marker.id.0, length: is_end || mods.alt, was, now: was });
    }
    let Some(held) = hold.drag.as_mut().filter(|drag| drag.marker == marker.id.0) else { return };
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
        hold.drag = None;
    }
}

/// Where a marker dragged to screen x `x` lands: with snapping on, on the playhead, a clip's edge or another marker
/// close by; else on the step there of what the Timeline counts in.
fn settle(app: &FilmcraftApp, view: &Track<'_>, x: f32, moving: u64) -> Tick {
    const SNAP: f32 = 8.0;
    let &Track { axis, lane_left, seq } = view;
    if app.session.state.snapping {
        let clips = seq.all_tracks().flat_map(|track| track.items.iter().flat_map(|item| [item.start, item.end()]));
        let marks = seq.markers.iter().filter(|marker| marker.id.0 != moving).map(|marker| marker.start);
        let near = clips
            .chain(marks)
            .chain(seq.mark_in.into_iter().chain(seq.mark_out))
            .chain([app.shown_playhead()])
            .map(|time| ((axis.x_of(time, lane_left) - x).abs(), time))
            .filter(|(far, _)| *far <= SNAP)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, time)) = near {
            return time;
        }
    }
    app.session.playhead_rate().snap_nearest(axis.tick_at(x, lane_left)).max(Tick::ZERO)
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

/// A little ruler about 60 points wide standing on `base`, its lines `step` apart, every few of them taller. The lines
/// are a whole number of pixels apart, so they look evenly spaced at any interface scale.
fn ruler_lines(ui: &egui::Ui, base: egui::Pos2, step: f32, color: egui::Color32) {
    const WIDE: f32 = 60.0;
    let ppp = ui.ctx().pixels_per_point();
    let px = |points: f32| (points * ppp).round() / ppp;
    let apart = (step * ppp).round().max(2.0);
    // the taller lines stand 20 points apart, or 30 where the lines are 10 apart
    let every = if step >= 10.0 { 3 } else { (20.0 / step).round().max(1.0) as u32 };
    // it ends on a taller line, as it starts
    let count = (WIDE * ppp / apart / every as f32).round().max(1.0) as u32 * every;
    let left = (base.x * ppp - count as f32 * apart / 2.0).round();
    let mut mesh = egui::Mesh::default();
    for at in 0..=count {
        let x = (left + at as f32 * apart) / ppp;
        let tall = if at % every == 0 { 10.0 } else { 5.0 };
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

fn width_key() -> egui::Id {
    egui::Id::unique("ruler-marker-row-width")
}

/// Remembers how wide the menu's rows came out, for [`menu_row`] to match next pass.
pub(super) fn remember_menu_width(ui: &egui::Ui) {
    let width = ui.min_rect().width();
    ui.data_mut(|d| d.insert_temp(width_key(), width));
}
