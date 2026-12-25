//! The Tracker effect's controls: points placed and dragged on the Program picture, and its
//! buttons in Effect Controls.
//!
//! While the Tracker of a selected clip is in use (its effect selected in Effect Controls, or no
//! other effect or mask selected), a click on the picture adds a point, a drag moves one and an
//! Alt-click removes one. The buttons run the `tracker.*` commands.
//!
//! Automation keys: `program.tracker.point<n>` and `effectControls.tracker.*`.

use craft::behavior::kurbo::Point;
use craft::behavior::{CancelReason, CanvasView, Cursor, CursorIcon};
use craft::ui::canvas::{CanvasTool, ToolAction, ToolContext, ToolPath, ToolPointer};
use craft::ui::primitives::{ContentPainterCx, Draw};
use egui::{Color32, Pos2, Rect, Stroke, vec2};
use filmcraft_engine::tracker::has_point;
use filmcraft_geom::{Affine, Vec2};
use filmcraft_project::effect::{TRACKER, TRACKER_ON, TRACKER_POINTS};
use filmcraft_project::{ClipId, EffectInstance, TrackItem};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::state::Tool;

/// The most keyframes drawn along one point's path.
const MAX_PATH: usize = 2000;
/// How near the pointer takes hold of a point, in screen points, when its box is drawn smaller.
const GRAB: f32 = 10.0;

/// The Tracker in use on the Program picture.
#[derive(Clone, Debug)]
struct Scene {
    clip: ClipId,
    effect: usize,
    /// Clip pixels → the canvas's document.
    to_doc: Affine,
    size: Vec2,
    /// Half the side of the tracked box, in clip pixels.
    half: f64,
    /// Slot and position at the playhead.
    points: Vec<(usize, Vec2)>,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    /// `None` while a new point is being placed.
    slot: Option<usize>,
    /// Where the point is now, in clip pixels.
    at: Vec2,
    /// The point's offset from the pointer when it was taken hold of.
    grip: Vec2,
    moved: bool,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Add(Vec2),
    Move(usize, Vec2),
    Remove(usize),
}

/// The canvas tool that places, moves and removes points.
#[derive(Default)]
pub(crate) struct TrackerTool {
    scene: Option<Scene>,
    drag: Option<Drag>,
    actions: Vec<Action>,
}

/// The clip and Tracker the Program picture's clicks go to.
fn in_use(app: &FilmcraftApp) -> Option<(ClipId, usize, &TrackItem)> {
    if app.ui.tool != Tool::Selection || app.mask_pen.is_some() || app.session.state.selected_mask.is_some() || app.ui.eyedropper.is_some() {
        return None;
    }
    let seq = app.session.active_sequence()?;
    let ph = app.session.playhead();
    let selection = &app.session.state.selection;
    // another effect selected (Motion, say) keeps the picture for itself
    let selected = app.session.state.selected_effect.as_ref().filter(|e| selection.contains(&e.clip));
    let found = |clip: ClipId| {
        let (_, it) = seq.find_item(clip)?;
        if !it.range().contains(ph) {
            return None;
        }
        let index = match selected {
            Some(sel) => (sel.clip == clip).then(|| sel.index(&it.effects)).flatten()?,
            None => it.effects.iter().position(|e| e.effect == TRACKER && e.enabled)?,
        };
        it.effects.get(index).filter(|e| e.effect == TRACKER && e.enabled)?;
        Some((clip, index, it))
    };
    selection.iter().copied().find_map(found)
}

fn scene(app: &FilmcraftApp) -> Option<Scene> {
    let (clip, effect, it) = in_use(app)?;
    let seq = app.session.active_sequence()?;
    let project = &app.session.project;
    let e = it.effects.get(effect)?;
    let mt = it.effect_time_at(app.session.playhead());
    let size = filmcraft_render::source_size(project, it.item).unwrap_or((seq.settings.width, seq.settings.height));
    let par = crate::panels::monitor_view::pixel_aspect(app, crate::panels::monitor::Which::Program);
    let par = if par.is_finite() && par > 0.0 { par } else { 1.0 };
    let motion = filmcraft_render::motion_matrix(seq, it, size, filmcraft_render::source_par(project, it.item), mt);
    let to_doc = Affine::scale(par, 1.0).then_apply(&motion);
    to_doc.inverse()?;
    let points = TRACKER_POINTS
        .iter()
        .enumerate()
        .filter(|(slot, _)| has_point(e, *slot))
        .filter_map(|(slot, id)| Some((slot, e.params.get(*id)?.vec2_at(mt))))
        .filter(|(_, p)| p.x.is_finite() && p.y.is_finite())
        .collect();
    Some(Scene { clip, effect, to_doc, size: Vec2::new(f64::from(size.0), f64::from(size.1)), half: e.f64_at("feature_size", mt) / 2.0, points })
}

