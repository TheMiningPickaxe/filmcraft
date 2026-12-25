//! Point tracking: follow a small patch of picture from frame to frame.
//!
//! The matching core (template sampling, normalized cross-correlation, the coarse-to-fine search and
//! the Lucas–Kanade refinement) is adapted from EffectCraft's `effectcraft-track` crate
//! (<https://github.com/storytold/effectcraft>, MIT OR Apache-2.0), reduced to luma. All textbook:
//!
//! 1. **Matching** — normalized cross-correlation (Lewis, "Fast Normalized Cross-Correlation", 1995)
//!    of a square patch over a search window, coarse to fine on a small image pyramid.
//! 2. **Sub-pixel position, rotation and size** — Gauss–Newton image alignment with a gain/bias
//!    light model (Lucas & Kanade 1981; Baker & Matthews 2004).
//!
//! What is done about drift and occlusion is FilmCraft's:
//!
//! 3. **Drift** — each frame is matched against the patch from the frame the track started on. Only
//!    when the picture has changed too much for that is the patch of the last good frame used, and
//!    its result is corrected back onto the first patch where the two agree (Matthews, Ishikawa &
//!    Baker, "The Template Update Problem", 2004).
//! 4. **Occlusion** — a point that matches nothing is [`Step::Hidden`] and is looked for again, in a
//!    wider window, for [`MAX_GAP`] frames before it is [`Step::Lost`].
//!
//! Positions are in pixels of the frames passed in: pixel `i` covers `[i, i + 1)`.

use filmcraft_frame::{PixelData, VideoFrame};
use rayon::prelude::*;

/// A match against the first patch this good is taken as it is.
const GOOD: f64 = 0.80;
/// The least score that counts as seeing the point.
const OK: f64 = 0.65;
/// A match of the last patch must still look this much like the first one (else the last patch has
/// slid onto something else, such as an eyelid closing over an eye).
const ANCHOR_FLOOR: f64 = 0.40;
/// The least score that finds a hidden point again, against the first and the last patch.
const REACQUIRE: f64 = 0.70;
const REACQUIRE_LAST: f64 = 0.85;
/// Frames a point may go unseen (a blink, something passing in front) before it counts as lost.
pub const MAX_GAP: u32 = 30;
/// A patch whose luma deviates less than this has too little detail to follow.
const FLAT: f64 = 0.02;
/// How much better a turned or resized patch has to match before the point counts as having turned
/// or resized (a round patch looks the same at every angle and would otherwise wander).
const SHAPE_GAIN: f64 = 0.004;
const MIN_HALF: i32 = 4;
const MAX_HALF: i32 = 128;
const MAX_SEARCH: f64 = 512.0;
const MAX_LEVELS: usize = 4;
/// The most samples from the middle of a patch to its edge.
const SAMPLES: i32 = 32;
/// A shift-only match this good leaves no turn or resize worth looking for.
const UNTURNED: f64 = 0.97;

/// A luma image of floats.
#[derive(Clone, Debug, Default)]
struct Plane {
    w: usize,
    h: usize,
    data: Vec<f32>,
}

impl Plane {
    fn new(w: usize, h: usize) -> Plane {
        Plane { w, h, data: vec![0.0; w.saturating_mul(h)] }
    }

    /// Value at integer pixel `(x, y)` with edges repeated.
    #[inline]
    fn at(&self, x: isize, y: isize) -> f32 {
        let x = x.clamp(0, (self.w as isize - 1).max(0)) as usize;
        let y = y.clamp(0, (self.h as isize - 1).max(0)) as usize;
        self.data.get(y * self.w + x).copied().unwrap_or(0.0)
    }

    /// Bilinear sample at continuous coordinates (pixel centres at `i + 0.5`), edges repeated.
    #[inline]
    fn sample(&self, x: f64, y: f64) -> f32 {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = ((fx - x0) as f32, (fy - y0) as f32);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let (a, b, c, d) = (self.at(x0, y0), self.at(x0 + 1, y0), self.at(x0, y0 + 1), self.at(x0 + 1, y0 + 1));
        let top = a + (b - a) * tx;
        let bot = c + (d - c) * tx;
        top + (bot - top) * ty
    }

