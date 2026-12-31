//! The Timeline display settings menu, opened by the wrench: drawn as the Timeline sliders' settings menus are, with
//! all its switches in one column, question marks that explain the settings, centred action rows, and
//! flyouts beside the rows that have more settings.

use craft::timeline::ui::ThumbnailMode;
use egui::{Align2, Color32, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use serde_json::json;

use super::run;
use crate::FilmcraftApp;
use crate::panels::timeline::ruler_markers::choice_card;
use crate::panels::timeline::scrollbars::Tokens;
use crate::panels::timeline::{column_x, controls_arrow, flyout_to_the_right, pill_switch, popup_frame, setting_hint_after};

/// The width of the menu's rows: room for its longest setting, the switch before it and the arrows after it.
const WIDTH: f32 = 268.0;
/// How far from the menu's left edge its switches stand.
const INSET: f32 = 18.0;
/// The width of the flyouts' rows.
const FLYOUT_W: f32 = 284.0;
/// How long a flyout stays once the pointer has left it and the menu, and how far round the menu still counts as on it:
/// the sliders' and the tabs' windows' own.
const LINGER_S: f64 = 3.0;
const AROUND: f32 = 24.0;
const ROW_H: f32 = 28.0;
/// The room the menu keeps from the window's edges.
const EDGE: f32 = 8.0;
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
    let (x, y) = if below + size.y <= screen.bottom() - EDGE {
        (opener.rect.left(), below)
    } else if above >= screen.top() + EDGE {
        (opener.rect.left(), above)
    } else {
        (opener.rect.right() + 4.0, (screen.bottom() - EDGE - size.y).max(screen.top() + EDGE))
    };
    let x = x.min(screen.right() - EDGE - size.x).max(screen.left() + EDGE);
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
                let room = (screen.height() - 2.0 * EDGE - ui.spacing().menu_margin.sum().y).max(ROW_H);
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

/// The menu's rows, in groups parted by lines. All their switches stand in one column, in the middle of the menu.
fn rows(app: &mut FilmcraftApp, ui: &mut Ui) {
    let t = Tokens::for_dark(app.ui.dark);
    let mut column = Column::of(
        ui,
        &[
            tl!("Video Thumbnails"),
            tl!("Video Names"),
            tl!("Audio Waveform"),
            tl!("Audio Names"),
            tl!("Headers on Small Tracks"),
            tl!("Audio Keyframes"),
            tl!("Audio Type Badges"),
            tl!("Clip Markers"),
            tl!("Duplicate Frame Markers"),
            tl!("Through Edits"),
            tl!("FX Badges"),
            tl!("Proxy Badges"),
            tl!("Composite Trim Preview"),
            tl!("Source Names and Labels"),
            tl!("Captions Track"),
            tl!("Mix Track"),
        ],
    );
    column.inset = Some(INSET);
    sequence_rows(app, ui, &t);
    ui.separator();
    video_rows(app, ui, &t, column);
    ui.separator();
    audio_rows(app, ui, &t, column);
    ui.separator();
    badge_rows(app, ui, column);
    ui.separator();
    let hint = tl!("Will show the combined picture of all tracks while you trim. Not available yet.");
    incomplete_row(app, ui, column, "compositePreviewDuringTrim", tl!("Composite Trim Preview"), hint);
    name_rows(app, ui, column);
    ui.separator();
    track_rows(app, ui, column);
}

/// The rows about the sequence itself, at the top.
fn sequence_rows(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens) {
    let opened = title_row(ui, t, "sync", "timeline.settings.syncVisualSettings", tl!("Sync Visual Settings With"), None);
    flyout(app, ui, t, opened, |app, ui| {
        let Some(active) = app.session.state.active_sequence else { return };
        let t = Tokens::for_dark(app.ui.dark);
        if let Some(targets) = crate::sequence_tabs::sync_rows(app, ui, &t, active.0, FLYOUT_W) {
            crate::sequence_tabs::sync_to(app, ui.ctx(), active.0, &targets);
        }
    });
    let hint = tl!("Sets the time the first frame of the sequence counts from.");
    let opened = title_row(ui, t, "startTime", "timeline.settings.startTime", tl!("Start Time"), Some(hint));
    flyout(app, ui, t, opened, start_time_rows);
}

fn name_rows(app: &mut FilmcraftApp, ui: &mut Ui, column: Column) {
    let shown = app.ui.timeline.display.source_names;
    let hint = tl!("Clips take their name and label color from their item in the Project panel.");
    if switch_row(app, ui, column, "showSourceNames", tl!("Source Names and Labels"), Some(hint), shown).1 {
        app.ui.timeline.display.source_names = !shown;
    }
}

fn video_rows(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens, column: Column) {
    let thumbnails = app.ui.timeline.show_thumbnails;
    let (row, clicked) = switch_row(app, ui, column, "showThumbnails", tl!("Video Thumbnails"), None, thumbnails);
    if clicked {
        app.ui.timeline.show_thumbnails = !thumbnails;
    }
    let opened = Opener { key: "thumbnails", auto: "timeline.settings.thumbnailOptions", label: tl!("Video Thumbnail Options"), row, click: arrow_of(row) };
    flyout(app, ui, t, opened, |app, ui| {
        let t = Tokens::for_dark(app.ui.dark);
        ui.add_enabled_ui(app.ui.timeline.show_thumbnails, |ui| thumbnail_cards(app, ui, &t));
    });
    let names = app.ui.timeline.show_video_names;
    if switch_row(app, ui, column, "showVideoNames", tl!("Video Names"), None, names).1 {
        app.ui.timeline.show_video_names = !names;
    }
}

fn audio_rows(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens, column: Column) {
    let shown = app.ui.timeline.display;
    let waveforms = app.ui.timeline.show_waveforms;
    let hint = tl!("Draws the shape of the sound on audio clips.");
    let (row, clicked) = switch_row(app, ui, column, "showWaveforms", tl!("Audio Waveform"), Some(hint), waveforms);
    if clicked {
        app.ui.timeline.show_waveforms = !waveforms;
    }
    let opened = Opener { key: "waveforms", auto: "timeline.settings.waveformOptions", label: tl!("Audio Waveform Options"), row, click: arrow_of(row) };
    flyout(app, ui, t, opened, waveform_rows);
    let names = app.ui.timeline.show_audio_names;
    if switch_row(app, ui, column, "showAudioNames", tl!("Audio Names"), None, names).1 {
        app.ui.timeline.show_audio_names = !names;
    }
    let hint = tl!("Keeps the name bar on audio clips while their track is short.");
    if switch_row(app, ui, column, "showSmallTrackHeaders", tl!("Headers on Small Tracks"), Some(hint), shown.small_track_headers).1 {
        app.ui.timeline.display.small_track_headers = !shown.small_track_headers;
    }
    let hint = tl!("Shows the volume line and its keyframes on audio clips and tracks.");
    if switch_row(app, ui, column, "showAudioKeyframes", tl!("Audio Keyframes"), Some(hint), shown.audio_keyframes).1 {
        app.ui.timeline.display.audio_keyframes = !shown.audio_keyframes;
    }
    let hint = tl!("Marks audio clips as mono, stereo or surround.");
    if switch_row(app, ui, column, "showAudioTypeBadges", tl!("Audio Type Badges"), Some(hint), shown.audio_type_badges).1 {
        app.ui.timeline.display.audio_type_badges = !shown.audio_type_badges;
    }
}

fn waveform_rows(app: &mut FilmcraftApp, ui: &mut Ui) {
    let column = Column::of(ui, &[tl!("Rectified Audio Waveforms"), tl!("Logarithmic Waveform Scaling")]);
    let rectified = app.ui.timeline.rectified_waveforms;
    let hint = tl!("Draws waveforms upward from the bottom of the clip.");
    if switch_row(app, ui, column, "rectifiedWaveforms", tl!("Rectified Audio Waveforms"), Some(hint), rectified).1 {
        app.ui.timeline.rectified_waveforms = !rectified;
    }
    // the same setting as View ▸ Dynamic Audio Waveforms, which is the logarithmic scale
    let logarithmic = app.ui.extras.dynamic_waveforms;
    let hint = tl!("Draws quiet sounds taller, so they are easier to see.");
    if switch_row(app, ui, column, "logarithmicWaveforms", tl!("Logarithmic Waveform Scaling"), Some(hint), logarithmic).1 {
        app.ui.extras.dynamic_waveforms = !logarithmic;
    }
}

fn badge_rows(app: &mut FilmcraftApp, ui: &mut Ui, column: Column) {
    let shown = app.ui.timeline.display;
    let hint = tl!("Shows the markers that belong to a clip along its top.");
    if switch_row(app, ui, column, "showClipMarkers", tl!("Clip Markers"), Some(hint), shown.clip_markers).1 {
        app.ui.timeline.display.clip_markers = !shown.clip_markers;
    }
    let duplicates = app.session.state.show_duplicate_frame_markers;
    let hint = tl!("Marks clips that use the same frames as another clip.");
    if switch_row(app, ui, column, "showDuplicateFrameMarkers", tl!("Duplicate Frame Markers"), Some(hint), duplicates).1 {
        run(app, "sequence.showDuplicateFrameMarkers", json!({"on": !duplicates}));
    }
    let through = app.session.state.show_through_edits;
    let hint = tl!("Marks cuts where the same footage carries straight on.");
    if switch_row(app, ui, column, "showThroughEdits", tl!("Through Edits"), Some(hint), through).1 {
        run(app, "sequence.showThroughEdits", json!({"on": !through}));
    }
    let hint = tl!("Shows an fx badge on clips that have effects or changed motion.");
    if switch_row(app, ui, column, "showFxBadges", tl!("FX Badges"), Some(hint), shown.fx_badges).1 {
        app.ui.timeline.display.fx_badges = !shown.fx_badges;
    }
    let hint = tl!("Marks clips that have a proxy, a lighter copy for smoother editing.");
    if switch_row(app, ui, column, "showProxyBadges", tl!("Proxy Badges"), Some(hint), shown.proxy_badges).1 {
        app.ui.timeline.display.proxy_badges = !shown.proxy_badges;
    }
}

/// A centred row that opens a window of more settings, with a question mark when there is something to explain.
fn title_row<'a>(ui: &mut Ui, t: &Tokens, key: &'static str, auto: &'a str, title: &'a str, hint: Option<&str>) -> Opener<'a> {
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, ROW_H), Sense::hover());
    let words = ui.painter().text(row.center(), Align2::CENTER_CENTER, title, Tokens::ui(11.5), t.text);
    if let Some(hint) = hint {
        setting_hint_after(ui, words.right(), row.center().y, hint);
    }
    Opener { key, auto, label: title, row, click: row }
}

