//! Built-in decal masks: small procedural shapes, rendered once into one atlas texture.
//!
//! A mask cell stores a signed-distance-like value: 0.5 on the shape's edge, rising inside and
//! falling outside over [`RANGE`]. The shader thresholds it, so edges stay crisp at any decal
//! size, and a decal's `softness` widens the threshold to feather them (makeup, grime).
//!
//! Shapes are drawn in cell coordinates `p` in -1..=1 (y up), and must stay inside about ±0.85
//! so the cell border reads "outside".

use bevy::math::Vec2;

use crate::random::Rng;

/// Cells per atlas side.
pub const GRID: usize = 8;
/// Pixels per cell side.
pub const CELL: usize = 128;
pub const ATLAS: usize = GRID * CELL;
/// Distance (in cell units, -1..=1) from the edge to fully inside / outside.
pub const RANGE: f32 = 0.25;

/// A signed distance: negative inside.
pub type Sdf = dyn Fn(Vec2) -> f32;

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn circle(p: Vec2, c: Vec2, r: f32) -> f32 {
    p.distance(c) - r
}

fn ellipse(p: Vec2, c: Vec2, r: Vec2) -> f32 {
    // Not exact, but monotonic and close near the edge.
    let q = (p - c) / r;
    (q.length() - 1.0) * r.min_element()
}

/// Capsule from `a` to `b`, radius going from `ra` to `rb`.
fn taper(p: Vec2, a: Vec2, b: Vec2, ra: f32, rb: f32) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a + ab * t) - (ra + (rb - ra) * t)
}

fn seg(p: Vec2, a: Vec2, b: Vec2, r: f32) -> f32 {
    taper(p, a, b, r, r)
}

/// A tapered stroke along `pts` (radius from `r0` at the start to `r1` at the end).
fn stroke(p: Vec2, pts: &[Vec2], r0: f32, r1: f32) -> f32 {
    let n = pts.len().max(2) - 1;
    let mut d = f32::INFINITY;
    for i in 0..n {
        let (ta, tb) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        d = d.min(taper(p, pts[i], pts[i + 1], r0 + (r1 - r0) * ta, r0 + (r1 - r0) * tb));
    }
    d
}

/// Exact signed distance to a polygon (any winding).
fn poly(p: Vec2, pts: &[Vec2]) -> f32 {
    let mut d = (p - pts[0]).length_squared();
    let mut s = 1.0;
    let n = pts.len();
    let mut j = n - 1;
    for i in 0..n {
        let e = pts[j] - pts[i];
        let w = p - pts[i];
        let b = w - e * (w.dot(e) / e.length_squared()).clamp(0.0, 1.0);
        d = d.min(b.length_squared());
        let c = (p.y >= pts[i].y, p.y < pts[j].y, e.x * w.y > e.y * w.x);
        if (c.0 && c.1 && c.2) || (!c.0 && !c.1 && !c.2) {
            s = -s;
        }
        j = i;
    }
    s * d.sqrt()
}

fn rect(p: Vec2, c: Vec2, half: Vec2, round: f32) -> f32 {
    let q = (p - c).abs() - half + Vec2::splat(round);
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - round
}

fn rot(p: Vec2, a: f32) -> Vec2 {
    let (s, c) = (libm::sinf(a), libm::cosf(a));
    Vec2::new(c * p.x + s * p.y, -s * p.x + c * p.y)
}

fn curve(n: usize, f: impl Fn(f32) -> Vec2) -> Vec<Vec2> {
    (0..=n).map(|i| f(i as f32 / n as f32)).collect()
}

fn quad_bezier(a: Vec2, b: Vec2, c: Vec2) -> impl Fn(f32) -> Vec2 {
    move |t| a * (1.0 - t) * (1.0 - t) + b * 2.0 * t * (1.0 - t) + c * t * t
}

fn union(ds: impl IntoIterator<Item = f32>) -> f32 {
    ds.into_iter().fold(f32::INFINITY, f32::min)
}

