//! The settings menus of the timers: the readout of where the playhead is at the top of the Timeline and at the bottom of
//! Effect Controls. A small cog beside the readout (and a right click on it or on the cog) opens a menu with Minimize and Hide Timer;
//! hiding a timer opens the window that says how to bring it back, as hiding a slider does.

use super::{Align2, Color32, FilmcraftApp, Pos2, Rect, Sense, Tokens, popup_corner, popup_frame, pos2, settings_pill_row, vec2};
use filmcraft_project::TimelineUiSettings;

/// Whose timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerHost {
    /// The Timeline's, over its track headers.
    Timeline,
    /// The one at the bottom of Effect Controls.
    Effects,
}

impl TimerHost {
    fn minimized(self, s: &TimelineUiSettings) -> bool {
        match self {
            Self::Timeline => s.timer_minimized,
            Self::Effects => s.effects_timer_minimized,
        }
    }

    fn hidden(self, s: &TimelineUiSettings) -> bool {
        match self {
            Self::Timeline => s.timer_hidden,
            Self::Effects => s.effects_timer_hidden,
        }
    }

    fn set_minimized(self, s: &mut TimelineUiSettings, on: bool) {
        match self {
            Self::Timeline => s.timer_minimized = on,
            Self::Effects => s.effects_timer_minimized = on,
        }
    }

    fn set_hidden(self, s: &mut TimelineUiSettings, on: bool) {
        match self {
            Self::Timeline => s.timer_hidden = on,
            Self::Effects => s.effects_timer_hidden = on,
        }
    }

    /// The automation id the timer's parts answer to.
    fn key(self) -> &'static str {
        match self {
            Self::Timeline => "timeline.timer",
            Self::Effects => "effectControls.timer",
        }
    }

    fn menu_id(self) -> egui::Id {
        egui::Id::unique(("timer-settings-menu", self.key()))
    }

    fn dialog_id(self) -> egui::Id {
        egui::Id::unique(("timer-hide-dialog", self.key()))
    }
}

/// Whether `host`'s timer is hidden.
pub fn timer_hidden(app: &FilmcraftApp, host: TimerHost) -> bool {
    host.hidden(&app.session.state.timeline_ui)
}

/// Whether `host`'s timer is minimized.
pub fn timer_minimized(app: &FilmcraftApp, host: TimerHost) -> bool {
    host.minimized(&app.session.state.timeline_ui)
}

/// Hide or bring back `host`'s timer (Hide Timer / Unhide Timer).
pub fn set_timer_hidden(app: &mut FilmcraftApp, ctx: &egui::Context, host: TimerHost, hidden: bool) {
    if host.hidden(&app.session.state.timeline_ui) == hidden {
        return;
    }
    host.set_hidden(&mut app.session.state.timeline_ui, hidden);
    // with no readout beside it the Timeline's ruler turns compact, and it is classic again once the timer is back
    if host == TimerHost::Timeline {
        app.session.state.timeline_ui.compact_markers = hidden;
    }
    app.session.project_view_changed();
    ctx.data_mut(|d| {
        d.insert_temp(host.menu_id(), None::<Pos2>);
        // a stale "how to bring it back" window means nothing once the timer is back
        d.insert_temp(host.dialog_id(), hidden);
    });
    ctx.request_repaint();
}

/// The cog beside `timer` (the readout's rect) and the menu it opens. A right click on the readout or the cog opens the menu too.
/// The cog stands a fixed way from the readout's end (`small`: the minimized readout, with a smaller cog), so it never moves
/// with the digits.
pub fn timer_settings(app: &mut FilmcraftApp, ui: &mut egui::Ui, host: TimerHost, timer: Rect, small: bool) {
    timer_menu(app, ui, host, timer, small, true);
}

