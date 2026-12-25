#![cfg(windows)]

use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use winsafe::{self as w, co, prelude::Handle};

/// The two native tests drive the one physical pointer: they take turns.
pub(crate) static NATIVE_UI_TEST_LOCK: Mutex<()> = Mutex::new(());

struct PhysicalInputLock;

impl PhysicalInputLock {
    fn acquire() -> Self {
        let mut message = w::MSG::default();
        let _ = w::PeekMessage(&mut message, None, 0, 0, co::PM::NOREMOVE);
        let start = w::GetCursorPos().expect("read pointer before confining it");
        confine_pointer_to(start);
        assert_mouse_can_be_moved(start);
        Self
    }
}

struct PointerRestore {
    position: w::POINT,
    clip: w::RECT,
}

impl PointerRestore {
    fn capture() -> Self {
        Self { position: w::GetCursorPos().expect("save desktop pointer position"), clip: w::GetClipCursor().expect("save pointer clip region") }
    }
}

impl Drop for PointerRestore {
    fn drop(&mut self) {
        button(false);
        key(co::VK::LSHIFT, false);
        key(co::VK::RSHIFT, false);
        let _ = w::ClipCursor(Some(&self.clip));
        let _ = w::SetCursorPos(self.position.x, self.position.y);
    }
}

struct NativeApp {
    child: Child,
    port: u16,
    token: String,
    data_dir: std::path::PathBuf,
}

impl NativeApp {
    fn launch() -> Self {
        button(false);
        key(co::VK::LSHIFT, false);
        key(co::VK::RSHIFT, false);
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve a local control port");
        let port = listener.local_addr().expect("read the reserved port").port();
        drop(listener);
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).expect("read the current time").as_nanos();
        let token = format!("{unique:032x}{:032x}", u128::from(std::process::id()));
        let data_dir = std::env::temp_dir().join(format!("filmcraft-native-alt-cursor-{}-{unique:x}", std::process::id()));
        std::fs::create_dir_all(&data_dir).expect("create isolated app data directory");
        let child = Command::new(env!("CARGO_BIN_EXE_filmcraft"))
            .args(["--control", &port.to_string(), "--empty", "--no-recover", "--data-dir"])
            .arg(&data_dir)
            .env("FILMCRAFT_CONTROL_TOKEN", &token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start FilmCraft with a native window and control listener");
        let mut app = Self { child, port, token, data_dir };
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if app.try_request("ui.inspect", json!({})).is_some_and(|reply| reply["ok"] == true) {
                break;
            }
            assert!(app.child.try_wait().expect("check app startup").is_none(), "FilmCraft exited before exposing its control channel");
            assert!(Instant::now() < deadline, "FilmCraft did not expose its control channel within 30 seconds");
            thread::sleep(Duration::from_millis(50));
        }
        // the empty app shows a start screen: the Timeline and its sliders only exist once "Demo project" is pressed
        let deadline = Instant::now() + Duration::from_secs(6);
        while !app.try_request("ui.click", json!({"id":"timeline.openDemo"})).is_some_and(|reply| reply["ok"] == true) {
            assert!(Instant::now() < deadline, "the Demo project button never appeared on the start screen");
            thread::sleep(Duration::from_millis(100));
        }
        app
    }

    fn request(&self, method: &str, params: Value) -> Value {
        let reply = self.try_request(method, params).unwrap_or_else(|| panic!("{method} request failed"));
        assert_eq!(reply["ok"], true, "{method} request rejected: {reply}");
        reply["result"].clone()
    }

    fn try_request(&self, method: &str, params: Value) -> Option<Value> {
        let address = format!("127.0.0.1:{}", self.port).parse().ok()?;
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(300)).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
        // a connection must authenticate once before its first ordinary request
        writeln!(stream, "{}", json!({"id":1,"method":"auth","params":{"token":self.token}})).ok()?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        if serde_json::from_str::<Value>(&line).ok()?["ok"] != true {
            return None;
        }
        writeln!(reader.get_mut(), "{}", json!({"id":2,"method":method,"params":params})).ok()?;
        line.clear();
        reader.read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }

    fn rect(&self, id: &str) -> [f32; 4] {
        // the sliders appear a moment after the sequence opens: wait for the element instead of assuming it
        let deadline = Instant::now() + Duration::from_secs(5);
        let element = loop {
            let elements = self.request("ui.elements", json!({"prefix":id}));
            let found = elements.as_array().and_then(|items| items.iter().find(|item| item["id"] == id)).cloned();
            if let Some(element) = found {
                break element;
            }
            assert!(Instant::now() < deadline, "missing visible element {id} after 5 seconds: {elements}");
            thread::sleep(Duration::from_millis(100));
        };
        let rect = element["rect"].as_array().unwrap_or_else(|| panic!("element {id} has no rectangle: {element}"));
        assert_eq!(rect.len(), 4);
        std::array::from_fn(|index| rect[index].as_f64().expect("rectangle coordinate is numeric") as f32)
    }
}