/// A blob with a noisy outline: radius `r` varying by `amp`.
fn blob(p: Vec2, c: Vec2, r: f32, amp: f32, phases: &[f32; 5]) -> f32 {
    let q = p - c;
    let a = libm::atan2f(q.y, q.x);
    let mut k = 1.0;
    for (i, ph) in phases.iter().enumerate() {
        k += amp / (i as f32 + 1.0) * libm::sinf((i as f32 + 2.0) * a + ph);
    }
    (q.length() - r * k) * 0.8
}

fn phases(rng: &mut Rng) -> [f32; 5] {
    core::array::from_fn(|_| rng.range(0.0, core::f32::consts::TAU))
}

fn splat(p: Vec2, seed: u64) -> f32 {
    let mut rng = Rng::new(seed);
    let ph = phases(&mut rng);
    let mut d = blob(p, Vec2::ZERO, 0.42, 0.22, &ph);
    for _ in 0..9 {
        let a = rng.range(0.0, core::f32::consts::TAU);
        let dir = Vec2::new(libm::cosf(a), libm::sinf(a));
        let dist = rng.range(0.5, 0.8);
        let r = rng.range(0.03, 0.08);
        if rng.chance(0.4) {
            // A streak flung out of the blob.
            d = d.min(taper(p, dir * 0.3, dir * dist, r * 1.6, r * 0.6));
        } else {
            d = d.min(circle(p, dir * dist, r));
        }
    }
    d
}

