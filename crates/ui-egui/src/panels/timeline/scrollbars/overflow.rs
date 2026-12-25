//! The "Overflow" row of Effect Controls' slider menu (a draft): a switch for the mode, an arrow to its flyout, and in the
//! flyout the setting that belongs to it, Historical Length.

use super::{Pos2, Rect, Sense, Tokens, controls_arrow, family_push, flyout_to_the_right, grace_key, open_pointer_key, pill_switch, pos2, settings_pill_row};

/// The width of the flyout's content, as the Minimap's.
const CONTENT_W: f32 = 257.4;

/// The Overflow row and its flyout: the pill switch of the mode, and while it is on an arrow and, under the pointer, a flyout
/// beside the menu with Historical Length as a switch. Whether a setting changed.
pub(super) fn overflow_rows(
    auto: &mut crate::automation::Registry,
    ui: &mut egui::Ui,
    settings: &mut filmcraft_project::TimelineUiSettings,
    content_w: f32,
    content_right: f32,
    t: &Tokens,
) -> bool {
    let mut changed = false;
    let on = settings.effects_bar.overflow;
    let sw_w = 34.0;
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
    let label = tl!("Overflow");
    let color = if on { t.text } else { t.text_faint };
    let galley = ui.painter().layout_no_wrap(label.to_string(), Tokens::ui(11.5), color);
    let x0 = super::slider_controls::pill_x(ui, row, label, false);
    let sw = Rect::from_min_size(pos2(x0, row.center().y - 8.0), egui::vec2(sw_w, 16.0));
    let c = pill_switch(ui, sw, on, t, super::host::id("effects-zoombar-overflow"), label);
    ui.painter().galley(pos2(x0 + sw_w + 10.0, row.center().y - galley.size().y / 2.0), galley, color);
    if on {
        controls_arrow(ui, row, content_w, content_right, flyout_to_the_right(ui, row, content_right, CONTENT_W), t.text_dim);
    }
    auto.add("timeline.zoomBar.settings.overflow", c.rect, label);
    if c.clicked() {
        settings.effects_bar.overflow = !on;
        changed = true;
    }

    // the flyout: opened by the pointer resting on the row, kept while it is on the row, round it, on the flyout or in the
    // gap between them, and for three seconds after, as the other windows are
    let flyout_id = super::host::id("effects-zoombar-overflow-flyout");
    let was_open = ui.data(|d| d.get_temp::<bool>(flyout_id.with("open"))).unwrap_or(false);
    let margin = ui.spacing().menu_margin;
    let popup_right = content_right + f32::from(margin.right);
    let popup_left = row.min.x - f32::from(margin.left);
    let flyout_w = CONTENT_W + 16.0 + f32::from(margin.left) + f32::from(margin.right);
    let gap = 4.0;
    let to_the_right = flyout_to_the_right(ui, row, content_right, CONTENT_W);
    let x = if to_the_right { popup_right + gap } else { (popup_left - gap - flyout_w).max(ui.ctx().content_rect().left()) };
    let height = 30.0 + f32::from(margin.top) + f32::from(margin.bottom) + 8.0;
    let flyout = Rect::from_min_size(pos2(x, row.center().y - height / 2.0), egui::vec2(flyout_w, height));
    let between = if to_the_right {
        Rect::from_min_max(pos2(popup_right, flyout.min.y), pos2(x, flyout.max.y))
    } else {
        Rect::from_min_max(pos2(x + flyout_w, flyout.min.y), pos2(popup_left, flyout.max.y))
    };
    let pointer: Option<Pos2> = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));
    let over = |r: Rect| pointer.is_some_and(|p| r.contains(p));
    let now = ui.input(|i| i.time);
    let opened_at = ui.data(|d| d.get_temp::<Pos2>(open_pointer_key())).unwrap_or(pos2(-1e9, -1e9));
    let moved = pointer.is_some_and(|p| (p - opened_at).length() > 6.0);
    let stamp_key = flyout_id.with("stamp");
    let stamp = ui.data(|d| d.get_temp::<f64>(stamp_key)).unwrap_or(-1e9);
    let around = Rect::from_min_max(pos2(popup_left - 24.0, row.min.y - 24.0), pos2(popup_right + 24.0, row.max.y + 24.0));
    let held = over(row) || over(flyout) || over(between) || over(around);
    let open = settings.effects_bar.overflow && ((over(row) && moved) || (was_open && (held || now - stamp < 3.0)));
    // one window at a time: opening this one takes the minimap's away
    if open && over(row) && moved {
        ui.data_mut(|d| d.insert_temp(super::host::id("timeline-zoombar-minimap-flyout").with("open"), false));
    }
    if open && held {
        ui.data_mut(|d| d.insert_temp(stamp_key, now));
    }
    ui.data_mut(|d| d.insert_temp(flyout_id.with("open"), open));
    if open && !held {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }
    if open {
        let mut historical = settings.effects_bar.historical_length;
        let panel =
            egui::Area::new(flyout_id).order(egui::Order::Debug).fixed_pos(pos2(x, flyout.min.y)).fade_in(false).interactable(true).show(ui.ctx(), |ui| {
                super::popup_frame(ui.style()).show(ui, |ui| {
                    ui.set_min_width(CONTENT_W + 16.0);
                    ui.set_max_width(CONTENT_W + 16.0);
                    let c = settings_pill_row(
                        ui,
                        t,
                        ui.available_width(),
                        tl!("Historical Length"),
                        super::host::id("effects-zoombar-historical-length"),
                        historical,
                        None,
                    );
                    auto.add("timeline.zoomBar.settings.historicalLength", c.rect, "Historical Length");
                    if c.clicked() {
                        historical = !historical;
                        family_push(ui, c.rect);
                        ui.data_mut(|data| data.insert_temp(grace_key(), now));
                    }
                });
            });
        family_push(ui, panel.response.rect);
        auto.add("timeline.zoomBar.settings.overflowFlyout", panel.response.rect, "Overflow Settings");
        if historical != settings.effects_bar.historical_length {
            settings.effects_bar.historical_length = historical;
            changed = true;
        }
    }
    changed
}
