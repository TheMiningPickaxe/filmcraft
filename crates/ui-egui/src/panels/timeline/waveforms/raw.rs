//! The samples themselves, for a waveform zoomed in past what its peaks can show: read in the background a chunk at a
//! time round what is on screen, and the chunks longest out of sight dropped again.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use craft::host::queue::Priority;

use super::{FilmcraftApp, ItemId, Lane, Repaint};

/// The samples a chunk holds.
const CHUNK: i64 = 1 << 15;
/// The most chunks kept: about 64 MB of stereo sound.
const KEPT: usize = 256;
/// The most chunks one clip asks for in a pass.
const MOST_ASKED: i64 = 64;

/// The sound a chunk is read from: an item's audio stream, and for a nested sequence the content it was mixed from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Sound {
    pub item: ItemId,
    pub stream: usize,
    pub content: u64,
}

/// A sound and the chunk of it.
type Key = (Sound, i64);
/// The first channel's samples, and the second's when the sound has one.
type Channels = (Vec<f32>, Option<Vec<f32>>);

#[derive(Default)]
pub(super) struct Samples {
    /// Each chunk with the pass it was last asked for in.
    chunks: HashMap<Key, (Channels, u64)>,
    /// The chunks the painter asked for since the last pump.
    wanted: Mutex<HashSet<Key>>,
    pass: u64,
    lane: Lane<Key, Channels>,
}

impl Samples {
    /// Asks for the chunks that hold the samples `from..to` of `sound`, reading those it has not got.
    pub(super) fn want(&self, app: &FilmcraftApp, ctx: &egui::Context, sound: Sound, from: i64, to: i64) {
        let Some(queue) = self.lane.existing() else { return };
        let first = from.max(0) / CHUNK;
        let last = (to.max(0) / CHUNK).min(first.saturating_add(MOST_ASKED));
        let mut wanted = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        for chunk in first..=last {
            let key = (sound, chunk);
            wanted.insert(key);
            if self.chunks.contains_key(&key) || queue.contains(&key) {
                continue;
            }
            let start = chunk.saturating_mul(CHUNK);
            let wake = Repaint::of(ctx);
            if app.session.project.sequence(sound.item).is_some() {
                let project = app.session.project.clone();
                let provider = app.session.media.provider(project.clone(), app.session.services.clone());
                queue.submit(key, Priority::VISIBLE, move |_| {
                    let _wake = wake;
                    let mixed = project.sequence(sound.item).map(|seq| filmcraft_render::audio::mix_sequence(&project, seq, start, CHUNK as usize, &provider));
                    channels(mixed.map(|mixed| mixed.channels))
                });
            } else if let Some(source) = app.session.source(sound.item) {
                queue.submit(key, Priority::VISIBLE, move |_| {
                    let _wake = wake;
                    // a read that fails is silence, not asked for again every pass
                    channels(source.audio_stream(sound.stream, start, CHUNK as usize, 48_000).ok().map(|buffer| buffer.channels))
                });
            }
        }
    }

    /// Takes the finished chunks in, and drops what waits to be read or has long been out of sight; once a pass.
    pub(super) fn pump(&mut self, ctx: &egui::Context) {
        let Samples { chunks, wanted, pass, lane } = self;
        let Some(queue) = lane.ready(ctx) else { return };
        // without threads (wasm32) the queue runs nothing by itself: one chunk a pass
        #[cfg(target_arch = "wasm32")]
        queue.run_inline(1);
        let wanted = std::mem::take(wanted.get_mut().unwrap_or_else(|e| e.into_inner()));
        if !wanted.is_empty() {
            *pass += 1;
            for key in &wanted {
                if let Some((_, seen)) = chunks.get_mut(key) {
                    *seen = *pass;
                }
            }
            // what scrolled out of view before its turn is not read
            queue.reprioritize(|key, priority| wanted.contains(key).then_some(priority));
        }
        while let Some(done) = queue.try_recv() {
            chunks.insert(done.key, (done.result, *pass));
        }
        while chunks.len() > KEPT {
            let Some(oldest) = chunks.iter().min_by_key(|(_, (_, seen))| *seen).map(|(key, _)| *key) else { break };
            chunks.remove(&oldest);
        }
    }

    pub(super) fn forget(&mut self, item: ItemId) {
        if let Some(queue) = self.lane.existing() {
            queue.reprioritize(|key, priority| (key.0.item != item).then_some(priority));
            while let Some(done) = queue.try_recv() {
                self.chunks.insert(done.key, (done.result, self.pass));
            }
        }
        self.chunks.retain(|key, _| key.0.item != item);
    }

    /// Channel `channel` (0 or 1) of the chunk `chunk` of `sound`, once it is read.
    fn channel(&self, sound: Sound, chunk: i64, channel: usize) -> Option<&[f32]> {
        let ((first, second), _) = self.chunks.get(&(sound, chunk))?;
        match channel {
            0 => Some(first),
            _ => second.as_deref(),
        }
    }

    /// Sample `at` of a channel: silence past the sound's ends; `None` while it is not read.
    pub(super) fn sample(&self, sound: Sound, channel: usize, at: i64) -> Option<f32> {
        if at < 0 {
            return Some(0.0);
        }
        Some(self.channel(sound, at / CHUNK, channel)?.get((at % CHUNK) as usize).copied().unwrap_or(0.0))
    }

    /// The least and the most of the samples `from..to` of a channel, zero among them; `None` while any is not read.
    pub(super) fn range(&self, sound: Sound, channel: usize, from: i64, to: i64) -> Option<(f32, f32)> {
        let (mut low, mut high) = (0f32, 0f32);
        let mut at = from.max(0);
        while at < to {
            let samples = self.channel(sound, at / CHUNK, channel)?;
            let start = (at % CHUNK) as usize;
            let n = (to - at).min(CHUNK - at % CHUNK);
            for &v in samples.iter().skip(start).take(n as usize) {
                low = low.min(v);
                high = high.max(v);
            }
            at += n;
        }
        Some((low, high))
    }
}

/// The first two channels of a read; none when there was no sound to read.
fn channels(read: Option<Vec<Vec<f32>>>) -> Channels {
    let mut channels = read.unwrap_or_default().into_iter();
    (channels.next().unwrap_or_default(), channels.next())
}
