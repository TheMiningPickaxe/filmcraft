//! Headless UI tests of the Timeline sliders' settings menus and behaviour: where a menu opens, how fast its flyouts
//! appear, how the popups are drawn, how a drag of the zoom bar feels, what Invert Scrolling does, the divider's reset,
//! the track sliders' alternate position and the menu that brings back hidden sliders.

use std::time::{Duration, Instant};

use crate::support::{Drive, builder, demo_session, driver, f32x4, launch, painted_rects, start};
use egui::{Pos2, Rect, pos2, vec2};
use serde_json::{Value, json};

driver! {
    Driver {
        /// Where the pointer was last put by `move_to`.
        pointer: Pos2,
    }
}

impl Driver {
    /// The demo project in a window tall enough that a settings menu fits above or below any point of a slider.
    fn tall_window(alternate_slider: bool, alternate_tracks: bool) -> Self {
        let mut session = demo_session();
        session.execute("sequence.snap", json!({"on": false})).expect("snapping off");
        let (harness, tx) = launch(session, builder().with_size(vec2(1600.0, 1400.0)).with_step_dt(1.0 / 60.0));
        let mut d = start(Driver { harness, tx, pointer: Pos2::ZERO });
        d.app().session.state.timeline_ui.alternate_slider_position = alternate_slider;
        d.app().session.state.timeline_ui.track_slider_alternate_position = alternate_tracks;
        d.frames(4);
        d
    }

    /// The usual window, stepped 1/60 s a frame as on a display.
    fn display() -> Self {
        let (harness, tx) = launch(demo_session(), builder().with_step_dt(1.0 / 60.0));
        start(Driver { harness, tx, pointer: Pos2::ZERO })
    }

    fn rect(&mut self, id: &str) -> Rect {
        let [x, y, w, h] = f32x4(self.expect_rect(id));
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    fn rect_if_present(&mut self, id: &str) -> Option<Rect> {
        self.element(id).map(|[x, y, w, h]| Rect::from_min_size(pos2(x, y), vec2(w, h)))
    }

    fn screen(&mut self) -> Rect {
        self.harness.ctx.content_rect()
    }

    /// The time the app's clock reads, in seconds.
    fn now(&mut self) -> f64 {
        self.harness.ctx.input(|input| input.time)
    }

    /// Run frames until `seconds` of the app's own clock have passed.
    fn wait(&mut self, seconds: f64) {
        let until = self.now() + seconds;
        while self.now() < until {
            self.frames(1);
        }
    }

    /// Move the pointer to `to` in a single event, as a fast mouse does, and run one frame.
    fn jump_to(&mut self, to: Pos2) {
        self.harness.input_mut().events.push(egui::Event::PointerMoved(to));
        self.pointer = to;
        self.frames(1);
    }

    /// Move the pointer to `to` a few points a frame, as a mouse does, then settle.
    fn move_to(&mut self, to: Pos2) {
        let from = self.pointer;
        let steps = ((to - from).length() / 20.0).ceil().max(1.0) as usize;
        for i in 1..=steps {
            self.harness.input_mut().events.push(egui::Event::PointerMoved(from + (to - from) * (i as f32 / steps as f32)));
            self.frames(1);
        }
        self.pointer = to;
        self.frames(2);
    }

    fn secondary_click(&mut self, at: Pos2) {
        self.ok("ui.click", json!({"x": at.x, "y": at.y, "button": "right"}));
        self.pointer = at;
        self.frames(6);
    }

    /// The delay the last frame asked for before the next one (`Duration::MAX` when it asked for none).
    fn repaint_delay(&mut self) -> Duration {
        self.harness.output().viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |viewport| viewport.repaint_delay)
    }

    fn press(&mut self, at: Pos2) {
        let events = &mut self.harness.input_mut().events;
        events.push(egui::Event::PointerMoved(at));
        events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        self.pointer = at;
        self.frames(1);
    }

    fn release(&mut self, at: Pos2) {
        self.harness.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        self.frames(2);
    }

    /// The view as the zoom bar and the wheel move it: (target scroll, target zoom, video scroll, audio scroll).
    fn view(&mut self) -> (f64, f64, f32, f32) {
        let v = &self.app().ui.timeline;
        (v.target_scroll, v.target_pps, v.v_scroll, v.a_scroll)
    }

    /// The demo sequence with enough tracks to scroll both halves, at a known zoom.
    fn scrollable() -> Self {
        let mut d = Driver::display();
        d.exec("sequence.addTracks", json!({"video": 12, "audio": 12}));
        d.ok("ui.set", json!({"timeline": {"pps": 50.0, "scroll": 40.0}}));
        d.frames(6);
        d
    }

    /// Turn the wheel over the tracks (`fy`: 0.2 is among the video tracks, 0.8 among the audio tracks).
    fn wheel(&mut self, fy: f64, dx: f64, dy: f64, modifiers: Value) {
        self.ok("ui.scroll", json!({"id": "timeline.tracks", "fx": 0.5, "fy": fy, "dx": dx, "dy": dy, "modifiers": modifiers}));
        self.frames(4);
    }
}

/// A repeatable stream of numbers in `0..1`, so the "random" points of a test are the same on every run and a failure
/// can be reproduced.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) as f64 / (1u64 << 53) as f64) as f32
    }
}

/// Whether `frame` has the pointer `mouse` on a corner of it, the corner a perfectly square window would put there:
/// the left edge when the window opens to the right, the right edge when it opens to the left, the top edge when it
/// opens down and the bottom edge when it opens up; and the whole window inside the screen. A side the window would not
/// fit on is not one it may open to.
fn mouse_on_corner(mouse: Pos2, frame: Rect, screen: Rect) -> Result<(), String> {
    const TOLERANCE: f32 = 1.5;
    let (w, h) = (frame.width(), frame.height());
    let near = |a: f32, b: f32| (a - b).abs() <= TOLERANCE;
    let right = mouse.x + w <= screen.right() + TOLERANCE;
    let left = mouse.x - w >= screen.left() - TOLERANCE;
    let below = mouse.y + h <= screen.bottom() + TOLERANCE;
    let above = mouse.y - h >= screen.top() - TOLERANCE;
    let mut problems = Vec::new();
    if !((right && near(frame.min.x, mouse.x)) || (left && near(frame.max.x, mouse.x))) {
        problems.push(format!(
            "horizontally the mouse (x {:.1}) is not on the window's left edge ({:.1}) or right edge ({:.1}); it fits to the right: {right}, to the left: {left}",
            mouse.x, frame.min.x, frame.max.x
        ));
    }
    if !((below && near(frame.min.y, mouse.y)) || (above && near(frame.max.y, mouse.y))) {
        problems.push(format!(
            "vertically the mouse (y {:.1}) is not on the window's top edge ({:.1}) or bottom edge ({:.1}); it fits below: {below}, above: {above}",
            mouse.y, frame.min.y, frame.max.y
        ));
    }
    if !screen.expand(TOLERANCE).contains_rect(frame) {
        problems.push(format!("the window {frame:?} is not inside the screen {screen:?}"));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("; ")) }
}

/// The slider whose settings menu is under test: the zoom bar, or one of the two track sliders.
struct Slider {
    name: &'static str,
    /// The track the slider's thumb moves along: a right click anywhere on it opens the menu.
    track: &'static str,
    /// The menu's visible frame.
    frame: &'static str,
}

const SLIDERS: [Slider; 3] = [
    Slider { name: "timeline slider", track: "timeline.zoomBar.track", frame: "timeline.zoomBar.settings.frame" },
    Slider { name: "video track slider", track: "timeline.trackSlider.video.track", frame: "timeline.trackSlider.settings.frame" },
    Slider { name: "audio track slider", track: "timeline.trackSlider.audio.track", frame: "timeline.trackSlider.settings.frame" },
];

