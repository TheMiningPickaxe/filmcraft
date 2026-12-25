//! A track pane's rows as the track sliders measure them: from V1 or A1 outward, each with its own height factor,
//! then the third of a height left free for a new track. A position in rows (2.5 is half way into the third row) keeps
//! naming the same place while every height changes, also when some track lines were dragged taller or shorter, so the
//! snap points stay on the track lines.

use super::super::sliders::line_height;

/// The room left past the last track, in rows.
const FREE: f32 = 1.0 / 3.0;

#[derive(Clone, Copy)]
pub(in crate::panels::timeline) struct Rows<'a> {
    /// Each track's height factor, V1 or A1 first; 1 unless its line was dragged.
    pub scales: &'a [f32],
    /// The least and the most height the Timeline widget draws a row at, whatever the track asks for.
    pub least: f32,
    pub most: f32,
    /// Whether the widget leaves a whole empty row past the last track once the rows scroll, as it does over the video
    /// tracks.
    pub lead: bool,
}

impl Rows<'_> {
    pub(super) fn count(self) -> f32 {
        self.scales.len() as f32
    }

    /// The last position: every track and the free third.
    pub(super) fn end(self) -> f32 {
        self.count() + FREE
    }

    /// The content counted in track heights, what the shortest zoom is worked out from.
    pub(super) fn slots(self) -> f32 {
        self.scales.iter().sum::<f32>() + FREE
    }

    /// The content's height at `track_h`.
    pub(super) fn content(self, track_h: f32) -> f32 {
        self.distance(self.end(), track_h).max(track_h)
    }

    /// How far the pane scrolls at most, as the widget scrolls it: with `lead`, to a whole row past the last track.
    pub(super) fn max_scroll(self, track_h: f32, window_h: f32) -> f32 {
        let tracks = self.distance(self.count(), track_h);
        let past = match self.scales.len().checked_sub(1) {
            Some(last) if self.lead && tracks > window_h + 0.5 => tracks + self.row(last, track_h),
            _ => self.content(track_h),
        };
        (past - window_h).max(0.0)
    }

    /// One row's height as drawn; the room past the last track is measured in plain track heights.
    fn row(self, index: usize, track_h: f32) -> f32 {
        self.scales.get(index).map_or(track_h, |scale| line_height(track_h, *scale).min(self.most).max(self.least))
    }

    /// How far position `at` is from the pane's fixed end.
    pub(super) fn distance(self, at: f32, track_h: f32) -> f32 {
        let whole = (at.max(0.0).floor() as usize).min(self.scales.len());
        (0..whole).map(|index| self.row(index, track_h)).sum::<f32>() + (at - whole as f32) * self.row(whole, track_h)
    }

    /// The position `distance` away from the pane's fixed end: the reverse of [`Self::distance`].
    pub(super) fn position(self, distance: f32, track_h: f32) -> f32 {
        let mut top = 0.0;
        for index in 0..self.scales.len() {
            let height = self.row(index, track_h);
            if distance < top + height {
                return index as f32 + (distance - top) / height;
            }
            top += height;
        }
        self.count() + (distance - top) / track_h
    }

    /// The track height at which positions `from` and `to` are `distance` apart.
    pub(super) fn height_between(self, from: f32, to: f32, distance: f32) -> Option<f32> {
        if !(distance.is_finite() && distance > 0.0 && to - from > 1e-6) {
            return None;
        }
        // Rows grow in step with the track height, so one division is exact until a row reaches its limit.
        let factor = |at: f32| {
            let whole = (at.max(0.0).floor() as usize).min(self.scales.len());
            self.scales.iter().take(whole).sum::<f32>() + (at - whole as f32) * self.scales.get(whole).copied().unwrap_or(1.0)
        };
        let span = |track_h: f32| self.distance(to, track_h) - self.distance(from, track_h);
        let direct = distance / (factor(to) - factor(from));
        if direct.is_finite() && direct > 0.0 && (span(direct) - distance).abs() < 0.01 {
            return Some(direct);
        }
        // A row at its limit: the span still only grows with the track height, so it can be closed in on.
        let (mut low, mut high) = (0.5_f32, 100_000.0_f32);
        for _ in 0..48 {
            let middle = (low + high) * 0.5;
            if span(middle) < distance {
                low = middle;
            } else {
                high = middle;
            }
        }
        Some(high)
    }
}
