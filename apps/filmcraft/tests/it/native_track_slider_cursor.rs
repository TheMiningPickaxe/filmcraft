#![cfg(windows)]

use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use winsafe::{self as w, co, guard::DestroyCursorGuard, prelude::*};

pub(crate) struct PhysicalInputLock;

impl PhysicalInputLock {
    pub(crate) fn acquire() -> Self {
        let mut message = w::MSG::default();
        let _ = w::PeekMessage(&mut message, None, 0, 0, co::PM::NOREMOVE);
        let start = w::GetCursorPos().expect("read pointer before confining it");
        confine_pointer_to(start);
        assert_mouse_can_be_moved(start);
        Self
    }
}

pub(crate) struct DesktopApp {
    pub(crate) child: Child,
    port: u16,
    token: String,
    data_dir: std::path::PathBuf,
}

impl DesktopApp {
    pub(crate) fn launch() -> Self {
        let app = Self::start(true);
        app.open_demo_project();
        app.request("ui.set", json!({"timeline": {"videoTrackHeight": 24.0, "audioTrackHeight": 24.0}}));
        app
    }

    /// The app as a user first sees it: the main page where a project is picked, nothing opened.
    pub(crate) fn launch_home() -> Self {
        Self::start(false)
    }

    fn start(empty: bool) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve a local control port");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let token = format!("{unique:032x}{:032x}", u128::from(std::process::id()));
        let data_dir = std::env::temp_dir().join(format!("filmcraft-native-cursor-{}-{unique:x}", std::process::id()));
        std::fs::create_dir_all(&data_dir).expect("create isolated app data directory");
        let child = Command::new(env!("CARGO_BIN_EXE_filmcraft"))
            .args(["--control", &port.to_string()])
            .args(if empty { &["--empty"][..] } else { &[][..] })
            .args(["--no-recover", "--data-dir"])
            .arg(&data_dir)
            .env("FILMCRAFT_CONTROL_TOKEN", &token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start FilmCraft with a native window and control listener");
        let mut app = Self { child, port, token, data_dir };
        app.wait_for_control();
        app
    }

