//! The waveforms on the Timeline's audio clips. Each is drawn from peaks made once over the whole sound; zoomed in past
//! what those can show, from the samples themselves, a column a screen pixel, and closer still each sample by itself.

mod raw;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use craft::host::queue::{JobQueue, Priority, QueueOptions};
use craft::host::{Host, Wake};
use craft::timeline::ui::ClipFace;
use craft::ui::primitives::ContentPainterCx;
use egui::{Align2, Color32, FontId, Rect, Shape, pos2, vec2};

use filmcraft_project::TrackItem;
use filmcraft_time::Tick;

use super::{FilmcraftApp, ItemId, PeakKey};

/// A job queue on the context host's job runner, built by the pump (`ready`) because the painter, which only submits
/// through `&self`, has no `&mut` to build it with. A job repaints through its own [`Repaint`], so no context is kept.
pub(super) struct Lane<K, R> {
    queue: OnceLock<JobQueue<K, R>>,
}

impl<K, R> Default for Lane<K, R> {
    fn default() -> Self {
        Lane { queue: OnceLock::new() }
    }
}

/// Repaints its context when a job drops it, which the job does as it ends.
pub(super) struct Repaint(egui::Context);

impl Repaint {
    /// A guard that repaints `ctx`.
    pub(super) fn of(ctx: &egui::Context) -> Self {
        Repaint(ctx.clone())
    }
}

impl Drop for Repaint {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

impl<K: Clone + Eq + std::hash::Hash + Send + 'static, R: Send + 'static> Lane<K, R> {
    /// The queue, built now from the host of `ctx` if it was not; `None` while the context has no host.
    pub(super) fn ready(&self, ctx: &egui::Context) -> Option<&JobQueue<K, R>> {
        if let Some(queue) = self.queue.get() {
            return Some(queue);
        }
        let host = Host::try_of_ctx(ctx)?;
        Some(self.queue.get_or_init(|| JobQueue::new(host.jobs_shared().clone(), Wake::new(|| {}), QueueOptions::default())))
    }

    /// The queue, once a pump has built it.
    pub(super) fn existing(&self) -> Option<&JobQueue<K, R>> {
        self.queue.get()
    }

    /// Whether nothing waits, runs or has finished unread.
    #[cfg(test)]
    pub(super) fn idle(&self) -> bool {
        self.existing().is_none_or(|q| {
            let c = q.counts();
            c.queued + c.running + c.finished == 0
        })
    }
}

/// One cached peak list with the largest peak in it, found once when the list arrives: scanning the whole list per clip
/// per frame cost more than drawing.
pub(super) struct Peaks {
    /// The first channel's peaks, and the second's when the sound has one (drawn apart with Rectified Audio Waveforms
    /// off).
    list: Arc<Vec<(f32, f32)>>,
    second: Option<Vec<(f32, f32)>>,
    max: f32,
}

/// The peaks of the first channel, and of the second when there is one.
type Channels = (Vec<(f32, f32)>, Option<Vec<(f32, f32)>>);

/// What a peak job made. `from` is the content key of a nested sequence's sound the lists were mixed from.
struct Made {
    lists: Channels,
    from: Option<u64>,
}

/// The cached waveform peaks of the Timeline's clips.
#[derive(Default)]
pub struct PeakCache {
    shown: HashMap<PeakKey, Peaks>,
    /// The content key each nested sequence's shown peaks were mixed from.
    made_from: HashMap<ItemId, u64>,
    /// The content key of each nested sequence's sound, with the session revision it was worked out for: working it
    /// out walks the whole sequence, so it is kept until the revision changes.
    seen: Mutex<HashMap<ItemId, (u64, u64)>>,
    lane: Lane<PeakKey, Option<Made>>,
    /// The samples round what is on screen, while zoomed in past the peaks.
    samples: raw::Samples,
}

impl PeakCache {
    /// The cached peak list of `key`.
    pub fn get(&self, key: PeakKey) -> Option<Arc<Vec<(f32, f32)>>> {
        self.shown.get(&key).map(|p| p.list.clone())
    }

