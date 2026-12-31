//! The Customize window of the track headers: the three looks, a picture of the column whose buttons can be picked and
//! moved, the switches for the captions and Mix tracks, and the button editor.

use craft::keymap::{Chord, Key, Mods};
use craft::timeline::TrackKind;
use egui::{Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::layout::{self, Look, Part, shows};
use super::{
    BOX, CORNER, Column, FULL, LEAST, ORANGE, Row, SPLIT_W, caption_color, draw, icon, tile, tile_colors, tool_mark, tool_order, tool_order_name,
    toolbar_height, tracks,
};
use crate::FilmcraftApp;
use crate::panels::timeline::scrollbars::Tokens;

/// The window's width inside its margins.
const WINDOW_W: f32 = FULL + 36.0;
/// The heights of the window's picture: its tracks, the captions track, the line between video and audio and the Mix
/// row.
const SAMPLE_TRACK: f32 = 70.0;
const SAMPLE_CAPTIONS: f32 = 26.0;
const SAMPLE_SPLIT: f32 = 4.0;
const SAMPLE_MIX: f32 = 29.0;
/// The places for buttons the Compact choice leaves beside the track button.
pub(super) const COMPACT_PLACES: usize = 3;
/// The column width the Ultra Compact choice takes.
const ULTRA: f32 = LEAST;

/// The width the Compact choice sets: [`COMPACT_PLACES`] places, or as many as its switches need.
fn compact_width(app: &FilmcraftApp) -> f32 {
    layout::compact_reach(COMPACT_PLACES).min(layout::classic_least(app) - 1.0).max(layout::compact_least(app))
}

/// Something that can be dragged to another place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Item {
    Button(Part),
    Tool(u8),
}

/// A drag in the window: what is carried, and whether it came out of the button editor.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drag {
    item: Item,
    editor: bool,
}

/// A change made in the window, as what it was before.
#[derive(Debug)]
pub(super) enum Change {
    Shown(Part, bool),
    Order(String, Option<Vec<String>>),
}

/// A place something can be dropped beside: what stands there, and whether the places run down instead of across.
struct Slot {
    item: Item,
    rect: Rect,
    down: bool,
}

/// What the picture leaves for the drag: its border, the places of its toolbar and drop-down, and each track's row
/// with where its buttons are.
struct Picture {
    frame: Rect,
    /// Where the drop-down's list is, while one is open.
    list: Option<Rect>,
    slots: Vec<Slot>,
    rows: Vec<(TrackKind, Rect, layout::Header)>,
}

/// Where a drag would leave the button: the arrangement of one kind of track, and the button's place in it.
struct Place {
    name: String,
    keys: Vec<String>,
    at: Option<Rect>,
}

/// The blue of the toolbar's buttons, which can be moved but not taken off.
fn blue_box(app: &FilmcraftApp, painter: &Painter, rect: Rect) {
    let accent = Tokens::for_dark(app.ui.dark).accent;
    painter.rect_filled(rect, 3.0, accent.gamma_multiply(0.18));
    painter.rect_stroke(rect, 3.0, Stroke::new(1.0, accent.gamma_multiply(0.8)), StrokeKind::Inside);
}

/// Takes `part` off the headers or puts it back, as a choice the window's undo takes back.
fn set_shown(app: &mut FilmcraftApp, part: Part, shown: bool) {
    if layout::apply_shown(app, part, shown) {
        app.tl.headers.undo.push(Change::Shown(part, !shown));
    }
}

/// Keeps `keys` as the order named `name`, as a choice the window's undo takes back.
fn set_order(app: &mut FilmcraftApp, name: String, keys: Vec<String>) {
    let before = layout::store_order(app, &name, Some(keys));
    app.tl.headers.undo.push(Change::Order(name, before));
}