    /// The empty app shows a start screen: the Timeline and its sliders only exist once "Demo project" is pressed.
    fn open_demo_project(&self) {
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            if self.try_request("ui.click", json!({"id": "timeline.openDemo"})).is_ok_and(|reply| reply["ok"] == true) {
                return;
            }
            assert!(Instant::now() < deadline, "the Demo project button never appeared on the start screen");
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn wait_for_control(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(reply) = self.try_request("ui.inspect", json!({})) {
                if reply["ok"] == true {
                    return;
                }
            }
            if let Some(status) = self.child.try_wait().expect("check app startup") {
                panic!("FilmCraft exited before exposing its control channel: {status}");
            }
            assert!(Instant::now() < deadline, "FilmCraft did not expose its control channel within 30 seconds");
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub(crate) fn request(&self, method: &str, params: Value) -> Value {
        let reply = self.try_request(method, params).unwrap_or_else(|error| panic!("{method} request failed: {error}"));
        assert_eq!(reply["ok"], true, "{method} request rejected: {reply}");
        reply["result"].clone()
    }

    fn try_request(&self, method: &str, params: Value) -> Result<Value, String> {
        let mut stream = TcpStream::connect_timeout(
            &format!("127.0.0.1:{}", self.port).parse().map_err(|error| format!("bad control address: {error}"))?,
            Duration::from_millis(300),
        )
        .map_err(|error| error.to_string())?;
        stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(|error| error.to_string())?;
        // a connection must authenticate once before its first ordinary request
        writeln!(stream, "{}", json!({"id": 1, "method": "auth", "params": {"token": self.token}})).map_err(|error| error.to_string())?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|error| error.to_string())?;
        let auth: Value = serde_json::from_str(&line).map_err(|error| format!("invalid control reply {line:?}: {error}"))?;
        if auth["ok"] != true {
            return Err(format!("control authentication refused: {auth}"));
        }
        writeln!(reader.get_mut(), "{}", json!({"id": 2, "method": method, "params": params})).map_err(|error| error.to_string())?;
        line.clear();
        reader.read_line(&mut line).map_err(|error| error.to_string())?;
        serde_json::from_str(&line).map_err(|error| format!("invalid control reply {line:?}: {error}"))
    }

    pub(crate) fn circle(&self, id: &str) -> [f32; 4] {
        // the sliders appear a moment after the sequence opens: wait for the element instead of assuming it
        let deadline = Instant::now() + Duration::from_secs(5);
        let element = loop {
            let elements = self.request("ui.elements", json!({"prefix": id}));
            let found = elements.as_array().and_then(|items| items.iter().find(|item| item["id"] == id)).cloned();
            if let Some(element) = found {
                break element;
            }
            assert!(Instant::now() < deadline, "no visible native UI element {id} after 5 seconds: {elements}");
            thread::sleep(Duration::from_millis(100));
        };
        let rect = element["rect"].as_array().unwrap_or_else(|| panic!("element {id} has no rectangle: {element}"));
        assert_eq!(rect.len(), 4, "element {id} rectangle shape");
        std::array::from_fn(|index| rect[index].as_f64().expect("rectangle coordinate is numeric") as f32)
    }
}

impl Drop for DesktopApp {
    fn drop(&mut self) {
        let _ = self.try_request("app.quit", json!({}));
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

pub(crate) fn main_window(process_id: u32) -> w::HWND {
    // The title is the project's name once a project is open, so the window is the app's biggest visible one.
    let mut result: Option<(i64, w::HWND)> = None;
    w::EnumWindows(|hwnd| {
        let (_, owner) = hwnd.GetWindowThreadProcessId();
        if owner == process_id && hwnd.IsWindowVisible() {
            let area = hwnd.GetWindowRect().map_or(0, |r| i64::from(r.right - r.left) * i64::from(r.bottom - r.top));
            if result.as_ref().is_none_or(|(best, _)| area > *best) {
                result = Some((area, hwnd));
            }
        }
        true
    })
    .expect("enumerate native windows");
    result.expect("find FilmCraft's visible native window").1
}

struct CursorCatalog {
    arrow: DestroyCursorGuard,
    hand: DestroyCursorGuard,
    vertical: DestroyCursorGuard,
    resize: Vec<DestroyCursorGuard>,
}

impl CursorCatalog {
    fn load() -> Self {
        let app_instance = w::HINSTANCE::NULL;
        let arrow = app_instance.LoadCursor(w::IdIdcStr::Idc(co::IDC::ARROW)).expect("load the system arrow cursor");
        let hand = app_instance.LoadCursor(w::IdIdcStr::Idc(co::IDC::HAND)).expect("load the system hand cursor");
        let resize = [co::IDC::SIZENS, co::IDC::SIZEWE, co::IDC::SIZENWSE, co::IDC::SIZENESW, co::IDC::SIZEALL]
            .into_iter()
            .map(|id| app_instance.LoadCursor(w::IdIdcStr::Idc(id)).expect("load a system resize cursor"))
            .collect();
        let vertical = app_instance.LoadCursor(w::IdIdcStr::Idc(co::IDC::SIZENS)).expect("load the vertical resize cursor");
        Self { arrow, hand, vertical, resize }
    }
}

pub(crate) struct PointerRestore {
    pub(crate) position: w::POINT,
    pub(crate) clip: w::RECT,
    pub(crate) button_down: bool,
}

impl PointerRestore {
    pub(crate) fn button(&mut self, pressed: bool) {
        native_click(pressed);
        self.button_down = pressed;
    }
}

impl Drop for PointerRestore {
    fn drop(&mut self) {
        if self.button_down {
            native_click(false);
        }
        let _ = w::ClipCursor(Some(&self.clip));
        let _ = w::SetCursorPos(self.position.x, self.position.y);
    }
}

fn read_cursor() -> w::CURSORINFO {
    let mut info = w::CURSORINFO::default();
    w::GetCursorInfo(&mut info).expect("read current Windows cursor");
    info
}

/// What the Windows cursor must be over a spot of the Timeline.
#[derive(Clone, Copy, PartialEq)]
enum Expect {
    /// The pointing hand: the edge circles of the sliders.
    Hand,
    /// The vertical resize arrow: the thin lines between the tracks are dragged up and down.
    VerticalArrow,
}

fn assert_windows_hand(app: &DesktopApp, hwnd: &w::HWND, cursors: &CursorCatalog, pixels_per_point: f64, point: egui::Pos2, label: &str) {
    assert_windows_cursor(app, hwnd, cursors, pixels_per_point, point, label, Expect::Hand);
}

fn assert_windows_vertical_arrow(app: &DesktopApp, hwnd: &w::HWND, cursors: &CursorCatalog, pixels_per_point: f64, point: egui::Pos2, label: &str) {
    assert_windows_cursor(app, hwnd, cursors, pixels_per_point, point, label, Expect::VerticalArrow);
}

fn assert_windows_cursor(app: &DesktopApp, hwnd: &w::HWND, cursors: &CursorCatalog, pixels_per_point: f64, point: egui::Pos2, label: &str, expect: Expect) {
    let inspected = app.request("ui.inspect", json!({}));
    let coordinate_scale = native_coordinate_scale(hwnd, &inspected);
    let origin = hwnd.ClientToScreen(w::POINT::default()).expect("map client origin to desktop pixels");
    let target =
        w::POINT { x: origin.x + (f64::from(point.x) * coordinate_scale).round() as i32, y: origin.y + (f64::from(point.y) * coordinate_scale).round() as i32 };
    native_move(target.x, target.y);
    let mut moved = w::GetCursorPos().expect("confirm native pointer movement");
    if (moved.x - target.x).abs() > 1 || (moved.y - target.y).abs() > 1 {
        // With display scaling the 0..65535 mapping of a pixel can land a couple of pixels away: put the pointer on it exactly.
        let _ = w::SetCursorPos(target.x, target.y);
        moved = w::GetCursorPos().expect("confirm native pointer movement after correcting it");
    }
    assert!((moved.x - target.x).abs() <= 1, "Windows missed the edge sample x coordinate at {label}: expected {}, got {}", target.x, moved.x);
    assert!((moved.y - target.y).abs() <= 1, "Windows missed the edge sample y coordinate at {label}: expected {}, got {}", target.y, moved.y);
    let hit_window = w::HWND::WindowFromPoint(target).expect("find native window under the sampled edge");
    let (_, hit_process) = hit_window.GetWindowThreadProcessId();
    assert_eq!(
        hit_process,
        app.child.id(),
        "native pointer missed FilmCraft at {label}: target ({}, {}), hit process {hit_process}, hit title {:?}",
        target.x,
        target.y,
        hit_window.GetWindowText()
    );
    // This confirms the Timeline hit test claims the native edge location in the real app frame.
    let mut inspected = app.request("ui.inspect", json!({}));
    let input_deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let hover = inspected["pointerHoverPos"].as_array();
        let is_at_target = hover.is_some_and(|position| {
            position[0].as_f64().is_some_and(|x| (x - f64::from(point.x)).abs() <= 3.0)
                && position[1].as_f64().is_some_and(|y| (y - f64::from(point.y)).abs() <= 3.0)
        });
        if is_at_target || Instant::now() >= input_deadline {
            break;
        }
        thread::sleep(Duration::from_millis(8));
        inspected = app.request("ui.inspect", json!({}));
    }
    let hover = inspected["pointerHoverPos"].as_array().unwrap_or_else(|| panic!("FilmCraft did not report a native pointer position at {label}: {inspected}"));
    let hover_x = hover[0].as_f64().expect("hover x is numeric");
    let hover_y = hover[1].as_f64().expect("hover y is numeric");
    assert!(
        (hover_x - f64::from(point.x)).abs() <= 3.0 && (hover_y - f64::from(point.y)).abs() <= 3.0,
        "native-to-egui pointer mapping missed {label}: expected ({}, {}), app reports ({hover_x}, {hover_y}), screen ({}, {}), pixelsPerPoint {pixels_per_point}",
        point.x,
        point.y,
        target.x,
        target.y
    );
    assert_eq!(inspected["input"]["nativeWindowFocused"], true, "FilmCraft's native window lost focus while sampling {label}: {inspected}");
    assert_eq!(inspected["input"]["effectiveWindowFocused"], true, "egui lost focus while sampling {label}: {inspected}");
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut current = read_cursor();
    let mut position = w::GetCursorPos().expect("read desktop pointer position");
    while Instant::now() < deadline {
        let wanted = if expect == Expect::Hand { &cursors.hand } else { &cursors.vertical };
        if (position.x - target.x).abs() <= 1 && (position.y - target.y).abs() <= 1 && current.hCursor == **wanted {
            break;
        }
        thread::sleep(Duration::from_millis(8));
        current = read_cursor();
        position = w::GetCursorPos().expect("read desktop pointer position");
    }
    assert!(current.flags.has(co::CURSOR::SHOWING), "Windows reports a visible cursor at {label}");
    assert!((position.x - target.x).abs() <= 1, "Windows pointer missed requested x coordinate at {label}: expected {}, got {}", target.x, position.x);
    assert!((position.y - target.y).abs() <= 1, "Windows pointer missed requested y coordinate at {label}: expected {}, got {}", target.y, position.y);
    if expect == Expect::VerticalArrow {
        assert_eq!(current.hCursor, *cursors.vertical, "Windows must display IDC_SIZENS at {label}; got {:?}", current.hCursor);
        return;
    }
    assert_ne!(current.hCursor, *cursors.arrow, "Windows is still displaying IDC_ARROW at {label}; native cursor handle {:?}", current.hCursor);
    assert!(cursors.resize.iter().all(|candidate| current.hCursor != **candidate), "Windows is displaying a resize cursor at {label}: {:?}", current.hCursor);
    assert_eq!(current.hCursor, *cursors.hand, "Windows must display IDC_HAND at {label}; got {:?} at ({}, {})", current.hCursor, position.x, position.y);
}

fn assert_circle_in_maximized_window(app: &DesktopApp, hwnd: &w::HWND, center: egui::Pos2, pixels_per_point: f64, label: &str) {
    let inspected = app.request("ui.inspect", json!({}));
    let coordinate_scale = native_coordinate_scale(hwnd, &inspected);
    let current_origin = hwnd.ClientToScreen(w::POINT::default()).expect("read native client origin");
    let current_target = w::POINT::with(
        current_origin.x + (f64::from(center.x) * coordinate_scale).round() as i32,
        current_origin.y + (f64::from(center.y) * coordinate_scale).round() as i32,
    );
    let client = hwnd.GetClientRect().expect("read maximized native client dimensions");
    let screen_width = w::GetSystemMetrics(co::SM::CXSCREEN);
    let screen_height = w::GetSystemMetrics(co::SM::CYSCREEN);
    assert!(hwnd.IsZoomed(), "FilmCraft's native test window must stay maximized while sampling {label}");
    assert!(
        (0..screen_width).contains(&current_target.x) && (0..screen_height).contains(&current_target.y),
        "{label} must be physically visible in the maximized test window: target ({}, {}), client bounds ({}, {}), display {screen_width}x{screen_height}, client origin ({}, {}), pixelsPerPoint {pixels_per_point}, client coordinate scale {coordinate_scale}",
        current_target.x,
        current_target.y,
        current_origin.x + client.right,
        current_origin.y + client.bottom,
        current_origin.x,
        current_origin.y
    );
}

pub(crate) fn native_coordinate_scale(hwnd: &w::HWND, ui_state: &Value) -> f64 {
    let client = hwnd.GetClientRect().expect("read native client dimensions");
    let ui_width = ui_state["window"][0].as_f64().expect("UI reports a logical window width");
    let ui_height = ui_state["window"][1].as_f64().expect("UI reports a logical window height");
    let scale_x = f64::from(client.right - client.left) / ui_width;
    let scale_y = f64::from(client.bottom - client.top) / ui_height;
    assert!(scale_x.is_finite() && scale_y.is_finite() && scale_x > 0.0 && scale_y > 0.0, "native client-to-UI scale is positive: {scale_x}x{scale_y}");
    assert!((scale_x - scale_y).abs() < 0.02, "native client-to-UI scale is consistent: {scale_x}x{scale_y}");
    (scale_x + scale_y) * 0.5
}

fn native_click(pressed: bool) {
    let flags = if pressed { co::MOUSEEVENTF::LEFTDOWN } else { co::MOUSEEVENTF::LEFTUP };
    let sent = w::SendInput(&[w::HwKbMouse::Mouse(w::MOUSEINPUT { dwFlags: flags, ..Default::default() })]).expect("send native mouse button input");
    assert_eq!(sent, 1, "Windows accepted native mouse button input");
}

pub(crate) fn native_move(x: i32, y: i32) {
    confine_pointer_to(w::POINT::with(x, y));
    let width = w::GetSystemMetrics(co::SM::CXSCREEN).saturating_sub(1).max(1);
    let height = w::GetSystemMetrics(co::SM::CYSCREEN).saturating_sub(1).max(1);
    let dx = (i64::from(x.clamp(0, width)) * 65_535 / i64::from(width)) as i32;
    let dy = (i64::from(y.clamp(0, height)) * 65_535 / i64::from(height)) as i32;
    let sent = w::SendInput(&[w::HwKbMouse::Mouse(w::MOUSEINPUT { dx, dy, dwFlags: co::MOUSEEVENTF::MOVE | co::MOUSEEVENTF::ABSOLUTE, ..Default::default() })])
        .expect("send native mouse movement");
    assert_eq!(sent, 1, "Windows accepted native mouse movement");
}

/// Stops the test at once, before the app is started, when Windows will not let it move the mouse (a locked screen,
/// another program holding the pointer): nothing below can pass then, and waiting only keeps the app open for nothing.
fn assert_mouse_can_be_moved(start: w::POINT) {
    let target = w::POINT::with(start.x + 1, start.y);
    let moved = w::SetCursorPos(target.x, target.y).is_ok() && w::GetCursorPos().is_ok_and(|now| now.x == target.x && now.y == target.y);
    let _ = w::SetCursorPos(start.x, start.y);
    assert!(moved, "Windows would not let the test move the mouse (screen locked, or another program holds the pointer): stopping before the app is started");
}

pub(crate) fn confine_pointer_to(point: w::POINT) {
    let _ = w::ClipCursor(Some(&w::RECT { left: point.x - 1, top: point.y - 1, right: point.x + 2, bottom: point.y + 2 }));
}

#[test]
fn windows_displays_the_hand_cursor_on_track_slider_edges_during_hover_click_and_drag() {
    let _turn = super::native_alternate_drag_cursor::NATIVE_UI_TEST_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut pointer = PointerRestore {
        position: w::GetCursorPos().expect("remember the desktop pointer position"),
        clip: w::GetClipCursor().expect("remember the current Windows pointer clip region"),
        button_down: false,
    };
    // the mouse is locked and tried first thing, so a test that cannot move it ends before the app is even started
    let _first_lock = PhysicalInputLock::acquire();
    let app = DesktopApp::launch();
    let hwnd = main_window(app.child.id());
    // The app's control mode intentionally starts inactive. Maximize the actual native window,
    // matching the fullscreen layout where users operate the timeline.
    hwnd.ShowWindow(co::SW::SHOWMAXIMIZED);
    assert!(hwnd.IsZoomed(), "FilmCraft's native test window must open maximized before cursor sampling");
    hwnd.SetWindowPos(
        w::HwndPlace::Place(co::HWND_PLACE::TOPMOST),
        w::POINT::default(),
        w::SIZE::default(),
        co::SWP::SHOWWINDOW | co::SWP::NOACTIVATE | co::SWP::NOSIZE | co::SWP::NOMOVE,
    )
    .expect("show the maximized native window above other windows");
    let initial_inspect = app.request("ui.inspect", json!({}));
    let pixels_per_point = initial_inspect["pixelsPerPoint"].as_f64().expect("native UI reports pixels per point");
    // The control channel can no longer resize the window: wait until the app's layout covers the whole native
    // client area (one scale across and down), whatever the display scaling.
    let _ = pixels_per_point;
    let resize_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let resized = app.request("ui.inspect", json!({}));
        let size = resized["window"].as_array().expect("native UI reports its client-sized layout");
        let width = size[0].as_f64().expect("native UI width is numeric");
        let height = size[1].as_f64().expect("native UI height is numeric");
        let client = hwnd.GetClientRect().expect("read maximized native client dimensions");
        let scale_x = f64::from(client.right - client.left) / width;
        let scale_y = f64::from(client.bottom - client.top) / height;
        if scale_x.is_finite() && scale_y.is_finite() && (scale_x - scale_y).abs() < 0.02 {
            break;
        }
        assert!(
            Instant::now() < resize_deadline,
            "FilmCraft's layout did not settle to the maximized native client size: client {}x{}, layout ({width}, {height})",
            client.right - client.left,
            client.bottom - client.top
        );
        thread::sleep(Duration::from_millis(12));
    }
    w::ClipCursor(None).expect("temporarily clear an earlier app's pointer confinement for this isolated test");
    let cursors = CursorCatalog::load();
    // Control mode opens inactive by design. A real click inside the topmost test window gives
    // Windows the same activation path as a user, which is required before checking WM_SETCURSOR.
    let client_origin = hwnd.ClientToScreen(w::POINT::default()).expect("map test window to desktop coordinates");
    let activation_point = w::POINT::with(client_origin.x + 40, client_origin.y + 40);
    confine_pointer_to(activation_point);
    w::SetCursorPos(activation_point.x, activation_point.y).expect("move into the test window to activate it");
    let hit_window = w::HWND::WindowFromPoint(activation_point).expect("find the native window at the activation click");
    assert_eq!(hit_window.GetWindowThreadProcessId().1, app.child.id(), "activation click must land in the FilmCraft test window");
    pointer.button(true);
    thread::sleep(Duration::from_millis(25));
    pointer.button(false);
    let foreground_deadline = Instant::now() + Duration::from_secs(2);
    let mut is_foreground = false;
    while Instant::now() < foreground_deadline {
        is_foreground = w::HWND::GetForegroundWindow().is_some_and(|window| window.GetWindowThreadProcessId().1 == app.child.id());
        if is_foreground {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(is_foreground, "FilmCraft's native window must be foreground before sampling its cursor");
    let _input_lock = PhysicalInputLock::acquire();
    hwnd.SetWindowPos(
        w::HwndPlace::Place(co::HWND_PLACE::TOPMOST),
        w::POINT::default(),
        w::SIZE::default(),
        co::SWP::SHOWWINDOW | co::SWP::NOACTIVATE | co::SWP::NOSIZE | co::SWP::NOMOVE,
    )
    .expect("keep the maximized FilmCraft test window above desktop overlays during cursor sampling");

    for (slider, edge) in [("video", "topCircle"), ("video", "bottomCircle"), ("audio", "topCircle"), ("audio", "bottomCircle")] {
        let id = format!("timeline.trackSlider.{slider}.{edge}");
        let rect = app.circle(&id);
        let center = egui::pos2(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        let inspected = app.request("ui.inspect", json!({}));
        let pixels_per_point = inspected["pixelsPerPoint"].as_f64().expect("native UI reports pixels per point");
        assert_circle_in_maximized_window(&app, &hwnd, center, pixels_per_point, &id);
        assert_windows_hand(&app, &hwnd, &cursors, pixels_per_point, center, &format!("{id} hover"));
        pointer.button(true);
        assert_windows_hand(&app, &hwnd, &cursors, pixels_per_point, center, &format!("{id} click"));
        assert_windows_hand(&app, &hwnd, &cursors, pixels_per_point, center + egui::vec2(1.0, 0.0), &format!("{id} drag"));
        pointer.button(false);
    }

    let zoom = app.circle("timeline.zoomBar");
    let zoom_height = zoom[3];
    let zoom_center_y = zoom[1] + zoom_height / 2.0;
    for (edge, x) in [("leftCircle", zoom[0] + zoom_height / 2.0), ("rightCircle", zoom[0] + zoom[2] - zoom_height / 2.0)] {
        let id = format!("timeline.zoomBar.{edge}");
        let center = egui::pos2(x, zoom_center_y);
        let inspected = app.request("ui.inspect", json!({}));
        let pixels_per_point = inspected["pixelsPerPoint"].as_f64().expect("native UI reports pixels per point");
        assert_circle_in_maximized_window(&app, &hwnd, center, pixels_per_point, &id);
        assert_windows_hand(&app, &hwnd, &cursors, pixels_per_point, center, &format!("{id} hover"));
        pointer.button(true);
        assert_windows_hand(&app, &hwnd, &cursors, pixels_per_point, center, &format!("{id} click"));
        pointer.button(false);
    }

    // The thin lines between the tracks are dragged: the pointer is a vertical arrow over them and pressed on them, in
    // the headers and along the lanes alike.
    let lines = app.request("ui.elements", json!({"prefix": "timeline.trackLine."}));
    let lines = lines.as_array().expect("the Timeline lists its track lines");
    assert!(lines.len() >= 3, "the demo project shows several track lines: {lines:?}");
    for line in lines {
        let id = line["id"].as_str().expect("a track line has an id");
        let rect: Vec<f32> = line["rect"].as_array().expect("a track line has a rectangle").iter().map(|v| v.as_f64().expect("numeric") as f32).collect();
        let y = rect[1] + rect[3] / 2.0;
        for (part, x) in [("header", rect[0] + 30.0), ("lane", rect[0] + rect[2] - 80.0)] {
            let spot = egui::pos2(x, y);
            let inspected = app.request("ui.inspect", json!({}));
            let pixels_per_point = inspected["pixelsPerPoint"].as_f64().expect("native UI reports pixels per point");
            assert_circle_in_maximized_window(&app, &hwnd, spot, pixels_per_point, id);
            assert_windows_vertical_arrow(&app, &hwnd, &cursors, pixels_per_point, spot, &format!("{id} {part} hover"));
            pointer.button(true);
            assert_windows_vertical_arrow(&app, &hwnd, &cursors, pixels_per_point, spot, &format!("{id} {part} press"));
            pointer.button(false);
        }
    }
}