    /// Drops one item's peaks, and the jobs still making them: those waiting or running, and those that finished but
    /// were not taken yet, which the next pump would otherwise put back on show.
    pub fn forget(&mut self, item: ItemId) {
        let PeakCache { shown, made_from, seen, lane, samples } = self;
        samples.forget(item);
        if let Some(queue) = lane.existing() {
            queue.reprioritize(|key, priority| (key.0 != item).then_some(priority));
            while let Some(done) = queue.try_recv() {
                if done.key.0 != item {
                    take(shown, made_from, done.key, done.result);
                }
            }
        }
        shown.retain(|key, _| key.0 != item);
        made_from.remove(&item);
        seen.get_mut().unwrap_or_else(|e| e.into_inner()).remove(&item);
    }

    /// Drops every cached peak list. Jobs still running finish into the dropped queue and are discarded.
    pub fn clear(&mut self) {
        *self = PeakCache::default();
    }

    /// The peaks of audio stream `stream` of `item`, submitting the job that makes them when none shows or runs. `ctx`
    /// is what a finished job wakes.
    pub(super) fn request(&self, app: &FilmcraftApp, ctx: Option<&egui::Context>, item: ItemId, stream: usize) -> Option<Arc<Vec<(f32, f32)>>> {
        self.peaks_for(app, ctx, item, stream).map(|p| p.list.clone())
    }

    /// [`request`](Self::request) with the list's largest peak, for the painter.
    pub(super) fn peaks_for(&self, app: &FilmcraftApp, ctx: Option<&egui::Context>, item: ItemId, stream: usize) -> Option<&Peaks> {
        if app.session.project.sequence(item).is_some() {
            return self.request_sequence(app, ctx, item);
        }
        let key = (item, stream);
        if let Some(p) = self.shown.get(&key) {
            return Some(p);
        }
        let queue = self.lane.existing()?;
        if queue.contains(&key) {
            return None;
        }
        // No source: try again on a later pass instead of leaving the item pending forever.
        let src = app.session.source(item)?;
        let dur = src.info().duration;
        let wake = ctx.map(Repaint::of);
        queue.submit(key, Priority::VISIBLE, move |_| {
            let _wake = wake;
            Some(Made { lists: source_channel_peaks(&*src, stream, dur), from: None })
        });
        None
    }

    /// The content key of a nested sequence's sound, as of this session revision.
    fn content(&self, app: &FilmcraftApp, item: ItemId) -> u64 {
        let revision = app.session.revision;
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        match seen.get(&item) {
            Some(&(rev, key)) if rev == revision => key,
            _ => {
                let key = sequence_audio_key(&app.session.project, item);
                seen.insert(item, (revision, key));
                key
            }
        }
    }

    /// What `it` is painted from when zoomed in past its peaks, asking for the samples on screen; `None` while the
    /// peaks show all there is to see. In Frames the detail stops well short of single samples, which only the finer
    /// units zoom in far enough to tell apart.
    pub(super) fn fine(&self, app: &FilmcraftApp, ctx: &egui::Context, face: &ClipFace, visible: Rect, it: &TrackItem) -> Option<Fine<'_>> {
        let body = face.picture;
        let duration = it.duration.seconds();
        if !(duration > 0.0 && body.width() > 0.0) {
            return None;
        }
        let sequence = app.session.project.sequence(it.item);
        let rate = sequence.map_or(48_000.0, |nested| f64::from(nested.settings.sample_rate.max(1)));
        let points_per_second = f64::from(body.width()) / duration;
        let per_point = match it.frame_hold {
            Some(_) => 0.0,
            None => it.speed.abs() * rate / points_per_second * if it.reverse { -1.0 } else { 1.0 },
        };
        let peak = SAMPLES_PER_PEAK * rate / 48_000.0;
        let frames = app.session.state.timeline_ui.time_units == filmcraft_project::TimeUnits::Frames;
        let least = if frames { LEAST_IN_FRAMES * rate / 48_000.0 } else { 1.0 };
        if per_point.abs().max(least) >= peak {
            return None;
        }
        // measured from an end of the clip that is in view, else from the view's own left edge: an end far off screen
        // does not say where it is closely enough at these zooms
        let (x, time) = if body.min.x >= visible.min.x - 0.5 {
            (body.min.x, it.start)
        } else if body.max.x <= visible.max.x + 0.5 {
            (body.max.x, it.start + it.duration)
        } else {
            (visible.min.x, app.ui.timeline.time.start)
        };
        let at = it.source_time_at(time).seconds() * rate;
        let content = sequence.map_or(0, |_| self.content(app, it.item));
        let sound = raw::Sound { item: it.item, stream: if sequence.is_some() { 0 } else { it.audio_stream }, content };
        let fine = Fine { samples: &self.samples, sound, x, time, at, per_point, points_per_second, rate, least };
        let shown = visible.intersect(body);
        let (a, b) = (fine.sample_at(shown.min.x), fine.sample_at(shown.max.x));
        self.samples.want(app, ctx, sound, a.min(b) as i64 - 1, a.max(b) as i64 + 2);
        Some(fine)
    }

