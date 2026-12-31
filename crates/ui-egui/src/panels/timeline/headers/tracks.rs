//! One track's header in the column FilmCraft draws: its buttons in the Classic, Compact and Ultra Compact looks, its
//! colour strip, and the Ultra Compact drop-down.

use craft::behavior::IconId;
use craft::behavior::overlay::{Align, Side};
use craft::theme::variant::Tone;
use craft::timeline::TrackKind;
use craft::timeline::ui::TrackSwitch;
use craft::ui::buttons::ControlPlace;
use craft::ui::contract::overlay::{Anchor, Place};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::menu::{Menu, MenuIcons, MenuItem};
use craft::ui::popover::Popover;
use craft::ui::primitives::{Glyph, IconSpec, paint_icon};
use craft::ui::runtime::env::Env;
use craft::ui::style::{DataColor, UiTokens};
use craft::ui::text::{FieldLook, NumberField, NumberFit};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use filmcraft_project::mixer::{FADER_MAX_DB, FADER_MIN_DB, LANE_VOLUME};
use filmcraft_project::{Label, Sequence, StripColor, TrackId};
use serde_json::json;

use super::keys::Keys;
use super::layout::{self, Look, Part, shows};
use super::{Act, CORNER, Column, Drawn, ICON, Row, SPLIT_W, STRIP_LEAD, caption_color, control, icon, tile, tile_colors};
use crate::FilmcraftApp;
use crate::panels::meters::{level_colour, level_fill};
use crate::panels::timeline::scrollbars::{StripChange, StripClick, Tokens, hex_color, parse_hex_color, strip_picker};

/// What a track's switches show; a switch taken off the headers is none.
pub(super) struct Switches {
    pub label: String,
    name: Option<String>,
    color: Option<Color32>,
    locked: Option<bool>,
    sync: Option<bool>,
    output: Option<bool>,
    muted: Option<bool>,
    solo: Option<bool>,
    targeted: Option<bool>,
    patched: Option<bool>,
    recording: Option<bool>,
    armed: Option<bool>,
    volume: Option<f64>,
    keys: Option<Keys>,
    meter: Option<[Channel; 2]>,
}

/// A channel of the track's meter: its level and its peak, in decibels.
pub(super) type Channel = (f32, f32);

impl Switches {
    /// The track's name, when the headers carry it.
    pub(super) fn name(&self) -> &str {
        self.name.as_deref().unwrap_or_default()
    }
}

/// What a meter shows where no track plays into it: the window's picture and its button editor.
pub(super) const SAMPLE_LEVELS: [Channel; 2] = [(-14.0, -9.0), (-20.0, -13.0)];

pub(super) fn label_color(app: &FilmcraftApp, label: Label) -> Color32 {
    let c = crate::panels::labels::rgba(&app.session.prefs.labels, label, None);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(c.r), byte(c.g), byte(c.b))
}

/// What the colour strip of `track` shows, from its label's colour and what was set on the strip: the colour, if it has
/// one, and its opacity in percent.
fn strip_color(app: &FilmcraftApp, track: u64, label: Option<Color32>) -> (Option<Color32>, u8) {
    let Some(set) = app.session.state.timeline_ui.strip_colors.get(&track) else {
        return (label, StripColor::DEFAULT_OPACITY);
    };
    let own = (!set.color.is_empty()).then(|| parse_hex_color(&set.color, Color32::GRAY));
    (own.or(label), set.opacity)
}

/// What fills the whole of `track`, header and lane, once its strip's picker has been used: the strip's colour at its
/// opacity. It stays while the strip itself is taken off the headers.
pub(in crate::panels::timeline) fn track_fill(app: &FilmcraftApp, track: &filmcraft_project::Track) -> Option<Color32> {
    app.session.state.timeline_ui.strip_colors.get(&track.id.0)?;
    let (color, opacity) = strip_color(app, track.id.0, track.label.map(|label| label_color(app, label)));
    color.map(|color| faded(color, opacity))
}

