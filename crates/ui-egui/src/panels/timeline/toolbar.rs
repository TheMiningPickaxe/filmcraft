//! The Timeline's toolbar host slot: the Nest member before the framework's buttons, the
//! mapping of the framework buttons' responses to engine commands, the length button, the spread of
//! the buttons over the track headers, and the display settings and length popovers.

use craft::behavior::IconId;
use craft::timeline::ui::TimelineToolbar;
use craft::ui::buttons::{Button, IconButton, ToggleButton};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Divider, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::popover::Popover;
use craft::ui::primitives::{AppIcons, IconSpec};
use craft::ui::runtime::env::Env;
use craft::ui::text::NumberField;
use egui::{Response, Ui};
use serde_json::json;

use crate::FilmcraftApp;

mod menu;

/// The toolbar's buttons, the length button among them.
const BUTTONS: f32 = 6.0;

/// The least room between two toolbar buttons before the column turns compact.
const LEAST_GAP: f32 = 2.0;

/// The space between the toolbar's buttons as the theme has it.
fn theme_gap_id() -> egui::Id {
    egui::Id::unique("timeline.toolbar.themeGap")
}

/// Shows the Nest toggle, the toolbar's lead member, lit while sequences edit in as nests. The response
/// goes back through the lead slot to [`after`], which runs the command. `gap` is the space [`places`]
/// worked out for between the buttons: set here, it holds for every button after this one too.
pub(crate) fn nest(ui: &mut Ui, on: bool, gap: Option<f32>) -> Response {
    let theme = ui.spacing().item_spacing.x;
    if let Some(gap) = gap.filter(|gap| gap.is_finite()) {
        // the first buttons of a pass set it, so the spacing read here is the theme's own only before the first set
        if ui.data(|d| d.get_temp::<f32>(theme_gap_id())).is_none() {
            ui.data_mut(|d| d.insert_temp(theme_gap_id(), theme));
        }
        ui.spacing_mut().item_spacing.x = gap;
    } else {
        ui.data_mut(|d| d.insert_temp(theme_gap_id(), theme));
    }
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

/// Where the toolbar was drawn.
pub(crate) struct Place {
    /// The layer the Timeline painted on, and its first shape there.
    pub layer: egui::LayerId,
    pub from: usize,
    pub clip: egui::Rect,
    /// The left edge of the track headers and of the lanes beside them.
    pub left: f32,
    pub lanes_left: Option<f32>,
}

/// The framework draws five buttons, the display settings last. The length button takes that place, the
/// display settings button moves one place on, and the space between all six is worked out for the next
/// pass so they stand evenly over the track headers.
pub(crate) fn places(app: &mut FilmcraftApp, ui: &mut Ui, toolbar: &TimelineToolbar, seq: u64, place: &Place) {
    let Some(nest) = toolbar.lead.first().map(|r| r.rect) else { return };
    let (marker, hidden) = (toolbar.add_marker.rect, toolbar.settings.rect);
    let pitch = hidden.left() - marker.left();
    if pitch <= 0.0 || ui.is_sizing_pass() {
        return;
    }
    // take the framework's own display settings button out of what was painted
    let cover = hidden.expand(2.0);
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(place.layer);
        let under: Vec<usize> = list
            .all_entries()
            .enumerate()
            .skip(place.from)
            .filter(|(_, clipped)| cover.contains_rect(clipped.shape.visual_bounding_rect()))
            .map(|(at, _)| at)
            .collect();
        for at in under {
            list.reset_shape(egui::layers::ShapeIdx(at));
        }
    });
    let mut button = |rect: egui::Rect, key: &str, icon: &'static str, label: &str| {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(key));
        child.set_clip_rect(place.clip);
        let response = IconButton::new(IconSpec::svg(IconId::new(icon))).label(label.to_owned()).show(&mut child).response;
        app.auto.add_response(key, &response, label);
        if icon == BLANK_ICON {
            let env = Env::of(&child);
            let style = craft::ui::style::StyleCx::of_env(child.ctx(), &env);
            paint_plus(child.painter(), response.rect.center(), style.color(style.tokens.color.text.normal).egui());
        }
        response
    };
    // a plus of its own, heavier than the icon set's
    let length = button(hidden, "timeline.toggle.length", BLANK_ICON, tl!("Add or reset Timeline length."));
    let display = button(hidden.translate(egui::vec2(pitch, 0.0)), "timeline.toggle.settings", "wrench", tl!("Timeline Display Settings"));
    popups(app, ui, &length, &display, toolbar.settings.clicked(), seq);
    let buttons = [nest, toolbar.snap.response.rect, toolbar.linked_selection.response.rect, marker, length.rect, display.rect];
    box_buttons(ui, place, &buttons);

    let Some(lanes_left) = place.lanes_left else { return };
    let theme = ui.data(|d| d.get_temp::<f32>(theme_gap_id())).unwrap_or(ui.spacing().item_spacing.x);
    let pad = nest.left() - place.left;
    let gap = hidden.left() - marker.right();
    let span = hidden.right() + pitch - nest.left();
    let next = (gap + (lanes_left - pad - nest.left() - span) / (BUTTONS - 1.0)).max(theme.min(LEAST_GAP));
    if next.is_finite() && app.tl.toolbar_gap.is_none_or(|old| (old - next).abs() > 0.05) {
        app.tl.toolbar_gap = Some(next);
        ui.ctx().request_repaint();
    }
}

