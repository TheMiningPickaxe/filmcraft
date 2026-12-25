//! What the window's frames really cost and how evenly they arrive.
//!
//! `FilmcraftApp::fps` is a smoothed rate of the logic passes and says nothing about uneven frames; a screen that adapts
//! its refresh rate to the frames it gets shows uneven frames as a flicker of its grey areas. This keeps the last
//! [`WINDOW`] frames' own work time and the time from one frame's start to the next, for `perf.stats` and the tests.

use std::collections::VecDeque;
use std::time::Duration;

use web_time::Instant;

/// How many of the latest frames are kept.
const WINDOW: usize = 240;

#[derive(Default)]
pub struct FrameTiming {
    started: Option<(Instant, Option<Duration>)>,
    previous_start: Option<Instant>,
    /// (work, start to previous start, processor time of the window's thread) in milliseconds, one per frame. The
    /// processor time is what the frame costs by itself: the work time also counts the time other programs on the
    /// machine took the thread away.
    frames: VecDeque<(f32, f32, f32)>,
    total: u64,
    /// The smoothed time each shown panel's own drawing took, in milliseconds.
    panels: Vec<(String, f32)>,
    /// Holds the frames to one even pace when switched on ([`FrameTiming::pace`]).
    pacer: Option<Pacer>,
    /// When the last frame's pass ended (after any wait for its turn).
    previous_end: Option<Instant>,
}

/// The fastest pace frames are held to: one refresh of a 144 Hz screen. A screen that is faster gets frames as fast as
/// the window can draw them; no frame is held back to a slower pace than the window needs.
pub const FASTEST_PACE_MS: f32 = 1000.0 / 144.0;

/// How long a frame (the time from the end of one pass to the end of the next, with no waiting) may take before it
/// counts as a pause with nothing to draw and not as a slow frame, in milliseconds.
const PAUSE_MS: f32 = 100.0;

/// Chooses the pace the window's frames are held to.
///
/// A screen that adapts its refresh rate to the frames it gets (FreeSync, G-Sync) shows the grey areas of a window
/// flickering when the frames come at an uneven pace, as they do when each is shown the moment it is ready and the
/// drawing takes 9 ms, then 12, then 10. Holding every frame to the same pace keeps the screen at one rate, a steady
/// one. The pace is the time nearly every frame takes by itself with a little room over, and no faster than the
/// screens FilmCraft is built for ([`FASTEST_PACE_MS`]).
#[derive(Default)]
pub struct Pacer {
    /// The latest unheld frame times in milliseconds.
    cycles: VecDeque<f32>,
    /// The pace in milliseconds, 0 until enough frames were seen.
    pace: f32,
}

impl Pacer {
    /// How many frames are looked at, and how many are wanted before the first pace is chosen.
    const LOOKBACK: usize = 90;
    const WARM_UP: usize = 20;
    /// The room over the frame time nearly every frame fits in.
    const ROOM: f32 = 1.1;
    /// The slowest pace, below which a window is slow rather than uneven.
    const SLOWEST_MS: f32 = 40.0;

    /// A frame took `cycle_ms` with no waiting; returns the pace to hold the next frames to, in milliseconds (0: none
    /// yet). A slower pace is taken at once, a faster one slowly, so the pace does not itself wobble.
    pub fn observe(&mut self, cycle_ms: f32) -> f32 {
        if !cycle_ms.is_finite() || cycle_ms <= 0.0 || cycle_ms > PAUSE_MS {
            return self.pace;
        }
        if self.cycles.len() == Self::LOOKBACK {
            self.cycles.pop_front();
        }
        self.cycles.push_back(cycle_ms);
        if self.cycles.len() < Self::WARM_UP {
            return self.pace;
        }
        let mut sorted: Vec<f32> = self.cycles.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let nearly_all = sorted[(sorted.len() * 9 / 10).min(sorted.len() - 1)];
        let wanted = (nearly_all * Self::ROOM).clamp(FASTEST_PACE_MS, Self::SLOWEST_MS);
        self.pace = if self.pace == 0.0 || wanted > self.pace { wanted } else { self.pace + (wanted - self.pace) * 0.02 };
        self.pace
    }

    /// How long the frame that took `cycle_ms` waits before it is shown, so frames come `pace` apart.
    pub fn wait_ms(pace: f32, cycle_ms: f32) -> f32 {
        if pace <= 0.0 { 0.0 } else { (pace - cycle_ms).max(0.0) }
    }

    /// The pace now, in milliseconds (0: none yet).
    pub fn pace_ms(&self) -> f32 {
        self.pace
    }
}

