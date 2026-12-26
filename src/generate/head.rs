//! Head: a lofted skull with blocky face features, plus hair, beards and hats that are placed on
//! a simple head ellipsoid ("scalp") derived from the same measurements.

use bevy::math::{Vec2, Vec3};

use super::lerp;
use crate::mesh::{frame, loft, loft_inside, loft_panel, shell, MeshData, Ring, Shell, Skin, Vert};
use crate::palette::ColorSlot as C;
use crate::random::Rng;
use crate::recipe::{BeardStyle, BrowStyle, EarStyle, EyeStyle, Eyewear, HairStyle, HatStyle, HeadShape, MouthStyle, NoseStyle, Recipe};
use crate::rig::{Bone, Skeleton};

const SIDES: usize = 8;
const SQUARE: f32 = 0.55;
const PI: f32 = core::f32::consts::PI;
const EYE_SCALE: f32 = 1.09;
const EYE_TALL: f32 = 1.28;

#[derive(Clone, Copy)]
struct Row {
    dy: f32,
    hw: f32,
    hd: f32,
    z: f32,
}

/// How a head shape scales the skull rows (bottom to top).
#[derive(Clone, Copy)]
struct ShapeScale {
    width: [f32; 6],
    depth: f32,
    tall: f32,
}

impl ShapeScale {
    fn of(shape: HeadShape) -> Self {
        let (width, depth, tall) = match shape {
            HeadShape::Classic => ([1.0; 6], 1.0, 1.0),
            HeadShape::Round => ([1.24, 1.18, 1.12, 1.11, 1.08, 1.16], 1.02, 0.89),
            HeadShape::Square => ([1.72, 1.32, 1.07, 1.03, 1.05, 1.2], 1.0, 0.95),
            HeadShape::Long => ([0.92, 0.91, 0.91, 0.92, 0.94, 0.95], 0.98, 1.16),
            HeadShape::Heart => ([0.62, 0.8, 1.02, 1.1, 1.14, 1.14], 1.0, 1.0),
        };
        Self { width, depth, tall }
    }

    /// Width factor where hats sit.
    fn crown(&self) -> f32 {
        self.width[3].max(self.width[4])
    }
}

/// Shared head measurements (bind pose, model space).
struct HeadFrame {
    ph: Vec3,
    /// Eye height.
    e: f32,
    /// Head scale.
    hs: f32,
    rows: [Row; 6],
    shape: ShapeScale,
    skin: Skin,
    /// Skull ring centers and corners (bind pose), cached for `section`.
    corners: [(Vec3, [Vec3; SIDES]); 6],
}

impl HeadFrame {
    fn new(ph: Vec3, e: f32, hs: f32, rows: [Row; 6], shape: ShapeScale, skin: Skin) -> Self {
        let mut hf = HeadFrame { ph, e, hs, rows, shape, skin, corners: [(Vec3::ZERO, [Vec3::ZERO; SIDES]); 6] };
        for i in 0..6 {
            let ring = hf.ring(i, 0.0, C::Skin);
            let pts = crate::mesh::ring_points(&ring, SIDES);
            hf.corners[i] = (ring.center, core::array::from_fn(|k| pts[k].p));
        }
        hf
    }

    fn ring(&self, i: usize, grow: f32, slot: C) -> Ring {
        let r = self.rows[i];
        let (u, v) = frame(Vec3::Y, Vec3::Z);
        Ring {
            center: Vec3::new(self.ph.x, self.e + r.dy * self.hs, self.ph.z + r.z * self.hs),
            u,
            v,
            r: Vec2::new(r.hd + grow, r.hw + grow) * self.hs,
            square: SQUARE,
            skin: self.skin,
            side_skin: None,
            slot,
        }
    }

    fn ellipsoid(&self) -> (Vec3, Vec3) {
        let c = Vec3::new(self.ph.x, self.e + 0.035 * self.shape.tall * self.hs, self.ph.z - 0.004 * self.hs);
        (c, Vec3::new(0.114 * self.shape.crown(), 0.13 * self.shape.tall, 0.128 * self.shape.depth) * self.hs)
    }

    /// Point on the scalp. `az`: 0 = front, +PI/2 = character's left. `polar`: 0 = top.
    /// Cast from the ellipsoid center against the real (lofted, boxy) skull, inflated by `off`,
    /// so hair and hats never cut through the skull's corners.
    fn scalp(&self, az: f32, polar: f32, off: f32) -> Vec3 {
        let (c, r) = self.ellipsoid();
        let d = Vec3::new(libm::sinf(polar) * libm::sinf(az), libm::cosf(polar), libm::sinf(polar) * libm::cosf(az));
        let pad = off.max(0.0) * self.hs;
        let (mut lo, mut hi) = (0.0f32, r.max_element() * 2.0);
        for _ in 0..18 {
            let mid = 0.5 * (lo + hi);
            if self.inside(c + d * mid, pad) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        c + d * hi
    }

    fn ring_y(&self, i: usize) -> f32 {
        self.e + self.rows[i].dy * self.hs
    }

    /// Skull cross-section at height `y` (clamped to the skull): center, corner offsets in XZ and
    /// the polygon's winding sign. The loft blends neighbouring rings linearly, so this is exact.
    fn section(&self, y: f32) -> (Vec3, Vec<Vec2>, f32) {
        let y = y.clamp(self.ring_y(0), self.ring_y(5));
        let i = (0..5).find(|&i| y <= self.ring_y(i + 1)).unwrap_or(4);
        let t = ((y - self.ring_y(i)) / (self.ring_y(i + 1) - self.ring_y(i))).clamp(0.0, 1.0);
        let ((ca, ra), (cb, rb)) = (&self.corners[i], &self.corners[i + 1]);
        let center = ca.lerp(*cb, t);
        let pts: Vec<Vec2> = (0..SIDES)
            .map(|k| {
                let q = ra[k].lerp(rb[k], t) - center;
                Vec2::new(q.x, q.z)
            })
            .collect();
        let area: f32 = (0..SIDES).map(|k| pts[k].perp_dot(pts[(k + 1) % SIDES])).sum();
        (center, pts, area.signum())
    }

    /// Half width of the flat front of the skull at height `y` (model space): the face is flat
    /// up to the corner of the front facet and curves away beyond it.
    fn front_half_width(&self, y: f32) -> f32 {
        let (_, pts, _) = self.section(y);
        let mut corners: Vec<Vec2> = pts.iter().copied().filter(|p| p.y > 0.0).collect();
        corners.sort_by(|a, b| b.y.total_cmp(&a.y));
        match corners.as_slice() {
            [first, second, ..] => first.x.abs().min(second.x.abs()),
            _ => 0.0,
        }
    }

    /// Inward edge normals and offsets of a section polygon: inside where `n · q >= d`.
    fn edges(pts: &[Vec2], sign: f32) -> impl Iterator<Item = (Vec2, f32)> + '_ {
        (0..pts.len()).map(move |k| {
            let e0 = pts[k];
            let edge = pts[(k + 1) % pts.len()] - e0;
            let n = Vec2::new(-edge.y, edge.x) * sign / edge.length();
            (n, n.dot(e0))
        })
    }

    /// Whether `p` is inside the skull loft grown by `pad`.
    fn inside(&self, p: Vec3, pad: f32) -> bool {
        if p.y > self.ring_y(5) + pad || p.y < self.ring_y(0) - pad {
            return false;
        }
        let (center, pts, sign) = self.section(p.y);
        let q = Vec2::new(p.x - center.x, p.z - center.z);
        Self::edges(&pts, sign).all(|(n, d)| n.dot(q) >= d - pad)
    }

    /// Point on the skull grown sideways by `pad`, at height `y` and azimuth `az` (horizontal cast).
    fn shell(&self, az: f32, y: f32, pad: f32) -> Vec3 {
        let (center, pts, sign) = self.section(y);
        let dir = Vec2::new(libm::sinf(az), libm::cosf(az));
        let t = Self::edges(&pts, sign)
            .filter(|(n, _)| n.dot(dir) < -1e-6)
            .map(|(n, d)| (d - pad) / n.dot(dir))
            .fold(f32::INFINITY, f32::min);
        Vec3::new(center.x + dir.x * t, y, center.z + dir.y * t)
    }

    fn normal(&self, p: Vec3) -> Vec3 {
        let (c, r) = self.ellipsoid();
        ((p - c) / (r * r)).normalize()
    }

    /// Tangent pointing "down" the scalp (towards larger polar angle).
    fn down(&self, az: f32, polar: f32) -> Vec3 {
        (self.scalp(az, polar + 0.02, 0.0) - self.scalp(az, polar - 0.02, 0.0)).normalize()
    }

    /// Tangent pointing towards larger azimuth.
    fn around(&self, az: f32, polar: f32) -> Vec3 {
        (self.scalp(az + 0.02, polar, 0.0) - self.scalp(az - 0.02, polar, 0.0)).normalize()
    }
}

fn front_factor() -> f32 {
    lerp(libm::cosf(PI / SIDES as f32), 1.0, SQUARE)
}

