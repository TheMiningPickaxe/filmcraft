//! Audio Meters: the Mix's channel levels and loudness.

use craft::audio::ui::meter::{ChannelLevel, LoudnessReadout, MeterBridge, MeterScale, ScaleSide};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::sections::Panel;
use egui::{Color32, Mesh, Pos2, Rect, Shape, pos2};

use crate::FilmcraftApp;

/// Meters are forest green up to [`GREEN_TO`], turn to yellow at [`YELLOW_AT`] and to red at full scale.
const GREEN_TO: f32 = -6.0;
const YELLOW_AT: f32 = -3.0;
const FOREST: Color32 = Color32::from_rgb(46, 132, 56);
const YELLOW: Color32 = Color32::from_rgb(232, 202, 44);
const RED: Color32 = Color32::from_rgb(218, 52, 40);

/// The colour of a meter at `db`.
pub(crate) fn level_colour(db: f32) -> Color32 {
    if db <= YELLOW_AT {
        FOREST.lerp_to_gamma(YELLOW, ((db - GREEN_TO) / (YELLOW_AT - GREEN_TO)).clamp(0.0, 1.0))
    } else {
        YELLOW.lerp_to_gamma(RED, ((db - YELLOW_AT) / -YELLOW_AT).clamp(0.0, 1.0))
    }
}

/// The fill of a bar from `floor` up to `level`, each part in its level's colour; `across` gives the two ends of the
/// bar's cross line at a level.
pub(crate) fn level_fill(floor: f32, level: f32, across: impl Fn(f32) -> [Pos2; 2]) -> Shape {
    let mut mesh = Mesh::default();
    if level > floor {
        let top = level.min(0.0);
        let turns = [GREEN_TO, YELLOW_AT].into_iter().filter(|db| *db > floor && *db < top);
        let mut near = 0;
        for db in std::iter::once(floor).chain(turns).chain([top]) {
            let first = mesh.vertices.len() as u32;
            for end in across(db) {
                mesh.colored_vertex(end, level_colour(db));
            }
            if first > 0 {
                mesh.add_triangle(near, near + 1, first);
                mesh.add_triangle(near + 1, first + 1, first);
            }
            near = first;
        }
    }
    mesh.into()
}

/// The rectangle of a shape that fills one.
fn filled(shape: &Shape) -> Option<Rect> {
    match shape {
        Shape::Rect(fill) if fill.fill != Color32::TRANSPARENT => Some(fill.rect),
        _ => None,
    }
}

/// Shows a meter bridge of upright bars with `show`, then repaints by level the fills it draws in zone tones. `channels`
/// are what it shows, `floor` the foot of its range, and `clip_light` whether each bar has a clip cell.
pub(crate) fn coloured_by_level(ui: &mut egui::Ui, channels: &[ChannelLevel], floor: f32, clip_light: bool, show: impl FnOnce(&mut egui::Ui)) {
    let from = ui.painter().add(Shape::Noop);
    show(ui);
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let drawn: Vec<(usize, Rect)> =
            list.all_entries().enumerate().skip(from.0).filter_map(|(at, clipped)| filled(&clipped.shape).map(|rect| (at, rect))).collect();
        let column = |a: &Rect, b: &Rect| (a.left() - b.left()).abs() < 0.1 && (a.right() - b.right()).abs() < 0.1;
        // every bar ends in the thin line of its peak, which tells where the bars stand
        let mut bars: Vec<Rect> = Vec::new();
        for (_, rect) in drawn.iter().filter(|(_, rect)| rect.height() <= 1.5 && rect.width() > 2.0) {
            if !bars.iter().any(|bar| column(bar, rect)) {
                bars.push(*rect);
            }
        }
        if bars.len() != channels.len() {
            return;
        }
        bars.sort_by(|a, b| a.left().total_cmp(&b.left()));
        for (bar, channel) in bars.iter().zip(channels) {
            let parts: Vec<(usize, Rect)> = drawn.iter().copied().filter(|(_, rect)| column(bar, rect)).collect();
            // the clip cell stands before the fills and the peak line after them
            let Some(fills) = parts.get(usize::from(clip_light)..parts.len().saturating_sub(1)) else { continue };
            let top = fills.iter().fold(f32::INFINITY, |top, (_, rect)| top.min(rect.top()));
            let foot = fills.iter().fold(f32::NEG_INFINITY, |foot, (_, rect)| foot.max(rect.bottom()));
            let level = channel.level.min(0.0);
            if level <= floor || top >= foot {
                continue;
            }
            let y = |db: f32| foot - (db - floor) / (level - floor) * (foot - top);
            let mut fill = Some(level_fill(floor, level, |db| [pos2(bar.left(), y(db)), pos2(bar.right(), y(db))]));
            for (at, _) in fills {
                let shape = fill.take().unwrap_or(Shape::Noop);
                list.mutate_shape(egui::layers::ShapeIdx(*at), |clipped| clipped.shape = shape);
            }
        }
    });
}

/// Meter key of the recording input.
pub(crate) const INPUT_METER: u64 = u64::MAX - 1;