/// [`timer_settings`], with the cog left out where there is no room for it: the readout's right click stays.
pub fn timer_menu(app: &mut FilmcraftApp, ui: &mut egui::Ui, host: TimerHost, timer: Rect, small: bool, with_cog: bool) {
    const MENU_W: f32 = super::super::ruler_markers::UNITS_ROW_W;
    const ROW_H: f32 = 30.0;
    let ctx = ui.ctx().clone();
    let t = Tokens::for_dark(app.ui.dark);
    let key = host.key();
    let (gap, side, scale) = if small { (COG_SMALL_GAP, 9.0, 0.7) } else { (COG_GAP, 12.0, 1.0) };
    // minimized, the digits sit a little above the band middle, so the small cog rises with them
    let rise = if small { 0.75 } else { 0.0 };
    let cog = Rect::from_center_size(pos2(timer.max.x + gap, timer.center().y - rise), vec2(side, side));
    // a few points more than it draws, so it is easy to hit
    let hit = if with_cog { cog.expand(3.0) } else { Rect::NOTHING };
    let mut cog_clicked = false;
    if with_cog {
        let resp = ui.interact(hit, egui::Id::unique(("timer-settings-cog", key)), Sense::click());
        app.auto.add(&format!("{key}.settings"), cog, tl!("Timer Settings"));
        let color = if resp.hovered() { t.text } else { t.text_dim };
        draw_cog(ui.painter(), cog.center(), color, scale);
        if resp.hovered() {
            super::slider_cursor(&ctx, egui::CursorIcon::PointingHand);
        }
        cog_clicked = resp.clicked();
    }
    let clicked_at = ctx.input(|i| i.pointer.interact_pos());
    // the click is read from the pointer as well as from the widget: whatever the Timeline lays over its head, a click on
    // the cog opens the menu
    let primary_click = ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Primary)) && clicked_at.is_some_and(|p| hit.contains(p));
    let right_click =
        ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) && clicked_at.is_some_and(|p| timer.contains(p) || hit.contains(p));
    let mut open = ctx.data(|d| d.get_temp::<Option<Pos2>>(host.menu_id())).flatten();
    let opened_now = cog_clicked || primary_click || right_click;
    if opened_now {
        open = clicked_at.or(Some(cog.center()));
        ctx.data_mut(|d| d.insert_temp(host.menu_id(), open));
    }
    let Some(at) = open else { return };
    let frame = popup_frame(ui.style());
    // the menu is placed by its measured size; the very first drawing is invisible, so it never shows in a wrong place
    let size_key = egui::Id::unique(("timer-settings-size", key));
    let measured = ctx.data(|d| d.get_temp::<egui::Vec2>(size_key));
    let size = measured.unwrap_or_else(|| vec2(MENU_W, ROW_H * 2.0 + 42.0) + frame.total_margin().sum());
    let corner = popup_corner(at, size, ctx.content_rect());
    let mut hide = false;
    let shown =
        egui::Area::new(egui::Id::unique(("timer-settings-area", key))).order(egui::Order::Foreground).fixed_pos(corner).constrain(true).show(&ctx, |ui| {
            if measured.is_none() {
                ui.set_opacity(0.0);
            }
            frame
                .show(ui, |ui| {
                    ui.set_width(MENU_W);
                    let (row, _) = ui.allocate_exact_size(vec2(MENU_W, ROW_H), Sense::click());
                    let hide_resp = ui.interact(row, egui::Id::unique(("timer-hide", key)), Sense::click());
                    if hide_resp.hovered() {
                        ui.painter().rect_filled(row, 4.0, t.switch_border.gamma_multiply(0.35));
                    }
                    ui.painter().text(row.center(), Align2::CENTER_CENTER, tl!("Hide Timer"), Tokens::ui(11.5), Color32::from_rgb(0xf8, 0x7e, 0x7a));
                    app.auto.add(&format!("{key}.settings.hide"), row, tl!("Hide Timer"));
                    hide = hide_resp.clicked();
                    let minimized = host.minimized(&app.session.state.timeline_ui);
                    let pill = settings_pill_row(ui, &t, MENU_W, tl!("Minimize"), egui::Id::unique(("timer-minimize", key)), minimized, None);
                    app.auto.add(&format!("{key}.settings.minimize"), pill.rect, tl!("Minimize"));
                    if pill.clicked() {
                        host.set_minimized(&mut app.session.state.timeline_ui, !minimized);
                        app.session.project_view_changed();
                    }
                    ui.separator();
                    super::super::ruler_markers::units_row(app, ui, MENU_W, &format!("{key}.settings.units"));
                })
                .response
                .rect
        });
    let menu = shown.inner;
    ctx.data_mut(|d| d.insert_temp(size_key, menu.size()));
    if measured.is_none() {
        ctx.request_repaint();
    }
    if hide {
        set_timer_hidden(app, &ctx, host, true);
        return;
    }
    let outside = !opened_now
        && ctx.input(|i| {
            (i.pointer.button_clicked(egui::PointerButton::Primary) || i.pointer.button_clicked(egui::PointerButton::Secondary))
                && i.pointer.interact_pos().is_some_and(|p| !menu.contains(p))
        });
    if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.insert_temp(host.menu_id(), None::<Pos2>));
        ctx.request_repaint();
    }
}