    /// Peaks of a nested sequence's mix, in the same form as a media item's. They are mixed in the background, and again
    /// whenever the sequence's sound changes; until the new ones are ready the old ones stay on show.
    fn request_sequence(&self, app: &FilmcraftApp, ctx: Option<&egui::Context>, item: ItemId) -> Option<&Peaks> {
        let content = self.content(app, item);
        let key = (item, 0);
        let have = self.shown.get(&key);
        if have.is_some() && self.made_from.get(&item) == Some(&content) {
            return have;
        }
        let Some(queue) = self.lane.existing() else { return have };
        if queue.contains(&key) {
            return have;
        }
        let project = app.session.project.clone();
        let provider = app.session.media.provider(project.clone(), app.session.services.clone());
        let wake = ctx.map(Repaint::of);
        queue.submit(key, Priority::VISIBLE, move |_| {
            let _wake = wake;
            let seq = project.sequence(item)?;
            let sr = seq.settings.sample_rate.max(1);
            let samples = seq.duration().to_units_floor(i64::from(sr)).max(0);
            let mix = |start, n| filmcraft_render::audio::mix_sequence(&project, seq, start, n, &provider).channels.into_iter();
            let first = grid_peaks(sr, samples, |start, n| mix(start, n).next())?;
            let second = grid_peaks(sr, samples, |start, n| mix(start, n).nth(1));
            Some(Made { lists: (first, second), from: Some(content) })
        });
        have
    }
}

/// Takes the finished peak jobs into the cache; once per pass before the Timeline is shown (`clips::pump`).
pub(super) fn pump_peaks(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let PeakCache { shown, made_from, lane, samples, .. } = &mut app.tl.peaks;
    samples.pump(ctx);
    let Some(queue) = lane.ready(ctx) else { return };
    // without threads (wasm32) the queue runs nothing by itself: one job a pass
    #[cfg(target_arch = "wasm32")]
    queue.run_inline(1);
    while let Some(done) = queue.try_recv() {
        take(shown, made_from, done.key, done.result);
    }
}

/// Puts a finished peak job's list on show.
fn take(shown: &mut HashMap<PeakKey, Peaks>, made_from: &mut HashMap<ItemId, u64>, key: PeakKey, made: Option<Made>) {
    let Some(made) = made else { return };
    let (first, second) = made.lists;
    let max = first.iter().chain(second.iter().flatten()).fold(0f32, |m, (a, b)| m.max(a.abs()).max(b.abs()));
    shown.insert(key, Peaks { list: Arc::new(first), second, max });
    if let Some(from) = made.from {
        made_from.insert(key.0, from);
    }
}

/// The samples a peak stands for, at 48 kHz.
const SAMPLES_PER_PEAK: f64 = 256.0;
/// The fewest samples a column stands for in Frames, at 48 kHz.
const LEAST_IN_FRAMES: f64 = 16.0;
/// How far apart samples stand, in points, for each to be shown by itself, and for it to carry a dot.
const APART: (f32, f32) = (4.0, 7.0);

/// A clip's sound zoomed in past its peaks: where its samples lie across the clip.
pub(super) struct Fine<'a> {
    samples: &'a raw::Samples,
    sound: raw::Sound,
    /// A point across the screen, the Timeline's time there and the sample there.
    x: f32,
    time: Tick,
    at: f64,
    /// Samples to a point: below zero for a reversed clip.
    per_point: f64,
    points_per_second: f64,
    rate: f64,
    /// The fewest samples a column stands for.
    least: f64,
}