pub fn build(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe) -> super::FaceLandmarks {
    let p = super::proportions(r);
    let hp = &r.head;
    let m = r.body.masculinity.f();
    let hs = p.scale * lerp(0.92, 1.12, r.body.head_size.f()) * lerp(1.03, 1.0, m);
    let head = sk.bone(Bone::Head);
    let ph = sk.world_pos[head];
    let e = ph.y + 0.095 * hs;
    let jw = lerp(0.7575, 1.2125, hp.jaw_width.f()) * lerp(0.84, 1.0, m);
    let rows = [
        Row { dy: -0.106 - (0.009 + (hp.chin.f() - 0.5) * 0.0288), hw: 0.058 * jw * lerp(0.85, 1.0, m), hd: 0.06, z: 0.04 },
        Row { dy: -0.064, hw: 0.097 * jw + hp.cheeks.c() * 0.0105, hd: 0.099, z: 0.018 },
        Row { dy: -0.02, hw: 0.112 + hp.cheeks.c() * 0.0168, hd: 0.114, z: 0.008 },
        Row { dy: 0.045, hw: 0.11, hd: 0.117, z: 0.0 },
        Row { dy: 0.112, hw: 0.097, hd: 0.106, z: -0.01 },
        Row { dy: 0.158, hw: 0.052, hd: 0.06, z: -0.015 },
    ];
    let shape = ShapeScale::of(hp.head_shape);
    let rows = std::array::from_fn(|index| {
        let row: Row = rows[index];
        Row { dy: row.dy * shape.tall, hw: row.hw * shape.width[index], hd: row.hd * shape.depth, z: row.z }
    });
    let hf = HeadFrame::new(ph, e, hs, rows, shape, Skin::one(head));

    let rings: Vec<Ring> = (0..6).map(|i| hf.ring(i, 0.0, C::Skin)).collect();
    loft(mesh, &rings, SIDES, true, true);
    let landmarks = face(mesh, &hf, r);
    eyewear(mesh, &hf, r, &landmarks);
    let hat = r.outfit.hat;
    if hat != HatStyle::Hood {
        hair(mesh, &hf, r, hat.covers_crown());
    }
    beard(mesh, &hf, r);
    hats(mesh, &hf, sk, r);
    landmarks
}

fn face(mesh: &mut MeshData, hf: &HeadFrame, r: &Recipe) -> super::FaceLandmarks {
    let hp = &r.head;
    let (ph, e, hs) = (hf.ph, hf.e, hf.hs);
    let rows = &hf.rows;
    let ff = front_factor();
    let face_z = |dy: f32| -> f32 {
        let lower = (0..2).find(|&row| dy < rows[row + 1].dy).unwrap_or(2);
        let (a, b) = (rows[lower], rows[lower + 1]);
        let t = ((dy - a.dy) / (b.dy - a.dy)).clamp(-0.5, 1.5);
        ph.z + lerp(a.z + a.hd * ff, b.z + b.hd * ff, t) * hs
    };
    let sk1 = hf.skin;
    let at = |x: f32, dy: f32, dz: f32| Vert { p: Vec3::new(ph.x + x * hs, e + dy * hs, face_z(dy) + dz * hs), skin: sk1 };

    let spacing = lerp(0.036, 0.05, hp.eye_spacing.f());
    let m = r.body.masculinity.f();
    let ey = hp.eye_height.c() * 0.012;
    let es = (1.0 + hp.eye_size.c() * 0.28) * EYE_SCALE;
    let mut lm = super::FaceLandmarks { head_scale: hs, ..Default::default() };
    // The widest eye must stay on the flat front of the face, or its outer end floats in front of
    // the skull where the facet turns away.
    let eye_reach = 0.016 * es - 0.004;
    let flat = hf.front_half_width(e + ey * hs) / hs;
    let spacing = if flat > eye_reach { spacing.min(flat - eye_reach) } else { spacing };
    for sx in [-1.0f32, 1.0] {
        let cx = sx * spacing;
        // Eyes, almost flush with the face; tilt lifts the outer corners.
        let tilt = hp.eye_tilt.c() * 0.36 + if hp.eye_style == EyeStyle::Almond { 0.12 } else { 0.0 };
        let ax = Vec3::new(sx * libm::cosf(tilt), libm::sinf(tilt), 0.0);
        let ay = Vec3::new(-sx * libm::sinf(tilt), libm::cosf(tilt), 0.0);
        let c = at(cx, ey, -0.002).p;
        let eye = |mesh: &mut MeshData, off: Vec3, w: f32, h: f32, d: f32, slot: C| {
            obox(mesh, c + (ax * off.x + ay * off.y * es * EYE_TALL + Vec3::Z * off.z) * hs, ax * w * es * hs, ay * h * es * EYE_TALL * hs, Vec3::Z * d * hs, sk1, slot);
        };
        let slit_h = lerp(0.0085, 0.0065, m);
        lm.eyes[if sx > 0.0 { 0 } else { 1 }] = c;
        lm.eye_tilt = tilt;
        let patched = sx > 0.0 && r.outfit.eyewear == Eyewear::EyePatch;
        let (hw, hh) = match hp.eye_style {
            EyeStyle::Slit | EyeStyle::Lashes => (0.0145, slit_h),
            EyeStyle::Round => (0.0135, 0.0105),
            EyeStyle::Almond => (0.016, 0.0068),
            EyeStyle::Sleepy => (0.014, 0.009),
            EyeStyle::Wide => (0.0135, 0.0132),
            EyeStyle::Happy => (0.0145, 0.0062),
            EyeStyle::Angry => (0.014, 0.009),
        };
        lm.eye_half = Vec2::new(hw, hh * EYE_TALL) * es * hs;
        match hp.eye_style {
            _ if patched => {}
            EyeStyle::Slit => {
                eye(mesh, Vec3::ZERO, 0.0145, slit_h, 0.004, C::EyeWhite);
                eye(mesh, Vec3::new(0.0, 0.0, 0.0015), 0.0072, slit_h, 0.004, C::Eyes);
            }
            EyeStyle::Lashes => {
                eye(mesh, Vec3::ZERO, 0.0145, slit_h, 0.004, C::EyeWhite);
                eye(mesh, Vec3::new(0.0, 0.0, 0.0015), 0.0072, slit_h, 0.004, C::Eyes);
                // A lash flick at the outer corner.
                let corner = c + (ax * 0.0145 * es + ay * 0.004 * es * EYE_TALL) * hs;
                let fl = Vec3::new(sx * 0.6, 0.8, 0.0);
                obox(mesh, corner + fl * 0.004 * hs, fl * 0.0045 * hs, Vec3::new(-0.8 * sx, 0.6, 0.0) * 0.0016 * hs, Vec3::Z * 0.003 * hs, sk1, C::Eyes);
            }
            EyeStyle::Round => {
                eye(mesh, Vec3::ZERO, 0.0135, 0.0105, 0.004, C::EyeWhite);
                eye(mesh, Vec3::new(0.0, 0.0, 0.0015), 0.0072, 0.0085, 0.004, C::Eyes);
            }
            EyeStyle::Almond => {
                eye(mesh, Vec3::ZERO, 0.016, 0.0068, 0.004, C::EyeWhite);
                eye(mesh, Vec3::new(0.0, 0.0, 0.0015), 0.0062, 0.0066, 0.004, C::Eyes);
            }
            EyeStyle::Sleepy => {
                eye(mesh, Vec3::ZERO, 0.014, 0.009, 0.004, C::EyeWhite);
                eye(mesh, Vec3::new(0.0, -0.0015, 0.0015), 0.0068, 0.0068, 0.004, C::Eyes);
                // Heavy upper lid.
                eye(mesh, Vec3::new(0.0, 0.0055, 0.0028), 0.0147, 0.0048, 0.0045, C::Skin);
            }
            EyeStyle::Wide => {
                eye(mesh, Vec3::ZERO, 0.0135, 0.0132, 0.004, C::EyeWhite);
                eye(mesh, Vec3::new(0.0, 0.0, 0.0015), 0.0058, 0.0066, 0.004, C::Eyes);
            }
            EyeStyle::Happy => {
                // Closed: an upwards arc.
                let arc: Vec<(Vec3, f32)> = (0..7)
                    .map(|i| {
                        let t = i as f32 / 3.0 - 1.0;
                        (c + (ax * t * 0.0145 * es + ay * (0.0075 * (1.0 - t * t) - 0.003)) * hs, (0.0034 - 0.0012 * t * t) * es * hs)
                    })
                    .collect();
                strip(mesh, &arc, 0.0045 * hs, sk1, C::Eyes);
            }
            EyeStyle::Angry => {
                eye(mesh, Vec3::ZERO, 0.014, 0.009, 0.004, C::EyeWhite);
                eye(mesh, Vec3::new(0.0, -0.0012, 0.0015), 0.0066, 0.0072, 0.004, C::Eyes);
                // A lid slanting down towards the nose.
                let along = (ax + ay * 0.42).normalize();
                let across = (ay - ax * 0.42).normalize();
                obox(mesh, c + (ay * 0.012 * es + Vec3::Z * 0.0028) * hs, along * 0.0158 * es * hs, across * 0.0072 * es * hs, Vec3::Z * 0.0045 * hs, sk1, C::Skin);
            }
        }

        // Brows: bars over the eyes, shaped by style; tilt lowers the inner ends.
        brow(mesh, hp.brow_style, sx, cx, ey, m, hs, hp, &|x, dy| at(x, dy, -0.002));
    }

    nose(mesh, hp, hs, &at, Vec3::new(ph.x, e, ph.z));

    // Mouth (pushed out a little when a beard covers the area).
    let beard_off = match r.beard.style {
        BeardStyle::Full => 0.012,
        BeardStyle::Short | BeardStyle::Goatee => 0.009,
        BeardStyle::Chinstrap => 0.006,
        BeardStyle::Stubble => 0.004,
        BeardStyle::None | BeardStyle::Sideburns | BeardStyle::Mustache | BeardStyle::Handlebar => 0.0,
    };
    let mw = 0.0252 * (1.0 + hp.mouth_width.c() * 0.3);
    let lh = 0.006075 * (1.0 + hp.lips.c() * 0.6);
    let mouth_dy = -0.072 * hf.shape.tall;
    // Like the eyes, a wide mouth must not float off a narrow jaw.
    let widest = hf.front_half_width(e + (mouth_dy - 0.004) * hs) / hs + 0.003;
    let widen = match hp.mouth_style {
        MouthStyle::OpenGrin => 1.1,
        MouthStyle::Smile => 1.05,
        _ => 1.0,
    };
    let mw = mw.min(widest / widen);
    let n = 7;
    let z = -0.004 + beard_off;
    let mouth: Vec<(Vec3, f32)> = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32 * 2.0 - 1.0;
            let (y, th, w, dz) = match hp.mouth_style {
                MouthStyle::Neutral => (0.0, lh * (1.0 - 0.3 * t * t), mw, 0.0),
                MouthStyle::Smile => (0.006 * t * t - 0.002, lh * (1.0 - 0.4 * t * t), mw * 1.05, 0.0),
                MouthStyle::Frown => (-0.005 * t * t + 0.002, lh * (1.0 - 0.4 * t * t), mw, 0.0),
                MouthStyle::Smirk => (0.007 * t.max(0.0).powi(2) - 0.001 * t, lh * (1.0 - 0.35 * t * t), mw, 0.0),
                MouthStyle::Pout => (0.0, lh * 1.5 * (1.0 - 0.5 * t * t), mw * 0.75, 0.002),
                MouthStyle::OpenGrin | MouthStyle::Surprised | MouthStyle::TongueOut => (0.0, 0.0, mw, 0.0),
            };
            let x = t * w;
            (at(x, mouth_dy + y * 1.8, z + dz).p, th * hs)
        })
        .collect();
    if matches!(hp.mouth_style, MouthStyle::OpenGrin | MouthStyle::Surprised | MouthStyle::TongueOut) {
        open_mouth(mesh, hp.mouth_style, mw * widen, lh, hs, sk1, &|x, dy, dz| at(x, mouth_dy + dy, z + dz).p);
    } else {
        strip(mesh, &mouth, 0.005 * hs, sk1, C::Lips);
    }
    lm.mouth = at(0.0, mouth_dy, 0.0).p;
    lm.mouth_half_width = mw * hs;
    lm.forehead = at(0.0, 0.068 * hf.shape.tall, 0.0).p;
    let (cheek_x, cheek_y) = (0.052 * hf.shape.width[2], -0.03 * hf.shape.tall);
    lm.cheeks = [at(cheek_x, cheek_y, 0.0).p, at(-cheek_x, cheek_y, 0.0).p];
    lm.chin = at(0.0, -0.1 * hf.shape.tall, 0.0).p;

    // Ears: small wedges; pointed and elf ears grow a tip up and back.
    let ez = 1.0 + hp.ear_size.c() * 0.405;
    for sx in [-1.0f32, 1.0] {
        // The base sits inside the head (the skull's side curves in towards the back), so the
        // ear grows out of it with no gap; the outward offsets make up for the inset.
        let inset = 0.012;
        let base = Vec3::new(ph.x + sx * (rows[2].hw * 0.97 - inset) * hs, e - 0.012 * hs, ph.z - 0.012 * hs);
        let v = |dx: f32, dy: f32, dz: f32| Vert { p: base + Vec3::new(sx * dx * hs, dy * hs * ez, dz * hs * ez), skin: sk1 };
        let w = |dx: f32| inset + dx * ez;
        let (t, o) = match hp.ear_style {
            EarStyle::Round => (v(w(0.0), 0.03, 0.0), v(w(0.018), 0.012, -0.008)),
            EarStyle::Pointed => (v(w(0.008), 0.055, -0.02), v(w(0.02), 0.018, -0.01)),
            EarStyle::Elf => (v(w(0.016), 0.085, -0.045), v(w(0.022), 0.025, -0.014)),
        };
        let (b, f, k) = (v(0.0, -0.025, 0.008), v(0.0, 0.0, 0.02), v(0.0, 0.0, -0.02));
        let c = base - Vec3::X * sx * 0.02;
        for (a, bb, cc) in [(t, f, o), (f, b, o), (b, k, o), (k, t, o)] {
            tri_away(mesh, a, bb, cc, c, C::SkinShade);
        }
        // Closed towards the head too, in case the skull curves away from the ear's base.
        let out = base + Vec3::X * sx;
        tri_away(mesh, t, f, b, out, C::SkinShade);
        tri_away(mesh, t, b, k, out, C::SkinShade);
    }
    lm
}

