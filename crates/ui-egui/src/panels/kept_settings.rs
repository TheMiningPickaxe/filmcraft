//! The interface settings FilmCraft keeps for itself: what the Timeline's menus, the sliders', the timers', the
//! monitors' and the other panels' switches were last set to. A project carries its own copy of the Timeline's
//! settings and a new one starts from the defaults, so without this a change of project undid them. The preferences
//! file holds what was set last, every project that opens is given it, and each change is written as soon as the
//! pointer is up, so it also outlives a crash. Without a preferences file (tests, embedders) nothing is kept.

use craft::timeline::ui::ThumbnailMode;
use craft::ui::dialog::{DialogResult, PromptAnswer, PromptChoice, StandardPrompt};
use filmcraft_project::TimelineUiSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::FilmcraftApp;
use crate::state::{ClipDisplay, MonitorView, UiState};

/// What the app remembers about the kept settings between passes.
#[derive(Default)]
pub struct Keeper {
    /// The document (`Session::document_epoch`) the kept settings were last given to.
    epoch: Option<u64>,
    /// What the preferences hold.
    saved: Option<Interface>,
    /// The open question whether a new project goes back to the defaults.
    question: Option<egui::Id>,
}

/// The kept settings, as written.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Interface {
    /// The new-project question was answered: it is never asked again.
    asked: bool,
    timeline_settings: TimelineUiSettings,
    snapping: bool,
    linked_selection: bool,
    sequences_as_clips: bool,
    show_through_edits: bool,
    show_duplicate_frame_markers: bool,
    show_thumbnails: bool,
    thumbnail_mode: ThumbnailMode,
    show_waveforms: bool,
    rectified_waveforms: bool,
    logarithmic_waveforms: bool,
    show_video_names: bool,
    show_audio_names: bool,
    display: ClipDisplay,
    follow: bool,
    split: f32,
    header_w: f32,
    effect_controls_split: f32,
    show_scopes: bool,
    play_after_render: bool,
    mixer_fx_open: bool,
    mixer_meter_input_only: bool,
    solo_stacks: Vec<crate::dock::PanelKind>,
    program: MonitorView,
    source: MonitorView,
}

/// The settings as a first start has them.
fn defaults() -> &'static Interface {
    static DEFAULTS: std::sync::OnceLock<Interface> = std::sync::OnceLock::new();
    DEFAULTS.get_or_init(|| Interface::read(&filmcraft_engine::Session::default().state, &UiState::default()))
}

impl Default for Interface {
    fn default() -> Self {
        defaults().clone()
    }
}

/// A monitor's settings without what belongs to the clip or sequence it shows.
fn settings_of(monitor: &MonitorView) -> MonitorView {
    MonitorView { zoom: None, pan: [0.0; 2], time_zoom: None, multicam: false, compare_ref: None, guides: Vec::new(), ..monitor.clone() }
}

/// Gives `monitor` the kept settings, leaving what belongs to what it shows.
fn give(monitor: &mut MonitorView, kept: &MonitorView) {
    let guides = std::mem::take(&mut monitor.guides);
    *monitor = MonitorView {
        zoom: monitor.zoom,
        pan: monitor.pan,
        time_zoom: monitor.time_zoom,
        multicam: monitor.multicam,
        compare_ref: monitor.compare_ref,
        guides,
        ..kept.clone()
    };
}

impl Interface {
    fn read(state: &filmcraft_engine::EditorState, ui: &UiState) -> Self {
        // the data a project keeps about its own clips, tracks and sequences is not a setting
        let mut timeline_settings = state.timeline_ui.clone();
        timeline_settings.clip_lengths.clear();
        timeline_settings.track_scales.clear();
        timeline_settings.extra_lengths.clear();
        timeline_settings.tab_labels.clear();
        timeline_settings.sequence_displays.clear();
        let timeline = &ui.timeline;
        Interface {
            asked: false,
            timeline_settings,
            snapping: state.snapping,
            linked_selection: state.linked_selection,
            sequences_as_clips: state.sequences_as_clips,
            show_through_edits: state.show_through_edits,
            show_duplicate_frame_markers: state.show_duplicate_frame_markers,
            show_thumbnails: timeline.show_thumbnails,
            thumbnail_mode: timeline.thumbnail_mode,
            show_waveforms: timeline.show_waveforms,
            rectified_waveforms: timeline.rectified_waveforms,
            logarithmic_waveforms: ui.extras.dynamic_waveforms,
            show_video_names: timeline.show_video_names,
            show_audio_names: timeline.show_audio_names,
            display: timeline.display,
            follow: timeline.follow,
            split: timeline.split,
            header_w: timeline.header_w,
            effect_controls_split: ui.effect_controls_split,
            show_scopes: ui.show_scopes,
            play_after_render: ui.play_after_render,
            mixer_fx_open: ui.mixer_fx_open,
            mixer_meter_input_only: ui.mixer_meter_input_only,
            solo_stacks: ui.solo_stacks.clone(),
            program: settings_of(&ui.program),
            source: settings_of(&ui.source),
        }
    }

