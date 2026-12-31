//! Which buttons the track headers carry, and where each one stands in a track's header: a grid of columns in three
//! rows, of which the top one shows on the lowest tracks.

use craft::timeline::TrackKind;
use egui::{Pos2, Rect, pos2, vec2};

use super::{BARE_LEAD, BOX, FULL, LEAST, SPLIT_W, STRIP_LEAD};
use crate::FilmcraftApp;

/// The rows of a header's grid, the middle of the top one below the track's top and the way from one to the next.
const ROWS: usize = 3;
const FIRST_ROW: f32 = 10.0;
const ROW_PITCH: f32 = 18.0;
/// The width of a column of the Classic look and of the Compact look.
const CLASSIC_STEP: f32 = 24.0;
const COMPACT_STEP: f32 = 22.0;
/// The room kept between the source patch tile and the track tile when nothing stands between them.
const TILE_GAP: f32 = 4.0;
/// More columns than any column of the headers holds: what a kept arrangement may name.
const MOST_COLUMNS: usize = 16;

/// What the track headers carry, which the Customize window takes off, puts back and moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::panels::timeline) enum Part {
    SourcePatch,
    Target,
    Lock,
    SyncLock,
    Output,
    Mute,
    Solo,
    Voiceover,
    Record,
    Volume,
    Keyframes,
    Meter,
    Name,
    ColorStrip,
    MixLabel,
    MixTrack,
    CaptionsTrack,
}

impl Part {
    /// The buttons of the window's button editor. The Mix and captions tracks have switches of their own there.
    pub(super) const EDITOR: [Self; 15] = [
        Self::SourcePatch,
        Self::Target,
        Self::Lock,
        Self::SyncLock,
        Self::Output,
        Self::Voiceover,
        Self::Mute,
        Self::Solo,
        Self::Record,
        Self::Volume,
        Self::Keyframes,
        Self::Name,
        Self::ColorStrip,
        Self::MixLabel,
        Self::Meter,
    ];