/// The part of a switch row with more settings that a click opens them from: its arrow.
fn arrow_of(row: Rect) -> Rect {
    Rect::from_min_max(pos2(row.right() - 18.0, row.top()), row.right_bottom())
}

/// Which thumbnails a video clip shows, as three cards, each with a little clip that has its pictures where the choice
/// puts them. The chosen card is framed in the accent colour, which fades across as the choice changes.
fn thumbnail_cards(app: &mut FilmcraftApp, ui: &mut Ui, t: &Tokens) {
    const CARD: Vec2 = Vec2::new(86.0, 42.0);
    const GAP: f32 = 6.0;
    const FRAMES: usize = 5;
    let (row, _) = ui.allocate_exact_size(vec2(FLYOUT_W, CARD.y + 8.0), Sense::hover());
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
fn track_rows(app: &mut FilmcraftApp, ui: &mut Ui, column: Column) {
    let captions = super::super::model::captions_shown(app);
    let hint = tl!("Shows the captions track, adding one if the sequence has none.");
    if switch_row(app, ui, column, "captionsTrack", tl!("Captions Track"), Some(hint), captions).1 {
        if captions {
            app.session.state.timeline_ui.captions_hidden = true;
        } else {
            super::super::model::show_captions(app);
        }
        app.session.project_view_changed();
    }
    let mix = app.session.state.timeline_ui.mix_track_shown;
    let hint = tl!("Shows the row with the volume of the whole mix under the audio tracks.");
    if switch_row(app, ui, column, "mixTrack", tl!("Mix Track"), Some(hint), mix).1 {
        app.session.state.timeline_ui.set_mix_track_shown(!mix);
        app.session.project_view_changed();
    }
}

/// The room left after a column's widest label: its question mark's.
const TRAIL: f32 = 20.0;

/// The widths a column of switches is centred by: its widest label's and its labels' mean. With an `inset` the column
/// stands that far from the left edge instead.
#[derive(Clone, Copy)]
struct Column {
    widest: f32,
    mean: f32,
    inset: Option<f32>,
}

impl Column {
    fn of(ui: &Ui, labels: &[&str]) -> Column {
        let widths: Vec<f32> = labels.iter().map(|label| ui.painter().layout_no_wrap((*label).to_owned(), Tokens::ui(11.5), Color32::WHITE).size().x).collect();
        Column { widest: widths.iter().copied().fold(0.0, f32::max), mean: widths.iter().sum::<f32>() / widths.len().max(1) as f32, inset: None }
    }

    /// Where the switch of the column's `row` starts ([`column_x`]).
    fn x(self, row: Rect) -> f32 {
        self.inset.map_or_else(|| column_x(row, self.widest, self.mean, TRAIL), |inset| row.left() + inset)
    }
}

/// A switch and its label, the switch in its column, with a question mark after the label when there is something to
/// explain. The row, and whether it was clicked.
fn switch_row(app: &mut FilmcraftApp, ui: &mut Ui, column: Column, key: &str, label: &str, hint: Option<&str>, on: bool) -> (Rect, bool) {
    let t = Tokens::for_dark(app.ui.dark);
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let id = egui::Id::unique(("timeline-settings-switch", key));
    let galley = ui.painter().layout_no_wrap(label.to_owned(), Tokens::ui(11.5), t.text);
    let x = column.x(row);
    let switch = Rect::from_min_size(pos2(x, row.center().y - 8.0), vec2(SWITCH_W, 16.0));
    let at = pos2(x + SWITCH_W + SWITCH_GAP, row.center().y - galley.size().y / 2.0);
    let words = ui.interact(Rect::from_min_size(at, galley.size()), id.with("label"), Sense::click());
    if let Some(hint) = hint {
        setting_hint_after(ui, at.x + galley.size().x, row.center().y, hint);
    }
    ui.painter().galley(at, galley, t.text);
    let response = pill_switch(ui, switch, on, &t, id, label);
    app.auto.add(&format!("timeline.settings.{key}"), switch, label);
    (row, response.clicked() || words.clicked())
}

/// A setting that is not made yet: its switch is grey and takes no click.
fn incomplete_row(app: &mut FilmcraftApp, ui: &mut Ui, column: Column, key: &str, label: &str, hint: &str) {
    let t = Tokens::for_dark(app.ui.dark);
    let width = ui.available_width();
    let (row, response) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, false, false, label));
    let x = column.x(row);
    let switch = Rect::from_min_size(pos2(x, row.center().y - 8.0), vec2(SWITCH_W, 16.0));
    ui.painter().rect_filled(switch, 8.0, Color32::from_gray(70));
    ui.painter().circle_filled(pos2(switch.min.x + 8.0, switch.center().y), 5.0, Color32::from_gray(140));
    let at = pos2(x + SWITCH_W + SWITCH_GAP, row.center().y);
    let words = ui.painter().text(at, Align2::LEFT_CENTER, label, Tokens::ui(11.5), t.text_faint);
    setting_hint_after(ui, words.right(), row.center().y, hint);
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
    // typing in the window, or dragging its Start Time, holds it wherever the pointer goes
    let typing = ctx.text_edit_focused() || ctx.is_being_dragged(start_time_id());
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
    let (row, _) = ui.allocate_exact_size(vec2(FLYOUT_W, ROW_H - 6.0), Sense::hover());
    ui.painter().text(row.center(), Align2::CENTER_CENTER, tl!("Start Time"), Tokens::ui(11.5), t.text);
    let (row, _) = ui.allocate_exact_size(vec2(FLYOUT_W, ROW_H - 4.0), Sense::hover());
    let field = Rect::from_center_size(row.center(), vec2(130.0, 22.0));
    start_time_field(app, ui, field, StartTime { item, format, rate, from_first, negatives });
    let column = Column::of(ui, &[tl!("Set as Default for Future Sequences"), tl!("Set by First Clip"), tl!("Negatives")]);
    for (on, label, key, hint) in [
        (default, tl!("Set as Default for Future Sequences"), "default", tl!("New sequences start at this time too.")),
        (from_first, tl!("Set by First Clip"), "fromFirstClip", tl!("Takes the time recorded in the first clip's footage.")),
        (negatives, tl!("Negatives"), "negatives", tl!("Lets the start time be before zero.")),
    ] {
        if switch_row(app, ui, column, &format!("startTime.{key}"), label, Some(hint), on).1 {
            run(app, "sequence.startTimeOptions", json!({key: !on}));
        }
    }
}