    /// Gives the open project and the window these settings.
    fn apply(&self, app: &mut FilmcraftApp) {
        let state = &mut app.session.state;
        let mut settings = self.timeline_settings.clone().checked();
        settings.clip_lengths = std::mem::take(&mut state.timeline_ui.clip_lengths);
        settings.track_scales = std::mem::take(&mut state.timeline_ui.track_scales);
        settings.extra_lengths = std::mem::take(&mut state.timeline_ui.extra_lengths);
        settings.tab_labels = std::mem::take(&mut state.timeline_ui.tab_labels);
        settings.sequence_displays = std::mem::take(&mut state.timeline_ui.sequence_displays);
        state.timeline_ui = settings;
        state.snapping = self.snapping;
        state.linked_selection = self.linked_selection;
        state.sequences_as_clips = self.sequences_as_clips;
        state.show_through_edits = self.show_through_edits;
        state.show_duplicate_frame_markers = self.show_duplicate_frame_markers;
        let ui = &mut app.ui;
        let timeline = &mut ui.timeline;
        timeline.show_thumbnails = self.show_thumbnails;
        timeline.thumbnail_mode = self.thumbnail_mode;
        timeline.show_waveforms = self.show_waveforms;
        timeline.rectified_waveforms = self.rectified_waveforms;
        ui.extras.dynamic_waveforms = self.logarithmic_waveforms;
        timeline.show_video_names = self.show_video_names;
        timeline.show_audio_names = self.show_audio_names;
        timeline.display = self.display;
        timeline.follow = self.follow;
        // the file is not trusted to hold a usable size
        let size = |value: f32, low: f32, high: f32, other: f32| if value.is_finite() { value.clamp(low, high) } else { other };
        timeline.split = size(self.split, 0.0, 1.0, 0.5);
        timeline.header_w =
            size(self.header_w, crate::panels::timeline::headers::LEAST, crate::panels::timeline::headers::FULL, crate::panels::timeline::headers::FULL);
        ui.effect_controls_split = size(self.effect_controls_split, 0.0, 4000.0, 0.0);
        ui.show_scopes = self.show_scopes;
        ui.play_after_render = self.play_after_render;
        ui.mixer_fx_open = self.mixer_fx_open;
        ui.mixer_meter_input_only = self.mixer_meter_input_only;
        ui.solo_stacks = self.solo_stacks.clone();
        give(&mut ui.program, &self.program);
        give(&mut ui.source, &self.source);
    }

    fn value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// No setting differs from a first start.
    fn is_default(&self) -> bool {
        Interface { asked: false, ..self.clone() }.value() == defaults().value()
    }
}

/// Writes `kept` to the preferences, if it is not what they hold.
fn keep(app: &mut FilmcraftApp, kept: Interface) {
    let value = kept.value();
    if app.session.prefs.interface.as_ref() != Some(&value) {
        let mut prefs = app.session.prefs.clone();
        prefs.interface = Some(value);
        if let Err(error) = app.session.set_prefs(prefs) {
            app.ui.status = tlf!("Could not save the interface settings: {error}", error = error);
        }
    }
    app.kept.saved = Some(kept);
}

/// Once before a pass is drawn and once after: gives a project that opened the kept settings, and keeps what
/// changed in the one that is open.
pub(crate) fn sync(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if app.session.prefs_path.is_none() {
        return;
    }
    answer(app, ctx);
    if app.kept.saved.is_none() {
        app.kept.saved = app.session.prefs.interface.clone().and_then(|value| serde_json::from_value(value).ok());
    }
    let epoch = app.session.document_epoch;
    if app.kept.epoch != Some(epoch) {
        app.kept.epoch = Some(epoch);
        if let Some(kept) = app.kept.saved.clone() {
            kept.apply(app);
            if app.session.new_project_open() && !kept.asked && app.kept.question.is_none() && !kept.is_default() {
                ask(app, ctx);
            }
            ctx.request_repaint();
            return;
        }
    }
    // a drag is kept when it ends
    if ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    let asked = app.kept.saved.as_ref().is_some_and(|saved| saved.asked);
    let now = Interface { asked, ..Interface::read(&app.session.state, &app.ui) };
    keep(app, now);
}

/// The question a new project brings, once: keep the settings or go back to the defaults.
fn ask(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let prompt = StandardPrompt::custom(tl!("FilmCraft keeps your interface settings from project to project."))
        .title(tl!("New Project"))
        .paragraph(tl!("Keep your settings, or go back to the default ones? You will only be asked this once."))
        .button(PromptChoice::Proceed, tl!("Keep My Settings"))
        .button(PromptChoice::Alternate, tl!("Go Back to Default"))
        .automation_key("keptSettings")
        .box_width(craft::ui::contract::LeastWidth::Points(420))
        .instance(egui::Id::unique(("filmcraft.keptSettings", ctx.cumulative_pass_nr())));
    app.kept.question = Some(super::dialogs::host(ctx).with(|host| host.open(prompt)));
}

/// Takes the question's answer. Closing it without one keeps the settings.
fn answer(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Some(id) = app.kept.question else { return };
    let result: Option<DialogResult<PromptAnswer>> = super::dialogs::host(ctx).with(|host| host.take_by_id::<StandardPrompt>(id));
    let Some(result) = result else { return };
    app.kept.question = None;
    let back = matches!(result, DialogResult::Ok(ref answer) if answer.choice == PromptChoice::Alternate);
    let kept = if back {
        let kept = defaults().clone();
        kept.apply(app);
        kept
    } else {
        Interface::read(&app.session.state, &app.ui)
    };
    keep(app, Interface { asked: true, ..kept });
    ctx.request_repaint();
}
