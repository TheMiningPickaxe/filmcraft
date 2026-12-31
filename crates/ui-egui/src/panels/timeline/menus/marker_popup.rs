//! The menu of a right-clicked Timeline marker: a popup of FilmCraft's own, since a context menu of the framework takes
//! the keyboard back from a field that is typed in beside it. Automation ids `timeline.markerMenu.<row>`.

use craft::ui::contract::overlay::Anchor;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_project::MarkerId;
use serde_json::json;

use crate::FilmcraftApp;
use crate::panels::marker_properties::Owner;
use crate::panels::timeline::scrollbars::Tokens;
use crate::panels::timeline::{popup_frame, scrollbars};

const ROW_H: f32 = 28.0;
const PAD: f32 = 8.0;
const MIN_W: f32 = 116.0;
const FONT: f32 = 12.0;
/// The block of the marker's colour after "Color:", and the room before it.
const BLOCK: egui::Vec2 = egui::vec2(36.0, 16.0);
const BLOCK_GAP: f32 = 8.0;

/// The colour a marker shows: its custom colour, else its label's.
fn marker_rgb(app: &FilmcraftApp, marker: MarkerId) -> Option<[u8; 3]> {
    let marker = app.session.active_sequence()?.markers.iter().find(|m| m.id == marker)?;
    Some(marker.custom_color.map_or_else(|| app.session.prefs.labels.rgb(marker.color), |c| c.0))
}

/// One row of the menu reading `words`.
fn row(ui: &mut egui::Ui, width: f32, words: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let color = Tokens::for_dark(ui.visuals().dark_mode).text;
    ui.painter().text(pos2(rect.left() + PAD, rect.center().y), Align2::LEFT_CENTER, words, Tokens::ui(FONT), color);
    response
}

/// Draws `marker`'s menu at `anchor`; `since` is the frame it was first drawn in. Returns whether it stays open.
pub(super) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, marker: MarkerId, anchor: &Anchor, since: u64) -> bool {
    let ctx = ui.ctx().clone();
    let first = ctx.cumulative_frame_nr() == since;
    if first {
        // the menu opens with its colour picker shut
        scrollbars::close_color_picker(&ctx);
    }
    let (Some([r, g, b]), Some(owner)) = (marker_rgb(app, marker), Owner::current(app, false)) else { return false };
    let color = Color32::from_rgb(r, g, b);
    let (words, edit, delete) = (tl!("Color:"), tl!("Edit Marker…"), tl!("Delete Marker"));
    let measure = |text: &str| ui.painter().layout_no_wrap(text.to_string(), Tokens::ui(FONT), Color32::WHITE).size().x;
    let words_w = measure(words);
    let width = [words_w + BLOCK_GAP + BLOCK.x, measure(edit), measure(delete)].into_iter().fold(MIN_W - 2.0 * PAD, f32::max) + 2.0 * PAD;
    let frame = popup_frame(ui.style());
    let at = match anchor {
        Anchor::Point(point) => *point,
        Anchor::Rect(rect) => rect.left_bottom(),
        _ => ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default(),
    };
    let size = vec2(width, ROW_H * 3.0) + frame.total_margin().sum();
    let corner = scrollbars::popup_corner(at, size, ctx.content_rect());
    // Escape leaves a field being typed in first, and closes the menu from there
    let typing = ctx.text_edit_focused();
    let area = egui::Area::new(egui::Id::unique("timeline-marker-menu")).order(egui::Order::Foreground).fixed_pos(corner).fade_in(false);
    let shown = area.show(&ctx, |ui| {
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let color_row = row(ui, width, words);
            let block = Rect::from_min_size(pos2(color_row.rect.left() + PAD + words_w + BLOCK_GAP, color_row.rect.center().y - BLOCK.y / 2.0), BLOCK);
            ui.painter().rect_filled(block, 3.0, color);
            ui.painter().rect_stroke(block, 3.0, Stroke::new(1.0, Color32::from_gray(90)), StrokeKind::Inside);
            if color_row.hovered() {
                scrollbars::slider_cursor(ui.ctx(), egui::CursorIcon::PointingHand);
            }
            (color_row, row(ui, width, edit), row(ui, width, delete))
        })
    });
    let menu = shown.inner.response.rect;
    let (color_row, edit_row, delete_row) = shown.inner.inner;
    app.auto.add("timeline.markerMenu.color", color_row.rect, "Color");
    app.auto.add("timeline.markerMenu.properties", edit_row.rect, "Edit Marker…");
    app.auto.add("timeline.markerMenu.delete", delete_row.rect, "Delete Marker");

    // each opening of the picker is its own undo step
    let picked_key = egui::Id::unique("timeline-marker-color-pick");
    if color_row.clicked() {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(picked_key, frame));
    }
    let (picked, picker) = scrollbars::marker_picker(ui, &mut app.auto, (marker.0, menu, color_row.rect), color, color_row.clicked());
    if let Some(color) = picked {
        let opened = ctx.data(|d| d.get_temp::<u64>(picked_key)).unwrap_or(since);
        if let Err(e) = app.session.execute("markers.edit", json!({"marker": marker.0, "color": color, "merge": format!("picker{opened}")})) {
            app.ui.status = e.to_string();
        }
        ctx.request_repaint();
    }

    let command = [(edit_row.clicked(), "markers.properties"), (delete_row.clicked(), "markers.delete")].into_iter().find(|(ran, _)| *ran);
    if let Some((_, command)) = command {
        let mut params = owner.params();
        params["marker"] = json!(marker.0);
        if let Err(e) = crate::menus::invoke(app, &ctx, command, params) {
            app.ui.status = e;
        }
        return false;
    }
    let outside = !first
        && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !menu.contains(p) && !picker.is_some_and(|r| r.contains(p))));
    !(outside || (!typing && crate::framework::escape_pressed(&ctx)))
}