fn screen(view: &CanvasView, to_doc: &Affine, p: Vec2) -> Pos2 {
    let d = to_doc.apply(p);
    view.to_screen(Point::new(d.x, d.y))
}

impl TrackerTool {
    /// The pointer in clip pixels.
    fn clip_point(&self, pointer: &ToolPointer, cx: &ToolContext<'_>) -> Option<Vec2> {
        let space = cx.space()?;
        let doc = space.view.to_doc(pointer.pos);
        Some(self.scene.as_ref()?.to_doc.inverse()?.apply(Vec2::new(doc.x, doc.y)))
    }

    /// The point under `pos` on screen.
    fn point_at(&self, pos: Pos2, view: &CanvasView) -> Option<(usize, Vec2)> {
        let scene = self.scene.as_ref()?;
        scene
            .points
            .iter()
            .filter_map(|&(slot, p)| {
                let at = screen(view, &scene.to_doc, p);
                let reach = screen(view, &scene.to_doc, p + Vec2::new(scene.half, 0.0)).distance(at).max(GRAB);
                let far = at.distance(pos);
                (far <= reach).then_some((far, slot, p))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, slot, p)| (slot, p))
    }

    fn inside(&self, p: Vec2) -> bool {
        self.scene.as_ref().is_some_and(|s| p.x >= 0.0 && p.y >= 0.0 && p.x <= s.size.x && p.y <= s.size.y)
    }

    fn held(&self, p: Vec2) -> Vec2 {
        self.scene.as_ref().map_or(p, |s| Vec2::new(p.x.clamp(0.0, s.size.x), p.y.clamp(0.0, s.size.y)))
    }
}

impl CanvasTool for TrackerTool {
    fn press(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) -> ToolAction {
        self.drag = None;
        let (Some(at), Some(space)) = (self.clip_point(pointer, cx), cx.space()) else { return ToolAction::Ignored };
        if let Some((slot, p)) = self.point_at(pointer.pos, &space.view) {
            if pointer.mods.alt {
                self.actions.push(Action::Remove(slot));
                return ToolAction::Done;
            }
            self.drag = Some(Drag { slot: Some(slot), at: p, grip: p - at, moved: false });
            return ToolAction::Claimed;
        }
        if !self.inside(at) || pointer.mods.alt {
            return ToolAction::Ignored;
        }
        self.drag = Some(Drag { slot: None, at, grip: Vec2::new(0.0, 0.0), moved: false });
        ToolAction::Claimed
    }

    fn drag(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        let Some(at) = self.clip_point(pointer, cx) else { return };
        let Some(grip) = self.drag.map(|d| d.grip) else { return };
        let at = self.held(at + grip);
        if let Some(d) = self.drag.as_mut() {
            d.at = at;
            d.moved = true;
        }
    }

    fn release(&mut self, _: &ToolPointer, _: &mut ToolContext<'_>) {
        let Some(d) = self.drag.take() else { return };
        match d.slot {
            None => self.actions.push(Action::Add(d.at)),
            Some(slot) if d.moved => self.actions.push(Action::Move(slot, d.at)),
            Some(_) => {}
        }
    }

    fn cancel(&mut self, _: CancelReason, _: &mut ToolContext<'_>) {
        self.drag = None;
    }

    /// The points are painted with the picture ([`Overlay::paint`]).
    fn paint(&self, _: &Draw<'_>, _: &ToolContext<'_>) {}

    fn cursor(&self, cx: &ToolContext<'_>) -> Cursor {
        let over = cx.space().zip(cx.pointer).is_some_and(|(space, pointer)| self.point_at(pointer.pos, &space.view).is_some());
        Cursor::System(if over || self.drag.is_some_and(|d| d.slot.is_some()) { CursorIcon::Move } else { CursorIcon::Crosshair })
    }