/// Mask shapes in atlas order: the index is the [`DecalMask`](super::DecalMask) id.
pub fn builtin() -> Vec<Box<Sdf>> {
    use core::f32::consts::{PI, TAU};
    let mut shapes: Vec<Box<Sdf>> = Vec::new();
    // 0 SOLID: everything in the cell (lipstick restricted to the lips, solid paint).
    shapes.push(Box::new(|p| rect(p, Vec2::ZERO, v(0.86, 0.86), 0.1)));
    // 1 SOFT: a round blob; with a high softness, a soft gradient (blush, bruises, grime).
    shapes.push(Box::new(|p| circle(p, Vec2::ZERO, 0.55)));
    // 2 EYESHADOW: over the upper lid, fading towards the brow.
    shapes.push(Box::new(|p| ellipse(p, v(0.0, 0.12), v(0.82, 0.5)).max(-p.y - 0.2)));
    // 3 EYELINER: an almond slightly larger than the eye (the eye covers its middle) with a
    // wing at the outer corner (+x, as on the character's left eye seen from the front).
    shapes.push(Box::new(|p| {
        // Half width 0.72, half height 0.45.
        let lens = circle(p, v(0.0, -0.351), 0.801).max(circle(p, v(0.0, 0.351), 0.801));
        let wing = poly(p, &[v(0.5, 0.06), v(0.84, 0.4), v(0.66, -0.02)]);
        lens.min(wing)
    }));
    // 4.. tattoo designs, in `TattooDesign` order (see `DecalMask::design`).
    // Tribal: symmetric thorny flames.
    shapes.push(Box::new(|p| {
        let q = v(p.x.abs(), p.y);
        let spine = stroke(q, &curve(12, quad_bezier(v(0.0, -0.8), v(0.0, 0.0), v(0.0, 0.82))), 0.16, 0.0);
        let hook = stroke(q, &curve(16, quad_bezier(v(0.05, -0.65), v(0.85, -0.35), v(0.62, 0.55))), 0.13, 0.0);
        let inner = stroke(q, &curve(12, quad_bezier(v(0.08, -0.25), v(0.45, -0.05), v(0.3, 0.35))), 0.08, 0.0);
        let barb = stroke(q, &curve(8, quad_bezier(v(0.5, -0.45), v(0.75, -0.65), v(0.8, -0.82))), 0.07, 0.0);
        union([spine, hook, inner, barb])
    }));
    // Band: tiles horizontally (wraps around limbs): two lines with a zigzag between.
    shapes.push(Box::new(|p| {
        let lines = seg(p, v(-2.0, 0.55), v(2.0, 0.55), 0.07).min(seg(p, v(-2.0, -0.55), v(2.0, -0.55), 0.07));
        // 4 teeth per cell, so the pattern repeats seamlessly at the cell edges.
        let x = (p.x + 1.0).rem_euclid(0.5) - 0.25;
        let zig = seg(v(x, p.y), v(-0.25, -0.38), v(0.0, 0.38), 0.07).min(seg(v(x, p.y), v(0.0, 0.38), v(0.25, -0.38), 0.07));
        lines.min(zig)
    }));
    // Runes: three angular glyphs.
    shapes.push(Box::new(|p| {
        let w = 0.055;
        let g = |p: Vec2, ox: f32, lines: &[(Vec2, Vec2)]| union(lines.iter().map(|(a, b)| seg(p, *a + v(ox, 0.0), *b + v(ox, 0.0), w)));
        union([
            g(p, -0.56, &[(v(0.0, -0.55), v(0.0, 0.55)), (v(0.0, 0.55), v(0.2, 0.3)), (v(0.0, 0.2), v(0.2, -0.05))]),
            g(p, 0.0, &[(v(-0.18, -0.55), v(0.0, 0.55)), (v(0.0, 0.55), v(0.18, -0.55)), (v(-0.1, -0.05), v(0.1, -0.05))]),
            g(p, 0.56, &[(v(0.0, -0.55), v(0.0, 0.55)), (v(-0.18, 0.35), v(0.18, 0.05)), (v(0.18, 0.35), v(-0.18, 0.05))]),
        ])
    }));
    // Sun: a disc with eight rays.
    shapes.push(Box::new(|p| {
        let mut d = circle(p, Vec2::ZERO, 0.3);
        for i in 0..8 {
            let a = i as f32 / 8.0 * TAU;
            let q = rot(p, a);
            let len = if i % 2 == 0 { 0.85 } else { 0.66 };
            d = d.min(poly(q, &[v(-0.1, 0.36), v(0.1, 0.36), v(0.0, len)]));
        }
        d
    }));
    // Moon: a crescent.
    shapes.push(Box::new(|p| circle(p, Vec2::ZERO, 0.72).max(-circle(p, v(0.32, 0.18), 0.6))));
    // Star: five points.
    shapes.push(Box::new(|p| {
        let pts: Vec<Vec2> = (0..10)
            .map(|i| {
                let a = PI / 2.0 + i as f32 * PI / 5.0;
                let r = if i % 2 == 0 { 0.86 } else { 0.36 };
                v(libm::cosf(a) * r, libm::sinf(a) * r - 0.05)
            })
            .collect();
        poly(p, &pts)
    }));
    // Spiral.
    shapes.push(Box::new(|p| stroke(p, &curve(80, |t| {
        let a = t * 3.2 * PI;
        let r = 0.08 + 0.7 * t;
        v(libm::cosf(a) * r, libm::sinf(a) * r)
    }), 0.04, 0.09)));
    // Triskele: three spirals joined in the middle.
    shapes.push(Box::new(|p| {
        let arm = |k: f32| {
            let base = PI / 2.0 + k * TAU / 3.0;
            let c = v(libm::cosf(base), libm::sinf(base)) * 0.38;
            // From the middle, curling around `c` one and a half turns.
            curve(60, move |t| {
                let a = base + PI + t * 3.0 * PI;
                let r = 0.36 * (1.0 - t) + 0.05;
                c + v(libm::cosf(a), libm::sinf(a)) * r
            })
        };
        union((0..3).map(|k| stroke(p, &arm(k as f32), 0.085, 0.05))).min(circle(p, Vec2::ZERO, 0.11))
    }));
    // Skull.
    shapes.push(Box::new(|p| {
        let head = circle(p, v(0.0, 0.15), 0.56).min(rect(p, v(0.0, -0.38), v(0.3, 0.22), 0.08));
        let eyes = circle(p, v(-0.22, 0.08), 0.15).min(circle(p, v(0.22, 0.08), 0.15));
        let nose = poly(p, &[v(0.0, -0.06), v(-0.07, -0.2), v(0.07, -0.2)]);
        let teeth = union([-0.15f32, 0.0, 0.15].map(|x| seg(p, v(x, -0.32), v(x, -0.62), 0.025)));
        head.max(-eyes).max(-nose).max(-teeth)
    }));
    // Dagger, point down.
    shapes.push(Box::new(|p| {
        union([
            poly(p, &[v(0.0, -0.88), v(0.19, -0.45), v(0.17, 0.18), v(-0.17, 0.18), v(-0.19, -0.45)]),
            rect(p, v(0.0, 0.26), v(0.42, 0.08), 0.05),
            rect(p, v(0.0, 0.5), v(0.085, 0.2), 0.03),
            circle(p, v(0.0, 0.76), 0.13),
        ])
    }));
    // Heart.
    shapes.push(Box::new(|p| {
        let q = v(p.x.abs(), p.y);
        circle(q, v(0.3, 0.25), 0.36).min(poly(q, &[v(0.0, -0.78), v(0.0, 0.2), v(0.58, 0.05)]))
    }));
    // Feather.
    shapes.push(Box::new(|p| {
        let q = rot(p, -0.35);
        let vane = ellipse(q, v(0.0, 0.1), v(0.36, 0.74));
        let mut cuts = f32::INFINITY;
        for (y, side) in [(0.35, 1.0), (-0.1, -1.0), (-0.3, 1.0)] {
            cuts = cuts.min(poly(q, &[v(side * 0.06, y), v(side * 0.5, y + 0.05), v(side * 0.5, y - 0.12)]));
        }
        vane.max(-cuts).min(seg(q, v(0.0, -0.86), v(0.0, 0.6), 0.03))
    }));
    // Eye: an almond outline with an iris.
    shapes.push(Box::new(|p| {
        let lens = circle(p, v(0.0, -0.75), 1.15).max(circle(p, v(0.0, 0.75), 1.15));
        (lens.abs() - 0.055).min(circle(p, Vec2::ZERO, 0.2))
    }));
    // Paw print.
    shapes.push(Box::new(|p| {
        let pad = ellipse(p, v(0.0, -0.3), v(0.36, 0.3));
        union([pad, circle(p, v(-0.5, 0.1), 0.15), circle(p, v(-0.2, 0.42), 0.16), circle(p, v(0.2, 0.42), 0.16), circle(p, v(0.5, 0.1), 0.15)])
    }));
    // Claws: three slashes.
    shapes.push(Box::new(|p| {
        union([-0.32f32, 0.0, 0.32].map(|o| stroke(p, &curve(8, quad_bezier(v(o - 0.3, 0.75), v(o + 0.05, 0.1), v(o + 0.28, -0.78))), 0.015, 0.08)))
    }));
    // Stripes: three war-paint strokes.
    shapes.push(Box::new(|p| union([0.42f32, 0.0, -0.42].map(|y| stroke(p, &[v(-0.8, y + 0.04), v(0.0, y), v(0.8, y - 0.06)], 0.13, 0.03)))));
    // Dots.
    shapes.push(Box::new(|p| {
        union([(-0.5, 0.25), (0.0, 0.25), (0.5, 0.25), (-0.25, -0.2), (0.25, -0.2), (0.0, -0.62)].map(|(x, y)| circle(p, v(x, y), 0.15)))
    }));
    // Chevrons.
    shapes.push(Box::new(|p| {
        let q = v(p.x.abs(), p.y);
        union([0.5f32, 0.0, -0.5].map(|y| seg(q, v(0.0, y - 0.2), v(0.7, y + 0.2), 0.09)))
    }));
    // Diamond: an outline around a small solid one.
    shapes.push(Box::new(|p| {
        let outer = poly(p, &[v(0.0, 0.86), v(0.6, 0.0), v(0.0, -0.86), v(-0.6, 0.0)]);
        let inner = poly(p, &[v(0.0, 0.38), v(0.26, 0.0), v(0.0, -0.38), v(-0.26, 0.0)]);
        (outer.abs() - 0.06).min(inner)
    }));
    // Scar: a jagged stitched cut.
    shapes.push(Box::new(|p| {
        let cut = stroke(p, &[v(-0.8, -0.1), v(-0.4, 0.05), v(0.0, -0.06), v(0.4, 0.08), v(0.8, -0.02)], 0.05, 0.05);
        let stitches = union([-0.55f32, -0.2, 0.15, 0.5].map(|x| seg(p, v(x - 0.06, -0.22), v(x + 0.06, 0.22), 0.03)));
        cut.min(stitches)
    }));
    // Splats and dirt for games (see `DecalMask::SPLATS`).
    for seed in [11u64, 23, 37] {
        shapes.push(Box::new(move |p| splat(p, seed)));
    }
    // Drips: a blob running down in streaks.
    shapes.push(Box::new(|p| {
        let mut rng = Rng::new(5);
        let ph = phases(&mut rng);
        let mut d = blob(p, v(0.0, 0.42), 0.36, 0.15, &ph);
        for x in [-0.28f32, -0.05, 0.18, 0.34] {
            let len = rng.range(0.25, 0.75);
            let r = rng.range(0.05, 0.08);
            d = d.min(taper(p, v(x, 0.35), v(x, 0.3 - len), r, r * 0.7)).min(circle(p, v(x, 0.3 - len), r * 1.25));
        }
        d
    }));
    // Smear: a streaky wipe.
    shapes.push(Box::new(|p| {
        let mut rng = Rng::new(9);
        let ph = phases(&mut rng);
        let body = blob(v(p.x * 0.7, p.y * 1.15), v(-0.1, 0.0), 0.42, 0.2, &ph) / 1.15;
        let streaks = union([-0.28f32, -0.02, 0.24].map(|y| taper(p, v(-0.1, y), v(0.84, y + 0.05), 0.1, 0.02)));
        body.min(streaks)
    }));
    // Specks: scattered dots.
    shapes.push(Box::new(|p| {
        let mut rng = Rng::new(17);
        let mut d = f32::INFINITY;
        for _ in 0..26 {
            let c = v(rng.range(-0.8, 0.8), rng.range(-0.8, 0.8));
            d = d.min(circle(p, c, rng.range(0.025, 0.07)));
        }
        d
    }));
    // Patch: a big irregular blob (grime, soot, mud caked on).
    shapes.push(Box::new(|p| {
        let mut rng = Rng::new(29);
        let ph = phases(&mut rng);
        let ph2 = phases(&mut rng);
        blob(p, Vec2::ZERO, 0.62, 0.18, &ph).min(blob(p, v(0.3, -0.25), 0.35, 0.3, &ph2))
    }));
    // Slash: a long thin cut.
    shapes.push(Box::new(|p| stroke(p, &curve(10, quad_bezier(v(-0.82, -0.55), v(0.0, 0.05), v(0.82, 0.6))), 0.012, 0.05).min(taper(p, v(0.0, 0.03), v(0.6, 0.42), 0.06, 0.03))));
    shapes
}

/// Rasterize a shape into a `CELL`² single-channel cell (rows top-down).
pub fn rasterize(sdf: &dyn Fn(Vec2) -> f32) -> Vec<u8> {
    let mut out = vec![0u8; CELL * CELL];
    for row in 0..CELL {
        for col in 0..CELL {
            let p = Vec2::new((col as f32 + 0.5) / CELL as f32 * 2.0 - 1.0, 1.0 - (row as f32 + 0.5) / CELL as f32 * 2.0);
            let m = (0.5 - sdf(p) / (2.0 * RANGE)).clamp(0.0, 1.0);
            out[row * CELL + col] = (m * 255.0 + 0.5) as u8;
        }
    }
    out
}
