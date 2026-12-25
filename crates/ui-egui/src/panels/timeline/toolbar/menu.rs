//! The Timeline display settings menu, opened by the wrench: drawn as the Timeline sliders' settings menus are, with
//! its switches in one column, centred action rows, and flyouts beside the rows that have more settings.

use craft::timeline::ui::ThumbnailMode;
use egui::{Align2, Color32, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use serde_json::json;

use super::run;
use crate::FilmcraftApp;
use crate::panels::timeline::ruler_markers::choice_card;
use crate::panels::timeline::scrollbars::Tokens;
use crate::panels::timeline::{column_x, controls_arrow, flyout_to_the_right, pill_switch, popup_frame};

/// The width of the menu's rows: room for its longest setting and the switch before it.
const WIDTH: f32 = 320.0;
/// The width of the flyouts' rows.
const FLYOUT_W: f32 = 264.0;
/// How long a flyout stays once the pointer has left it and the menu, and how far round the menu still counts as on it:
/// the sliders' and the tabs' windows' own.
const LINGER_S: f64 = 3.0;
const AROUND: f32 = 24.0;
const ROW_H: f32 = 28.0;
const SWITCH_W: f32 = 34.0;
const SWITCH_GAP: f32 = 10.0;

fn open_id() -> egui::Id {
    egui::Id::unique("timeline.settings.open")
}

/// Which flyout is open.
fn flyout_id() -> egui::Id {
    egui::Id::unique("timeline.settings.flyout")
}

/// Where the flyout stood last pass.
fn flyout_rect_id() -> egui::Id {
    egui::Id::unique("timeline.settings.flyout.rect")
}

/// Where the menu itself stood last pass.
fn menu_rect_id() -> egui::Id {
    egui::Id::unique("timeline.settings.rect")
}

fn size_id() -> egui::Id {
    egui::Id::unique("timeline.settings.size")
}

/// Draws the menu while it is open. `opener` and `also` toggle it; it stays open while options toggle and closes on a
/// press outside or on Escape.
pub(super) fn show(app: &mut FilmcraftApp, ui: &mut Ui, opener: &Response, also: bool) {
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id())).unwrap_or(false);
    if also {
        open = !open;
        app.tl.sync_list_open = false;
        ui.data_mut(|d| {
            d.remove_temp::<&'static str>(flyout_id());
            d.remove::<Rect>(flyout_rect_id());
        });
    }
    if open && !ui.ctx().text_edit_focused() && crate::framework::take_window_cancel(ui.ctx()) {
        open = false;
    }
    if !open {
        ui.data_mut(|d| d.insert_temp(open_id(), false));
        return;
    }
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let measured = ctx.data(|d| d.get_temp::<egui::Vec2>(size_id()));
    let size = measured.unwrap_or(vec2(WIDTH + 16.0, 390.0));
    // below the button, above it where there is no room below, and beside it where there is room for neither, so the
    // menu never covers the button that closes it
    let below = opener.rect.bottom() + 4.0;
    let above = opener.rect.top() - 4.0 - size.y;
    let (x, y) = if below + size.y <= screen.bottom() {
        (opener.rect.left(), below)
    } else if above >= screen.top() {
        (opener.rect.left(), above)
    } else {
        (opener.rect.right() + 4.0, (screen.bottom() - size.y).max(screen.top()))
    };
    let x = x.min(screen.right() - size.x).max(screen.left());
    let area = egui::Area::new(egui::Id::unique("timeline-settings-menu")).order(egui::Order::Foreground).fixed_pos(pos2(x, y)).constrain(false).fade_in(false);
    let menu = area
        .interactable(true)
        .show(&ctx, |ui| {
            // a menu never drawn before has no size yet: its first drawing is unseen, so it never shows in a wrong place
            if measured.is_none() {
                ui.set_invisible();
            }
            popup_frame(ui.style()).show(ui, |ui| {
                ui.set_min_width(WIDTH);
                ui.set_max_width(WIDTH);
                // as tall as its rows, scrolling only when the window is lower than that
                let room = (screen.height() - 16.0).max(ROW_H);
                egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, |ui| rows(app, ui));
            });
        })
        .response
        .rect;
    if measured != Some(menu.size()) {
        ctx.data_mut(|d| d.insert_temp(size_id(), menu.size()));
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(menu_rect_id(), menu));
    app.auto.add("timeline.settings.frame", menu, "Timeline Display Settings");
    let flyout = ctx.data(|d| d.get_temp::<Rect>(flyout_rect_id()));
    let outside = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
    let keep = !outside.is_some_and(|p| !menu.contains(p) && !opener.rect.contains(p) && !flyout.is_some_and(|r| r.contains(p)));
    ctx.data_mut(|d| d.insert_temp(open_id(), keep));
}