/// Updates meter sources and ballistics once per frame.
pub(crate) fn step(app: &mut FilmcraftApp, ctx: &egui::Context, dt: f32) {
    feed_loudness(app);
    let mut fresh: Vec<_> = app.session.previews.live.take_meters().into_iter().map(|(k, v)| (k.0, v)).collect();
    filmcraft_engine::voiceover::post_input_meter(&mut app.session);
    let input = app.session.previews.live.take_input_meter();
    if !input.is_empty() {
        fresh.push((INPUT_METER, input));
    }
    let live = app.playback.playing || app.session.voiceover.recording() || app.scrub.is_open();
    let (level_fall, peak_fall) = if live { (20.0, 6.0) } else { (360.0, 360.0) };
    let dt = dt.clamp(0.0, 0.1);
    for meter in app.meters.values_mut().flatten() {
        meter.level = (meter.level - level_fall * dt).max(-90.0);
        meter.peak = (meter.peak - peak_fall * dt).max(-90.0);
    }
    if live {
        for (strip, samples) in fresh {
            let meters = app.meters.entry(strip).or_default();
            if meters.len() != samples.len() {
                *meters = vec![ChannelLevel { level: -90.0, peak: -90.0 }; samples.len()];
            }
            for (meter, sample) in meters.iter_mut().zip(samples) {
                let db = 20.0 * sample.max(1e-6).log10();
                meter.level = meter.level.max(db);
                meter.peak = meter.peak.max(db);
            }
        }
    }
    if let Some(hold) = &app.holds.meters {
        for (strip, channels) in &hold.levels {
            app.meters.insert(*strip, channels.iter().map(|l| ChannelLevel { level: l[0], peak: l[1] }).collect());
        }
    }
    // repaint while the meters still move: live, or a strip the hold does not pin is above the floor (#1062)
    let moving = |m: &ChannelLevel| (m.level.is_finite() && m.level > -90.0) || (m.peak.is_finite() && m.peak > -90.0);
    let held = app.holds.meters.as_ref();
    if live || app.meters.iter().any(|(strip, channels)| !held.is_some_and(|h| h.levels.contains_key(strip)) && channels.iter().any(moving)) {
        ctx.request_repaint();
    }
}

/// Levels of a strip, including the voice-over input at [`INPUT_METER`].
pub(crate) fn levels(app: &FilmcraftApp, strip: u64) -> &[ChannelLevel] {
    app.meters.get(&strip).map_or(&[], Vec::as_slice)
}

/// Feed the loudness meter with exactly the programme audio played since the last frame
/// (consecutive, non-overlapping blocks, so gating and integration are correct). Seeks reset it.
pub(crate) fn feed_loudness(app: &mut FilmcraftApp) {
    if !app.playback.playing {
        return;
    }
    let Some(seq) = app.session.active_sequence() else { return };
    let sr = seq.settings.sample_rate as i64;
    let now = app.session.playhead().to_units_floor(sr);
    let fresh = match &app.loudness {
        Some((_, next)) => now < *next || now - *next > sr,
        None => true,
    };
    if fresh {
        app.loudness = Some((filmcraft_audio_dsp::LoudnessMeter::new(sr as f64, 2), now));
        return;
    }
    let next = app.loudness.as_ref().map_or(now, |l| l.1);
    if now <= next {
        return;
    }
    let provider = app.session.media.provider(app.session.project.clone(), app.session.services.clone());
    let Some(seq_id) = app.session.state.active_sequence else { return };
    let buf = app.session.previews.mix(&app.session.project, seq_id, next, (now - next) as usize, &provider);
    if let Some((m, n)) = app.loudness.as_mut() {
        let chans: Vec<&[f32]> = buf.channels.iter().take(2).map(Vec::as_slice).collect();
        if chans.len() == 2 {
            m.process(&chans);
        } else if let Some(c) = chans.first() {
            m.process(&[c, c]);
        }
        *n = now;
    }
}

/// Shows the Mix meters and loudness readout.
pub(crate) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    const FLOOR: f32 = -57.0;
    let nch = app.session.active_sequence().map(|q| filmcraft_render::mixer::width_of(q.settings.audio_master)).unwrap_or(2);
    let names: Vec<craft::ui::runtime::env::Label> =
        filmcraft_audio_dsp::channels::Layout::from_channels(nch).names().iter().map(|name| (*name).into()).collect();
    // One bar per channel of the current Mix: levels cached at another width (a stereo pass before a
    // switch to 5.1) are cut or padded with silence.
    let silent = ChannelLevel { level: -90.0, peak: -90.0 };
    let channels: Vec<ChannelLevel> = levels(app, filmcraft_render::mixer::MASTER.0).iter().copied().chain(std::iter::repeat(silent)).take(nch).collect();
    let held = app.holds.meters.as_ref().and_then(|hold| hold.loudness);
    let (momentary, short_term, integrated, true_peak) = held.map_or_else(
        || {
            app.loudness.as_ref().map_or((f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(l, _)| {
                (l.momentary(), l.short_term(), l.integrated(), l.true_peak_dbtp())
            })
        },
        |l| (l.momentary, l.short_term, l.integrated, l.true_peak),
    );
    let readout = LoudnessReadout { momentary, short_term, integrated, true_peak, true_peak_danger: -1.0 };
    Panel::new("Audio Meters").sizing(craft::ui::contract::Sizing::Fill).show(ui, |ui, _| {
        coloured_by_level(ui, &channels, FLOOR, false, |ui| {
            MeterBridge::new("Audio Meters", &channels)
                .automation_key("audioMeters")
                .names(names.clone())
                .scale(MeterScale { range: FLOOR..=0.0, steps: &[3.0, 6.0, 12.0, 24.0], side: ScaleSide::End })
                .readout(readout)
                .sizing(craft::ui::contract::Sizing::Fill)
                .show(ui);
        });
    });
}
