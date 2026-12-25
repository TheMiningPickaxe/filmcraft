//! The three-line menu mark (≡), drawn on whole pixels so both gaps between its bars are always the same. A scaled
//! drawing lands each bar at its own fraction of a pixel, which makes one gap look tighter than the other.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use craft::behavior::IconId;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, pos2, vec2};

/// A bar's thickness in points.
const BAR: f32 = 1.2;

/// A bar's thickness and the step from one bar's top to the next one's, in whole pixels, for bars `pitch` points apart.
fn bar_pixels(ppp: f32, pitch: f32) -> (f32, f32) {
    let bar = (BAR * ppp).round().max(1.0);
    (bar, (pitch * ppp).round().max(bar + 1.0))
}

/// Paints the mark centred on `center`: bars `width` points wide and `pitch` points apart.
pub(crate) fn paint(painter: &Painter, center: Pos2, width: f32, pitch: f32, color: Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let (bar, step) = bar_pixels(ppp, pitch);
    let wide = (width * ppp).round().max(1.0);
    let left = (center.x * ppp - wide / 2.0).round();
    let top = (center.y * ppp - bar / 2.0).round() - step;
    for row in [0.0, 1.0, 2.0] {
        let min = pos2(left / ppp, (top + row * step) / ppp);
        painter.rect_filled(Rect::from_min_size(min, vec2(wide, bar) / ppp), CornerRadius::ZERO, color);
    }
}

/// The mark as an icon `side` points square at `ppp`, for buttons that take an icon: its drawing has one unit per
/// screen pixel, so it is never scaled. Each size is registered once.
pub(crate) fn icon(side: f32, ppp: f32) -> IconId {
    static ICONS: Mutex<Option<HashMap<(u32, u32, u32, u32), &'static str>>> = Mutex::new(None);
    let px = (side * ppp).round().clamp(1.0, 512.0);
    // The catalog's three-line mark: 16 of 24 units wide, its bars 7 units apart. Bars stepped evenly from the middle
    // keep the drawing mirrored top to bottom, so its gaps match even where the icon is shown scaled (a window on a
    // display with another scale).
    let (bar, step) = bar_pixels(ppp, side * 7.0 / 24.0);
    let wide = (px * 16.0 / 24.0).round();
    let key = (px as u32, bar as u32, step as u32, wide as u32);
    let mut icons = ICONS.lock().unwrap_or_else(PoisonError::into_inner);
    let name = *icons.get_or_insert_default().entry(key).or_insert_with(|| {
        let left = ((px - wide) / 2.0).floor();
        let top = ((px - bar) / 2.0).floor() - step;
        let bars: String = [0.0, 1.0, 2.0].iter().map(|row| format!(r#"<rect x="{left}" y="{}" width="{wide}" height="{bar}"/>"#, top + row * step)).collect();
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {px} {px}" width="{px}" height="{px}">{bars}</svg>"#);
        // Registered icons live as long as the program; there is one per screen scale in use.
        let name: &'static str = Box::leak(format!("filmcraft-menu-{}-{}-{}-{}", key.0, key.1, key.2, key.3).into_boxed_str());
        let drawing: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        let set = Box::leak(Box::new([(name, drawing)]));
        craft::ui::primitives::register_app_icons(Box::leak(Box::new(craft::ui::primitives::AppIcons::new(name, None, set))));
        name
    });
    IconId::new(name)
}