impl Fine<'_> {
    fn sample_at(&self, x: f32) -> f64 {
        self.at + f64::from(x - self.x) * self.per_point
    }

    fn x_of(&self, sample: i64) -> f32 {
        self.x + ((sample as f64 - self.at) / self.per_point) as f32
    }

    fn time_at(&self, x: f32) -> Tick {
        self.time + Tick::from_seconds_f64(f64::from(x - self.x) / self.points_per_second)
    }

    /// How far apart the samples stand, when that is far enough to show each.
    fn apart(&self) -> Option<f32> {
        let apart = (1.0 / self.per_point.abs()) as f32;
        (apart.is_finite() && apart >= APART.0 && self.least <= 1.0).then_some(apart)
    }

    /// The low and high of channel `channel` over the samples from `a` to `b`: between two samples, the level of the
    /// line that joins them. `None` while they are not read.
    fn level(&self, channel: usize, a: f64, b: f64) -> Option<(f32, f32)> {
        let (mut a, mut b) = (a.min(b), a.max(b));
        if self.least > 1.0 && b - a < self.least {
            a = ((a + b) / 2.0 / self.least).floor() * self.least;
            b = a + self.least;
        }
        if b - a < 1.0 {
            let middle = (a + b) / 2.0;
            let before = middle.floor();
            let (one, next) = (self.samples.sample(self.sound, channel, before as i64)?, self.samples.sample(self.sound, channel, before as i64 + 1)?);
            let v = one + (next - one) * (middle - before) as f32;
            return Some((v.min(0.0), v.max(0.0)));
        }
        self.samples.range(self.sound, channel, a.floor() as i64, b.ceil() as i64)
    }
}