/// The height of a minimized timer's readout, and its font.
const SMALL_H: f32 = 13.0;
const SMALL_FONT: f32 = 10.5;

/// The cog's distance from the end of a large readout and of a small one, and the room a minimized readout always takes
/// (the width of its widest time), so the cog stays where it is while the digits change.
const COG_GAP: f32 = 8.0;
const COG_SMALL_GAP: f32 = 6.0;

/// The room a minimized readout of `text` takes: as wide as `text` with the widest digits.
fn small_width(ui: &egui::Ui, dark: bool, text: &str) -> f32 {
    let t = Tokens::for_dark(dark);
    let widest: String = text.chars().map(|c| if c.is_ascii_digit() { '8' } else { c }).collect();
    ui.painter().layout_no_wrap(widest, Tokens::ui(SMALL_FONT), t.hot_text).size().x.ceil()
}

/// A minimized timer's readout: `text` in the timer's colour, small, in the next place of `ui`. Its rect, as wide as the
/// widest time reads.
pub fn small_readout(ui: &mut egui::Ui, dark: bool, text: String) -> Rect {
    let t = Tokens::for_dark(dark);
    let width = small_width(ui, dark, &text);
    let galley = ui.painter().layout_no_wrap(text, Tokens::ui(SMALL_FONT), t.hot_text);
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(galley.size().x), SMALL_H), Sense::hover());
    ui.painter().galley(pos2(rect.min.x, rect.center().y - galley.size().y / 2.0), galley, t.hot_text);
    rect
}

/// Where the Timeline's own readout and its toolbar stood the last time the panel drew them unmoved: offsets from the
/// widget's corner, and the readout's size.
#[derive(Clone, Copy)]
struct TimerPlace {
    offset: egui::Vec2,
    size: egui::Vec2,
    /// The top of the toolbar under the readout, down from the widget's corner.
    toolbar_top: f32,
    /// The top of the ruler's row of classic marker flags, down from the widget's corner; 0 with compact markers.
    flags_top: f32,
    /// Whether the panel stood with compact markers: the two marker looks lay the ruler out differently.
    compact: bool,
    /// What the Timeline counted time in: the readout is as wide as its text.
    units: filmcraft_project::TimeUnits,
}

fn place_key() -> egui::Id {
    egui::Id::unique("timeline-timer-place")
}

fn shift_key() -> egui::Id {
    egui::Id::unique("timeline-timer-shift")
}

/// The room above and below a minimized readout, so the two are equal.
const BAND_PAD: f32 = 5.0;

/// How far the small readout sits below the middle of its band: the digits' visible top is nearer the band's top than
/// their bottom is to its bottom, so this puts the same visible room above and below the digits.
const BAND_NUDGE: f32 = 1.0;

