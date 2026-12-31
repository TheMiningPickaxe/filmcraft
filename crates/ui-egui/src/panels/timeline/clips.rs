//! The clip content painter of the Timeline: thumbnails, waveforms, the fx badge, media-end triangles, the
//! through-edit mark, the empty end of a nest and the duplicate frame stripes, over the fill and name the clip lane draws.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use craft::host::queue::Priority;
use craft::theme::TypeRole;
use craft::timeline::ClipInfo;
use craft::timeline::ui::{ClipFace, eased_thumbnail_tiles};
use craft::ui::primitives::{ContentPainterCx, HAlign, TextRun};
use egui::{Color32, Rect, Shape, Stroke, pos2, vec2};
use filmcraft_engine::sequence_tools::{DuplicateFrames, duplicate_frames};
use filmcraft_project::{ClipId, ItemId, ItemKind, Marker, TrackItem, TrackKind};
use filmcraft_time::{Tick, TimeRange};

use super::waveforms::{self, Lane, Repaint};
use crate::FilmcraftApp;
use crate::app::thumbnail_name;
use crate::panels::labels;

/// The colours of the duplicate frame stripes, one per master clip with duplicate frames, in the order the clips appear
/// in the sequence. They mark groups of data, as the label colours do, so they are an app palette and no theme role;
/// the values are production's `draw_clip` table.
const DUPLICATE_FRAME_COLORS: [Color32; filmcraft_engine::sequence_tools::DUPLICATE_FRAME_COLORS] = [
    Color32::from_rgb(0xe8, 0x4a, 0x4a),
    Color32::from_rgb(0x3d, 0x9b, 0xe9),
    Color32::from_rgb(0x4c, 0xc2, 0x5a),
    Color32::from_rgb(0xf2, 0xc2, 0x2e),
    Color32::from_rgb(0xb0, 0x5c, 0xe0),
    Color32::from_rgb(0xf0, 0x8a, 0x2c),
    Color32::from_rgb(0x2c, 0xd4, 0xc8),
    Color32::from_rgb(0xec, 0x5e, 0xb0),
    Color32::from_rgb(0x9a, 0xcd, 0x32),
    Color32::from_rgb(0xf5, 0xf5, 0xf5),
];

/// (session revision, sequence, project address): what a set of duplicate frame markers was worked out for.
pub(super) type DuplicatesKey = (u64, ItemId, usize);

/// The duplicate frame markers of every clip of one sequence.
pub(super) type DuplicateMarkers = Arc<HashMap<ClipId, DuplicateFrames>>;

/// How wide, in points, a frame picture is asked for: a timeline tile is a small picture.
const THUMBNAIL_WIDTH: u32 = 160;

/// A thumbnail tile's picture: (item, media time, width asked for).
type ThumbKey = (ItemId, Tick, u32);

/// The video frames the clip painter wants. The painter only has `&FilmcraftApp` and uploading a picture takes
/// the app mutably, so the painter lists the tiles it wants and [`pump`] uploads them with `&mut app` before the next
/// pass is shown; the painter draws what an earlier pump uploaded.
#[derive(Default)]
pub struct ThumbWants {
    wanted: RefCell<Vec<ThumbKey>>,
    /// The tiles the last pump asked for: their frames are uploaded or being decoded (the frame server repaints when
    /// one arrives).
    asked: HashSet<ThumbKey>,
    /// Every picture a pump has uploaded that is still held, by item and frame number. A tile whose own frame is not
    /// in yet shows the nearest one, so a clip's thumbnails do not blink while a zoom or a scroll asks for new frames.
    held: HashMap<ItemId, BTreeMap<i64, egui::TextureId>>,
}

impl ThumbWants {
    /// Drops the wants and the textures found; ids repeat across projects.
    pub(crate) fn clear(&mut self) {
        *self = ThumbWants::default();
    }

    /// Notes that this pass shows tile `key`, frame number `frame` of its item, and gives the picture of that frame,
    /// or of the nearest one held until it is uploaded. A tile no pump has seen yet asks for another pass, so the pump
    /// can fetch it.
    fn want(&self, ctx: &egui::Context, key: ThumbKey, frame: i64) -> Option<egui::TextureId> {
        let mut wanted = self.wanted.borrow_mut();
        if !wanted.contains(&key) {
            wanted.push(key);
        }
        if !self.asked.contains(&key) {
            ctx.request_repaint();
        }
        self.nearest(key.0, frame)
    }