    /// What the settings and the automation ids call it.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::SourcePatch => "sourcePatch",
            Self::Target => "target",
            Self::Lock => "locked",
            Self::SyncLock => "syncLock",
            Self::Output => "output",
            Self::Mute => "muted",
            Self::Solo => "solo",
            Self::Voiceover => "voiceover",
            Self::Record => "record",
            Self::Volume => "volume",
            Self::Keyframes => "keyframes",
            Self::Meter => "meter",
            Self::Name => "name",
            Self::ColorStrip => "colorStrip",
            Self::MixLabel => "mixLabel",
            Self::MixTrack => "mixTrack",
            Self::CaptionsTrack => "captionsTrack",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::SourcePatch => tl!("Source patch"),
            Self::Target => tl!("Track Targeting"),
            Self::Lock => tl!("Track Lock"),
            Self::SyncLock => tl!("Sync Lock"),
            Self::Output => tl!("Track Output"),
            Self::Mute => tl!("Mute Track"),
            Self::Solo => tl!("Solo Track"),
            Self::Voiceover => tl!("Voice-over Record"),
            Self::Record => tl!("Enable Track for Recording"),
            Self::Volume => tl!("Track Volume"),
            Self::Keyframes => tl!("Keyframe Buttons"),
            Self::Meter => tl!("Track Meter"),
            Self::Name => tl!("Track Name"),
            Self::ColorStrip => tl!("Track Color Strip"),
            Self::MixLabel => tl!("Mix Label"),
            Self::MixTrack => tl!("Mix Track"),
            Self::CaptionsTrack => tl!("Captions Track"),
        }
    }

    /// The word under its tile in the button editor.
    pub(super) fn short(self) -> &'static str {
        match self {
            Self::SourcePatch => tl!("Source"),
            Self::Target => tl!("Target"),
            Self::Lock => tl!("Lock"),
            Self::SyncLock => tl!("Sync"),
            Self::Output => tl!("Output"),
            Self::Mute => tl!("Mute"),
            Self::Solo => tl!("Solo"),
            Self::Voiceover => tl!("Voice"),
            Self::Record => tl!("Record"),
            Self::Volume => tl!("Volume"),
            Self::Keyframes => tl!("Keys"),
            Self::Meter => tl!("Meter"),
            Self::Name => tl!("Name"),
            Self::ColorStrip => tl!("Color"),
            Self::MixLabel => tl!("Label"),
            Self::MixTrack => tl!("Mix"),
            Self::CaptionsTrack => tl!("Captions"),
        }
    }

    /// What it does, for the button editor's tooltips.
    pub(super) fn explanation(self) -> &'static str {
        match self {
            Self::SourcePatch => tl!("Chooses which track the Source monitor's media is inserted into."),
            Self::Target => tl!("Aims Paste, Add Edit, Lift, Extract and the previous and next cut at this track."),
            Self::Lock => tl!("Stops the track from being changed."),
            Self::SyncLock => tl!("Keeps the track in step when an insert or a ripple delete moves the other tracks."),
            Self::Output => tl!("Shows or hides the track in the picture."),
            Self::Mute => tl!("Silences the track."),
            Self::Solo => tl!("Plays only the soloed tracks."),
            Self::Voiceover => tl!("Records your microphone onto the track."),
            Self::Record => tl!("Arms the track as the one to record onto."),
            Self::Volume => tl!("Makes everything on the track louder or quieter."),
            Self::Keyframes => tl!("Goes to the previous or next keyframe, and adds or removes one at the playhead."),
            Self::Meter => tl!("Shows how loud the track is while it plays."),
            Self::Name => tl!("Shows the track's name."),
            Self::ColorStrip => tl!("Shows the track's color; click it on a track to change it."),
            Self::MixLabel => tl!("Shows \"Mix:\" before the volume of the Mix track."),
            Self::MixTrack => tl!("The row under the audio tracks with the volume of everything."),
            Self::CaptionsTrack => tl!("The rows that hold subtitles and captions."),
        }
    }

    /// Whether the Ultra Compact drop-down leaves it out.
    pub(super) fn not_in_ultra(self) -> bool {
        matches!(self, Self::Name | Self::Keyframes | Self::Meter | Self::MixLabel)
    }

    /// Whether the headers start without it, until it is put on them.
    fn opt_in(self) -> bool {
        matches!(self, Self::Record | Self::Volume | Self::Keyframes | Self::Meter)
    }

    /// Whether a track of `kind` has such a button.
    pub(super) fn applies(self, kind: TrackKind) -> bool {
        match self {
            Self::SourcePatch | Self::Target | Self::SyncLock | Self::Keyframes => kind != TrackKind::Caption,
            Self::Lock => true,
            Self::Output => kind != TrackKind::Audio,
            Self::Mute | Self::Solo | Self::Voiceover | Self::Record | Self::Volume | Self::Meter => kind == TrackKind::Audio,
            Self::Name | Self::ColorStrip => true,
            Self::MixLabel | Self::MixTrack | Self::CaptionsTrack => false,
        }
    }
}

/// Whether the headers carry `part`.
pub(in crate::panels::timeline) fn shows(app: &FilmcraftApp, part: Part) -> bool {
    let ui = &app.session.state.timeline_ui;
    match part {
        Part::MixTrack => ui.mix_track_shown,
        Part::CaptionsTrack => super::super::model::captions_shown(app),
        _ if part.opt_in() => ui.header_added.iter().any(|key| key == part.key()),
        _ => !ui.header_hidden.iter().any(|key| key == part.key()),
    }
}

