//! The ruler's ticks and times in Milliseconds and Audio Samples. The widget steps from ten units straight to half a
//! second, so between those zooms its times stand far further apart than the ruler is wide and none show. Here they
//! are written again with the steps between, spaced as they are everywhere else.

use egui::{Color32, FontId, Rect, Shape, Stroke, emath::GuiRounding, epaint::ClippedShape, layers::ShapeIdx, pos2};
use filmcraft_time::Tick;

use super::tall_ruler::{commonest, each, number, upright};

/// A short tick's length as a share of a long one's.
const SHORT: f32 = 0.4;
/// The room between two times and between two ticks, in label heights: the widget's own.
const LABEL_GAP_LINES: f64 = 8.0;
const TICK_GAP_LINES: f64 = 0.75;

/// How the widget last drew its ticks and times, with their heights measured up from the ruler's foot.
#[derive(Clone)]
struct Look {
    font: FontId,
    ink: Color32,
    line: Stroke,
    foot: f32,
    long: f32,
    text: f32,
    height: f32,
}

/// The tick and the time strides in units, `base` of which make a second, when one unit is `points` wide: the widget's
/// rule over `ladder`.
fn strides(ladder: impl Iterator<Item = i64>, points: f64, height: f64) -> Option<(i64, i64)> {
    let label = ladder.into_iter().find(|step| *step as f64 * points >= height * LABEL_GAP_LINES)?.max(1);
    let tick = (1..=9).rev().filter(|k| label % k == 0).map(|k| label / k).find(|step| *step as f64 * points >= height * TICK_GAP_LINES);
    Some((tick.unwrap_or(label).max(1), label))
}

/// The time strides there are, up to hours: with `fine` the widget's and the ones it lacks.
fn ladder(base: i64, fine: bool) -> impl Iterator<Item = i64> {
    let under = if fine { &[1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000][..] } else { &[1, 2, 5, 10][..] };
    let half = base / 2;
    under
        .iter()
        .copied()
        .filter(move |step| *step < half.max(11))
        .chain(std::iter::once(half).chain([1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600].into_iter().map(move |seconds| base.saturating_mul(seconds))))
}