/// Paints the waveform of `it` in the picture of `face`, inside `visible`: the lower part of the clip under the name
/// band, one column a point, or from `fine` a column a screen pixel. Rectified, the first channel stands on the bottom edge; not `rectified`, each channel has
/// its own half, swinging about the half's middle, left over right. As in Premiere it shows the clip's Volume.
/// `dynamic` is View ▸ Dynamic Audio Waveforms: a logarithmic scale (−48 dB to 0, 0 dB full) instead of the linear one.
pub(super) fn paint(
    cx: &ContentPainterCx<'_>,
    face: &ClipFace,
    visible: Rect,
    it: &TrackItem,
    peaks: &Peaks,
    (dynamic, rectified): (bool, bool),
    fine: Option<&Fine<'_>>,
) {
    const SAMPLE_RATE: f64 = 48_000.0;
    let body = face.picture;
    let area = Rect::from_min_max(pos2(body.min.x + 1.0, body.min.y), pos2(body.max.x - 1.0, body.max.y - 1.0));
    let shown = visible.intersect(area);
    if shown.width() <= 0.0 || shown.height() <= 0.0 {
        return;
    }
    let fill = face.fill.0;
    let col = Color32::from_rgb(fill.r() / 2, fill.g() / 2, fill.b() / 2);
    let gain = waveform_display_gain(peaks.max, it.gain_db);
    // the share of the room a level takes
    let level = |m: f32| {
        if dynamic {
            let db = 20.0 * (m * gain).max(1e-5).log10();
            ((db + 48.0) / 48.0).clamp(0.0, 1.0)
        } else {
            (m * gain).clamp(0.0, 1.0)
        }
    };
    // each channel drawn apart, with the room it stands in and its label
    let halves = match peaks.second.as_ref().filter(|_| !rectified) {
        Some(second) => {
            let (top, bottom) = area.split_top_bottom_at_y(area.center().y);
            vec![(&*peaks.list, top, "L"), (second, bottom, "R")]
        }
        None => vec![(&*peaks.list, area, "1")],
    };
    let mut mesh = egui::Mesh::default();
    let dur_px = body.width().max(1.0);
    // the low and high of a list of peaks from `s0` to `s1`, in peaks
    let of_peaks = |list: &[(f32, f32)], s0: usize, s1: usize| {
        list.iter().skip(s0).take(s1 - s0).fold((0f32, 0f32), |(low, high), &(a, b)| (low.min(a).min(b), high.max(a).max(b)))
    };
    // where a level from `low` to `high` is inked in `room`
    let span = |room: Rect, low: f32, high: f32, volume: f32| {
        if rectified {
            let h = level(high.max(-low) * volume) * room.height();
            (room.max.y - h, room.max.y)
        } else {
            let half = room.height() * 0.5;
            (room.center().y - level(high * volume) * half, room.center().y + level(-low * volume) * half)
        }
    };
    let pixel = 1.0 / cx.painter.ctx().pixels_per_point().max(0.1);
    let wide = if fine.is_some() { pixel } else { 1.0 };
    let apart = fine.and_then(Fine::apart);
    let left = (shown.min.x / wide).floor() * wide;
    let columns = ((shown.max.x - left) / wide).ceil().max(0.0) as usize;
    // behind the single samples the shape is faint, so that each stands out from it
    let body_ink = if apart.is_some() { col.gamma_multiply(0.45) } else { col };
    for column in 0..columns {
        let x = left + column as f32 * wide;
        let (s0, s1, volume) = match fine {
            Some(fine) => (fine.sample_at(x), fine.sample_at(x + wide), crate::panels::timeline_volume::gain_at(it, fine.time_at(x))),
            None => {
                let f0 = (x - body.min.x) / dur_px;
                let f1 = (x + 1.0 - body.min.x) / dur_px;
                let t0 = it.start + Tick((it.duration.0 as f64 * f0 as f64) as i64);
                let t1 = it.start + Tick((it.duration.0 as f64 * f1 as f64) as i64);
                (it.source_time_at(t0).seconds() * SAMPLE_RATE, it.source_time_at(t1).seconds() * SAMPLE_RATE, crate::panels::timeline_volume::gain_at(it, t0))
            }
        };
        for (channel, &(list, room, _)) in halves.iter().enumerate() {
            let (low, high) = match fine {
                Some(fine) => fine.level(channel, s0, s1).unwrap_or_else(|| {
                    // not read yet: the peaks stand in
                    let to_peak = SAMPLE_RATE / fine.rate / SAMPLES_PER_PEAK;
                    let first = (s0.min(s1) * to_peak) as usize;
                    of_peaks(list, first, ((s0.max(s1) * to_peak) as usize).max(first + 1))
                }),
                None => {
                    let first = (s0 / SAMPLES_PER_PEAK) as usize;
                    of_peaks(list, first, ((s1 / SAMPLES_PER_PEAK) as usize).max(first + 1))
                }
            };
            let (from, to) = span(room, low, high, volume);
            if to - from > 0.3 {
                mesh.add_colored_rect(Rect::from_min_max(pos2(x, from), pos2(x + wide, to)), body_ink);
            }
        }
    }
    cx.data_shapes([Shape::from(mesh)]);
    // zoomed in far enough each sample stands by itself: a stem to its level, and a dot there once there is room
    if let (Some(fine), Some(apart)) = (fine, apart) {
        let (a, b) = (fine.sample_at(shown.min.x), fine.sample_at(shown.max.x));
        let mut stems = egui::Mesh::default();
        let mut dots = Vec::new();
        for sample in (a.min(b).floor() as i64)..=(a.max(b).ceil() as i64) {
            let x = fine.x_of(sample);
            if x < shown.min.x || x > shown.max.x {
                continue;
            }
            let volume = crate::panels::timeline_volume::gain_at(it, fine.time_at(x));
            for (channel, &(_, room, _)) in halves.iter().enumerate() {
                let Some(v) = fine.samples.sample(fine.sound, channel, sample) else { continue };
                let (from, to) = span(room, v.min(0.0), v.max(0.0), volume);
                stems.add_colored_rect(Rect::from_min_max(pos2(x - 0.5, from), pos2(x + 0.5, to.max(from + pixel))), col);
                if apart >= APART.1 {
                    let end = if rectified || v >= 0.0 { from } else { to };
                    dots.push(Shape::circle_filled(pos2(x, end), 2.0, col));
                }
            }
        }
        cx.data_shapes(std::iter::once(Shape::from(stems)).chain(dots));
    }
    // channel label boxes
    if body.width() > 30.0 {
        for (_, room, label) in halves {
            let cb = Rect::from_min_size(pos2(body.min.x + 3.0, room.max.y - 10.0), vec2(8.0, 9.0));
            cx.data_shapes([Shape::rect_filled(cb, 1.0, Color32::from_black_alpha(160))]);
            cx.painter.text(cb.center(), Align2::CENTER_CENTER, label, FontId::proportional(7.5), cx.ink());
        }
    }
}