/// `color` as the strip paints it at `opacity` percent.
fn faded(color: Color32, opacity: u8) -> Color32 {
    let alpha = (f32::from(opacity.min(100)) * 2.55).round() as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// The switches of a track of `kind` with the label, name and colour given, each at rest, less what was taken off the
/// headers.
fn switches_of(app: &FilmcraftApp, kind: TrackKind, label: String, name: String, color: Option<Color32>) -> Switches {
    let has = |part: Part| layout::present(app, part, kind);
    Switches {
        label,
        name: has(Part::Name).then_some(name),
        color: color.filter(|_| shows(app, Part::ColorStrip)),
        locked: has(Part::Lock).then_some(false),
        sync: has(Part::SyncLock).then_some(true),
        output: has(Part::Output).then_some(true),
        muted: has(Part::Mute).then_some(false),
        solo: has(Part::Solo).then_some(false),
        targeted: has(Part::Target).then_some(true),
        patched: has(Part::SourcePatch).then_some(true),
        recording: has(Part::Voiceover).then_some(false),
        armed: has(Part::Record).then_some(false),
        volume: has(Part::Volume).then_some(0.0),
        keys: has(Part::Keyframes).then(Keys::default),
        meter: has(Part::Meter).then_some(SAMPLE_LEVELS),
    }
}

/// The sample track of `kind` in the window's picture.
pub(super) fn sample(app: &FilmcraftApp, kind: TrackKind) -> Switches {
    let (label, name, color) = match kind {
        TrackKind::Video => ("V1", tl!("Video 1"), Some(label_color(app, Label::ALL[0]))),
        TrackKind::Caption => ("C1", tl!("Subtitles"), None),
        _ => ("A1", tl!("Audio 1"), Some(label_color(app, Label::ALL[1]))),
    };
    switches_of(app, kind, label.to_owned(), name.to_owned(), color.map(|color| faded(color, StripColor::DEFAULT_OPACITY)))
}

/// The switches of the sequence's track in `row`.
pub(super) fn switches(app: &FilmcraftApp, seq: &Sequence, row: Row) -> Option<Switches> {
    let id = TrackId(row.track);
    if let Some(at) = seq.caption_tracks.iter().position(|t| t.id == id) {
        let track = &seq.caption_tracks[at];
        let mut s = switches_of(app, TrackKind::Caption, format!("C{}", at + 1), track.name.clone(), None);
        s.locked = s.locked.map(|_| track.locked);
        s.output = s.output.map(|_| track.enabled);
        return Some(s);
    }
    let track = seq.track(id)?;
    let targeting = app.session.targeting();
    let dest = if row.kind == TrackKind::Video { targeting.video_dest } else { targeting.audio_dest };
    let (color, opacity) = strip_color(app, id.0, track.label.map(|label| label_color(app, label)));
    let color = color.map(|color| faded(color, opacity));
    let mut s = switches_of(app, row.kind, super::super::model::track_label(seq, id)?, track.name.clone(), color);
    s.locked = s.locked.map(|_| track.locked);
    s.sync = s.sync.map(|_| track.sync_lock);
    s.output = s.output.map(|_| track.enabled);
    s.muted = s.muted.map(|_| track.muted);
    s.solo = s.solo.map(|_| track.solo);
    s.targeted = s.targeted.map(|_| targeting.targeted.contains(&id));
    s.patched = s.patched.map(|_| dest == Some(id));
    s.recording = s.recording.map(|_| crate::panels::voiceover::track_action(app, id).and_then(|a| a.on) == Some(true));
    s.armed = s.armed.map(|_| track.mixer.record_arm);
    s.volume = s.volume.map(|_| {
        let live = app.session.previews.live.get(id, LANE_VOLUME).map(|o| o.value);
        live.unwrap_or_else(|| track.lane_value(LANE_VOLUME, app.session.playhead())).max(FADER_MIN_DB)
    });
    s.keys = s.keys.map(|_| super::keys::keys(app, seq, id, row.kind));
    s.meter = s.meter.map(|_| {
        let levels = crate::panels::meters::levels(app, id.0);
        let channel = |at: usize| levels.get(at).or_else(|| levels.first()).map_or((-90.0, -90.0), |l| (l.level, l.peak));
        [channel(0), channel(1)]
    });
    Some(s)
}

/// A switch in `rect` that a click toggles, and that a drag across the same switch of other tracks sets alike. The new
/// value, when one is asked for.
fn toggled(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, id: &str, rect: Rect, label: &str, (part, on): (Part, bool)) -> Option<bool> {
    let response = control(app, ui, c, id, (rect, rect), label, Some(on))?;
    if response.drag_started_by(egui::PointerButton::Primary) {
        app.tl.headers.sweep = Some((part, !on));
        return Some(!on);
    }
    if let Some((swept, value)) = app.tl.headers.sweep
        && swept == part
        && value != on
        && ui.ctx().input(|i| i.pointer.primary_down() && i.pointer.latest_pos().is_some_and(|p| rect.contains(p)))
    {
        return Some(value);
    }
    response.clicked().then_some(!on)
}

/// The square the icon of a button in `cell` takes.
fn inner(cell: Rect) -> Rect {
    Rect::from_center_size(cell.center(), Vec2::splat(cell.height().min(ICON)))
}

/// Draws the button `part` of a track in `cell` and takes its clicks.
fn button(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, (part, cell): (Part, Rect), out: &mut Drawn) {
    let painter = ui.painter().clone();
    let t = Tokens::for_dark(app.ui.dark);
    let id = format!("timeline.track.{}.{}", s.label, automation_part(part));
    // what the button shows while it has a two-way switch: its state, the switch it asks for and its name
    let toggle = match part {
        Part::SourcePatch => s.patched.map(|on| {
            if on {
                tile(&painter, cell, &s.label, (t.accent, Color32::WHITE));
            }
            (on, TrackSwitch::SourcePatch, tl!("Source patch"))
        }),
        Part::Lock => s.locked.map(|on| {
            icon(ui, &painter, inner(cell), if on { "lock" } else { "track_lock_open" }, true);
            (on, TrackSwitch::Locked, tl!("Toggle Track Lock"))
        }),
        Part::SyncLock => s.sync.map(|on| {
            paint_sync(&painter, inner(cell), if on { t.text } else { t.text.gamma_multiply(0.4) });
            (on, TrackSwitch::SyncLock, tl!("Toggle Sync Lock"))
        }),
        Part::Output => s.output.map(|on| {
            icon(ui, &painter, inner(cell), if on { "eye" } else { "eye_off" }, true);
            (on, TrackSwitch::Enabled, tl!("Toggle Track Output"))
        }),
        Part::Mute => s.muted.map(|on| {
            tile(&painter, cell, "M", tile_colors(ui, on.then_some(Tone::Good)));
            (on, TrackSwitch::Muted, tl!("Mute Track"))
        }),
        Part::Solo => s.solo.map(|on| {
            tile(&painter, cell, "S", tile_colors(ui, on.then_some(Tone::Warn)));
            (on, TrackSwitch::Solo, tl!("Solo Track"))
        }),
        _ => None,
    };
    if let Some((on, switch, label)) = toggle {
        out.spots.push((part, cell));
        if let Some(value) = toggled(app, ui, c, &id, cell, label, (part, on)) {
            out.acts.push(Act::Switch(row.track, switch, value));
        }
        return;
    }
    match part {
        Part::Voiceover => microphone(app, ui, c, s, row, cell, out),
        Part::Record => {
            if let Some(on) = s.armed {
                tile(&painter, cell, "R", tile_colors(ui, on.then_some(Tone::Bad)));
                out.spots.push((part, cell));
                if control(app, ui, c, &id, (cell, cell), Part::Record.label(), Some(on)).is_some_and(|r| r.clicked()) {
                    out.acts.push(Act::Arm(row.track, !on));
                }
            }
        }
        Part::Volume => {
            if let Some(db) = s.volume {
                out.spots.push((part, cell));
                volume(app, ui, c, &id, row.track, db, cell);
            }
        }
        Part::Keyframes => {
            if let Some(keys) = &s.keys {
                out.spots.push((part, cell));
                keyframes(app, ui, c, &id, keys, cell, out);
            }
        }
        Part::Meter => {
            if let Some(levels) = s.meter {
                paint_meter(&painter, cell, levels);
                out.spots.push((part, cell));
                if c.live {
                    app.auto.add(&id, cell, Part::Meter.label());
                    ui.interact(cell, egui::Id::unique(("timeline-header", &id)), Sense::hover()).on_hover_text(Part::Meter.label());
                }
            }
        }
        Part::Name => {
            if let Some(name) = &s.name {
                let rect = painter.with_clip_rect(cell.intersect(painter.clip_rect())).text(
                    cell.left_center() + vec2(1.0, 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(11.0),
                    t.text_dim,
                );
                out.spots.push((part, rect));
            }
        }
        _ => {}
    }
}

/// The last part of a button's automation id, as the widget's own headers name theirs.
fn automation_part(part: Part) -> &'static str {
    match part {
        Part::Output => "enabled",
        other => other.key(),
    }
}

fn microphone(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, cell: Rect, out: &mut Drawn) {
    let Some(on) = s.recording else { return };
    let painter = ui.painter().clone();
    if on {
        painter.rect_filled(cell, CORNER, tile_colors(ui, Some(Tone::Bad)).0);
    }
    icon(ui, &painter, inner(cell), "track_mic", true);
    out.spots.push((Part::Voiceover, cell));
    let id = format!("timeline.track.{}.voiceover", s.label);
    if let Some(r) = control(app, ui, c, &id, (cell, cell), tl!("Voice-over Record"), Some(on)) {
        if r.clicked() {
            out.acts.push(Act::Voice(row.track));
        }
        if r.secondary_clicked() {
            out.acts.push(Act::VoiceSettings);
        }
    }
}

/// The track's volume as a number that is dragged or typed, as the Mix row's, in the middle of its place. The Classic
/// look says what it counts in; the narrower ones leave that out.
fn volume(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, id: &str, track: u64, db: f64, cell: Rect) {
    let t = Tokens::for_dark(app.ui.dark);
    let classic = layout::look(app) == Look::Classic;
    if !c.live {
        let text = if classic { format!("{db:.1} dB") } else { format!("{db:.1}") };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), t.hot_text);
        return;
    }
    // the field is only as wide as the value it shows, so centring the field centres the value; how wide that came out
    // is kept from the last pass
    let key = egui::Id::unique(("timeline-header-volume-width", track));
    let wide = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(cell.width());
    let field = Rect::from_center_size(cell.center(), vec2(wide, 22.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field).id_salt(("timeline-header-volume", track)));
    child.set_clip_rect(child.clip_rect().intersect(field.expand2(vec2(2.0, 0.0))));
    let mut out = None;
    craft::ui::runtime::env::with_env(
        &mut child,
        // a rack's field keeps next to no padding round its value, which leaves the room to the number
        |scope| {
            scope.values.set(ControlPlace::Rack);
        },
        |ui| {
            let number = NumberField::new(tl!("Track Volume"), Bind::given(Some(db)))
                .look(FieldLook::Inline)
                .fit(NumberFit::Value)
                .range(FADER_MIN_DB..=FADER_MAX_DB)
                .step(0.1)
                .automation_key(id.to_owned());
            let number = if classic { number.unit("dB") } else { number };
            out = Some(number.show(ui));
        },
    );
    let Some(out) = out else { return };
    let drawn = out.edit.response.rect.width();
    if (drawn - wide).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key, drawn));
        ui.ctx().request_repaint();
    }
    for event in out.edit.events.filter_map(|db| db.map(|db| db as f32)) {
        super::super::edits::strip_volume(app, &json!(track), &event);
    }
}