/// Gives the widget's buttons the boxes the narrowed column draws: the widget's own are larger and rounder.
fn box_buttons(ui: &Ui, place: &Place, buttons: &[egui::Rect]) {
    let near = |a: egui::Rect, b: egui::Rect| (a.min - b.min).length() < 3.0 && (a.max - b.max).length() < 3.0;
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(place.layer);
        let found: Vec<usize> = list
            .all_entries()
            .enumerate()
            .skip(place.from)
            .filter(|(_, clipped)| matches!(&clipped.shape, egui::Shape::Rect(shape) if buttons.iter().any(|button| near(shape.rect, *button))))
            .map(|(at, _)| at)
            .collect();
        for at in found {
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| {
                if let egui::Shape::Rect(shape) = &mut clipped.shape {
                    shape.rect = egui::Rect::from_center_size(shape.rect.center(), super::headers::BOX);
                    shape.corner_radius = super::headers::CORNER.into();
                }
            });
        }
    });
}

/// `seconds` as hours, minutes and seconds, without the parts that are zero.
fn added_time(seconds: f64) -> String {
    let whole = seconds.max(0.0).round() as u64;
    let parts = [(whole / 3600, "h"), (whole / 60 % 60, "m"), (whole % 60, "s")];
    let shown: Vec<String> = parts.iter().filter(|(n, _)| *n > 0).map(|(n, unit)| format!("{n}{unit}")).collect();
    if shown.is_empty() { "0s".to_owned() } else { shown.join(" ") }
}

/// The menu of the length button: back to the usual length, or farther by a set or a typed amount. It stays
/// open while amounts are added and closes on a click outside.
fn length_menu(app: &mut FilmcraftApp, ui: &mut Ui, opener: &Response, toggle: bool, seq: u64) {
    let open_id = egui::Id::unique("timeline.length.open");
    let custom_id = egui::Id::unique("timeline.length.custom");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    if toggle {
        open = !open;
    }
    let mut custom = ui.data(|d| d.get_temp::<f64>(custom_id)).or(Some(60.0));
    let was = app.session.state.timeline_ui.extra_lengths.get(&seq).copied().unwrap_or(0.0);
    let mut extra = was;
    let _ = Popover::new(tl!("Timeline Length"), Bind::bound(&mut open)).opened_by(opener).show(ui, |ui, _| {
        Stack::new().show(ui, |ui, _| {
            let reset = Button::new(tl!("Reset Timeline Length")).automation_key("timeline.length.reset").show(ui);
            if reset.clicks > 0 {
                extra = 0.0;
            }
            Text::new(tlf!("Added time: {time}", time = added_time(extra))).show(ui);
            Divider::horizontal().show(ui);
            Row::new().show(ui, |ui, _| {
                for (key, label, seconds) in [("10s", tl!("+10s"), 10.0), ("1m", tl!("+1m"), 60.0), ("5m", tl!("+5m"), 300.0), ("30m", tl!("+30m"), 1800.0)] {
                    if Button::new(label).automation_key(format!("timeline.length.add.{key}")).show(ui).clicks > 0 {
                        extra += seconds;
                    }
                }
            });
            Row::new().show(ui, |ui, _| {
                NumberField::new(tl!("Custom seconds"), Bind::bound(&mut custom))
                    .range(1.0..=filmcraft_project::TimelineUiSettings::MAX_EXTRA_LENGTH)
                    .step(1.0)
                    .unit("s")
                    .automation_key("timeline.length.custom")
                    .show(ui);
                if Button::new(tl!("Add")).automation_key("timeline.length.add.custom").show(ui).clicks > 0 {
                    extra += custom.unwrap_or(0.0).max(0.0);
                }
            });
        });
    });
    ui.data_mut(|d| d.insert_temp(open_id, open));
    if let Some(custom) = custom {
        ui.data_mut(|d| d.insert_temp(custom_id, custom));
    }
    let extra = extra.min(filmcraft_project::TimelineUiSettings::MAX_EXTRA_LENGTH);
    if extra != was {
        let lengths = &mut app.session.state.timeline_ui.extra_lengths;
        if extra > 0.0 {
            lengths.insert(seq, extra);
        } else {
            lengths.remove(&seq);
        }
        app.session.project_view_changed();
        ui.ctx().request_repaint();
    }
}

/// Runs an engine command; a failure goes to the status line.
fn run(app: &mut FilmcraftApp, command: &str, params: serde_json::Value) {
    if let Err(e) = app.session.execute(command, params) {
        app.ui.status = e.to_string();
    }
}