/// The menu's rows. The switches stand in one column, the Start Time row and its window after them, then the two tracks
/// that can be taken off the Timeline.
fn rows(app: &mut FilmcraftApp, ui: &mut Ui) {
    let t = Tokens::for_dark(app.ui.dark);
    let shown = app.ui.timeline.display;
    let labels = [
        tl!("Show Source Clip Name and Label").to_owned(),
        tl!("Show Video Thumbnails").to_owned(),
        incomplete(tl!("Show Video Keyframes")),
        tl!("Show Video Names").to_owned(),
        tl!("Show Audio Clip Header on Small Tracks").to_owned(),
        tl!("Show Audio Waveform").to_owned(),
        tl!("Show Audio Keyframes").to_owned(),
        tl!("Show Audio Names").to_owned(),
        tl!("Show Audio Type Badges").to_owned(),
        tl!("Show Clip Markers").to_owned(),
        tl!("Show Duplicate Frame Markers").to_owned(),
        tl!("Show Through Edits").to_owned(),
        tl!("Show FX Badges").to_owned(),
        tl!("Show Proxy Badges").to_owned(),
        incomplete(tl!("Show AI-generated Labels")),
        incomplete(tl!("Composite Preview During Trim")),
    ];
    let column = Column::of(ui, &labels);

    if switch_row(app, ui, &t, column, "showSourceNames", tl!("Show Source Clip Name and Label"), shown.source_names).1 {
        app.ui.timeline.display.source_names = !shown.source_names;
    }

    ui.separator();
    let thumbnails = app.ui.timeline.show_thumbnails;
    if switch_row(app, ui, &t, column, "showThumbnails", tl!("Show Video Thumbnails"), thumbnails).1 {
        app.ui.timeline.show_thumbnails = !thumbnails;
    }
    ui.add_enabled_ui(app.ui.timeline.show_thumbnails, |ui| thumbnail_cards(app, ui, &t));
    incomplete_row(app, ui, &t, column, "showVideoKeyframes", &incomplete(tl!("Show Video Keyframes")));
    let names = app.ui.timeline.show_video_names;
    if switch_row(app, ui, &t, column, "showVideoNames", tl!("Show Video Names"), names).1 {
        app.ui.timeline.show_video_names = !names;
    }

    ui.separator();
    if switch_row(app, ui, &t, column, "showSmallTrackHeaders", tl!("Show Audio Clip Header on Small Tracks"), shown.small_track_headers).1 {
        app.ui.timeline.display.small_track_headers = !shown.small_track_headers;
    }
    let waveforms = app.ui.timeline.show_waveforms;
    let (row, clicked) = switch_row(app, ui, &t, column, "showWaveforms", tl!("Show Audio Waveform"), waveforms);
    if clicked {
        app.ui.timeline.show_waveforms = !waveforms;
    }
    let arrow = Rect::from_min_max(pos2(row.right() - 18.0, row.top()), row.right_bottom());
    let opened = Opener { key: "waveforms", auto: "timeline.settings.waveformOptions", label: tl!("Audio Waveform Options"), row, click: arrow };
    flyout(app, ui, &t, opened, |app, ui| {
        let t = Tokens::for_dark(app.ui.dark);
        let column = Column::of(ui, &[tl!("Rectified Audio Waveforms").to_owned(), tl!("Logarithmic Waveform Scaling").to_owned()]);
        let rectified = app.ui.timeline.rectified_waveforms;
        if switch_row(app, ui, &t, column, "rectifiedWaveforms", tl!("Rectified Audio Waveforms"), rectified).1 {
            app.ui.timeline.rectified_waveforms = !rectified;
        }
        // the same setting as View ▸ Dynamic Audio Waveforms, which is the logarithmic scale
        let logarithmic = app.ui.extras.dynamic_waveforms;
        if switch_row(app, ui, &t, column, "logarithmicWaveforms", tl!("Logarithmic Waveform Scaling"), logarithmic).1 {
            app.ui.extras.dynamic_waveforms = !logarithmic;
        }
    });
    if switch_row(app, ui, &t, column, "showAudioKeyframes", tl!("Show Audio Keyframes"), shown.audio_keyframes).1 {
        app.ui.timeline.display.audio_keyframes = !shown.audio_keyframes;
    }
    let names = app.ui.timeline.show_audio_names;
    if switch_row(app, ui, &t, column, "showAudioNames", tl!("Show Audio Names"), names).1 {
        app.ui.timeline.show_audio_names = !names;
    }
    if switch_row(app, ui, &t, column, "showAudioTypeBadges", tl!("Show Audio Type Badges"), shown.audio_type_badges).1 {
        app.ui.timeline.display.audio_type_badges = !shown.audio_type_badges;
    }

    ui.separator();
    if switch_row(app, ui, &t, column, "showClipMarkers", tl!("Show Clip Markers"), shown.clip_markers).1 {
        app.ui.timeline.display.clip_markers = !shown.clip_markers;
    }
    let duplicates = app.session.state.show_duplicate_frame_markers;
    if switch_row(app, ui, &t, column, "showDuplicateFrameMarkers", tl!("Show Duplicate Frame Markers"), duplicates).1 {
        run(app, "sequence.showDuplicateFrameMarkers", json!({"on": !duplicates}));
    }
    let through = app.session.state.show_through_edits;
    if switch_row(app, ui, &t, column, "showThroughEdits", tl!("Show Through Edits"), through).1 {
        run(app, "sequence.showThroughEdits", json!({"on": !through}));
    }
    if switch_row(app, ui, &t, column, "showFxBadges", tl!("Show FX Badges"), shown.fx_badges).1 {
        app.ui.timeline.display.fx_badges = !shown.fx_badges;
    }
    if switch_row(app, ui, &t, column, "showProxyBadges", tl!("Show Proxy Badges"), shown.proxy_badges).1 {
        app.ui.timeline.display.proxy_badges = !shown.proxy_badges;
    }
    incomplete_row(app, ui, &t, column, "showAiLabels", &incomplete(tl!("Show AI-generated Labels")));
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, ROW_H), Sense::hover());
    let title = tl!("Sync Visual Settings With");
    ui.painter().text(row.center(), Align2::CENTER_CENTER, title, Tokens::ui(11.5), t.text);
    let opened = Opener { key: "sync", auto: "timeline.settings.syncVisualSettings", label: title, row, click: row };
    flyout(app, ui, &t, opened, |app, ui| {
        let Some(active) = app.session.state.active_sequence else { return };
        let t = Tokens::for_dark(app.ui.dark);
        if let Some(targets) = crate::sequence_tabs::sync_rows(app, ui, &t, active.0, FLYOUT_W) {
            crate::sequence_tabs::sync_to(app, ui.ctx(), active.0, &targets);
        }
    });

    ui.separator();
    incomplete_row(app, ui, &t, column, "compositePreviewDuringTrim", &incomplete(tl!("Composite Preview During Trim")));

    ui.separator();
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, ROW_H), Sense::hover());
    ui.painter().text(row.center(), Align2::CENTER_CENTER, tl!("Start Time"), Tokens::ui(11.5), t.text);
    let opened = Opener { key: "startTime", auto: "timeline.settings.startTime", label: tl!("Start Time"), row, click: row };
    flyout(app, ui, &t, opened, start_time_rows);

    ui.separator();
    track_rows(app, ui, &t, column);
}