/// A keyframe button's mark: -1 the previous keyframe, 0 the diamond (filled while one stands here), 1 the next.
fn keyframe_mark(painter: &Painter, at: Pos2, which: i8, filled: bool, color: Color32) {
    if which == 0 {
        let points = vec![at + vec2(0.0, -4.5), at + vec2(4.5, 0.0), at + vec2(0.0, 4.5), at + vec2(-4.5, 0.0)];
        let fill = if filled { color } else { Color32::TRANSPARENT };
        painter.add(egui::Shape::convex_polygon(points, fill, Stroke::new(1.2, color)));
    } else {
        let tip = at + vec2(3.0 * f32::from(which), 0.0);
        let back = -6.0 * f32::from(which);
        painter.add(egui::Shape::convex_polygon(vec![tip, tip + vec2(back, -4.0), tip + vec2(back, 4.0)], color, Stroke::NONE));
    }
}

/// The previous keyframe, add or remove keyframe and next keyframe buttons, sharing `cell`.
fn keyframes(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, id: &str, keys: &Keys, cell: Rect, out: &mut Drawn) {
    let t = Tokens::for_dark(app.ui.dark);
    let painter = ui.painter().clone();
    let wide = cell.width() / 3.0;
    let buttons = [
        (-1, "previous", tl!("Previous Keyframe"), keys.previous.map(Act::Jump)),
        (0, "toggle", tl!("Add/Remove Keyframe"), keys.target.clone().map(|target| Act::Key(target, keys.here))),
        (1, "next", tl!("Next Keyframe"), keys.next.map(Act::Jump)),
    ];
    for (at, (which, name, label, act)) in buttons.into_iter().enumerate() {
        let rect = Rect::from_min_size(pos2(cell.left() + at as f32 * wide, cell.top()), vec2(wide, cell.height()));
        let color = if !c.live || act.is_some() { t.text } else { t.text.gamma_multiply(0.35) };
        keyframe_mark(&painter, rect.center(), which, which == 0 && keys.here, if which == 0 && keys.here { t.accent } else { color });
        if control(app, ui, c, &format!("{id}.{name}"), (rect, rect), label, None).is_some_and(|r| r.clicked())
            && let Some(act) = act
        {
            out.acts.push(act);
        }
    }
}

