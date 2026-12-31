//! The Work Area Bar: a dark band under the ruler's ticks, over the render bar, with a handle at each end and a grip in
//! the middle. The Timeline widget draws its own bar over the ticks and has no other place for it, so it is given no
//! work area, except while something is dragged in the track area (for that drag's snapping), and what it paints then is
//! taken out. The band here is drawn and dragged by the Timeline itself.

use super::{FilmcraftApp, Rect, edits, menus, pos2, scrollbars};
use craft::timeline::ui::TimeAxis;
use filmcraft_project::Sequence;
use filmcraft_time::{Tick, TimeRange};
use serde_json::json;

const BAND_H: f32 = 10.0;
/// What the render bar takes along the bottom of the ruler, under the band.
const RENDER_H: f32 = 6.0;
/// How far the ticks, the labels and the playhead's head move up to make room for the band.
const LIFT: f32 = 8.0;
/// How far above the track panes the ruler's rows under the marker row begin.
const RULER_ROWS_H: f32 = 31.0;
/// How far from an end of the band the pointer takes its handle.
const HANDLE_REACH: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Start,
    Bar,
    End,
}

/// A drag of the band: the part held, the time under the pointer when it was pressed and the area it had then.
#[derive(Clone, Copy)]
struct Drag {
    part: Part,
    from: Tick,
    area: TimeRange,
}

fn drag_key() -> egui::Id {
    egui::Id::unique("timeline.workBar.drag")
}

/// Whether the pointer holds something it pressed under the ruler: the widget is then given the work area, so that what is
/// dragged snaps to its ends.
pub(super) fn track_gesture(ctx: &egui::Context, rows_top: f32) -> bool {
    ctx.input(|i| i.pointer.primary_down() && i.pointer.press_origin().is_some_and(|p| p.y > rows_top))
}

/// Where the ruler's rows stand, across the lanes.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub layer: egui::LayerId,
    /// The first shape of the layer the widget painted.
    pub from: usize,
    pub lane_left: f32,
    pub right: f32,
    pub rows_top: f32,
}