/// How far above its panel the Timeline widget is drawn this pass so the room of a hidden or minimized timer goes back
/// to the rest of the Timeline: the widget lays its readout out at the top of its head block, so drawing it higher, with
/// the part above the panel clipped, brings everything under it up (the way the sliders' room goes back when one is
/// hidden). `origin` is the widget's corner. The track panes lie that much higher too: `sliders::panes` takes it off the
/// head's height.
///
/// `toolbar` is the room the toolbar of a header column FilmCraft draws itself takes: the head is never shorter than
/// that and the timer over it. `small` is whether that column has no room left for the large readout and its cog: the
/// readout there is then the small one whatever the setting says.
pub fn timeline_shift(app: &FilmcraftApp, ctx: &egui::Context, origin: Pos2, toolbar: Option<f32>, small: bool) -> f32 {
    let applied = ctx.data(|d| d.get_temp::<f32>(shift_key())).unwrap_or(0.0);
    let compact = app.session.state.timeline_ui.compact_markers;
    let units = app.session.state.timeline_ui.time_units;
    // the rects read here are last pass's, so they are measured from where the widget stood then: a dragged header
    // line moves it from one pass to the next
    let drawn_at = egui::Id::unique("timeline-timer-origin");
    let before = ctx.data(|d| d.get_temp::<Pos2>(drawn_at));
    ctx.data_mut(|d| d.insert_temp(drawn_at, origin));
    if applied == 0.0
        && let Some(origin) = before
        && let Ok(rect) = crate::control::keyed_rect(ctx, "timeline.timecode")
    {
        let toolbar_top = crate::control::keyed_rect(ctx, "timeline.toggle.snap").map_or(rect.max.y - origin.y + 4.0, |snap| snap.min.y - origin.y);
        let flags = crate::control::keyed_rect(ctx, "timeline.markers").ok().filter(|_| !compact);
        let flags_top = flags.map_or(0.0, |flags| (flags.min.y - origin.y).max(0.0));
        let place = TimerPlace { offset: rect.min - origin, size: rect.size(), toolbar_top, flags_top, compact, units };
        ctx.data_mut(|d| d.insert_temp(place_key(), place));
    }
    // a place measured with the other marker look is of no use: draw unmoved, and measure again
    let place = ctx.data(|d| d.get_temp::<TimerPlace>(place_key())).filter(|place| place.compact == compact && place.units == units);
    if place.is_none() {
        ctx.request_repaint();
    }
    let shift = match place {
        // the toolbar rises to where the readout began
        Some(place) if timer_hidden(app, TimerHost::Timeline) => (place.toolbar_top - place.offset.y).max(0.0),
        // the readout's small band, with the same room above and below it
        Some(place) if small || timer_minimized(app, TimerHost::Timeline) => (place.toolbar_top - (BAND_PAD * 2.0 + SMALL_H)).max(0.0),
        _ => 0.0,
    };
    let shift = match toolbar {
        Some(toolbar) => {
            let above = if timer_hidden(app, TimerHost::Timeline) { 3.0 } else { SMALL_H + 6.0 };
            shift.min((super::super::sliders::TOP_H - toolbar - above).max(0.0))
        }
        None => shift,
    };
    // Classic marker flags stand near the top of the ruler: the widget is not drawn higher than leaves them whole, so
    // they are always in view and the room they need is not given back.
    let shift = match place {
        Some(place) if !compact => shift.min((place.flags_top - 1.0).max(0.0)),
        _ => shift,
    };
    ctx.data_mut(|d| d.insert_temp(shift_key(), shift));
    shift
}

/// How far right of the widget's corner the large Timeline readout and its cog reach; none before the readout was first
/// drawn. A header column narrower than this cannot hold them.
pub fn large_timer_reach(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp::<TimerPlace>(place_key())).map(|place| place.offset.x + place.size.x + COG_GAP + 6.0)
}

/// The large Timeline readout and its cog in a header column FilmCraft draws itself, `corner` being the column's top left.
/// Returns the readout's rect.
pub fn column_timer(app: &mut FilmcraftApp, ui: &mut egui::Ui, corner: Pos2) -> Option<Rect> {
    let place = ui.ctx().data(|d| d.get_temp::<TimerPlace>(place_key()))?;
    let field = Rect::from_min_size(corner + place.offset, place.size);
    large_timecode(app, ui, field);
    timer_settings(app, ui, TimerHost::Timeline, field, false);
    Some(field)
}

/// The Timeline's timer once the panel is drawn: the cog beside the large readout, or, minimized, a small readout in the
/// room the large one gave up (covering what shows of it) that scrubs and edits the playhead as the large one does, or
/// nothing when hidden. `shift` is what [`timeline_shift`] gave.
pub fn timeline_timer(app: &mut FilmcraftApp, ui: &mut egui::Ui, origin: Pos2, shift: f32) {
    let ctx = ui.ctx().clone();
    let Some(place) = ctx.data(|d| d.get_temp::<TimerPlace>(place_key())) else { return };
    let field = Rect::from_min_size(origin + place.offset - vec2(0.0, shift), place.size);
    let t = Tokens::for_dark(app.ui.dark);
    if timer_hidden(app, TimerHost::Timeline) {
        // where the widget could not be drawn high enough to put the whole readout out of sight, the rest of it is
        // covered, and takes no click
        let below = (origin.y + place.toolbar_top - shift - 1.0).min(field.max.y);
        if below > origin.y {
            let cover = Rect::from_min_max(pos2(field.min.x - 2.0, origin.y), pos2(field.max.x + 2.0, below));
            ui.painter().rect_filled(cover, 0.0, t.panel_bg);
            ui.interact(cover, egui::Id::unique("timeline-timer-hidden"), Sense::click_and_drag());
        }
        return;
    }
    if !timer_minimized(app, TimerHost::Timeline) {
        // the widget's readout counts from zero: with a Start Time a readout of our own stands over it
        if app.start_offset() != filmcraft_time::Tick::ZERO {
            large_timecode(app, ui, field);
        }
        timer_settings(app, ui, TimerHost::Timeline, field, false);
        return;
    }
    let Some(format) = app.session.active_sequence().map(|seq| app.time_format(seq)) else { return };
    let width = small_width(ui, app.ui.dark, &craft::timeline::format_time(app.session.precise_playhead() + app.start_offset(), &format));
    let band = Rect::from_min_size(pos2(field.min.x, origin.y + BAND_PAD + BAND_NUDGE), vec2(width, SMALL_H));
    // the large readout's part that still shows is covered; the small one answers in its place
    let cover = Rect::from_min_max(pos2(field.min.x - 2.0, origin.y), pos2(field.max.x + 2.0, field.max.y.max(band.max.y + BAND_PAD - BAND_NUDGE)));
    ui.painter().rect_filled(cover, 0.0, t.panel_bg);
    small_timecode(app, ui, cover, band);
    timer_settings(app, ui, TimerHost::Timeline, band, true);
}