/// The window's name across its whole width, with the close button in its corner; `false` once that is clicked.
fn title_bar(app: &mut FilmcraftApp, ui: &mut Ui) -> bool {
    let t = Tokens::for_dark(app.ui.dark);
    let (row, _) = ui.allocate_exact_size(vec2(WINDOW_W, 22.0), Sense::hover());
    ui.painter().text(row.center(), Align2::CENTER_CENTER, tl!("Track Header Settings"), Tokens::ui(14.5), t.text);
    let close = Rect::from_center_size(pos2(row.right() - 9.0, row.center().y), Vec2::splat(18.0));
    let response = ui.interact(close, egui::Id::unique("timeline-customize-close"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Close")));
    app.auto.add_response("timeline.customizeHeaders.close", &response, tl!("Close"));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(close, CORNER, Color32::from_white_alpha(22));
    }
    let (c, r) = (close.center(), 4.0);
    ui.painter().line_segment([c + vec2(-r, -r), c + vec2(r, r)], Stroke::new(1.3, t.text));
    ui.painter().line_segment([c + vec2(-r, r), c + vec2(r, -r)], Stroke::new(1.3, t.text));
    !response.on_hover_text(tl!("Close")).clicked()
}

/// The window's keys: Delete and Backspace take the picked button off, so they are not the Timeline's meanwhile, and
/// Undo takes back the window's last change.
fn window_keys(app: &mut FilmcraftApp, ctx: &egui::Context, id: egui::Id) {
    if let Some(part) = app.tl.headers.selected {
        for key in [Key::Delete, Key::Backspace] {
            let chord = Chord::new(Mods::NONE, key);
            if craft::ui::runtime::keys::take_claimed(ctx, id, chord) {
                set_shown(app, part, false);
                ctx.request_repaint();
            }
            craft::ui::runtime::keys::capture(ctx, id, chord);
        }
    }
    if !app.tl.headers.undo.is_empty() {
        let chord = Chord::new(Mods::CMD, Key::Z);
        if craft::ui::runtime::keys::take_claimed(ctx, id, chord)
            && let Some(change) = app.tl.headers.undo.pop()
        {
            match change {
                Change::Shown(part, shown) => {
                    layout::apply_shown(app, part, shown);
                }
                Change::Order(name, keys) => {
                    layout::store_order(app, &name, keys);
                }
            }
            ctx.request_repaint();
        }
        craft::ui::runtime::keys::capture(ctx, id, chord);
    }
}

/// The Customize window: the three looks, a picture of the column, the captions and Mix switches and the button editor.
pub(in crate::panels::timeline) fn window(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !app.tl.headers.customize {
        app.tl.headers.selected = None;
        app.tl.headers.drag = None;
        app.tl.headers.clone_menu = None;
        app.tl.headers.undo.clear();
        return;
    }
    let id = egui::Id::unique("timeline-customize-headers");
    window_keys(app, ctx, id);
    // Escape closes the picture's drop-down first, then the window
    let mut open = !crate::framework::take_window_cancel(ctx) || app.tl.headers.clone_menu.take().is_some();
    let width = super::set_width(app);
    let shown = egui::Window::new(tl!("Track Header Settings"))
        .id(id)
        .title_bar(false)
        .collapsible(false)
        .auto_sized()
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.set_width(WINDOW_W);
            open &= title_bar(app, ui);
            let now = layout::look(app);
            if super::gone(app) {
                // no column to show a picture of, or to drag a button onto
                (app.tl.headers.clone_menu, app.tl.headers.drag) = (None, None);
                unhide_row(app, ui);
                track_switches(app, ui);
                button_editor(app, ui, false);
                return None;
            }
            if let Some(chosen) = looks(app, ui, now) {
                app.ui.timeline.header_w = match chosen {
                    Look::Classic => FULL,
                    Look::Compact => compact_width(app),
                    Look::Ultra => ULTRA,
                };
                app.tl.headers.clone_menu = None;
                ui.ctx().request_repaint();
            }
            let picture = picture(app, ui, width);
            track_switches(app, ui);
            button_editor(app, ui, true);
            drag(app, ui.ctx(), &picture, layout::look(app));
            picture.list
        });
    // a press anywhere else gives Delete back to the Timeline and closes the picture's drop-down
    if let Some((window, list)) = shown.and_then(|window| Some((window.response.rect, window.inner?)))
        && app.tl.headers.drag.is_none()
        && ctx.input(|i| {
            i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| !window.contains(p) && !list.is_some_and(|list| list.contains(p)))
        })
    {
        app.tl.headers.selected = None;
        app.tl.headers.clone_menu = None;
    }
    app.tl.headers.customize = open;
}

/// Picks `item` up when `response` starts a drag, and shows that it can be.
fn take_up(app: &mut FilmcraftApp, ui: &Ui, response: &Response, item: Item) {
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    if response.drag_started_by(egui::PointerButton::Primary) {
        app.tl.headers.drag = Some(Drag { item, editor: false });
        if let Item::Button(part) = item {
            app.tl.headers.selected = Some(part);
        }
    }
}