/// Takes `part` off the headers, or puts it back; `false` when it already was so.
pub(super) fn apply_shown(app: &mut FilmcraftApp, part: Part, shown: bool) -> bool {
    if shows(app, part) == shown {
        return false;
    }
    match part {
        Part::MixTrack => app.session.state.timeline_ui.set_mix_track_shown(shown),
        Part::CaptionsTrack => {
            if shown {
                super::super::model::show_captions(app);
            } else {
                app.session.state.timeline_ui.captions_hidden = true;
            }
        }
        _ => {
            let ui = &mut app.session.state.timeline_ui;
            // one list names what was taken off, the other what was put on beyond the usual buttons
            let (list, named) = if part.opt_in() { (&mut ui.header_added, shown) } else { (&mut ui.header_hidden, !shown) };
            list.retain(|key| key != part.key());
            if named {
                list.push(part.key().to_owned());
            }
        }
    }
    app.session.project_view_changed();
    true
}

/// How the column lays out its switches.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Look {
    Classic,
    Compact,
    Ultra,
}

impl Look {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Compact => "compact",
            Self::Ultra => "ultraCompact",
        }
    }

    fn step(self) -> f32 {
        if self == Self::Classic { CLASSIC_STEP } else { COMPACT_STEP }
    }
}

/// The drop-down's rows in the order they have until one is moved.
const MENU_ORDER: [Part; 10] =
    [Part::SourcePatch, Part::Target, Part::Lock, Part::SyncLock, Part::Output, Part::Mute, Part::Solo, Part::Voiceover, Part::Record, Part::Volume];

/// The buttons beside the Classic look's tiles and name, and beside the Compact look's track button, in the order they
/// take their places until one is moved.
const CLASSIC_ORDER: [Part; 9] =
    [Part::SyncLock, Part::Output, Part::Mute, Part::Solo, Part::Voiceover, Part::Record, Part::Volume, Part::Keyframes, Part::Meter];
const COMPACT_ORDER: [Part; 10] =
    [Part::SyncLock, Part::Lock, Part::Output, Part::Mute, Part::Solo, Part::Voiceover, Part::Record, Part::Volume, Part::Keyframes, Part::Meter];

/// `default` as rearranged by `stored`, the keys of the order kept in the view settings.
pub(super) fn arranged<T: Copy + PartialEq>(default: &[T], stored: Option<&Vec<String>>, key: impl Fn(T) -> &'static str) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(default.len());
    for name in stored.into_iter().flatten() {
        if let Some(item) = default.iter().copied().find(|item| key(*item) == name)
            && !out.contains(&item)
        {
            out.push(item);
        }
    }
    // what the stored order does not name follows what stands before it by default
    for (at, item) in default.iter().enumerate() {
        if !out.contains(item) {
            let before = default.get(..at).unwrap_or_default();
            let after = before.iter().rev().find_map(|b| out.iter().position(|o| o == b)).map_or(0, |i| i + 1);
            out.insert(after.min(out.len()), *item);
        }
    }
    out
}

/// The buttons of the drop-down's rows, in their order.
pub(super) fn menu_order(app: &FilmcraftApp) -> Vec<Part> {
    arranged(&MENU_ORDER, app.session.state.timeline_ui.header_orders.get(Look::Ultra.key()), Part::key)
}

/// `order` with `item` moved beside `target`: before it, or `after` it.
pub(super) fn moved<T: Copy + PartialEq>(order: &[T], item: T, target: T, after: bool) -> Vec<T> {
    let mut out: Vec<T> = order.iter().copied().filter(|other| *other != item).collect();
    match out.iter().position(|other| *other == target) {
        Some(at) if item != target => out.insert((at + usize::from(after)).min(out.len()), item),
        _ => return order.to_vec(),
    }
    out
}

/// Keeps `keys` as the order named `name` (none: the default), and gives back what was kept before.
pub(super) fn store_order(app: &mut FilmcraftApp, name: &str, keys: Option<Vec<String>>) -> Option<Vec<String>> {
    let orders = &mut app.session.state.timeline_ui.header_orders;
    let before = match keys {
        Some(keys) => orders.insert(name.to_owned(), keys),
        None => orders.remove(name),
    };
    app.session.project_view_changed();
    before
}