/// A small readout of the playhead's time with its top left corner at `at`, which scrubs and edits it as the minimized
/// timer does. Returns the room it takes.
pub fn compact_readout(app: &mut FilmcraftApp, ui: &mut egui::Ui, at: Pos2) -> Rect {
    let Some(format) = app.session.active_sequence().map(|seq| app.time_format(seq)) else { return Rect::from_min_size(at, egui::Vec2::ZERO) };
    let width = small_width(ui, app.ui.dark, &craft::timeline::format_time(app.session.precise_playhead() + app.start_offset(), &format));
    let band = Rect::from_min_size(at, vec2(width, SMALL_H));
    small_timecode(app, ui, band.expand(2.0), band);
    band
}

/// The minimized Timeline readout: the playhead's time in `band`, which a drag on `hit` scrubs (a frame per point, ten
/// with Shift) and a click edits (Enter or a click away commits, Esc cancels), as the large readout does.
fn small_timecode(app: &mut FilmcraftApp, ui: &mut egui::Ui, hit: Rect, band: Rect) {
    use craft::timeline::{format_time, parse_time};
    let ctx = ui.ctx().clone();
    let t = Tokens::for_dark(app.ui.dark);
    let Some(format) = app.session.active_sequence().map(|seq| app.time_format(seq)) else { return };
    let rate = format.rate.sane();
    let playhead = app.session.precise_playhead();
    let offset = app.start_offset();
    let shown = format_time(playhead + offset, &format);
    let font = Tokens::ui(SMALL_FONT);
    let resp = ui.interact(hit, egui::Id::unique("timeline-timer-small"), Sense::click_and_drag());
    app.auto.add("timeline.timer.small", hit, tl!("Playhead"));
    let (edit_key, scrub_key) = (egui::Id::unique("timeline-timer-edit-text"), egui::Id::unique("timeline-timer-scrub"));
    let field_id = egui::Id::unique("timeline-timer-edit-field");
    let mut editing = ctx.data(|d| d.get_temp::<Option<String>>(edit_key)).flatten();
    if resp.hovered() || resp.dragged() {
        super::slider_cursor(&ctx, if resp.dragged() { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Text });
    }
    if resp.drag_started() {
        ctx.data_mut(|d| d.insert_temp(scrub_key, 0.0_f32));
    }
    if resp.dragged() && editing.is_none() {
        let speed = if ctx.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
        let owed = ctx.data(|d| d.get_temp::<f32>(scrub_key)).unwrap_or(0.0) + resp.drag_delta().x * speed;
        let frames = owed.trunc();
        ctx.data_mut(|d| d.insert_temp(scrub_key, owed - frames));
        if frames != 0.0 {
            let to = (rate.frame_at(playhead) + frames as i64).max(0);
            app.stop_for_scrub();
            app.session.set_playhead(rate.tick_of(to));
        }
    }
    if resp.clicked() && editing.is_none() {
        editing = Some(shown.clone());
        ctx.data_mut(|d| d.insert_temp(edit_key, editing.clone()));
        ctx.memory_mut(|m| m.request_focus(field_id));
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("timeline-timer-edit-fresh"), true));
    }
    let Some(mut text) = editing else {
        ui.painter().text(pos2(band.min.x, band.center().y), Align2::LEFT_CENTER, shown, font, t.hot_text);
        return;
    };
    let fresh = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("timeline-timer-edit-fresh"))).unwrap_or(false);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(band).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let mut out = egui::TextEdit::singleline(&mut text)
        .id(field_id)
        .font(font)
        .text_color(t.hot_text)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(band.width())
        .show(&mut child);
    if fresh {
        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
        out.state.cursor.set_char_range(Some(all));
        out.state.store(&ctx, field_id);
    }
    let cancelled = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let committed = !fresh && (out.response.lost_focus() || ctx.input(|i| i.key_pressed(egui::Key::Enter)));
    if cancelled || committed {
        if committed
            && !cancelled
            && let Ok(time) = parse_time(&text, &format, playhead + offset)
        {
            app.stop_for_scrub();
            app.session.set_playhead((time - offset).max(filmcraft_time::Tick::ZERO));
        }
        ctx.memory_mut(|m| m.surrender_focus(field_id));
        ctx.data_mut(|d| d.insert_temp(edit_key, None::<String>));
    } else {
        ctx.data_mut(|d| d.insert_temp(edit_key, Some(text)));
    }
}

