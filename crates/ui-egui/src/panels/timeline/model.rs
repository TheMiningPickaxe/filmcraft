//! The sequence the Timeline panel shows: [`SequenceModel`] implements the framework's
//! `TimelineModel` over the active sequence, the live gesture preview and the saved view values.

use std::cell::OnceCell;
use std::collections::HashMap;

use craft::timeline as ct;
use craft::timeline::ui::{TransitionEnds, TransitionInfo, TransitionKind};
use craft::timeline::{ClipEdit, ClipInfo, TimeFormat, TimeRange, TimeView, TrackInfo, TrackKind as CKind};
use filmcraft_engine::rolls::RollLimits;
use filmcraft_project::{ClipId, Label, Sequence, Track, TrackId, TrackItem, Transition, marked_end};
use filmcraft_time::{TICKS_PER_SECOND, Tick};

use super::headers::{Part, shows};
use super::lines::{LineData, clip_line, track_line};
use super::preview::shift_track;
use crate::FilmcraftApp;
use crate::panels::labels;
use crate::panels::voiceover::{self, TrackActionData};

use crate::panels::labels::marker_color;

/// The name the header of `track` shows: `V<n>` for a video track, `A<n>` for an audio track,
/// counted from 1; `None` for a track the sequence has not.
pub(crate) fn track_label(seq: &Sequence, track: TrackId) -> Option<String> {
    if let Some(i) = seq.video_tracks.iter().position(|t| t.id == track) {
        return Some(format!("V{}", i + 1));
    }
    seq.audio_tracks.iter().position(|t| t.id == track).map(|i| format!("A{}", i + 1))
}

/// How far a transition end or a cut is probed to find the range it may move in.
const FAR: Tick = Tick(TICKS_PER_SECOND * 360_000);

/// One row of the panes, in the order the model lists them.
struct Row {
    id: ct::TrackId,
    kind: CKind,
    name: String,
    detail: Option<String>,
    voiceover: Option<TrackActionData>,
}

/// What a pass builds once and the model lends: strings, actions and lines have to outlive the
/// `TrackInfo`/`ValueLineInfo` slices that borrow them.
pub(super) struct Storage {
    selection: Vec<ct::ClipId>,
    markers: Vec<ct::Marker>,
    rows: Vec<Row>,
    clip_lines: HashMap<u64, LineData>,
    track_lines: HashMap<u64, LineData>,
    edit_times: Vec<Tick>,
    /// The text a clip shows where it is not its name: the name hidden by Show Video/Audio Names, a retimed clip's speed.
    names: HashMap<u64, String>,
    targeted: Vec<TrackId>,
    video_dest: Option<TrackId>,
    audio_dest: Option<TrackId>,
}

/// Whether the Timeline shows any of the sequence's caption tracks.
pub(super) fn captions_shown(app: &FilmcraftApp) -> bool {
    let ui = &app.session.state.timeline_ui;
    let seq = app.session.active_sequence();
    !ui.captions_hidden && seq.is_some_and(|seq| seq.caption_tracks.iter().any(|t| !ui.hidden_caption_tracks.contains(&t.id.0)))
}

/// Whether a captions track is missing from the Timeline: one is hidden, or the sequence has none yet.
pub(super) fn captions_off(app: &FilmcraftApp) -> bool {
    let ui = &app.session.state.timeline_ui;
    let seq = app.session.active_sequence();
    seq.is_some_and(|seq| ui.captions_hidden || seq.caption_tracks.is_empty() || seq.caption_tracks.iter().any(|t| ui.hidden_caption_tracks.contains(&t.id.0)))
}