    /// Half resolution (2 × 2 box average; odd sizes round up with the edge repeated).
    fn downsample(&self) -> Plane {
        let mut out = Plane::new(self.w.div_ceil(2).max(1), self.h.div_ceil(2).max(1));
        let w = out.w;
        out.data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let (sx, sy) = (2 * x as isize, 2 * y as isize);
                *o = 0.25 * (self.at(sx, sy) + self.at(sx + 1, sy) + self.at(sx, sy + 1) + self.at(sx + 1, sy + 1));
            }
        });
        out
    }

    /// Central-difference gradients `(d/dx, d/dy)`.
    fn gradients(&self) -> (Plane, Plane) {
        let mut gx = Plane::new(self.w, self.h);
        let mut gy = Plane::new(self.w, self.h);
        let w = self.w.max(1);
        gx.data.par_chunks_mut(w).zip(gy.data.par_chunks_mut(w)).enumerate().for_each(|(y, (rx, ry))| {
            for (x, (ox, oy)) in rx.iter_mut().zip(ry.iter_mut()).enumerate() {
                let (xi, yi) = (x as isize, y as isize);
                *ox = 0.5 * (self.at(xi + 1, yi) - self.at(xi - 1, yi));
                *oy = 0.5 * (self.at(xi, yi + 1) - self.at(xi, yi - 1));
            }
        });
        (gx, gy)
    }
}

/// The luma of the `w`×`h` rectangle of `frame` at (`x0`, `y0`); pixels outside the frame repeat
/// its edge.
fn luma(frame: &VideoFrame, x0: i64, y0: i64, w: usize, h: usize) -> Plane {
    let (fw, fh) = (frame.width.max(1) as usize, frame.height.max(1) as usize);
    let cx = |x: usize| x0.saturating_add(x as i64).clamp(0, fw as i64 - 1) as usize;
    let cy = |y: usize| y0.saturating_add(y as i64).clamp(0, fh as i64 - 1) as usize;
    let mut out = Plane::new(w, h);
    let fill = |px: &mut [f32], at: &(dyn Fn(usize) -> f32 + Sync)| {
        px.par_chunks_mut(w.max(1)).enumerate().for_each(|(y, row)| {
            let base = cy(y) * fw;
            for (x, o) in row.iter_mut().enumerate() {
                *o = at(base + cx(x));
            }
        });
    };
    let weigh = |r: f32, g: f32, b: f32| 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let px = &mut out.data;
    match &frame.data {
        PixelData::Yuv8 { planes, .. } => fill(px, &|i| planes[0].get(i).map_or(0.0, |v| f32::from(*v) / 255.0)),
        PixelData::Yuv16 { planes, bits, .. } => {
            let scale = 1.0 / ((1u32 << (*bits).clamp(1, 16)) - 1) as f32;
            fill(px, &|i| planes[0].get(i).map_or(0.0, |v| f32::from(*v) * scale));
        }
        PixelData::Rgba8(d) => {
            fill(px, &|i| d.get(i * 4..i * 4 + 3).map_or(0.0, |p| weigh(f32::from(p[0]), f32::from(p[1]), f32::from(p[2])) / 255.0));
        }
        // linear light: the square root brings the shadows back to about where encoded video has them
        PixelData::RgbaF32(d) => fill(px, &|i| d.get(i * 4..i * 4 + 3).map_or(0.0, |p| weigh(p[0], p[1], p[2]).max(0.0).sqrt())),
    }
    out
}

/// A square template sampled on a unit grid around a centre.
#[derive(Clone, Debug)]
struct Patch {
    r: i32,
    raw: Vec<f32>,
    /// Zero-mean values and their sum of squares.
    zm: Vec<f32>,
    ss: f64,
}