/// The sync lock mark: two tracks, one above the other, joined at their right ends.
pub(super) fn paint_sync(painter: &Painter, rect: Rect, color: Color32) {
    // drawn on a 19 by 14 grid, scaled to the square it is given
    let scale = rect.width() * 0.88 / 19.0;
    let origin = rect.center() - vec2(9.5, 7.0) * scale;
    let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
    for top in [0.0, 8.0] {
        let track = Rect::from_min_max(at(0.0, top), at(13.0, top + 6.0));
        painter.rect_stroke(track, 1.0, Stroke::new((1.8 * scale).max(1.0), color), StrokeKind::Inside);
    }
    for (from, to) in [((13.0, 1.5), (19.0, 4.5)), ((16.0, 4.5), (19.0, 9.5)), ((13.0, 9.5), (19.0, 12.5))] {
        painter.rect_filled(Rect::from_min_max(at(from.0, from.1), at(to.0, to.1)), 0.0, color);
    }
}

/// The volume mark: bars that rise to the right.
pub(super) fn paint_bars(painter: &Painter, rect: Rect, color: Color32) {
    let scale = rect.width() / 18.0;
    let origin = rect.center() - vec2(9.0, 8.0) * scale;
    for (at, high) in [2.0, 4.0, 6.0, 9.0, 12.0, 16.0].into_iter().enumerate() {
        let left = origin.x + at as f32 * 3.1 * scale;
        let bar = Rect::from_min_max(pos2(left, origin.y + (16.0 - high) * scale), pos2(left + 2.0 * scale, origin.y + 16.0 * scale));
        painter.rect_filled(bar, 0.0, color);
    }
}

/// A level meter on its side in `rect`: the left channel over the right, filled from the left up to the level, with a
/// mark at the peak, which stands at the start while there is no sound.
pub(super) fn paint_meter(painter: &Painter, rect: Rect, levels: [Channel; 2]) {
    const FLOOR: f32 = -60.0;
    let high = ((rect.height() - 1.0) / 2.0).clamp(2.0, 6.0);
    let top = rect.center().y - high - 0.5;
    let at = |db: f32| rect.left() + rect.width() * ((db - FLOOR) / -FLOOR).clamp(0.0, 1.0);
    for (channel, (level, peak)) in levels.into_iter().enumerate() {
        let bar = Rect::from_min_size(pos2(rect.left(), top + channel as f32 * (high + 1.0)), vec2(rect.width(), high));
        painter.rect_filled(bar, 0.0, Color32::from_white_alpha(30));
        painter.add(level_fill(FLOOR, level, |db| [pos2(at(db), bar.top()), pos2(at(db), bar.bottom())]));
        let x = (at(peak) - 1.0).max(bar.left());
        // yellow, and redder as the peak nears full scale
        painter.rect_filled(bar.with_min_x(x).with_max_x(x + 1.5), 0.0, level_colour(peak.max(-3.0)));
    }
}