/// Display gain for a clip's waveform: clip gain, plus normalisation of the source to full scale
/// so quiet recordings stay readable, but by at most +12 dB, so a near-silent track (room tone at
/// −50 dBFS, a silent film's empty audio stream) does not look like a loud one.
pub(super) fn waveform_display_gain(source_peak: f32, clip_gain_db: f64) -> f32 {
    const MAX_BOOST: f32 = 3.981_072; // +12 dB
    let boost = (1.0 / source_peak.max(1e-9)).min(MAX_BOOST);
    filmcraft_render::audio::db_to_gain(clip_gain_db) * boost
}

/// A key that changes when the sound of sequence `item` does: its audio segments (clips,
/// transitions, mixer state; see `filmcraft_render::preview::audio_segments`) and its length.
fn sequence_audio_key(project: &filmcraft_project::Project, item: ItemId) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for seg in filmcraft_render::preview::audio_segments(project, item) {
        (seg.first_sample, seg.samples, seg.hash).hash(&mut h);
    }
    project.sequence(item).map(|q| (q.duration().0, q.settings.sample_rate)).hash(&mut h);
    h.finish()
}

/// Most peaks one waveform keeps (16 Mi pairs, 128 MiB: over 24 hours of audio), and how many it
/// reserves up front. The length comes from the project or the file's header, so it must not
/// size an allocation.
const MAX_PEAKS: usize = 1 << 24;
const INITIAL_PEAKS: usize = 1 << 16;

/// Min/max peaks of `samples` samples at `sr`, `read(start, n)` giving `n` of them from `start`, on the grid media peaks
/// use: one per 256 samples at 48 kHz, whatever the rate. Peak `k` holds the samples from `k·256·sr/48000` to the next
/// peak's, so a painter that reads 256/48000 s a peak finds a sound where it is at 44.1 kHz too, not later and later.
/// `None` when a read fails.
fn grid_peaks(sr: u32, samples: i64, mut read: impl FnMut(i64, usize) -> Option<Vec<f32>>) -> Option<Vec<(f32, f32)>> {
    let sr = u64::from(sr.max(1));
    let edge = |k: u64| k.saturating_mul(256).saturating_mul(sr) / 48_000;
    let total = u64::try_from(samples).unwrap_or(0).min(edge(MAX_PEAKS as u64));
    let chunk = edge(750).max(1);
    let mut out = Vec::with_capacity(usize::try_from(total / edge(1).max(1) + 1).unwrap_or(0).min(INITIAL_PEAKS));
    let (mut peak, mut next, mut at) = ((0f32, 0f32), edge(1).max(1), 0u64);
    while at < total {
        let n = usize::try_from(chunk.min(total - at)).ok()?;
        // a short read is silence where it falls short
        let block = read(i64::try_from(at).ok()?, n)?;
        for v in block.into_iter().chain(std::iter::repeat(0.0)).take(n) {
            while at >= next {
                out.push(peak);
                peak = (0.0, 0.0);
                next = edge(out.len() as u64 + 1).max(next + 1);
            }
            peak = (peak.0.min(v), peak.1.max(v));
            at += 1;
        }
    }
    if total > 0 {
        out.push(peak);
    }
    Some(out)
}

/// Min/max peaks (one per 256 samples at 48 kHz) of the first channel of audio stream `stream` of `src`, `dur` long.
#[cfg(test)]
pub(super) fn source_peaks(src: &dyn filmcraft_media::MediaSource, stream: usize, dur: Tick) -> Vec<(f32, f32)> {
    source_channel_peaks(src, stream, dur).0
}