#[allow(clippy::too_many_arguments)]
fn brow(mesh: &mut MeshData, style: BrowStyle, sx: f32, cx: f32, ey: f32, m: f32, hs: f32, hp: &crate::recipe::HeadParams, at: &dyn Fn(f32, f32) -> Vert) {
    let bt = lerp(0.0035, 0.008, hp.brow_thickness.f()) * lerp(0.8, 1.1, m) * 1.3;
    let by = 0.0322 + hp.brow_height.c() * 0.012 + ey * 0.5;
    let lift = 0.004 + hp.brow_tilt.c() * 0.0174;
    let w = if style == BrowStyle::Bushy { 0.027 } else { 0.024 } * 1.025;
    let n = 6;
    let pts: Vec<(Vec3, f32)> = (0..n)
        .map(|i| {
            // t: inner end (0) to outer end (1).
            let t = i as f32 / (n - 1) as f32;
            let arc = libm::sinf(PI * t);
            let (y, th) = match style {
                BrowStyle::Straight => (0.0, bt),
                BrowStyle::Arched => (0.006 * arc, bt * (1.0 - 0.35 * t)),
                BrowStyle::Angled => (0.008 * (t / 0.65).min((1.0 - t) / 0.35), bt * (1.0 - 0.3 * t)),
                BrowStyle::Tapered => (0.002 * arc, bt * 1.3 * (1.0 - 0.7 * t)),
                BrowStyle::Bushy => (0.001 * arc, bt * 1.8),
                BrowStyle::Thin => (0.003 * arc, bt * 0.45),
                BrowStyle::Unibrow => (0.0, bt * 1.2),
            };
            let inner = if style == BrowStyle::Unibrow { 0.0 } else { cx * 1.05 - sx * w };
            let outer = cx * 1.05 + sx * w;
            let x = lerp(inner, outer, t);
            let p = at(x, by + lift * t + y).p;
            (p, th * 0.5 * hs)
        })
        .collect();
    let depth = if style == BrowStyle::Bushy { 0.006 } else { 0.004 };
    strip(mesh, &pts, depth * hs, at(0.0, 0.0).skin, C::Hair);
}

fn nose(mesh: &mut MeshData, hp: &crate::recipe::HeadParams, hs: f32, at: &dyn Fn(f32, f32, f32) -> Vert, inside: Vec3) {
    let ns = lerp(0.75, 1.2, hp.nose_size.f()) * 1.125;
    let nw = 1.0 + hp.nose_width.c() * 0.35;
    let nl = 1.0 + hp.nose_length.c() * 0.3;
    let ty = 0.01;
    let (p, w, l) = (0.022 * ns, 0.017 * ns * nw, 0.055 * nl);
    // (width, length, tip lift, tip projection, bridge position 0..1, bridge projection)
    let (w, l, lift, tip_p, bt, bridge_p) = match hp.nose_style {
        NoseStyle::Wedge => (w, l, 0.005, p, 0.5, p * 0.5),
        NoseStyle::Button => (w * 0.9, l * 0.75, 0.008, p * 0.7, 0.5, p * 0.3),
        NoseStyle::Hooked => (w, l, 0.0, p * 0.9, 0.45, p * 0.85),
        NoseStyle::Broad => (w * 1.45, l, 0.006, p * 0.8, 0.5, p * 0.35),
        NoseStyle::Pointed => (w * 0.8, l, 0.004, p * 1.35, 0.5, p * 0.55),
        NoseStyle::Snub => (w, l * 0.8, 0.016, p * 0.85, 0.5, p * 0.25),
    };
    let base_y = ty - l;
    let top = at(0.0, ty, -0.003);
    let bl = at(-w, base_y, -0.003);
    let br = at(w, base_y, -0.003);
    let tip = at(0.0, base_y + lift, tip_p);
    let bridge = at(0.0, lerp(ty, base_y + lift, bt), bridge_p);
    for (a, b, c) in [(top, bl, bridge), (top, bridge, br), (bridge, bl, tip), (bridge, tip, br), (bl, br, tip)] {
        tri_away(mesh, a, b, c, inside, C::Skin);
    }
    let unit = hs;
    match hp.nose_style {
        NoseStyle::Button => block(mesh, tip.p - Vec3::Z * 0.004 * unit, Vec3::splat(0.009 * ns) * unit, tip.skin, C::Skin),
        NoseStyle::Broad => {
            for sx in [-1.0f32, 1.0] {
                block(mesh, at(sx * w * 0.8, base_y + 0.006, 0.004).p, Vec3::new(0.007, 0.006, 0.006) * ns * unit, tip.skin, C::Skin);
            }
        }
        _ => {}
    }
}