/// A narrowed column's track button: the left half is the source patch, the right half the targeting switch, each lit
/// while on. With one of the two taken off the headers, the other has the whole button.
fn split_button(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, rect: Rect, s: &Switches, track: u64, out: &mut Drawn) {
    let t = Tokens::for_dark(app.ui.dark);
    let painter = ui.painter().clone();
    let halves: Vec<(Part, TrackSwitch, bool)> = [(Part::SourcePatch, TrackSwitch::SourcePatch, s.patched), (Part::Target, TrackSwitch::Targeted, s.targeted)]
        .into_iter()
        .filter_map(|(part, switch, on)| Some((part, switch, on?)))
        .collect();
    let off = tile_colors(ui, None);
    if halves.is_empty() {
        tile(&painter, rect, &s.label, off);
        return;
    }
    let wide = rect.width() / halves.len() as f32;
    let font = FontId::proportional((rect.height() - 2.0).clamp(7.0, 11.0));
    let half_of = |at: usize| Rect::from_min_size(pos2(rect.left() + at as f32 * wide, rect.top()), vec2(wide, rect.height()));
    for (at, (part, _, on)) in halves.iter().copied().enumerate() {
        // the whole button, showing through this half of it only
        painter.with_clip_rect(half_of(at).intersect(painter.clip_rect())).rect_filled(rect, CORNER, if on { t.accent } else { off.0 });
        out.spots.push((part, half_of(at)));
    }
    if halves.len() == 2 {
        // the halves are parted by a line above and below the label, and joined where the label crosses; a button too
        // short to show the line on both sides of the join has no join
        const JOIN: f32 = 16.0;
        const SHORTEST: f32 = 22.0;
        let x = painter.round_to_pixel_center(rect.center().x);
        let line = |top: f32, bottom: f32| Rect::from_x_y_ranges(x - 0.75..=x + 0.75, top..=bottom);
        painter.rect_filled(line(rect.top(), rect.bottom()), 0.0, t.panel_bg);
        if rect.height() >= SHORTEST {
            let middle = rect.center().y;
            // blue while both halves are on
            let join = if halves.iter().all(|&(_, _, on)| on) { t.accent } else { off.0 };
            painter.rect_filled(line(middle - JOIN / 2.0, middle + JOIN / 2.0), 0.0, join);
        }
    }
    let lit = halves.iter().any(|&(_, _, on)| on);
    painter.text(rect.center(), Align2::CENTER_CENTER, &s.label, font, if lit { Color32::WHITE } else { off.1 });
    for (at, (part, switch, on)) in halves.iter().copied().enumerate() {
        let label = if part == Part::SourcePatch { tl!("Source patch") } else { tl!("Toggle track targeting") };
        let id = format!("timeline.track.{}.{}", s.label, part.key());
        if let Some(value) = toggled(app, ui, c, &id, half_of(at), label, (part, on)) {
            out.acts.push(Act::Switch(track, switch, value));
        }
    }
}