/// The offsets of the pixels a patch of radius `r` reads, row by row: every one of a small patch,
/// every second or third of a large one, so that a large box costs no more than a middling one.
fn grid(r: i32) -> impl Iterator<Item = (f64, f64)> {
    let step = ((r + SAMPLES - 1) / SAMPLES).max(1);
    let n = r / step;
    (-n..=n).flat_map(move |y| (-n..=n).map(move |x| (f64::from(x * step), f64::from(y * step))))
}

/// Where the patch pixel `u` lies for the centre `c` and the similarity `a = [s cos θ, s sin θ]`.
#[inline]
fn place(c: [f64; 2], a: [f64; 2], u: (f64, f64)) -> (f64, f64) {
    (c[0] + a[0] * u.0 - a[1] * u.1, c[1] + a[1] * u.0 + a[0] * u.1)
}

impl Patch {
    fn sample(plane: &Plane, c: [f64; 2], a: [f64; 2], r: i32) -> Patch {
        let raw: Vec<f32> = grid(r)
            .map(|u| {
                let (x, y) = place(c, a, u);
                plane.sample(x, y)
            })
            .collect();
        let mean = raw.iter().map(|x| f64::from(*x)).sum::<f64>() / raw.len().max(1) as f64;
        let zm: Vec<f32> = raw.iter().map(|x| (f64::from(*x) - mean) as f32).collect();
        let ss = zm.iter().map(|x| f64::from(*x) * f64::from(*x)).sum();
        Patch { r, raw, zm, ss }
    }
}

/// Normalized cross-correlation of `p` with `plane` at centre `c` and shape `a`.
fn ncc(plane: &Plane, p: &Patch, c: [f64; 2], a: [f64; 2]) -> f64 {
    if p.ss <= 1e-12 {
        return 0.0;
    }
    let (mut s, mut s2, mut st) = (0.0f64, 0.0f64, 0.0f64);
    for (u, t) in grid(p.r).zip(&p.zm) {
        let (x, y) = place(c, a, u);
        let v = f64::from(plane.sample(x, y));
        s += v;
        s2 += v * v;
        st += v * f64::from(*t);
    }
    let var = s2 - s * s / p.zm.len().max(1) as f64;
    if var <= 1e-12 {
        return 0.0;
    }
    (st / (var * p.ss).sqrt()).clamp(-1.0, 1.0)
}

/// The bilinear taps of every patch pixel at `c`. Candidates a whole number of pixels from `c` give
/// each pixel the same fractional offsets, so one table serves them all.
struct Taps {
    /// Offset of each pixel's top-left tap from `base`.
    off: Vec<isize>,
    w: Vec<[f32; 2]>,
    base: isize,
    /// Tap bounding box (x0, y0, x1, y1) in plane pixels.
    bb: [isize; 4],
}

impl Taps {
    fn new(plane: &Plane, p: &Patch, c: [f64; 2], a: [f64; 2]) -> Option<Taps> {
        let (rx, ry) = ((c[0] - 0.5).floor(), (c[1] - 0.5).floor());
        if !(rx.abs() < 1e9 && ry.abs() < 1e9) {
            return None;
        }
        let (rx, ry) = (rx as isize, ry as isize);
        let mut bb = [isize::MAX, isize::MAX, isize::MIN, isize::MIN];
        let (mut off, mut w) = (Vec::with_capacity(p.zm.len()), Vec::with_capacity(p.zm.len()));
        for u in grid(p.r) {
            let (x, y) = place(c, a, u);
            let (fx, fy) = (x - 0.5, y - 0.5);
            let (x0, y0) = (fx.floor(), fy.floor());
            if !(x0.abs() < 1e9 && y0.abs() < 1e9) {
                return None;
            }
            let (dx, dy) = (x0 as isize - rx, y0 as isize - ry);
            bb = [bb[0].min(dx), bb[1].min(dy), bb[2].max(dx + 1), bb[3].max(dy + 1)];
            off.push(dy * plane.w as isize + dx);
            w.push([(fx - x0) as f32, (fy - y0) as f32]);
        }
        Some(Taps { off, w, base: ry * plane.w as isize + rx, bb: [bb[0] + rx, bb[1] + ry, bb[2] + rx, bb[3] + ry] })
    }