impl Drop for NativeApp {
    fn drop(&mut self) {
        button(false);
        key(co::VK::LSHIFT, false);
        key(co::VK::RSHIFT, false);
        let _ = self.try_request("app.quit", json!({}));
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

fn native_coordinate_scale(hwnd: &w::HWND, ui_state: &Value) -> f64 {
    let client = hwnd.GetClientRect().expect("read native client dimensions");
    let ui_width = ui_state["window"][0].as_f64().expect("UI reports a logical window width");
    let ui_height = ui_state["window"][1].as_f64().expect("UI reports a logical window height");
    let scale_x = f64::from(client.right - client.left) / ui_width;
    let scale_y = f64::from(client.bottom - client.top) / ui_height;
    assert!(scale_x.is_finite() && scale_x > 0.0 && scale_y.is_finite() && scale_y > 0.0, "native pointer coordinate scale is positive: {scale_x}x{scale_y}");
    assert!((scale_x - scale_y).abs() < 0.02, "native client-to-UI coordinate scale is consistent: {scale_x}x{scale_y}");
    (scale_x + scale_y) * 0.5
}

fn client_point(hwnd: &w::HWND, point: egui::Pos2, coordinate_scale: f64) -> w::POINT {
    let origin = hwnd.ClientToScreen(w::POINT::default()).expect("map client origin to desktop pixels");
    w::POINT { x: origin.x + (f64::from(point.x) * coordinate_scale).round() as i32, y: origin.y + (f64::from(point.y) * coordinate_scale).round() as i32 }
}

fn move_pointer(hwnd: &w::HWND, point: egui::Pos2, coordinate_scale: f64) {
    send_native_pointer_with_flags(client_point(hwnd, point, coordinate_scale), co::MOUSEEVENTF::MOVE | co::MOUSEEVENTF::ABSOLUTE);
}

fn send_native_pointer_with_flags(target: w::POINT, flags: co::MOUSEEVENTF) {
    confine_pointer_to(target);
    let width = w::GetSystemMetrics(co::SM::CXSCREEN).max(2);
    let height = w::GetSystemMetrics(co::SM::CYSCREEN).max(2);
    let dx = (i64::from(target.x).clamp(0, i64::from(width - 1)) * 65_535 / i64::from(width - 1)) as i32;
    let dy = (i64::from(target.y).clamp(0, i64::from(height - 1)) * 65_535 / i64::from(height - 1)) as i32;
    let sent = w::SendInput(&[w::HwKbMouse::Mouse(w::MOUSEINPUT { dx, dy, dwFlags: flags, ..Default::default() })]).expect("send a native mouse input event");
    assert_eq!(sent, 1, "Windows accepted the native mouse move");
    let mut actual = w::GetCursorPos().expect("read the native pointer after moving it");
    if (actual.x - target.x).abs() > 1 || (actual.y - target.y).abs() > 1 {
        // With display scaling the 0..65535 mapping of a pixel can land a couple of pixels away: put the pointer on it exactly.
        let _ = w::SetCursorPos(target.x, target.y);
        actual = w::GetCursorPos().expect("read the native pointer after correcting it");
    }
    assert!(
        (actual.x - target.x).abs() <= 1 && (actual.y - target.y).abs() <= 1,
        "Windows moved near the intended native slider point ({}, {}): actual ({}, {})",
        target.x,
        target.y,
        actual.x,
        actual.y
    );
}

/// Stops the test at once, before the app is started, when Windows will not let it move the mouse (a locked screen,
/// another program holding the pointer): nothing below can pass then, and waiting only keeps the app open for nothing.
fn assert_mouse_can_be_moved(start: w::POINT) {
    let target = w::POINT::with(start.x + 1, start.y);
    let moved = w::SetCursorPos(target.x, target.y).is_ok() && w::GetCursorPos().is_ok_and(|now| now.x == target.x && now.y == target.y);
    let _ = w::SetCursorPos(start.x, start.y);
    assert!(moved, "Windows would not let the test move the mouse (screen locked, or another program holds the pointer): stopping before the app is started");
}

fn confine_pointer_to(point: w::POINT) {
    let _ = w::ClipCursor(Some(&w::RECT { left: point.x - 1, top: point.y - 1, right: point.x + 2, bottom: point.y + 2 }));
}

fn move_native_delta(_hwnd: &w::HWND, dx_points: f32, dy_points: f32, coordinate_scale: f64) {
    let current = w::GetCursorPos().expect("read the native pointer before the next physical delta");
    let target = w::POINT {
        x: current.x + (f64::from(dx_points) * coordinate_scale).round() as i32,
        y: current.y + (f64::from(dy_points) * coordinate_scale).round() as i32,
    };
    send_native_pointer_with_flags(target, co::MOUSEEVENTF::MOVE | co::MOUSEEVENTF::ABSOLUTE);
    assert!(w::GetAsyncKeyState(co::VK::LBUTTON), "the native primary button remains held during a relative pointer move");
}

fn inspect_pointer_hovered(app: &NativeApp, point: egui::Pos2, label: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut state = app.request("ui.inspect", json!({}));
    loop {
        if let Some(hover) = state["pointerHoverPos"].as_array()
            && let (Some(x), Some(y)) = (hover.first().and_then(Value::as_f64), hover.get(1).and_then(Value::as_f64))
            && (x - f64::from(point.x)).abs() <= 2.0
            && (y - f64::from(point.y)).abs() <= 2.0
        {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "FilmCraft did not report the intended pointer position at {label}: expected ({}, {}), pointer {:?}, focused {:?}",
            point.x,
            point.y,
            state["pointerHoverPos"],
            state["input"]["nativeWindowFocused"]
        );
        thread::sleep(Duration::from_millis(8));
        state = app.request("ui.inspect", json!({}));
    }
}

fn wait_for_native_press(app: &NativeApp, point: egui::Pos2, label: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let state = app.request("ui.inspect", json!({}));
        let press_origin = state["pointerPressOrigin"].as_array();
        let press_started_at_point = press_origin.is_some_and(|position| {
            position.first().and_then(Value::as_f64).is_some_and(|x| (x - f64::from(point.x)).abs() <= 2.0)
                && position.get(1).and_then(Value::as_f64).is_some_and(|y| (y - f64::from(point.y)).abs() <= 2.0)
        });
        if state["input"]["primaryButtonDown"] == true && press_started_at_point {
            return state;
        }
        assert!(Instant::now() < deadline, "FilmCraft did not register the primary press at the initial {label} position {point:?}: {state}");
        thread::sleep(Duration::from_millis(8));
    }
}

fn wait_for_modifier(app: &NativeApp, modifier: &str, label: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let state = app.request("ui.inspect", json!({}));
        if state["input"][modifier] == true {
            return state;
        }
        assert!(Instant::now() < deadline, "FilmCraft did not receive native {modifier} for {label}: {state}");
        thread::sleep(Duration::from_millis(8));
    }
}