/// The track colour strip at the column's left edge: a click on it opens its colour picker.
fn color_strip(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, out: &mut Drawn) {
    if !shows(app, Part::ColorStrip) {
        return;
    }
    let strip = Rect::from_min_max(pos2(c.left, row.top), pos2(c.left + 4.0, row.bottom));
    out.spots.push((Part::ColorStrip, strip.with_max_x(c.left + STRIP_LEAD)));
    if let Some(color) = s.color {
        ui.painter().rect_filled(strip, 0.0, color);
    }
    if !c.live || row.kind == TrackKind::Caption {
        return;
    }
    let label = tl!("Track color");
    let response = ui.interact(strip, egui::Id::unique(("timeline-header-color", row.track)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    app.auto.add_response(&format!("timeline.track.{}.color", s.label), &response, label);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(strip, 0.0, Color32::from_white_alpha(40));
    }
    let open = app.tl.headers.color_menu.is_some_and(|(track, ..)| track == row.track);
    let click = if response.clicked() && open {
        StripClick::Close
    } else if response.clicked() {
        StripClick::Open
    } else {
        StripClick::None
    };
    if click != StripClick::None {
        app.tl.headers.color_menu = Some((row.track, strip, click));
        ui.ctx().request_repaint();
    } else if open {
        // the strip may have moved under its picker
        app.tl.headers.color_menu = Some((row.track, strip, click));
    }
}

/// The open colour picker of a track's strip: what it changes is kept for the track.
pub(super) fn color_menu(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column) {
    let Some((track, strip, click)) = app.tl.headers.color_menu else { return };
    if !c.rows.iter().any(|row| row.track == track) {
        app.tl.headers.color_menu = None;
        return;
    }
    let label = app.session.active_sequence().and_then(|seq| seq.track(TrackId(track))).and_then(|t| t.label);
    let (color, opacity) = strip_color(app, track, label.map(|label| label_color(app, label)));
    let shown = color.unwrap_or(Color32::GRAY);
    let (open, changed) = strip_picker(ui, &mut app.auto, (track, strip), (shown, opacity), click);
    app.tl.headers.color_menu = open.then_some((track, strip, StripClick::None));
    let Some(change) = changed else { return };
    let strips = &mut app.session.state.timeline_ui.strip_colors;
    match change {
        StripChange::Set(color, opacity) => {
            // the opacity alone leaves the colour following the label
            let own = if color == hex_color(shown) { strips.get(&track).map(|set| set.color.clone()).unwrap_or_default() } else { color };
            strips.insert(track, StripColor { color: own, opacity });
        }
        StripChange::Reset => {
            strips.remove(&track);
        }
    }
    app.session.project_view_changed();
    // the lane was painted before the picker ran
    ui.ctx().request_repaint();
}

/// One track's header inside `shown`.
pub(super) fn track(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, shown: Rect, out: &mut Drawn) {
    let saved = ui.clip_rect();
    ui.set_clip_rect(saved.intersect(shown));
    color_strip(app, ui, c, s, row, out);
    match c.look {
        Look::Classic => classic(app, ui, c, s, row, out),
        Look::Compact => compact(app, ui, c, s, row, out),
        Look::Ultra => ultra(app, ui, c, s, row, out),
    }
    ui.set_clip_rect(saved);
}

fn classic(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, out: &mut Drawn) {
    let t = Tokens::for_dark(app.ui.dark);
    let painter = ui.painter().clone();
    let header = header_of(app, ui, c, s, row, Look::Classic);
    if row.kind == TrackKind::Caption {
        // the captions track's tag stands before its grid, and is no switch
        let at = pos2(c.left + layout::lead(app), (row.top + row.bottom) / 2.0 - super::BOX.y / 2.0);
        tile(&painter, Rect::from_min_size(at, vec2(24.0, super::BOX.y)), &s.label, (caption_color(ui), Color32::WHITE));
    } else if let Some(badge) = header.badge {
        let colors = if s.targeted == Some(true) { (t.accent, Color32::WHITE) } else { tile_colors(ui, None) };
        tile(&painter, badge, &s.label, colors);
        if let Some(on) = s.targeted {
            out.spots.push((Part::Target, badge));
            let id = format!("timeline.track.{}.target", s.label);
            if let Some(value) = toggled(app, ui, c, &id, badge, tl!("Toggle track targeting"), (Part::Target, on)) {
                out.acts.push(Act::Switch(row.track, TrackSwitch::Targeted, value));
            }
        }
    }
    for &(part, cell) in &header.cells {
        // an unpatched track's slot stays empty, and a click there still patches it
        button(app, ui, c, s, row, (part, cell), out);
    }
    out.header = Some(header);
}

/// The width of the track's name as its header writes it.
pub(super) fn name_width(ctx: &egui::Context, name: &str) -> f32 {
    ctx.fonts_mut(|fonts| fonts.layout_no_wrap(name.to_owned(), FontId::proportional(11.0), Color32::WHITE).size().x)
}

/// Where the buttons of a track's header stand in `look`.
fn header_of(app: &FilmcraftApp, ui: &Ui, c: &Column, s: &Switches, row: Row, look: Look) -> layout::Header {
    let grid = layout::grid(app, look, row.kind, c.width, name_width(ui.ctx(), s.name()));
    layout::lay(app, look, row.kind, (c.left, c.width), (row.top, row.bottom), &grid)
}

/// The track button of a narrowed column.
fn split_rect(app: &FilmcraftApp, c: &Column, row: Row) -> Rect {
    let left = c.left + layout::split_lead(app);
    Rect::from_min_max(pos2(left, row.top + 3.0), pos2(left + SPLIT_W, (row.bottom - 3.0).max(row.top + 4.0)))
}

fn narrowed_button(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, out: &mut Drawn) {
    let rect = split_rect(app, c, row);
    if row.kind == TrackKind::Caption {
        tile(ui.painter(), rect, &s.label, (caption_color(ui), Color32::WHITE));
    } else {
        split_button(app, ui, c, rect, s, row.track, out);
    }
}

fn compact(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, out: &mut Drawn) {
    narrowed_button(app, ui, c, s, row, out);
    let header = header_of(app, ui, c, s, row, Look::Compact);
    for &(part, cell) in &header.cells {
        button(app, ui, c, s, row, (part, cell), out);
    }
    out.header = Some(header);
}

fn ultra(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, out: &mut Drawn) {
    let t = Tokens::for_dark(app.ui.dark);
    narrowed_button(app, ui, c, s, row, out);
    // in the middle of the room between the track button and the column's edge, and larger the more of it there is
    let from = c.left + layout::split_lead(app) + SPLIT_W;
    let room = c.left + c.width - from;
    let more = ((room - 30.0) * 0.3).clamp(0.0, 12.0);
    let tall = row.bottom - row.top;
    let side = tall.clamp(10.0, 20.0);
    let height = (side + more * 0.6).min((tall - 4.0).max(side));
    let button = Rect::from_center_size(pos2(from + room / 2.0, (row.top + row.bottom) / 2.0), vec2(side + 2.0 + more, height));
    ui.painter().rect_filled(button, CORNER, tile_colors(ui, None).0);
    chevron(ui.painter(), button.center(), 1.0 + more / 24.0, t.text);
    if c.live {
        row_menu(app, ui, c, s, row, button, out);
        return;
    }
    // the window's picture opens the same drop-down, whose rows are picked and moved there
    let kind = row.kind;
    out.chevrons.push(button);
    let id = egui::Id::unique(("timeline-customize-chevron", &s.label));
    let response = ui.interact(button, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    app.auto.add_response(&format!("timeline.customizeHeaders.switches.{}", s.label), &response, tl!("Track switches"));
    if response.clicked() {
        app.tl.headers.clone_menu = (app.tl.headers.clone_menu != Some(kind)).then_some(kind);
        ui.ctx().request_repaint();
    }
    if app.tl.headers.clone_menu == Some(kind) {
        out.clone_menu = Some(button);
    }
}

/// A small downward mark: a drop-down.
fn chevron(painter: &Painter, at: Pos2, scale: f32, color: Color32) {
    let stroke = Stroke::new(1.3 * scale, color);
    painter.line_segment([at + vec2(-3.0, -1.5) * scale, at + vec2(0.0, 1.5) * scale], stroke);
    painter.line_segment([at + vec2(0.0, 1.5) * scale, at + vec2(3.0, -1.5) * scale], stroke);
}

/// The symbol of a button that has no icon of the set.
#[derive(Clone, Copy, PartialEq, Eq, Debug, craft::ui::contract::MemoProps)]
enum Mark {
    Source,
    Target,
    Sync,
    Mute,
    Solo,
    Record,
    Volume,
    Lock,
    Unlock,
    Eye,
    EyeOff,
    Microphone,
}

/// How far left of the menu's icon column a symbol of the drop-down is painted, so that it sits in the middle between
/// the menu's outer edge and its name.
const NUDGE: f32 = 2.0;

/// A symbol of the drop-down's rows, painted [`NUDGE`] left of where the menu puts it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, craft::ui::contract::MemoProps)]
struct Nudged(Mark);

impl Glyph for Nudged {
    fn paint(&self, painter: &Painter, tokens: &UiTokens, rect: Rect, color: Color32, mirrored: bool) {
        self.0.paint(painter, tokens, rect.translate(vec2(-NUDGE, 0.0)), color, mirrored);
    }
}

impl Glyph for Mark {
    fn paint(&self, painter: &Painter, tokens: &UiTokens, rect: Rect, color: Color32, _mirrored: bool) {
        let svg = |name: &'static str| {
            paint_icon(painter, tokens, craft::i18n::Direction::Ltr, rect, &IconSpec::svg(IconId::new(name)).data_color(DataColor::new(color)));
        };
        let letter = |text: &str| {
            painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(rect.height() * 0.9), color);
        };
        let square = rect.shrink(rect.height() * 0.12);
        let half = |half: Rect| {
            painter.rect_stroke(square, CORNER, Stroke::new(1.2, color), StrokeKind::Inside);
            painter.rect_filled(half, 1.0, color);
        };
        match self {
            Self::Source => half(square.with_max_x(square.center().x)),
            Self::Target => half(square.with_min_x(square.center().x)),
            Self::Sync => paint_sync(painter, rect, color),
            Self::Mute => letter("M"),
            Self::Solo => letter("S"),
            Self::Record => letter("R"),
            Self::Volume => paint_bars(painter, square, color),
            Self::Lock => svg("lock"),
            Self::Unlock => svg("track_lock_open"),
            Self::Eye => svg("eye"),
            Self::EyeOff => svg("eye_off"),
            Self::Microphone => svg("track_mic"),
        }
    }
}