fn start_time_id() -> egui::Id {
    egui::Id::unique("timeline-start-time-field")
}

/// What the Start Time's field shows and may be changed to.
struct StartTime {
    item: filmcraft_project::ItemId,
    format: craft::timeline::TimeFormat,
    rate: filmcraft_time::FrameRate,
    from_first: bool,
    negatives: bool,
}

/// The Start Time's timecode in `field`: a drag changes it, a frame per point and ten with Shift, as one undo step, and
/// a click types it (Enter or a click away commits, Esc cancels). Greyed out while the first clip sets it.
fn start_time_field(app: &mut FilmcraftApp, ui: &mut Ui, field: Rect, start: StartTime) {
    use craft::timeline::{format_time, parse_time};
    use filmcraft_time::Tick;
    let StartTime { item, format, rate, from_first, negatives } = start;
    let t = Tokens::for_dark(app.ui.dark);
    let ctx = ui.ctx().clone();
    let id = start_time_id();
    let (edit_id, text_key, drag_key) = (id.with("edit"), id.with("text"), id.with("drag"));
    let shown = format_time(rate.tick_of(app.session.start_frame(item)), &format);
    let color = if from_first { t.text_faint } else { Color32::WHITE };
    ui.painter().rect_filled(field, 3.0, Color32::from_gray(16));
    app.auto.add("timeline.settings.startTime.field", field, tl!("Start Time"));
    let mut typed = ctx.data(|d| d.get_temp::<String>(text_key)).filter(|_| !from_first);
    let mut fresh = false;
    if typed.is_none() {
        let sense = if from_first { Sense::hover() } else { Sense::click_and_drag() };
        let response = ui.interact(field, id, sense);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, !from_first, format!("{} {shown}", tl!("Start Time"))));
        if !from_first && (response.hovered() || response.dragged()) {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if response.drag_started() {
            // when the drag began names its undo step; then the part of a frame still owed
            let began = ctx.input(|i| i.time);
            ctx.data_mut(|d| d.insert_temp(drag_key, (began, 0.0_f32)));
        }
        if response.dragged()
            && let Some((began, owed)) = ctx.data(|d| d.get_temp::<(f64, f32)>(drag_key))
        {
            let speed = if ctx.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
            let owed = owed + response.drag_delta().x * speed;
            let frames = owed.trunc();
            ctx.data_mut(|d| d.insert_temp(drag_key, (began, owed - frames)));
            if frames != 0.0 {
                // a day either way is as far as a timecode goes
                let day = rate.frame_at(Tick::from_seconds_f64(86_400.0));
                let least = if negatives { -day } else { 0 };
                let frame = app.session.start_frame(item).saturating_add(frames as i64).clamp(least, day);
                run(app, "sequence.setStartTime", json!({"frame": frame, "merge": format!("drag-{began}")}));
            }
        }
        if response.clicked() && !from_first {
            typed = Some(shown.clone());
            fresh = true;
            ctx.memory_mut(|m| m.request_focus(edit_id));
        }
    }
    let Some(mut text) = typed else {
        let now = format_time(rate.tick_of(app.session.start_frame(item)), &format);
        ui.painter().text(field.center(), Align2::CENTER_CENTER, now, Tokens::ui(12.0), color);
        return;
    };
    let edit = egui::TextEdit::singleline(&mut text).id(edit_id).frame(egui::Frame::NONE).font(Tokens::ui(12.0)).text_color(color).align(Align2::CENTER_CENTER);
    let response = ui.put(field, edit);
    if fresh && let Some(mut state) = egui::text_edit::TextEditState::load(&ctx, edit_id) {
        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(&ctx, edit_id);
    }
    if fresh || response.has_focus() {
        ctx.data_mut(|d| d.insert_temp(text_key, text));
        return;
    }
    ctx.data_mut(|d| d.remove_temp::<String>(text_key));
    if text == shown || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return;
    }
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