/// A bar through `pts` (centers with half heights), `depth` half-deep along Z: brows and mouths.
fn strip(mesh: &mut MeshData, pts: &[(Vec3, f32)], depth: f32, skin: Skin, slot: C) {
    let edges: Vec<(Vec3, Vec3)> = pts.iter().map(|&(p, h)| (p + Vec3::Y * h, p - Vec3::Y * h)).collect();
    band(mesh, &edges, depth, skin, slot);
}

/// Like [`strip`], from (top, bottom) points, so tall bars can follow a sloping surface.
fn band(mesh: &mut MeshData, edges: &[(Vec3, Vec3)], depth: f32, skin: Skin, slot: C) {
    let d = Vec3::Z * depth;
    let corners: Vec<[Vert; 4]> = edges
        .iter()
        .map(|&(top, bottom)| {
            let v = |q: Vec3| Vert { p: q, skin };
            // front-top, front-bottom, back-top, back-bottom
            [v(top + d), v(bottom + d), v(top - d), v(bottom - d)]
        })
        .collect();
    let center = |index: usize| (edges[index].0 + edges[index].1) * 0.5;
    for i in 0..edges.len() - 1 {
        let (a, b) = (&corners[i], &corners[i + 1]);
        quad_out(mesh, a[1], b[1], b[0], a[0], Vec3::Z, slot);
        quad_out(mesh, a[3], b[3], b[2], a[2], Vec3::NEG_Z, slot);
        quad_out(mesh, a[0], b[0], b[2], a[2], Vec3::Y, slot);
        quad_out(mesh, a[1], b[1], b[3], a[3], Vec3::NEG_Y, slot);
    }
    let n = edges.len() - 1;
    for (i, out) in [(0, center(0) - center(1)), (n, center(n) - center(n - 1))] {
        let c = &corners[i];
        quad_out(mesh, c[0], c[1], c[3], c[2], out, slot);
    }
}

/// Grin with teeth, round surprised mouth, or tongue out. `at(x, dy, dz)` is relative to the mouth.
fn open_mouth(mesh: &mut MeshData, style: MouthStyle, half_width: f32, lip_height: f32, hs: f32, skin: Skin, at: &dyn Fn(f32, f32, f32) -> Vec3) {
    let edges = |t: f32| -> (f32, f32) {
        let smile = 0.0108 * t * t - 0.0036;
        let open = 1.0 - t * t;
        match style {
            MouthStyle::Surprised => {
                let half = 0.0115 * libm::sqrtf(1.0 - 0.9 * t * t);
                (half - 0.002, -half - 0.002)
            }
            MouthStyle::TongueOut => (smile + 0.001, smile - 0.001 - 0.007 * open - lip_height * 0.3),
            _ => (smile + 0.002, smile - 0.016 * open - lip_height * 0.4),
        }
    };
    let width = if style == MouthStyle::Surprised { half_width * 0.55 } else { half_width };
    let points = |reach: f32, height: &dyn Fn(f32) -> (f32, f32), dz: f32| -> Vec<(Vec3, Vec3)> {
        (0..7)
            .map(|i| {
                let t = (i as f32 / 3.0 - 1.0) * reach;
                let (top, bottom) = height(t);
                (at(t * width, top, dz), at(t * width, bottom, dz))
            })
            .collect()
    };
    let depth = 0.005 * hs;
    band(mesh, &points(1.0, &edges, 0.0), depth, skin, C::MouthInside);
    let lip = lip_height * 0.55;
    for upper in [true, false] {
        let line = |t: f32| {
            let (top, bottom) = edges(t);
            let y = if upper { top } else { bottom };
            (y + lip, y - lip)
        };
        band(mesh, &points(1.0, &line, 0.001), depth, skin, C::Lips);
    }
    if style == MouthStyle::OpenGrin {
        let teeth = |t: f32| {
            let top = edges(t).0 - lip * 0.6;
            (top, top - 0.0055)
        };
        band(mesh, &points(0.78, &teeth, 0.0016), depth, skin, C::EyeWhite);
    }
    if style == MouthStyle::TongueOut {
        let tongue = |t: f32| {
            let top = edges(0.0).1 + 0.004;
            (top, top - 0.021 * (1.0 - 2.4 * t * t).max(0.5))
        };
        band(mesh, &points(0.5, &tongue, 0.003), depth, skin, C::Lips);
    }
}

/// Glasses or an eye patch, placed from the eyes.
fn eyewear(mesh: &mut MeshData, hf: &HeadFrame, r: &Recipe, face: &super::FaceLandmarks) {
    let style = r.outfit.eyewear;
    if style == Eyewear::None {
        return;
    }
    let (hs, skin, slot) = (hf.hs, hf.skin, C::Eyewear);
    let front = |eye: Vec3| eye + Vec3::Z * 0.0115 * hs;
    let thick = 0.0024 * hs;
    let bar = |mesh: &mut MeshData, from: Vec3, to: Vec3| {
        let along = (to - from) * 0.5;
        let side = along.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::Z);
        let up = side.cross(along).normalize();
        // Overlap at the joints.
        obox(mesh, (from + to) * 0.5, along + along.normalize() * thick * 0.6, up * thick, side * thick, skin, slot);
    };
    // A point just off the head, `height` above the eyes.
    let head_point = |az: f32, height: f32| hf.shell(az, hf.e + height * hs, 0.006 * hs);
    if style == Eyewear::EyePatch {
        let radius = (face.eye_half.x * 1.15).max(face.eye_half.y * 1.15).max(0.018 * hs);
        let center = front(face.eyes[0]);
        let (u, v) = frame(Vec3::Z, Vec3::Y);
        let disc = |dz: f32, size: f32| Ring { center: center + Vec3::Z * dz * hs, u, v, r: Vec2::splat(radius * size), square: 0.4, skin, side_skin: None, slot };
        loft(mesh, &[disc(-0.005, 1.0), disc(0.001, 0.92)], 8, true, true);
        let eye_height = (face.eyes[0].y - hf.e) / hs;
        let top = center + Vec3::new(-radius * 0.6, radius * 0.7, 0.0);
        let outer = center + Vec3::new(radius * 0.9, radius * 0.15, 0.0);
        for path in [
            vec![top, head_point(-0.45, 0.062), head_point(-PI / 2.0, 0.072), head_point(-2.4, 0.062), head_point(PI, 0.058)],
            vec![outer, head_point(PI / 2.0, eye_height + 0.012), head_point(2.4, 0.045), head_point(PI, 0.058)],
        ] {
            for pair in path.windows(2) {
                bar(mesh, pair[0], pair[1]);
            }
        }
        return;
    }
    let spacing = (face.eyes[0].x - face.eyes[1].x).abs() * 0.5;
    let half_width = (face.eye_half.x * 1.3).min(spacing - 0.004 * hs).max(0.012 * hs);
    let half_height = (face.eye_half.y * 1.3).clamp(0.0135 * hs, 0.022 * hs);
    for (eye, side) in [(face.eyes[0], 1.0f32), (face.eyes[1], -1.0)] {
        let center = front(eye);
        let corner = |x: f32, y: f32| center + Vec3::new(x * half_width, y * half_height, 0.0);
        match style {
            Eyewear::RoundGlasses => {
                let point = |step: usize| {
                    let angle = step as f32 / 10.0 * 2.0 * PI;
                    corner(libm::cosf(angle) * 1.02, libm::sinf(angle) * 1.12)
                };
                for step in 0..10 {
                    bar(mesh, point(step), point(step + 1));
                }
            }
            Eyewear::SquareGlasses => {
                let points = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
                for step in 0..4 {
                    bar(mesh, points[step], points[(step + 1) % 4]);
                }
            }
            _ => {
                obox(mesh, center, Vec3::X * half_width * 1.16, Vec3::Y * half_height * 1.1, Vec3::Z * 0.002 * hs, skin, slot);
                bar(mesh, corner(-1.2, 1.1), corner(1.2, 1.1));
            }
        }
        // Temple: from the lens back along the side of the head to the ear.
        let height = (eye.y - hf.e) / hs;
        let outer = corner(side, 0.3);
        let cheek = head_point(side * 1.15, height);
        let temple = head_point(side * PI / 2.0, height);
        let outward = |point: Vec3| Vec3::new(hf.ph.x + side * (point.x - hf.ph.x).abs().max((outer.x - hf.ph.x).abs() * 0.92), point.y, point.z);
        bar(mesh, outer, outward(cheek));
        bar(mesh, outward(cheek), temple);
        bar(mesh, temple, temple - Vec3::Z * 0.022 * hs);
    }
    let bridge = |eye: Vec3, side: f32| front(eye) + Vec3::new(-side * half_width, half_height * 0.3, 0.0);
    bar(mesh, bridge(face.eyes[0], 1.0), bridge(face.eyes[1], -1.0));
}

/// Quad wound so its normal points along `out`.
fn quad_out(mesh: &mut MeshData, a: Vert, b: Vert, c: Vert, d: Vert, out: Vec3, slot: C) {
    let n = (b.p - a.p).cross(c.p - a.p);
    if n.dot(out) >= 0.0 {
        mesh.quad(a, b, c, d, slot);
    } else {
        mesh.quad(a, d, c, b, slot);
    }
}