/// Whether a track of `kind` has `part` on its header.
pub(super) fn present(app: &FilmcraftApp, part: Part, kind: TrackKind) -> bool {
    part.applies(kind) && shows(app, part)
}

/// Whether the header of a track of `kind` in `look` has a place for `part` in its grid.
pub(super) fn placeable(look: Look, part: Part, kind: TrackKind) -> bool {
    part.applies(kind)
        && match look {
            // the colour strip is the column's edge
            Look::Classic => part != Part::ColorStrip,
            Look::Compact => !matches!(part, Part::SourcePatch | Part::Target | Part::Name | Part::ColorStrip),
            Look::Ultra => false,
        }
}

/// Whether the grid holds `part` now; `extra` counts as on the headers. The track tile stays when its targeting switch
/// is taken off.
fn seated(app: &FilmcraftApp, look: Look, part: Part, kind: TrackKind, extra: Option<Part>) -> bool {
    placeable(look, part, kind) && (part == Part::Target || extra == Some(part) || present(app, part, kind))
}

/// A button's place in a header's grid: the row (0 the top) and the column its left end stands in, and the columns it
/// takes. A tile takes all the rows of its column.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Slot {
    pub part: Part,
    pub row: usize,
    pub column: usize,
    pub span: usize,
    pub tall: bool,
}

impl Slot {
    /// `part` at `row` and `column` of a header of `look`; `name` is the width of the track's name.
    fn new(look: Look, part: Part, (row, column): (usize, usize), name: f32) -> Self {
        let tall = look == Look::Classic && matches!(part, Part::SourcePatch | Part::Target);
        let span = match part {
            Part::Volume | Part::Keyframes | Part::Meter => 2,
            Part::Name => ((name + 4.0) / CLASSIC_STEP).ceil().clamp(2.0, 5.0) as usize,
            _ => 1,
        };
        Self { part, row: if tall { 0 } else { row }, column, span, tall }
    }

    fn end(&self) -> usize {
        self.column + self.span
    }

    fn covers(&self, row: usize, column: usize) -> bool {
        (self.tall || self.row == row) && (self.column..self.end()).contains(&column)
    }
}

pub(super) type Grid = Vec<Slot>;

/// Whether `slot` overlaps nothing in `grid`.
fn free(grid: &[Slot], slot: &Slot) -> bool {
    let rows = if slot.tall { 0..ROWS } else { slot.row..slot.row + 1 };
    rows.into_iter().all(|row| (slot.column..slot.end()).all(|column| !grid.iter().any(|other| other.covers(row, column))))
}

/// Puts `part` in the first free place between the columns `from` and `to`: along the top row, then the ones below.
fn seat(grid: &mut Grid, look: Look, part: Part, (from, to): (usize, usize), name: f32) -> bool {
    for row in 0..ROWS {
        for column in from..to {
            let slot = Slot::new(look, part, (row, column), name);
            if slot.end() <= to && free(grid, &slot) {
                grid.push(slot);
                return true;
            }
        }
    }
    false
}

/// The columns `grid` takes.
fn used(grid: &[Slot]) -> usize {
    grid.iter().map(Slot::end).max().unwrap_or(0)
}

/// Closes up the columns nothing stands in.
fn collapse(grid: &mut Grid) {
    let taken: Vec<bool> = (0..used(grid)).map(|column| grid.iter().any(|slot| (slot.column..slot.end()).contains(&column))).collect();
    for slot in grid {
        slot.column = taken.iter().take(slot.column).filter(|taken| **taken).count();
    }
}

/// The columns a Classic header has left of its buttons: the tiles, and the lock between them.
fn classic_start(app: &FilmcraftApp, kind: TrackKind) -> Grid {
    let mut grid = Grid::new();
    for part in [Part::SourcePatch, Part::Lock, Part::Target] {
        if seated(app, Look::Classic, part, kind, None) {
            let slot = Slot::new(Look::Classic, part, (0, grid.len()), 0.0);
            grid.push(slot);
        }
    }
    grid
}