/// Which thumbnails a video clip shows, as three cards, each with a little clip that has its pictures where the choice
/// puts them. The chosen card is framed in the accent colour, which fades across as the choice changes.
fn thumbnail_cards(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens) {
    const CARD: Vec2 = Vec2::new(86.0, 42.0);
    const GAP: f32 = 6.0;
    const FRAMES: usize = 5;
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, CARD.y + 8.0), Sense::hover());
    let left = row.center().x - (3.0 * CARD.x + 2.0 * GAP) / 2.0;
    let cards = [
        (tl!("Head"), "head", ThumbnailMode::Head),
        (tl!("Head and Tail"), "headAndTail", ThumbnailMode::HeadAndTail),
        (tl!("Continuous"), "continuous", ThumbnailMode::Continuous),
    ];
    for (index, (label, key, mode)) in cards.into_iter().enumerate() {
        let card = Rect::from_min_size(pos2(left + index as f32 * (CARD.x + GAP), row.center().y - CARD.y / 2.0), CARD);
        let chosen = app.ui.timeline.thumbnail_mode == mode;
        let drawn = choice_card(app, ui, card, &format!("timeline.settings.thumbnails.{key}"), label, chosen);
        let on = drawn.on;
        // the clip, its frames side by side
        let clip = Rect::from_center_size(pos2(card.center().x, card.top() + 14.0), vec2(62.0, 13.0));
        ui.painter().rect_filled(clip, 2.0, Color32::from_gray(18));
        let frame = (clip.width() - 2.0) / FRAMES as f32;
        for at in 0..FRAMES {
            let pictured = match mode {
                ThumbnailMode::Continuous => true,
                ThumbnailMode::HeadAndTail => at == 0 || at + 1 == FRAMES,
                // Head, the only other choice offered
                _ => at == 0,
            };
            let cell = Rect::from_min_size(pos2(clip.left() + 1.0 + at as f32 * frame, clip.top() + 1.0), vec2(frame - 1.0, clip.height() - 2.0));
            let fill = match pictured {
                true => Color32::from_gray(140).lerp_to_gamma(t.accent, on),
                false => Color32::from_gray(44),
            };
            ui.painter().rect_filled(cell, 1.0, fill);
        }
        if drawn.clicked {
            app.ui.timeline.thumbnail_mode = mode;
        }
    }
}