/// Box centered at `c` with half-extent vectors `x`, `y`, `z` (any orientation).
pub(crate) fn obox(mesh: &mut MeshData, c: Vec3, x: Vec3, y: Vec3, z: Vec3, skin: Skin, slot: C) {
    let v = |i: f32, j: f32, k: f32| Vert { p: c + x * i + y * j + z * k, skin };
    for (n, f) in [(z, [v(-1., -1., 1.), v(1., -1., 1.), v(1., 1., 1.), v(-1., 1., 1.)]), (-z, [v(-1., -1., -1.), v(1., -1., -1.), v(1., 1., -1.), v(-1., 1., -1.)]), (x, [v(1., -1., -1.), v(1., 1., -1.), v(1., 1., 1.), v(1., -1., 1.)]), (-x, [v(-1., -1., -1.), v(-1., 1., -1.), v(-1., 1., 1.), v(-1., -1., 1.)]), (y, [v(-1., 1., -1.), v(1., 1., -1.), v(1., 1., 1.), v(-1., 1., 1.)]), (-y, [v(-1., -1., -1.), v(1., -1., -1.), v(1., -1., 1.), v(-1., -1., 1.)])] {
        quad_out(mesh, f[0], f[1], f[2], f[3], n, slot);
    }
}

/// How far the hair cap stands off the skull (head units).
fn hair_off(r: &Recipe, under_hat: bool) -> f32 {
    let vol = r.hair.volume.f();
    let off = match r.hair.style {
        HairStyle::Bald => 0.0,
        HairStyle::Buzz | HairStyle::Mohawk => 0.006,
        HairStyle::Ponytail | HairStyle::Bun | HairStyle::Pigtails | HairStyle::Braid => 0.009,
        HairStyle::Spiky => 0.01 + vol * 0.006,
        HairStyle::Afro => 0.035 + vol * 0.035,
        _ => 0.01 + vol * 0.012,
    };
    // Under a hat the hair hugs the head: hats grow at least 0.014 from the skull.
    if under_hat { off.min(0.008) } else { off }
}

/// Polar angle of a crown-covering hat's lower edge: hair above it is hidden by the hat.
fn hat_rim(hat: HatStyle) -> f32 {
    match hat {
        HatStyle::Cap => 1.38,
        HatStyle::Bandana => 1.35,
        HatStyle::Helmet => 1.42,
        HatStyle::Wizard => 1.28,
        _ => 1.3,
    }
}

/// A flowing lock of hair: out from the scalp, then hanging down with a slight outward flick
/// at the end, keeping most of its width (no sharp point).
#[allow(clippy::too_many_arguments)]
fn lock(mesh: &mut MeshData, root: Vec3, n: Vec3, dir: Vec3, out_len: f32, hang: f32, width: f32, thick: f32, skin: Skin) {
    let out = (dir * 0.55 + n * 0.45) * out_len;
    let p = [
        root,
        root + out,
        root + out + Vec3::NEG_Y * hang * 0.45 + n * 0.1 * hang * 0.3,
        root + out + Vec3::NEG_Y * hang * 0.85 + n * 0.1 * hang * 0.4 + dir * 0.06 * hang,
        root + out + Vec3::NEG_Y * hang + n * 0.1 * hang + dir * 0.1 * hang,
    ];
    let scales = [(1.0, 1.0), (1.0, 0.95), (0.95, 0.85), (0.85, 0.7), (0.55, 0.4)];
    let rings: Vec<Ring> = (0..p.len())
        .map(|i| {
            let along = if i == 0 { p[1] - p[0] } else if i + 1 == p.len() { p[i] - p[i - 1] } else { p[i + 1] - p[i - 1] };
            let (u, v) = frame(along, n);
            Ring { center: p[i], u, v, r: Vec2::new(thick * scales[i].1, width * scales[i].0), square: 0.75, skin, side_skin: None, slot: C::Hair }
        })
        .collect();
    loft(mesh, &rings, 4, true, true);
}

/// A tapered hair clump: root → bend → tip, with a rectangular cross-section.
#[allow(clippy::too_many_arguments)]
fn clump(mesh: &mut MeshData, root: Vec3, seg1: Vec3, seg2: Vec3, out: Vec3, width: f32, thick: f32, skin: Skin, slot: C) {
    let pts = [root, root + seg1, root + seg1 + seg2];
    let dirs = [seg1, seg1 + seg2, seg2];
    let scales = [(1.0, 1.0), (0.85, 0.8), (0.12, 0.25)];
    let rings: Vec<Ring> = (0..3)
        .map(|i| {
            let (u, v) = frame(dirs[i], out);
            Ring { center: pts[i], u, v, r: Vec2::new(thick * scales[i].1, width * scales[i].0), square: 1.0, skin, side_skin: None, slot }
        })
        .collect();
    loft(mesh, &rings, 4, true, true);
}

/// Polar angle of the hairline for an azimuth (front high, back low).
fn hairline(az: f32, long: bool) -> f32 {
    let t = (az.abs() / PI).clamp(0.0, 1.0);
    let back = if long { 2.5 } else { 2.3 };
    if t < 0.5 { lerp(1.28, 1.78, t * 2.0) } else { lerp(1.78, back, (t - 0.5) * 2.0) }
}