/// The column over one video and one audio track, whatever the sequence holds.
fn picture(app: &mut FilmcraftApp, ui: &mut Ui, width: f32) -> Picture {
    let head = toolbar_height(width) + 8.0;
    let captions = shows(app, Part::CaptionsTrack).then_some(SAMPLE_CAPTIONS);
    let mix = shows(app, Part::MixTrack).then_some(SAMPLE_MIX);
    let height = head + captions.unwrap_or(0.0) + 2.0 * SAMPLE_TRACK + SAMPLE_SPLIT + mix.unwrap_or(0.0);
    let (space, _) = ui.allocate_exact_size(vec2(WINDOW_W, height + 10.0), Sense::hover());
    let frame = Rect::from_center_size(space.center(), vec2(width, height));
    let mut rows = Vec::new();
    let mut y = frame.min.y + head;
    let tracks =
        [captions.map(|h| (TrackKind::Caption, h, 0.0)), Some((TrackKind::Video, SAMPLE_TRACK, SAMPLE_SPLIT)), Some((TrackKind::Audio, SAMPLE_TRACK, 0.0))];
    for (kind, high, under) in tracks.into_iter().flatten() {
        rows.push(Row { track: 0, kind, top: y, bottom: y + high, shown: (y, y + high) });
        y += high + under;
    }
    let look = layout::look(app);
    let column = Column {
        left: frame.min.x,
        width,
        top: frame.min.y,
        rows_top: frame.min.y + head,
        bottom: frame.max.y,
        look,
        rows,
        mix: mix.map(|high| Rect::from_min_size(pos2(frame.min.x, y), vec2(width, high))),
        live: false,
    };
    let saved = ui.clip_rect();
    ui.set_clip_rect(saved.intersect(frame));
    let drawn = draw(app, ui, &column);
    dividers(ui, &column);
    let mut slots = Vec::new();
    for (which, rect) in drawn.tools {
        let item = Item::Tool(which);
        let response = ui.interact(rect, egui::Id::unique(("timeline-customize-tool", which)), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Toolbar button")));
        app.auto.add(
            &format!("timeline.customizeHeaders.tool.{}", super::TOOLS.get(usize::from(which)).copied().unwrap_or_default()),
            rect,
            tl!("Toolbar button"),
        );
        take_up(app, ui, &response, item);
        blue_box(app, ui.painter(), rect);
        slots.push(Slot { item, rect, down: false });
    }
    for (at, (part, rect)) in drawn.spots.into_iter().enumerate() {
        let rect = rect.intersect(frame);
        if rect.width() < 4.0 || rect.height() < 4.0 {
            continue;
        }
        let response = ui.interact(rect, egui::Id::unique(("timeline-customize-spot", at)), Sense::click_and_drag());
        let picked = app.tl.headers.selected == Some(part);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, part.label()));
        app.auto.add(&format!("timeline.customizeHeaders.spot.{}.{at}", part.key()), rect, part.label());
        if response.clicked() {
            app.tl.headers.selected = Some(part);
            ui.ctx().request_repaint();
        }
        // the halves of a narrowed column's track button stay where they are
        let half = look != Look::Classic && matches!(part, Part::SourcePatch | Part::Target);
        let kind = drawn.headers.iter().find(|(_, row, _)| row.contains(rect.center())).map(|(kind, ..)| *kind);
        if kind.is_some_and(|kind| layout::placeable(look, part, kind)) {
            take_up(app, ui, &response, Item::Button(part));
        }
        let picked = app.tl.headers.selected == Some(part);
        let open = match part {
            Part::SourcePatch if half && rect.width() < SPLIT_W - 1.0 => Some(true),
            Part::Target if half && rect.width() < SPLIT_W - 1.0 => Some(false),
            _ => None,
        };
        orange_box(ui.painter(), rect, picked, open);
    }
    // the drop-down buttons stay where they are, as the toolbar's do
    for rect in &drawn.chevrons {
        blue_box(app, ui.painter(), *rect);
    }
    ui.set_clip_rect(saved);
    app.auto.add("timeline.customizeHeaders.picture", frame, tl!("Track headers"));
    let mut list = None;
    if let Some(kind) = app.tl.headers.clone_menu {
        match drawn.clone_menu {
            // beside the window, so it covers none of the buttons to drag onto it
            Some(button) => list = Some(picture_menu(app, ui, kind, pos2(space.right() + 14.0, button.top()), &mut slots)),
            // the look or the buttons changed under it
            None => app.tl.headers.clone_menu = None,
        }
    }
    Picture { frame, list, slots, rows: drawn.headers }
}