    /// The correlation at `c + (i, j)`, or `None` when a tap leaves the plane.
    fn ncc(&self, plane: &Plane, p: &Patch, i: isize, j: isize) -> Option<f64> {
        if self.bb[0] + i < 0 || self.bb[1] + j < 0 || self.bb[2] + i >= plane.w as isize || self.bb[3] + j >= plane.h as isize {
            return None;
        }
        let row = plane.w;
        let b = self.base + j * row as isize + i;
        let (mut s, mut s2, mut st) = (0.0f64, 0.0f64, 0.0f64);
        for ((o, t), z) in self.off.iter().zip(&self.w).zip(&p.zm) {
            let i00 = usize::try_from(b + o).ok()?;
            let (top_row, bot_row) = (plane.data.get(i00..i00 + 2)?, plane.data.get(i00 + row..i00 + row + 2)?);
            let top = top_row[0] + (top_row[1] - top_row[0]) * t[0];
            let bot = bot_row[0] + (bot_row[1] - bot_row[0]) * t[0];
            let x = f64::from(top + (bot - top) * t[1]);
            s += x;
            s2 += x * x;
            st += x * f64::from(*z);
        }
        let var = s2 - s * s / p.zm.len().max(1) as f64;
        if var <= 1e-12 {
            return Some(0.0);
        }
        Some((st / (var * p.ss).sqrt()).clamp(-1.0, 1.0))
    }
}

/// `ncc` of one patch at whole-pixel offsets from a reference centre.
struct Scorer<'a> {
    plane: &'a Plane,
    p: &'a Patch,
    c: [f64; 2],
    a: [f64; 2],
    taps: Option<Taps>,
}

impl<'a> Scorer<'a> {
    fn new(plane: &'a Plane, p: &'a Patch, c: [f64; 2], a: [f64; 2]) -> Scorer<'a> {
        let taps = if p.ss <= 1e-12 { None } else { Taps::new(plane, p, c, a) };
        Scorer { plane, p, c, a, taps }
    }

    fn at(&self, i: i32, j: i32) -> f64 {
        self.taps
            .as_ref()
            .and_then(|t| t.ncc(self.plane, self.p, i as isize, j as isize))
            .unwrap_or_else(|| ncc(self.plane, self.p, [self.c[0] + f64::from(i), self.c[1] + f64::from(j)], self.a))
    }
}