/// The Captions Track and Mix Track switches: off takes the track off the Timeline, and switching captions on for a
/// sequence that has none adds a caption track.
fn track_rows(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens, column: Column) {
    let none = app.session.active_sequence().is_none_or(|sequence| sequence.caption_tracks.is_empty());
    let captions = !app.session.state.timeline_ui.captions_hidden && !none;
    if switch_row(app, ui, t, column, "captionsTrack", tl!("Captions Track"), captions).1 {
        app.session.state.timeline_ui.captions_hidden = captions;
        if !captions && none {
            run(app, "captions.newTrack", json!({}));
        }
        app.session.project_view_changed();
    }
    let mix = !app.session.state.timeline_ui.mix_track_hidden;
    if switch_row(app, ui, t, column, "mixTrack", tl!("Mix Track"), mix).1 {
        app.session.state.timeline_ui.mix_track_hidden = mix;
        app.session.project_view_changed();
    }
}

/// The label of a setting that is listed but not made yet.
fn incomplete(label: &str) -> String {
    format!("{label} ({})", tl!("Incomplete"))
}

/// The room left after a column's widest label.
const TRAIL: f32 = 12.0;

/// The widths a column of switches is centred by: its widest label's and its labels' mean.
#[derive(Clone, Copy)]
struct Column {
    widest: f32,
    mean: f32,
}

impl Column {
    fn of(ui: &Ui, labels: &[String]) -> Column {
        let widths: Vec<f32> = labels.iter().map(|label| ui.painter().layout_no_wrap(label.clone(), Tokens::ui(11.5), Color32::WHITE).size().x).collect();
        Column { widest: widths.iter().copied().fold(0.0, f32::max), mean: widths.iter().sum::<f32>() / widths.len().max(1) as f32 }
    }

    /// Where the switch of the column's `row` starts ([`column_x`]).
    fn x(self, row: Rect) -> f32 {
        column_x(row, self.widest, self.mean, TRAIL)
    }
}