pub(crate) fn button(pressed: bool) {
    let flags = if pressed { co::MOUSEEVENTF::LEFTDOWN } else { co::MOUSEEVENTF::LEFTUP };
    let sent = w::SendInput(&[w::HwKbMouse::Mouse(w::MOUSEINPUT { dwFlags: flags, ..Default::default() })]).expect("send native mouse button input");
    assert_eq!(sent, 1);
}

pub(crate) fn key(key: co::VK, pressed: bool) {
    let flags = if pressed { co::KEYEVENTF::NoValue } else { co::KEYEVENTF::KEYUP };
    let sent = w::SendInput(&[w::HwKbMouse::Kb(w::KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() })]).expect("send native key input");
    assert_eq!(sent, 1);
}

pub(crate) fn activate_window(hwnd: &w::HWND) {
    let current_thread = w::GetCurrentThreadId();
    let target_thread = hwnd.GetWindowThreadProcessId().0;
    let foreground = w::HWND::GetForegroundWindow();
    let foreground_thread = foreground.as_ref().map_or(current_thread, |window| window.GetWindowThreadProcessId().0);
    // attaching a queue to itself is refused, so the attaching is tried and the activation goes on without it
    let attached_foreground = foreground_thread != current_thread && w::AttachThreadInput(current_thread, foreground_thread, true).is_ok();
    let attached_target =
        target_thread != current_thread && target_thread != foreground_thread && w::AttachThreadInput(current_thread, target_thread, true).is_ok();
    // Windows may refuse; every caller checks for itself that the window is in front
    let _ = hwnd.SetForegroundWindow();
    let _ = hwnd.SetActiveWindow();
    let _ = hwnd.SetFocus();
    if attached_target {
        let _ = w::AttachThreadInput(current_thread, target_thread, false);
    }
    if attached_foreground {
        let _ = w::AttachThreadInput(current_thread, foreground_thread, false);
    }
}

