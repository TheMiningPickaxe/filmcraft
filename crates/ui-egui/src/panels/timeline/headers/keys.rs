//! The keyframe buttons of a track header: to the previous keyframe on the track, add or remove one at the playhead, and
//! to the next.

use craft::timeline::TrackKind;
use filmcraft_project::{Sequence, Track, TrackId, TrackItem};
use filmcraft_time::Tick;
use serde_json::json;

use crate::FilmcraftApp;

/// What the middle button adds or removes a keyframe on.
#[derive(Clone, Debug)]
pub(super) enum KeyTarget {
    /// The clip under the playhead: a video clip's Opacity, an audio clip's Volume.
    Clip { clip: u64, effect: &'static str, param: &'static str },
    /// The automation lane the track shows over its clips, with the value a new keyframe takes.
    Lane { track: u64, lane: String, value: f64 },
}

/// The keyframe buttons of one track.
#[derive(Clone, Debug, Default)]
pub(super) struct Keys {
    pub previous: Option<Tick>,
    pub next: Option<Tick>,
    /// A keyframe the middle button would remove stands at the playhead.
    pub here: bool,
    /// What the middle button works on; none without a clip under the playhead, or on a locked track.
    pub target: Option<KeyTarget>,
}

/// The sequence times of the keyframes of `clip` that play inside it.
fn clip_times(clip: &TrackItem) -> impl Iterator<Item = Tick> + '_ {
    let end = Tick(clip.start.0.saturating_add(clip.duration.0.max(0)));
    let keys = clip.effects.iter().flat_map(|effect| effect.params.values()).flat_map(|param| param.keyframes.iter());
    keys.map(|key| crate::panels::timeline_volume::timeline_time(clip, key.time)).filter(move |at| clip.start <= *at && *at <= end)
}

/// The Opacity or Volume of the clip under `playhead`, and whether a keyframe of it stands there.
fn clip_target(track: &Track, kind: TrackKind, playhead: Tick) -> Option<(KeyTarget, bool)> {
    let (effect, param) = if kind == TrackKind::Audio { ("volume", "level") } else { ("opacity", "opacity") };
    let clip = track.items.iter().find(|clip| clip.start <= playhead && playhead.0 < clip.start.0.saturating_add(clip.duration.0))?;
    let at = clip.effect_time_at(playhead);
    let here = clip.effect(effect)?.param(param)?.keyframes.iter().any(|key| key.time == at);
    Some((KeyTarget::Clip { clip: clip.id.0, effect, param }, here))
}

/// The keyframe buttons of track `id` of `seq`.
pub(super) fn keys(app: &FilmcraftApp, seq: &Sequence, id: TrackId, kind: TrackKind) -> Keys {
    let Some(track) = seq.track(id) else { return Keys::default() };
    let playhead = app.session.playhead();
    let lane = (kind == TrackKind::Audio).then(|| app.ui.timeline.track_lanes.get(&id.0)).flatten();
    let lane_times = lane.map(|lane| track.lane_keyframes(lane)).unwrap_or_default().iter().map(|key| key.time);
    let times: Vec<Tick> = track.items.iter().flat_map(clip_times).chain(lane_times).collect();
    let previous = times.iter().copied().filter(|at| *at < playhead).max();
    let next = times.iter().copied().filter(|at| *at > playhead).min();
    let target = match lane {
        Some(lane) => {
            let here = track.lane_keyframes(lane).iter().any(|key| key.time == playhead);
            let value = track.lane_value(lane, playhead);
            Some((KeyTarget::Lane { track: id.0, lane: lane.clone(), value }, here))
        }
        None => clip_target(track, kind, playhead),
    };
    let here = target.as_ref().is_some_and(|(_, here)| *here);
    Keys { previous, next, here, target: target.map(|(target, _)| target).filter(|_| !track.locked) }
}

/// Moves the playhead to a keyframe.
pub(super) fn jump(app: &mut FilmcraftApp, to: Tick) {
    app.stop_for_scrub();
    app.session.set_playhead(to.max(Tick::ZERO));
}

/// Adds a keyframe at the playhead, or removes the one there.
pub(super) fn toggle(app: &mut FilmcraftApp, target: &KeyTarget, here: bool) {
    let now = app.session.playhead().0;
    let (command, params) = match target {
        // the command itself removes a keyframe that stands at the playhead
        KeyTarget::Clip { clip, effect, param } => ("effects.addKeyframe", json!({"clip": clip, "effect": effect, "param": param})),
        KeyTarget::Lane { track, lane, .. } if here => ("mixer.deleteKeyframe", json!({"strip": track, "lane": lane, "time": now})),
        KeyTarget::Lane { track, lane, value } => ("mixer.setKeyframe", json!({"strip": track, "lane": lane, "time": now, "value": value})),
    };
    super::super::edits::exec(app, command, params);
}