/// A switch and its label, the switch in its column. The row, and whether it was clicked.
fn switch_row(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens, column: Column, key: &str, label: &str, on: bool) -> (Rect, bool) {
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let id = egui::Id::unique(("timeline-settings-switch", key));
    let galley = ui.painter().layout_no_wrap(label.to_owned(), Tokens::ui(11.5), t.text);
    let x = column.x(row);
    let switch = Rect::from_min_size(pos2(x, row.center().y - 8.0), vec2(SWITCH_W, 16.0));
    let at = pos2(x + SWITCH_W + SWITCH_GAP, row.center().y - galley.size().y / 2.0);
    let words = ui.interact(Rect::from_min_size(at, galley.size()), id.with("label"), Sense::click());
    ui.painter().galley(at, galley, t.text);
    let response = pill_switch(ui, switch, on, t, id, label);
    app.auto.add(&format!("timeline.settings.{key}"), switch, label);
    (row, response.clicked() || words.clicked())
}

/// A setting that is not made yet: its switch is grey and takes no click.
fn incomplete_row(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens, column: Column, key: &str, label: &str) {
    let width = ui.available_width();
    let (row, response) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, false, false, label));
    let x = column.x(row);
    let switch = Rect::from_min_size(pos2(x, row.center().y - 8.0), vec2(SWITCH_W, 16.0));
    ui.painter().rect_filled(switch, 8.0, Color32::from_gray(70));
    ui.painter().circle_filled(pos2(switch.min.x + 8.0, switch.center().y), 5.0, Color32::from_gray(140));
    let at = pos2(x + SWITCH_W + SWITCH_GAP, row.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, label, Tokens::ui(11.5), t.text_faint);
    app.auto.add(&format!("timeline.settings.{key}"), switch, label);
}

/// A row that has a window of more settings: its key, the automation id and name of what opens it, the row's place and
/// the part of it that a click opens the window from.
struct Opener<'a> {
    key: &'static str,
    auto: &'a str,
    label: &'a str,
    row: Rect,
    click: Rect,
}