/// The arrangement until a button is moved, with `cells` columns for the buttons; `false` when some do not fit.
fn default_grid(app: &FilmcraftApp, look: Look, kind: TrackKind, cells: usize, name: f32) -> (Grid, bool) {
    let mut grid = if look == Look::Classic { classic_start(app, kind) } else { Grid::new() };
    let from = used(&grid);
    let to = from + cells;
    // the track's name stands on the second row, and gives way where it is wider than the header
    if seated(app, look, Part::Name, kind, None) {
        let slot = Slot::new(look, Part::Name, (1, from), name);
        if slot.end() <= to {
            grid.push(slot);
        }
    }
    let order: &[Part] = if look == Look::Classic { &CLASSIC_ORDER } else { &COMPACT_ORDER };
    let mut all = true;
    for &part in order {
        if seated(app, look, part, kind, None) {
            // what the drop-down leaves out is hidden where it does not fit, rather than bringing the drop-down about
            all &= seat(&mut grid, look, part, (from, to), name) || (look == Look::Compact && part.not_in_ultra());
        }
    }
    (grid, all)
}

/// What the view settings call the arrangement of `look` for tracks of `kind`.
pub(super) fn grid_name(look: Look, kind: TrackKind) -> String {
    let kind = match kind {
        TrackKind::Video => "video",
        TrackKind::Caption => "caption",
        _ => "audio",
    };
    format!("{}.{kind}", look.key())
}

/// The places kept in the view settings for `look` and tracks of `kind`, those of buttons off the headers included.
fn kept(app: &FilmcraftApp, look: Look, kind: TrackKind) -> Option<Vec<(Part, usize, usize)>> {
    let stored = app.session.state.timeline_ui.header_orders.get(&grid_name(look, kind))?;
    let mut places: Vec<(Part, usize, usize)> = Vec::new();
    for entry in stored {
        let Some((key, at)) = entry.split_once('@') else { continue };
        let Some((row, column)) = at.split_once(':') else { continue };
        let (Ok(row), Ok(column)) = (row.parse::<usize>(), column.parse::<usize>()) else { continue };
        let part = Part::EDITOR.into_iter().find(|part| part.key() == key && placeable(look, *part, kind));
        if let Some(part) = part.filter(|part| row < ROWS && column < MOST_COLUMNS && places.iter().all(|(other, ..)| other != part)) {
            places.push((part, row, column));
        }
    }
    Some(places)
}

/// What the view settings keep for `grid`: its places, and those kept before for buttons now off the headers.
pub(super) fn kept_keys(app: &FilmcraftApp, look: Look, kind: TrackKind, grid: &[Slot]) -> Vec<String> {
    let mut places: Vec<(Part, usize, usize)> = grid.iter().map(|slot| (slot.part, slot.row, slot.column)).collect();
    for place in kept(app, look, kind).into_iter().flatten() {
        if places.iter().all(|(part, ..)| *part != place.0) {
            places.push(place);
        }
    }
    places.into_iter().map(|(part, row, column)| format!("{}@{row}:{column}", part.key())).collect()
}

/// From the column's left edge to the Compact look's track button, beside the colour strip.
const NARROW_LEAD: f32 = 6.0;
/// What the Compact and Ultra Compact columns give up with the colour strip.
const NARROW_STRIP_ROOM: f32 = 4.0;

/// The room that leaves a column in `look` with the colour strip: the column is that much narrower without it, and what
/// stands in it keeps its width.
pub(super) fn strip_room(app: &FilmcraftApp, look: Look) -> f32 {
    match look {
        _ if shows(app, Part::ColorStrip) => 0.0,
        Look::Classic => STRIP_LEAD - BARE_LEAD,
        Look::Compact | Look::Ultra => NARROW_STRIP_ROOM,
    }
}