    /// The picture held of `item` closest to frame number `frame`.
    fn nearest(&self, item: ItemId, frame: i64) -> Option<egui::TextureId> {
        let held = self.held.get(&item)?;
        let before = held.range(..=frame).next_back();
        let after = held.range(frame..).next();
        let distance = |at: &i64| at.abs_diff(frame);
        before.into_iter().chain(after).min_by_key(|(at, _)| distance(at)).map(|(_, texture)| *texture)
    }
}

/// The Duplicate Frame Markers worked out for the Timeline.
#[derive(Default)]
pub struct DuplicateCache {
    /// The newest markers that arrived, with what they were worked out for.
    shown: Option<(DuplicatesKey, DuplicateMarkers)>,
    /// A long sequence takes too long to compare in a frame: the comparison runs here.
    lane: Lane<DuplicatesKey, DuplicateMarkers>,
}

impl DuplicateCache {
    /// Drops the cached markers; a comparison still running finishes into the dropped queue.
    pub(crate) fn clear(&mut self) {
        *self = DuplicateCache::default();
    }

    /// What the markers on show would have to be worked out for now.
    fn wanted_key(app: &FilmcraftApp) -> Option<DuplicatesKey> {
        Some((app.session.revision, app.session.state.active_sequence?, Arc::as_ptr(&app.session.project) as usize))
    }

    /// The markers to paint: none while Show Duplicate Frame Markers is off. After the project changes the last
    /// markers of the same sequence stay on show until the new ones are ready; the comparison is submitted once.
    pub(super) fn markers(&self, app: &FilmcraftApp, ctx: &egui::Context) -> DuplicateMarkers {
        if !app.session.state.show_duplicate_frame_markers {
            return Arc::default();
        }
        let (Some(key), Some(seq)) = (Self::wanted_key(app), app.session.active_sequence()) else { return Arc::default() };
        if let Some((have, markers)) = &self.shown
            && *have == key
        {
            return markers.clone();
        }
        // the pump builds the queue from the host's jobs; until it has, nothing is submitted
        if let Some(queue) = self.lane.existing()
            && !queue.contains(&key)
        {
            let (project, seq) = (app.session.project.clone(), seq.clone());
            let wake = Repaint::of(ctx);
            queue.submit(key, Priority::VISIBLE, move |_| {
                let _wake = wake;
                // a panic in the comparison must not take the app down: it leaves no markers
                let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| duplicate_frames(&project, &seq))).unwrap_or_default();
                Arc::new(found.into_iter().map(|d| (d.clip, d)).collect())
            });
        }
        match &self.shown {
            Some(((_, shown_seq, _), markers)) if *shown_seq == key.1 => markers.clone(),
            _ => Arc::default(),
        }
    }

    /// The markers of `clip` on show.
    #[cfg(test)]
    fn of(&self, clip: ClipId) -> Option<&DuplicateFrames> {
        self.shown.as_ref()?.1.get(&clip)
    }
}

/// Takes the finished peak and duplicate jobs, and uploads the frames the painter wanted in the passes since the last
/// pump (each upload marks the texture used, so the least used thumbnails are freed past `MAX_THUMB_TEXTURES`); once
/// per pass before the Timeline is shown. It reads no input, so a second pass of a frame takes the wants of the first.
pub(crate) fn pump(app: &mut FilmcraftApp, ctx: &egui::Context) {
    waveforms::pump_peaks(app, ctx);
    let wanted = app.tl.thumbs.wanted.take();
    let mut held = std::mem::take(&mut app.tl.thumbs.held);
    for &(item, at, width) in &wanted {
        if let Some((texture, _)) = app.thumbnail(ctx, item, at, width)
            && let Some(frame) = frame_number(app, item, at)
        {
            held.entry(item).or_default().insert(frame, texture);
        }
    }
    // the uploads above may have freed the least used textures
    held.retain(|item, frames| {
        frames.retain(|frame, texture| app.texture_existing(&thumbnail_name(*item, *frame, THUMBNAIL_WIDTH)).is_some_and(|(id, _)| id == *texture));
        !frames.is_empty()
    });
    app.tl.thumbs.held = held;
    app.tl.thumbs.asked = wanted.into_iter().collect();
    let cache = &mut app.tl.duplicates;
    if let Some(queue) = cache.lane.ready(ctx) {
        // without threads (wasm32) the queue runs nothing by itself: one job a pass
        #[cfg(target_arch = "wasm32")]
        queue.run_inline(1);
        while let Some(done) = queue.try_recv() {
            // a job that finishes after a newer one of the same project leaves the newer markers in place
            let older = cache.shown.as_ref().is_some_and(|(have, _)| have.2 == done.key.2 && have.0 > done.key.0);
            if !older {
                cache.shown = Some((done.key, done.result));
            }
        }
    }
}