/// Solve `a x = b` by Gaussian elimination with partial pivoting.
fn solve_linear<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let piv = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in col + 1..N {
            let f = a[r][col] / a[col][col];
            for c in col..N {
                a[r][c] -= f * a[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; N];
    for r in (0..N).rev() {
        let mut s = b[r];
        for c in r + 1..N {
            s -= a[r][c] * x[c];
        }
        x[r] = s / a[r][r];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Forward-additive Lucas–Kanade (Gauss–Newton) alignment with gain and bias: minimise
/// Σ (I(c + A u) − g T(u) − b)² over the centre `c` and, with `shape`, the similarity `A`.
/// `None` when it diverges.
fn lk_refine(plane: &Plane, grad: &(Plane, Plane), p: &Patch, c0: [f64; 2], a0: [f64; 2], shape: bool) -> Option<([f64; 2], [f64; 2])> {
    let (mut c, mut a) = (c0, a0);
    // the light estimate starts from the means and variances
    let (mut si, mut si2, mut st, mut st2) = (0.0, 0.0, 0.0, 0.0);
    for (u, t) in grid(p.r).zip(&p.raw) {
        let (x, y) = place(c, a, u);
        let (i, t) = (f64::from(plane.sample(x, y)), f64::from(*t));
        si += i;
        si2 += i * i;
        st += t;
        st2 += t * t;
    }
    let n = p.raw.len().max(1) as f64;
    let (mi, mt) = (si / n, st / n);
    let (vi, vt) = ((si2 / n - mi * mi).max(0.0), (st2 / n - mt * mt).max(0.0));
    let mut g = if vt > 1e-12 && vi > 1e-12 { (vi / vt).sqrt() } else { 1.0 };
    let mut b = mi - g * mt;
    let np = if shape { 6 } else { 4 };
    for _ in 0..15 {
        let mut h = [[0.0f64; 6]; 6];
        let mut rhs = [0.0f64; 6];
        for ((ux, uy), t) in grid(p.r).zip(&p.raw) {
            let (x, y) = place(c, a, (ux, uy));
            let t = f64::from(*t);
            let (ix, iy) = (f64::from(grad.0.sample(x, y)), f64::from(grad.1.sample(x, y)));
            let r = f64::from(plane.sample(x, y)) - g * t - b;
            let j: [f64; 6] = if shape { [ix, iy, ix * ux + iy * uy, -ix * uy + iy * ux, -t, -1.0] } else { [ix, iy, -t, -1.0, 0.0, 0.0] };
            for m in 0..np {
                rhs[m] -= j[m] * r;
                for n in m..np {
                    h[m][n] += j[m] * j[n];
                }
            }
        }
        for m in 0..np {
            for n in 0..m {
                h[m][n] = h[n][m];
            }
            h[m][m] *= 1.0 + 1e-6;
            h[m][m] += 1e-9;
        }
        let d = if shape {
            solve_linear(h, rhs)?
        } else {
            let hh = [
                [h[0][0], h[0][1], h[0][2], h[0][3]],
                [h[1][0], h[1][1], h[1][2], h[1][3]],
                [h[2][0], h[2][1], h[2][2], h[2][3]],
                [h[3][0], h[3][1], h[3][2], h[3][3]],
            ];
            let x = solve_linear(hh, [rhs[0], rhs[1], rhs[2], rhs[3]])?;
            [x[0], x[1], 0.0, 0.0, x[2], x[3]]
        };
        // a single step is limited: Gauss–Newton overshoots on poorly textured patches
        let step = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let k = if step > 1.0 { 1.0 / step } else { 1.0 };
        c[0] += d[0] * k;
        c[1] += d[1] * k;
        if shape {
            a[0] += d[2] * k;
            a[1] += d[3] * k;
        }
        g += d[4] * k;
        b += d[5] * k;
        if !(c[0].is_finite() && c[1].is_finite() && a[0].is_finite() && a[1].is_finite()) {
            return None;
        }
        if step < 5e-3 && (!shape || (d[2].abs() + d[3].abs()) < 1e-4) {
            break;
        }
    }
    let moved = ((c[0] - c0[0]).powi(2) + (c[1] - c0[1]).powi(2)).sqrt();
    let s0 = (a0[0] * a0[0] + a0[1] * a0[1]).sqrt();
    let s1 = (a[0] * a[0] + a[1] * a[1]).sqrt();
    if moved > 2.5 || !(0.75..=1.33).contains(&(s1 / s0.max(1e-9))) || g <= 0.0 {
        return None;
    }
    Some((c, a))
}

/// Sub-pixel peak from parabola fits of the correlation around `c`.
fn parabolic(plane: &Plane, p: &Patch, c: [f64; 2], a: [f64; 2]) -> [f64; 2] {
    let f = |dx: f64, dy: f64| ncc(plane, p, [c[0] + dx, c[1] + dy], a);
    let m = f(0.0, 0.0);
    let off = |l: f64, r: f64| {
        let d = l - 2.0 * m + r;
        if d.abs() < 1e-12 { 0.0 } else { (0.5 * (l - r) / d).clamp(-0.5, 0.5) }
    };
    [c[0] + off(f(-1.0, 0.0), f(1.0, 0.0)), c[1] + off(f(0.0, -1.0), f(0.0, 1.0))]
}

/// The pixels of a frame around a point: a pyramid of a crop. Plane coordinates are frame pixels
/// minus `origin`, divided by `2^level`.
struct Crop {
    origin: [f64; 2],
    levels: Vec<Plane>,
    grad: (Plane, Plane),
}

impl Crop {
    /// The crop reaching `reach` pixels from `c` in every direction.
    fn new(frame: &VideoFrame, c: [f64; 2], reach: f64, levels: usize) -> Crop {
        let margin = 3.0 + f64::from(1u32 << levels.min(MAX_LEVELS));
        let (x0, y0) = ((c[0] - reach - margin).floor(), (c[1] - reach - margin).floor());
        let side = (2.0 * (reach + margin)).ceil() as usize + 2;
        let mut lv = vec![luma(frame, x0 as i64, y0 as i64, side, side)];
        while lv.len() <= levels {
            let Some(next) = lv.last().map(Plane::downsample) else { break };
            lv.push(next);
        }
        let grad = lv.first().map(Plane::gradients).unwrap_or_default();
        Crop { origin: [x0, y0], levels: lv, grad }
    }

    fn local(&self, p: [f64; 2], level: usize) -> [f64; 2] {
        let s = f64::from(1u32 << level.min(MAX_LEVELS));
        [(p[0] - self.origin[0]) / s, (p[1] - self.origin[1]) / s]
    }

    fn global(&self, p: [f64; 2]) -> [f64; 2] {
        [p[0] + self.origin[0], p[1] + self.origin[1]]
    }
}

/// Where a patch was found: the centre in frame pixels, its shape and the correlation there.
#[derive(Clone, Copy)]
struct Match {
    pos: [f64; 2],
    shape: [f64; 2],
    score: f64,
}

/// A patch at every pyramid level.
struct Template {
    levels: Vec<Patch>,
}

impl Template {
    fn new(crop: &Crop, at: [f64; 2], shape: [f64; 2], half: i32) -> Template {
        let r = |k: usize| ((f64::from(half) / f64::from(1u32 << k.min(MAX_LEVELS))).ceil() as i32).max(2);
        Template { levels: crop.levels.iter().enumerate().map(|(k, plane)| Patch::sample(plane, crop.local(at, k), shape, r(k))).collect() }
    }

    /// Luma standard deviation of the full-resolution patch: how much there is to hold on to.
    fn detail(&self) -> f64 {
        self.levels.first().map_or(0.0, |p| (p.ss / p.raw.len().max(1) as f64).sqrt())
    }

    /// The correlation at the frame position `pos`.
    fn score(&self, crop: &Crop, pos: [f64; 2], shape: [f64; 2]) -> f64 {
        match (crop.levels.first(), self.levels.first()) {
            (Some(plane), Some(p)) => ncc(plane, p, crop.local(pos, 0), shape),
            _ => 0.0,
        }
    }

    /// Sub-pixel alignment from `pos`: a shift first, then a turn and resize where that matches
    /// clearly better.
    fn refine(&self, crop: &Crop, pos: [f64; 2], shape: [f64; 2]) -> Option<Match> {
        let (plane, p) = (crop.levels.first()?, self.levels.first()?);
        let c0 = crop.local(pos, 0);
        let c = lk_refine(plane, &crop.grad, p, c0, shape, false).map_or_else(|| parabolic(plane, p, c0, shape), |(c, _)| c);
        let mut best = (c, shape, ncc(plane, p, c, shape));
        if best.2 < UNTURNED
            && let Some((c, a)) = lk_refine(plane, &crop.grad, p, best.0, shape, true)
        {
            let score = ncc(plane, p, c, a);
            if score > best.2 + SHAPE_GAIN {
                best = (c, a, score);
            }
        }
        // the whole-pixel match stays where refining made it worse
        let start = ncc(plane, p, c0, shape);
        if start > best.2 + 0.02 {
            best = (c0, shape, start);
        }
        Some(Match { pos: crop.global(best.0), shape: best.1, score: best.2 })
    }

    /// The best match within `range` pixels of `expected`.
    fn find(&self, crop: &Crop, expected: [f64; 2], range: f64, shape: [f64; 2]) -> Option<Match> {
        let top = crop.levels.len().min(self.levels.len()).checked_sub(1)?;
        let ctop = crop.local(expected, top);
        let reach = (range / f64::from(1u32 << top.min(MAX_LEVELS))).ceil().max(1.0) as i32;
        let scorer = Scorer::new(crop.levels.get(top)?, self.levels.get(top)?, ctop, shape);
        let mut cands: Vec<(f64, i32, i32)> = (-reach..=reach)
            .into_par_iter()
            .flat_map_iter(|j| {
                let scorer = &scorer;
                (-reach..=reach).map(move |i| (scorer.at(i, j), i, j))
            })
            .collect();
        // best first; of equally good ones (flat or repeating picture) the nearest
        cands.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1 * a.1 + a.2 * a.2).cmp(&(b.1 * b.1 + b.2 * b.2))));
        let mut seeds: Vec<(i32, i32)> = Vec::new();
        for &(_, i, j) in &cands {
            if seeds.iter().all(|q| (q.0 - i).abs() > 1 || (q.1 - j).abs() > 1) {
                seeds.push((i, j));
            }
            if seeds.len() == 3 {
                break;
            }
        }
        // each of the best few is followed down the pyramid
        let mut best: Option<(f64, [f64; 2])> = None;
        for (i, j) in seeds {
            let mut c = [ctop[0] + f64::from(i), ctop[1] + f64::from(j)];
            let mut score = f64::MIN;
            for k in (0..top).rev() {
                c = [c[0] * 2.0, c[1] * 2.0];
                let scorer = Scorer::new(crop.levels.get(k)?, self.levels.get(k)?, c, shape);
                let mut local = (scorer.at(0, 0), c);
                for y in -2..=2 {
                    for x in -2..=2 {
                        let v = scorer.at(x, y);
                        if v > local.0 + 1e-9 {
                            local = (v, [c[0] + f64::from(x), c[1] + f64::from(y)]);
                        }
                    }
                }
                (score, c) = local;
            }
            if top == 0 {
                score = scorer.at(i, j);
            }
            if best.is_none_or(|b| score > b.0 + 1e-9) {
                best = Some((score, c));
            }
        }
        self.refine(crop, crop.global(best?.1), shape)
    }
}