/// The drop-down of the picture's sample track: a row is picked for Delete with a click and moved by dragging it.
fn picture_menu(app: &mut FilmcraftApp, ui: &mut Ui, kind: TrackKind, at: Pos2, slots: &mut Vec<Slot>) -> Rect {
    let (list, rows) = tracks::picture_menu(app, ui, kind, at);
    for (part, response) in rows {
        if response.clicked() {
            app.tl.headers.selected = Some(part);
            ui.ctx().request_repaint();
        }
        take_up(app, ui, &response, Item::Button(part));
        slots.push(Slot { item: Item::Button(part), rect: response.rect, down: true });
    }
    list
}

/// The lines between the picture's tracks, as the Timeline draws them.
fn dividers(ui: &Ui, c: &Column) {
    let line = |y: f32, high: f32| {
        ui.painter().rect_filled(Rect::from_min_size(pos2(c.left, y), vec2(c.width, high)), 0.0, crate::panels::timeline::sliders::DIVIDER_FILL);
    };
    for row in &c.rows {
        line(row.top - 1.33 / 2.0, 1.33);
        if row.kind == TrackKind::Video {
            line(row.bottom, SAMPLE_SPLIT);
        } else {
            line(row.bottom - 1.33 / 2.0, 1.33);
        }
    }
}

/// The box round a button that can be customized, stronger while it is picked. `open` leaves out the side a half of a
/// split button shares with the other half, where the line would cut through their label: `Some(true)` the right side,
/// `Some(false)` the left.
pub(super) fn orange_box(painter: &Painter, rect: Rect, picked: bool, open: Option<bool>) {
    painter.rect_filled(rect, 3.0, ORANGE.gamma_multiply(if picked { 0.38 } else { 0.14 }));
    let stroke = Stroke::new(if picked { 2.0 } else { 1.0 }, ORANGE.gamma_multiply(if picked { 1.0 } else { 0.55 }));
    let Some(right) = open else {
        painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
        return;
    };
    let edge = rect.shrink(stroke.width / 2.0);
    let (outer, inner) = if right { (edge.left(), rect.right()) } else { (edge.right(), rect.left()) };
    let points = vec![pos2(inner, edge.top()), pos2(outer, edge.top()), pos2(outer, edge.bottom()), pos2(inner, edge.bottom())];
    painter.add(egui::Shape::line(points, stroke));
}

/// The height of the window's choices.
const CHOICE_H: f32 = 24.0;

/// One of the window's square choices in `cell`, filled while it is `on`.
fn choice(app: &FilmcraftApp, ui: &Ui, cell: Rect, label: &str, on: bool, hovered: bool) {
    let t = Tokens::for_dark(app.ui.dark);
    let fill = if on { t.accent } else { t.switch_border.gamma_multiply(if hovered { 0.45 } else { 0.18 }) };
    ui.painter().rect_filled(cell, 0.0, fill);
    let color = if on {
        Color32::WHITE
    } else if hovered {
        t.text
    } else {
        t.text_dim
    };
    ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, Tokens::ui(11.5), color);
}

/// The 1px line round the window's choices and between them, which tells one from the next.
const CHOICE_LINE: Stroke = Stroke { width: 1.0, color: Color32::BLACK };

/// The three looks' widths: together as wide as the rows under them.
const LOOK_W: [f32; 3] = [70.0, 70.0, WINDOW_W - 140.0];