/// The clip's own time-to-x map: the clip as shown starts at `left` and spans `width` points.
struct Axis {
    origin: Tick,
    left: f32,
    per_second: f64,
}

impl Axis {
    /// The map of a clip shown over `range` in `body`; `None` for a clip with no length or width.
    fn of(range: TimeRange, body: Rect) -> Option<Axis> {
        let seconds = range.duration.seconds();
        let per_second = f64::from(body.width()) / seconds;
        (seconds > 0.0 && per_second.is_finite() && per_second > 0.0).then_some(Axis { origin: range.start, left: body.min.x, per_second })
    }

    /// The x of timeline time `t`.
    fn x_of(&self, t: Tick) -> f32 {
        self.left + ((t - self.origin).seconds() * self.per_second) as f32
    }
}

/// The x spans of the duplicate frame stripes of one clip: its `ranges` (timeline ranges in order) shown `offset` later,
/// as the clip is while it is dragged, kept inside `body` and `visible` (an x range), and ranges a point or less apart
/// joined into one stripe. A stripe is at least a point wide.
fn stripe_spans(ranges: &[TimeRange], offset: Tick, axis: &Axis, body: Rect, visible: (f32, f32)) -> Vec<(f32, f32)> {
    let (lo, hi) = (body.min.x.max(visible.0), body.max.x.min(visible.1));
    let first = ranges.partition_point(|r| axis.x_of(r.end() + offset) < lo);
    let mut spans: Vec<(f32, f32)> = Vec::new();
    for range in &ranges[first..] {
        let (x0, x1) = (axis.x_of(range.start + offset), axis.x_of(range.end() + offset));
        if x0 > hi {
            break;
        }
        match spans.last_mut() {
            Some(last) if x0 <= last.1 + 1.0 => last.1 = last.1.max(x1),
            _ => spans.push((x0, x1)),
        }
    }
    spans.into_iter().map(|(x0, x1)| (x0.max(lo), x1.max(x0 + 1.0).min(hi))).filter(|(x0, x1)| x1 > x0).collect()
}

/// 45° hatching over `r` (the empty end of a nested sequence clip).
pub(super) fn paint_hatch(p: &egui::Painter, r: Rect) {
    let cp = p.with_clip_rect(r.intersect(p.clip_rect()));
    let step = 4.0;
    let mut x = r.min.x - r.height();
    while x < r.max.x {
        cp.line_segment([pos2(x, r.max.y), pos2(x + r.height(), r.min.y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xd9, 0xd9, 0xd9, 110)));
        x += step;
    }
}

/// The part of a nest clip that runs past the end of its sequence's contents, which is empty: one place for the
/// painter's hatch and the model's `.empty` node.
pub(super) fn empty_end(app: &FilmcraftApp, it: &TrackItem) -> Option<TimeRange> {
    app.session.project.nest_overhang(it)
}

/// The picture a tile of clip `it` shows: a multi-camera clip shows its angle's clip, as (item, media time).
fn tile_frame(app: &FilmcraftApp, it: &TrackItem, rate: filmcraft_time::FrameRate, offset: Tick) -> (ItemId, Tick) {
    let at = rate.snap(it.source_time_at(it.start + offset));
    app.session
        .project
        .sequence(it.item)
        .and_then(|q| {
            let ti = q.angle_video_track_index(it.multicam_angle(q)?)?;
            let inner = q.video_tracks.get(ti)?.item_at(at)?;
            Some((inner.item, inner.source_time_at(at)))
        })
        .unwrap_or((it.item, at))
}