/// Where the grid of `look` starts beside the colour strip, from the column's left edge.
fn origin_with_strip(look: Look, kind: TrackKind) -> f32 {
    if look == Look::Classic {
        // a captions track's tag stands before its grid, where the other tracks' source patch does
        STRIP_LEAD + if kind == TrackKind::Caption { CLASSIC_STEP } else { 0.0 }
    } else {
        NARROW_LEAD + SPLIT_W + 3.0
    }
}

/// Where the grid of `look` starts, from the column's left edge.
fn origin(app: &FilmcraftApp, look: Look, kind: TrackKind) -> f32 {
    origin_with_strip(look, kind) - strip_room(app, look)
}

/// The columns of a grid a column `width` wide has room for.
fn fitting(app: &FilmcraftApp, look: Look, kind: TrackKind, width: f32) -> usize {
    ((width - origin(app, look, kind)) / look.step()).floor().max(0.0) as usize
}

/// The arrangement of a header of `look` for a track of `kind` in a column `width` wide; `name` is the width of the
/// track's name. Buttons stand where they were put; a button newly on the headers takes the first free place, the top
/// row first.
pub(super) fn grid(app: &FilmcraftApp, look: Look, kind: TrackKind, width: f32, name: f32) -> Grid {
    let Some(places) = kept(app, look, kind) else {
        let start = if look == Look::Classic { used(&classic_start(app, kind)) } else { 0 };
        let cells = fitting(app, look, kind, width).saturating_sub(start);
        return default_grid(app, look, kind, cells, name).0;
    };
    let mut grid = Grid::new();
    for (part, row, column) in places {
        let slot = Slot::new(look, part, (row, column), name);
        if seated(app, look, part, kind, None) && free(&grid, &slot) {
            grid.push(slot);
        }
    }
    // those newly on the headers, and any whose kept place is taken
    let unplaced: Vec<Part> =
        Part::EDITOR.into_iter().filter(|part| seated(app, look, *part, kind, None) && grid.iter().all(|slot| slot.part != *part)).collect();
    // past the track tile first, where the other buttons are
    let from = grid.iter().find(|slot| slot.part == Part::Target).map_or(0, Slot::end);
    let to = used(&grid).max(fitting(app, look, kind, FULL - strip_room(app, look)));
    for part in unplaced {
        if !seat(&mut grid, look, part, (from, to), name) {
            seat(&mut grid, look, part, (0, MOST_COLUMNS), name);
        }
    }
    collapse(&mut grid);
    grid
}

/// From the column's left edge to its first Classic button.
pub(super) fn lead(app: &FilmcraftApp) -> f32 {
    STRIP_LEAD - strip_room(app, Look::Classic)
}

/// Where the Compact look's track button starts, from the column's left edge.
pub(super) fn split_lead(app: &FilmcraftApp) -> f32 {
    NARROW_LEAD - strip_room(app, Look::Compact)
}

/// The columns the buttons of `look` take at the least for tracks of `kind`: as they were put, or the fewest that hold
/// them all in the three rows.
fn needed(app: &FilmcraftApp, look: Look, kind: TrackKind) -> usize {
    if kept(app, look, kind).is_some() {
        let grid = grid(app, look, kind, FULL - strip_room(app, look), 0.0);
        let widens = |slot: &&Slot| look != Look::Compact || !slot.part.not_in_ultra();
        return grid.iter().filter(widens).map(Slot::end).max().unwrap_or(0);
    }
    let start = if look == Look::Classic { used(&classic_start(app, kind)) } else { 0 };
    // the Classic look keeps a track's usual switches on its top row
    let usual = [Part::SyncLock, Part::Output, Part::Mute, Part::Solo, Part::Voiceover];
    let least = if look == Look::Classic { usual.iter().filter(|part| seated(app, look, **part, kind, None)).count() } else { 0 };
    let mut cells = least;
    while cells < MOST_COLUMNS && !default_grid(app, look, kind, cells, 0.0).1 {
        cells += 1;
    }
    start + cells
}

// The widths where the looks change are those of a column with the colour strip: taking the strip off narrows the
// column without changing its look.