/// Mean, 95th percentile, worst and best (the mean of the fastest quarter, which another program busy on the same
/// machine hardly moves) of a list of milliseconds.
fn spread(mut values: Vec<f32>) -> serde_json::Value {
    if values.is_empty() {
        return serde_json::json!({"mean": 0.0, "p95": 0.0, "max": 0.0, "best": 0.0});
    }
    values.sort_by(f32::total_cmp);
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    let p95 = values[((values.len() as f32 * 0.95) as usize).min(values.len() - 1)];
    let quarter = &values[..values.len().div_ceil(4)];
    let best = quarter.iter().sum::<f32>() / quarter.len() as f32;
    serde_json::json!({"mean": mean, "p95": p95, "max": values[values.len() - 1], "best": best})
}

impl FrameTiming {
    /// A frame's UI pass starts.
    pub fn begin(&mut self) {
        self.started = Some((Instant::now(), crate::frames::thread_cpu_time()));
    }

    /// The frame's UI pass is done.
    pub fn end(&mut self) {
        let Some((start, cpu_start)) = self.started.take() else { return };
        let work = start.elapsed();
        let cpu = cpu_start.zip(crate::frames::thread_cpu_time()).map_or(work, |(from, to)| to.saturating_sub(from));
        let gap = self.previous_start.map_or(Duration::ZERO, |previous| start.duration_since(previous));
        self.previous_start = Some(start);
        self.total += 1;
        if self.frames.len() == WINDOW {
            self.frames.pop_front();
        }
        self.frames.push_back((work.as_secs_f32() * 1000.0, gap.as_secs_f32() * 1000.0, cpu.as_secs_f32() * 1000.0));
        self.hold_to_pace(start, work);
    }

    /// Hold this and the following frames to one even pace (the real window only; a test harness has no screen).
    pub fn pace(&mut self, on: bool) {
        self.pacer = on.then(Pacer::default);
        self.previous_end = None;
    }

    /// After a pass: wait until it is this frame's turn, so frames are shown the same time apart.
    fn hold_to_pace(&mut self, start: Instant, work: Duration) {
        let Some(pacer) = self.pacer.as_mut() else { return };
        // What this frame took with no waiting: from the end of the last pass (after its wait) to the end of this one.
        let cycle_ms = self.previous_end.map_or(f32::NAN, |end| start.duration_since(end).as_secs_f32() * 1000.0 + work.as_secs_f32() * 1000.0);
        let pace = pacer.observe(cycle_ms);
        let wait = Pacer::wait_ms(pace, cycle_ms);
        let mut now = Instant::now();
        if wait > 0.0 {
            sleep_until(now + Duration::from_secs_f32(wait / 1000.0));
            now = Instant::now();
        }
        self.previous_end = Some(now);
    }

    /// A panel was drawn, and took `took`.
    pub fn panel(&mut self, kind: crate::dock::PanelKind, took: Duration) {
        self.scope(&format!("{kind:?}"), took);
    }

    /// A named part of the frame (the input hook, the header, the dock, ...) took `took`.
    pub fn scope(&mut self, name: &str, took: Duration) {
        let ms = took.as_secs_f32() * 1000.0;
        match self.panels.iter_mut().find(|(known, _)| known == name) {
            Some((_, mean)) => *mean += (ms - *mean) * 0.05,
            None => self.panels.push((name.to_owned(), ms)),
        }
    }

    /// The counters of `perf.stats` → `ui`: frames drawn so far, the work of a frame, and the gap between frames that
    /// followed each other within a quarter second (a longer gap is a pause with nothing to draw, not a slow frame).
    pub fn report(&self) -> serde_json::Value {
        let busy_gaps = self.frames.iter().skip(1).map(|&(_, gap, _)| gap).filter(|gap| *gap > 0.0 && *gap < 250.0).collect();
        serde_json::json!({
            "frames": self.total,
            "paceMs": self.pacer.as_ref().map(Pacer::pace_ms),
            "workMs": spread(self.frames.iter().map(|&(work, _, _)| work).collect()),
            "cpuMs": spread(self.frames.iter().map(|&(_, _, cpu)| cpu).collect()),
            "gapMs": spread(busy_gaps),
            "panelMs": self.panels.iter().map(|(name, ms)| (name.clone(), serde_json::json!(ms))).collect::<serde_json::Map<_, _>>(),
        })
    }
}

/// Waits until `deadline`: asleep for most of it, then spinning for the last moments, as a sleep can overshoot by a
/// millisecond or more.
fn sleep_until(deadline: Instant) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        const SPIN: Duration = Duration::from_micros(1500);
        let now = Instant::now();
        if let Some(asleep) = deadline.checked_duration_since(now).and_then(|left| left.checked_sub(SPIN)) {
            std::thread::sleep(asleep);
        }
        while Instant::now() < deadline {
            std::hint::spin_loop();
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = deadline;
}