/// The frame number of `item` at media time `at`, as its thumbnail is kept under.
fn frame_number(app: &FilmcraftApp, item: ItemId, at: Tick) -> Option<i64> {
    app.session.project.item(item).map(|it| it.frame_rate().frame_at(at))
}

/// Video thumbnails under the name band: the head frame, head and tail, or frames side by side across the clip (Show
/// Video Thumbnails in the wrench menu).
fn thumbnails(app: &FilmcraftApp, cx: &ContentPainterCx<'_>, face: &ClipFace, it: &TrackItem, rate: filmcraft_time::FrameRate, visible: Rect) {
    let body = face.picture;
    let th = Rect::from_min_max(pos2(body.min.x + 1.0, body.min.y), pos2(body.max.x - 1.0, body.max.y - 1.0));
    if th.width() <= 0.0 || th.height() <= 0.0 {
        return;
    }
    let aspect = app.session.project.item(it.item).and_then(|pi| match &pi.kind {
        filmcraft_project::ItemKind::Media(m) => m.info.video.as_ref().map(|v| v.width as f32 / v.height as f32),
        filmcraft_project::ItemKind::Sequence(s) => Some(s.settings.width as f32 / s.settings.height as f32),
        _ => None,
    });
    let Some(aspect) = aspect.filter(|a| a.is_finite() && *a > 0.0) else { return };
    // While a zoom eases, the tiles laid out at the settled zoom stretch with the clip, so each keeps its frame.
    let view = &app.ui.timeline;
    let tiles = eased_thumbnail_tiles(
        view.thumbnail_mode,
        (th.min.x, th.max.x),
        th.height() * aspect,
        (visible.min.x, visible.max.x),
        it.duration,
        rate.frame_duration(),
        th.width() * (face.settled_width / body.width()),
    );
    cx.clipped(th.intersect(visible), |cx| {
        for (x, w, offset) in tiles {
            let (item, at) = tile_frame(app, it, rate, offset);
            let Some(frame) = frame_number(app, item, at) else { continue };
            if let Some(texture) = app.tl.thumbs.want(cx.painter.ctx(), (item, at, THUMBNAIL_WIDTH), frame) {
                cx.picture(texture, Rect::from_min_size(pos2(x, th.min.y), vec2(w, th.height())), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 0.0);
            }
        }
    });
}

/// The ink of a clip's fx badge on the clip's `fill`: the warning hue for standard effects, the name's ink as secondary
/// ink for changed intrinsics, each moved only as far as it needs to hold the text minimum of `contrast` there. A
/// clip's body keeps its label colour in every theme, so the badge starts from the inks drawn on strong fills
/// (`status.warn.solid`, as the lane's trim mark; `text.on_strong`, as the clip's name), not the panel inks a light
/// theme darkens (`status.warn.fg`, `text.muted`), which vanish on the clip (row 1847).
fn fx_badge_ink(tokens: &craft::theme::Tokens, standard: bool, fill: craft::theme::Rgba, contrast: craft::theme::Contrast) -> craft::theme::Rgba {
    use craft::theme::{Opacity, ensure_contrast, over, text_contrast_min};
    let ink = if standard { tokens.color.status.warn.solid } else { over(tokens.color.text.on_strong.faded(Opacity::SECONDARY), fill) };
    ensure_contrast(ink, fill, text_contrast_min(contrast))
}

