//! The playhead's head in the ruler and its line down the tracks, drawn as one piece. The widget draws the head where
//! the playhead is being dragged to but its line where the playhead stood when the pass began, leaves a gap between the
//! two, and smooths the edges of each apart, which shows where they meet.

use egui::{Color32, Mesh, Rect, Shape, Ui, epaint::ColorMode, layers::ShapeIdx, pos2};

/// The most the ruler's playhead head is wide or high; what else the ruler fills in its colour is larger.
const HEAD_MOST: f32 = 30.0;

/// Draws the head and the line the widget painted in the shapes `painted` again as one outline on whole pixels.
/// `colour` is the playhead's, `lanes` the room of the tracks.
pub(super) fn join(ui: &Ui, (from, to): (usize, usize), colour: Color32, lanes: Rect) {
    let layer = ui.layer_id();
    let (mut heads, mut lines) = (Vec::<(usize, Rect)>::new(), Vec::new());
    let mut line_width = 1.0;
    ui.ctx().graphics(|graphics| {
        let Some(list) = graphics.get(layer) else { return };
        for (at, clipped) in list.all_entries().enumerate().take(to).skip(from) {
            match &clipped.shape {
                Shape::Mesh(mesh) => {
                    let inked = inked(mesh, colour);
                    let small = |side: f32| side > 4.0 && side <= HEAD_MOST;
                    // the ruler's own head comes first: a marker flag of the same colour lies after it. At an end of
                    // the ruler the view draws the head a second time, whole
                    let head = heads.first().is_none_or(|(_, first)| first.center().distance(inked.center()) < 0.5);
                    if head && small(inked.width()) && small(inked.height()) && inked.max.y <= lanes.top() + 1.0 {
                        heads.push((at, inked));
                    }
                }
                Shape::Path(path) if !path.closed && path.stroke.color == ColorMode::Solid(colour) => {
                    if let [a, b] = path.points.as_slice()
                        && (a.x - b.x).abs() < 0.1
                        && a.y.max(b.y) > lanes.top() + 1.0
                    {
                        line_width = path.stroke.width;
                        lines.push((at, a.y.max(b.y)));
                    }
                }
                _ => {}
            }
        }
    });
    let Some(&(_, head)) = heads.first() else { return };
    let ppp = ui.ctx().pixels_per_point();
    let pixel = 1.0 / ppp;
    let snap = |v: f32| (v * ppp).round() * pixel;
    let width = (line_width * ppp).round().max(1.0) * pixel;
    let x = snap(head.center().x - width / 2.0) + width / 2.0;
    let shown = x >= lanes.left() - 0.5 && x <= lanes.right() + pixel;
    let stem = |top: f32, bottom: f32| Shape::rect_filled(Rect::from_min_max(pos2(x - width / 2.0, top), pos2(x + width / 2.0, bottom)), 0.0, colour);
    let lanes_top = snap(lanes.top());
    // the head's solid points lie half a pixel inside the outline the widget filled
    let half = snap(head.width() + pixel) / 2.0;
    let top = head.min.y - pixel / 2.0;
    let tip = head.max.y + pixel * std::f32::consts::FRAC_1_SQRT_2;
    let shoulder = (tip - half).max(top);
    // the sides run at 45 degrees to where they are as far apart as the line is wide, and the line takes over there
    let neck = tip - width / 2.0;
    let outline = vec![
        pos2(x - half, top),
        pos2(x + half, top),
        pos2(x + half, shoulder),
        pos2(x + width / 2.0, neck),
        pos2(x - width / 2.0, neck),
        pos2(x - half, shoulder),
    ];
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        for &(at, bottom) in &lines {
            list.mutate_shape(ShapeIdx(at), |clipped| clipped.shape = if shown { stem(lanes_top, snap(bottom)) } else { Shape::Noop });
        }
        // the piece down to the tracks goes with the head, so the marker flags drawn after it lie over the line
        if shown {
            for &(at, _) in &heads {
                list.mutate_shape(ShapeIdx(at), |clipped| {
                    clipped.shape = Shape::Vec(vec![Shape::convex_polygon(outline.clone(), colour, egui::Stroke::NONE), stem(snap(neck) - pixel, lanes_top)]);
                    clipped.clip_rect.max.y = clipped.clip_rect.max.y.max(lanes.top());
                });
            }
        }
    });
    // the widget drew no line: the playhead was out of view when the pass began
    if shown && lines.is_empty() {
        ui.painter().with_clip_rect(lanes.expand2(egui::vec2(1.0, 0.0))).add(stem(lanes_top, snap(lanes.bottom())));
    }
}

/// Where `mesh` is inked in `colour`.
fn inked(mesh: &Mesh, colour: Color32) -> Rect {
    mesh.vertices.iter().filter(|vertex| vertex.color == colour).fold(Rect::NOTHING, |mut inked, vertex| {
        inked.extend_with(vertex.pos);
        inked
    })
}
