//! How far the Timeline reaches past each sequence's last clip.
//!
//! While a sequence is worked on it reaches ten minutes past the end and never draws back on its own, so deleting clips
//! leaves the room they stood in. Opening a project, and Reset Timeline Length, draw it in to the last clip's end, a
//! tenth more and a minute.

use std::collections::BTreeMap;

use filmcraft_engine::Session;

/// The room past the end a sequence is given as it grows, in seconds.
const ROOM: f64 = 600.0;

/// The most the length button adds, in seconds.
pub(super) const MAX_ADDED: f64 = 360_000.0;

/// The Timeline's length of every sequence of the open document. It is not saved: opening a project measures it anew.
#[derive(Default)]
pub struct Lengths {
    /// The document the lengths were measured for.
    document: Option<u64>,
    sequences: BTreeMap<u64, Length>,
}

#[derive(Clone, Copy)]
struct Length {
    /// Where the last clip ended when last seen.
    end: f64,
    /// How far the Timeline reaches.
    reach: f64,
    /// Added with the length button.
    added: f64,
}

impl Length {
    fn usual(end: f64) -> Self {
        Self { end, reach: end + ROOM, added: 0.0 }
    }

    /// The end, a tenth more and a minute. A sequence with no clips keeps the usual room.
    fn drawn_in(end: f64) -> Self {
        if end > 0.0 { Self { end, reach: end * 1.1 + 60.0, added: 0.0 } } else { Self::usual(end) }
    }
}

impl Lengths {
    /// Measures every sequence, nests included, of a newly opened document; does nothing for the same one.
    pub(super) fn load(&mut self, session: &Session) {
        if self.document == Some(session.document_epoch) {
            return;
        }
        self.document = Some(session.document_epoch);
        self.sequences = session
            .project
            .sequences()
            .filter_map(|item| Some((item.id.0, Length::drawn_in(session.project.sequence(item.id)?.duration().seconds()))))
            .collect();
    }

    /// The room past `end`, the sequence's last clip end now, and whether the Timeline just grew to make it.
    pub(super) fn room(&mut self, sequence: u64, end: f64) -> (f64, bool) {
        let length = self.sequences.entry(sequence).or_insert_with(|| Length::usual(end));
        let grew = end > length.end && end + ROOM > length.reach;
        if grew {
            length.reach = end + ROOM;
        }
        length.end = end;
        // clips put back past the reach (a redo) are never left outside it
        length.reach = length.reach.max(end);
        ((length.reach + length.added - end).max(0.0), grew)
    }

    pub(super) fn added(&self, sequence: u64) -> f64 {
        self.sequences.get(&sequence).map_or(0.0, |length| length.added)
    }

    /// How long the Timeline of `sequence` is, the added time with it, in seconds.
    pub(super) fn total(&self, sequence: u64) -> f64 {
        self.sequences.get(&sequence).map_or(0.0, |length| length.reach + length.added)
    }

    pub(super) fn set_added(&mut self, sequence: u64, seconds: f64) {
        if let Some(length) = self.sequences.get_mut(&sequence) {
            length.added = if seconds.is_finite() { seconds.clamp(0.0, MAX_ADDED) } else { 0.0 };
        }
    }

    /// Reset Timeline Length: the same length opening the project would give.
    pub(super) fn reset(&mut self, sequence: u64) {
        if let Some(length) = self.sequences.get_mut(&sequence) {
            *length = Length::drawn_in(length.end);
        }
    }
}