/// Brings all of the sequence's caption tracks back, adding one if it has none.
pub(super) fn show_captions(app: &mut FilmcraftApp) {
    let shown: Vec<u64> = app.session.active_sequence().map_or_else(Vec::new, |seq| seq.caption_tracks.iter().map(|t| t.id.0).collect());
    let ui = &mut app.session.state.timeline_ui;
    ui.captions_hidden = false;
    ui.hidden_caption_tracks.retain(|id| !shown.contains(id));
    let none = app.session.active_sequence().is_some_and(|seq| seq.caption_tracks.is_empty());
    if none && let Err(error) = app.session.execute("captions.newTrack", serde_json::json!({})) {
        app.ui.status = error.to_string();
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Storage {
    /// Shows marker `id` where it is being dragged to.
    pub(super) fn drag_marker(&mut self, id: u64, start: Tick, duration: Tick) {
        for marker in self.markers.iter_mut().filter(|marker| marker.id.0 == id) {
            (marker.start, marker.duration) = (start, duration);
        }
    }

    /// Gathers the per-pass data of `seq` from `app`.
    pub(super) fn new(app: &FilmcraftApp, seq: &Sequence) -> Self {
        let state = &app.session.state;
        let selection = state.selection.iter().chain(&state.caption_selection).map(|c| ct::ClipId(c.0)).collect();
        let prefs = &app.session.prefs.labels;
        let markers = seq
            .markers
            .iter()
            .map(|m| {
                let c = labels::rgba(prefs, m.color, m.custom_color);
                ct::Marker {
                    id: ct::MarkerId(m.id.0),
                    start: m.start,
                    duration: m.duration,
                    name: m.name.clone(),
                    comment: m.comment.clone(),
                    color: marker_color(m.color),
                    custom: Some([byte(c.r), byte(c.g), byte(c.b)]),
                }
            })
            .collect();
        let named = |tr: &Track, name: &str| (!tr.name.is_empty() && tr.name != name).then(|| tr.name.clone());
        let mut rows = Vec::new();
        let shown = |id: u64| !state.timeline_ui.captions_hidden && !state.timeline_ui.hidden_caption_tracks.contains(&id);
        for (i, tr) in seq.caption_tracks.iter().enumerate().filter(|(_, tr)| shown(tr.id.0)) {
            rows.push(Row {
                id: ct::TrackId(tr.id.0),
                kind: CKind::Caption,
                name: format!("C{}", i + 1),
                detail: Some(format!("{} · {}", tr.name, tr.format.label())),
                voiceover: None,
            });
        }
        for (i, tr) in seq.video_tracks.iter().enumerate().rev() {
            let name = format!("V{}", i + 1);
            rows.push(Row { id: ct::TrackId(tr.id.0), kind: CKind::Video, detail: named(tr, &name), name, voiceover: None });
        }
        for (i, tr) in seq.audio_tracks.iter().enumerate() {
            let name = format!("A{}", i + 1);
            rows.push(Row { id: ct::TrackId(tr.id.0), kind: CKind::Audio, detail: named(tr, &name), name, voiceover: voiceover::track_action(app, tr.id) });
        }
        let lanes = &app.ui.timeline.track_lanes;
        let track_lines: HashMap<u64, LineData> =
            lanes.keys().filter(|_| app.ui.timeline.display.audio_keyframes).filter_map(|k| track_line(app, TrackId(*k)).map(|l| (*k, l))).collect();
        let mut clip_lines = HashMap::new();
        let keyframed = app.ui.timeline.display.audio_keyframes;
        for tr in seq.audio_tracks.iter().filter(|t| keyframed && !track_lines.contains_key(&t.id.0)) {
            for it in &tr.items {
                if let Some(line) = clip_line(app, it.id) {
                    clip_lines.insert(it.id.0, line);
                }
            }
        }
        let tg = app.session.targeting();
        let mut edit_times = Vec::new();
        for tr in seq.all_tracks().filter(|t| tg.targeted.is_empty() || tg.targeted.contains(&t.id)) {
            for it in &tr.items {
                edit_times.extend([it.start, it.end()]);
            }
        }
        edit_times.sort();
        edit_times.dedup();
        Storage {
            selection,
            markers,
            rows,
            clip_lines,
            track_lines,
            edit_times,
            names: clip_names(app, seq),
            targeted: tg.targeted.clone(),
            video_dest: tg.video_dest,
            audio_dest: tg.audio_dest,
        }
    }
}

/// An audio track lower than this is a small one.
const SMALL_TRACK_H: f32 = 40.0;

/// The text of the clips whose label is not their name: a multi-camera clip leads with its angle (`[MC2]`) and names
/// that angle's camera, and a hidden name keeps the angle and the speed of a retimed clip, which nothing else on the
/// clip shows.
fn clip_names(app: &FilmcraftApp, seq: &Sequence) -> HashMap<u64, String> {
    let view = &app.ui.timeline;
    let mut out = HashMap::new();
    for tr in seq.video_tracks.iter().chain(&seq.audio_tracks) {
        let video = seq.video_tracks.iter().any(|v| v.id == tr.id);
        // without the header on small tracks, a short audio track's clips carry no name
        let scale = app.session.state.timeline_ui.track_scales.get(&tr.id.0).copied().unwrap_or(1.0);
        let short = !video && !view.display.small_track_headers && view.audio_track_h * scale < SMALL_TRACK_H;
        let names = if video { view.show_video_names } else { view.show_audio_names && !short };
        for it in &tr.items {
            let source = view.display.source_names.then(|| app.session.project.item(it.item)).flatten();
            let mut label = if names { source.map_or(&it.name, |item| &item.name).clone() } else { String::new() };
            if let Some(m) = it.multicam.filter(|m| m.enabled) {
                let camera = app.session.project.sequence(it.item).and_then(|nested| nested.cameras().cameras.get(m.angle as usize).map(|c| c.name.clone()));
                label = if names { format!("[MC{}] {}", m.angle + 1, camera.unwrap_or(label)) } else { format!("[MC{}]", m.angle + 1) };
            }
            if (it.speed - 1.0).abs() > 1e-6 || it.reverse {
                let speed = format!("[{}%]", ((if it.reverse { -1.0 } else { 1.0 }) * it.speed * 100.0).round());
                label = if label.is_empty() { speed } else { format!("{label} {speed}") };
            }
            if label != it.name {
                out.insert(it.id.0, label);
            }
        }
    }
    out
}

/// The stand-in row under the last audio track: the free third the audio pane scrolls into. No track has this id.
pub(super) const FREE_ROW: u64 = u64::MAX - 0x51;

/// The active sequence as the Timeline panel's model.
pub(super) struct SequenceModel<'a> {
    app: &'a FilmcraftApp,
    seq: &'a Sequence,
    storage: &'a Storage,
    view: TimeView,
    v_scroll: f32,
    a_scroll: f32,
    /// Time the view may reach past the sequence's end on top of the widget's own room.
    pub(super) extra: Tick,
    /// The work area the widget is told of: none while the Timeline draws the bar itself.
    pub(super) work_area: Option<TimeRange>,
    actions: Vec<Vec<ct::TrackAction<'a>>>,
    /// How far the cuts under transitions may roll, read from the sequence once a pass.
    roll_limits: OnceCell<RollLimits<'a>>,
}

impl<'a> SequenceModel<'a> {
    /// The model of `seq` over `storage`, with its own copies of the view and the pane scrolls:
    /// the host writes them back after the panel ran ([`SequenceModel::finish`]).
    pub(super) fn new(app: &'a FilmcraftApp, seq: &'a Sequence, storage: &'a Storage) -> Self {
        let tv = &app.ui.timeline;
        let actions = storage
            .rows
            .iter()
            .map(|row| {
                let mut v = Vec::new();
                if row.kind == CKind::Audio && shows(app, Part::Voiceover) {
                    v.extend(row.voiceover.as_ref().map(|d| d.action()));
                }
                v
            })
            .collect();
        SequenceModel {
            app,
            seq,
            storage,
            view: tv.time,
            v_scroll: tv.v_scroll,
            a_scroll: tv.a_scroll,
            extra: Tick::ZERO,
            work_area: None,
            actions,
            roll_limits: OnceCell::new(),
        }
    }

    /// The view and the video and audio pane scrolls the panel left.
    pub(super) fn finish(self) -> (TimeView, f32, f32) {
        (self.view, self.v_scroll, self.a_scroll)
    }

    /// Where `it` is shown: its place under the running gesture, else its own.
    fn shown(&self, it: &'a TrackItem) -> (&TrackItem, Tick, Tick, Option<TrackId>) {
        let preview = &self.app.tl.preview;
        let (start, dur, track) = preview.span(it.id).unwrap_or((it.start, it.duration, None));
        (preview.item(it.id).unwrap_or(it), start, dur, track)
    }

    /// The whole media under `it`, on the timeline, when it is shown at `start`.
    fn media_span(&self, it: &TrackItem, start: Tick) -> Option<TimeRange> {
        media_span(it, self.app.session.project.item(it.item)?.duration(), start)
    }

    /// The label colour of clip `it`: its own, or its project item's while clips are shown as their source.
    fn label_of(&self, it: &TrackItem) -> Label {
        let source = self.app.ui.timeline.display.source_names.then(|| self.app.session.project.item(it.item)).flatten();
        source.map_or(it.label, |item| item.label)
    }

    /// `it` as `track` shows it; `copy`: the ghost of the copy a copying drag makes of it, where the copy lands. While
    /// a drag copies, the clip itself stays at home.
    fn clip_info(&self, it: &'a TrackItem, track: ct::TrackId, visible: TimeRange, copy: bool) -> Option<ClipInfo<'_>> {
        let (shown, start, dur, _) = if copy || !self.app.tl.preview.copying() { self.shown(it) } else { (it, it.start, it.duration, None) };
        let range = TimeRange::new(start, dur);
        if !range.overlaps(&visible) {
            return None;
        }
        Some(ClipInfo {
            id: ct::ClipId(it.id.0),
            track,
            range,
            name: self.storage.names.get(&it.id.0).map_or(shown.name.as_str(), String::as_str),
            label: Some(marker_color(self.label_of(shown))),
            enabled: shown.enabled,
            source: self.media_span(shown, start),
            copy,
        })
    }

    fn transition_info(&self, tr: &Track, trn: &Transition, span: TimeRange) -> TransitionInfo {
        let end_of = |id: Option<ClipId>| id.and_then(|c| tr.item(c));
        let cut = end_of(trn.from).map(|c| c.end()).or_else(|| end_of(trn.to).map(|c| c.start)).unwrap_or(span.start);
        let frame = self.seq.settings.frame_rate.frame_duration();
        let drag = |edge| filmcraft_edit::transitions::drag_span(tr, trn, Some(edge), if matches!(edge, filmcraft_edit::Edge::In) { -FAR } else { FAR }, frame);
        let reach = match (drag(filmcraft_edit::Edge::In), drag(filmcraft_edit::Edge::Out)) {
            (Some((lo, _)), Some((hi, d))) => TimeRange::from_bounds(lo, hi + d),
            _ => span,
        };
        let roll = match (trn.from, trn.to) {
            (Some(a), Some(b)) => {
                let limits = self.roll_limits.get_or_init(|| RollLimits::new(self.seq, self.app.session.state.linked_selection));
                let probe = |d: Tick| limits.delta(&self.app.session, a, b, d).unwrap_or(Tick::ZERO);
                TimeRange::from_bounds(cut + probe(-FAR), cut + probe(FAR))
            }
            _ => reach,
        };
        let kind = if tr.kind == filmcraft_project::TrackKind::Video { TransitionKind::Video } else { TransitionKind::Audio };
        let ends = match (trn.from, trn.to) {
            (None, Some(_)) => TransitionEnds::NoOutgoing,
            (Some(_), None) => TransitionEnds::NoIncoming,
            _ => TransitionEnds::Both,
        };
        TransitionInfo::new(trn.id.0, span, cut)
            .selected(self.app.session.state.transition_selection.contains(&trn.id))
            // The effect's display name, as the Effects panel lists it; an unknown effect shows its id.
            .name(trn.effect.def().map_or_else(|| trn.effect.effect.clone(), |def| crate::i18n::t(def.name).to_owned()))
            .kind(kind)
            .reach(reach)
            .roll(roll)
            .ends(ends)
    }
}

impl ct::TimelineModel for SequenceModel<'_> {
    fn duration(&self) -> Tick {
        self.seq.duration() + self.extra
    }

    fn format(&self) -> TimeFormat {
        self.app.time_format(self.seq)
    }

    fn playhead(&self) -> Tick {
        self.app.shown_playhead()
    }

    fn playhead_scope(&self) -> u64 {
        self.app.session.state.active_sequence.map_or(0, |id| id.0)
    }

    fn view(&mut self) -> &mut TimeView {
        &mut self.view
    }

    fn tracks(&self) -> Vec<TrackInfo<'_>> {
        let (tv, rows) = (&self.app.ui.timeline, &self.storage.rows);
        let mut out = Vec::with_capacity(rows.len());
        // the buttons taken off the headers in the Customize window are not told to the widget
        let kept = |part: Part| shows(self.app, part);
        for (row, actions) in rows.iter().zip(&self.actions) {
            let pid = TrackId(row.id.0);
            let detail = row.detail.as_deref().filter(|_| kept(Part::Name));
            let info = match row.kind {
                CKind::Caption => {
                    let Some(tr) = self.seq.caption_tracks.iter().find(|t| t.id == pid) else { continue };
                    TrackInfo {
                        id: row.id,
                        kind: row.kind,
                        name: &row.name,
                        height: None,
                        depth: 0,
                        label: None,
                        locked: kept(Part::Lock).then_some(tr.locked),
                        targeted: None,
                        sync_lock: None,
                        enabled: kept(Part::Output).then_some(tr.enabled),
                        muted: None,
                        solo: None,
                        source_patch: None,
                        actions,
                        detail,
                    }
                }
                kind => {
                    let Some(tr) = self.seq.track(pid) else { continue };
                    let video = kind == CKind::Video;
                    let dest = if video { self.storage.video_dest } else { self.storage.audio_dest };
                    TrackInfo {
                        id: row.id,
                        kind,
                        name: &row.name,
                        height: Some(self.app.track_height(if video { tv.video_track_h } else { tv.audio_track_h }, pid)),
                        depth: 0,
                        // the widget washes a labelled track's lane: a track coloured from its strip asks for the wash
                        // too, which is then repainted in that colour
                        label: tr
                            .label
                            .or_else(|| self.app.session.state.timeline_ui.strip_colors.contains_key(&pid.0).then_some(Label::ALL[0]))
                            .map(marker_color),
                        locked: kept(Part::Lock).then_some(tr.locked),
                        targeted: kept(Part::Target).then(|| self.storage.targeted.contains(&pid)),
                        sync_lock: kept(Part::SyncLock).then_some(tr.sync_lock),
                        enabled: (video && kept(Part::Output)).then_some(tr.enabled),
                        muted: (!video && kept(Part::Mute)).then_some(tr.muted),
                        solo: (!video && kept(Part::Solo)).then_some(tr.solo),
                        // Every track has its patch slot: an unpatched one stays a target a click patches.
                        source_patch: kept(Part::SourcePatch).then(|| ct::SourcePatch::new(&row.name, dest == Some(pid))),
                        actions,
                        detail,
                    }
                }
            };
            out.push(info);
        }
        // The widget scrolls the audio pane no further than its last track: a stand-in row the height of the free
        // third gives the pane the room the track slider counts past it. It is taken out of the rows again after.
        let free = tv.audio_track_h / 3.0;
        let tracks: f32 = self.seq.audio_tracks.iter().map(|track| self.app.track_height(tv.audio_track_h, track.id)).sum();
        if tracks > 0.0 && self.app.tl.audio_room > 0.0 && tracks + free > self.app.tl.audio_room + 0.5 {
            out.push(TrackInfo {
                id: ct::TrackId(FREE_ROW),
                kind: CKind::Audio,
                name: "",
                height: Some(free),
                depth: 0,
                label: None,
                locked: None,
                targeted: None,
                sync_lock: None,
                enabled: None,
                muted: None,
                solo: None,
                source_patch: None,
                actions: &[],
                detail: None,
            });
        }
        out
    }

    fn clips(&self, track: ct::TrackId, visible: TimeRange) -> Vec<ClipInfo<'_>> {
        let pid = TrackId(track.0);
        let mut out = Vec::new();
        if let Some(tr) = self.seq.track(pid) {
            let preview = &self.app.tl.preview;
            let copying = preview.copying();
            for it in &tr.items {
                if !copying && self.shown(it).3.is_some_and(|m| m != pid) {
                    continue;
                }
                out.extend(self.clip_info(it, track, visible, false));
            }
            if copying {
                // A copy keeps its clips at home and lists the ghost of each copy on the track it lands on.
                for other in self.seq.all_tracks() {
                    for it in other.items.iter().filter(|it| preview.span(it.id).is_some()) {
                        if self.shown(it).3.unwrap_or(other.id) == pid {
                            out.extend(self.clip_info(it, track, visible, true));
                        }
                    }
                }
            } else if preview.is_running() {
                for other in self.seq.all_tracks().filter(|t| t.id != pid) {
                    for it in &other.items {
                        if self.shown(it).3 == Some(pid) {
                            out.extend(self.clip_info(it, track, visible, false));
                        }
                    }
                }
                // The clips the gesture carries paint last, over the clips they pass.
                out.sort_by_key(|info| preview.span(ClipId(info.id.0)).is_some());
            }
        } else if let Some(tr) = self.seq.caption_tracks.iter().find(|t| t.id == pid) {
            for c in &tr.captions {
                let range = TimeRange::new(c.start, c.duration);
                if range.overlaps(&visible) {
                    out.push(ClipInfo {
                        id: ct::ClipId(c.id.0),
                        track,
                        range,
                        name: c.text.lines().next().unwrap_or_default(),
                        label: None,
                        // A caption stays enabled when its track's output is off: production kept the caption's fill
                        // and its editing and dimmed only its text, which the lane does from the track's output.
                        enabled: true,
                        source: None,
                        ..Default::default()
                    });
                }
            }
        }
        out
    }

    fn selection(&self) -> &[ct::ClipId] {
        &self.storage.selection
    }

    fn markers(&self) -> &[ct::Marker] {
        &self.storage.markers
    }

    fn edit_points(&self) -> Vec<Tick> {
        self.storage.edit_times.clone()
    }

    fn in_out(&self) -> (Option<Tick>, Option<Tick>) {
        (self.seq.mark_in, marked_end(self.seq.mark_out, self.seq.settings.frame_rate))
    }

    fn work_area(&self) -> Option<TimeRange> {
        self.work_area
    }

    fn pane_scroll(&mut self, pane: ct::TrackPane) -> Option<&mut f32> {
        match pane {
            ct::TrackPane::Video => Some(&mut self.v_scroll),
            ct::TrackPane::Audio => Some(&mut self.a_scroll),
            _ => None,
        }
    }

    fn master_volume(&self) -> Option<ct::MasterVolume> {
        use filmcraft_project::mixer::{FADER_MAX_DB, FADER_MIN_DB, LANE_VOLUME, MASTER_STRIP};
        if !self.app.session.state.timeline_ui.mix_track_shown {
            return None;
        }
        let now = self.app.session.playhead();
        let db = self
            .app
            .session
            .previews
            .live
            .get(MASTER_STRIP, LANE_VOLUME)
            .map(|o| o.value)
            .unwrap_or_else(|| self.seq.master_strip().lane_value(LANE_VOLUME, now));
        Some(ct::MasterVolume::new(db.max(FADER_MIN_DB) as f32, FADER_MIN_DB as f32..=FADER_MAX_DB as f32, 0.1))
    }

    fn edit_point_selection(&self) -> Vec<ct::EditPointInfo> {
        use filmcraft_engine::trim::TrimKind as Engine;
        self.app
            .session
            .state
            .edit_points
            .iter()
            .map(|ep| {
                let kind = match ep.kind {
                    Engine::Trim => ct::TrimKind::Trim,
                    Engine::Ripple => ct::TrimKind::Ripple,
                    Engine::Roll => ct::TrimKind::Roll,
                };
                let edge = if ep.out { ct::ClipEdge::Out } else { ct::ClipEdge::In };
                ct::EditPointInfo::new(ct::ClipId(ep.clip.0), edge, kind)
            })
            .collect()
    }

    fn selected_gap(&self) -> Option<(ct::TrackId, TimeRange)> {
        self.app.session.state.gap_selection.map(|g| (ct::TrackId(g.track.0), g.range))
    }

    fn clip_line(&self, clip: ct::ClipId) -> Option<ct::ValueLineInfo<'_>> {
        self.storage.clip_lines.get(&clip.0).map(LineData::info)
    }

    fn track_line(&self, track: ct::TrackId) -> Option<ct::ValueLineInfo<'_>> {
        self.storage.track_lines.get(&track.0).map(LineData::info)
    }

    fn transitions(&self, track: ct::TrackId, visible: TimeRange) -> Vec<TransitionInfo> {
        let pid = TrackId(track.0);
        let preview = &self.app.tl.preview;
        let (running, copying) = (preview.is_running(), preview.copying());
        let mut out = Vec::new();
        for tr in self.seq.all_tracks().filter(|t| t.id == pid || running) {
            for trn in &tr.transitions {
                // a plain move draws a carried transition where the drop leaves it; a copy keeps it at home and
                // adds the ghost of its copy where the copy lands
                let carried = preview.transition(trn.id).map(|(s, e, d)| (TimeRange::from_bounds(s, e), d));
                let (span, dest) = carried.filter(|_| !copying).unwrap_or((trn.range(), tr.id));
                if dest == pid && span.overlaps(&visible) {
                    out.push(self.transition_info(tr, trn, span));
                }
                if copying
                    && let Some((span, dest)) = carried
                    && dest == pid
                    && span.overlaps(&visible)
                {
                    out.push(self.transition_info(tr, trn, span).copy(true));
                }
            }
        }
        out
    }

    /// Show Through Edits: the clips that continue their left neighbour, which the lane marks at their start.
    fn through_edits(&self, track: ct::TrackId, visible: TimeRange) -> Vec<ct::ClipId> {
        if !self.app.session.state.show_through_edits {
            return Vec::new();
        }
        let Some(tr) = self.seq.track(TrackId(track.0)) else { return Vec::new() };
        filmcraft_edit::through::track_through_edits(tr)
            .into_iter()
            .filter(|te| te.time >= visible.start && te.time <= visible.end())
            .map(|te| ct::ClipId(te.right.0))
            .collect()
    }

    fn allows(&self, edit: &ClipEdit) -> bool {
        let locked = |t: TrackId| self.seq.track(t).is_some_and(|t| t.locked);
        let home_locked = |c: ClipId| self.seq.find_item(c).is_some_and(|(t, _)| locked(t));
        match edit {
            ClipEdit::Move { clips, track_delta, .. } => {
                let ids: Vec<ClipId> = clips.iter().map(|c| ClipId(c.0)).collect();
                let all = filmcraft_engine::commands::with_links(&self.app.session, &ids);
                let dest_locked = |c: &ClipId| self.seq.find_item(*c).and_then(|(t, _)| shift_track(self.seq, t, *track_delta)).is_some_and(locked);
                !all.iter().any(|c| home_locked(*c)) && !ids.iter().any(dest_locked)
            }
            ClipEdit::Trim { clip, linked, .. } => {
                let ids = if *linked { filmcraft_engine::commands::with_links(&self.app.session, &[ClipId(clip.0)]) } else { vec![ClipId(clip.0)] };
                !ids.iter().any(|c| home_locked(*c))
            }
            _ => true,
        }
    }
}