fn hair(mesh: &mut MeshData, hf: &HeadFrame, r: &Recipe, under_hat: bool) {
    let h = &r.hair;
    let style = h.style;
    if style == HairStyle::Bald {
        return;
    }
    let mut rng = Rng::new(h.seed as u64 ^ 0xA11CE);
    let vol = h.volume.f();
    let len = h.length.f();
    let skin = hf.skin;
    let long = matches!(style, HairStyle::Long | HairStyle::Bob | HairStyle::Afro);
    let off = hair_off(r, under_hat);
    let rim = hat_rim(r.outfit.hat);
    // Headbands and circlets sit on the hair: fringe clumps arch over them.
    let band = matches!(r.outfit.hat, HatStyle::Headband | HatStyle::Circlet);

    // Cap: the skull grown by `off`, with rows at the skull's ring heights (so flat faces never
    // cut its corners) and 16 columns on its 8 corners and edge midpoints. Each column stops at
    // the hairline; under a hat only the band below the hat's rim remains.
    {
        let na = 16usize;
        let pad = off * hf.hs;
        let (ec, er) = hf.ellipsoid();
        let polar_y = |polar: f32| ec.y + libm::cosf(polar) * er.y;
        let y_top = hf.ring_y(5);
        // Under a hat, start just above its rim (tucked in) and stay closer to the head than the
        // hat (see `off`), so the two surfaces never coincide and z-fight.
        let top_y = if under_hat { polar_y(rim) } else { f32::INFINITY };
        // Row 0 is the flat top lifted by `pad`; then the ring heights, top to bottom.
        let heights = [y_top + pad, y_top, hf.ring_y(4), hf.ring_y(3), hf.ring_y(2), hf.ring_y(1), hf.ring_y(0)];
        let np = heights.len() - 1;
        let grid: Vec<Vec<(Vec3, Vec3)>> = (0..na)
            .map(|i| {
                let az = (i as f32 / na as f32) * 2.0 * PI - PI;
                let y_hl = polar_y(hairline(az, long));
                heights
                    .iter()
                    .enumerate()
                    .map(|(j, &h)| {
                        let y = h.max(y_hl).min(top_y.max(y_hl));
                        let outer = if j == 0 && y >= y_top { hf.shell(az, y_top, 0.0) + Vec3::Y * pad } else { hf.shell(az, y, pad) };
                        (outer, hf.shell(az, y, 0.0))
                    })
                    .collect()
            })
            .collect();
        let (c, _) = hf.ellipsoid();
        let v = |p: Vec3| Vert { p, skin };
        // Top fan (only when the crown isn't under a hat).
        if !under_hat {
            let (sc, _, _) = hf.section(y_top);
            let apex = Vec3::new(sc.x, y_top + pad, sc.z);
            for i in 0..na {
                tri_away(mesh, v(apex), v(grid[i][0].0), v(grid[(i + 1) % na][0].0), c, C::Hair);
            }
        }
        for i in 0..na {
            let i1 = (i + 1) % na;
            for j in 0..np {
                let (a, b, cc, d) = (grid[i][j].0, grid[i1][j].0, grid[i1][j + 1].0, grid[i][j + 1].0);
                tri_away(mesh, v(a), v(b), v(cc), c, C::Hair);
                tri_away(mesh, v(a), v(cc), v(d), c, C::Hair);
            }
            // Lip at the hairline (and at the top edge under a hat).
            for (j, down) in [(np, -1.0f32), (0, 1.0)] {
                if down > 0.0 && !under_hat {
                    continue;
                }
                let (a, b, cc, d) = (grid[i][j].0, grid[i1][j].0, grid[i1][j].1, grid[i][j].1);
                // Faces down at the hairline (up at the top edge), so it closes the cap when
                // seen from below.
                let away = (a + b) * 0.5 - Vec3::new(0.0, down, 0.0);
                tri_away(mesh, v(a), v(b), v(cc), away, C::Hair);
                tri_away(mesh, v(a), v(cc), v(d), away, C::Hair);
            }
        }
    }

    let hs = hf.hs;
    let add = |mesh: &mut MeshData, az: f32, polar: f32, seg_len: f32, sweep: f32, lift: f32, hang: f32, width: f32| {
        // Under a hat, clumps start below its rim so they never poke through it.
        let polar = if under_hat { polar.max(rim + 0.12) } else { polar };
        let lift = if band && az.abs() < 1.0 { lift.max(0.3) } else { lift };
        let root = hf.scalp(az, polar, off * 0.6);
        let n = hf.normal(root);
        let dir = (hf.down(az, polar) + hf.around(az, polar) * sweep).normalize();
        if hang > 0.0 {
            lock(mesh, root, n, dir, seg_len * hs * (0.5 + lift), (hang + seg_len * 0.4) * hs, width * 1.25 * hs, (0.009 + vol * 0.007) * hs, skin);
            return;
        }
        let seg1 = (dir * 0.6 + n * lift) * seg_len * hs;
        let seg2 = (dir * 0.5 - n * 0.1) * seg_len * hs;
        clump(mesh, root, seg1, seg2, n, width * 1.25 * hs, (0.008 + vol * 0.007) * hs, skin, C::Hair);
    };
    // Tails (ponytail, pigtails, braid) start low enough to clear a hat's rim.
    let tail_polar = |p: f32| if r.outfit.hat.covers_crown() { p.max(rim + 0.3) } else { p };

    match style {
        HairStyle::Short | HairStyle::Swept | HairStyle::Long => {
            if under_hat && style != HairStyle::Long {
                return;
            }
            let ring_count = 14;
            let sl = 0.06 + len * 0.05;
            for i in 0..ring_count {
                let az = (i as f32 + rng.range(-0.3, 0.3)) / ring_count as f32 * 2.0 * PI - PI;
                let front = az.abs() < 0.9;
                let sweep = match style {
                    HairStyle::Swept if front => 1.4,
                    _ => rng.range(-0.3, 0.3),
                };
                let hl = hairline(az, long);
                if long && !front {
                    add(mesh, az, hl - 0.65, 0.12, rng.range(-0.2, 0.2), 0.15 + vol * 0.1, 0.12 + len * 0.18, 0.045 + rng.range(-0.005, 0.005));
                } else if !under_hat {
                    add(mesh, az, hl - 0.6, sl * 1.15, sweep, 0.06 + vol * 0.12, 0.0, 0.042 + rng.range(-0.005, 0.005));
                }
            }
            if !under_hat {
                // Crown volume.
                for i in 0..6 {
                    let az = (i as f32 + rng.range(-0.3, 0.3)) / 6.0 * 2.0 * PI - PI;
                    let sweep = if style == HairStyle::Swept { 1.0 } else { rng.range(-0.5, 0.5) };
                    add(mesh, az, 0.5 + rng.range(-0.1, 0.1), sl * 1.3, sweep, 0.08 + vol * 0.2, 0.0, 0.055 + rng.range(-0.005, 0.005));
                }
            }
        }
        HairStyle::Ponytail => {
            let root = hf.scalp(PI, tail_polar(1.55), off);
            let n = hf.normal(root);
            lock(mesh, root, n, Vec3::NEG_Y, 0.06 * hs, (0.18 + len * 0.18) * hs, 0.034 * hs, 0.026 * hs, skin);
            // Tie.
            block(mesh, root + n * 0.012 * hs, Vec3::splat(0.016) * hs, skin, C::LeatherDark);
        }
        HairStyle::Bun if !under_hat => {
            let c = hf.scalp(PI, 0.95, off + 0.035);
            let n = hf.normal(c);
            let (u, v) = frame(n, Vec3::Y);
            let rr = 0.045 * hs * (0.8 + vol * 0.4);
            let rings = [
                Ring { center: c - n * rr * 0.9, u, v, r: Vec2::splat(rr * 0.5), square: 0.2, skin, side_skin: None, slot: C::Hair },
                Ring { center: c, u, v, r: Vec2::splat(rr), square: 0.2, skin, side_skin: None, slot: C::Hair },
                Ring { center: c + n * rr * 0.8, u, v, r: Vec2::splat(rr * 0.55), square: 0.2, skin, side_skin: None, slot: C::Hair },
            ];
            loft(mesh, &rings, 6, true, true);
        }
        HairStyle::Bob => {
            let n = 16;
            for i in 0..n {
                let az = (i as f32 + rng.range(-0.25, 0.25)) / n as f32 * 2.0 * PI - PI;
                let hl = hairline(az, true);
                let w = 0.045 + rng.range(-0.004, 0.004);
                if az.abs() > 1.0 {
                    // Sides and back hang to the jaw.
                    add(mesh, az, hl - 0.75, 0.1, rng.range(-0.15, 0.15), 0.12 + vol * 0.1, 0.05 + len * 0.07, w * 1.1);
                } else if !under_hat {
                    // Fringe over the forehead, short at the temples.
                    let fringe = az.abs() < 0.6;
                    let l = if fringe { 0.045 + len * 0.015 } else { 0.08 };
                    add(mesh, az, hl - 0.5, l, rng.range(-0.15, 0.15), 0.08 + vol * 0.06, 0.0, w);
                }
            }
            if !under_hat {
                for i in 0..6 {
                    let az = (i as f32 + rng.range(-0.3, 0.3)) / 6.0 * 2.0 * PI - PI;
                    add(mesh, az, 0.5 + rng.range(-0.1, 0.1), 0.1, rng.range(-0.4, 0.4), 0.08 + vol * 0.15, 0.0, 0.055);
                }
            }
        }
        HairStyle::Spiky if !under_hat => {
            let l = 0.045 + len * 0.06;
            for (polar, count) in [(0.2f32, 4usize), (0.6, 9), (0.95, 12)] {
                for i in 0..count {
                    let az = (i as f32 + rng.range(-0.3, 0.3) + polar) / count as f32 * 2.0 * PI - PI;
                    if polar > hairline(az, false) - 0.35 {
                        continue;
                    }
                    let root = hf.scalp(az, polar + rng.range(-0.08, 0.08), off * 0.5);
                    let n = hf.normal(root);
                    let dir = hf.down(az, polar.max(0.3));
                    let ll = l * rng.range(0.8, 1.2);
                    clump(mesh, root, (n * 0.75 + dir * 0.35) * ll * hs, (n * 0.55 + dir * 0.3) * ll * hs, hf.around(az, polar.max(0.3)), 0.032 * hs, (0.014 + vol * 0.006) * hs, skin, C::Hair);
                }
            }
        }
        HairStyle::Mohawk if !under_hat => {
            let n = 9;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32;
                // Front (az 0) over the top to the back (az PI).
                let p = lerp(-0.75, 1.55, t);
                let (az, polar) = if p < 0.0 { (0.0, -p) } else { (PI, p) };
                let root = hf.scalp(az, polar, off * 0.5);
                let n = hf.normal(root);
                let l = (0.05 + len * 0.1) * (1.0 - 0.4 * (t - 0.4).abs());
                clump(mesh, root, (n * 0.8 + Vec3::NEG_Z * 0.3) * l * hs, (n * 0.4 + Vec3::NEG_Z * 0.5) * l * hs, Vec3::X, 0.035 * hs, (0.012 + vol * 0.008) * hs, skin, C::Hair);
            }
        }
        HairStyle::Afro if !under_hat => {
            // Rough up the big round cap a little.
            for i in 0..14 {
                let az = (i as f32 + rng.range(-0.3, 0.3)) / 14.0 * 2.0 * PI - PI;
                let polar = rng.range(0.2, (hairline(az, true) - 0.3).max(0.3));
                let root = hf.scalp(az, polar, off * 0.9);
                let n = hf.normal(root);
                let a = hf.around(az, polar);
                clump(mesh, root, n * 0.025 * hs, n * 0.012 * hs, a, 0.05 * hs, 0.02 * hs, skin, C::Hair);
            }
        }
        HairStyle::Pigtails => {
            for sx in [-1.0f32, 1.0] {
                let root = hf.scalp(sx * 1.85, tail_polar(1.45), off);
                let n = hf.normal(root);
                lock(mesh, root, n, Vec3::NEG_Y, 0.055 * hs, (0.13 + len * 0.16) * hs, 0.03 * hs, 0.024 * hs, skin);
                block(mesh, root + n * 0.012 * hs, Vec3::splat(0.015) * hs, skin, C::LeatherDark);
            }
        }
        HairStyle::Braid => {
            let root = hf.scalp(PI, tail_polar(1.6), off);
            let n = hf.normal(root);
            let start = root + n * 0.03 * hs;
            clump(mesh, root, n * 0.03 * hs + Vec3::NEG_Y * 0.01 * hs, Vec3::NEG_Y * 0.03 * hs, n, 0.028 * hs, 0.02 * hs, skin, C::Hair);
            let segs = 3 + (len * 5.0) as usize;
            let (u, v) = frame(Vec3::NEG_Y, Vec3::Z);
            let mut p = start - Vec3::Y * 0.02 * hs;
            for i in 0..segs {
                let sway = if i % 2 == 0 { 0.004 } else { -0.004 };
                let c = p + Vec3::new(sway, 0.0, -0.004 * i as f32) * hs;
                let ring = |dy: f32, rr: f32| Ring { center: c - Vec3::Y * dy * hs, u, v, r: Vec2::splat(rr * hs), square: 0.2, skin, side_skin: None, slot: C::Hair };
                let th = 1.0 + vol * 0.3 - i as f32 * 0.03;
                loft(mesh, &[ring(0.0, 0.012 * th), ring(0.02, 0.022 * th), ring(0.042, 0.012 * th)], 6, true, true);
                p -= Vec3::Y * 0.036 * hs;
            }
            let end = p + Vec3::new(0.0, 0.0, -0.004 * segs as f32) * hs;
            block(mesh, end, Vec3::splat(0.012) * hs, skin, C::LeatherDark);
            clump(mesh, end, Vec3::NEG_Y * 0.025 * hs, Vec3::NEG_Y * 0.02 * hs, Vec3::Z, 0.018 * hs, 0.012 * hs, skin, C::Hair);
        }
        HairStyle::Buzz | HairStyle::Bald | HairStyle::Bun | HairStyle::Spiky | HairStyle::Mohawk | HairStyle::Afro => {}
    }
}