/// The narrowest column whose Classic look holds every button a track carries.
pub(super) fn classic_least(app: &FilmcraftApp) -> f32 {
    let wide = |kind: TrackKind| origin_with_strip(Look::Classic, kind) + needed(app, Look::Classic, kind) as f32 * CLASSIC_STEP;
    [TrackKind::Video, TrackKind::Audio].map(wide).into_iter().fold(0.0, f32::max).min(FULL)
}

/// The width of a Compact column with `places` for buttons beside its track button and no room left past the last.
pub(super) fn compact_reach(places: usize) -> f32 {
    origin_with_strip(Look::Compact, TrackKind::Video) + places as f32 * COMPACT_STEP + 1.0
}

/// The narrowest column whose Compact look holds every switch beside its track button; under it they give way to the
/// drop-down menu.
pub(super) fn compact_least(app: &FilmcraftApp) -> f32 {
    let most = [TrackKind::Video, TrackKind::Audio].map(|kind| needed(app, Look::Compact, kind)).into_iter().max().unwrap_or(0);
    let least = if most == 0 { LEAST } else { compact_reach(most) };
    least.min(FULL)
}

/// Where one track's header has its buttons.
#[derive(Default)]
pub(super) struct Header {
    pub cells: Vec<(Part, Rect)>,
    /// The Classic tile with the track's name (`V1`), which is its targeting switch.
    pub badge: Option<Rect>,
    /// Where each column of the grid starts.
    columns: Vec<f32>,
    top: f32,
}

/// Lays `grid` out in the header of `look` for a track of `kind`, in the column from `left`, `width` wide, between `top`
/// and `bottom`. A row the track is too low for, and what reaches past the column, is left out.
pub(super) fn lay(app: &FilmcraftApp, look: Look, kind: TrackKind, (left, width): (f32, f32), (top, bottom): (f32, f32), grid: &[Slot]) -> Header {
    let step = look.step();
    let tall_at = |column: usize| grid.iter().any(|slot| slot.tall && slot.column == column);
    let mut columns = Vec::new();
    let mut x = left + origin(app, look, kind);
    for column in 0..used(grid) {
        if column > 0 && tall_at(column) && tall_at(column - 1) {
            x += TILE_GAP;
        }
        columns.push(x);
        x += step;
    }
    let mut header = Header { cells: Vec::new(), badge: None, columns, top };
    // a track too low for a second row has its one row in the middle
    let one_row = top + FIRST_ROW + ROW_PITCH + (ROW_PITCH - 1.0) / 2.0 > bottom + 0.5;
    let first = if one_row { (top + bottom) / 2.0 } else { top + FIRST_ROW };
    for slot in grid {
        let Some(&x) = header.columns.get(slot.column) else { continue };
        let rect = if slot.tall {
            Rect::from_min_max(pos2(x, top + 3.0), pos2(x + step, (bottom - 3.0).max(top + 4.0)))
        } else {
            let middle = if slot.row == 0 { first } else { top + FIRST_ROW + slot.row as f32 * ROW_PITCH };
            if slot.row > 0 && middle + (ROW_PITCH - 1.0) / 2.0 > bottom + 0.5 {
                continue;
            }
            let wide = slot.span as f32 * step;
            let width = if slot.span > 1 { wide - 2.0 } else { BOX.x.min(step) };
            Rect::from_center_size(pos2(x + wide / 2.0, middle), vec2(width, (ROW_PITCH - 1.0).min(bottom - top - 2.0).max(8.0)))
        };
        if rect.right() > left + width + 0.5 {
            continue;
        }
        if slot.part == Part::Target && slot.tall {
            header.badge = Some(rect);
        }
        header.cells.push((slot.part, rect));
    }
    header
}

/// Moves every button from `column` on `by` columns to the right. A column inside a wide button moves to its edge,
/// before it or `after` it, and the column to insert at comes back.
fn open(grid: &mut Grid, mut column: usize, by: usize, after: bool) -> usize {
    while let Some(wide) = grid.iter().find(|slot| slot.column < column && column < slot.end()) {
        column = if after { wide.end() } else { wide.column };
    }
    for slot in grid.iter_mut().filter(|slot| slot.column >= column) {
        slot.column += by;
    }
    column
}