/// The whole media (`media` long) under `it`, on the timeline, when it is shown at `start`. The media before the clip's
/// first frame is its head: the media before `source_in`, or for a reversed clip, which plays from its source out
/// down to its source in, the media after `source_out`.
fn media_span(it: &TrackItem, media: Tick, start: Tick) -> Option<TimeRange> {
    let speed = it.speed.abs();
    if !(speed.is_finite() && speed > 0.0) {
        return None;
    }
    let scale = |t: Tick| Tick((t.0 as f64 / speed) as i64);
    let head = if it.reverse { Tick(media.0.saturating_sub(it.source_out().0)) } else { it.source_in };
    Some(TimeRange::new(Tick(start.0.saturating_sub(scale(head).0)), scale(media)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_project::{ItemId, Label};

    fn clip(speed: f64, reverse: bool) -> TrackItem {
        TrackItem {
            custom_label_color: None,
            id: ClipId(1),
            item: ItemId(1),
            name: String::new(),
            label: Label::Iris,
            start: Tick(10_000),
            duration: Tick(4_000),
            source_in: Tick(1_000),
            speed,
            reverse,
            enabled: true,
            link: None,
            group: None,
            effects: Vec::new(),
            markers: Vec::new(),
            gain_db: 0.0,
            frame_hold: None,
            scale_to_frame: false,
            essential: None,
            multicam: None,
            time_interpolation: Default::default(),
            maintain_pitch: false,
            hold_filters: false,
            field_options: None,
            source_channels: Vec::new(),
            audio_stream: 0,
            graphic: None,
        }
    }

    /// #5686: the Timeline says how far the cut under each transition in view may roll, on every pass. A pass reads the
    /// sequence's cuts once for all of them. Reading them (or copying the sequence) for each transition made a sequence
    /// with 154 transitions run at 6 fps.
    #[test]
    fn a_pass_reads_the_cuts_once_for_all_its_transitions() {
        use ct::TimelineModel as _;
        use serde_json::json;
        let mut s = filmcraft_engine::Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        s.execute("file.newSequence", json!({"name": "Transitions", "video": 1, "audio": 1})).unwrap();
        let rate = s.sequence_rate();
        let item = s.project.items.values().find(|i| i.has_video() && i.has_audio() && i.as_media().is_some()).map(|i| i.id).unwrap();
        for n in 0..5 {
            s.execute("timeline.place", json!({"item": item.0, "frame": 48 * n, "sourceIn": rate.tick_of(24).0, "duration": rate.tick_of(48).0})).unwrap();
        }
        let seq = s.active_sequence().unwrap();
        let second_on = |track: &Track| track.items[1..].iter().map(|it| it.id.0).collect::<Vec<_>>();
        let (pictures, sounds) = (second_on(&seq.video_tracks[0]), second_on(&seq.audio_tracks[0]));
        for (clips, effect) in [(pictures, "cross_dissolve"), (sounds, "constant_power")] {
            for clip in clips {
                s.execute("effects.apply", json!({"effect": effect, "clip": clip, "edge": "in"})).unwrap();
            }
        }
        let app = FilmcraftApp::new(s, &egui::Context::default());
        let seq = app.session.active_sequence().unwrap();
        let storage = Storage::new(&app, seq);
        let all = TimeRange::new(Tick::ZERO, seq.duration());

        // what one pass of the Timeline does: a model, asked for the transitions of each track
        let before = RollLimits::reads();
        let model = SequenceModel::new(&app, seq, &storage);
        let shown: Vec<_> = model.tracks().iter().flat_map(|track| model.transitions(track.id, all)).collect();
        assert_eq!(RollLimits::reads() - before, 1, "one read for the {} transitions of the pass", shown.len());

        for kind in [TransitionKind::Video, TransitionKind::Audio] {
            let of_kind: Vec<_> = shown.iter().filter(|t| t.kind == kind).collect();
            assert_eq!(of_kind.len(), 4, "a transition on every cut: {of_kind:?}");
            assert!(of_kind.iter().all(|t| t.roll.start < t.cut && t.cut < t.roll.end()), "every cut has room to roll: {of_kind:?}");
        }
    }

    /// The media span's head is the media the clip's first frame is preceded by: before `source_in` forward, after
    /// `source_out` reversed (a reversed clip plays its source out first).
    #[test]
    fn media_span_head_follows_the_play_direction() {
        let media = Tick(20_000);
        // Forward at 100 %: 1 000 of media before the clip (source 1 000..5 000).
        let forward = media_span(&clip(1.0, false), media, Tick(10_000)).unwrap();
        assert_eq!((forward.start, forward.duration), (Tick(9_000), Tick(20_000)));
        // Reversed: the clip starts on source out (5 000), so the 15 000 after it come first.
        let reversed = media_span(&clip(1.0, true), media, Tick(10_000)).unwrap();
        assert_eq!((reversed.start, reversed.duration), (Tick(-5_000), Tick(20_000)));
        // At 200 % the clip uses 8 000 of media (source 1 000..9 000) and the media is half as long on the timeline.
        let fast = media_span(&clip(2.0, true), media, Tick(10_000)).unwrap();
        assert_eq!((fast.start, fast.duration), (Tick(4_500), Tick(10_000)));
        // Either way the clip lies inside its media.
        for span in [forward, reversed, fast] {
            assert!(span.start <= Tick(10_000) && span.start + span.duration >= Tick(14_000));
        }
        assert!(media_span(&clip(f64::NAN, true), media, Tick(10_000)).is_none());
    }
}