/// Moves the ruler's ticks, labels and head up, draws the band under them and applies what was done to it.
pub(super) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, seq: &Sequence, axis: &TimeAxis, place: Place, tooltip: &str) {
    let Some(area) = seq.work_area else {
        ui.data_mut(|d| d.remove::<Drag>(drag_key()));
        return;
    };
    let Place { layer, from, lane_left, right, rows_top } = place;
    let ctx = ui.ctx().clone();
    let band = Rect::from_min_max(pos2(lane_left, rows_top - RENDER_H - BAND_H), pos2(right, rows_top - RENDER_H));
    let span = |range: TimeRange| {
        let x = |t: Tick| axis.x_of(t, lane_left).clamp(lane_left, right);
        (x(range.start), x(range.end()))
    };
    restyle(&ctx, layer, from, span(area), place);
    let head = lift_head(&ctx, layer, from, band.min.y + 2.0, place);

    // the press and the drag, over the band as it stood before this pass moved it
    let (x0, x1) = span(area);
    let zone = |from: f32, to: f32| Rect::from_min_max(pos2(from, band.min.y), pos2(to.max(from), band.max.y)).intersect(band);
    let parts = [
        (Part::Bar, zone(x0, x1), "timeline.workArea", "Work Area", egui::CursorIcon::Grab),
        (Part::Start, zone(x0 - HANDLE_REACH, x0 + HANDLE_REACH), "timeline.ruler.workStart", "Work Area Start", egui::CursorIcon::ResizeHorizontal),
        (Part::End, zone(x1 - HANDLE_REACH, x1 + HANDLE_REACH), "timeline.ruler.workEnd", "Work Area End", egui::CursorIcon::ResizeHorizontal),
    ];
    let mut drag = ui.data(|d| d.get_temp::<Drag>(drag_key()));
    if drag.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        drag = None;
    }
    let at = |p: egui::Pos2| axis.view.time_at(p.x, lane_left);
    let snap = |t: Tick| seq.settings.frame_rate.snap_nearest(t);
    let frame = seq.settings.frame_rate.frame_duration();
    let mut shown = area;
    let mut commit = None;
    for (part, rect, id, label, cursor) in parts {
        if rect.width() <= 0.0 {
            continue;
        }
        app.auto.add(id, rect, label);
        let response = ui.interact(rect, egui::Id::unique(id), egui::Sense::click_and_drag()).on_hover_cursor(cursor).on_hover_text(tooltip);
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(press) = ctx.input(|i| i.pointer.press_origin())
        {
            drag = Some(Drag { part, from: at(press), area });
        }
        if let Some(held) = drag.filter(|held| held.part == part) {
            if let Some(pointer) = response.interact_pointer_pos() {
                shown = dragged(held, at(pointer), seq.duration(), frame, &snap);
                if part == Part::Bar {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }
            if response.drag_stopped() {
                commit = Some(shown);
                drag = None;
            }
        }
        if response.double_clicked() && part == Part::Bar {
            // a double click sets the area to the stretch in view
            let (start, end) = (snap(at(pos2(lane_left, band.min.y))).max(Tick::ZERO), snap(at(pos2(right, band.min.y))).min(seq.duration()));
            if end > start {
                commit = Some(TimeRange::new(start, end - start));
            }
        }
        if response.secondary_clicked()
            && let Some(point) = response.interact_pointer_pos()
        {
            menus::open_ruler_menu(app, point);
        }
    }
    if !ctx.input(|i| i.pointer.primary_down()) && commit.is_none() {
        drag = None;
    }
    ui.data_mut(|d| match drag {
        Some(drag) => {
            d.insert_temp(drag_key(), drag);
        }
        None => d.remove::<Drag>(drag_key()),
    });
    if let Some(range) = commit {
        app.stop_for_scrub();
        edits::exec(app, "sequence.setWorkArea", json!({"start": range.start.0, "end": range.end().0}));
    }

    paint(app, ui, band, span(shown));
    // the playhead's line runs through the band, under the head as the widget drew it
    let x = head.unwrap_or_else(|| axis.x_of(app.shown_playhead(), lane_left));
    if (lane_left..=right).contains(&x) {
        let t = scrollbars::Tokens::for_dark(app.ui.dark);
        ui.painter().line_segment([pos2(x, band.min.y - 2.0), pos2(x, rows_top)], egui::Stroke::new(1.0, t.playhead));
    }
}

/// The area `held` makes with the pointer at time `to`: an end stays a frame or more from the other one, and nothing is
/// taken before the start or past the end of the sequence (unless it was there already).
fn dragged(held: Drag, to: Tick, duration: Tick, frame: Tick, snap: &dyn Fn(Tick) -> Tick) -> TimeRange {
    let (start, end) = (held.area.start, held.area.end());
    let by = to - held.from;
    let limit = duration.max(end);
    let (start, end) = match held.part {
        Part::Start => (snap((start + by).max(Tick::ZERO)).min(end - frame), end),
        Part::End => (start, snap((end + by).min(limit)).max(start + frame)),
        Part::Bar => {
            let length = end - start;
            let moved = snap((start + by).min(limit - length).max(Tick::ZERO));
            (moved, moved + length)
        }
    };
    TimeRange::new(start, end - start)
}

/// Takes out the bar the widget painted over the ticks (`x0`..`x1` wide), and moves the ticks, their labels and the
/// playhead's head up.
fn restyle(ctx: &egui::Context, layer: egui::LayerId, from: usize, (x0, x1): (f32, f32), place: Place) {
    let Place { lane_left, rows_top, .. } = place;
    let (top, bottom) = (rows_top - RULER_ROWS_H, rows_top - RENDER_H + 0.5);
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let found: Vec<(usize, egui::Rect)> = list
            .all_entries()
            .enumerate()
            .skip(from)
            .map(|(at, clipped)| (at, clipped.shape.visual_bounding_rect()))
            .filter(|(_, r)| {
                r.min.x > lane_left - 60.0 && r.max.x > lane_left + 1.0 && r.min.y >= top && r.max.y <= bottom && r.min.y < rows_top - RENDER_H - 1.0
            })
            .collect();
        // the widget's bar: the low shape that spans the area exactly
        let bar = found.iter().map(|(_, r)| *r).find(|r| r.height() <= 10.0 && x1 - x0 > 4.0 && (r.min.x - x0).abs() < 1.5 && (r.max.x - x1).abs() < 1.5);
        for (at, r) in found {
            let part_of_bar = bar.is_some_and(|b| r.min.y >= b.min.y - 1.0 && r.max.y <= b.max.y + 1.0 && r.min.x >= x0 - 5.0 && r.max.x <= x1 + 5.0);
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| {
                if part_of_bar {
                    clipped.shape = egui::Shape::Noop;
                } else {
                    clipped.shape.translate(egui::vec2(0.0, -LIFT));
                    // the clip goes with it, or the labels' tops are cut off
                    clipped.clip_rect = clipped.clip_rect.translate(egui::vec2(0.0, -LIFT));
                }
            });
        }
    });
}

