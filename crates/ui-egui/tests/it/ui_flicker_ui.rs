//! A window that nothing touches stays still: no colour changes from one frame to the next, and nothing keeps asking for
//! more frames.

use std::time::Duration;

use crate::support::{Drive, builder, demo_session, driver, launch, painted_rects, start};
use egui::Color32;
use filmcraft_ui_egui::frame_timing::{FASTEST_PACE_MS, Pacer};
use serde_json::json;

driver! { Driver {} }

impl Driver {
    /// The app opened as the other tests open it, with the easing the app has (the test harness turns it off) and the
    /// time stepped 1/60 s a frame as on a display.
    fn demo() -> Self {
        let (harness, tx) = launch(demo_session(), builder().with_step_dt(1.0 / 60.0));
        let d = start(Driver { harness, tx });
        d.harness.ctx.all_styles_mut(|style| style.animation_time = 1.0 / 12.0);
        d
    }

    /// Frames, with a pause of real time between groups of them so what works in the background can deliver.
    fn settle(&mut self) {
        for _ in 0..8 {
            self.frames(20);
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// How long the last frame asked to wait before the next one.
    fn repaint_delay(&self) -> Duration {
        self.harness.output().viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |viewport| viewport.repaint_delay)
    }

    /// Every filled rectangle of the last frame as (where, colour), in paint order.
    fn fills(&self) -> Vec<(String, Color32)> {
        painted_rects(&self.harness)
            .into_iter()
            .filter(|(shape, _)| shape.fill != Color32::TRANSPARENT)
            .map(|(shape, _)| (format!("{:.0?}", shape.rect), shape.fill))
            .collect()
    }
}

#[test]
fn an_idle_window_stops_asking_for_frames() {
    let mut d = Driver::demo();
    d.settle();
    let mut asked = 0;
    for _ in 0..60 {
        d.frames(1);
        if d.repaint_delay() < Duration::from_millis(500) {
            asked += 1;
        }
    }
    assert_eq!(asked, 0, "{asked} of 60 frames of a window nothing touches ask for another frame within half a second");
}

#[test]
fn nothing_changes_colour_while_the_window_is_left_alone() {
    let mut d = Driver::demo();
    d.settle();
    let mut before = d.fills();
    let mut changed = Vec::new();
    for n in 1..=120 {
        d.frames(1);
        let now = d.fills();
        if now != before {
            let differing = now.iter().zip(&before).filter(|(a, b)| a != b).count() + now.len().abs_diff(before.len());
            changed.push(format!("frame {n}: {differing} rectangles differ from the frame before"));
        }
        before = now;
    }
    assert!(
        changed.is_empty(),
        "{} of 120 frames differ from the frame before:\n  {}",
        changed.len(),
        changed.iter().take(8).cloned().collect::<Vec<_>>().join("\n  ")
    );
}

#[test]
fn nothing_changes_colour_while_a_menu_stays_open() {
    let mut d = Driver::demo();
    d.settle();
    d.ok("ui.click", json!({"x": 600.0, "y": 700.0, "button": "right"}));
    d.settle();
    let mut before = d.fills();
    let mut changed = 0;
    for _ in 0..120 {
        d.frames(1);
        let now = d.fills();
        changed += usize::from(now != before);
        before = now;
    }
    assert_eq!(changed, 0, "{changed} of 120 frames differ from the frame before while a menu stays open");
}

/// The colour of each rectangle, frame after frame, after something touched the window: a rectangle that goes from one
/// colour to another and back again is a flicker; one that goes from one colour to another and stays is an easing.
fn flickering(frames: &[Vec<(String, Color32)>]) -> Vec<String> {
    let mut out = Vec::new();
    let Some(first) = frames.first() else { return out };
    for index in 0..first.len() {
        let series: Vec<Option<&(String, Color32)>> = frames.iter().map(|frame| frame.get(index)).collect();
        let mut seen: Vec<Color32> = Vec::new();
        let mut last = None;
        for entry in series.iter().flatten() {
            if Some(entry.1) != last {
                if seen.contains(&entry.1) {
                    out.push(format!("{} goes back to {:?}", entry.0, entry.1));
                    break;
                }
                seen.push(entry.1);
                last = Some(entry.1);
            }
        }
    }
    out
}

#[test]
fn nothing_flickers_after_the_pointer_moves_or_clicks() {
    let mut d = Driver::demo();
    d.settle();
    let mut bad = Vec::new();
    for (name, step) in [("a move", 0), ("a click", 1), ("a move onto the timeline", 2)] {
        let at = [(300.0, 200.0), (900.0, 500.0), (700.0, 760.0)][step];
        if step == 1 {
            d.ok("ui.click", json!({"x": at.0, "y": at.1}));
        } else {
            d.ok("ui.move", json!({"x": at.0, "y": at.1}));
        }
        let mut shots = Vec::new();
        for _ in 0..40 {
            d.frames(1);
            shots.push(d.fills());
        }
        let found = flickering(&shots);
        if !found.is_empty() {
            bad.push(format!("after {name}: {} rectangles flicker, e.g. {}", found.len(), found.iter().take(4).cloned().collect::<Vec<_>>().join("; ")));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_frames_after_the_pointer_moves_follow_one_another_at_once() {
    // A screen that adapts its refresh to the frames it is given shows a faint flicker when they arrive unevenly, so for
    // a moment after the pointer is used the window keeps asking for the next frame at once instead of waiting for the
    // next input event.
    let mut d = Driver::demo();
    d.exec("mode.home", json!({}));
    d.settle();
    d.frames(1);
    assert!(d.repaint_delay() > Duration::from_millis(500), "the main page asks for another frame while nothing touches it: {:?}", d.repaint_delay());
    d.ok("ui.move", json!({"x": 900.0, "y": 500.0}));
    let mut waits = Vec::new();
    for _ in 0..12 {
        d.frames(1);
        waits.push(d.repaint_delay());
    }
    let late = waits.iter().filter(|wait| **wait > Duration::from_millis(2)).count();
    assert_eq!(late, 0, "{late} of 12 frames after the pointer moved did not ask for the next frame at once: {waits:?}");
}

/// The screens FilmCraft is held to: a frame must be ready within one refresh of a 144 Hz screen, the rate the other apps
/// on it draw at.
const SCREEN_HZ: f64 = 144.0;

/// Runs this test's process ahead of the other programs on the machine (a build running beside it, say), so the time a
/// frame takes is the frame's own and not the time it waited for a turn. Does nothing where it cannot.
fn run_ahead_of_other_programs() {
    #[cfg(windows)]
    {
        let command = format!("(Get-Process -Id {}).PriorityClass = 'High'", std::process::id());
        let _ = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &command]).output();
    }
}

/// What drawing the frames of the demo project costs while the pointer moves about on it: the work of the fastest
/// quarter of the frames in milliseconds (what a frame costs when nothing else slows it) and where the time of a frame
/// went.
fn frame_cost(d: &mut Driver) -> (f64, f64, String) {
    run_ahead_of_other_programs();
    d.settle();
    for n in 0..480 {
        let (x, y) = (300.0 + 40.0 * f64::from(n % 20), 300.0 + 20.0 * f64::from(n % 11));
        d.ok("ui.move", json!({"x": x, "y": y}));
        d.frames(1);
    }
    let stats = d.ok("perf.stats", json!({}));
    let ui = &stats["ui"];
    let mut parts: Vec<(String, f64)> =
        ui["panelMs"].as_object().map(|map| map.iter().map(|(name, ms)| (name.clone(), ms.as_f64().unwrap_or(0.0))).collect()).unwrap_or_default();
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let breakdown = parts.iter().map(|(name, ms)| format!("{name} {ms:.1}")).collect::<Vec<_>>().join(", ");
    (ui["workMs"]["best"].as_f64().unwrap_or(f64::NAN), ui["workMs"]["mean"].as_f64().unwrap_or(f64::NAN), breakdown)
}

#[test]
fn the_frames_are_ready_in_time_for_a_fast_screen() {
    // A screen that adapts its refresh rate to the frames it gets (FreeSync, G-Sync) shows the grey areas of the window
    // flickering when frames take longer than a refresh, and so come at an uneven pace or at a low one; it shows nothing
    // of it in the pictures themselves, which are identical from frame to frame. A frame that is ready within one refresh
    // keeps the screen at its top rate, where it does not flicker.
    let mut d = Driver::demo();
    let interval = 1000.0 / SCREEN_HZ;
    let (best, mean, breakdown) = frame_cost(&mut d);
    println!(
        "the fastest quarter of the frames of the demo project took {best:.1} ms (all frames {mean:.1} ms); a refresh of the screen is {interval:.1} ms; in each frame: {breakdown}"
    );
    assert!(best <= interval, "the fastest quarter of the frames took {best:.1} ms, more than one refresh ({interval:.1} ms); in each frame: {breakdown}");
}

/// A deterministic spread of 9 to 12 ms, with the last of them rare.
fn jittery(frame: usize) -> f32 {
    [9.0, 10.5, 9.5, 11.0, 10.0, 9.2, 10.8, 9.8, 12.0, 10.2][frame % 10]
}

/// The times from the end of each frame to the end of the next when every frame is held to the pace the pacer chose.
fn held_periods(frames: usize, natural: impl Fn(usize) -> f32) -> Vec<f32> {
    let mut pacer = Pacer::default();
    (0..frames)
        .map(|n| {
            let cycle = natural(n);
            let pace = pacer.observe(cycle);
            cycle + Pacer::wait_ms(pace, cycle)
        })
        .collect()
}

#[test]
fn uneven_frames_are_held_to_one_pace() {
    let held = held_periods(300, jittery);
    let steady = &held[100..];
    let (shortest, longest) = steady.iter().fold((f32::MAX, 0.0_f32), |(low, high), &p| (low.min(p), high.max(p)));
    let unheld = (0..300).map(jittery).fold(0.0_f32, f32::max) - (0..300).map(jittery).fold(f32::MAX, f32::min);
    assert!(longest - shortest < unheld / 4.0, "held frames still differ by {:.1} ms (unheld: {unheld:.1} ms)", longest - shortest);
}

#[test]
fn a_slow_frame_is_never_made_slower_and_a_fast_one_is_never_hurried() {
    let mut pacer = Pacer::default();
    for n in 0..100 {
        pacer.observe(jittery(n));
    }
    let pace = pacer.pace_ms();
    assert!(Pacer::wait_ms(pace, pace * 2.0) == 0.0, "a frame slower than the pace waited");
    assert!(Pacer::wait_ms(pace, pace / 2.0) > 0.0, "a frame faster than the pace did not wait");
}

#[test]
fn frames_are_never_held_to_a_pace_faster_than_the_screens_refresh() {
    let held = held_periods(200, |_| 2.0);
    assert!(held[100..].iter().all(|period| *period >= FASTEST_PACE_MS - 1e-3), "a frame came sooner than one refresh: {:?}", &held[100..110]);
}

#[test]
fn a_pause_does_not_slow_the_pace() {
    let mut pacer = Pacer::default();
    for n in 0..100 {
        pacer.observe(jittery(n));
    }
    let before = pacer.pace_ms();
    for _ in 0..50 {
        pacer.observe(5000.0);
    }
    assert!((pacer.pace_ms() - before).abs() < 1e-3, "a pause with nothing to draw changed the pace from {before} to {}", pacer.pace_ms());
}