fn beard(mesh: &mut MeshData, hf: &HeadFrame, r: &Recipe) {
    let style = r.beard.style;
    if style == BeardStyle::None {
        return;
    }
    let len = r.beard.length.f();
    let hs = hf.hs;
    let skin = hf.skin;
    let under_nose = Row { dy: -0.05 * hf.shape.tall, hw: lerp(hf.rows[1].hw, hf.rows[2].hw, 0.5), hd: lerp(hf.rows[1].hd, hf.rows[2].hd, 0.5), z: lerp(hf.rows[1].z, hf.rows[2].z, 0.5) };
    let mid = HeadFrame::new(hf.ph, hf.e, hs, [hf.rows[0], hf.rows[1], under_nose, hf.rows[3], hf.rows[4], hf.rows[5]], hf.shape, skin);

    if matches!(style, BeardStyle::Stubble | BeardStyle::Short | BeardStyle::Full | BeardStyle::Chinstrap | BeardStyle::Goatee) {
        let grow = match style {
            BeardStyle::Stubble => 0.003,
            BeardStyle::Short | BeardStyle::Goatee => 0.008,
            BeardStyle::Chinstrap => 0.005,
            _ => 0.014,
        };
        let mut rings = vec![mid.ring(0, grow, C::Hair), mid.ring(1, grow, C::Hair), mid.ring(2, grow * 0.5, C::Hair)];
        if matches!(style, BeardStyle::Chinstrap | BeardStyle::Goatee) {
            // Only along the jaw / on the chin.
            rings.pop();
        }
        let (k0, k1) = match style {
            BeardStyle::Full | BeardStyle::Chinstrap => (5, 2),
            BeardStyle::Goatee => (7, 0),
            _ => (6, 1),
        };
        loft_panel(mesh, &rings, SIDES, k0, k1, (grow * 0.8).max(0.003) * hs, C::Hair);
        // Close the bottom under the chin.
        let chin = mid.ring(0, grow, C::Hair);
        loft(mesh, &[Ring { center: chin.center + Vec3::Y * 0.001, ..chin }, Ring { r: chin.r * 0.3, center: chin.center + Vec3::Y * 0.02 * hs, ..chin }], SIDES, false, false);
    }
    let front_z = |row: Row| hf.ph.z + (row.z + row.hd * front_factor()) * hs;
    if style == BeardStyle::Full {
        let chin = hf.rows[0];
        for i in 0..5 {
            let x = (i as f32 - 2.0) * 0.022 * hs;
            let root = Vec3::new(hf.ph.x + x, hf.e + (chin.dy + 0.02) * hs, front_z(chin) + 0.004 * hs);
            let l = 0.04 + len * 0.1;
            clump(mesh, root, Vec3::new(x * 0.2, -0.6 * l, 0.25 * l) * hs, Vec3::new(x * 0.1, -0.5 * l, 0.0) * hs, Vec3::Z, 0.016 * hs, 0.012 * hs, skin, C::Hair);
        }
    }
    if style == BeardStyle::Goatee {
        let chin = hf.rows[0];
        for i in 0..3 {
            let x = (i as f32 - 1.0) * 0.014 * hs;
            let root = Vec3::new(hf.ph.x + x, hf.e + (chin.dy + 0.022) * hs, front_z(chin) + 0.006 * hs);
            let l = 0.03 + len * 0.08;
            clump(mesh, root, Vec3::new(x * 0.1, -0.6 * l, 0.2 * l) * hs, Vec3::new(0.0, -0.5 * l, -0.05 * l) * hs, Vec3::Z, 0.014 * hs, 0.01 * hs, skin, C::Hair);
        }
    }
    if style == BeardStyle::Sideburns {
        for sx in [-1.0f32, 1.0] {
            let l = 0.03 + len * 0.025;
            let c = Vec3::new(hf.ph.x + sx * hf.rows[2].hw * 0.94 * hs, hf.e - (0.01 + l * 0.5) * hs, hf.ph.z + 0.03 * hs);
            block(mesh, c, Vec3::new(0.012, l, 0.016) * hs, skin, C::Hair);
        }
    }
    if matches!(style, BeardStyle::Mustache | BeardStyle::Full | BeardStyle::Short | BeardStyle::Goatee | BeardStyle::Handlebar) {
        let row = under_nose;
        for sx in [-1.0f32, 1.0] {
            let root = Vec3::new(hf.ph.x + sx * 0.006 * hs, hf.e - 0.058 * hf.shape.tall * hs, front_z(row) + 0.012 * hs);
            if style == BeardStyle::Handlebar {
                // Long ends curling up.
                let l = 0.04 + len * 0.04;
                clump(mesh, root, Vec3::new(sx * l, -0.15 * l, -0.05 * l) * hs, Vec3::new(sx * l * 0.4, 0.6 * l, -0.15 * l) * hs, Vec3::Z, 0.013 * hs, 0.008 * hs, skin, C::Hair);
            } else {
                let l = 0.03 + len * 0.025;
                clump(mesh, root, Vec3::new(sx * l * 0.8, -0.2 * l, 0.0) * hs, Vec3::new(sx * l * 0.3, -0.6 * l, -0.1 * l) * hs, Vec3::Z, 0.012 * hs, 0.007 * hs, skin, C::Hair);
            }
        }
    }
}

