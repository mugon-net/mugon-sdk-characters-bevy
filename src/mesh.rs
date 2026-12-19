//! Flat-shaded, vertex-colored, skinned triangle soup and the loft primitive.

use bevy::math::{Vec2, Vec3};

use crate::palette::ColorSlot;

/// Up to 4 joint influences.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Skin {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

impl Skin {
    pub fn one(j: usize) -> Self {
        Self { joints: [j as u16, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0] }
    }

    /// Blend between two joints, `t` = weight of `b`.
    pub fn blend(a: usize, b: usize, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self { joints: [a as u16, b as u16, 0, 0], weights: [1.0 - t, t, 0.0, 0.0] }
    }

    /// Three joints with weights (normalized).
    pub fn three(a: usize, b: usize, c: usize, w: [f32; 3]) -> Self {
        let sum = w[0] + w[1] + w[2];
        Self { joints: [a as u16, b as u16, c as u16, 0], weights: [w[0] / sum, w[1] / sum, w[2] / sum, 0.0] }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Vert {
    pub p: Vec3,
    pub skin: Skin,
}

/// Output of the generators: plain arrays, ready for any renderer.
#[derive(Debug, Default, Clone)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Palette slot per vertex; resolved to a color by the renderer (cheap recoloring).
    pub slots: Vec<ColorSlot>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

impl MeshData {
    pub fn triangle_count(&self) -> usize {
        self.positions.len() / 3
    }

    pub fn tri(&mut self, a: Vert, b: Vert, c: Vert, slot: ColorSlot) {
        let n = (b.p - a.p).cross(c.p - a.p);
        if n.length_squared() < 1e-14 {
            return;
        }
        let n = n.normalize();
        for v in [a, b, c] {
            self.positions.push(v.p.to_array());
            self.normals.push(n.to_array());
            self.slots.push(slot);
            self.joints.push(v.skin.joints);
            self.weights.push(v.skin.weights);
        }
    }

    /// Quad a-b-c-d (counter-clockwise when seen from outside).
    pub fn quad(&mut self, a: Vert, b: Vert, c: Vert, d: Vert, slot: ColorSlot) {
        self.tri(a, b, c, slot);
        self.tri(a, c, d, slot);
    }

    /// Convex polygon fan (counter-clockwise when seen from outside).
    pub fn fan(&mut self, verts: &[Vert], slot: ColorSlot) {
        for k in 1..verts.len().saturating_sub(1) {
            self.tri(verts[0], verts[k], verts[k + 1], slot);
        }
    }

    pub fn append(&mut self, other: MeshData) {
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        self.slots.extend(other.slots);
        self.joints.extend(other.joints);
        self.weights.extend(other.weights);
    }
}

/// A cross-section of a loft.
#[derive(Debug, Clone, Copy)]
pub struct Ring {
    pub center: Vec3,
    /// First cross-section axis; `u × v` must point along the loft direction.
    pub u: Vec3,
    pub v: Vec3,
    /// Radii along `u` and `v`.
    pub r: Vec2,
    /// 0 = polygon on an ellipse, 1 = polygon on a rectangle (boxy).
    pub square: f32,
    pub skin: Skin,
    /// Optional skin for vertices on the +v / -v side of the ring (e.g. torso sides -> clavicles).
    pub side_skin: Option<(Skin, Skin)>,
    /// Color of the band from this ring to the next one.
    pub slot: ColorSlot,
}

/// Orthonormal frame for a loft going along `dir`, with `u` as close to `hint` as possible.
pub fn frame(dir: Vec3, hint: Vec3) -> (Vec3, Vec3) {
    let t = dir.normalize();
    let u = (hint - t * hint.dot(t)).normalize();
    let v = t.cross(u);
    (u, v)
}

pub fn ring_points(ring: &Ring, sides: usize) -> Vec<Vert> {
    (0..sides)
        .map(|k| {
            let a = (k as f32 + 0.5) / sides as f32 * core::f32::consts::TAU;
            let (s, c) = (libm::sinf(a), libm::cosf(a));
            let circle = Vec2::new(c, s);
            let square = circle / c.abs().max(s.abs());
            let d = circle.lerp(square, ring.square);
            let skin = match ring.side_skin {
                Some((pos, _)) if d.y > 0.5 => pos,
                Some((_, neg)) if d.y < -0.5 => neg,
                _ => ring.skin,
            };
            Vert { p: ring.center + ring.u * (d.x * ring.r.x) + ring.v * (d.y * ring.r.y), skin }
        })
        .collect()
}


/// Lofts assume `u × v` points from each ring to the next. If a ring list runs the other way
/// (e.g. a skirt built top-down with an upward frame), reverse it, keeping each band's color.
/// Returns the oriented rings and whether they were reversed (caps swap ends).
fn oriented(rings: &[Ring]) -> (Vec<Ring>, bool) {
    if rings.len() < 2 {
        return (rings.to_vec(), false);
    }
    let along = rings[1].center - rings[0].center;
    if along.dot(rings[0].u.cross(rings[0].v)) >= 0.0 {
        return (rings.to_vec(), false);
    }
    let n = rings.len();
    let mut out: Vec<Ring> = rings.iter().rev().copied().collect();
    // Band j in the reversed list lies between original rings n-1-j and n-2-j: its color is
    // the original band n-2-j.
    for j in 0..n - 1 {
        out[j].slot = rings[n - 2 - j].slot;
    }
    (out, true)
}

/// Connect rings into a tube. Optional flat caps at both ends.
pub fn loft(mesh: &mut MeshData, rings: &[Ring], sides: usize, cap_start: bool, cap_end: bool) {
    let (rings, flipped) = oriented(rings);
    let rings = &rings[..];
    let (cap_start, cap_end) = if flipped { (cap_end, cap_start) } else { (cap_start, cap_end) };
    let pts: Vec<Vec<Vert>> = rings.iter().map(|r| ring_points(r, sides)).collect();
    for i in 0..rings.len().saturating_sub(1) {
        let (a, b) = (&pts[i], &pts[i + 1]);
        for k in 0..sides {
            let k1 = (k + 1) % sides;
            mesh.quad(a[k], a[k1], b[k1], b[k], rings[i].slot);
        }
    }
    if cap_start && !pts.is_empty() {
        let mut p = pts[0].clone();
        p.reverse();
        mesh.fan(&p, rings[0].slot);
    }
    if cap_end && pts.len() > 1 {
        let last = rings.len() - 1;
        mesh.fan(&pts[last], rings[last - 1].slot);
    }
}

/// The inside of a loft (no caps): faces pointing inwards, so open garments and hats show
/// their lining instead of disappearing when seen from below. Pass rings slightly smaller than
/// the outer loft.
pub fn loft_inside(mesh: &mut MeshData, rings: &[Ring], sides: usize, slot: ColorSlot) {
    let (rings, _) = oriented(rings);
    let pts: Vec<Vec<Vert>> = rings.iter().map(|r| ring_points(r, sides)).collect();
    for i in 0..rings.len().saturating_sub(1) {
        let (a, b) = (&pts[i], &pts[i + 1]);
        for k in 0..sides {
            let k1 = (k + 1) % sides;
            mesh.quad(a[k1], a[k], b[k], b[k1], slot);
        }
    }
}

/// A copy of `rings` pushed outward by `by` (absolute) along both radii.
pub fn inflate(rings: &[Ring], by: f32) -> Vec<Ring> {
    rings.iter().map(|r| Ring { r: r.r + Vec2::splat(by), ..*r }).collect()
}

/// Recolor every band of `rings`.
pub fn recolor(rings: &mut [Ring], slot: ColorSlot) {
    for r in rings {
        r.slot = slot;
    }
}

/// Open panel over the ring sides `k0..k1` (wrapping), with thickness: outer surface, inner
/// surface and edges. Used for vests, hoods, open coats.
pub fn loft_panel(mesh: &mut MeshData, rings: &[Ring], sides: usize, k0: usize, k1: usize, thickness: f32, inner_slot: ColorSlot) {
    let (rings, _) = oriented(rings);
    let rings = &rings[..];
    let outer: Vec<Vec<Vert>> = rings.iter().map(|r| ring_points(r, sides)).collect();
    let inner: Vec<Vec<Vert>> = inflate(rings, -thickness).iter().map(|r| ring_points(r, sides)).collect();
    // k0 == k1 means a closed ring with thickness (cuffs, hems).
    let closed = k0 == k1;
    let n = if closed { sides } else { (k1 + sides - k0) % sides };
    let ks: Vec<usize> = (0..=n).map(|i| (k0 + i) % sides).collect();
    for i in 0..rings.len().saturating_sub(1) {
        let slot = rings[i].slot;
        for w in ks.windows(2) {
            let (k, k1) = (w[0], w[1]);
            mesh.quad(outer[i][k], outer[i][k1], outer[i + 1][k1], outer[i + 1][k], slot);
            mesh.quad(inner[i][k1], inner[i][k], inner[i + 1][k], inner[i + 1][k1], inner_slot);
        }
        if !closed {
            let (a, b) = (ks[0], ks[ks.len() - 1]);
            mesh.quad(inner[i][a], outer[i][a], outer[i + 1][a], inner[i + 1][a], slot);
            mesh.quad(outer[i][b], inner[i][b], inner[i + 1][b], outer[i + 1][b], slot);
        }
    }
    // Top and bottom edges.
    let last = rings.len() - 1;
    for w in ks.windows(2) {
        let (k, k1) = (w[0], w[1]);
        mesh.quad(outer[0][k1], outer[0][k], inner[0][k], inner[0][k1], rings[0].slot);
        mesh.quad(outer[last][k], outer[last][k1], inner[last][k1], inner[last][k], rings[0].slot);
    }
}

/// Point on a ring's outline at angle `a` (0 = `u`, increasing towards `v`), using the same
/// circle-to-square blend as `ring_points`. Between corners this curve lies on or outside the
/// polygon `ring_points` makes, so a garment sampled with it never cuts the body's corners.
pub fn ring_point_at(ring: &Ring, a: f32) -> Vert {
    let (s, c) = (libm::sinf(a), libm::cosf(a));
    let circle = Vec2::new(c, s);
    let square = circle / c.abs().max(s.abs());
    let d = circle.lerp(square, ring.square);
    let skin = match ring.side_skin {
        Some((pos, _)) if d.y > 0.5 => pos,
        Some((_, neg)) if d.y < -0.5 => neg,
        _ => ring.skin,
    };
    Vert { p: ring.center + ring.u * (d.x * ring.r.x) + ring.v * (d.y * ring.r.y), skin }
}

/// A garment shell over `rings` (listed along `u × v`): `samples` columns per ring, an optional
/// front opening (`gaps[i]` = half-angle left open around `u` at ring `i`; empty = closed), cells
/// dropped where `keep(band, angle)` is false (arm holes), with an inner surface, edges around
/// every hole and `trim_cols` columns along the opening colored `edge_slot`.
pub struct Shell<'a> {
    pub samples: usize,
    pub gaps: &'a [f32],
    pub keep: &'a dyn Fn(usize, f32) -> bool,
    pub thickness: f32,
    pub inner_slot: ColorSlot,
    pub edge_slot: ColorSlot,
    pub trim_cols: usize,
    /// Angular width of each trim column (radians); the other columns share the rest evenly.
    pub trim_width: f32,
    /// Lowers the first ring towards the front (`cos(angle)² · drop`), e.g. a vest's points.
    pub front_drop: f32,
    /// Rings from this index on are sampled on the `SIDES`-gon a loft of them would make
    /// (`ring_points`) instead of the smooth outline, so a waistband can hug a lofted torso
    /// exactly. `usize::MAX`: none.
    pub poly_from: usize,
}

/// Point at angle `a` on the polygon `ring_points(ring, sides)` makes (between its corners
/// linearly), for garments that must match a loft exactly.
pub fn ring_point_poly(ring: &Ring, a: f32, sides: usize) -> Vert {
    let pts = ring_points(ring, sides);
    let step = core::f32::consts::TAU / sides as f32;
    // Corner k sits at (k + 0.5) * step.
    let x = (a / step - 0.5).rem_euclid(sides as f32);
    let k = (x.floor() as usize) % sides;
    let t = x - x.floor();
    let (p, q) = (pts[k], pts[(k + 1) % sides]);
    Vert { p: p.p.lerp(q.p, t), skin: if t < 0.5 { p.skin } else { q.skin } }
}

pub fn shell(mesh: &mut MeshData, rings: &[Ring], sh: &Shell) {
    let n = sh.samples;
    let closed = sh.gaps.is_empty();
    let tc = if closed { 0 } else { sh.trim_cols };
    let angle = |i: usize, j: usize| -> f32 {
        let g = if closed { 0.0 } else { sh.gaps[i] };
        let span = core::f32::consts::TAU - 2.0 * g;
        if tc == 0 {
            return g + span * j as f32 / n as f32;
        }
        // Narrow trim columns at both ends, even columns in between.
        let tw = sh.trim_width.min(span / (n as f32));
        let body = (span - 2.0 * tw * tc as f32) / (n - 2 * tc) as f32;
        let j = j as f32;
        let tcf = tc as f32;
        if j <= tcf {
            g + j * tw
        } else if j >= n as f32 - tcf {
            g + span - (n as f32 - j) * tw
        } else {
            g + tcf * tw + (j - tcf) * body
        }
    };
    let inner_rings = inflate(rings, -sh.thickness);
    let at = |ring: &Ring, i: usize, j: usize| -> Vert {
        let a = angle(i, j);
        let mut v = if i >= sh.poly_from { ring_point_poly(ring, a, 8) } else { ring_point_at(ring, a) };
        if i == 0 {
            let c = libm::cosf(a).max(0.0);
            v.p -= (ring.u.cross(ring.v)).normalize() * sh.front_drop * c * c;
        }
        v
    };
    let outer: Vec<Vec<Vert>> = (0..rings.len()).map(|i| (0..=n).map(|j| at(&rings[i], i, j)).collect()).collect();
    let inner: Vec<Vec<Vert>> = (0..rings.len()).map(|i| (0..=n).map(|j| at(&inner_rings[i], i, j)).collect()).collect();
    let bands = rings.len() - 1;
    let kept = |i: isize, j: isize| -> bool {
        if i < 0 || i >= bands as isize {
            return false;
        }
        let j = if closed { j.rem_euclid(n as isize) } else { j };
        if j < 0 || j >= n as isize {
            return false;
        }
        let (i, j) = (i as usize, j as usize);
        (sh.keep)(i, 0.5 * (angle(i, j) + angle(i, j + 1)) )
    };
    for i in 0..bands {
        for j in 0..n {
            if !kept(i as isize, j as isize) {
                continue;
            }
            let (ii, jj) = (i as isize, j as isize);
            let trim = !closed && (j < sh.trim_cols || j + sh.trim_cols >= n);
            let slot = if trim { sh.edge_slot } else { rings[i].slot };
            let (k, k1) = (j, j + 1);
            mesh.quad(outer[i][k], outer[i][k1], outer[i + 1][k1], outer[i + 1][k], slot);
            mesh.quad(inner[i][k1], inner[i][k], inner[i + 1][k], inner[i + 1][k1], sh.inner_slot);
            let e = sh.edge_slot;
            if !kept(ii, jj - 1) {
                mesh.quad(inner[i][k], outer[i][k], outer[i + 1][k], inner[i + 1][k], e);
            }
            if !kept(ii, jj + 1) {
                mesh.quad(outer[i][k1], inner[i][k1], inner[i + 1][k1], outer[i + 1][k1], e);
            }
            if !kept(ii - 1, jj) {
                mesh.quad(outer[i][k1], outer[i][k], inner[i][k], inner[i][k1], e);
            }
            if !kept(ii + 1, jj) {
                mesh.quad(outer[i + 1][k], outer[i + 1][k1], inner[i + 1][k1], inner[i + 1][k], e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every loft must face outward, whichever direction its rings are listed in.
    #[test]
    fn lofts_face_outward_both_directions() {
        for down in [false, true] {
            let (u, v) = frame(Vec3::Y, Vec3::Z);
            let ring = |y: f32| Ring { center: Vec3::Y * y, u, v, r: Vec2::splat(1.0), square: 0.0, skin: Skin::one(0), side_skin: None, slot: ColorSlot::Skin };
            let rings = if down { [ring(1.0), ring(0.0)] } else { [ring(0.0), ring(1.0)] };
            let mut m = MeshData::default();
            loft(&mut m, &rings, 8, false, false);
            for (p, n) in m.positions.iter().zip(&m.normals) {
                let radial = Vec3::new(p[0], 0.0, p[2]);
                assert!(radial.dot(Vec3::from_array(*n)) > 0.0, "inward face (down={down})");
            }
        }
    }
}