/// The arrow of a row with more settings, and the window beside the menu that holds them: it opens as the pointer comes
/// to the row, stays while the pointer is on the menu, round it or on the window, or while something in it is being
/// typed, and for [`LINGER_S`] after.
fn flyout(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens, opened: Opener<'_>, body: impl FnOnce(&mut FilmcraftApp, &mut Ui)) {
    let Opener { key, auto, label, row, click: opener } = opened;
    let content_right = row.right();
    let to_the_right = flyout_to_the_right(ui, row, content_right, FLYOUT_W);
    controls_arrow(ui, row, row.width(), content_right, to_the_right, t.text_dim);
    let click = ui.interact(opener, egui::Id::unique(("timeline-settings-opener", key)), Sense::click());
    app.auto.add(auto, opener, label);
    let pointer = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));
    let over = |rect: Rect| pointer.is_some_and(|p| rect.contains(p));
    let ctx = ui.ctx().clone();
    let now = ui.input(|i| i.time);
    let stamp_id = flyout_id().with("stamp");
    let mut open = ui.data(|d| d.get_temp::<&'static str>(flyout_id()));
    if click.clicked() || (over(row) && ui.input(|i| i.pointer.velocity() != egui::Vec2::ZERO)) {
        open = Some(key);
        ui.data_mut(|d| d.insert_temp(flyout_id(), key));
    }
    if open != Some(key) {
        return;
    }
    let margin = f32::from(ui.spacing().menu_margin.left);
    let previous = ctx.data(|d| d.get_temp::<Rect>(flyout_rect_id()));
    let height_id = flyout_id().with(("height", key));
    let height = ctx.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(ROW_H + 2.0 * margin);
    let width = FLYOUT_W + 2.0 * margin;
    let screen = ctx.content_rect();
    let x = if to_the_right { content_right + margin + 4.0 } else { (row.left() - margin - 4.0 - width).max(screen.left()) };
    let y = (row.center().y - height / 2.0).min(screen.bottom() - height).max(screen.top());
    let area = egui::Area::new(egui::Id::unique(("timeline-settings-flyout", key))).order(egui::Order::Foreground).fixed_pos(pos2(x, y));
    let rect = area
        .constrain(false)
        .fade_in(false)
        .interactable(true)
        .show(&ctx, |ui| {
            popup_frame(ui.style()).show(ui, |ui| {
                ui.set_min_width(FLYOUT_W);
                ui.set_max_width(FLYOUT_W);
                body(app, ui);
            });
        })
        .response
        .rect;
    if rect.height() != height {
        ctx.data_mut(|d| d.insert_temp(height_id, rect.height()));
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(flyout_rect_id(), rect));
    // the gap between the menu and the window counts as both
    let between = Rect::from_x_y_ranges(if to_the_right { content_right..=rect.left() } else { rect.right()..=row.left() }, rect.y_range());
    let typing = ctx.text_edit_focused();
    let menu = ctx.data(|d| d.get_temp::<Rect>(menu_rect_id()));
    let held = over(row) || over(rect) || over(between) || previous.is_some_and(over) || menu.is_some_and(|menu| over(menu.expand(AROUND))) || typing;
    if held {
        ctx.data_mut(|d| d.insert_temp(stamp_id, now));
    } else if now - ctx.data(|d| d.get_temp::<f64>(stamp_id)).unwrap_or(-1e9) >= LINGER_S {
        ctx.data_mut(|d| {
            d.remove_temp::<&'static str>(flyout_id());
            d.remove::<Rect>(flyout_rect_id());
        });
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// The Start Time window: the timecode the sequence's first frame has, and how new and empty starts are chosen.
fn start_time_rows(app: &mut FilmcraftApp, ui: &mut Ui) {
    use craft::timeline::{format_time, parse_time};
    use filmcraft_time::Tick;
    let Some((item, format, rate)) =
        app.session.state.active_sequence.zip(app.session.active_sequence()).map(|(item, seq)| (item, app.time_format(seq), seq.settings.frame_rate))
    else {
        return;
    };
    let t = Tokens::for_dark(app.ui.dark);
    let (from_first, negatives, default) = {
        let ui_settings = &app.session.state.timeline_ui;
        (ui_settings.start_from_first_clip, ui_settings.start_negatives, ui_settings.start_default.is_some())
    };
    let shown = format_time(rate.tick_of(app.session.start_frame(item)), &format);
    let (row, _) = ui.allocate_exact_size(vec2(FLYOUT_W, ROW_H - 6.0), Sense::hover());
    ui.painter().text(row.center(), Align2::CENTER_CENTER, tl!("Start Time"), Tokens::ui(11.5), t.text);

    let id = egui::Id::unique("timeline-start-time-field");
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| shown.clone());
    let (row, _) = ui.allocate_exact_size(vec2(FLYOUT_W, ROW_H - 4.0), Sense::hover());
    let field = Rect::from_center_size(row.center(), vec2(130.0, 22.0));
    ui.painter().rect_filled(field, 3.0, Color32::from_gray(16));
    let edit = egui::TextEdit::singleline(&mut text)
        .id(id.with("edit"))
        .frame(egui::Frame::NONE)
        .font(Tokens::ui(12.0))
        .text_color(if from_first { t.text_faint } else { Color32::WHITE })
        .align(Align2::CENTER_CENTER);
    let response = ui.add_enabled_ui(!from_first, |ui| ui.put(field, edit)).inner;
    app.auto.add("timeline.settings.startTime.field", field, tl!("Start Time"));
    if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        ui.data_mut(|d| d.remove_temp::<String>(id));
        if response.lost_focus() && text != shown && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // a leading minus is a time before zero, not a step back from the old one
            let text = text.trim();
            let (body, sign) = match text.strip_prefix('-') {
                Some(body) => (body, -1),
                None => (text, 1),
            };
            match parse_time(body, &format, Tick::ZERO) {
                Ok(time) => run(app, "sequence.setStartTime", json!({"frame": sign * rate.frame_at(time)})),
                Err(_) => app.ui.status = tl!("Type a time, such as 01:00:00:00").into(),
            }
        }
    }
    let column = Column::of(ui, &[tl!("Set as Default for Future Sequences").to_owned(), tl!("Set by First Clip").to_owned(), tl!("Negatives").to_owned()]);
    for (on, label, key) in [
        (default, tl!("Set as Default for Future Sequences"), "default"),
        (from_first, tl!("Set by First Clip"), "fromFirstClip"),
        (negatives, tl!("Negatives"), "negatives"),
    ] {
        if switch_row(app, ui, &t, column, &format!("startTime.{key}"), label, on).1 {
            run(app, "sequence.startTimeOptions", json!({key: !on}));
        }
    }
}
