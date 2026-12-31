//! The Timeline's toolbar host slot: the Nest member before the framework's buttons, the
//! mapping of the framework buttons' responses to engine commands, the marks of the toolbar's own
//! buttons, and the display settings and length popovers.

use craft::behavior::IconId;
use craft::timeline::ui::TimelineToolbar;
use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::overlay::Dismiss;
use craft::ui::contract::{Bind, LeastWidth, Props as _, RowAlign, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Divider, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::popover::Popover;
use craft::ui::primitives::{AppIcons, IconSpec};
use craft::ui::runtime::env::Env;
use craft::ui::style::Span;
use egui::{Align2, Color32, Rect, Response, Sense, Ui, vec2};
use serde_json::json;

use crate::FilmcraftApp;
use crate::panels::timeline::scrollbars::{Tokens, accessible_name};

mod menu;

/// Shows the Nest toggle, the toolbar's lead member, lit while sequences edit in as nests. The response
/// goes back through the lead slot to [`after`], which runs the command.
pub(crate) fn nest(ui: &mut Ui, on: bool) -> Response {
    craft::ui::primitives::register_app_icons(&BLANK);
    let response = ToggleButton::new(tl!("Insert and overwrite sequences as nests or individual clips"), Bind::given(on))
        .icon(IconSpec::svg(IconId::new(BLANK_ICON)))
        .icon_only()
        .automation_key("timeline.toggle.nest")
        .show(ui)
        .edit
        .response;
    let env = Env::of(ui);
    let style = craft::ui::style::StyleCx::of_env(ui.ctx(), &env);
    paint_nest_mark(ui.painter(), response.rect.center(), style.color(style.tokens.color.text.normal).egui());
    response
}

/// The room the Nest button keeps for its mark, which [`paint_nest_mark`] draws.
const BLANK_ICON: &str = "filmcraft-blank";
static BLANK: AppIcons = AppIcons::new(
    BLANK_ICON,
    None,
    &[(BLANK_ICON, br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="1" height="1" fill="none"/></svg>"#)],
);

/// The Nest button's mark, a stem with clips on both sides, pixel for pixel on a screen at 150%: left, top, width and
/// height in pixels from the mark's top left corner, and opacity.
const NEST_MARK: [(u8, u8, u8, u8, u8); 52] = [
    // the head of the stem
    (9, 0, 1, 1, 52),
    (10, 0, 4, 1, 127),
    (14, 0, 1, 1, 104),
    (9, 1, 1, 2, 127),
    (10, 1, 4, 2, 255),
    (9, 3, 1, 1, 77),
    (10, 3, 1, 1, 226),
    (11, 3, 1, 1, 255),
    (12, 3, 1, 1, 251),
    (13, 3, 1, 1, 178),
    (10, 4, 1, 1, 48),
    (11, 4, 1, 1, 255),
    (12, 4, 1, 1, 178),
    // the stem
    (11, 5, 1, 15, 255),
    (12, 5, 1, 15, 127),
    // the upper clips
    (3, 6, 1, 1, 52),
    (4, 6, 5, 1, 127),
    (9, 6, 1, 1, 63),
    (3, 7, 1, 2, 127),
    (4, 7, 5, 2, 255),
    (9, 7, 1, 2, 127),
    (3, 9, 1, 1, 52),
    (4, 9, 5, 1, 127),
    (9, 9, 1, 1, 63),
    (14, 6, 5, 1, 127),
    (19, 6, 1, 1, 104),
    (14, 7, 6, 2, 255),
    (14, 9, 5, 1, 127),
    (19, 9, 1, 1, 104),
    // the middle clips
    (0, 11, 1, 1, 117),
    (0, 12, 1, 1, 127),
    (0, 13, 1, 1, 117),
    (1, 11, 8, 3, 255),
    (9, 11, 1, 3, 127),
    (14, 11, 2, 3, 255),
    (16, 11, 1, 1, 230),
    (16, 12, 1, 1, 255),
    (16, 13, 1, 1, 230),
    // the lower clips
    (5, 15, 1, 1, 117),
    (6, 15, 3, 1, 127),
    (9, 15, 1, 1, 63),
    (5, 16, 4, 2, 255),
    (9, 16, 1, 2, 127),
    (5, 18, 1, 1, 117),
    (6, 18, 3, 1, 127),
    (9, 18, 1, 1, 63),
    (14, 15, 7, 1, 127),
    (21, 15, 1, 1, 40),
    (14, 16, 7, 2, 255),
    (21, 16, 1, 2, 127),
    (14, 18, 7, 1, 127),
    (21, 18, 1, 1, 40),
];

/// Paints the Nest button's mark centred on `center`, each rectangle on whole pixels. It is a mesh because the
/// painter's own rectangles drop single pixels.
pub(super) fn paint_nest_mark(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let ppp = painter.ctx().pixels_per_point();
    // the drawing's pixels, on this screen
    let scale = ppp / 1.5;
    let left = (center.x * ppp - 11.0 * scale).round();
    let top = (center.y * ppp - 10.0 * scale).round();
    let mut mesh = egui::Mesh::default();
    for (x, y, width, height, alpha) in NEST_MARK {
        let edge = |from: f32, at: u8| (from + f32::from(at) * scale).round() / ppp;
        let rect = egui::Rect::from_min_max(egui::pos2(edge(left, x), edge(top, y)), egui::pos2(edge(left, x + width), edge(top, y + height)));
        mesh.add_colored_rect(rect, color.gamma_multiply(f32::from(alpha) / 255.0));
    }
    painter.add(mesh);
}

/// Paints the length button's plus centred on `center`: two bars 4 pixels thick and 20 long on a screen at 150%, on
/// whole pixels.
pub(super) fn paint_plus(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let scale = ppp / 1.5;
    let (long, thick) = ((20.0 * scale).round(), (4.0 * scale).round().max(1.0));
    let (x, y) = ((center.x * ppp - long / 2.0).round(), (center.y * ppp - long / 2.0).round());
    let inset = ((long - thick) / 2.0).round();
    let pixels = |left: f32, top: f32, width: f32, height: f32| {
        egui::Rect::from_min_max(egui::pos2(left / ppp, top / ppp), egui::pos2((left + width) / ppp, (top + height) / ppp))
    };
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(pixels(x, y + inset, long, thick), color);
    // the upright in two parts, so no pixel is painted twice
    mesh.add_colored_rect(pixels(x + inset, y, thick, inset), color);
    mesh.add_colored_rect(pixels(x + inset, y + inset + thick, thick, long - inset - thick), color);
    painter.add(mesh);
}

/// Maps what the framework's toolbar buttons reported to engine commands. The commands toggle, so no
/// `on` parameter is sent.
pub(crate) fn after(app: &mut FilmcraftApp, ctx: &egui::Context, toolbar: &TimelineToolbar) {
    // The lead slot's members come back in the order `toolbar_lead` returned them: Nest first.
    if toolbar.lead.first().is_some_and(Response::clicked) {
        press(app, ctx, ToolButton::Nest);
    }
    if toolbar.snap.value().is_some() {
        press(app, ctx, ToolButton::Snap);
    }
    if toolbar.linked_selection.value().is_some() {
        press(app, ctx, ToolButton::Linked);
    }
    if toolbar.add_marker.clicked() {
        press(app, ctx, ToolButton::Marker);
    }
}

/// A toolbar button that runs a command.
#[derive(Clone, Copy)]
pub(super) enum ToolButton {
    Nest,
    Snap,
    Linked,
    Marker,
}

/// What a click on `button` does, wherever the button is drawn.
pub(super) fn press(app: &mut FilmcraftApp, ctx: &egui::Context, button: ToolButton) {
    match button {
        ToolButton::Nest => run(app, "sequence.nestSequences", json!({})),
        ToolButton::Snap => run(app, "sequence.snap", json!({})),
        ToolButton::Linked => run(app, "sequence.linkedSelection", json!({})),
        // through the menu path, so a marker under the playhead opens instead of stacking
        ToolButton::Marker => {
            if let Err(e) = crate::menus::invoke(app, ctx, "markers.add", json!({"target": "program"})) {
                app.ui.status = e;
            }
        }
    }
}

/// The popups of the length and display settings buttons; `ask` opens the display settings without a click on them.
pub(super) fn popups(app: &mut FilmcraftApp, ui: &mut Ui, length: &Response, settings: &Response, ask: bool, seq: u64) {
    length_menu(app, ui, length, length.clicked(), seq);
    menu::show(app, ui, settings, settings.clicked() || ask);
}

/// `seconds` as hours, minutes and seconds, without the parts that are zero.
fn length_time(seconds: f64) -> String {
    let whole = seconds.max(0.0).round() as u64;
    let parts = [(whole / 3600, "h"), (whole / 60 % 60, "m"), (whole % 60, "s")];
    let shown: Vec<String> = parts.iter().filter(|(n, _)| *n > 0).map(|(n, unit)| format!("{n}{unit}")).collect();
    if shown.is_empty() { "0s".to_owned() } else { shown.join(" ") }
}

/// The width of the length button's menu.
const LENGTH_W: u16 = 218;

/// The amount the box to add starts with.
const LENGTH_START: &str = "90m";

/// Whether `c` may be typed into the box to add: a digit or a unit.
fn length_key(c: char) -> bool {
    c.is_ascii_digit() || matches!(c.to_ascii_lowercase(), 'h' | 'm' | 's')
}

/// The seconds `text` names: `90m`, `1h30m`, `45s`, or a bare number of seconds. A bare number after a unit counts in
/// the next smaller one, as in `1h30`.
fn typed_seconds(text: &str) -> Option<f64> {
    let (mut total, mut amount, mut bare) = (0.0, None::<f64>, 1.0);
    for c in text.chars() {
        if let Some(digit) = c.to_digit(10) {
            amount = Some(amount.unwrap_or(0.0) * 10.0 + f64::from(digit));
            continue;
        }
        let unit = match c.to_ascii_lowercase() {
            'h' => 3600.0,
            'm' => 60.0,
            's' => 1.0,
            _ => return None,
        };
        total += amount.take()? * unit;
        bare = if unit > 60.0 { 60.0 } else { 1.0 };
    }
    total += amount.unwrap_or(0.0) * bare;
    (total > 0.0).then_some(total.min(super::lengths::MAX_ADDED))
}

/// `seconds` moved `steps` along the amounts a drag goes through: whole seconds up to a minute, then whole minutes.
fn length_step(seconds: f64, steps: i64) -> f64 {
    // the place on that ladder: 1 to 59 for the seconds, then one more for each minute
    let place = if seconds < 60.0 { seconds } else { 59.0 + seconds / 60.0 };
    // from between two places the first step goes to the next one that way
    let from = if steps > 0 { place.floor() } else { place.ceil() };
    let most = 59.0 + (super::lengths::MAX_ADDED / 60.0).floor();
    let place = (from + steps as f64).clamp(1.0, most);
    if place < 60.0 { place } else { (place - 59.0) * 60.0 }
}

/// `seconds`, an amount a drag or an arrow key set, as the box writes it: `45s`, `90m`.
fn length_amount(seconds: f64) -> String {
    if seconds < 60.0 { format!("{seconds:.0}s") } else { format!("{:.0}m", seconds / 60.0) }
}

/// Selects everything in the text field `edit`, which holds `text`.
fn select_text(ctx: &egui::Context, edit: egui::Id, text: &str) {
    let mut state = egui::text_edit::TextEditState::load(ctx, edit).unwrap_or_default();
    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(all));
    state.store(ctx, edit);
}

/// The box in `field` that holds the amount to add: dragged sideways like the other numbers (a step per point, ten
/// with Shift, a tenth with Cmd/Ctrl), or clicked to type it (Up and Down step it). Only digits and the units h, m and
/// s can be typed: any other character shows for one frame and is gone. Returns whether Enter asked to add the amount.
fn length_box(app: &mut FilmcraftApp, ui: &mut Ui, field: Rect, text: &mut String) -> bool {
    let ctx = ui.ctx().clone();
    let id = egui::Id::unique("timeline.length.box");
    let (edit_id, editing_id, owed_id) = (id.with("edit"), id.with("editing"), id.with("owed"));
    let name = tl!("Time to add");
    ui.painter().rect_filled(field, 3.0, Color32::from_gray(16));
    app.auto.add("timeline.length.custom", field, name);
    // while typing: whether this is the first frame of it
    let Some(fresh) = ctx.data(|d| d.get_temp::<bool>(editing_id)) else {
        let response = ui.interact(field, id, Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, format!("{name} {text}")));
        if response.hovered() || response.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if response.drag_started() {
            ctx.data_mut(|d| d.insert_temp(owed_id, 0.0_f32));
        }
        if response.dragged() {
            let speed = ctx.input(|i| {
                if i.modifiers.shift {
                    10.0
                } else if i.modifiers.command {
                    0.1
                } else {
                    1.0
                }
            });
            let owed = ctx.data(|d| d.get_temp::<f32>(owed_id)).unwrap_or(0.0) + response.drag_delta().x * speed;
            let steps = owed.trunc();
            ctx.data_mut(|d| d.insert_temp(owed_id, owed - steps));
            if steps != 0.0 {
                *text = length_amount(length_step(typed_seconds(text).unwrap_or(0.0), steps as i64));
            }
        }
        if response.clicked() {
            ctx.data_mut(|d| d.insert_temp(editing_id, true));
            ctx.memory_mut(|m| m.request_focus(edit_id));
            ctx.request_repaint();
        }
        ui.painter().text(field.center(), Align2::CENTER_CENTER, text.as_str(), Tokens::ui(12.0), Color32::WHITE);
        return false;
    };
    let steps = ui.input_mut(|i| {
        i64::from(i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) - i64::from(i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown))
    });
    if steps != 0 {
        *text = length_amount(length_step(typed_seconds(text).unwrap_or(0.0), steps));
        select_text(&ctx, edit_id, text);
    }
    let edit = egui::TextEdit::singleline(text)
        .id(edit_id)
        .char_limit(12)
        .frame(egui::Frame::NONE)
        .font(Tokens::ui(12.0))
        .text_color(Color32::WHITE)
        .align(Align2::CENTER_CENTER);
    let response = accessible_name(ui.put(field, edit), name);
    // whatever else was typed has just been drawn, and goes with the next frame
    if !text.chars().all(length_key) {
        let mut state = egui::text_edit::TextEditState::load(&ctx, edit_id).unwrap_or_default();
        let caret = state.cursor.char_range().map_or(0, |range| usize::from(range.primary.index));
        let kept = text.chars().take(caret).filter(|c| length_key(*c)).count();
        text.retain(length_key);
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(kept))));
        state.store(&ctx, edit_id);
        ctx.request_repaint();
    }
    // the units are written small, typed with Shift or Caps Lock too
    text.make_ascii_lowercase();
    if fresh {
        select_text(&ctx, edit_id, text);
        ctx.data_mut(|d| d.insert_temp(editing_id, false));
        ctx.request_repaint();
    } else if !ctx.memory(|m| m.has_focus(edit_id)) {
        ctx.data_mut(|d| d.remove_temp::<bool>(editing_id));
        if text.is_empty() {
            *text = LENGTH_START.to_owned();
        }
    }
    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// The menu of the length button: how long the Timeline is, farther by a set amount or the one in its box, and back to