/// What a row of the drop-down does.
#[derive(Clone)]
enum RowAct {
    Switch(TrackSwitch, bool),
    Voice,
    Arm(bool),
    Volume(f64),
}

/// A row of the drop-down: the button it stands for, whether it is on, what it says and what picking it does.
struct Entry {
    part: Part,
    on: Option<bool>,
    key: &'static str,
    label: &'static str,
    symbol: IconSpec<'static>,
    act: Option<RowAct>,
}

/// The rows of a track's drop-down, in the order the buttons are kept.
fn entries(app: &FilmcraftApp, s: &Switches) -> Vec<Entry> {
    let mark = |mark: &'static Nudged| IconSpec::glyph(mark);
    let mut rows = Vec::new();
    for part in layout::menu_order(app) {
        let mut row = |on: Option<bool>, key, label, symbol, act| rows.push(Entry { part, on, key, label, symbol, act });
        let mut switch = |value: Option<bool>, switch: TrackSwitch, label, symbol| {
            if let Some(on) = value {
                row(Some(on), automation_part(part), label, symbol, Some(RowAct::Switch(switch, !on)));
            }
        };
        match part {
            Part::SourcePatch => switch(s.patched, TrackSwitch::SourcePatch, tl!("Source patch"), mark(&Nudged(Mark::Source))),
            Part::Target => switch(s.targeted, TrackSwitch::Targeted, tl!("Track Targeting"), mark(&Nudged(Mark::Target))),
            Part::Lock => {
                switch(s.locked, TrackSwitch::Locked, tl!("Track Lock"), mark(if s.locked == Some(true) { &Nudged(Mark::Lock) } else { &Nudged(Mark::Unlock) }))
            }
            Part::SyncLock => switch(s.sync, TrackSwitch::SyncLock, tl!("Sync Lock"), mark(&Nudged(Mark::Sync))),
            Part::Output => switch(
                s.output,
                TrackSwitch::Enabled,
                tl!("Track Output"),
                mark(if s.output == Some(true) { &Nudged(Mark::Eye) } else { &Nudged(Mark::EyeOff) }),
            ),
            Part::Mute => switch(s.muted, TrackSwitch::Muted, tl!("Mute Track"), mark(&Nudged(Mark::Mute))),
            Part::Solo => switch(s.solo, TrackSwitch::Solo, tl!("Solo Track"), mark(&Nudged(Mark::Solo))),
            Part::Voiceover => {
                if let Some(on) = s.recording {
                    row(Some(on), "voiceover", tl!("Voice-over Record"), mark(&Nudged(Mark::Microphone)), Some(RowAct::Voice));
                }
            }
            Part::Record => {
                if let Some(on) = s.armed {
                    row(Some(on), "record", tl!("Enable Track for Recording"), mark(&Nudged(Mark::Record)), Some(RowAct::Arm(!on)));
                }
            }
            Part::Volume => {
                if let Some(db) = s.volume {
                    row(None, "volume", tl!("Track Volume"), mark(&Nudged(Mark::Volume)), Some(RowAct::Volume(db)));
                }
            }
            _ => {}
        }
    }
    rows
}