fn prepare_maximized_window(app: &NativeApp) -> (w::HWND, f64, f64) {
    // The title is the project's name once a project is open, so the window is the app's biggest visible one.
    let mut window: Option<(i64, w::HWND)> = None;
    w::EnumWindows(|hwnd| {
        let (_, owner) = hwnd.GetWindowThreadProcessId();
        if owner == app.child.id() && hwnd.IsWindowVisible() {
            let area = hwnd.GetWindowRect().map_or(0, |r| i64::from(r.right - r.left) * i64::from(r.bottom - r.top));
            if window.as_ref().is_none_or(|(best, _)| area > *best) {
                window = Some((area, hwnd));
            }
        }
        true
    })
    .expect("enumerate FilmCraft windows");
    let hwnd = window.expect("find FilmCraft's visible native window").1;
    hwnd.ShowWindow(co::SW::SHOWMAXIMIZED);
    assert!(hwnd.IsZoomed(), "the native test window remains maximized");
    hwnd.BringWindowToTop().expect("raise the maximized FilmCraft window");
    hwnd.SetWindowPos(
        w::HwndPlace::Place(co::HWND_PLACE::TOPMOST),
        w::POINT::default(),
        w::SIZE::default(),
        co::SWP::SHOWWINDOW | co::SWP::NOSIZE | co::SWP::NOMOVE,
    )
    .expect("raise the maximized FilmCraft window");
    activate_window(&hwnd);

    let initial = app.request("ui.inspect", json!({}));
    let initial_ppp = initial["pixelsPerPoint"].as_f64().expect("native UI reports pixels per point");
    assert!(initial_ppp.is_finite() && initial_ppp > 0.0);
    let resized = wait_for_ui_window_size(app, &hwnd);
    hwnd.SetWindowPos(
        w::HwndPlace::Place(co::HWND_PLACE::TOPMOST),
        w::POINT::default(),
        w::SIZE::default(),
        co::SWP::SHOWWINDOW | co::SWP::NOSIZE | co::SWP::NOMOVE,
    )
    .expect("raise the maximized FilmCraft window after matching its client size");
    assert!(hwnd.IsZoomed(), "synchronizing egui dimensions keeps the native window maximized");
    activate_window(&hwnd);
    // A UI focus command alone does not make Windows deliver native pointer input to the app
    // under the test runner. Activate it with a real click, as a desktop user would.
    let origin = hwnd.ClientToScreen(w::POINT::default()).expect("map client origin to desktop pixels");
    let activation_point = w::POINT::with(origin.x + 40, origin.y + 40);
    confine_pointer_to(activation_point);
    w::SetCursorPos(activation_point.x, activation_point.y).expect("move to a neutral point in the app window");
    let hit_window = w::HWND::WindowFromPoint(activation_point).expect("find the window under the activation point");
    assert_eq!(hit_window.GetWindowThreadProcessId().1, app.child.id(), "the activation point lands inside the test app");
    button(true);
    thread::sleep(Duration::from_millis(25));
    button(false);
    activate_window(&hwnd);
    let foreground_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if w::HWND::GetForegroundWindow().is_some_and(|window| window.GetWindowThreadProcessId().1 == app.child.id()) {
            break;
        }
        assert!(Instant::now() < foreground_deadline, "FilmCraft's native window did not become foreground after the activation click");
        thread::sleep(Duration::from_millis(10));
    }
    // A failed prior native test can leave the process-wide Shift state held. Reset it here so
    // every alternate-drag check sends a fresh key-down event to FilmCraft.
    key(co::VK::LSHIFT, false);
    let shift_reset_deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let state = app.request("ui.inspect", json!({}));
        if !w::GetAsyncKeyState(co::VK::LSHIFT) && state["input"]["modifiers"]["shift"] != true {
            break;
        }
        assert!(Instant::now() < shift_reset_deadline, "FilmCraft did not release the native Shift state before the drag test: {state}");
        thread::sleep(Duration::from_millis(8));
    }
    let pixels_per_point = resized["pixelsPerPoint"].as_f64().expect("resized native UI reports pixels per point");
    assert!(pixels_per_point.is_finite() && pixels_per_point > 0.0);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let state = app.request("ui.inspect", json!({}));
        let foreground = w::HWND::GetForegroundWindow();
        let foreground_is_filmcraft = foreground.as_ref().is_some_and(|window| window.GetWindowThreadProcessId().1 == app.child.id());
        let pointer_at_activation_point = state["pointerHoverPos"].as_array().is_some_and(|point| {
            point.first().and_then(Value::as_f64).is_some_and(|x| (x - 40.0).abs() <= 2.0)
                && point.get(1).and_then(Value::as_f64).is_some_and(|y| (y - 40.0).abs() <= 2.0)
        });
        if foreground_is_filmcraft && pointer_at_activation_point {
            let coordinate_scale = native_coordinate_scale(&hwnd, &state);
            return (hwnd, pixels_per_point, coordinate_scale);
        }
        assert!(
            Instant::now() < deadline,
            "FilmCraft did not receive native pointer input: inspect {state}, foreground is FilmCraft {foreground_is_filmcraft}, foreground window {:?}, selected window {:?}",
            foreground.as_ref().and_then(|window| window.GetWindowText().ok()),
            hwnd.GetWindowText().ok()
        );
        let origin = hwnd.ClientToScreen(w::POINT::default()).expect("map client origin while restoring native focus");
        let neutral = w::POINT::with(origin.x + 40, origin.y + 40);
        confine_pointer_to(neutral);
        w::SetCursorPos(neutral.x, neutral.y).expect("move to FilmCraft's neutral focus point");
        button(true);
        thread::sleep(Duration::from_millis(20));
        button(false);
        activate_window(&hwnd);
        thread::sleep(Duration::from_millis(8));
    }
}

