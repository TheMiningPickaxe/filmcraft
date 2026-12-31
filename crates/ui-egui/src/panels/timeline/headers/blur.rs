//! The blur the header column takes while it is pulled off the panel: a picture of the column as it stood, taken from
//! the screen and blurred, which then slides out in its place.

use std::sync::Arc;

use egui::mutex::Mutex;
use egui::{Color32, ColorImage, Rect, TextureHandle, TextureOptions, Ui, pos2};

/// How far the blur spreads, in points.
const SIGMA: f32 = 7.0;
/// Over how many points the blurred picture fades out at its top and at its bottom.
const FADE: f32 = 56.0;

/// Where the picture arrives.
type Slot = Arc<Mutex<Option<Arc<ColorImage>>>>;

#[derive(Default)]
pub(super) struct Blur {
    /// Where the column stood when its picture was asked for, and the pass that asked.
    asked: Option<(Rect, u64, Slot)>,
    /// The blurred picture and the size it stands for, in points.
    picture: Option<(TextureHandle, egui::Vec2)>,
}

impl Blur {
    /// Asks, once, for a picture of the column standing in `column` as this pass draws it.
    pub(super) fn take_picture(&mut self, ctx: &egui::Context, column: Rect) {
        if self.asked.is_some() || self.picture.is_some() {
            return;
        }
        let slot = Slot::default();
        let (into, wake) = (slot.clone(), ctx.clone());
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
            *into.lock() = Some(image);
            wake.request_repaint();
        })));
        self.asked = Some((column, ctx.cumulative_pass_nr(), slot));
        ctx.request_repaint();
    }

    /// Whether this pass asked for the picture, and so has to draw what it is of.
    pub(super) fn taking(&self, ctx: &egui::Context) -> bool {
        self.asked.as_ref().is_some_and(|(_, pass, _)| *pass == ctx.cumulative_pass_nr())
    }

    /// Paints the blurred column with its left edge at `left`, as far as `within` shows. `false` while there is no
    /// picture yet.
    pub(super) fn paint(&mut self, ui: &Ui, left: f32, within: Rect) -> bool {
        let ctx = ui.ctx();
        if self.picture.is_none()
            && let Some((column, _, slot)) = &self.asked
            && let Some(image) = slot.lock().take()
        {
            let pixels = ctx.pixels_per_point();
            self.picture = cut(&image, *column, pixels)
                .map(|cut| (ctx.load_texture("timeline-header-blur", blurred(&cut, SIGMA * pixels), TextureOptions::LINEAR), column.size()));
        }
        let Some((texture, size)) = &self.picture else { return false };
        let at = Rect::from_min_size(pos2(left, within.min.y), *size);
        ui.painter().with_clip_rect(within.intersect(ui.clip_rect())).add(faded(texture.id(), at));
        true
    }
}

/// `texture` over `at`, fading out toward its top and bottom edges rather than ending at them.
fn faded(texture: egui::TextureId, at: Rect) -> egui::Mesh {
    let fade = FADE.min(at.height() / 3.0);
    let mut mesh = egui::Mesh::with_texture(texture);
    for (y, alpha) in [(at.top(), 0.0), (at.top() + fade, 1.0), (at.bottom() - fade, 1.0), (at.bottom(), 0.0)] {
        let v = (y - at.top()) / at.height().max(1.0);
        let color = Color32::WHITE.gamma_multiply(alpha);
        mesh.vertices.push(egui::epaint::Vertex { pos: pos2(at.left(), y), uv: pos2(0.0, v), color });
        mesh.vertices.push(egui::epaint::Vertex { pos: pos2(at.right(), y), uv: pos2(1.0, v), color });
    }
    for row in [0, 2, 4] {
        mesh.add_triangle(row, row + 1, row + 2);
        mesh.add_triangle(row + 1, row + 3, row + 2);
    }
    mesh
}

/// The part of the screen's `image` under `at`, as far as the image reaches.
fn cut(image: &ColorImage, at: Rect, pixels: f32) -> Option<ColorImage> {
    let [width, height] = image.size;
    let place = |v: f32, most: usize| ((v * pixels).round().max(0.0) as usize).min(most);
    let (x, y) = (place(at.min.x, width), place(at.min.y, height));
    let size = [place(at.max.x, width).saturating_sub(x), place(at.max.y, height).saturating_sub(y)];
    (size[0] > 0 && size[1] > 0).then(|| image.region_by_pixels([x, y], size))
}

/// `image` under a Gaussian blur of `sigma` pixels: along its rows, then down its columns, its edges held.
fn blurred(image: &ColorImage, sigma: f32) -> ColorImage {
    let reach = (2.5 * sigma).ceil().max(1.0) as usize;
    let weights: Vec<f32> = (0..=2 * reach).map(|at| (-0.5 * ((at as f32 - reach as f32) / sigma.max(0.5)).powi(2)).exp()).collect();
    let total: f32 = weights.iter().sum();
    let [width, height] = image.size;
    let pass = |from: &[Color32], count: usize, stride: usize, length: usize, step: usize| {
        let mut to = from.to_vec();
        for line in 0..count {
            for at in 0..length {
                let mut sum = [0.0_f32; 4];
                for (offset, weight) in weights.iter().enumerate() {
                    let near = (at + offset).saturating_sub(reach).min(length - 1);
                    let colour = from.get(line * stride + near * step).copied().unwrap_or_default();
                    for (sum, value) in sum.iter_mut().zip(colour.to_array()) {
                        *sum += weight * f32::from(value);
                    }
                }
                let [r, g, b, a] = sum.map(|sum| (sum / total).round().clamp(0.0, 255.0) as u8);
                if let Some(pixel) = to.get_mut(line * stride + at * step) {
                    *pixel = Color32::from_rgba_premultiplied(r, g, b, a);
                }
            }
        }
        to
    };
    let across = pass(&image.pixels, height, width, width, 1);
    ColorImage::new([width, height], pass(&across, width, 1, height, width))
}