/// Writes the ticks and times the widget painted in the shapes from `from` on, inside `ruler`, again where its steps
/// leave some out.
pub(super) fn fill(ctx: &egui::Context, layer: egui::LayerId, from: usize, ruler: Rect, lane_left: f32, axis: &craft::timeline::ui::TimeAxis) {
    let rate = axis.format.rate;
    let mut shapes: Vec<(usize, ClippedShape)> = Vec::new();
    ctx.graphics_mut(|graphics| {
        for (at, clipped) in graphics.entry(layer).all_entries().enumerate().skip(from) {
            if matches!(clipped.shape, Shape::Text(_) | Shape::LineSegment { .. } | Shape::Vec(_) | Shape::Rect(_)) {
                shapes.push((at, clipped.clone()));
            }
        }
    });
    let (mut lines, mut numbers) = (Vec::new(), Vec::new());
    for (at, clipped) in &mut shapes {
        each(&mut clipped.shape, &mut |shape| match shape {
            Shape::LineSegment { points, stroke } if upright(points, ruler) => {
                lines.push((*at, points[0].y.max(points[1].y), (points[0].y - points[1].y).abs(), *stroke));
            }
            Shape::Text(text) if number(text, ruler) => {
                if let Some(section) = text.galley.job.sections.first() {
                    numbers.push((*at, section.format.font_id.clone(), section.format.color, text.pos.y, text.galley.size().y));
                }
            }
            _ => {}
        });
    }
    // the ticks all stand on one foot; a split In or Out mark's stem does not
    let Some(foot) = commonest(lines.iter().map(|line| line.1)).or(Some(ruler.max.y)) else { return };
    lines.retain(|line| (line.1 - foot).abs() < 1.5);
    // the look is kept for the zooms at which the widget draws no time at all
    let key = egui::Id::unique("timeline-fine-ruler-look");
    let mut look = ctx.data(|data| data.get_temp::<Look>(key)).unwrap_or_else(|| {
        let style = ctx.global_style();
        let ink = style.visuals.weak_text_color();
        let font = egui::TextStyle::Small.resolve(&style);
        let height = font.size * 1.25;
        Look { font, ink, line: Stroke::new(1.0, ink), foot: 2.0, long: 6.0, text: 6.0 + 2.0 + height, height }
    });
    let longest = lines.iter().map(|line| line.2).fold(0.0, f32::max);
    if let Some(line) = lines.iter().find(|line| line.2 >= longest - 0.5) {
        (look.line, look.foot, look.long) = (line.3, ruler.max.y - line.1, longest);
    }
    if let Some(text) = numbers.first() {
        (look.font, look.ink, look.text, look.height) = (text.1.clone(), text.2, ruler.max.y - text.3, text.4);
        ctx.data_mut(|data| data.insert_temp(key, look.clone()));
    }
    let base = rate.timecode_base();
    let points = axis.view.points_per_second / rate.as_f64();
    let height = f64::from(look.height);
    let Some((tick, label)) = strides(ladder(base, true), points, height) else { return };
    if !(points > 0.0 && points.is_finite()) || strides(ladder(base, false), points, height) == Some((tick, label)) {
        return;
    }
    // the widget's own go, and these take the place of the first of them, under the playhead's head
    let taken: Vec<usize> = lines.iter().map(|line| line.0).chain(numbers.iter().map(|number| number.0)).collect();
    let slot =
        taken.iter().copied().min().or_else(|| {
            shapes.iter().rev().find(|(_, clipped)| matches!(&clipped.shape, Shape::Rect(back) if back.rect.contains_rect(ruler))).map(|(at, _)| *at)
        });
    for (at, clipped) in &mut shapes {
        if taken.contains(at) {
            each(&mut clipped.shape, &mut |shape| match shape {
                Shape::LineSegment { points, .. } if upright(points, ruler) => *shape = Shape::Noop,
                Shape::Text(text) if number(text, ruler) => *shape = Shape::Noop,
                _ => {}
            });
        }
    }
    let first = rate.frame_at(axis.view.start).max(0) / tick;
    let width = ruler.max.x - lane_left;
    let last = rate.frame_at(axis.view.time_at(width.max(0.0), 0.0)).max(0) / tick + 1;
    let pixels = ctx.pixels_per_point();
    let mut drawn = Vec::new();
    // no more ticks than fit: a damaged view must not ask for millions
    for step in (first..=last).take(4096) {
        let units = step.saturating_mul(tick);
        let at: Tick = rate.tick_of(units);
        let x = axis.x_of(at, lane_left);
        let major = units % label == 0;
        let length = if major { look.long } else { look.long * SHORT };
        let foot = ruler.max.y - look.foot;
        drawn.push(Shape::LineSegment { points: [pos2(x, foot - length), pos2(x, foot)], stroke: look.line });
        if major {
            let galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(craft::timeline::format_time(at, &axis.format), look.font.clone(), look.ink));
            let place = pos2(x - galley.size().x / 2.0, ruler.max.y - look.text).round_to_pixels(pixels);
            drawn.push(Shape::galley(place, galley, look.ink));
        }
    }
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let mut drawn = Some(Shape::Vec(drawn));
        for (at, clipped) in shapes {
            let kept = if Some(at) == slot {
                let mine = drawn.take().unwrap_or(Shape::Noop);
                Shape::Vec(vec![clipped.shape, mine])
            } else if taken.contains(&at) {
                clipped.shape
            } else {
                continue;
            };
            list.mutate_shape(ShapeIdx(at), |old| old.shape = kept);
        }
        if let Some(drawn) = drawn {
            list.add(ruler, drawn);
        }
    });
}
