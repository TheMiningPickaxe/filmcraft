//! The Tracker effect's commands (`tracker.*`): place points on a clip and follow them.
//!
//! Points are the effect's `point1` … `point8` parameters, in clip pixels, so moving one is an
//! ordinary `effects.setParam`. `tracker.track` follows them frame by frame in a background job and
//! writes keyframes as they arrive, as one undo step (see [`poll`]). The method is
//! [`filmcraft_render::point_track`].

use std::sync::{Arc, Mutex};

use filmcraft_geom::Vec2;
use filmcraft_project::effect::{TRACKER, TRACKER_ON, TRACKER_POINTS};
use filmcraft_project::{ClipId, EffectInstance, Param, ParamValue, TrackItem};
use filmcraft_render::point_track::{PointTracker, Step, step_all};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, clip_p, has_seq, str_p, time_p, u64_p};
use crate::{EngineError, Result, Session};

type Run = fn(&mut Session, &Value) -> Result<Value>;

fn spec(id: &'static str, label: &'static str, params: &'static str, run: Run) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run, journal: true, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec("tracker.addPoint", "Add Tracking Point", r#"{"clip":id?,"effect":index?,"at":[x,y]?,"time":ticks?}"#, add_point),
        spec("tracker.removePoint", "Remove Tracking Point", r#"{"clip":id?,"effect":index?,"point":1..8|"all"?}"#, remove_point),
        spec("tracker.clear", "Clear Tracking", r#"{"clip":id?,"effect":index?,"point":1..8?,"time":ticks?}"#, clear),
        spec(
            "tracker.track",
            "Track Points",
            r#"{"clip":id?,"effect":index?,"points":[1..8]?,"direction":"forward"|"backward"|"both"?,"frames":n?,"time":ticks?,"wait":bool?}"#,
            track,
        ),
        CommandSpec { journal: false, ..spec("tracker.stop", "Stop Tracking", "{}", stop) },
        CommandSpec { journal: false, ..spec("tracker.points", "List Tracking Points", r#"{"clip":id?,"effect":index?,"time":ticks?}"#, list) },
    ]
}

/// The box and search sizes of a Tracker newly applied to a picture `size` pixels large.
pub(crate) fn size_for(e: &mut EffectInstance, size: (u32, u32)) {
    let side = (f64::from(size.0.max(size.1)) / 30.0).round().clamp(16.0, 256.0);
    for id in ["feature_size", "search"] {
        e.params.insert(id.to_string(), Param::new(ParamValue::Float(side)));
    }
}

/// Whether slot `slot` (0-based) of the Tracker `e` holds a point.
pub fn has_point(e: &EffectInstance, slot: usize) -> bool {
    TRACKER_ON.get(slot).and_then(|id| e.params.get(*id)).is_some_and(|p| p.value.as_bool() == Some(true))
}

/// The Tracker a command addresses: its clip and its index among that clip's effects.
pub fn target(s: &Session, p: &Value) -> Option<(ClipId, usize)> {
    let seq = s.active_sequence()?;
    let tracker_of = |clip: ClipId| {
        let (_, it) = seq.find_item(clip)?;
        let sel = s.state.selected_effect.as_ref().filter(|e| e.clip == clip);
        let index = match p.get("effect") {
            Some(v) => v.as_u64().map(|n| n as usize),
            None => sel
                .and_then(|e| e.index(&it.effects))
                .filter(|i| it.effects.get(*i).is_some_and(|e| e.effect == TRACKER))
                .or_else(|| it.effects.iter().position(|e| e.effect == TRACKER)),
        }?;
        it.effects.get(index).is_some_and(|e| e.effect == TRACKER).then_some((clip, index))
    };
    match clip_p(p, "clip") {
        Some(c) => tracker_of(c),
        None => s.state.selected_effect.as_ref().map(|e| e.clip).into_iter().chain(s.state.selection.iter().copied()).find_map(tracker_of),
    }
}

fn need_target(s: &Session, p: &Value, command: &str) -> Result<(ClipId, usize)> {
    target(s, p).ok_or_else(|| bad(command, "apply the Tracker effect to a clip and select it first"))
}

fn item(s: &Session, clip: ClipId) -> Option<TrackItem> {
    s.active_sequence().and_then(|q| q.find_item(clip)).map(|(_, i)| i.clone())
}

fn clip_size(s: &Session, it: &TrackItem) -> (f64, f64) {
    let (w, h) = filmcraft_render::source_size(&s.project, it.item)
        .or_else(|| s.active_sequence().map(|q| (q.settings.width, q.settings.height)))
        .unwrap_or((1920, 1080));
    (f64::from(w.max(1)), f64::from(h.max(1)))
}

/// The clip's media time under `time` (default: the playhead), held inside the clip.
fn media_time(s: &Session, p: &Value, it: &TrackItem) -> Tick {
    let ph = time_p(s, p, "").unwrap_or(s.playhead());
    it.effect_time_at(ph.clamp(it.start, (it.end() - Tick(1)).max(it.start)))
}

fn edit_tracker<R>(s: &mut Session, clip: ClipId, index: usize, label: &str, f: impl FnOnce(&mut EffectInstance) -> Result<R>) -> Result<R> {
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    s.edit(label, move |pr, _| {
        let q = pr.sequence_mut(seq_id).ok_or(EngineError::NoSequence)?;
        let (track, _) = q.find_item(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        if q.track(track).is_some_and(|t| t.locked) {
            return Err(bad("tracker", "the clip's track is locked"));
        }
        let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        let e = it.effects.get_mut(index).filter(|e| e.effect == TRACKER).ok_or_else(|| bad("tracker", "the Tracker effect is gone"))?;
        f(e)
    })
}

/// A 1-based `point` parameter as a slot.
fn slot_of(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|n| usize::try_from(n).ok()).and_then(|n| n.checked_sub(1)).filter(|i| *i < TRACKER_POINTS.len())
}

fn set(e: &mut EffectInstance, id: &str, value: ParamValue) {
    e.params.insert(id.to_string(), Param::new(value));
}

fn add_point(s: &mut Session, p: &Value) -> Result<Value> {
    let (clip, index) = need_target(s, p, "tracker.addPoint")?;
    let it = item(s, clip).ok_or_else(|| bad("tracker.addPoint", "no such clip"))?;
    let (w, h) = clip_size(s, &it);
    let at = match p.get("at") {
        Some(v) => {
            let xy = v.as_array().and_then(|a| Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
            let (x, y) = xy.ok_or_else(|| bad("tracker.addPoint", "`at` is [x, y] in clip pixels"))?;
            Vec2::new(x.clamp(0.0, w), y.clamp(0.0, h))
        }
        None => Vec2::new(w / 2.0, h / 2.0),
    };
    let point = edit_tracker(s, clip, index, "Add Tracking Point", move |e| {
        let slot = (0..TRACKER_POINTS.len())
            .find(|i| !has_point(e, *i))
            .ok_or_else(|| bad("tracker.addPoint", "all 8 points are in use"))?;
        let (Some(point), Some(on)) = (TRACKER_POINTS.get(slot), TRACKER_ON.get(slot)) else {
            return Err(bad("tracker.addPoint", "no free point"));
        };
        set(e, point, ParamValue::Vec2(at));
        set(e, on, ParamValue::Bool(true));
        Ok(slot + 1)
    })?;
    Ok(json!({"clip": clip.0, "effect": index, "point": point, "at": [at.x, at.y]}))
}

fn remove_point(s: &mut Session, p: &Value) -> Result<Value> {
    let (clip, index) = need_target(s, p, "tracker.removePoint")?;
    let which = p.get("point").cloned();
    edit_tracker(s, clip, index, "Remove Tracking Point", move |e| {
        let on: Vec<usize> = (0..TRACKER_POINTS.len()).filter(|i| has_point(e, *i)).collect();
        let slots = match &which {
            Some(Value::String(w)) if w == "all" => on,
            Some(v) => {
                let slot = slot_of(v).filter(|i| on.contains(i)).ok_or_else(|| bad("tracker.removePoint", "no such point"))?;
                vec![slot]
            }
            None => on.last().copied().into_iter().collect(),
        };
        if slots.is_empty() {
            return Err(bad("tracker.removePoint", "there are no points"));
        }
        for slot in slots {
            if let (Some(point), Some(on)) = (TRACKER_POINTS.get(slot), TRACKER_ON.get(slot)) {
                set(e, point, ParamValue::Vec2(Vec2::new(0.0, 0.0)));
                set(e, on, ParamValue::Bool(false));
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn clear(s: &mut Session, p: &Value) -> Result<Value> {
    let (clip, index) = need_target(s, p, "tracker.clear")?;
    let it = item(s, clip).ok_or_else(|| bad("tracker.clear", "no such clip"))?;
    let at = media_time(s, p, &it);
    let only = match p.get("point") {
        Some(v) => Some(slot_of(v).ok_or_else(|| bad("tracker.clear", "`point` is 1..8"))?),
        None => None,
    };
    edit_tracker(s, clip, index, "Clear Tracking", move |e| {
        for (slot, id) in TRACKER_POINTS.iter().enumerate() {
            if only.is_none_or(|o| o == slot)
                && let Some(param) = e.params.get_mut(*id)
                && param.is_animated()
            {
                *param = Param::new(ParamValue::Vec2(param.vec2_at(at)));
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let (clip, index) = need_target(s, p, "tracker.points")?;
    let it = item(s, clip).ok_or_else(|| bad("tracker.points", "no such clip"))?;
    let at = media_time(s, p, &it);
    let e = it.effects.get(index).ok_or_else(|| bad("tracker.points", "no such effect"))?;
    let points: Vec<Value> = TRACKER_POINTS
        .iter()
        .enumerate()
        .filter(|(slot, _)| has_point(e, *slot))
        .filter_map(|(slot, id)| {
            let param = e.params.get(*id)?;
            let v = param.vec2_at(at);
            Some(json!({"point": slot + 1, "at": [v.x, v.y], "keyframes": param.keyframes.len()}))
        })
        .collect();
    let running = s.tracker_jobs.iter().find(|j| j.clip == clip && j.effect == index).map(|j| j.job);
    Ok(json!({"clip": clip.0, "effect": index, "points": points, "job": running}))
}

// ---------------------------------------------------------------- tracking

/// One tracked position: the slot, the media time of the slot's previous one (older keyframes in
/// between are dropped), its own media time and the position in clip pixels.
type Sample = (usize, Tick, Tick, Vec2);

/// A running tracking job.
pub struct PendingPoints {
    pub job: u64,
    pub clip: ClipId,
    /// Index of the Tracker among the clip's effects.
    pub effect: usize,
    /// Sequence the clip lives in.
    seq: filmcraft_project::ItemId,
    samples: Arc<Mutex<Vec<Sample>>>,
    /// What the user should hear about once the job ends (points it could not follow).
    notes: Arc<Mutex<Vec<String>>>,
    applied: usize,
    /// `Session::document_epoch` when the job started; a different value means the project was replaced.
    epoch: u64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn track(s: &mut Session, p: &Value) -> Result<Value> {
    let (clip, index) = need_target(s, p, "tracker.track")?;
    let it = item(s, clip).ok_or_else(|| bad("tracker.track", "no such clip"))?;
    let e = it.effects.get(index).ok_or_else(|| bad("tracker.track", "no such effect"))?;
    if s.tracker_jobs.iter().any(|j| j.clip == clip && j.effect == index) {
        return Err(bad("tracker.track", "these points are already being tracked"));
    }
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let asked: Option<Vec<usize>> = match p.get("points") {
        Some(v) => Some(v.as_array().and_then(|a| a.iter().map(slot_of).collect()).ok_or_else(|| bad("tracker.track", "`points` is a list of 1..8"))?),
        None => None,
    };
    let mt0 = media_time(s, p, &it);
    let points: Vec<(usize, Vec2)> = TRACKER_POINTS
        .iter()
        .enumerate()
        .filter(|(slot, _)| has_point(e, *slot) && asked.as_ref().is_none_or(|a| a.contains(slot)))
        .filter_map(|(slot, id)| Some((slot, e.params.get(*id)?.vec2_at(mt0))))
        .collect();
    if points.is_empty() {
        return Err(bad("tracker.track", "add a point first: click the picture in the Program monitor"));
    }
    let (backward, forward) = match str_p(p, "direction").unwrap_or("forward") {
        "forward" => (false, true),
        "backward" => (true, false),
        "both" => (true, true),
        d => return Err(bad("tracker.track", format!("direction `{d}`: forward, backward or both"))),
    };
    // tracking steps through the media's frames; forward on the timeline is back in the media of a reversed clip
    let fd = s.project.item_rate(it.item).frame_duration();
    let (a, b) = (it.effect_time_at(it.start), it.effect_time_at((it.end() - Tick(1)).max(it.start)));
    let (lo, hi) = (a.min(b), a.max(b));
    let ahead: i64 = if it.reverse { -1 } else { 1 };
    let limit = u64_p(p, "frames").map_or(i64::MAX, |n| i64::try_from(n).unwrap_or(i64::MAX));
    let passes: Vec<(i64, i64)> = [(backward, -ahead), (forward, ahead)]
        .into_iter()
        .filter(|(wanted, _)| *wanted)
        .map(|(_, sign)| {
            let room = if sign > 0 { (hi - mt0).0 } else { (mt0 - lo).0 } / fd.0.max(1);
            (sign, room.min(limit).max(0))
        })
        .filter(|(_, steps)| *steps > 0)
        .collect();
    let total: i64 = passes.iter().map(|(_, n)| n).sum();
    if total == 0 {
        return Err(bad("tracker.track", "there are no more frames of the clip in that direction"));
    }
    let src = s.source(it.item).ok_or_else(|| EngineError::Other("the clip has no media to track".into()))?;
    let size = clip_size(s, &it);
    let box_side = e.f64_at("feature_size", mt0);
    let reach = e.f64_at("search", mt0);

    let id = s.next_job_id();
    let label = format!("Track {} point(s)", points.len());
    let job = crate::Job::new(id, label, crate::JobKind::Other);
    job.progress.total.store(total as u64, std::sync::atomic::Ordering::Relaxed);
    let samples: Arc<Mutex<Vec<Sample>>> = Arc::default();
    let notes: Arc<Mutex<Vec<String>>> = Arc::default();
    let (prog, res, out, said) = (job.progress.clone(), job.result.clone(), samples.clone(), notes.clone());
    let run = move || {
        use std::sync::atomic::Ordering;
        let t0 = web_time::Instant::now();
        let decode = |t: Tick| src.video_frame(filmcraft_media::FrameRequest { time: t, scale: 1.0 }).ok();
        let mut failed: Option<String> = None;
        let mut done = 0u64;
        match decode(mt0) {
            None => failed = Some("can't decode the clip".into()),
            Some(first) => {
                // clip pixels ↔ frame pixels, the frame possibly smaller than the clip (a proxy)
                let k = f64::from(first.width.max(1)) / size.0;
                let to_frame = |c: Vec2| [c.x * k, c.y * k];
                let to_clip = |f: [f64; 2]| Vec2::new(f[0] / k, f[1] / k);
                'passes: for (sign, steps) in passes {
                    let mut running: Vec<(usize, Tick, PointTracker)> = Vec::new();
                    for (slot, at) in &points {
                        match PointTracker::new(&first, to_frame(*at), box_side * k / 2.0, reach * k) {
                            Some(t) => {
                                lock(&out).push((*slot, mt0, mt0, *at));
                                running.push((*slot, mt0, t));
                            }
                            None => {
                                let note = format!("Point {} sits on a plain area with nothing to follow", slot + 1);
                                let mut said = lock(&said);
                                if !said.contains(&note) {
                                    said.push(note);
                                }
                            }
                        }
                    }
                    for step in 1..=steps {
                        if running.is_empty() {
                            break;
                        }
                        if prog.cancel.load(Ordering::Relaxed) {
                            break 'passes;
                        }
                        let t = mt0 + Tick(fd.0.saturating_mul(sign).saturating_mul(step));
                        let Some(frame) = decode(t) else {
                            failed = Some(format!("can't decode a frame {step} frame(s) from the start"));
                            break;
                        };
                        let mut steps = step_all(running.iter_mut().map(|(_, _, tracker)| tracker).collect(), &frame).into_iter();
                        running.retain_mut(|(slot, last, _)| match steps.next() {
                            Some(Step::Found { pos, .. }) => {
                                lock(&out).push((*slot, *last, t, to_clip(pos)));
                                *last = t;
                                true
                            }
                            Some(Step::Lost) => {
                                lock(&said).push(format!(
                                    "Point {} was lost. Go to where it stops, drag it back onto the spot and track again",
                                    *slot + 1
                                ));
                                false
                            }
                            Some(Step::Hidden) | None => true,
                        });
                        done += 1;
                        prog.done.store(done, Ordering::Relaxed);
                        *lock(&prog.status) = format!("Frame {done} of {total}");
                    }
                }
                if lock(&out).is_empty() {
                    failed = lock(&said).first().cloned().or(failed);
                }
            }
        }
        let secs = t0.elapsed().as_secs_f64();
        *lock(&prog.status) = match &failed {
            Some(e) => format!("{e} ({done} frame(s) tracked)"),
            None => format!("Tracked {done} frame(s) in {secs:.1}s"),
        };
        let report = match failed {
            Some(e) => Err(e),
            // stopping keeps what was tracked
            None => Ok(filmcraft_export::Report { frames: done, seconds: secs, render_fps: done as f64 / secs.max(1e-6), ..Default::default() }),
        };
        prog.finished.store(true, Ordering::Relaxed);
        *lock(&res) = Some(report);
    };
    let run = crate::export_tools::guard_job(job.progress.clone(), job.result.clone(), run);
    s.jobs.push(job);
    s.tracker_jobs.push(PendingPoints { job: id, clip, effect: index, seq: seq_id, samples, notes, applied: 0, epoch: s.document_epoch });
    if bool_p(p, "wait").unwrap_or(false) || cfg!(target_arch = "wasm32") {
        run();
        poll(s);
    } else {
        std::thread::Builder::new().name("filmcraft-point-track".into()).spawn(run).map_err(|e| EngineError::Other(e.to_string()))?;
    }
    Ok(json!({"job": id, "frames": total}))
}

fn cancel(s: &Session, job: u64) {
    if let Some(j) = s.jobs.iter().find(|j| j.id == job) {
        j.progress.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

fn stop(s: &mut Session, _: &Value) -> Result<Value> {
    for pending in &s.tracker_jobs {
        cancel(s, pending.job);
    }
    Ok(Value::Null)
}

/// Cancel and drop every tracking job; called when the project is replaced.
pub(crate) fn discard_jobs(s: &mut Session) {
    for pending in std::mem::take(&mut s.tracker_jobs) {
        cancel(s, pending.job);
    }
}

/// Write newly tracked positions as keyframes (one merged undo step per job) and drop finished jobs.
pub(crate) fn poll(s: &mut Session) {
    use std::sync::atomic::Ordering;
    let mut i = 0;
    while let Some(pending) = s.tracker_jobs.get(i) {
        let (job, clip, index, seq_id, epoch, applied) = (pending.job, pending.clip, pending.effect, pending.seq, pending.epoch, pending.applied);
        if epoch != s.document_epoch {
            cancel(s, job);
            s.tracker_jobs.remove(i);
            continue;
        }
        // read before the samples: a job that finishes in between is picked up next time
        let finished = s.jobs.iter().find(|j| j.id == job).is_none_or(|j| j.progress.finished.load(Ordering::Relaxed));
        let new: Vec<Sample> = lock(&pending.samples).get(applied..).map(<[Sample]>::to_vec).unwrap_or_default();
        if !new.is_empty() {
            let count = new.len();
            let result = s.edit_merged("Track Points", &format!("tracker-{job}"), move |pr, _| {
                let q = pr.sequence_mut(seq_id).ok_or(EngineError::NoSequence)?;
                let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
                let e = it.effects.get_mut(index).filter(|e| e.effect == TRACKER).ok_or_else(|| bad("tracker", "the Tracker effect is gone"))?;
                for (slot, from, t, at) in new {
                    // a point removed while it was being tracked stays removed
                    if !has_point(e, slot) {
                        continue;
                    }
                    if let Some(param) = TRACKER_POINTS.get(slot).and_then(|id| e.params.get_mut(*id)) {
                        let (a, b) = (from.min(t), from.max(t));
                        param.keyframes.retain(|k| k.time <= a || k.time >= b);
                        param.put_keyframe(t, ParamValue::Vec2(at));
                    }
                }
                Ok(())
            });
            match result {
                Ok(()) => {
                    if let Some(p) = s.tracker_jobs.get_mut(i) {
                        p.applied += count;
                    }
                }
                Err(e) => {
                    s.error_toast("tracker.track", e.to_string());
                    cancel(s, job);
                    s.tracker_jobs.remove(i);
                    continue;
                }
            }
        }
        if finished && s.tracker_jobs.get(i).is_some_and(|p| lock(&p.samples).len() <= p.applied) {
            let done = s.tracker_jobs.remove(i);
            let notes = lock(&done.notes).join(". ");
            if !notes.is_empty() {
                s.error_toast("tracker.track", notes);
            }
            continue;
        }
        i += 1;
    }
}
