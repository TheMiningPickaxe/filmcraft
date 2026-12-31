//! The ruler stands as high as what the header column shows beside it: its numbers begin level with the top of the
//! timer, or of the toolbar while the timer is hidden, and its lines take the room down to their foot. Where there is
//! room the numbers are set larger than the widget sets them and the lines are drawn longer. A calm ruler keeps its
//! lines short, and its numbers come down to them: the room between the two is the same everywhere. Where the widget's
//! numbers would run into each other only every few of them are kept.

use egui::{Rect, Shape, emath::GuiRounding, epaint::ClippedShape, layers::ShapeIdx, pos2, vec2};

/// The most the numbers are set larger, and what they keep of it where the room is short.
const TEXT_SCALE: f32 = 1.25;
const TIGHT_SCALE: f32 = 1.1;
/// The same, and the longest the lines get, when the ruler is to stay calm.
const CALM_SCALE: f32 = 1.12;
const CALM_LINE: f32 = 20.0;
/// The room kept between two numbers.
const NUMBER_GAP: f32 = 6.0;
/// The room between a number and the longest line under it, and what is left of it where the ruler is short.
const LINE_GAP: f32 = 3.0;
const TIGHT_GAP: f32 = 1.5;
/// The shortest the longest lines get; with less room the numbers give up their larger size, then begin higher.
const MIN_LINE: f32 = 8.0;
/// The room over the body in which the widget may already have drawn a number.
const REACH_UP: f32 = 16.0;
/// Every how many of the widget's numbers may be kept: its longest step is an hour, so these are hours, days and weeks.
const EVERY: [u16; 11] = [1, 2, 3, 4, 6, 8, 12, 24, 48, 168, 720];
/// How far a number set right of its line stands from it.
const LINE_INSET: f32 = 3.0;

/// Where the Timeline's start is, in the ruler.
#[derive(Clone, Copy)]
pub(super) struct Start {
    pub x: f32,
    /// Nothing stands left of the ruler to take the first number's left half: it is set right of its line instead.
    pub at_edge: bool,
}