/// The large Timeline readout counting from the sequence's Start Time, over the widget's own in `field`: it scrubs and
/// edits the playhead as that one does.
fn large_timecode(app: &mut FilmcraftApp, ui: &mut egui::Ui, field: Rect) {
    use craft::timeline::ui::TimecodeField;
    use craft::ui::contract::{Bind, Props as _, Show as _};
    use craft::ui::text::FieldLook;
    let Some(format) = app.session.active_sequence().map(|seq| app.time_format(seq)) else { return };
    let t = Tokens::for_dark(app.ui.dark);
    let offset = app.start_offset();
    let cover = field.expand(2.0);
    ui.painter().rect_filled(cover, 0.0, t.panel_bg);
    ui.interact(cover, egui::Id::unique("timeline-timer-large-cover"), Sense::click_and_drag());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field).id_salt("timeline-timer-large"));
    let shown = app.session.precise_playhead() + offset;
    let out = TimecodeField::new(tl!("Playhead"), Bind::given(shown), format)
        .min(offset)
        .look(FieldLook::Inline)
        .large()
        .automation_key("timeline.timer.large")
        .show(&mut child);
    if let Some(time) = out.edit.events.landed() {
        app.stop_for_scrub();
        app.session.set_playhead((*time - offset).max(filmcraft_time::Tick::ZERO));
    }
}

/// A small cog: a ring with eight teeth.
fn draw_cog(painter: &egui::Painter, center: Pos2, color: Color32, scale: f32) {
    painter.circle_stroke(center, 2.0 * scale, egui::Stroke::new(1.1 * scale.max(0.8), color));
    for step in 0..8_u8 {
        let angle = f32::from(step) * std::f32::consts::FRAC_PI_4;
        let direction = vec2(angle.cos(), angle.sin());
        painter.line_segment([center + direction * 3.0 * scale, center + direction * 4.6 * scale], egui::Stroke::new(1.5 * scale.max(0.8), color));
    }
}

/// The window that says how to bring a hidden timer back; OK dismisses it. Drawn every frame, whether or not the timer
/// is on screen.
pub fn timer_hide_dialog(app: &mut FilmcraftApp, ctx: &egui::Context) {
    for host in [TimerHost::Timeline, TimerHost::Effects] {
        if !ctx.data(|d| d.get_temp::<bool>(host.dialog_id())).unwrap_or(false) {
            continue;
        }
        // both panels ask for the dialogs every pass; each window is drawn once
        let pass = ctx.cumulative_pass_nr();
        let drawn = egui::Id::unique(("timer-hide-dialog-pass", host.key()));
        if ctx.data(|d| d.get_temp::<u64>(drawn)) == Some(pass) {
            continue;
        }
        ctx.data_mut(|d| d.insert_temp(drawn, pass));
        let mut dismiss = false;
        egui::Window::new(tl!("Hide Timer"))
            .id(egui::Id::unique(("timer-hide-dialog-window", host.key())))
            .order(egui::Order::Tooltip)
            .collapsible(false)
            .resizable(false)
            .fixed_size(vec2(440.0, 0.0))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(match host {
                        TimerHost::Timeline => {
                            tl!("You can bring it back anytime by right clicking the timeline and selecting \"Unhide Timer\" at the bottom of the list.")
                        }
                        TimerHost::Effects => {
                            tl!("You can bring it back anytime by right clicking Effect Controls and selecting \"Unhide Timer\" at the top of the list.")
                        }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = ui.button(tl!("OK"));
                    app.auto.add(&format!("{}.hideDialog.ok", host.key()), ok.rect, "Close the dialog");
                    if ok.clicked() {
                        dismiss = true;
                    }
                });
            });
        if dismiss {
            ctx.data_mut(|d| d.insert_temp(host.dialog_id(), false));
            ctx.request_repaint();
        }
    }
}