/// Draws a track's drop-down under `button`: a row does what it says.
fn menu(app: &mut FilmcraftApp, ui: &mut Ui, s: &Switches, (anchor, button): (&Response, Rect), track: u64, open: &mut bool) -> Option<RowAct> {
    let rows = entries(app, s);
    let lit = Env::of(ui).tokens.color.text.muted;
    let ink = Tokens::for_dark(app.ui.dark).text;
    let mut picked = None;
    let mut volumes = None;
    craft::ui::runtime::env::with_env(
        ui,
        |scope| {
            scope.values.set(MenuIcons::Shown);
        },
        |ui| {
            // a menu's own surface keeps a margin around its rows, so this is a menu's rows on a square surface of its own,
            // where the highlight reaches every edge, in a layer that behaves as a menu's
            let list = Popover::new(tl!("Track switches"), Bind::bound(open))
                .content_surface()
                .overlay(|_| craft::ui::menu::layer(false))
                .opened_by(anchor)
                .overlay(|o| o.place(Place::anchored(Anchor::Rect(button), Side::Below, Align::Start)));
            let _ = list.show(ui, |ui, _| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::ZERO).corner_radius(0.0).show(ui, |ui| {
                    Menu::inline(tl!("Track switches")).show(ui, |ui, _| {
                        for entry in &rows {
                            let id = format!("timeline.track.{}.{}", s.label, entry.key);
                            // the volume is changed in its row, by a number that is dragged or typed
                            if let Some(RowAct::Volume(db)) = &entry.act {
                                ui.horizontal(|ui| {
                                    let tokens = Env::of(ui).tokens.clone();
                                    let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 0.0);
                                    // the symbol, name and type size the list's other rows have
                                    let (room, _) = ui.allocate_exact_size(vec2(30.0, ICON), Sense::hover());
                                    let mark = Rect::from_center_size(pos2(room.left() + 17.2, room.center().y), Vec2::splat(ICON));
                                    paint_icon(ui.painter(), &tokens, craft::i18n::Direction::Ltr, mark, &entry.symbol);
                                    ui.spacing_mut().item_spacing.x = gap;
                                    ui.label(egui::RichText::new(entry.label).size(12.0).color(ink));
                                    let out = NumberField::new(tl!("Track Volume"), Bind::given(Some(*db)))
                                        .look(FieldLook::Inline)
                                        .range(FADER_MIN_DB..=FADER_MAX_DB)
                                        .step(0.1)
                                        .unit("dB")
                                        .automation_key(id.clone())
                                        .show(ui);
                                    volumes = Some(out.edit.events.filter_map(|db| db.map(|db| db as f32)));
                                });
                                continue;
                            }
                            let item = MenuItem::new(entry.label.to_owned()).icon(entry.symbol.clone()).automation_key(id);
                            let item = if entry.on == Some(true) { item.tint(lit) } else { item };
                            let ran = item.show(ui);
                            if let Some(on) = entry.on {
                                ran.response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, entry.label));
                            }
                            if ran.ran {
                                picked = entry.act.clone();
                            }
                        }
                    });
                });
            });
        },
    );
    if let Some(events) = volumes {
        for event in events {
            super::super::edits::strip_volume(app, &json!(track), &event);
        }
    }
    picked
}

/// The drop-down of an Ultra Compact track: every button the track has, each by its symbol, on a lighter grey while on.
fn row_menu(app: &mut FilmcraftApp, ui: &mut Ui, c: &Column, s: &Switches, row: Row, button: Rect, out: &mut Drawn) {
    let track = row.track;
    let key = format!("timeline.track.{}.switches", s.label);
    let Some(response) = control(app, ui, c, &key, (button, button), tl!("Track switches"), None) else { return };
    if app.tl.headers.row_menu.is_some_and(|(open, _)| open == track) {
        let mut open = true;
        let picked = menu(app, ui, s, (&response, button), track, &mut open);
        if !open || picked.is_some() {
            app.tl.headers.row_menu = None;
        }
        out.acts.extend(picked.and_then(|act| match act {
            RowAct::Switch(switch, value) => Some(Act::Switch(track, switch, value)),
            RowAct::Voice => Some(Act::Voice(track)),
            RowAct::Arm(value) => Some(Act::Arm(track, value)),
            RowAct::Volume(_) => None,
        }));
    }
    if response.clicked() {
        let was = app.tl.headers.row_menu.is_some_and(|(open, _)| open == track);
        app.tl.headers.row_menu = (!was).then_some((track, button));
        ui.ctx().request_repaint();
    }
}

/// The drop-down as the window's picture opens it, on its sample track of `kind`, from `at`: a list of its own beside
/// the window, which stays open while the window is used, so buttons can be added to it and dragged onto it. Every row carries the
/// orange of what can be taken off. Gives back the list's rectangle and each row's button and response.
pub(super) fn picture_menu(app: &mut FilmcraftApp, ui: &mut Ui, kind: TrackKind, at: Pos2) -> (Rect, Vec<(Part, Response)>) {
    let s = sample(app, kind);
    let rows = entries(app, &s);
    let t = Tokens::for_dark(app.ui.dark);
    let tokens = Env::of(ui).tokens.clone();
    // as wide as the longest name asks
    let widest = rows.iter().map(|entry| ui.painter().layout_no_wrap(entry.label.to_owned(), FontId::proportional(12.0), t.text).size().x);
    let size = vec2(widest.fold(130.0, f32::max) + 36.0, 22.0);
    let area = egui::Area::new(egui::Id::unique(("timeline-customize-menu", &s.label))).order(egui::Order::Foreground);
    let shown = area.fixed_pos(at).show(ui.ctx(), |ui| {
        // no margin around the rows, so their highlight reaches the edges as the drop-down's does
        let frame = egui::Frame::NONE.fill(t.panel_bg).stroke(Stroke::new(1.0, t.separator));
        let inside = frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut out = Vec::new();
            for entry in &rows {
                let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let picked = app.tl.headers.selected == Some(entry.part);
                super::window::orange_box(ui.painter(), rect, picked, None);
                // half way from the list's outer edge to the name
                let mark = Rect::from_center_size(pos2(rect.left() + 13.5 + NUDGE, rect.center().y), Vec2::splat(ICON));
                paint_icon(ui.painter(), &tokens, craft::i18n::Direction::Ltr, mark, &entry.symbol);
                ui.painter().text(pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, entry.label, FontId::proportional(12.0), t.text);
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, entry.label));
                app.auto.add_response(&format!("timeline.customizeHeaders.menu.{}.{}", s.label, entry.key), &response, entry.label);
                out.push((entry.part, response));
            }
            out
        });
        inside.inner
    });
    (shown.response.rect, shown.inner)
}