/// Sets what the widget painted in the shapes `from..to` of `layer` between `top`, where the numbers are to begin, and
/// the foot the lines stand on. `area` is the ruler's room, from the top of the panel's body to the track panes. A
/// `calm` ruler keeps its numbers smaller and its lines shorter. Returns where the numbers end.
pub(super) fn fill(ctx: &egui::Context, layer: egui::LayerId, (from, to): (usize, usize), area: Rect, top: f32, calm: bool, start: Start) -> Option<f32> {
    let (text_scale, most_line) = if calm { (CALM_SCALE, CALM_LINE) } else { (TEXT_SCALE, f32::INFINITY) };
    let mut shapes: Vec<(usize, ClippedShape)> = Vec::new();
    ctx.graphics_mut(|graphics| {
        for (at, clipped) in graphics.entry(layer).all_entries().enumerate().take(to).skip(from) {
            if matches!(clipped.shape, Shape::Text(_) | Shape::LineSegment { .. } | Shape::Vec(_)) {
                shapes.push((at, clipped.clone()));
            }
        }
    });
    let reach = area.with_min_y(area.min.y - REACH_UP);
    // each line's foot and length; each number's top, height, middle and width, with the font they are set in
    let (mut lines, mut numbers, mut font) = (Vec::new(), Vec::new(), None);
    for (_, clipped) in &mut shapes {
        each(&mut clipped.shape, &mut |shape| match shape {
            Shape::LineSegment { points, .. } if upright(points, reach) => {
                lines.push((points[0].y.max(points[1].y), (points[0].y - points[1].y).abs()));
            }
            Shape::Text(text) if number(text, reach) => {
                let ink = text.galley.mesh_bounds;
                numbers.push((text.pos.y + ink.min.y, ink.height(), text.pos.x + ink.center().x, ink.width()));
                if font.is_none() {
                    font = text.galley.job.sections.first().map(|section| section.format.font_id.clone());
                }
            }
            _ => {}
        });
    }
    let mut font = font?;
    // the ruler's own are the ones most share: the foot the lines stand on and the row the numbers stand in
    let foot = commonest(lines.iter().map(|line| line.0))?;
    let high = commonest(numbers.iter().map(|number| number.0))?;
    let longest = lines.iter().filter(|line| near(line.0, foot)).map(|line| line.1).fold(0.0, f32::max);
    numbers.retain(|number| near(number.0, high));
    let tall = numbers.iter().map(|number| number.1).fold(0.0, f32::max);
    if longest <= 0.0 || tall <= 0.0 {
        return None;
    }
    numbers.sort_by(|a, b| a.2.total_cmp(&b.2));
    // A long Timeline zoomed far out has the widget's numbers closer than they are wide: every few are kept then,
    // counted from the start so that they stay the same ones while the view scrolls.
    let widest = numbers.iter().map(|number| number.3).fold(0.0, f32::max);
    let apart = numbers.windows(2).map(|pair| pair[1].2 - pair[0].2).filter(|apart| *apart > 1.0).fold(f32::INFINITY, f32::min);
    let every = EVERY.into_iter().find(|every| f32::from(*every) * apart >= widest + NUMBER_GAP).unwrap_or(1440);
    let kept = |middle: f32| every == 1 || (((middle - start.x) / apart).round() as i64).rem_euclid(i64::from(every)) == 0;
    numbers.retain(|number| kept(number.2));
    let first = |middle: f32| start.at_edge && (middle - start.x).abs() < 2.0;
    // never so large that two numbers run into each other
    let fits = numbers
        .windows(2)
        .map(|pair| {
            if first(pair[0].2) {
                (pair[1].2 - start.x - LINE_INSET - NUMBER_GAP) / (pair[0].3 + pair[1].3 / 2.0).max(1.0)
            } else {
                (pair[1].2 - pair[0].2 - NUMBER_GAP) / pair[0].3.max(pair[1].3).max(1.0)
            }
        })
        .fold(text_scale, f32::min);
    let largest = fits.max(1.0);
    let gap = (foot - top - tall - MIN_LINE).clamp(TIGHT_GAP, LINE_GAP);
    // the numbers at their largest while the lines keep their length, else smaller, and the lines take what is left
    let scale = ((foot - top - gap - longest) / tall).clamp(TIGHT_SCALE.min(largest), largest);
    let scale = scale.min(((foot - top - gap - MIN_LINE) / tall).max(1.0));
    let line = (foot - top - gap - tall * scale).clamp(MIN_LINE, most_line);
    let top = foot - line - gap - tall * scale;
    let stretch = line / longest;
    font.size *= scale;
    let pixels = ctx.pixels_per_point();
    let mut bottom = top;
    for (_, clipped) in &mut shapes {
        let (mut moved, mut low) = (false, clipped.clip_rect.max.y);
        each(&mut clipped.shape, &mut |shape| match shape {
            Shape::LineSegment { points, .. } if upright(points, reach) && near(points[0].y.max(points[1].y), foot) => {
                let stand = points[0].y.max(points[1].y);
                for point in points.iter_mut() {
                    point.y = stand - (stand - point.y) * stretch;
                }
                moved = true;
            }
            Shape::Text(text) if number(text, reach) && near(text.pos.y + text.galley.mesh_bounds.min.y, high) => {
                let Some(section) = text.galley.job.sections.first() else { return };
                let (words, colour) = (text.galley.text().to_owned(), section.format.color);
                let middle = text.pos.x + text.galley.mesh_bounds.center().x;
                if !kept(middle) {
                    *shape = Shape::Noop;
                    return;
                }
                text.galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(words, font.clone(), colour));
                let ink = text.galley.mesh_bounds;
                let x = if first(middle) { start.x + LINE_INSET - ink.min.x } else { middle - ink.center().x };
                text.pos = pos2(x, top - ink.min.y).round_to_pixels(pixels);
                bottom = bottom.max(text.pos.y + ink.max.y);
                low = low.max(text.pos.y + ink.max.y + 1.0);
                moved = true;
            }
            _ => {}
        });
        if moved {
            // the widget cuts each to the room it drew it in: widen that to where it stands now
            clipped.clip_rect.min = pos2(area.min.x.max(clipped.clip_rect.min.x - 8.0), clipped.clip_rect.min.y.min(top - 1.0));
            clipped.clip_rect.max = pos2((clipped.clip_rect.max.x + 8.0).min(area.max.x), low);
        }
    }
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        for (at, new) in shapes {
            list.mutate_shape(ShapeIdx(at), |clipped| *clipped = new);
        }
    });
    Some(bottom)
}

/// Whether two heights are the same row's.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.5
}

/// The height most of `heights` share.
pub(super) fn commonest(heights: impl Iterator<Item = f32>) -> Option<f32> {
    let heights: Vec<f32> = heights.collect();
    heights.iter().copied().max_by_key(|at| heights.iter().filter(|other| near(**other, *at)).count())
}

pub(super) fn each(shape: &mut Shape, act: &mut impl FnMut(&mut Shape)) {
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| each(shape, act)),
        _ => act(shape),
    }
}

/// An upright line of the ruler's.
pub(super) fn upright(points: &[egui::Pos2; 2], area: Rect) -> bool {
    (points[0].x - points[1].x).abs() < 0.1 && points.iter().all(|point| area.expand(1.0).contains(*point))
}

/// One of the ruler's times; one at its left end starts left of it.
pub(super) fn number(text: &egui::epaint::TextShape, area: Rect) -> bool {
    let words = text.galley.text();
    !words.is_empty() && words.chars().all(|c| c.is_ascii_digit() || ":;+.".contains(c)) && area.expand2(vec2(60.0, 1.0)).contains(text.pos + vec2(0.0, 1.0))
}