/// the usual length. It stays open while amounts are added and closes on a click outside.
fn length_menu(app: &mut FilmcraftApp, ui: &mut Ui, opener: &Response, toggle: bool, seq: u64) {
    let open_id = egui::Id::unique("timeline.length.open");
    let custom_id = egui::Id::unique("timeline.length.custom");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    if toggle {
        open = !open;
    }
    let mut custom = ui.data(|d| d.get_temp::<String>(custom_id)).unwrap_or_else(|| LENGTH_START.to_owned());
    let was = app.tl.lengths.added(seq);
    let mut extra = was;
    let mut reset_length = false;
    let total = app.tl.lengths.total(seq);
    // a width of its own: the rows fill it, and would take the whole window without it
    let popover = Popover::new(tl!("Timeline Length"), Bind::bound(&mut open)).max_width(LeastWidth::Points(LENGTH_W));
    // the box is egui's own field, which the popover takes to be outside itself: only a press outside closes the menu,
    // or typing there would
    let _ = popover.dismiss(Dismiss::new()).opened_by(opener).show(ui, |ui, _| {
        Stack::new().show(ui, |ui, _| {
            Row::new().fill_width().align(RowAlign::Center).show(ui, |ui, _| {
                let label = Span::new(format!("{} ", tl!("Total Time:"))).muted();
                Text::styled(vec![label, Span::new(length_time(total)).strong()]).automation_key("timeline.length.total").show(ui);
            });
            Divider::horizontal().show(ui);
            Row::new().fill_width().show(ui, |ui, _| {
                for (key, label, seconds) in [("10s", tl!("+10s"), 10.0), ("1m", tl!("+1m"), 60.0), ("5m", tl!("+5m"), 300.0), ("30m", tl!("+30m"), 1800.0)] {
                    if Button::new(label).automation_key(format!("timeline.length.add.{key}")).sizing(Sizing::FillWidth).show(ui).clicks > 0 {
                        extra += seconds;
                    }
                }
            });
            // Add at the right, the box filling the rest
            let row = vec2(ui.available_width(), 24.0);
            ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let clicked = Button::new(tl!("Add")).automation_key("timeline.length.add.custom").show(ui).clicks > 0;
                let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                if length_box(app, ui, field, &mut custom) || clicked {
                    extra += typed_seconds(&custom).unwrap_or(0.0);
                }
            });
            Divider::horizontal().show(ui);
            if Button::new(tl!("Reset Timeline Length")).automation_key("timeline.length.reset").sizing(Sizing::FillWidth).show(ui).clicks > 0 {
                reset_length = true;
                extra = 0.0;
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(open_id, open));
    ui.data_mut(|d| d.insert_temp(custom_id, custom));
    if reset_length {
        app.tl.lengths.reset(seq);
    } else if extra != was {
        app.tl.lengths.set_added(seq, extra);
    }
    if reset_length || extra != was {
        ui.ctx().request_repaint();
    }
}

/// Runs an engine command; a failure goes to the status line.
fn run(app: &mut FilmcraftApp, command: &str, params: serde_json::Value) {
    if let Err(e) = app.session.execute(command, params) {
        app.ui.status = e.to_string();
    }
}