/// Puts `slot` in its row at `column`, moving what is in the way along the row; `false` when a tile stands in the way.
fn push_along(grid: &mut Grid, mut slot: Slot, column: usize) -> bool {
    slot.column = column;
    let mut out = grid.clone();
    let mut row: Vec<usize> =
        (0..out.len()).filter(|i| out.get(*i).is_some_and(|other| !other.tall && other.row == slot.row && other.end() > column)).collect();
    row.sort_by_key(|i| out.get(*i).map(|other| other.column));
    let mut next = slot.end();
    for i in row {
        let Some(other) = out.get_mut(i) else { continue };
        other.column = other.column.max(next);
        next = other.end();
    }
    let tiles: Vec<Slot> = out.iter().copied().filter(|other| other.tall).collect();
    if !free(&tiles, &slot) || out.iter().filter(|other| !other.tall).any(|other| !free(&tiles, other)) {
        return false;
    }
    out.push(slot);
    *grid = out;
    true
}

/// `grid` with `part` put where `pointer` is over the header `header` that it gives: in the row and column under it, so
/// it can stand straight above or below another button. What is in the way moves along its row; a tile takes a column of
/// its own. `None` when the column has no room for it there.
pub(super) fn dropped(
    app: &FilmcraftApp,
    (look, kind): (Look, TrackKind),
    grid: &[Slot],
    (part, name): (Part, f32),
    header: &Header,
    pointer: Pos2,
) -> Option<Grid> {
    let step = look.step();
    let row = ((pointer.y - (header.top + FIRST_ROW - ROW_PITCH / 2.0)) / ROW_PITCH).floor().clamp(0.0, (ROWS - 1) as f32) as usize;
    // the column under the pointer and the half of it the pointer is in; past the last, the next one
    let (column, before) = header
        .columns
        .iter()
        .enumerate()
        .find(|(_, x)| pointer.x < **x + step)
        .map_or((header.columns.len(), false), |(at, x)| (at, pointer.x < *x + step / 2.0));
    let mut out: Grid = grid.iter().copied().filter(|slot| slot.part != part).collect();
    let mut slot = Slot::new(look, part, (row, column), name);
    let beside = if before { column } else { column + 1 }.min(header.columns.len());
    if slot.tall || out.iter().any(|other| other.tall && other.column == column) {
        slot.column = open(&mut out, beside, slot.span, !before);
        out.push(slot);
    } else {
        slot.column = if before { column.saturating_sub(slot.span - 1) } else { column };
        if free(&out, &slot) {
            out.push(slot);
        } else {
            let span = slot.column..slot.end();
            let in_row = |other: &&Slot| !other.tall && other.row == row;
            let occupant = out
                .iter()
                .filter(in_row)
                .find(|other| other.covers(row, column))
                .or_else(|| out.iter().filter(in_row).find(|other| span.clone().any(|c| other.covers(row, c))));
            let at = occupant.map_or(beside, |other| {
                let left = header.columns.get(other.column).copied().unwrap_or_default();
                if pointer.x < left + other.span as f32 * step / 2.0 { other.column } else { other.end() }
            });
            if !push_along(&mut out, slot, at) {
                slot.column = open(&mut out, at, slot.span, !before);
                out.push(slot);
            }
        }
    }
    collapse(&mut out);
    let room = fitting(app, look, kind, FULL - strip_room(app, look));
    (used(&out) <= room).then_some(out)
}

/// The look of the column as it is set wide.
pub(super) fn look(app: &FilmcraftApp) -> Look {
    let width = app.ui.timeline.header_w.clamp(LEAST, FULL);
    if width >= classic_least(app) {
        Look::Classic
    } else if width >= compact_least(app) {
        Look::Compact
    } else {
        Look::Ultra
    }
}
