//! What the Timeline draws on its clips (the wrench menu's switches), kept for each sequence, and copying it from one
//! sequence to others (the tab menu's Sync Visual Settings With).
//!
//! The switches themselves are the app's and the Timeline draws from them; here they follow the shown sequence. A
//! sequence nothing is kept for shows what was shown last, until a switch changes: then every other sequence keeps
//! what it showed until then.

use craft::timeline::ui::ThumbnailMode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::FilmcraftApp;
use crate::state::ClipDisplay;

/// The switches, as one sequence keeps them.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    thumbnails: bool,
    thumbnail_mode: ThumbnailMode,
    waveforms: bool,
    rectified_waveforms: bool,
    #[serde(default = "on")]
    logarithmic_waveforms: bool,
    video_names: bool,
    audio_names: bool,
    through_edits: bool,
    duplicate_frame_markers: bool,
    clips: ClipDisplay,
}

/// What a setting kept before it was listed reads as.
fn on() -> bool {
    true
}

impl Shown {
    fn read(app: &FilmcraftApp) -> Self {
        let view = &app.ui.timeline;
        Shown {
            thumbnails: view.show_thumbnails,
            thumbnail_mode: view.thumbnail_mode,
            waveforms: view.show_waveforms,
            rectified_waveforms: view.rectified_waveforms,
            logarithmic_waveforms: app.ui.extras.dynamic_waveforms,
            video_names: view.show_video_names,
            audio_names: view.show_audio_names,
            through_edits: app.session.state.show_through_edits,
            duplicate_frame_markers: app.session.state.show_duplicate_frame_markers,
            clips: view.display,
        }
    }

    fn apply(&self, app: &mut FilmcraftApp) {
        let view = &mut app.ui.timeline;
        view.show_thumbnails = self.thumbnails;
        view.thumbnail_mode = self.thumbnail_mode;
        view.show_waveforms = self.waveforms;
        view.rectified_waveforms = self.rectified_waveforms;
        app.ui.extras.dynamic_waveforms = self.logarithmic_waveforms;
        view.show_video_names = self.video_names;
        view.show_audio_names = self.audio_names;
        view.display = self.clips;
        app.session.state.show_through_edits = self.through_edits;
        app.session.state.show_duplicate_frame_markers = self.duplicate_frame_markers;
    }
}

/// What the switches were last seen to be, and for which sequence of which document.
pub struct Seen {
    epoch: u64,
    sequence: u64,
    shown: Shown,
}

fn kept(app: &FilmcraftApp, sequence: u64) -> Option<Shown> {
    app.session.state.timeline_ui.sequence_displays.get(&sequence).and_then(|value| serde_json::from_value(value.clone()).ok())
}

fn keep(app: &mut FilmcraftApp, sequence: u64, shown: &Shown) {
    let value: Value = serde_json::to_value(shown).unwrap_or_default();
    app.session.state.timeline_ui.sequence_displays.insert(sequence, value);
}

/// Gives every sequence but `except` that keeps nothing of its own what was shown, `shown`.
fn keep_others(app: &mut FilmcraftApp, except: Option<u64>, shown: &Shown) {
    let kept = &app.session.state.timeline_ui.sequence_displays;
    let others: Vec<u64> = app.session.project.sequences().map(|item| item.id.0).filter(|id| Some(*id) != except && !kept.contains_key(id)).collect();
    for id in others {
        keep(app, id, shown);
    }
}

/// Before and after each pass: the switches follow the shown sequence, and a change of one is kept for it.
pub(crate) fn follow(app: &mut FilmcraftApp) {
    let epoch = app.session.document_epoch;
    let Some(active) = app.session.state.active_sequence.map(|item| item.0) else {
        app.tl.display_seen = None;
        return;
    };
    match app.tl.display_seen.take() {
        Some(seen) if seen.epoch == epoch && seen.sequence == active => {
            let now = Shown::read(app);
            if seen.shown != now {
                keep_others(app, Some(active), &seen.shown);
                keep(app, active, &now);
                app.session.project_view_changed();
            }
        }
        _ => {
            if let Some(kept) = kept(app, active) {
                kept.apply(app);
            }
        }
    }
    app.tl.display_seen = Some(Seen { epoch, sequence: active, shown: Shown::read(app) });
}

/// Gives the `targets` the switches of the sequence `source`.
pub(crate) fn sync(app: &mut FilmcraftApp, source: u64, targets: &[u64]) {
    follow(app);
    let current = Shown::read(app);
    let active = app.session.state.active_sequence.map(|item| item.0);
    let from = if active == Some(source) { current.clone() } else { kept(app, source).unwrap_or_else(|| current.clone()) };
    // the sequences left out keep what they showed
    keep_others(app, None, &current);
    for id in targets.iter().copied().chain([source]) {
        keep(app, id, &from);
    }
    if active.is_some_and(|active| targets.contains(&active)) {
        from.apply(app);
        if let Some(seen) = &mut app.tl.display_seen {
            seen.shown = from;
        }
    }
    app.session.project_view_changed();
}