/// What one frame told about a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// The point is at `pos`; `score` is how alike the picture is there (1: the same).
    Found { pos: [f64; 2], score: f64 },
    /// Not seen in this frame; it is looked for again in the next.
    Hidden,
    /// Unseen for more than [`MAX_GAP`] frames.
    Lost,
}

/// Steps several points into the same frame, side by side.
pub fn step_all(trackers: Vec<&mut PointTracker>, frame: &VideoFrame) -> Vec<Step> {
    trackers.into_par_iter().map(|t| t.step(frame)).collect()
}

/// One point being followed.
pub struct PointTracker {
    half: i32,
    search: f64,
    levels: usize,
    first: Template,
    last: Template,
    pos: [f64; 2],
    /// Turn and size relative to the first patch, as `[s cos θ, s sin θ]`.
    shape: [f64; 2],
    velocity: [f64; 2],
    missing: u32,
}

impl PointTracker {
    /// Start following `pos` of `frame` with a patch of side `2·half + 1`, looking up to `search`
    /// pixels from where the point is expected. A patch without detail is widened, up to three
    /// times; `None` when there is still nothing to follow.
    pub fn new(frame: &VideoFrame, pos: [f64; 2], half: f64, search: f64) -> Option<PointTracker> {
        if !(pos[0].is_finite() && pos[1].is_finite() && half.is_finite() && search.is_finite()) {
            return None;
        }
        if pos[0] < 0.0 || pos[1] < 0.0 || pos[0] > f64::from(frame.width) || pos[1] > f64::from(frame.height) {
            return None;
        }
        let asked = (half.round() as i32).clamp(MIN_HALF, MAX_HALF);
        let widest = asked.saturating_mul(3).min(MAX_HALF).min((frame.width.min(frame.height) / 4) as i32).max(asked);
        let search = search.clamp(2.0, MAX_SEARCH);
        let shape = [1.0, 0.0];
        let mut half = asked;
        loop {
            // as many levels as leave both the patch and the search window something to work with
            let mut levels = 0;
            while levels < MAX_LEVELS && search / f64::from(2u32 << levels) >= 3.0 && half >> (levels + 1) >= 6 {
                levels += 1;
            }
            let crop = Crop::new(frame, pos, f64::from(half) * 1.5 + 2.0, levels);
            let first = Template::new(&crop, pos, shape, half);
            let detail = first.detail();
            if detail >= FLAT || half >= widest {
                if detail < FLAT * 0.25 {
                    return None;
                }
                let last = Template::new(&crop, pos, shape, half);
                return Some(PointTracker { half, search, levels, first, last, pos, shape, velocity: [0.0; 2], missing: 0 });
            }
            half = (half + half / 2).min(widest);
        }
    }