/// Takes away the names the lanes cut so far that not even the dots standing for the rest fit: they would hang out of
/// their clips. `from` is where the widget's shapes begin in `layer`.
pub(super) fn drop_overflowing_names(ctx: &egui::Context, layer: egui::LayerId, from: usize, lanes: Rect) {
    fn overflows(shape: &Shape, lanes: Rect) -> bool {
        match shape {
            Shape::Vec(shapes) => shapes.iter().any(|shape| overflows(shape, lanes)),
            Shape::Text(text) => text.galley.elided && text.galley.size().x > text.galley.job.wrap.max_width + 0.5 && lanes.contains(text.pos),
            _ => false,
        }
    }
    fn drop(shape: &mut Shape, lanes: Rect) {
        match shape {
            Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| drop(shape, lanes)),
            _ if overflows(shape, lanes) => *shape = Shape::Noop,
            _ => {}
        }
    }
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let hanging: Vec<usize> = list.all_entries().enumerate().skip(from).filter(|(_, clipped)| overflows(&clipped.shape, lanes)).map(|(at, _)| at).collect();
        for at in hanging {
            list.mutate_shape(egui::layers::ShapeIdx(at), |clipped| drop(&mut clipped.shape, lanes));
        }
    });
}

/// Paints what a clip carries over the fill and name its lane draws: `face` is the lane's split of the body, `visible`
/// the part of the body inside the lane and `info` the clip as the model lists it. The clip is read from the previewed
/// item while a gesture changes it, so a waveform stays on its media.
pub(super) fn paint(app: &FilmcraftApp, cx: &ContentPainterCx<'_>, face: &ClipFace, visible: Rect, info: &ClipInfo<'_>) {
    let Some(seq) = app.session.active_sequence() else { return };
    let id = ClipId(info.id.0);
    let Some((track, stored)) = seq.find_item(id) else { return };
    let Some(tr) = seq.track(track) else { return };
    let previewed = app.tl.preview.item(id);
    let it = previewed.unwrap_or(stored);
    let body = face.name_band.union(face.picture);
    let w = body.width();
    let rate = seq.settings.frame_rate;
    cx.clipped(visible, |cx| {
        if tr.kind == TrackKind::Video && app.ui.timeline.show_thumbnails && w > 20.0 && it.enabled {
            thumbnails(app, cx, face, it, rate, visible);
        }
        if tr.kind == TrackKind::Audio
            && app.ui.timeline.show_waveforms
            && w > 3.0
            && let Some(peaks) = app.tl.peaks.peaks_for(app, Some(cx.painter.ctx()), it.item, it.audio_stream)
        {
            let fine = app.tl.peaks.fine(app, cx.painter.ctx(), face, visible, it);
            waveforms::paint(cx, face, visible, it, peaks, (app.ui.extras.dynamic_waveforms, app.ui.timeline.rectified_waveforms), fine.as_ref());
        }
        let sx = cx.style_cx();
        let tokens = &sx.tokens;
        // the badges at the end of the name band, from its end: fx (the warning tone for standard effects, quieter for
        // changed intrinsics), the proxy and the audio channels
        let display = app.ui.timeline.display;
        let item = app.session.project.item(it.item);
        let media = item.and_then(|item| match &item.kind {
            ItemKind::Media(media) => Some(media),
            _ => None,
        });
        let mut badges: Vec<(String, bool)> = Vec::new();
        if display.fx_badges && (it.has_standard_effects() || it.has_modified_intrinsics()) && w > 40.0 {
            badges.push(("fx".to_owned(), it.has_standard_effects()));
        }
        if display.proxy_badges && media.is_some_and(|media| media.proxy.is_some()) && w > 90.0 {
            badges.push((tl!("Proxy").to_owned(), false));
        }
        if display.audio_type_badges
            && tr.kind == TrackKind::Audio
            && w > 90.0
            && let Some(stream) = media.and_then(|media| media.info.audio_streams.get(it.audio_stream))
        {
            let channels = match stream.channels {
                1 => tl!("Mono").to_owned(),
                2 => tl!("Stereo").to_owned(),
                6 => "5.1".to_owned(),
                count => tlf!("{count} ch", count = count),
            };
            badges.push((channels, false));
        }
        if !badges.is_empty() {
            // The badges stand on the clip's label fill, as the lane paints it.
            let palette = super::label_palette(app).0;
            let fill = palette[usize::from(info.label.unwrap_or_default().0) % palette.len()];
            let mut end = face.name_band.max.x - tokens.space.pad.control;
            let width = |text: &str| cx.painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(11.0), Color32::WHITE).size().x;
            let name_end = face.name_band.min.x + tokens.space.pad.control + width(info.name) + 6.0;
            let badges: Vec<(f32, String, bool)> = badges.into_iter().map(|(text, standard)| (width(&text), text, standard)).collect();
            for (text_width, text, standard) in badges {
                // the fx badge always stands at the end; the others give way to the clip's name
                if text != "fx" && end - text_width < name_end {
                    break;
                }
                let tone = fx_badge_ink(tokens, standard, fill.into(), sx.contrast());
                let room = Rect::from_min_max(face.name_band.min, pos2(end, face.name_band.max.y));
                cx.with_draw(|draw| {
                    let _ = draw.text(room, &TextRun::new(text.as_str()).role(TypeRole::Caption).color(sx.color(tone)).align(HAlign::End));
                });
                end -= text_width + 6.0;
            }
        }
        // corner triangles where the clip reaches the media's first/last frame (no handles)
        let media_dur = app.session.project.item(it.item).map(|i| i.duration());
        let no_head = it.source_in <= Tick::ZERO;
        let no_tail = media_dur.is_some_and(|d| d.0 > 0 && it.source_out() >= d - rate.frame_duration());
        let tri = tokens.stroke.heavy;
        let white = sx.color(tokens.color.text.on_strong).egui();
        if no_head && w > 12.0 {
            cx.data_shapes([Shape::convex_polygon(vec![body.min, body.min + vec2(tri, 0.0), body.min + vec2(0.0, tri)], white, Stroke::NONE)]);
        }
        if no_tail && w > 12.0 {
            let tr = pos2(body.max.x, body.min.y);
            cx.data_shapes([Shape::convex_polygon(vec![tr, tr + vec2(0.0, tri), tr - vec2(tri, 0.0)], white, Stroke::NONE)]);
        }
        let axis = Axis::of(info.range, body);
        // the markers of the clip's own media, or of the sequence a nest shows, along its top
        if display.clip_markers
            && let Some(axis) = &axis
            && it.speed.abs() > 1e-9
        {
            let markers: &[Marker] = match item.map(|item| &item.kind) {
                Some(ItemKind::Media(media)) => &media.markers,
                Some(ItemKind::Sequence(nested)) => &nested.markers,
                _ => &[],
            };
            for marker in markers {
                let from_start = if it.reverse { (it.source_out() - marker.start).0 } else { (marker.start - it.source_in).0 };
                let offset = Tick((from_start as f64 / it.speed.abs()) as i64);
                if offset < Tick::ZERO || offset >= it.duration {
                    continue;
                }
                let color = labels::rgba(&app.session.prefs.labels, marker.color, marker.custom_color);
                let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                let color = Color32::from_rgb(byte(color.r), byte(color.g), byte(color.b));
                let x = axis.x_of(info.range.start + offset);
                let top = body.min.y;
                let shape = vec![pos2(x - 3.5, top), pos2(x + 3.5, top), pos2(x + 3.5, top + 5.0), pos2(x, top + 9.0), pos2(x - 3.5, top + 5.0)];
                cx.data_shapes([Shape::convex_polygon(shape, color, Stroke::new(1.0, Color32::from_black_alpha(160)))]);
            }
        }
        // a nest that runs past the end of its sequence's contents: that part is empty
        if previewed.is_none()
            && let (Some(empty), Some(axis)) = (empty_end(app, it), &axis)
        {
            let er = Rect::from_min_max(pos2(axis.x_of(empty.start), body.min.y), pos2(axis.x_of(empty.end()), body.max.y)).intersect(body);
            if er.width() > 0.0 {
                cx.data_shapes([Shape::rect_filled(er.intersect(visible), 0.0, Color32::from_black_alpha(110))]);
                paint_hatch(&cx.painter, er);
            }
        }
        // Show Duplicate Frame Markers: a stripe along the bottom under each repeated frame, in the colour of the
        // clip's master clip, kept inside the clip while a trim drag shortens it
        if let Some(axis) = &axis
            && let Some(d) = app.tl.duplicates.markers(app, cx.painter.ctx()).get(&it.id)
        {
            let col = DUPLICATE_FRAME_COLORS.get(d.color).or(DUPLICATE_FRAME_COLORS.last()).copied().unwrap_or(Color32::WHITE);
            for (x0, x1) in stripe_spans(&d.ranges, info.range.start - it.start, axis, body, (visible.min.x, visible.max.x)) {
                cx.data_shapes([Shape::rect_filled(Rect::from_min_max(pos2(x0, body.max.y - tokens.stroke.heavy), pos2(x1, body.max.y)), 0.0, col)]);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_project::Sequence;
    use filmcraft_time::TICKS_PER_SECOND;
    use serde_json::json;

    fn second(n: i64) -> Tick {
        Tick(n * TICKS_PER_SECOND)
    }

    /// A clip of `len` seconds shown from x 100 at 10 points a second.
    fn shown(start: i64, len: i64) -> (Axis, Rect) {
        let body = Rect::from_min_max(pos2(100.0, 0.0), pos2(100.0 + 10.0 * len as f32, 30.0));
        (Axis::of(TimeRange::new(second(start), second(len)), body).expect("a clip with length"), body)
    }

    #[test]
    fn duplicate_stripes_follow_a_trimmed_clip_and_stay_inside_it() {
        // a clip placed at 10 s whose repeated frames run 10..14 s and 16..20 s; its Out edge is dragged in to 15 s
        let ranges = [TimeRange::new(second(10), second(4)), TimeRange::new(second(16), second(4))];
        let (axis, body) = shown(10, 5);
        let all = (f32::MIN, f32::MAX);
        let spans = stripe_spans(&ranges, Tick::ZERO, &axis, body, all);
        assert!(!spans.is_empty());
        assert!(spans.iter().all(|&(x0, x1)| x0 >= body.min.x && x1 <= body.max.x), "inside the trimmed clip: {spans:?}");
        assert_eq!(spans.len(), 1, "the range past the trimmed Out edge is not drawn");
        // a view that starts mid-clip lists only the stripes in view
        let (axis, body) = shown(10, 10);
        let in_view = stripe_spans(&ranges, Tick::ZERO, &axis, body, (body.min.x + 5.0 * 10.0, body.max.x));
        assert_eq!(in_view.len(), 1, "the stripe that ended before the view is dropped");
        assert!(in_view[0].0 >= body.min.x + 50.0, "and the other starts at the view: {in_view:?}");
        // zoomed out until single frames are under a point apart, they are one stripe
        let frames: Vec<TimeRange> = (0..100).map(|i| TimeRange::new(Tick(i * 2 * TICKS_PER_SECOND / 24), Tick(TICKS_PER_SECOND / 24))).collect();
        let body = Rect::from_min_max(pos2(0.0, 0.0), pos2(20.0, 30.0));
        let axis = Axis::of(TimeRange::new(Tick::ZERO, Tick(8 * TICKS_PER_SECOND)), body).expect("a clip with length");
        assert_eq!(stripe_spans(&frames, Tick::ZERO, &axis, body, all).len(), 1, "single frames merge at the least zoom");
    }

    #[test]
    fn duplicate_stripes_exist_for_repeated_clips_only_while_shown_and_follow_edits() {
        let mut session = filmcraft_engine::Session::default();
        session.execute("file.openDemoProject", json!({})).unwrap();
        let ctx = egui::Context::default();
        // jobs run as they are submitted, so a pass's comparison has finished before the next pump
        craft::host::Host::builder(craft::host::AppInfo { id: "filmcraft", name: "FilmCraft", version: "0" })
            .jobs(Arc::new(craft::host::InlineJobs))
            .install(&ctx);
        let (first, item, start, source_in, duration) = {
            let (_, it) = session.active_sequence().and_then(|q| q.video_tracks.first()).and_then(|t| t.items.first().map(|i| (t.id, i))).expect("a V1 clip");
            (it.id, it.item.0, it.start.0, it.source_in.0, it.duration.0)
        };
        session
            .execute("timeline.place", json!({"item": item, "track": "V2", "time": start, "sourceIn": source_in, "duration": duration, "audio": false}))
            .unwrap();
        let mut app = FilmcraftApp::new(session, &egui::Context::default());
        let clips = |app: &FilmcraftApp| -> Vec<ClipId> {
            let q: &Sequence = app.session.active_sequence().unwrap();
            q.video_tracks.iter().flat_map(|t| &t.items).filter(|i| i.item.0 == item && i.start.0 == start).map(|i| i.id).collect()
        };
        // one pass as the host runs it: the pump, the painter asking, and the next pass's pump taking the result
        let settle = |app: &mut FilmcraftApp| {
            pump(app, &ctx);
            app.tl.duplicates.markers(app, &ctx);
            pump(app, &ctx);
            assert!(app.tl.duplicates.lane.idle(), "the comparison ran and its result was taken");
            assert_eq!(app.tl.duplicates.shown.as_ref().map(|s| s.0), DuplicateCache::wanted_key(app), "the markers on show are the project's now");
        };
        assert_eq!(clips(&app).len(), 2, "the clip is placed twice");
        app.session.state.show_duplicate_frame_markers = false;
        pump(&mut app, &ctx);
        app.tl.duplicates.markers(&app, &ctx);
        assert!(app.tl.duplicates.lane.idle(), "no job is submitted while the markers are off");
        app.session.state.show_duplicate_frame_markers = true;
        settle(&mut app);
        let both = clips(&app);
        assert!(both.iter().all(|c| app.tl.duplicates.of(*c).is_some()), "both copies of the repeated clip are marked");
        app.session.execute("edit.undo", json!({})).unwrap();
        settle(&mut app);
        assert_eq!(clips(&app), vec![first]);
        assert!(app.tl.duplicates.of(first).is_none(), "a clip that no longer repeats has no stripes");
        assert!(both.iter().filter(|c| **c != first).all(|c| app.tl.duplicates.of(*c).is_none()), "the removed copy has none");
        app.session.execute("edit.redo", json!({})).unwrap();
        settle(&mut app);
        assert!(clips(&app).iter().all(|c| app.tl.duplicates.of(*c).is_some()), "both are marked again after redo");
    }

    /// Both fx badges read on the clips they mark in every FilmCraft look, Light included: over each default media
    /// label's fill, the badge ink holds the theme's text contrast minimum, the effects badge keeps the warning's warm
    /// hue and the two badges stay apart (row 1847).
    #[test]
    fn fx_badges_hold_text_contrast_on_default_clip_fills_in_every_look() {
        use craft::theme::{AppId, Appearance, Contrast, Mode, Size, TextSize, ThemeId, builtins, contrast_ratio, over, resolve, text_contrast_min};
        use filmcraft_engine::settings::LabelPrefs;
        let app = AppId::parse(crate::appearance::APP_ID).expect("FilmCraft's app id has the id form");
        let themes = builtins();
        let prefs = LabelPrefs::default();
        let d = &prefs.defaults;
        let fills: Vec<_> = [d.movie, d.video, d.audio, d.still].iter().map(|l| crate::panels::labels::rgba(&prefs, *l, None).to_rgba()).collect();
        for (theme, mode) in [("craft.studio", Mode::Dark), ("craft.pro", Mode::Dark), ("craft.pro", Mode::Light)] {
            let id = ThemeId::parse(theme).expect("a theme id");
            let def = themes.iter().find(|def| def.id == id).unwrap_or_else(|| panic!("{theme} is a built-in theme"));
            let appearance = Appearance { mode, contrast: Contrast::Standard, size: Size::Compact, text_size: TextSize::default(), reduced_motion: false };
            let tokens = resolve(def, appearance, Some(&app)).tokens;
            for fill in &fills {
                let effects = fx_badge_ink(&tokens, true, *fill, Contrast::Standard);
                let intrinsics = fx_badge_ink(&tokens, false, *fill, Contrast::Standard);
                for (name, ink) in [("effects", effects), ("intrinsics", intrinsics)] {
                    let ratio = contrast_ratio(over(ink, *fill), *fill);
                    assert!(ratio >= text_contrast_min(Contrast::Standard), "{theme} {mode:?}: the {name} fx badge {ink:?} reads at {ratio:.2} on {fill:?}");
                }
                let [r, g, b, _] = effects.0;
                assert!(r > b && g > b, "{theme} {mode:?}: the effects badge {effects:?} keeps the warning's warm hue on {fill:?}");
                assert_ne!(effects, intrinsics, "{theme} {mode:?}: the two badges stay apart on {fill:?}");
            }
        }
    }
}