/// Moves the playhead's head, which reaches down to the tracks, to end at `bottom`: on the band's top edge. Gives the
/// head's middle. The head is the ruler's only filled outline there, and is taken wherever the widget drew it: during a
/// scrub it stands ahead of the playhead the app still shows.
fn lift_head(ctx: &egui::Context, layer: egui::LayerId, from: usize, bottom: f32, place: Place) -> Option<f32> {
    let Place { lane_left, right, rows_top, .. } = place;
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let head: Vec<(usize, egui::Rect)> = list
            .all_entries()
            .enumerate()
            .skip(from)
            .filter(|(_, clipped)| matches!(clipped.shape, egui::Shape::Mesh(_)))
            .map(|(at, clipped)| (at, clipped.shape.visual_bounding_rect()))
            .filter(|(_, r)| {
                // over the lanes: the toolbar beside the ruler has filled shapes of its own at this height
                (lane_left - 1.0..=right).contains(&r.center().x)
                    && (4.0..=24.0).contains(&r.width())
                    && (6.0..=24.0).contains(&r.height())
                    && r.min.y >= rows_top - RULER_ROWS_H
                    && r.max.y <= rows_top + 1.0
                    && r.max.y > bottom
            })
            .collect();
        let middle = head.first().map(|(_, r)| r.center().x);
        for (at, r) in head {
            let up = egui::vec2(0.0, bottom - r.max.y);
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| {
                clipped.shape.translate(up);
                clipped.clip_rect = clipped.clip_rect.translate(up);
            });
        }
        middle
    })
}

fn paint(app: &FilmcraftApp, ui: &egui::Ui, band: Rect, (x0, x1): (f32, f32)) {
    let t = scrollbars::Tokens::for_dark(app.ui.dark);
    let (fill, grip) =
        if app.ui.dark { (egui::Color32::from_gray(52), egui::Color32::from_gray(160)) } else { (egui::Color32::from_gray(198), egui::Color32::from_gray(90)) };
    let painter = ui.painter();
    if x1 <= x0 {
        return;
    }
    painter.rect_filled(Rect::from_min_max(pos2(x0, band.min.y), pos2(x1, band.max.y)), 0.0, fill);
    let middle = (x0 + x1) / 2.0;
    if x1 - x0 > 24.0 {
        for step in [-3.0, 0.0, 3.0] {
            painter.line_segment([pos2(middle + step, band.center().y - 2.5), pos2(middle + step, band.center().y + 2.5)], egui::Stroke::new(1.0, grip));
        }
    }
    // a bracket at each end, its outer top corner cut
    let cut = 3.0;
    for (x, outward) in [(x0, -1.0_f32), (x1, 1.0_f32)] {
        let (inner, outer) = (x - outward * 1.0, x + outward * 4.0);
        let mut points = vec![
            pos2(inner, band.min.y),
            pos2(outer - outward * cut, band.min.y),
            pos2(outer, band.min.y + cut),
            pos2(outer, band.max.y),
            pos2(inner, band.max.y),
        ];
        // a convex shape is wound clockwise
        if outward < 0.0 {
            points.reverse();
        }
        painter.add(egui::Shape::convex_polygon(points, t.playhead, egui::Stroke::NONE));
    }
}