    fn command_form(&self) -> ToolPath {
        ToolPath::Command("tracker.addPoint")
    }
}

/// The canvas tool while a Tracker is in use.
pub(crate) fn active_tool(app: &mut FilmcraftApp) -> Option<&mut TrackerTool> {
    let scene = scene(app);
    if scene.is_none() {
        app.tracker_tool.drag = None;
    }
    app.tracker_tool.scene = Some(scene?);
    Some(&mut app.tracker_tool)
}

/// Carries out what the tool asked for this pass.
pub(crate) fn finish(app: &mut FilmcraftApp) {
    let actions = std::mem::take(&mut app.tracker_tool.actions);
    let Some((clip, effect)) = app.tracker_tool.scene.as_ref().map(|s| (s.clip.0, s.effect)) else { return };
    for action in actions {
        let (command, params) = match action {
            Action::Add(at) => ("tracker.addPoint", json!({"clip": clip, "effect": effect, "at": [at.x, at.y]})),
            Action::Move(slot, at) => {
                let Some(param) = TRACKER_POINTS.get(slot) else { continue };
                ("effects.setParam", json!({"clip": clip, "effect": effect, "param": param, "value": [at.x, at.y]}))
            }
            Action::Remove(slot) => ("tracker.removePoint", json!({"clip": clip, "effect": effect, "point": slot + 1})),
        };
        run(app, command, params);
    }
}

fn run(app: &mut FilmcraftApp, command: &str, params: Value) {
    if let Err(err) = app.session.execute(command, params) {
        app.ui.status = err.to_string();
    }
}

struct Dot {
    slot: usize,
    now: Vec2,
    /// Its keyframed positions, in time order.
    path: Vec<Vec2>,
}

/// What the Program picture shows of the Tracker in use.
pub(crate) struct Overlay {
    to_doc: Affine,
    half: f64,
    dots: Vec<Dot>,
}

/// The points and paths to paint this pass.
pub(crate) fn overlay(app: &FilmcraftApp) -> Option<Overlay> {
    let scene = scene(app)?;
    let seq = app.session.active_sequence()?;
    let (_, it) = seq.find_item(scene.clip)?;
    let e = it.effects.get(scene.effect)?;
    let drag = app.tracker_tool.drag;
    let mut dots: Vec<Dot> = scene
        .points
        .iter()
        .map(|&(slot, now)| {
            let keys = TRACKER_POINTS.get(slot).and_then(|id| e.params.get(*id)).map_or(&[][..], |p| p.keyframes.as_slice());
            let step = keys.len().div_ceil(MAX_PATH).max(1);
            let path = keys.iter().step_by(step).filter_map(|k| k.value.as_vec2()).filter(|p| p.x.is_finite() && p.y.is_finite()).collect();
            let now = drag.filter(|d| d.slot == Some(slot)).map_or(now, |d| d.at);
            Dot { slot, now, path }
        })
        .collect();
    if let Some(d) = drag.filter(|d| d.slot.is_none())
        && let Some(slot) = (0..TRACKER_ON.len()).find(|i| !has_point(e, *i))
    {
        dots.push(Dot { slot, now: d.at, path: Vec::new() });
    }
    Some(Overlay { to_doc: scene.to_doc, half: scene.half, dots })
}

