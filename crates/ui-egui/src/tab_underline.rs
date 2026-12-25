//! The underline of a shown tab, two screen pixels thick. The tab widgets stroke it `stroke.thick` (2 points, which
//! is three pixels on a 150% screen) and the theme has no width of its own for it, so the finished frame's shapes are
//! thinned instead.

use egui::{Color32, Rect, Shape};

/// The widget's underline width in points (`stroke.thick`).
const WIDGET_WIDTH: f32 = 2.0;
/// The width it is drawn with, in screen pixels.
const PIXELS: f32 = 2.0;

fn key() -> egui::Id {
    egui::Id::unique("filmcraft-tab-underline")
}

fn reach_key() -> egui::Id {
    egui::Id::unique("filmcraft-tab-underline-reach")
}

/// A tab whose underline is to reach over the marks beside its title: the tab's place, the left edge of the mark before
/// the title and the right edge of the one after it.
#[derive(Clone, Copy)]
struct Reach {
    tab: Rect,
    first: f32,
    last: f32,
}

/// Takes the colour the tabs underline in (the theme's text colour) for the frame being drawn, and makes sure the
/// plugin that thins the underlines is installed.
pub(crate) fn expect(ctx: &egui::Context, color: Color32) {
    ctx.add_plugin(ThinUnderlines);
    ctx.data_mut(|d| {
        d.insert_temp(key(), color);
        d.remove::<Reach>(reach_key());
    });
}

/// Starts the underline of the tab at `tab` as far before `first`, its × mark's left edge, as it ends past `last`, its
/// menu mark's right edge.
pub(crate) fn reach(ctx: &egui::Context, tab: Rect, first: f32, last: f32) {
    ctx.data_mut(|d| d.insert_temp(reach_key(), Reach { tab, first, last }));
}

struct ThinUnderlines;

impl egui::Plugin for ThinUnderlines {
    fn debug_name(&self) -> &'static str {
        "filmcraft-tab-underline"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let Some(color) = ctx.data(|d| d.get_temp::<Color32>(key())) else { return };
        let reach = ctx.data(|d| d.get_temp::<Reach>(reach_key()));
        for clipped in &mut output.shapes {
            thin(&mut clipped.shape, color, output.pixels_per_point, reach);
        }
    }
}

/// Thins `shape` when it is a level stroke of the underline's width and colour, and puts it on whole pixels.
fn thin(shape: &mut Shape, color: Color32, ppp: f32, reach: Option<Reach>) {
    let underline = |from: egui::Pos2, to: egui::Pos2, width: f32, ink: Color32| from.y == to.y && width == WIDGET_WIDTH && ink == color;
    // an even width of pixels is crisp with its middle between two of them
    let level = |y: f32| (y * ppp).round() / ppp;
    let lengthen = |from: &mut egui::Pos2, to: &mut egui::Pos2| {
        let Some(Reach { tab, first, last }) = reach else { return };
        let (left, right) = if from.x <= to.x { (from, to) } else { (to, from) };
        if tab.x_range().contains(left.x) && left.y >= tab.top() && left.y <= tab.bottom() + 1.0 {
            left.x = left.x.min(first - (right.x - last).max(0.0));
        }
    };
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|s| thin(s, color, ppp, reach)),
        Shape::LineSegment { points: [from, to], stroke } if underline(*from, *to, stroke.width, stroke.color) => {
            lengthen(from, to);
            (from.y, to.y) = (level(from.y), level(to.y));
            stroke.width = PIXELS / ppp;
        }
        Shape::Path(path) => {
            let egui::epaint::ColorMode::Solid(ink) = path.stroke.color else { return };
            let width = path.stroke.width;
            if let [from, to] = path.points.as_mut_slice()
                && underline(*from, *to, width, ink)
            {
                lengthen(from, to);
                (from.y, to.y) = (level(from.y), level(to.y));
                path.stroke.width = PIXELS / ppp;
            }
        }
        _ => {}
    }
}