/// The peaks of the first two channels of audio stream `stream` of `src`, `dur` long.
fn source_channel_peaks(src: &dyn filmcraft_media::MediaSource, stream: usize, dur: Tick) -> Channels {
    let sr = 48_000u32;
    // clamp in i64 before narrowing, and saturate so the limit itself fits a 32-bit usize
    let total = dur.to_units_floor(sr as i64).max(0).min(MAX_PEAKS.saturating_mul(256) as i64) as usize;
    let mut first = Vec::with_capacity((total / 256 + 1).min(INITIAL_PEAKS));
    let mut second = Vec::new();
    let peaks_of = |out: &mut Vec<(f32, f32)>, samples: &[f32]| {
        out.extend(samples.chunks(256).map(|c| c.iter().fold((0f32, 0f32), |(l, h), v| (l.min(*v), h.max(*v)))));
    };
    let chunk = 48_000 * 4;
    let mut s = 0usize;
    while s < total {
        let n = chunk.min(total - s);
        match src.audio_stream(stream, s as i64, n, sr) {
            Ok(buf) => {
                peaks_of(&mut first, buf.channels.first().map_or(&[], Vec::as_slice));
                if let Some(channel) = buf.channels.get(1) {
                    peaks_of(&mut second, channel);
                }
            }
            Err(_) => break,
        }
        s += n;
    }
    (first, (!second.is_empty()).then_some(second))
}