impl Overlay {
    /// Paints each point's path, box, cross and number through `view`. Returns each point's screen
    /// rect and automation id.
    pub(crate) fn paint(&self, cx: &ContentPainterCx<'_>, view: &CanvasView) -> Vec<(Rect, String)> {
        let style = cx.style_cx();
        let overlay = &style.tokens.color.overlay;
        let (line, fill) = (style.color(overlay.line).egui(), style.color(overlay.handle_fill).egui());
        let dark = Color32::from_black_alpha(170);
        let painter = &cx.painter;
        let stroke = |a: Pos2, b: Pos2, colour: Color32| {
            painter.line_segment([a, b], Stroke::new(3.0, dark));
            painter.line_segment([a, b], Stroke::new(1.0, colour));
        };
        let mut out = Vec::new();
        for dot in &self.dots {
            let at = |p: Vec2| screen(view, &self.to_doc, p);
            let path: Vec<Pos2> = dot.path.iter().map(|p| at(*p)).collect();
            for pair in path.windows(2) {
                if let [a, b] = pair {
                    stroke(*a, *b, line);
                }
            }
            let h = self.half;
            let corners = [(-h, -h), (h, -h), (h, h), (-h, h)].map(|(x, y)| at(dot.now + Vec2::new(x, y)));
            for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                stroke(*a, *b, fill);
            }
            let c = at(dot.now);
            for dir in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
                stroke(c + dir * 3.0, c + dir * 11.0, fill);
            }
            let number = (dot.slot + 1).to_string();
            let corner = corners.iter().fold(c, |best, p| if p.x - p.y > best.x - best.y { *p } else { best });
            let font = egui::FontId::proportional(13.0);
            painter.text(corner + vec2(4.0, 1.0), egui::Align2::LEFT_BOTTOM, &number, font.clone(), dark);
            painter.text(corner + vec2(3.0, 0.0), egui::Align2::LEFT_BOTTOM, &number, font, fill);
            out.push((Rect::from_center_size(c, vec2(2.0 * GRAB, 2.0 * GRAB)), format!("program.tracker.point{}", dot.slot + 1)));
        }
        out
    }
}

/// Whether Effect Controls shows parameter `id` of `e`: not the on/off switches, nor the rows of
/// points that are not there.
pub(crate) fn shows(e: &EffectInstance, id: &str) -> bool {
    if e.effect != TRACKER {
        return true;
    }
    if TRACKER_ON.contains(&id) {
        return false;
    }
    TRACKER_POINTS.iter().position(|p| *p == id).is_none_or(|slot| has_point(e, slot))
}

/// The rows of buttons above the Tracker's parameters: their labels in the list.
pub(crate) fn row_labels() -> [&'static str; 3] {
    [tl!("Points"), tl!("Track"), tl!("Remove")]
}

/// The buttons of row `row` of the Tracker at `effect` of `clip`.
pub(crate) fn cell(app: &mut FilmcraftApp, ui: &mut egui::Ui, clip: ClipId, effect: usize, row: u8) {
    use craft::ui::buttons::Button;
    use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
    use craft::ui::layout_components::Row;

    let job = app.session.tracker_jobs.iter().find(|j| j.clip == clip && j.effect == effect).map(|j| j.job);
    let progress = job.and_then(|id| app.session.jobs.iter().find(|j| j.id == id)).map(|j| {
        use std::sync::atomic::Ordering;
        let (done, total) = (j.progress.done.load(Ordering::Relaxed), j.progress.total.load(Ordering::Relaxed));
        format!("{}%", done.saturating_mul(100) / total.max(1))
    });
    let buttons: &[(&str, &str, &str, Value)] = match row {
        0 => &[("add", tl!("Add Point"), "tracker.addPoint", Value::Null)],
        1 if job.is_some() => &[("stop", tl!("Stop"), "tracker.stop", Value::Null)],
        1 => &[
            ("backward", tl!("◀ Back"), "tracker.track", json!({"direction": "backward"})),
            ("forward", tl!("Forward ▶"), "tracker.track", json!({"direction": "forward"})),
            ("both", tl!("Both"), "tracker.track", json!({"direction": "both"})),
        ],
        _ => &[
            ("clear", tl!("Tracking"), "tracker.clear", Value::Null),
            ("removeLast", tl!("Last Point"), "tracker.removePoint", Value::Null),
            ("removeAll", tl!("All Points"), "tracker.removePoint", json!({"point": "all"})),
        ],
    };
    let mut pressed = None;
    Row::new().show(ui, |ui, _| {
        for (key, label, command, extra) in buttons {
            if Button::new(*label).automation_key(format!("effectControls.tracker.{key}")).show(ui).clicked() {
                pressed = Some((*command, extra.clone()));
            }
        }
        if row == 1
            && let Some(progress) = &progress
        {
            ui.label(progress);
        }
    });
    if let Some((command, extra)) = pressed {
        let mut params = json!({"clip": clip.0, "effect": effect});
        if let (Some(into), Value::Object(from)) = (params.as_object_mut(), extra) {
            into.extend(from);
        }
        app.ui.status.clear();
        run(app, command, params);
    }
}