/// In place of the looks and the picture while the column is off the panel: one button their size that brings it back.
fn unhide_row(app: &mut FilmcraftApp, ui: &mut Ui) {
    let (row, _) = ui.allocate_exact_size(vec2(WINDOW_W, 32.0), Sense::hover());
    let cell = Rect::from_min_size(pos2(row.left(), row.center().y - CHOICE_H / 2.0), vec2(LOOK_W.iter().sum(), CHOICE_H));
    let label = tl!("Unhide Track Headings");
    let response = ui.interact(cell, egui::Id::unique("timeline-customize-unhide"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    app.auto.add_response("timeline.customizeHeaders.unhide", &response, label);
    choice(app, ui, cell, "", false, response.hovered() || response.has_focus());
    // the blue of the sliders' Unhide Slider rows
    ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, Tokens::ui(11.5), Tokens::for_dark(app.ui.dark).accent);
    ui.painter().rect_stroke(cell, 0.0, CHOICE_LINE, StrokeKind::Inside);
    if response.clicked() {
        super::unhide(app);
        ui.ctx().request_repaint();
    }
}

/// The three looks, one of them the column's: the one clicked, if it is another.
fn looks(app: &mut FilmcraftApp, ui: &mut Ui, now: Look) -> Option<Look> {
    let [classic, compact, ultra] = LOOK_W;
    let options = [(tl!("Classic"), Look::Classic, classic), (tl!("Compact"), Look::Compact, compact), (tl!("Ultra Compact"), Look::Ultra, ultra)];
    let (row, _) = ui.allocate_exact_size(vec2(WINDOW_W, 32.0), Sense::hover());
    let mut x = row.left();
    let mut chosen = None;
    for (label, look, wide) in options {
        let cell = Rect::from_min_size(pos2(x, row.center().y - CHOICE_H / 2.0), vec2(wide, CHOICE_H));
        x += wide;
        let response = ui.interact(cell, egui::Id::unique(("timeline-customize-look", look.key())), Sense::click());
        let on = now == look;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
        app.auto.add_response(&format!("timeline.customizeHeaders.{}", look.key()), &response, label);
        choice(app, ui, cell, label, on, response.hovered() || response.has_focus());
        if response.clicked() && !on {
            chosen = Some(look);
        }
    }
    // round the three together, and one line between each two
    let around = Rect::from_min_max(pos2(row.left(), row.center().y - CHOICE_H / 2.0), pos2(x, row.center().y + CHOICE_H / 2.0));
    ui.painter().rect_stroke(around, 0.0, CHOICE_LINE, StrokeKind::Inside);
    let mut between = around.left();
    for (_, _, wide) in options.iter().take(options.len() - 1) {
        between += wide;
        ui.painter().vline(between, around.y_range(), CHOICE_LINE);
    }
    chosen
}

/// The switches under the picture for the two tracks that are not buttons of a header, each filled while its track is
/// shown.
fn track_switches(app: &mut FilmcraftApp, ui: &mut Ui) {
    const GAP: f32 = 6.0;
    let each = (WINDOW_W - GAP) / 2.0;
    let options = [(Part::CaptionsTrack, tl!("Captions Track")), (Part::MixTrack, tl!("Mix Track"))];
    let (row, _) = ui.allocate_exact_size(vec2(WINDOW_W, 34.0), Sense::hover());
    for (at, (part, label)) in options.into_iter().enumerate() {
        let cell = Rect::from_min_size(pos2(row.left() + at as f32 * (each + GAP), row.center().y - CHOICE_H / 2.0), vec2(each, CHOICE_H));
        let on = shows(app, part);
        let response = ui.interact(cell, egui::Id::unique(("timeline-customize-track", part.key())), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
        app.auto.add_response(&format!("timeline.customizeHeaders.tracks.{}", part.key()), &response, label);
        choice(app, ui, cell, label, on, response.hovered() || response.has_focus());
        ui.painter().rect_stroke(cell, 0.0, CHOICE_LINE, StrokeKind::Inside);
        if response.on_hover_text(part.explanation()).clicked() {
            set_shown(app, part, !on);
        }
    }
}

/// Three discs of red, green and blue light about `at`, mixing where they cross: white in the middle.
fn paint_lights(painter: &Painter, at: Pos2) {
    const RADIUS: f32 = 6.0;
    const STEPS: usize = 96;
    let discs = [vec2(0.0, -3.5), vec2(-3.3, 2.3), vec2(3.3, 2.3)].map(|off| at + off);
    // the part lying in every disc of `inside` (a bit each): the points of their rims within the others, in order around
    let region = |inside: u8, color: Color32| {
        let of = |n: usize| inside & (1 << n) != 0;
        let mut rim = Vec::new();
        for (n, centre) in discs.iter().enumerate().filter(|(n, _)| of(*n)) {
            for step in 0..STEPS {
                let point = *centre + RADIUS * Vec2::angled(step as f32 / STEPS as f32 * std::f32::consts::TAU);
                if discs.iter().enumerate().all(|(m, other)| m == n || !of(m) || point.distance(*other) <= RADIUS) {
                    rim.push(point);
                }
            }
        }
        let middle = (rim.iter().fold(Vec2::ZERO, |sum, point| sum + point.to_vec2()) / rim.len().max(1) as f32).to_pos2();
        rim.sort_by(|a, b| (*a - middle).angle().total_cmp(&(*b - middle).angle()));
        painter.add(egui::Shape::convex_polygon(rim, color, Stroke::NONE));
    };
    // one disc each, then each pair's mix over them, then all three
    let colors =
        [(1, (235, 64, 52)), (2, (46, 190, 80)), (4, (50, 105, 245)), (3, (250, 214, 30)), (5, (220, 70, 215)), (6, (50, 200, 230)), (7, (255, 255, 255))];
    for (inside, (r, g, b)) in colors {
        region(inside, Color32::from_rgb(r, g, b));
    }
}

/// The mark of `part` on a tile of the button editor, centred on `at`.
fn part_mark(app: &FilmcraftApp, ui: &Ui, painter: &Painter, part: Part, at: Pos2) {
    let t = Tokens::for_dark(app.ui.dark);
    let square = Rect::from_center_size(at, vec2(18.0, 18.0));
    let letters = Rect::from_center_size(at, vec2(20.0, 17.0));
    let text = |text: &str, size: f32| {
        painter.text(at, Align2::CENTER_CENTER, text, FontId::proportional(size), t.text);
    };
    match part {
        Part::SourcePatch => {
            painter.rect_filled(letters, CORNER, t.separator);
            painter.with_clip_rect(letters.with_max_x(at.x).intersect(painter.clip_rect())).rect_filled(letters, CORNER, t.accent);
            text("V1", 10.0);
        }
        Part::Target => {
            // the source patch's mirror: lit on the right half
            painter.rect_filled(letters, CORNER, t.separator);
            painter.with_clip_rect(letters.with_min_x(at.x).intersect(painter.clip_rect())).rect_filled(letters, CORNER, t.accent);
            text("V1", 10.0);
        }
        Part::Lock => icon(ui, painter, square, "track_lock_open", true),
        Part::SyncLock => tracks::paint_sync(painter, square, t.text),
        Part::Output => icon(ui, painter, square, "eye", true),
        Part::Mute => tile(painter, letters, "M", tile_colors(ui, None)),
        Part::Solo => tile(painter, letters, "S", tile_colors(ui, None)),
        Part::Voiceover => icon(ui, painter, square, "track_mic", true),
        Part::Record => tile(painter, Rect::from_center_size(at, BOX), "R", tile_colors(ui, None)),
        Part::Volume => tracks::paint_bars(painter, square, t.text),
        Part::Keyframes => keyframe_marks(painter, at, t.text),
        Part::Meter => tracks::paint_meter(painter, Rect::from_center_size(at, vec2(32.0, 14.0)), tracks::SAMPLE_LEVELS),
        Part::Name => text("Aa", 13.0),
        Part::ColorStrip => paint_lights(painter, at),
        Part::MixLabel => text(tl!("Mix:"), 11.0),
        Part::MixTrack => text("dB", 12.0),
        Part::CaptionsTrack => tile(painter, letters, "C1", (caption_color(ui), Color32::WHITE)),
    }
}

/// The previous keyframe, keyframe and next keyframe marks.
fn keyframe_marks(painter: &Painter, center: Pos2, color: Color32) {
    let triangle = |tip: Pos2, back: f32| vec![tip, tip + vec2(back, -5.0), tip + vec2(back, 5.0)];
    painter.add(egui::Shape::convex_polygon(triangle(center + vec2(-16.0, 0.0), 6.0), color, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(triangle(center + vec2(16.0, 0.0), -6.0), color, Stroke::NONE));
    let diamond = vec![center + vec2(0.0, -5.0), center + vec2(5.0, 0.0), center + vec2(0.0, 5.0), center + vec2(-5.0, 0.0)];
    painter.add(egui::Shape::closed_line(diamond, Stroke::new(1.3, color)));
}

/// Every button the headers can carry, five to a row: a click picks one for Delete, a double click takes it off or puts
/// it back, and a drag onto the picture, while there is one (`pictured`), puts it back where it is dropped.
fn button_editor(app: &mut FilmcraftApp, ui: &mut Ui, pictured: bool) {
    const TILE: f32 = 42.0;
    const GAP: f32 = 5.0;
    let t = Tokens::for_dark(app.ui.dark);
    let rows = Part::EDITOR.len().div_ceil(5);
    let height = 24.0 + rows as f32 * (TILE + GAP) + if pictured { 45.0 } else { 32.0 };
    let (card, _) = ui.allocate_exact_size(vec2(WINDOW_W, height), Sense::hover());
    ui.painter().rect_filled(card, 8.0, t.switch_border.gamma_multiply(0.18));
    ui.painter().text(pos2(card.center().x, card.top() + 13.0), Align2::CENTER_CENTER, tl!("Header Widgets"), Tokens::ui(11.5), t.text);
    let left = card.center().x - (5.0 * TILE + 4.0 * GAP) / 2.0;
    for (at, part) in Part::EDITOR.into_iter().enumerate() {
        let rect = Rect::from_min_size(pos2(left + (at % 5) as f32 * (TILE + GAP), card.top() + 24.0 + (at / 5) as f32 * (TILE + GAP)), vec2(TILE, TILE));
        // the Ultra Compact drop-down has no use for some of them, and the Mix label none without its track
        let not_in_look = part.not_in_ultra() && layout::look(app) == Look::Ultra;
        let without_mix = part == Part::MixLabel && !shows(app, Part::MixTrack);
        let unused = not_in_look || without_mix;
        let sense = if unused {
            Sense::hover()
        } else if pictured {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let response = ui.interact(rect, egui::Id::unique(("timeline-customize-button", part.key())), sense);
        let on_header = shows(app, part);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !unused, on_header, part.label()));
        app.auto.add_response(&format!("timeline.customizeHeaders.buttons.{}", part.key()), &response, part.label());
        if response.clicked() {
            app.tl.headers.selected = Some(part);
        }
        if response.double_clicked() {
            set_shown(app, part, !on_header);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            app.tl.headers.drag = Some(Drag { item: Item::Button(part), editor: true });
            app.tl.headers.selected = Some(part);
        }
        if app.tl.headers.selected == Some(part) && !unused {
            orange_box(ui.painter(), rect, true, None);
        } else {
            let edge = if !unused && (response.hovered() || response.has_focus()) { t.text_faint } else { t.separator };
            ui.painter().rect_stroke(rect, CORNER, Stroke::new(1.0, edge), StrokeKind::Inside);
        }
        let mut painter = ui.painter().clone();
        if unused {
            painter.rect_filled(rect, CORNER, t.switch_border.gamma_multiply(0.35));
            painter.multiply_opacity(0.18);
        } else if !on_header {
            painter.multiply_opacity(0.35);
        }
        part_mark(app, ui, &painter, part, pos2(rect.center().x, rect.top() + 15.0));
        painter.text(pos2(rect.center().x, rect.bottom() - 9.0), Align2::CENTER_CENTER, part.short(), Tokens::ui(9.0), t.text);
        let mut tip = format!("{}\n{}", part.label(), part.explanation());
        if unused {
            tip.push('\n');
            tip.push_str(if not_in_look { tl!("Not part of Ultra Compact.") } else { tl!("The Mix track is hidden.") });
        } else if !on_header {
            tip.push('\n');
            tip.push_str(tl!("Double-click to add it."));
        }
        response.on_hover_text(tip);
    }
    let hints = [
        Some(tl!("Click a button, then press Delete to remove it.")),
        Some(tl!("Double-click one to add or remove it.")),
        pictured.then(|| tl!("Drag a button in the picture to move it.")),
    ];
    let hints: Vec<_> = hints.into_iter().flatten().collect();
    for (up, hint) in hints.iter().rev().enumerate().map(|(at, hint)| (9.0 + 13.0 * at as f32, *hint)) {
        ui.painter().text(pos2(card.center().x, card.bottom() - up), Align2::CENTER_CENTER, hint, Tokens::ui(10.0), t.text_dim);
    }
}

/// The place nearest `at` that `item` can be dropped beside, and whether it goes after what stands there.
fn nearest(slots: &[Slot], list: Option<Rect>, item: Item, at: Pos2) -> Option<(&Slot, bool)> {
    // the drop-down under the pointer wins over anything behind it
    let rows = slots.iter().filter(|slot| slot.down && list.is_some_and(|list| list.contains(at)));
    let row = rows.min_by(|a, b| (at.y - a.rect.center().y).abs().total_cmp(&(at.y - b.rect.center().y).abs()));
    let off = |slot: &Slot| (at.x - slot.rect.center().x).abs() + 3.0 * (at.y - slot.rect.center().y).abs();
    let slot = row.or_else(|| {
        slots.iter().filter(|slot| !slot.down && matches!(slot.item, Item::Tool(_)) == matches!(item, Item::Tool(_))).min_by(|a, b| off(a).total_cmp(&off(b)))
    })?;
    let after = if slot.down { at.y > slot.rect.center().y } else { at.x > slot.rect.center().x };
    Some((slot, after))
}

/// Moves `item` beside what stands in the place it was dropped on, in the order of the look shown.
fn move_beside(app: &mut FilmcraftApp, look: Look, item: Item, target: Item, after: bool) {
    match (item, target) {
        (Item::Button(part), Item::Button(target)) => {
            let order = layout::menu_order(app);
            let moved = layout::moved(&order, part, target, after);
            if moved != order {
                set_order(app, look.key().to_owned(), moved.iter().map(|part| part.key().to_owned()).collect());
            }
        }
        (Item::Tool(which), Item::Tool(target)) => {
            let order = tool_order(app, look);
            let moved = layout::moved(&order, which, target, after);
            if moved != order {
                let keys = moved.iter().filter_map(|which| super::TOOLS.get(usize::from(*which))).map(|name| (*name).to_owned()).collect();
                set_order(app, tool_order_name(look), keys);
            }
        }
        _ => {}
    }
}

/// Where `part`, let go at `pointer`, goes in the header of the picture's track under it; `None` away from the tracks,
/// on a track that has no such button, or with no room for it there.
fn place(app: &FilmcraftApp, ctx: &egui::Context, picture: &Picture, look: Look, part: Part, pointer: Pos2) -> Option<Place> {
    let (kind, row, header) = picture.rows.iter().find(|(_, row, _)| row.contains(pointer))?;
    if !layout::placeable(look, part, *kind) {
        return None;
    }
    let across = (picture.frame.left(), picture.frame.width());
    let name = tracks::name_width(ctx, tracks::sample(app, *kind).name());
    let grid = layout::grid(app, look, *kind, across.1, name);
    let moved = layout::dropped(app, (look, *kind), &grid, (part, name), header, pointer)?;
    let after = layout::lay(app, look, *kind, across, (row.top(), row.bottom()), &moved);
    let at = after.cells.iter().find(|(p, _)| *p == part).map(|(_, rect)| *rect);
    let same = moved.len() == grid.len() && moved.iter().all(|slot| grid.contains(slot));
    Some(Place { name: layout::grid_name(look, *kind), keys: layout::kept_keys(app, look, *kind, &moved), at: at.filter(|_| !same) })
}

/// What is being dragged follows the pointer, with a mark where it would go; let go there, it moves.
fn drag(app: &mut FilmcraftApp, ctx: &egui::Context, picture: &Picture, look: Look) {
    let Some(Drag { item, editor }) = app.tl.headers.drag else { return };
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let over = pointer.is_some_and(|p| picture.frame.expand(8.0).contains(p) || picture.list.is_some_and(|list| list.contains(p)));
    let target = pointer.filter(|_| over).and_then(|p| nearest(&picture.slots, picture.list, item, p));
    // over a track's header, unless a row of the drop-down lies on it
    let placed = match (item, pointer) {
        (Item::Button(part), Some(pointer)) if !picture.list.is_some_and(|list| list.contains(pointer)) => place(app, ctx, picture, look, part, pointer),
        _ => None,
    };
    if ctx.input(|i| i.pointer.primary_down()) {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("timeline-customize-insert")));
        let t = Tokens::for_dark(app.ui.dark);
        let color = if matches!(item, Item::Tool(_)) { t.accent } else { ORANGE };
        if let Some((slot, after)) = target
            && slot.item != item
        {
            let (r, stroke) = (slot.rect, Stroke::new(2.0, color));
            let line = if slot.down {
                let y = if after { r.bottom() } else { r.top() };
                [pos2(r.left(), y), pos2(r.right(), y)]
            } else {
                let x = if after { r.right() + 1.0 } else { r.left() - 1.0 };
                [pos2(x, r.top()), pos2(x, r.bottom())]
            };
            painter.line_segment(line, stroke);
        }
        if let Some(at) = placed.as_ref().and_then(|place| place.at) {
            painter.rect_stroke(at, 3.0, Stroke::new(2.0, color), StrokeKind::Outside);
        }
        if let Some(pointer) = pointer {
            let ghost = egui::Area::new(egui::Id::unique("timeline-customize-ghost")).order(egui::Order::Tooltip).interactable(false);
            ghost.fixed_pos(pointer - vec2(14.0, 14.0)).show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                ui.painter().rect_filled(rect, CORNER, t.panel_bg);
                match item {
                    Item::Button(part) => {
                        orange_box(ui.painter(), rect, true, None);
                        part_mark(app, ui, ui.painter(), part, rect.center());
                    }
                    Item::Tool(which) => {
                        blue_box(app, ui.painter(), rect);
                        tool_mark(app, ui, ui.painter(), which, rect.center(), true);
                    }
                }
            });
        }
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        ctx.request_repaint();
        return;
    }
    if editor
        && over
        && let Item::Button(part) = item
    {
        set_shown(app, part, true);
    }
    if let Some((slot, after)) = target {
        move_beside(app, look, item, slot.item, after);
    }
    // a button let go where it already stands leaves the arrangement as it was
    if let Some(Place { name, keys, at: Some(_) }) = placed {
        set_order(app, name, keys);
    }
    app.tl.headers.drag = None;
    ctx.request_repaint();
}