/// Waits until the UI's layout covers the whole native client area: the client size and the UI size (in points) differ by
/// one scale that is the same across and down. The app resizes itself after the window is maximized; the control
/// channel can no longer resize the window, so the test only waits for the layout to catch up.
fn wait_for_ui_window_size(app: &NativeApp, hwnd: &w::HWND) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let state = app.request("ui.inspect", json!({}));
        let size = state["window"].as_array().unwrap_or_else(|| panic!("FilmCraft did not report its UI window size: {state}"));
        let actual_width = size.first().and_then(Value::as_f64).expect("FilmCraft UI width is numeric");
        let actual_height = size.get(1).and_then(Value::as_f64).expect("FilmCraft UI height is numeric");
        let client = hwnd.GetClientRect().expect("read native client dimensions");
        let scale_x = f64::from(client.right - client.left) / actual_width;
        let scale_y = f64::from(client.bottom - client.top) / actual_height;
        if scale_x.is_finite() && scale_y.is_finite() && (scale_x - scale_y).abs() < 0.02 {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "FilmCraft UI size did not settle to the native client area: client {}x{}, UI ({actual_width}, {actual_height})",
            client.right - client.left,
            client.bottom - client.top
        );
        thread::sleep(Duration::from_millis(12));
    }
}

#[test]
fn windows_alternate_drag_hides_the_native_cursor_on_every_slider_handle() {
    let _serial = NATIVE_UI_TEST_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _pointer_restore = PointerRestore::capture();
    // the mouse is locked and tried first thing, so a test that cannot move it ends before the app is even started
    let _input_lock = PhysicalInputLock::acquire();
    let app = NativeApp::launch();
    let (hwnd, _pixels_per_point, coordinate_scale) = prepare_maximized_window(&app);
    let zoom = app.rect("timeline.zoomBar");
    let zoom_y = zoom[1] + zoom[3] * 0.5;
    let mut handles = vec![
        ("timeline middle".to_owned(), egui::pos2(zoom[0] + zoom[2] * 0.5, zoom_y), egui::vec2(8.0, 0.0), "zoomBar"),
        ("timeline left edge".to_owned(), egui::pos2(zoom[0] + zoom[3] * 0.5, zoom_y), egui::vec2(8.0, 0.0), "zoomBar"),
        ("timeline right edge".to_owned(), egui::pos2(zoom[0] + zoom[2] - zoom[3] * 0.5, zoom_y), egui::vec2(-8.0, 0.0), "zoomBar"),
    ];
    for slider in ["video", "audio"] {
        let id = format!("timeline.trackSlider.{slider}");
        let rect = app.rect(&id);
        handles.push((format!("{slider} track middle"), egui::pos2(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5), egui::vec2(0.0, 8.0), "trackSlider"));
        for edge in ["topCircle", "bottomCircle"] {
            let edge_id = format!("{id}.{edge}");
            let rect = app.rect(&edge_id);
            handles.push((format!("{slider} {edge}"), egui::pos2(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5), egui::vec2(0.0, 8.0), "trackSlider"));
        }
    }

    for (label, start, activation_delta, drag_key) in handles {
        // the app's grab of the pointer from the drag before is let go over a frame or two: move again until it follows
        let mut attempts = 0;
        loop {
            move_pointer(&hwnd, start, coordinate_scale);
            let hovered = (0..40).any(|_| {
                thread::sleep(Duration::from_millis(15));
                app.request("ui.inspect", json!({}))["pointerHoverPos"].as_array().is_some_and(|hover| {
                    hover.first().and_then(Value::as_f64).is_some_and(|x| (x - f64::from(start.x)).abs() <= 2.0)
                        && hover.get(1).and_then(Value::as_f64).is_some_and(|y| (y - f64::from(start.y)).abs() <= 2.0)
                })
            });
            attempts += 1;
            if hovered || attempts == 3 {
                break;
            }
            // a nudge away and back makes the window report a fresh pointer position
            move_pointer(&hwnd, start + egui::vec2(6.0, 6.0), coordinate_scale);
        }
        inspect_pointer_hovered(&app, start, &label);
        button(true);
        wait_for_native_press(&app, start, &label);
        key(co::VK::LSHIFT, true);
        wait_for_modifier(&app, "shiftDown", &label);
        move_native_delta(&hwnd, activation_delta.x, activation_delta.y, coordinate_scale);
        let drag_deadline = Instant::now() + Duration::from_millis(250);
        loop {
            let state = app.request("ui.inspect", json!({}));
            if state["timelineSliderDrag"][drag_key] == true {
                break;
            }
            assert!(Instant::now() < drag_deadline, "the native {label} drag did not activate before cursor visibility was checked: {state}");
            thread::sleep(Duration::from_millis(4));
        }

        let deadline = Instant::now() + Duration::from_millis(250);
        loop {
            let mut cursor = w::CURSORINFO::default();
            w::GetCursorInfo(&mut cursor).expect("read native Windows cursor state");
            if cursor.hCursor == w::HCURSOR::NULL || !cursor.flags.has(co::CURSOR::SHOWING) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Windows kept the cursor visible during alternate drag on {label}: handle {:?}, flags {:?}",
                cursor.hCursor,
                cursor.flags
            );
            thread::sleep(Duration::from_millis(4));
        }
        button(false);
        key(co::VK::LSHIFT, false);
        // wait for the app to end the drag and give the pointer back before the next handle
        let release_deadline = Instant::now() + Duration::from_secs(1);
        loop {
            let state = app.request("ui.inspect", json!({}));
            if state["timelineSliderDrag"][drag_key] != true && state["input"]["primaryButtonDown"] != true {
                break;
            }
            assert!(Instant::now() < release_deadline, "the native {label} drag did not end after the button was released: {state}");
            thread::sleep(Duration::from_millis(8));
        }
    }
}