fn hats(mesh: &mut MeshData, hf: &HeadFrame, sk: &Skeleton, r: &Recipe) {
    let hs = hf.hs;
    let skin = hf.skin;
    let (u, v) = frame(Vec3::Y, Vec3::Z);
    let ring = |c: Vec3, rr: Vec2, sq: f32, slot: C| Ring { center: c, u, v, r: rr, square: sq, skin, side_skin: None, slot };
    let base_y = hf.e + 0.07 * hf.shape.tall * hs;
    // Hats with their own outline widen with the head.
    let fit = Vec2::new(hf.shape.depth, hf.shape.crown());
    let cx = Vec3::new(hf.ph.x, 0.0, hf.ph.z - 0.008 * hs);
    match r.outfit.hat {
        HatStyle::None => {}
        HatStyle::Wizard => {
            let at = |dy: f32, back: f32| cx + Vec3::new(0.0, base_y + dy * hs, -back * hs);
            // Brim.
            loft(mesh, &[ring(at(0.0, 0.0), 0.215 * hs * fit, 0.0, C::Tertiary), ring(at(0.014, 0.0), 0.215 * hs * fit, 0.0, C::Tertiary)], 10, true, true);
            // Band + cone that bends back.
            let cone = [
                ring(at(0.01, 0.0), Vec2::new(0.134, 0.128) * hs * fit, 0.2, C::Leather),
                ring(at(0.04, 0.0), Vec2::new(0.128, 0.122) * hs * fit, 0.2, C::Tertiary),
                ring(at(0.15, 0.02), Vec2::new(0.085, 0.082) * hs * fit, 0.2, C::Tertiary),
                ring(at(0.26, 0.07), Vec2::new(0.05, 0.048) * hs, 0.2, C::Tertiary),
                ring(at(0.31, 0.15), Vec2::new(0.02, 0.02) * hs, 0.2, C::Tertiary),
            ];
            loft(mesh, &cone, 8, false, true);
            loft_inside(mesh, &cone[..2], 8, C::LeatherDark);
        }
        HatStyle::Cap => {
            let dome = [hf.ring(3, 0.014, C::Primary), hf.ring(4, 0.016, C::Primary), hf.ring(5, 0.016, C::Primary)];
            let mut dome = dome.to_vec();
            dome[0].center.y += 0.012 * hs;
            // Lift the crown and top above the skull's flat top (same height = z-fighting).
            dome[1].center.y += 0.008 * hs;
            dome[2].center.y += 0.022 * hs;
            loft(mesh, &dome, SIDES, true, true);
            loft_inside(mesh, &dome, SIDES, C::LeatherDark);
            let front = hf.ph.z + (hf.rows[3].z + hf.rows[3].hd) * hs;
            block(mesh, Vec3::new(hf.ph.x, dome[0].center.y + 0.004 * hs, front + 0.03 * hs), Vec3::new(0.075, 0.006, 0.04) * hs, skin, C::Primary);
        }
        HatStyle::Bandana => {
            let mut dome = vec![hf.ring(3, 0.013, C::Cloth), hf.ring(4, 0.015, C::Cloth), hf.ring(5, 0.015, C::Cloth)];
            dome[0].center.y += 0.006 * hs;
            dome[1].center.y += 0.008 * hs;
            dome[2].center.y += 0.02 * hs;
            loft(mesh, &dome, SIDES, false, true);
            loft_inside(mesh, &dome, SIDES, C::Cloth);
            // Knot and tails at the back.
            let back = hf.scalp(PI, 1.35, 0.02);
            block(mesh, back, Vec3::new(0.018, 0.014, 0.012) * hs, skin, C::Cloth);
            for sx in [-1.0f32, 1.0] {
                clump(mesh, back, Vec3::new(sx * 0.012, -0.04, -0.012) * hs, Vec3::new(sx * 0.008, -0.04, -0.004) * hs, Vec3::NEG_Z, 0.016 * hs, 0.004 * hs, skin, C::Cloth);
            }
        }
        HatStyle::Headband | HatStyle::Circlet => {
            let metal = r.outfit.hat == HatStyle::Circlet;
            let band = |dy: f32, grow: f32| {
                let (a, b) = (hf.rows[3], hf.rows[4]);
                let t = (dy - a.dy) / (b.dy - a.dy);
                let row = Row { dy, hw: lerp(a.hw, b.hw, t), hd: lerp(a.hd, b.hd, t), z: lerp(a.z, b.z, t) };
                let mut tmp = HeadFrame { rows: hf.rows, ..*hf };
                tmp.rows[0] = row;
                tmp.ring(0, grow, if metal { C::Metal } else { C::Cloth })
            };
            let (lo, hi) = if metal { (0.052, 0.064) } else { (0.05, 0.08) };
            let (lo, hi) = (lo * hf.shape.tall, hi * hf.shape.tall);
            // Outside the hair, however thick it is.
            let grow = (hair_off(r, false) + 0.008).max(0.026);
            let rings = [band(lo, grow + 0.001), band(hi, grow)];
            loft_panel(mesh, &rings, SIDES, 0, 0, 0.007 * hs, if metal { C::Metal } else { C::Cloth });
            if metal {
                let front = rings[0].center.z + rings[0].r.x;
                block(mesh, Vec3::new(hf.ph.x, rings[0].center.y + 0.008 * hs, front + 0.002 * hs), Vec3::new(0.01, 0.012, 0.005) * hs, skin, C::Tertiary);
            } else {
                let back = rings[0].center - Vec3::Z * rings[0].r.x;
                for sx in [-1.0f32, 1.0] {
                    clump(mesh, back + Vec3::Y * 0.012 * hs, Vec3::new(sx * 0.01, -0.03, -0.012) * hs, Vec3::new(sx * 0.006, -0.03, 0.0) * hs, Vec3::NEG_Z, 0.012 * hs, 0.003 * hs, skin, C::Cloth);
                }
            }
        }
        HatStyle::Brimmed => {
            let at = |dy: f32| cx + Vec3::new(0.0, base_y + dy * hs, 0.0);
            loft(mesh, &[ring(at(0.0), 0.235 * hs * fit, 0.1, C::Leather), ring(at(0.012), 0.225 * hs * fit, 0.1, C::Leather)], 12, true, true);
            let crown = [
                ring(at(0.008), Vec2::new(0.136, 0.13) * hs * fit, 0.3, C::Tertiary),
                ring(at(0.03), Vec2::new(0.134, 0.128) * hs * fit, 0.3, C::Leather),
                ring(at(0.1), Vec2::new(0.124, 0.116) * hs * fit, 0.3, C::Leather),
                ring(at(0.13), Vec2::new(0.1, 0.092) * hs * fit, 0.3, C::Leather),
            ];
            loft(mesh, &crown, 8, false, true);
            loft_inside(mesh, &crown, 8, C::LeatherDark);
        }
        HatStyle::Helmet => {
            let mut dome = vec![hf.ring(3, 0.02, C::Metal), hf.ring(4, 0.022, C::Metal), hf.ring(5, 0.022, C::Metal)];
            dome[0].center.y += 0.004 * hs;
            dome[1].center.y += 0.01 * hs;
            dome[2].center.y += 0.026 * hs;
            loft(mesh, &dome, SIDES, false, true);
            loft_inside(mesh, &dome, SIDES, C::LeatherDark);
            // Rim band and nose guard.
            let mut lo = hf.ring(3, 0.027, C::Metal);
            lo.center.y -= 0.006 * hs;
            let mut hi = lo;
            hi.center.y += 0.02 * hs;
            loft_panel(mesh, &[lo, hi], SIDES, 0, 0, 0.008 * hs, C::LeatherDark);
            let front = hf.ph.z + (hf.rows[3].z + hf.rows[3].hd * front_factor() + 0.016) * hs;
            block(mesh, Vec3::new(hf.ph.x, hf.e + 0.035 * hs, front), Vec3::new(0.008, 0.035, 0.005) * hs, skin, C::Metal);
        }
        HatStyle::Hood => {
            let sp3 = sk.bone(Bone::Spine3);
            let neck = sk.bone(Bone::Neck);
            let head = hf.skin.joints[0] as usize;
            let y_clav = sk.pos(Bone::ClavicleL).y;
            let e = hf.e;
            // One loose piece of cloth, listed bottom-up: draped on the shoulders, roomy and round
            // around the head, with an oval face opening (shell gaps around the front) from the
            // throat to above the brow, and a soft peak at the back.
            // (y, z, depth, width, front opening half-angle, skin)
            let rows: [(f32, f32, f32, f32, f32, Skin); 10] = [
                (y_clav + 0.03 * hs, -0.035, 0.145, 0.19, 0.0, Skin::one(sp3)),
                (y_clav + 0.09 * hs, -0.025, 0.128, 0.15, 0.0, Skin::blend(sp3, neck, 0.5)),
                (e - 0.135 * hs, -0.012, 0.13, 0.14, 0.32, Skin::blend(neck, head, 0.5)),
                (e - 0.07 * hs, 0.0, 0.142, 0.148, 0.62, Skin::one(head)),
                (e + 0.0 * hs, 0.0, 0.152, 0.155, 0.78, Skin::one(head)),
                (e + 0.075 * hs, -0.008, 0.15, 0.15, 0.68, Skin::one(head)),
                // Rounds off the top of the face opening.
                (e + 0.115 * hs, -0.016, 0.142, 0.142, 0.42, Skin::one(head)),
                (e + 0.15 * hs, -0.028, 0.128, 0.126, 0.0, Skin::one(head)),
                (e + 0.198 * hs, -0.06, 0.098, 0.09, 0.0, Skin::one(head)),
                (e + 0.232 * hs, -0.12, 0.04, 0.038, 0.0, Skin::one(head)),
            ];
            let rings: Vec<Ring> = rows
                .iter()
                .map(|&(y, z, d, w, _, skin)| Ring { center: Vec3::new(hf.ph.x, if y > y_clav + 0.1 * hs { e + (y - e) * hf.shape.tall } else { y }, hf.ph.z + z * hs), u, v, r: Vec2::new(d, w) * fit * hs, square: 0.2, skin, side_skin: None, slot: C::Tertiary })
                .collect();
            let gaps: Vec<f32> = rows.iter().map(|r| r.4).collect();
            shell(mesh, &rings, &Shell { samples: 16, gaps: &gaps, keep: &|_, _| true, thickness: 0.012 * hs, inner_slot: C::LeatherDark, edge_slot: C::Tertiary, trim_cols: 0, trim_width: 0.0, front_drop: 0.0, poly_from: usize::MAX });
            // The peak droops back into a soft tip (also closes the top).
            let peak = rings[rings.len() - 1];
            let tip = Ring { center: peak.center + Vec3::new(0.0, -0.05, -0.09) * hs, r: Vec2::splat(0.006 * hs), ..peak };
            loft(mesh, &[Ring { r: peak.r * 1.05, ..peak }, Ring { center: peak.center.lerp(tip.center, 0.5) + Vec3::Y * 0.004 * hs, r: peak.r * 0.6, ..peak }, tip], 8, true, true);
        }
    }
}

/// Axis-aligned box (in bind pose) centered at `c` with half extents `h`.
pub(crate) fn block(mesh: &mut MeshData, c: Vec3, h: Vec3, skin: Skin, slot: C) {
    let v = |x: f32, y: f32, z: f32| Vert { p: c + Vec3::new(x * h.x, y * h.y, z * h.z), skin };
    let faces = [
        [v(-1., -1., 1.), v(1., -1., 1.), v(1., 1., 1.), v(-1., 1., 1.)],
        [v(1., -1., -1.), v(-1., -1., -1.), v(-1., 1., -1.), v(1., 1., -1.)],
        [v(1., -1., 1.), v(1., -1., -1.), v(1., 1., -1.), v(1., 1., 1.)],
        [v(-1., -1., -1.), v(-1., -1., 1.), v(-1., 1., 1.), v(-1., 1., -1.)],
        [v(-1., 1., 1.), v(1., 1., 1.), v(1., 1., -1.), v(-1., 1., -1.)],
        [v(-1., -1., -1.), v(1., -1., -1.), v(1., -1., 1.), v(-1., -1., 1.)],
    ];
    for [a, b, cc, d] in faces {
        mesh.quad(a, b, cc, d, slot);
    }
}

/// Triangle oriented so its normal points away from `inside`.
pub(crate) fn tri_away(mesh: &mut MeshData, a: Vert, b: Vert, c: Vert, inside: Vec3, slot: C) {
    let n = (b.p - a.p).cross(c.p - a.p);
    if n.dot(a.p - inside) >= 0.0 {
        mesh.tri(a, b, c, slot);
    } else {
        mesh.tri(a, c, b, slot);
    }
}
