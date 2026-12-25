//! The Tracker effect: up to eight points followed across a clip.
//!
//! The effect never changes the picture. Each point is an ordinary keyframable Point parameter in
//! clip pixels, so tracked paths save, copy and undo like any other keyframes; the matching
//! `onN` switch says whether the slot holds a point.

use super::{EffectDef, ParamDef, b, fs, pt, video};

/// The effect's id.
pub const TRACKER: &str = "tracker";
/// The point parameters, in slot order.
pub const TRACKER_POINTS: [&str; 8] = ["point1", "point2", "point3", "point4", "point5", "point6", "point7", "point8"];
/// Whether each slot holds a point, in slot order.
pub const TRACKER_ON: [&str; 8] = ["on1", "on2", "on3", "on4", "on5", "on6", "on7", "on8"];
const LABELS: [&str; 8] = ["Point 1", "Point 2", "Point 3", "Point 4", "Point 5", "Point 6", "Point 7", "Point 8"];

const TRACKING: &[&str] = &["Video Effects", "Tracking"];

/// Effects that leave the picture as it is, so a renderer skips them.
pub fn is_passthrough(effect: &str) -> bool {
    effect == TRACKER
}

fn size(id: &'static str, label: &'static str, def: f64, min: f64) -> ParamDef {
    ParamDef { animatable: false, ..fs(id, label, def, (min, 512.0), (min, 256.0), "", 0) }
}

pub(super) fn def() -> EffectDef {
    let mut params = vec![size("feature_size", "Feature Size", 64.0, 8.0), size("search", "Search Distance", 64.0, 4.0)];
    for ((point, on), label) in TRACKER_POINTS.into_iter().zip(TRACKER_ON).zip(LABELS) {
        params.push(pt(point, label, 0.0, 0.0));
        params.push(b(on, label, false));
    }
    video(TRACKER, "Tracker", TRACKING, params)
}