/// A settings menu opens with the mouse on the corner a perfectly square window would put there, for both sliders, at
/// four points along each, in each direction the menu can open: right or left of the mouse, and down or up from it.
#[test]
fn the_settings_menus_open_on_the_mouse() {
    let mut seed = Random(0x9e37_79b9_7f4a_7c15);
    let mut failures = Vec::new();
    // the default places, and the alternate ones (the timeline slider at the top, the track sliders on the left)
    for (alternate_slider, alternate_tracks) in [(false, false), (true, true)] {
        for slider in &SLIDERS {
            for point in 0..4 {
                let mut d = Driver::tall_window(alternate_slider, alternate_tracks);
                let track = d.rect(slider.track);
                let at =
                    pos2(track.min.x + 1.0 + seed.next() * (track.width() - 2.0).max(0.0), track.min.y + 1.0 + seed.next() * (track.height() - 2.0).max(0.0));
                d.secondary_click(at);
                let screen = d.screen();
                let place = format!(
                    "{} (alternate slider {alternate_slider}, alternate tracks {alternate_tracks}) right-clicked at {at:?}, point {point}",
                    slider.name
                );
                match d.rect_if_present(slider.frame) {
                    None => failures.push(format!("{place}: no settings menu opened")),
                    Some(frame) => {
                        if let Err(problem) = mouse_on_corner(at, frame, screen) {
                            failures.push(format!("{place}: {problem}"));
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of 24 menus did not open on the mouse:\n{}", failures.len(), failures.join("\n"));
}

/// The settings menu of `slider`, open, with the pointer resting on its top.
fn open_settings(d: &mut Driver, slider: &Slider) -> Rect {
    let track = d.rect(slider.track);
    d.secondary_click(track.center());
    let frame = d.rect(slider.frame);
    d.move_to(pos2(frame.center().x, frame.min.y + 6.0));
    d.frames(30);
    frame
}

/// Hovering the Slider Minimap row of the Timeline's menu opens its flyout, and the flyout goes away three seconds after
/// the pointer leaves it, however the keep-alive was earned, without the user touching the mouse again.
#[test]
fn the_minimap_flyout_disappears_three_seconds_after_the_pointer_leaves() {
    let mut d = Driver::tall_window(false, false);
    open_settings(&mut d, &SLIDERS[0]);
    let row = d.rect("timeline.zoomBar.settings.sliderMinimap");
    d.move_to(row.center());
    assert!(d.has("timeline.zoomBar.settings.minimapFlyout"), "hovering the Slider Minimap row opens its flyout");

    // work in a colour picker: that keeps the flyout for three seconds after the pointer leaves it
    let swatch = d.rect("timeline.zoomBar.settings.positionIndicatorColor.swatch");
    d.move_to(swatch.center());
    d.ok("ui.click", json!({"x": swatch.center().x, "y": swatch.center().y}));
    d.frames(3);
    assert!(d.has("timeline.zoomBar.settings.positionIndicatorColor.wheel"), "the colour picker opened");
    let wheel = d.rect("timeline.zoomBar.settings.positionIndicatorColor.wheel");
    d.move_to(wheel.center());
    d.frames(3);

    // the pointer leaves everything, in one jump to a place far from the menu, its flyout and the picker
    d.jump_to(pos2(40.0, 40.0));
    d.frames(2);
    assert!(d.has("timeline.zoomBar.settings.minimapFlyout"), "the flyout is kept for a moment after the pointer left");
    // nothing moves from now on: the app has to wake itself to take the flyout away
    let delay = d.repaint_delay();
    assert!(delay <= Duration::from_secs(4), "the app asked to be woken again within the three seconds, not {delay:?} later");
    let left_at = d.now();
    d.wait(2.5);
    assert!(d.has("timeline.zoomBar.settings.minimapFlyout"), "still open two and a half seconds after the pointer left");
    d.wait(1.5);
    assert!(!d.has("timeline.zoomBar.settings.minimapFlyout"), "gone {:.1} s after the pointer left it", d.now() - left_at);
}

/// The Controls flyout of the Timeline's menu and of the track sliders' menu, like the Minimap flyout, is open by the
/// frame after the pointer arrives on its row, and its frames cost no more than the menu's own.
#[test]
fn the_flyouts_open_the_frame_after_the_pointer_arrives() {
    let mut failures = Vec::new();
    let mut budgets = Vec::new();
    for (slider, row, flyout) in [
        (&SLIDERS[0], "timeline.zoomBar.settings.sliderMinimap", "timeline.zoomBar.settings.minimapFlyout"),
        (&SLIDERS[0], "timeline.zoomBar.settings.controls", "timeline.zoomBar.settings.controlsFlyout"),
        (&SLIDERS[1], "timeline.trackSlider.settings.controls", "timeline.trackSlider.settings.controlsFlyout"),
    ] {
        let mut d = Driver::tall_window(false, false);
        open_settings(&mut d, slider);
        let baseline = {
            let started = Instant::now();
            d.frames(10);
            started.elapsed() / 10
        };
        let target = d.rect(row).center();
        // one jump onto the row: the user's hand does not hover for a second first
        let mut opened_after = None;
        let mut slowest = Duration::ZERO;
        d.harness.input_mut().events.push(egui::Event::PointerMoved(target));
        d.pointer = target;
        for frame in 1..=40 {
            let started = Instant::now();
            d.frames(1);
            slowest = slowest.max(started.elapsed());
            if opened_after.is_none() && d.has(flyout) {
                opened_after = Some(frame);
            }
        }
        match opened_after {
            Some(frame) if frame <= 2 => {}
            Some(frame) => failures.push(format!("{flyout} opened {frame} frames after the pointer arrived on {row}")),
            None => failures.push(format!("{flyout} did not open within 40 frames of the pointer arriving on {row}")),
        }
        budgets.push(format!("{flyout}: slowest frame {slowest:?} (a frame without it {baseline:?})"));
        // a flyout that is open costs a frame about what it did without it
        if slowest > baseline * 8 + Duration::from_millis(250) {
            failures.push(format!("{flyout} made a frame take {slowest:?} where a frame took {baseline:?} before it opened"));
        }
    }
    assert!(failures.is_empty(), "{}\n{}", failures.join("\n"), budgets.join("\n"));
}

/// No popup the sliders draw has the thin grey outline egui's popup frame comes with: the two settings menus, the flyouts
/// beside them and the colour picker.
#[test]
fn the_popups_have_no_outline() {
    let mut d = Driver::tall_window(false, false);
    let mut frames = Vec::new();
    open_settings(&mut d, &SLIDERS[0]);
    let row = d.rect("timeline.zoomBar.settings.sliderMinimap");
    d.move_to(row.center());
    let swatch = d.rect("timeline.zoomBar.settings.positionIndicatorColor.swatch");
    d.move_to(swatch.center());
    d.ok("ui.click", json!({"x": swatch.center().x, "y": swatch.center().y}));
    d.frames(3);
    for id in ["timeline.zoomBar.settings.frame", "timeline.zoomBar.settings.minimapFlyout", "timeline.zoomBar.settings.positionIndicatorColor.frame"] {
        frames.push((id, d.rect(id)));
    }
    // the Controls flyout replaces the Minimap flyout once the pointer goes to its row
    let controls = d.rect("timeline.zoomBar.settings.controls");
    d.move_to(controls.center());
    d.frames(5);
    frames.push(("timeline.zoomBar.settings.controlsFlyout", d.rect("timeline.zoomBar.settings.controlsFlyout")));
    let outlined = outlined_frames(&d, &frames);

    let mut tracks = Driver::tall_window(false, false);
    open_settings(&mut tracks, &SLIDERS[1]);
    let controls = tracks.rect("timeline.trackSlider.settings.controls");
    tracks.move_to(controls.center());
    tracks.frames(5);
    let track_frames = [
        ("timeline.trackSlider.settings.frame", tracks.rect("timeline.trackSlider.settings.frame")),
        ("timeline.trackSlider.settings.controlsFlyout", tracks.rect("timeline.trackSlider.settings.controlsFlyout")),
    ];
    let mut outlined = outlined;
    outlined.extend(outlined_frames(&tracks, &track_frames));
    assert!(outlined.is_empty(), "these popups are drawn with an outline: {outlined:?}");
}

/// The ids among `frames` whose rect is drawn with a visible stroke.
fn outlined_frames(d: &Driver, frames: &[(&'static str, Rect)]) -> Vec<&'static str> {
    let shapes = painted_rects(&d.harness);
    frames
        .iter()
        .filter(|(_, frame)| {
            shapes.iter().any(|(shape, _)| {
                let near = |a: Pos2, b: Pos2| (a - b).abs().max_elem() <= 2.0;
                near(shape.rect.min, frame.min) && near(shape.rect.max, frame.max) && shape.stroke.width > 0.0 && shape.stroke.color.a() > 0
            })
        })
        .map(|(id, _)| *id)
        .collect()
}

/// Dragging an end of the zoom bar's thumb from the whole timeline in to the closest zoom moves the view evenly: a frame
/// steps the zoom about as far as the pointer's step asks, never none and then a leap, and the thumb's edge stays under
/// the pointer. With Playhead Centering on and off, and for both ends.
#[test]
fn dragging_a_zoom_bar_end_is_smooth() {
    let mut failures = Vec::new();
    let mut reports = Vec::new();
    for centering in [true, false] {
        for right_end in [true, false] {
            let mut d = Driver::tall_window(false, false);
            // the test harness has no easing of its own; the app has it, and the Timeline widget eases the zoom it shows
            d.harness.ctx.all_styles_mut(|style| style.animation_time = 1.0 / 12.0);
            d.app().session.state.timeline_ui.playhead_centering = centering;
            d.exec("playhead.set", json!({"timecode": "00:00:08:00"}));
            // the whole timeline in view: the thumb is the whole track
            d.ok("ui.set", json!({"timeline": {"pps": 0.0001, "scroll": 0.0}}));
            d.frames(30);
            let track = d.rect("timeline.zoomBar.track");
            let thumb = d.rect("timeline.zoomBar");
            let y = thumb.center().y;
            let (start_x, direction) = if right_end { (thumb.max.x - 3.0, -1.0) } else { (thumb.min.x + 3.0, 1.0) };
            let pps_start = d.app().ui.timeline.pps;
            d.press(pos2(start_x, y));
            // the pointer travels 4 points a frame across the track, the speed of a deliberate drag
            let mut samples: Vec<(f32, f64, Rect, f64, f64, f64)> = Vec::new();
            let mut slowest = Duration::ZERO;
            // an end can travel from the track's edge to its middle, where the thumb is as small as it gets: that far, no further
            let steps = ((track.width() / 2.0 - 30.0) / 4.0) as usize;
            for step in 1..=steps {
                let x = start_x + direction * 4.0 * step as f32;
                d.harness.input_mut().events.push(egui::Event::PointerMoved(pos2(x, y)));
                let started = Instant::now();
                d.frames(1);
                slowest = slowest.max(started.elapsed());
                // the zoom the Timeline shows (the widget eases it), which is what the user sees move
                let app = d.app();
                let pps = app.tl.axis.as_ref().map_or(app.ui.timeline.pps, |axis| axis.view.points_per_second);
                let asked = app.ui.timeline.pps;
                let start = app.tl.axis.as_ref().map_or(app.ui.timeline.scroll, |axis| axis.view.start.seconds());
                let asked_scroll = app.ui.timeline.scroll;
                let shown = d.rect("timeline.zoomBar");
                samples.push((x, pps, shown, asked, start, asked_scroll));
            }
            let end_x = start_x + direction * 4.0 * steps as f32;
            d.release(pos2(end_x, y));
            let label = format!("{} end, Playhead Centering {}", if right_end { "right" } else { "left" }, if centering { "on" } else { "off" });
            let zoomed_in = samples.last().map_or(pps_start, |s| s.1) / pps_start;
            if zoomed_in < 4.0 {
                failures.push(format!("{label}: the drag only zoomed in {zoomed_in:.1}x"));
                continue;
            }
            // 1. the zoom steps: the log of the zoom per frame
            let mut steps_taken = Vec::new();
            let mut last = pps_start;
            for (_, pps, _, _, _, _) in &samples {
                steps_taken.push((pps / last).ln());
                last = *pps;
            }
            let moving: Vec<f64> = steps_taken.iter().copied().filter(|step| *step != 0.0).collect();
            let stalls = steps_taken.len() - moving.len();
            let backwards = steps_taken.iter().filter(|step| **step < -1e-9).count();
            let mean = moving.iter().sum::<f64>() / moving.len().max(1) as f64;
            // a frame whose step is more than three times the mean or less than a third of it is a twitch
            let twitches = steps_taken.iter().filter(|step| **step > mean * 3.0 || **step < mean / 3.0).count();
            // 2. the thumb's edge: each frame moves it about as far as the last, never a leap and then a rest
            let edge: Vec<f32> = samples.iter().map(|(_, _, shown, _, _, _)| if right_end { shown.max.x } else { shown.min.x }).collect();
            let deltas: Vec<f32> = edge.windows(2).map(|pair| (pair[1] - pair[0]).abs()).skip(3).collect();
            // the edge's speed never changes by more than the pointer's own step (4 points) from one frame to the next
            // (Playhead Centering moves the view about the playhead, so the edge may move faster or slower than the pointer)
            let edge_twitches = deltas.windows(2).filter(|pair| (pair[1] - pair[0]).abs() > 4.0).count();
            // 3. the thumb's edge stays near the pointer when the view follows it as is (Playhead Centering moves the
            // view about the playhead as the zoom closes in, which carries the thumb with it)
            let drift =
                samples.iter().skip(4).map(|(x, _, shown, _, _, _)| (if right_end { shown.max.x } else { shown.min.x } - x).abs()).fold(0.0f32, f32::max);
            // 4. the Timeline itself follows: what it draws in the next frame is what the slider asked for in this one (the
            // widget draws before the slider moves, so one frame is the whole delay). An eased Timeline trails behind.
            let zoom_lag = samples.windows(2).skip(4).map(|pair| (pair[1].1 / pair[0].3).ln().abs()).fold(0.0f64, f64::max);
            let start_lag = samples.windows(2).skip(4).map(|pair| ((pair[1].4 - pair[0].5).abs() * pair[0].3) as f32).fold(0.0f32, f32::max);
            reports.push(format!(
                "{label}: {} frames, {stalls} stalled, {backwards} backwards, {twitches} twitching, the thumb's edge twitching {edge_twitches} times and up to {drift:.1} points from the pointer, the Timeline's zoom a frame later off the slider's by up to {:.1}% and its left edge by up to {start_lag:.1} points, slowest frame {slowest:?}",
                steps_taken.len(),
                (zoom_lag.exp() - 1.0) * 100.0
            ));
            let drifting = !centering && drift > 14.0;
            if stalls > 2
                || backwards > 0
                || twitches > steps_taken.len() / 10
                || edge_twitches > deltas.len() / 10
                || drifting
                || zoom_lag > 0.01
                || start_lag > 3.0
            {
                failures.push(format!("{label}: {}", reports.last().cloned().unwrap_or_default()));
            }
        }
    }
    assert!(failures.is_empty(), "the drag is not smooth:\n{}\n\nall four:\n{}", failures.join("\n"), reports.join("\n"));
}

/// Invert Scrolling turns the wheel over the tracks around: time scrolls the other way, the rows scroll the other way and
/// Shift + wheel changes the track height the other way.
#[test]
fn invert_scrolling_turns_the_wheel_around() {
    let mut failures = Vec::new();
    // (what moves, its position before the wheel is turned, its position after)
    let measure = |inverted: bool, what: &str| -> f64 {
        let mut d = Driver::scrollable();
        d.app().session.state.timeline_ui.inverted_controls = inverted;
        d.frames(2);
        match what {
            "time" => {
                let before = d.view().0;
                d.wheel(0.2, 0.0, -100.0, json!({}));
                d.view().0 - before
            }
            "video rows" => {
                // start part-way down the rows, so either direction has room
                d.app().ui.timeline.v_scroll = 120.0;
                d.frames(3);
                let before = d.view().2;
                d.wheel(0.2, 0.0, 40.0, json!({"command": true}));
                f64::from(d.view().2 - before)
            }
            "audio rows" => {
                d.app().ui.timeline.a_scroll = 120.0;
                d.frames(3);
                let before = d.view().3;
                d.wheel(0.8, 0.0, 40.0, json!({"command": true}));
                f64::from(d.view().3 - before)
            }
            _ => {
                let before = d.app().ui.timeline.video_track_h;
                d.wheel(0.2, 0.0, -50.0, json!({"shift": true}));
                f64::from(d.app().ui.timeline.video_track_h - before)
            }
        }
    };
    for what in ["time", "video rows", "audio rows", "track height"] {
        let (normal, inverted) = (measure(false, what), measure(true, what));
        if normal == 0.0 || inverted == 0.0 || normal.signum() == inverted.signum() {
            failures.push(format!("{what}: moved {normal:+.2} normally and {inverted:+.2} with Invert Scrolling; they should be opposite"));
        } else if (normal + inverted).abs() > normal.abs() * 0.05 {
            failures.push(format!("{what}: moved {normal:+.2} normally but {inverted:+.2} inverted; the same distance the other way was expected"));
        }
    }
    assert!(failures.is_empty(), "Invert Scrolling does not invert:\n{}", failures.join("\n"));
}

/// Three clicks anywhere along the black line between the video and audio tracks (over the track names, the middle of the
/// tracks and their far end) put the line back in the middle.
#[test]
fn a_triple_click_on_the_divider_puts_it_back_in_the_middle() {
    let mut d = Driver::display();
    let middle = d.app().ui.timeline.split;
    assert!((middle - 0.5).abs() < 1e-6, "the divider starts in the middle, at {middle}");
    // the black line is the gap between the lowest video track and the highest audio track
    let gap = |d: &mut Driver| {
        let layout = d.app().tl.layout.clone().expect("timeline layout");
        let video_bottom = layout.rows.iter().filter(|r| r.kind == filmcraft_project::TrackKind::Video).map(|r| r.rect.max.y).fold(f32::MIN, f32::max);
        let audio_top = layout.rows.iter().filter(|r| r.kind == filmcraft_project::TrackKind::Audio).map(|r| r.rect.min.y).fold(f32::MAX, f32::min);
        let header_x = layout.rows.first().map_or(0.0, |r| r.rect.min.x + 30.0);
        (video_bottom, audio_top, layout.split_y, header_x)
    };
    let tracks = d.rect("timeline.tracks");
    for place in ["over the track names", "in the middle of the tracks", "at the far end of the tracks"] {
        d.app().ui.timeline.split = 0.3;
        d.frames(6);
        let (video_bottom, audio_top, split_y, header_x) = gap(&mut d);
        let x = match place {
            "over the track names" => header_x,
            "in the middle of the tracks" => tracks.center().x,
            _ => tracks.max.x - 40.0,
        };
        let at = pos2(x, (video_bottom + audio_top) / 2.0);
        d.ok("ui.click", json!({"x": at.x, "y": at.y, "count": 3}));
        d.frames(6);
        let after = d.app().ui.timeline.split;
        assert!(
            (after - 0.5).abs() < 0.01,
            "three clicks on the line {place} ({at:?}; video ends {video_bottom}, audio starts {audio_top}, the Timeline says {split_y}) put it back in the middle, but it is at {after}"
        );
    }
}

/// The height of the video pane and of the audio pane, from the top of the tracks to the black line and from the black
/// line to the Mix row. The Mix row under the audio tracks is not part of either.
fn shown_track_heights(d: &mut Driver) -> (f32, f32) {
    let layout = d.app().tl.layout.clone().expect("timeline layout");
    (layout.split_y - layout.content.min.y, layout.audio_bottom - layout.audio_top)
}

/// Three clicks on the black line put it back in the middle after it has been moved somewhere else: it is dragged away
/// first (and has to have moved), then triple-clicked over the track names, in the time area and in the track-slider
/// column the line reaches. The middle is the same with the timer full size, minimized and hidden, and the Mix row
/// under the audio tracks does not count: the same height of video tracks and of audio tracks is shown, in an untouched
/// Timeline too. The room the timer gives back is shared by the two panes, so the line lands half of it higher than it
/// stands with the timer full size.
#[test]
fn a_triple_click_brings_a_moved_black_line_back_to_the_middle() {
    // where the line and the top of the tracks stand with the timer full size
    let mut full: Option<(f32, f32)> = None;
    for (timer, minimized, hidden) in [("full size", false, false), ("minimized", true, false), ("hidden", false, true)] {
        let mut d = Driver::tall_window(false, false);
        d.app().session.state.timeline_ui.timer_minimized = minimized;
        d.app().session.state.timeline_ui.timer_hidden = hidden;
        // the first pass reads where the readout stands; the next ones draw the Timeline with its room given back
        d.frames(12);
        assert!((d.app().ui.timeline.split - 0.5).abs() < 1e-6, "timer {timer}: the black line starts in the middle, at {}", d.app().ui.timeline.split);
        let untouched = d.rect("timeline.divider").center().y;
        let (video, audio) = shown_track_heights(&mut d);
        assert!((video - audio).abs() < 2.0, "timer {timer}: the untouched Timeline shows {video} points of video and {audio} of audio, not the same");
        let top = d.rect("timeline.trackSlider.video.track").min.y;
        let expected = match full {
            None => {
                full = Some((untouched, top));
                untouched
            }
            Some((full_line, full_top)) => full_line - (full_top - top) / 2.0,
        };
        assert!(
            (untouched - expected).abs() < 1.0,
            "timer {timer}: the untouched black line stands at {untouched}, not {expected}, half the room the timer gave back above it"
        );
        let slider_x = d.rect("timeline.trackSlider.video.track").center().x;
        for (place, travel) in [("over the track names", -110.0f32), ("in the time area", -80.0), ("in the track-slider column", -140.0)] {
            // move it away from the middle with the mouse (up: the audio tracks keep the room their rows need, so the line
            // has little room to go down from the middle)
            let line = d.rect("timeline.divider");
            let start = pos2(line.min.x + line.width() * 0.5, line.center().y);
            let before = d.app().tl.layout.as_ref().map(|l| (l.split_y, l.audio_top, l.audio_bottom, l.content.min.y));
            let split_before = d.app().ui.timeline.split;
            d.press(start);
            for step in 1..=12 {
                d.jump_to(pos2(start.x, start.y + travel * step as f32 / 12.0));
            }
            d.release(pos2(start.x, start.y + travel));
            d.frames(30);
            let moved_to = d.app().ui.timeline.split;
            assert!(
                (moved_to - 0.5).abs() > 0.05,
                "timer {timer}: dragging the black line {travel} points left it at {moved_to} (the line went from {} to {}; split {split_before}, panes {before:?} before and {:?} after, room {}): it has to be away from the middle before it is clicked",
                start.y,
                d.rect("timeline.divider").center().y,
                d.app().tl.layout.as_ref().map(|l| (l.split_y, l.audio_top, l.audio_bottom, l.content.min.y)),
                d.app().tl.pane_room
            );

            // then three clicks on it, where it is now
            let line = d.rect("timeline.divider");
            let x = match place {
                "over the track names" => line.min.x + 30.0,
                "in the time area" => line.center().x,
                _ => slider_x,
            };
            let at = pos2(x, line.center().y);
            d.ok("ui.click", json!({"x": at.x, "y": at.y, "count": 3}));
            d.frames(30);
            let after = d.app().ui.timeline.split;
            assert!(
                (after - 0.5).abs() < 0.01,
                "timer {timer}: three clicks on the black line {place} ({at:?}) did not put it back in the middle: it was at {moved_to} and is at {after}"
            );
            let (video, audio) = shown_track_heights(&mut d);
            assert!(
                (video - audio).abs() < 2.0,
                "timer {timer}: after three clicks on the black line {place} the Timeline shows {video} points of video and {audio} of audio, not the same"
            );
            let landed = d.rect("timeline.divider").center().y;
            assert!(
                (landed - expected).abs() < 1.0,
                "timer {timer}: three clicks on the black line {place} brought it back to {landed}, where it should be {expected}"
            );
        }
    }
}

/// Dragging the black line between the video and audio tracks moves it, up and down, and it stays where it was left; it
/// changes the height of no track.
#[test]
fn the_black_line_can_be_dragged_and_changes_no_track_height() {
    let mut failures = Vec::new();
    let mut d = Driver::tall_window(false, false);
    let heights = |d: &mut Driver| {
        let v = &d.app().ui.timeline;
        (v.video_track_h, v.audio_track_h)
    };
    let mut before_heights = heights(&mut d);
    for (name, travel) in [("up", -90.0f32), ("down", 120.0)] {
        let line = d.rect("timeline.divider");
        let start = pos2(line.min.x + line.width() * 0.5, line.center().y);
        let rows_before = d.app().tl.layout.clone().map(|l| l.split_y).unwrap_or(0.0);
        d.press(start);
        let steps = 12;
        for i in 1..=steps {
            d.jump_to(pos2(start.x, start.y + travel * i as f32 / steps as f32));
        }
        d.release(pos2(start.x, start.y + travel));
        d.frames(30);
        let moved = d.rect("timeline.divider").center().y - line.center().y;
        let rows_after = d.app().tl.layout.clone().map(|l| l.split_y).unwrap_or(0.0);
        if moved.signum() != travel.signum() || moved.abs() < travel.abs() * 0.5 {
            failures.push(format!("dragging the black line {name} by {travel} points moved it by {moved} points (the video and audio panes split at {rows_before} before and {rows_after} after)"));
        }
        // The line sets no height. The one change allowed is the Timeline's own rule that the tracks fill their pane: a
        // pane that grows past its tracks stretches them to fit; a pane that shrinks leaves its tracks as they are.
        let after = heights(&mut d);
        let (growing, shrinking) =
            if travel < 0.0 { (after.1 >= before_heights.1, after.0 == before_heights.0) } else { (after.0 >= before_heights.0, after.1 == before_heights.1) };
        if !growing || !shrinking {
            failures.push(format!(
                "dragging the black line {name} changed the track heights from {before_heights:?} to {after:?}: more than the tracks filling their pane"
            ));
        }
        before_heights = after;
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
}

/// The sliders in their alternate positions: the timeline slider above the ruler and the track sliders in front of the
/// track headers, each whole, inside the Timeline's panel and on the screen.
#[test]
fn the_sliders_show_in_their_alternate_positions() {
    let mut d = Driver::tall_window(true, true);
    let screen = d.screen();
    let bar = d.rect("timeline.zoomBar.track");
    let tracks = d.rect("timeline.tracks");
    let mut report = Vec::new();
    let mut failures = Vec::new();
    // the Timeline panel: the zoom bar spans it with a margin of 7 points at each side
    let panel_left = bar.min.x - 7.0;
    for (name, id) in [
        ("timeline slider", "timeline.zoomBar.track"),
        ("video track slider", "timeline.trackSlider.video.track"),
        ("audio track slider", "timeline.trackSlider.audio.track"),
    ] {
        let Some(rect) = d.rect_if_present(id) else {
            failures.push(format!("{name}: not there"));
            continue;
        };
        let shown = rect.width() >= 6.0 && rect.height() >= 6.0 && screen.contains_rect(rect) && rect.min.x >= panel_left - 0.5;
        report.push(format!("{name}: {rect:?}, {}", if shown { "shown" } else { "NOT shown" }));
        if !shown {
            failures.push(format!("{name} is not shown in its alternate position: {rect:?} (screen {screen:?}, panel's left edge {panel_left})"));
        }
    }
    // the timeline slider is above the tracks, the track sliders in front of the headers
    assert!(bar.max.y < tracks.min.y, "the timeline slider is above the tracks: {bar:?} {tracks:?}");
    if let Some(video) = d.rect_if_present("timeline.trackSlider.video.track")
        && video.max.x > tracks.min.x
    {
        failures.push(format!("the track sliders are not in front of the headers: {video:?} against the tracks at {tracks:?}"));
    }
    assert!(failures.is_empty(), "{}\n{}", failures.join("\n"), report.join("\n"));
}

/// A right click anywhere on the Timeline opens its menu (the clip menu, rows disabled where there is no clip), with or
/// without the sliders hidden; with both kinds hidden the menu also has their settings and the rows that bring them back.
#[test]
fn a_right_click_anywhere_on_the_timeline_opens_the_menu() {
    let mut failures = Vec::new();
    for hidden in [false, true] {
        let mut d = Driver::display();
        d.app().session.state.timeline_ui.zoom_bar_hidden = hidden;
        d.app().session.state.timeline_ui.track_slider_hidden = hidden;
        d.frames(6);
        let layout = d.app().tl.layout.clone().expect("timeline layout");
        let clip = d
            .elements("timeline.clip.")
            .into_iter()
            .find_map(|e| e["rect"].as_array().map(|r| r.iter().map(|n| n.as_f64().unwrap_or(0.0) as f32).collect::<Vec<_>>()));
        let row = |kind, index| layout.rows.iter().find(|r| r.kind == kind && r.index == index).map(|r| r.rect);
        let (video, audio) = (row(filmcraft_project::TrackKind::Video, 0), row(filmcraft_project::TrackKind::Audio, 0));
        // (where, the point, whether the menu is the clip menu: the ruler and a header have menus of their own)
        let mut points: Vec<(String, Pos2, bool)> = Vec::new();
        for (name, row) in [("video", video), ("audio", audio)] {
            let Some(row) = row else { continue };
            // every part of the empty stretch of a track: just right of the clips, the middle of the rest, the far end
            for (place, fraction) in
                [("the far left", 0.02), ("a third of the way", 0.33), ("the middle", 0.5), ("two thirds of the way", 0.66), ("the far right", 0.97)]
            {
                let x = layout.content.min.x + layout.content.width() * fraction;
                points.push((format!("{place} of the first {name} track (a clip may be there)"), pos2(x, row.center().y), false));
            }
            points.push((format!("an empty stretch of the first {name} track"), pos2(layout.content.max.x - 60.0, row.center().y), true));
            points.push((format!("the first {name} track's header"), pos2(layout.content.min.x - 60.0, row.center().y), false));
        }
        // below the last track, where the Timeline has nothing at all
        // (each pane keeps a third of a track of room past its last track)
        let at_x = layout.content.center().x;
        for (name, kind, top, bottom) in [
            ("video", filmcraft_project::TrackKind::Video, layout.ruler.max.y, layout.split_y),
            ("audio", filmcraft_project::TrackKind::Audio, layout.audio_top, layout.audio_bottom),
        ] {
            let rows = layout.rows.iter().filter(|r| r.kind == kind).map(|r| r.rect);
            let (first, last) = (rows.clone().map(|r| r.min.y).fold(f32::MAX, f32::min), rows.map(|r| r.max.y).fold(f32::MIN, f32::max));
            if last + 6.0 < bottom {
                points.push((format!("the empty room under the {name} tracks"), pos2(at_x, last + 5.0), true));
            }
            if first - 6.0 > top {
                points.push((format!("the empty room above the {name} tracks"), pos2(at_x, first - 5.0), true));
            }
        }
        if let Some(clip) = clip {
            points.push(("a clip".into(), pos2(clip[0] + clip[2] / 2.0, clip[1] + clip[3] / 2.0), true));
        }
        points.push(("the ruler".into(), layout.ruler.center(), false));
        // and a grid over the whole of the tracks' area, so no stretch is left to chance
        if !hidden {
            let (top, bottom) = (layout.ruler.max.y + 4.0, layout.audio_bottom - 4.0);
            for column in 0..6 {
                for row in 0..4 {
                    let x = layout.content.min.x + layout.content.width() * (0.07 + 0.17 * column as f32);
                    let y = top + (bottom - top) * (0.06 + 0.29 * row as f32);
                    points.push((format!("grid point {column},{row} of the tracks' area"), pos2(x, y), false));
                }
            }
        }
        // the black line between the video and audio tracks is no exception: a click target over it would take the click
        if let Some(line) = d.rect_if_present("timeline.divider") {
            for (place, fraction) in
                [("the left end of the black line", 0.05), ("the middle of the black line", 0.5), ("the right end of the black line", 0.95)]
            {
                points.push((place.into(), pos2(line.min.x + line.width() * fraction, line.center().y), true));
            }
        }
        assert!(points.len() >= 10, "the test found its places on the Timeline: {points:?}");
        for (place, at, clip_menu) in points {
            d.secondary_click(at);
            let state = if hidden { "with the sliders hidden" } else { "with the sliders showing" };
            // some menu opened: the clip menu's rows, or a track's, or the ruler's
            let ids: Vec<String> = d.elements("timeline.").iter().filter_map(|e| e["id"].as_str().map(str::to_owned)).collect();
            let has = |id: &str| ids.iter().any(|i| i == id);
            let menu_prefixes =
                ["timeline.clipMenu.", "timeline.editPointMenu.", "timeline.gapMenu.", "timeline.rulerMenu.", "timeline.markerMenu.", "timeline.tracks.menu."];
            let opened = ids.iter().any(|id| menu_prefixes.iter().any(|p| id.starts_with(p)) || (id.starts_with("timeline.track.") && id.contains(".menu.")));
            if !opened {
                failures.push(format!("a right click on {place} ({at:?}) {state} opened no menu"));
            }
            // the menu is the one that belongs there, not a stripped one: the clip menu's rows are all in it
            if clip_menu {
                for id in ["timeline.clipMenu.edit.cut", "timeline.clipMenu.edit.pasteAttributes", "timeline.clipMenu.clip.enable"] {
                    if !has(id) {
                        failures.push(format!("a right click on {place} ({at:?}) {state} opened a menu without the row {id}"));
                    }
                }
            }
            // the ruler's and the headers' menus leave the sliders' rows to the tracks' area
            if hidden && place != "the ruler" && !place.ends_with("track's header") {
                for id in ["timeline.zoomBarSettings", "timeline.unhideZoomBar", "timeline.trackSliderSettings", "timeline.unhideTrackSlider"] {
                    if !has(id) {
                        failures.push(format!("a right click on {place} ({at:?}) {state} opened no row {id}"));
                    }
                }
            }
            d.ok("ui.key", json!({"key": "Escape"}));
            d.frames(4);
        }
    }
    assert!(
        failures.is_empty(),
        "the Timeline's menu is missing:
{}",
        failures.join(
            "
"
        )
    );
}

/// The flyouts of the slider menus stay three seconds after the pointer leaves them, however it left: not a fraction of a
/// second, and not for ever. Checked for the Minimap flyout and both Controls flyouts.
#[test]
fn the_flyouts_stay_three_seconds_after_the_pointer_leaves() {
    let mut failures = Vec::new();
    for (slider, row, flyout) in [
        (&SLIDERS[0], "timeline.zoomBar.settings.sliderMinimap", "timeline.zoomBar.settings.minimapFlyout"),
        (&SLIDERS[0], "timeline.zoomBar.settings.controls", "timeline.zoomBar.settings.controlsFlyout"),
        (&SLIDERS[1], "timeline.trackSlider.settings.controls", "timeline.trackSlider.settings.controlsFlyout"),
    ] {
        let mut d = Driver::tall_window(false, false);
        d.harness.ctx.all_styles_mut(|style| style.animation_time = 1.0 / 12.0);
        open_settings(&mut d, slider);
        let target = d.rect(row).center();
        d.move_to(target);
        if !d.has(flyout) {
            failures.push(format!("{flyout} did not open when the pointer rested on {row}"));
            continue;
        }
        // onto the flyout itself, then away in one jump to a place far from the menu and everything it opened
        let frame = d.rect(flyout);
        d.move_to(frame.center());
        d.jump_to(pos2(40.0, 40.0));
        let left_at = d.now();
        d.wait(1.5);
        if !d.has(flyout) {
            failures.push(format!("{flyout} was gone {:.2} s after the pointer left it, not three", d.now() - left_at));
            continue;
        }
        d.wait(1.0);
        if !d.has(flyout) {
            failures.push(format!("{flyout} was gone {:.2} s after the pointer left it, not three", d.now() - left_at));
            continue;
        }
        d.wait(1.5);
        if d.has(flyout) {
            failures.push(format!("{flyout} was still there {:.2} s after the pointer left it", d.now() - left_at));
        }
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
}

/// Puts the keyboard focus in the Timeline the way a user does: a click on an empty stretch of its tracks.
fn focus_timeline(d: &mut Driver) {
    let tracks = d.rect("timeline.tracks");
    d.ok("ui.click", json!({"x": tracks.max.x - 80.0, "y": tracks.min.y + 6.0}));
    d.frames(4);
}

/// The zoom keys (`=` and `-`) with Playhead Centering on leave the playhead exactly in the middle of the Timeline once the
/// zoom has settled, also when it started off the screen; with it off they leave it where it was on the screen. Where the
/// view cannot scroll further (at the start of the Timeline) the playhead cannot be in the middle, so that is not asked.
#[test]
fn the_zoom_keys_bring_the_playhead_to_the_middle_only_with_playhead_centering_on() {
    let mut failures = Vec::new();
    for centering in [true, false] {
        for key in ["=", "-"] {
            let mut d = Driver::tall_window(false, false);
            d.app().session.state.timeline_ui.playhead_centering = centering;
            focus_timeline(&mut d);
            d.exec("playhead.set", json!({"timecode": "00:00:20:00"}));
            d.ok("ui.set", json!({"timeline": {"pps": 50.0, "scroll": 12.0}}));
            d.frames(20);
            let playhead = d.app().session.playhead().seconds();
            // where the playhead is, in points from the middle of the Timeline as the Timeline shows it this frame, and
            // whether the view is at the start of the Timeline
            let off_centre = |d: &mut Driver| {
                let width = f64::from(d.app().last_timeline_width);
                let view = d.app().tl.axis.as_ref().map(|axis| (axis.view.start.seconds(), axis.view.points_per_second));
                view.map(|(start, pps)| (((playhead - start) * pps - width / 2.0).abs(), start <= 1e-9))
            };
            let before = off_centre(&mut d).map_or(f64::NAN, |(off, _)| off);
            let zoom_before = d.app().ui.timeline.target_pps;
            d.ok("ui.key", json!({"key": key}));
            d.wait(2.5);
            let (after, at_start) = off_centre(&mut d).unwrap_or((f64::NAN, false));
            let label = format!("{key} with Playhead Centering {}", if centering { "on" } else { "off" });
            if d.app().ui.timeline.target_pps == zoom_before {
                failures.push(format!("{label}: the key did not zoom"));
            }
            if centering && !at_start && !(after < 1.0) {
                failures.push(format!("{label}: the playhead is {after:.1} points from the middle after the zoom settled (it was {before:.1} before)"));
            }
            if !centering && !at_start && (after - before).abs() > 1.0 {
                failures.push(format!("{label}: the playhead moved on the screen, from {before:.1} to {after:.1} points from the middle"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
}

/// With Playhead Centering on, the first `=` brings the playhead to the middle (it may jump there, also from a playhead
/// off the screen). From then on `=` zooms in by easing (several frames, not one jump) with the playhead exactly in the
/// middle on every frame, when the zoom settles and when it stops at its limit.
#[test]
fn the_zoom_keys_ease_smoothly_with_the_playhead_in_the_middle() {
    let mut failures = Vec::new();
    for playhead_in_view in [true, false] {
        let place = if playhead_in_view { "playhead in view, off the middle" } else { "playhead off the screen" };
        let label = format!("= with the {place}");
        let mut d = Driver::tall_window(false, false);
        // the window eases as the app does; a test window has no easing unless it is asked for
        d.harness.ctx.all_styles_mut(|style| style.animation_time = 1.0 / 12.0);
        d.app().session.state.timeline_ui.playhead_centering = true;
        focus_timeline(&mut d);
        d.exec("playhead.set", json!({"timecode": "00:00:20:00"}));
        let (pps, scroll) = if playhead_in_view { (50.0, 12.0) } else { (200.0, 0.0) };
        d.ok("ui.set", json!({"timeline": {"pps": pps, "scroll": scroll}}));
        d.frames(20);
        let playhead = d.app().session.playhead().seconds();
        let off_middle = |d: &mut Driver| {
            let width = f64::from(d.app().last_timeline_width);
            let view = d.app().tl.axis.as_ref().map(|axis| (axis.view.start.seconds(), axis.view.points_per_second));
            view.map_or(f64::NAN, |(start, pps)| ((playhead - start) * pps - width / 2.0).abs())
        };
        let zoom_now = |d: &mut Driver| d.app().tl.axis.as_ref().map_or(f64::NAN, |axis| axis.view.points_per_second);
        // the first key press may bring the playhead to the middle in one go: the Timeline is only measured after it
        d.ok("ui.key", json!({"key": "="}));
        d.wait(2.0);
        let first = off_middle(&mut d);
        if !(first < 1.0) {
            failures.push(format!("{label}: the playhead is {first:.1} points from the middle after the first key press settled"));
        }
        // from there on the zoom eases, and the playhead stays in the middle on every frame of it
        let start_zoom = zoom_now(&mut d);
        d.ok("ui.key", json!({"key": "="}));
        let (mut zooms, mut drift) = (Vec::new(), 0.0f64);
        for _ in 0..60 {
            d.frames(1);
            zooms.push(zoom_now(&mut d));
            let off = off_middle(&mut d);
            if off.is_finite() {
                drift = drift.max(off);
            }
        }
        d.wait(2.0);
        let end_zoom = zoom_now(&mut d);
        let between = zooms.iter().filter(|z| (**z - start_zoom).abs() > 1e-6 * start_zoom && (**z - end_zoom).abs() > 1e-6 * end_zoom).count();
        if end_zoom <= start_zoom {
            failures.push(format!("{label}: the second key press did not zoom in ({start_zoom:.2} -> {end_zoom:.2} points a second)"));
        }
        if !(drift < 1.0) {
            failures.push(format!("{label}: while the second key press zoomed, the playhead left the middle by up to {drift:.1} points"));
        }
        let settled = off_middle(&mut d);
        if !(settled < 1.0) {
            failures.push(format!("{label}: the playhead is {settled:.1} points from the middle after the zoom settled"));
        }
        // keep going with the key until the zoom stops at its limit; the playhead is in the middle there too
        let mut last = f64::NAN;
        for _ in 0..30 {
            d.ok("ui.key", json!({"key": "="}));
            d.wait(2.0);
            let now = zoom_now(&mut d);
            if (now - last).abs() < 1e-9 {
                break;
            }
            last = now;
        }
        let rest = off_middle(&mut d);
        if !(rest < 1.0) {
            failures.push(format!("{label}: at the zoom limit ({:.2} points a second) the playhead is {rest:.1} points from the middle", zoom_now(&mut d)));
        }
        if between < 3 {
            failures
                .push(format!("{label}: the zoom did not ease: only {between} of 60 frames were between {start_zoom:.2} and {end_zoom:.2} points a second"));
        }
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
}

/// The slider under the viewport and the one in Effect Controls keep up with a drag of an end as the Timeline's does: the
/// view they set moves a little every frame the pointer moves, in one direction, and nothing the host draws is eased, so
/// what it shows is never a moment behind the slider. The Timeline's slider is the measure.
#[test]
fn every_slider_keeps_up_with_a_dragged_end() {
    let mut failures = Vec::new();
    let mut reports = Vec::new();
    for host in ["timeline.zoomBar", "program.zoomBar", "effectControls.zoomBar"] {
        let mut d = Driver::tall_window(false, false);
        // the test harness has no easing of its own; the app has it
        d.harness.ctx.all_styles_mut(|style| style.animation_time = 1.0 / 12.0);
        if host == "timeline.zoomBar" {
            d.exec("playhead.set", json!({"timecode": "00:00:08:00"}));
            d.ok("ui.set", json!({"timeline": {"pps": 0.0001, "scroll": 0.0}}));
        } else {
            d.ok("ui.set", json!({"workspace": "Effects"}));
            let seq = d.exec("sequence.inspect", json!({}));
            let clip = seq["video"][0]["items"][0]["clip"].as_u64().expect("a clip on the first video track");
            d.exec("timeline.select", json!({"clips": [clip]}));
        }
        d.frames(30);
        // how far in the slider has zoomed the view: the part of the whole it shows, as one over the fraction
        let zoom = |d: &mut Driver| -> f64 {
            let app = d.app();
            match host {
                "timeline.zoomBar" => app.ui.timeline.target_pps,
                "program.zoomBar" => app.ui.program.time_zoom.map_or(1.0, |[a, b]| 1.0 / (b - a).max(1e-9)),
                _ => app.ui.effect_controls_zoom.map_or(1.0, |[a, b]| 1.0 / (b - a).max(1e-9)),
            }
        };
        let thumb = d.rect(host);
        let track = d.rect(&format!("{host}.track"));
        let y = thumb.center().y;
        let start_x = thumb.max.x - 3.0;
        d.press(pos2(start_x, y));
        let mut zooms = Vec::new();
        let mut eased_frames = 0;
        let steps = ((track.width() / 2.0 - 30.0) / 4.0) as usize;
        for step in 1..=steps {
            d.harness.input_mut().events.push(egui::Event::PointerMoved(pos2(start_x - 4.0 * step as f32, y)));
            d.frames(1);
            // frames after the first few: the drag has been going on, so nothing may be easing
            if step > 3 && d.harness.ctx.global_style().animation_time > 0.0 {
                eased_frames += 1;
            }
            zooms.push(zoom(&mut d));
        }
        d.release(pos2(start_x - 4.0 * steps as f32, y));
        let stalls = zooms.windows(2).filter(|pair| pair[1] == pair[0]).count();
        let backwards = zooms.windows(2).filter(|pair| pair[1] < pair[0] * (1.0 - 1e-9)).count();
        let zoomed_in = zooms.last().copied().unwrap_or(1.0) / zooms.first().copied().unwrap_or(1.0);
        let report =
            format!("{host}: {} frames, {stalls} stalled, {backwards} backwards, {eased_frames} of them eased, zoomed in {zoomed_in:.1}x", zooms.len());
        if stalls > 2 || backwards > 0 || eased_frames > 0 || zoomed_in < 2.0 {
            failures.push(report.clone());
        }
        reports.push(report);
    }
    assert!(failures.is_empty(), "a slider does not keep up with the drag:\n{}\n\nall three:\n{}", failures.join("\n"), reports.join("\n"));
}

/// Zooming all the way in with an end circle of a slider and then out again with the same circle must move both sides of
/// what is shown, by the same amount: for the Timeline's slider, the one under the viewport and Effect Controls', with
/// Playhead Centering as it comes (on) and the playhead in the middle, far from both ends.
#[test]
fn zooming_all_the_way_in_then_out_moves_both_sides_of_every_slider() {
    let mut failures = Vec::new();
    for host in ["timeline.zoomBar", "program.zoomBar", "effectControls.zoomBar"] {
        let mut d = Driver::tall_window(false, false);
        if host != "timeline.zoomBar" {
            d.ok("ui.set", json!({"workspace": "Effects"}));
        }
        // the playhead goes to the middle of what the slider spans, so that neither end holds a side back
        let (middle_of_sequence, clip, middle_of_clip) = {
            let app = d.app();
            let seq = app.session.active_sequence().expect("the demo's sequence");
            let item = &seq.video_tracks[0].items[0];
            (seq.duration().seconds() / 2.0, item.id.0, item.start.seconds() + item.duration.seconds() / 2.0)
        };
        if host == "effectControls.zoomBar" {
            d.exec("timeline.select", json!({"clips": [clip]}));
            d.exec("playhead.set", json!({"seconds": middle_of_clip}));
        } else {
            d.exec("playhead.set", json!({"seconds": middle_of_sequence}));
        }
        // where what is shown begins and ends: seconds for the Timeline, shares of the whole for the others
        let shown = |d: &mut Driver| -> [f64; 2] {
            let app = d.app();
            match host {
                "timeline.zoomBar" => {
                    let view = &app.ui.timeline;
                    [view.target_scroll, view.target_scroll + f64::from(app.last_timeline_width) / view.target_pps]
                }
                "program.zoomBar" => app.ui.program.time_zoom.unwrap_or([0.0, 1.0]),
                _ => app.ui.effect_controls_zoom.unwrap_or([0.0, 1.0]),
            }
        };
        for right_end in [false, true] {
            let place = format!("{host}, {} circle", if right_end { "right" } else { "left" });
            match host {
                "timeline.zoomBar" => {
                    d.ok("ui.set", json!({"timeline": {"pps": 0.0001, "scroll": 0.0}}));
                }
                "program.zoomBar" => d.app().ui.program.time_zoom = None,
                _ => d.app().ui.effect_controls_zoom = None,
            }
            d.frames(20);
            let outwards = if right_end { 1.0 } else { -1.0 };
            let circle = |thumb: Rect| pos2(if right_end { thumb.max.x - 3.0 } else { thumb.min.x + 3.0 }, thumb.center().y);
            let drag = |d: &mut Driver, to: Pos2| {
                d.harness.input_mut().events.push(egui::Event::PointerMoved(to));
                d.pointer = to;
                d.frames(2);
            };

            // all the way in: the circle is dragged inwards across the whole track
            let track = d.rect(&format!("{host}.track"));
            let at = circle(d.rect(host));
            let whole = shown(&mut d);
            d.press(at);
            for step in 1..=20 {
                drag(&mut d, pos2(at.x - outwards * track.width() * step as f32 / 20.0, at.y));
            }
            d.release(d.pointer);
            d.frames(20);
            let closest = shown(&mut d);
            if closest[1] - closest[0] > (whole[1] - whole[0]) * 0.5 {
                failures.push(format!("{place}: dragging it inwards did not zoom in: {whole:?} -> {closest:?}"));
                continue;
            }

            // and out again
            let at = circle(d.rect(host));
            d.press(at);
            for step in 1..=6 {
                drag(&mut d, pos2(at.x + outwards * track.width() * 0.03 * step as f32, at.y));
                let now = shown(&mut d);
                let (left, right) = (now[0] - closest[0], now[1] - closest[1]);
                let grown = (now[1] - now[0]) - (closest[1] - closest[0]);
                if grown <= 0.0 {
                    failures.push(format!("{place}, step {step} outwards: nothing zoomed out: {closest:?} -> {now:?}"));
                    break;
                }
                if (left + right).abs() > grown * 0.05 {
                    failures.push(format!(
                        "{place}, step {step} outwards: the shown part grew by {grown:.4}, its left side moving {:.4} and its right side {:.4} (half each expected)",
                        -left, right
                    ));
                    break;
                }
            }
            d.release(d.pointer);
            d.frames(20);
        }
    }
    assert!(failures.is_empty(), "{} of 6 zooms did not move both sides alike:\n{}", failures.len(), failures.join("\n"));
}

/// The demo project with its first video clip selected and Effect Controls showing, in a window `size` big.
fn effects_window(size: egui::Vec2) -> Driver {
    let mut session = demo_session();
    session.execute("sequence.snap", json!({"on": false})).expect("snapping off");
    let (harness, tx) = launch(session, builder().with_size(size).with_step_dt(1.0 / 60.0));
    let mut d = start(Driver { harness, tx, pointer: Pos2::ZERO });
    let seq = d.exec("sequence.inspect", json!({}));
    let clip = seq["video"][0]["items"][0]["clip"].as_u64().expect("a clip");
    d.exec("timeline.select", json!({"clips": [clip]}));
    d.ok("ui.panel.show", json!({"panel": "EffectControls"}));
    d.frames(6);
    d
}

/// Effect Controls' slider opens its settings menu the way the Timeline's does: with the mouse on the corner a perfectly
/// square window would put there (the menu neither centred on the mouse nor shoved to the other end of the window), in a
/// window with room for it, and in the default window, where Effect Controls sits at the top left and the menu is taller
/// than the room below the slider: it then stays inside the window and still on the mouse's side.
#[test]
fn the_effect_controls_settings_menu_opens_on_the_mouse_like_the_timeline_sliders() {
    let mut seed = Random(0x2545_f491_4f6c_dd1d);
    let mut failures = Vec::new();
    for (name, size) in [("tall window", vec2(1600.0, 1400.0)), ("default window", vec2(1280.0, 800.0))] {
        for point in 0..4 {
            let mut d = effects_window(size);
            let track = d.rect("effectControls.zoomBar.track");
            let at = pos2(track.min.x + 1.0 + seed.next() * (track.width() - 2.0).max(0.0), track.center().y);
            d.secondary_click(at);
            let screen = d.screen();
            let place = format!("{name}, right-clicked at {at:?}, point {point}");
            match d.rect_if_present("effectControls.zoomBar.settings.frame") {
                None => failures.push(format!("{place}: no settings menu opened")),
                Some(frame) => {
                    let fits = at.y + frame.height() <= screen.bottom() + 1.5 || at.y - frame.height() >= screen.top() - 1.5;
                    if fits || name == "tall window" {
                        if let Err(problem) = mouse_on_corner(at, frame, screen) {
                            failures.push(format!("{place}: {problem}"));
                        }
                    } else if !screen.expand(1.5).contains_rect(frame) {
                        failures.push(format!("{place}: the window {frame:?} is not inside the screen {screen:?}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of 8 menus did not open like the Timeline slider's:\n{}", failures.len(), failures.join("\n"));
}

/// The part of the clip (or of the monitor's range) a slider shows, as the fractions of the whole its end circles stand
/// for: what the editor looks at, not where the circles are drawn.
fn shown_part(d: &mut Driver, host: &str) -> [f64; 2] {
    let zoom = if host == "program.zoomBar" { d.app().ui.program.time_zoom } else { d.app().ui.effect_controls_zoom };
    zoom.unwrap_or([0.0, 1.0])
}

/// Dragging one end circle of the slider under the viewport and of the one in Effect Controls changes what they show as
/// the Timeline slider's does: the shown part grows (or shrinks) evenly at both sides of one fixed middle, from the whole
/// range and from a part of it, for both circles, outwards and inwards. (The Timeline's own test is
/// `timeline_zoom_edge_circles_keep_the_actual_view_center_across_slider_positions`.)
#[test]
fn dragging_one_end_circle_changes_what_the_new_sliders_show_evenly_around_its_middle() {
    let mut failures = Vec::new();
    // (what is shown at the start, whether the drag widens it)
    let mut cases: Vec<(Option<[f64; 2]>, bool)> = vec![(None, false)];
    cases.push((Some([0.3, 0.5]), true));
    cases.push((Some([0.4, 0.8]), false));
    for host in ["program.zoomBar", "effectControls.zoomBar"] {
        // one window for all the cases of a slider: building a window is most of what a case costs
        let mut d = Driver::tall_window(false, false);
        d.ok("ui.set", json!({"workspace": "Effects"}));
        let seq = d.exec("sequence.inspect", json!({}));
        let clip = seq["video"][0]["items"][0]["clip"].as_u64().expect("a clip on the first video track");
        d.exec("timeline.select", json!({"clips": [clip]}));
        // Playhead Centering moves the view about the playhead: off, as in the Timeline's test
        d.app().session.state.timeline_ui.viewport_bar.playhead_centering = false;
        d.app().session.state.timeline_ui.effects_bar.playhead_centering = false;
        for (start, outwards) in &cases {
            for right_end in [false, true] {
                if host == "program.zoomBar" {
                    d.app().ui.program.time_zoom = *start;
                } else {
                    d.app().ui.effect_controls_zoom = *start;
                }
                d.frames(10);
                let place = format!(
                    "{host} showing {:?}, {} circle dragged {}",
                    start.unwrap_or([0.0, 1.0]),
                    if right_end { "right" } else { "left" },
                    if *outwards { "outwards" } else { "inwards" }
                );
                let before = shown_part(&mut d, host);
                let thumb = d.rect(host);
                let edge_x = if right_end { thumb.max.x - thumb.height() / 2.0 } else { thumb.min.x + thumb.height() / 2.0 };
                let at = pos2(edge_x, thumb.center().y);
                d.press(at);
                // outwards is away from the thumb's middle, inwards towards it
                let direction = if right_end == *outwards { 1.0 } else { -1.0 };
                for step in 1..=6 {
                    let pointer = pos2(at.x + direction * step as f32 * 8.0, at.y);
                    d.harness.input_mut().events.push(egui::Event::PointerMoved(pointer));
                    d.pointer = pointer;
                    d.frames(1);
                    let now = shown_part(&mut d, host);
                    let (left_moved, right_moved) = (now[0] - before[0], now[1] - before[1]);
                    let wider = (now[1] - now[0]) - (before[1] - before[0]);
                    if (*outwards && wider <= 1e-9) || (!*outwards && wider >= -1e-9) {
                        failures.push(format!("{place}, step {step}: the shown part did not change the right way: {before:?} -> {now:?}"));
                    } else if (left_moved + right_moved).abs() > 1e-3 {
                        failures.push(format!(
                            "{place}, step {step}: the shown part's two sides moved by {left_moved:+.4} and {right_moved:+.4} of the whole (equally and the other way expected): {before:?} -> {now:?}"
                        ));
                    }
                }
                d.release(d.pointer);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} places where one end circle did not move the view evenly:
{}",
        failures.len(),
        failures.join(
            "
"
        )
    );
}