    /// Look for the point in the next frame (in either time direction).
    pub fn step(&mut self, frame: &VideoFrame) -> Step {
        let expected = [self.pos[0] + self.velocity[0], self.pos[1] + self.velocity[1]];
        let range = (self.search * (1.0 + f64::from(self.missing.min(10)) / 10.0)).min(MAX_SEARCH);
        let grown = (self.shape[0] * self.shape[0] + self.shape[1] * self.shape[1]).sqrt().clamp(1.0, 4.0);
        let crop = Crop::new(frame, expected, range + f64::from(self.half) * 1.5 * grown + 2.0, self.levels);
        let found = self
            .locate(&crop, expected, range)
            .filter(|m| m.pos[0] >= 0.0 && m.pos[1] >= 0.0 && m.pos[0] <= f64::from(frame.width) && m.pos[1] <= f64::from(frame.height));
        match found {
            Some(m) => {
                self.velocity = if self.missing == 0 { [m.pos[0] - self.pos[0], m.pos[1] - self.pos[1]] } else { [0.0; 2] };
                self.pos = m.pos;
                let size = (m.shape[0] * m.shape[0] + m.shape[1] * m.shape[1]).sqrt();
                if (0.25..=4.0).contains(&size) {
                    self.shape = m.shape;
                }
                self.missing = 0;
                self.last = Template::new(&crop, self.pos, self.shape, self.half);
                Step::Found { pos: m.pos, score: m.score }
            }
            None => {
                self.velocity = [0.0; 2];
                self.missing = self.missing.saturating_add(1);
                if self.missing > MAX_GAP { Step::Lost } else { Step::Hidden }
            }
        }
    }

    fn locate(&self, crop: &Crop, expected: [f64; 2], range: f64) -> Option<Match> {
        let first = self.first.find(crop, expected, range, self.shape)?;
        if first.score >= GOOD {
            return Some(first);
        }
        let last = self.last.find(crop, expected, range, self.shape)?;
        let like_first = |m: &Match| self.first.score(crop, m.pos, self.shape) >= ANCHOR_FLOOR;
        // the turn and size stay as they were unless the first patch vouches for new ones
        let kept = Match { shape: self.shape, ..last };
        if self.missing > 0 {
            if first.score >= REACQUIRE {
                return Some(first);
            }
            return (last.score >= REACQUIRE_LAST && like_first(&last)).then_some(kept);
        }
        if last.score >= OK {
            if let Some(back) = self.first.refine(crop, last.pos, self.shape).filter(|b| b.score >= OK) {
                return Some(back);
            }
            return like_first(&last).then_some(kept);
        }
        (first.score >= OK).then_some(first)
    }
}