/// Waveform peaks of audio stream `stream` of `item` (a clip's `audio_stream`), submitting the job that makes them when
/// none shows or runs, for a panel other than the Timeline (the monitors' waveforms). It pumps the peak queue first, as
/// the Timeline does before it draws: with the Timeline hidden nothing else builds the queue or takes its results.
pub(crate) fn request_peaks(app: &mut FilmcraftApp, ctx: &egui::Context, item: ItemId, stream: usize) -> Option<Arc<Vec<(f32, f32)>>> {
    pump_peaks(app, ctx);
    app.tl.peaks.request(app, Some(ctx), item, stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_media::Generator;
    use filmcraft_media::generators::GeneratorSource;
    use filmcraft_time::{FrameRate, TICKS_PER_SECOND};

    #[test]
    fn a_source_claiming_an_absurd_duration_does_not_size_the_peak_buffer() {
        // a color matte has no audio, so the read stops at once; the duration is what must not allocate
        let src = GeneratorSource::new(Generator::ColorMatte { color: [0.0; 4] }, 16, 16, FrameRate::FPS_24, Tick(i64::MAX / 8));
        assert!(source_peaks(&src, 0, Tick(i64::MAX / 8)).len() <= MAX_PEAKS);
    }

    /// A source whose audio streams are different constants (0.1 for stream 0, 0.5 for stream 1).
    struct TwoStreams(filmcraft_media::MediaInfo);

    impl filmcraft_media::MediaSource for TwoStreams {
        fn info(&self) -> &filmcraft_media::MediaInfo {
            &self.0
        }
        fn video_frame(&self, _req: filmcraft_media::FrameRequest) -> filmcraft_media::Result<Arc<filmcraft_frame::VideoFrame>> {
            Err(filmcraft_media::MediaError::NoStream("video"))
        }
        fn audio(&self, _start: i64, frames: usize, sample_rate: u32) -> filmcraft_media::Result<filmcraft_frame::AudioBuffer> {
            Ok(filmcraft_frame::AudioBuffer { sample_rate, channels: vec![vec![0.1; frames]] })
        }
        fn audio_stream(&self, stream: usize, start: i64, frames: usize, sample_rate: u32) -> filmcraft_media::Result<filmcraft_frame::AudioBuffer> {
            match stream {
                0 => self.audio(start, frames, sample_rate),
                1 => Ok(filmcraft_frame::AudioBuffer { sample_rate, channels: vec![vec![0.5; frames]] }),
                _ => Err(filmcraft_media::MediaError::NoStream("audio")),
            }
        }
    }

    #[test]
    fn each_audio_stream_gets_its_own_waveform_peaks() {
        let info = filmcraft_media::MediaInfo {
            name: "two.mkv".into(),
            kind: filmcraft_media::MediaKind::Movie,
            duration: Tick(TICKS_PER_SECOND),
            video: None,
            audio_streams: Vec::new(),
            container: "mkv".into(),
            start_timecode: None,
            file_size: None,
        };
        let src = TwoStreams(info);
        let first = source_peaks(&src, 0, Tick(TICKS_PER_SECOND));
        let second = source_peaks(&src, 1, Tick(TICKS_PER_SECOND));
        assert!(!first.is_empty() && first.len() == second.len());
        assert!(first.iter().all(|&(_, hi)| (hi - 0.1).abs() < 1e-6), "stream 0 is the quiet one");
        assert!(second.iter().all(|&(_, hi)| (hi - 0.5).abs() < 1e-6), "stream 1 is its own audio, not stream 0 again");
        assert!(source_peaks(&src, 2, Tick(TICKS_PER_SECOND)).is_empty(), "a missing stream has no peaks");
    }

    /// Forgetting an item's peaks (Generate Audio Waveform) also drops a result that finished but was not taken yet,
    /// so the next pump does not put the old peaks back; other items' results still arrive.
    #[test]
    fn forget_drops_a_finished_result_not_yet_taken() {
        let ctx = egui::Context::default();
        // jobs run as they are submitted, so both have finished before the forget
        craft::host::Host::builder(craft::host::AppInfo { id: "filmcraft", name: "FilmCraft", version: "0" })
            .jobs(Arc::new(craft::host::InlineJobs))
            .install(&ctx);
        let mut cache = PeakCache::default();
        let (old, other) = ((ItemId(7), 0), (ItemId(8), 0));
        {
            let queue = cache.lane.ready(&ctx).expect("a queue on the context's host");
            for key in [old, other] {
                queue.submit(key, Priority::VISIBLE, |_| Some(Made { lists: (vec![(-0.5, 0.5)], None), from: None }));
            }
        }
        cache.forget(old.0);
        let PeakCache { shown, made_from, lane, .. } = &mut cache;
        if let Some(queue) = lane.existing() {
            while let Some(done) = queue.try_recv() {
                take(shown, made_from, done.key, done.result);
            }
        }
        assert!(cache.get(old).is_none(), "the forgotten item's finished result is gone");
        assert!(cache.get(other).is_some(), "another item's result is kept");
    }

    /// A nested sequence's peaks sit on the 48 kHz grid the painter reads at any rate: a click a minute in lands in
    /// the peak a minute in at 44.1 kHz as at 48 kHz.
    #[test]
    fn nested_peaks_keep_a_sound_in_place_at_44_1_khz() {
        for sr in [44_100u32, 48_000] {
            let click = i64::from(sr) * 60;
            let peaks =
                grid_peaks(sr, i64::from(sr) * 61, |start, n| Some((start..start + n as i64).map(|i| if i == click { 1.0 } else { 0.0 }).collect())).unwrap();
            let at = peaks.iter().position(|(_, hi)| *hi > 0.5).expect("the click has a peak");
            assert_eq!(at, 60 * 48_000 / 256, "at {sr} Hz the click is a minute in");
            assert_eq!(peaks.len(), (61 * 48_000_usize).div_ceil(256), "61 s of peaks at {sr} Hz");
        }
    }

    #[test]
    fn a_nested_sequences_peak_key_changes_with_its_sound_and_not_without() {
        let mut s = filmcraft_engine::Session::default();
        s.execute("file.openDemoProject", serde_json::json!({})).unwrap();
        let seq_id = s.state.active_sequence.expect("the demo has an active sequence");
        let before = sequence_audio_key(&s.project, seq_id);
        assert_eq!(sequence_audio_key(&s.project, seq_id), before, "the same sequence keeps its key");
        let mut project = (*s.project).clone();
        let clip = project.sequence_mut(seq_id).and_then(|q| q.audio_tracks.iter_mut().flat_map(|t| &mut t.items).next()).expect("the demo has an audio clip");
        clip.start += Tick(TICKS_PER_SECOND);
        assert_ne!(sequence_audio_key(&project, seq_id), before, "moving a sound is a new sound");
    }
}
