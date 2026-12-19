//! Body: torso, arms, hands, legs and feet as lofts along the skeleton, plus the outfit pieces
//! that wrap them (bands are recolored for tight clothes, loose pieces are extra lofts).

use bevy::math::{Vec2, Vec3};

use super::head::block;
use super::lerp;
use crate::mesh::{frame, inflate, loft, loft_panel, shell, MeshData, Ring, Shell, Skin};
use crate::palette::ColorSlot as C;
use crate::recipe::{BottomStyle, FootStyle, Recipe, SleeveStyle, TopStyle};
use crate::rig::{Bone, Skeleton};

const SIDES: usize = 8;

pub fn build(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe) {
    let s = super::proportions(r).scale;
    torso(mesh, sk, r, s);
    neck(mesh, sk, r, s);
    for left in [true, false] {
        arm(mesh, sk, r, s, left);
        hand(mesh, sk, r, s, left);
        leg(mesh, sk, r, s, left);
        foot(mesh, sk, r, s, left);
    }
}

fn top_slot(r: &Recipe) -> C {
    if r.outfit.top == TopStyle::Bare { C::Skin } else { C::Secondary }
}

fn ring_at(center: Vec3, u: Vec3, v: Vec3, r: Vec2, square: f32, skin: Skin, slot: C) -> Ring {
    Ring { center, u, v, r, square, skin, side_skin: None, slot }
}

fn torso(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe, s: f32) {
    let b = &r.body;
    let (m, w, mu) = (b.masculinity.f(), b.weight.f(), b.muscle.f());
    let fem = 1.0 - m;
    let hips = sk.bone(Bone::Hips);
    let sp1 = sk.bone(Bone::Spine1);
    let sp2 = sk.bone(Bone::Spine2);
    let sp3 = sk.bone(Bone::Spine3);
    let (ul, ur) = (sk.bone(Bone::UpperLegL), sk.bone(Bone::UpperLegR));
    let p_ul = sk.pos(Bone::UpperLegL);
    let y_hips = sk.pos(Bone::Hips).y;
    let y1 = sk.pos(Bone::Spine1).y;
    let y2 = sk.pos(Bone::Spine2).y;
    let y_clav = sk.pos(Bone::ClavicleL).y;
    let pr = super::proportions(r);
    let leg_th = leg_thickness(r);
    // The hips must cover the tops of the legs.
    let hip_hw = (0.15 * pr.hip_width).max(p_ul.x / s + 0.072 * leg_th / s);
    let top = top_slot(r);
    // Bust: follows the body type by default, the chest slider moves it either way.
    let bust = (fem + b.chest.c() * 1.1).clamp(0.0, 1.7);
    let waist = b.waist.c();
    let hips_c = b.hips.c();

    // (y, half width, half depth, z offset, skin, band color)
    let rows: [(f32, f32, f32, f32, Skin, C); 8] = [
        // Crotch: wide enough to bridge the legs.
        (p_ul.y - 0.035 * s, 0.06, 0.06, -0.01, Skin::one(hips), C::Primary),
        // Hips / seat (pushed back).
        (y_hips - 0.01 * s, hip_hw + fem * 0.012, 0.102 + w * 0.03 + fem * 0.012 + hips_c * 0.012, -0.018 - hips_c * 0.004, Skin::one(hips), C::Primary),
        // Top of the hips (belt line).
        (y1 + 0.0 * s, lerp(0.125, 0.138, m) + w * 0.05, 0.093 + w * 0.05, -0.004, Skin::blend(hips, sp1, 0.6), top),
        // Waist: clearly narrower for feminine bodies.
        (y1 + 0.085 * s, lerp(0.1, 0.132, m) + w * 0.065 + waist * 0.022, 0.085 + w * 0.065 + waist * 0.012, 0.006 + w * 0.015, Skin::blend(sp1, sp2, 0.4), top),
        // Under the chest.
        (y2 - 0.005 * s, lerp(0.112, 0.145, m) + w * 0.045 + mu * 0.01, 0.09 + w * 0.045, 0.008 + w * 0.01, Skin::one(sp2), top),
        // Chest / bust: feminine bodies push forward here.
        (y2 + 0.075 * s, lerp(0.122, 0.158, m) + mu * 0.016 + w * 0.02, 0.098 + mu * 0.014 + bust * 0.032, 0.014 + bust * 0.026, Skin::blend(sp2, sp3, 0.7), top),
        // Upper chest.
        (y_clav + 0.015 * s, (lerp(0.112, 0.15, m) + mu * 0.02) * pr.shoulder_width, 0.088 + mu * 0.008, -0.004, Skin::one(sp3), top),
        // Shoulder line.
        (y_clav + 0.07 * s, lerp(0.075, 0.1, m) * pr.shoulder_width, 0.068, -0.015, Skin::one(sp3), top),
    ];
    let (u, v) = frame(Vec3::Y, Vec3::Z);
    let mut rings: Vec<Ring> = rows
        .iter()
        .map(|&(y, hw, hd, z, skin, slot)| ring_at(Vec3::new(0.0, y, z * s), u, v, Vec2::new(hd, hw) * s, 0.45, skin, slot))
        .collect();
    // Upper torso sides follow the clavicles (+v is +X, the character's left); hip sides the legs.
    let (cl, cr) = (sk.bone(Bone::ClavicleL), sk.bone(Bone::ClavicleR));
    let n = rings.len();
    // The upper chest's sides also follow the upper arm a little, so lowering the arms rounds
    // the shoulder off instead of leaving the torso's corner sticking out.
    let (shl, shr) = (sk.bone(Bone::ShoulderL), sk.bone(Bone::ShoulderR));
    rings[n - 2].side_skin = Some((Skin::three(sp3, cl, shl, [0.4, 0.3, 0.3]), Skin::three(sp3, cr, shr, [0.4, 0.3, 0.3])));
    rings[n - 1].side_skin = Some((Skin::three(sp3, cl, shl, [0.5, 0.4, 0.1]), Skin::three(sp3, cr, shr, [0.5, 0.4, 0.1])));
    rings[0].side_skin = Some((Skin::blend(hips, ul, 0.5), Skin::blend(hips, ur, 0.5)));
    loft(mesh, &rings, SIDES, true, true);

    let o = &r.outfit;
    let ctx = SkirtCtx { rows: &rows, u, v, s, hips, ul, ur };
    // Skirts that belong to the top: tunic to mid-thigh, coat to the knees (open at the front),
    // robe and dress to the ankles.
    let knee_y = p_ul.y - 0.3 * s;
    let top_skirt = match o.top {
        TopStyle::Tunic => Some(SkirtSpec { bottom_y: p_ul.y - 0.2 * s, flare: 0.035, slot: top, hem: Some(0.4), open: false, pad: 0.0 }),
        TopStyle::Robe => Some(SkirtSpec { bottom_y: 0.07 * s, flare: 0.07, slot: top, hem: Some(0.2), open: false, pad: 0.0 }),
        TopStyle::Dress => Some(SkirtSpec { bottom_y: 0.09 * s, flare: 0.12, slot: top, hem: Some(0.1), open: false, pad: 0.0 }),
        TopStyle::Coat => Some(SkirtSpec { bottom_y: knee_y, flare: 0.05, slot: top, hem: Some(0.25), open: true, pad: 0.0 }),
        _ => None,
    };
    // Skirts that are the bottom: sized inside the top's skirt so the two never meet, and not
    // drawn at all under a robe or dress.
    let bottom_skirt = match o.bottom {
        _ if matches!(o.top, TopStyle::Robe | TopStyle::Dress) => None,
        BottomStyle::Skirt => Some(SkirtSpec { bottom_y: p_ul.y - 0.24 * s, flare: 0.05, slot: C::Primary, hem: None, open: false, pad: -0.01 }),
        BottomStyle::LongSkirt => Some(SkirtSpec { bottom_y: 0.08 * s, flare: 0.08, slot: C::Primary, hem: None, open: false, pad: -0.01 }),
        _ => None,
    };
    for spec in [&bottom_skirt, &top_skirt].into_iter().flatten() {
        skirt(mesh, &ctx, spec);
    }
    let skirt_to = top_skirt.as_ref().map(|k| k.bottom_y);
    let any_skirt = top_skirt.is_some() || bottom_skirt.is_some();

    // Coats button up the front.
    if o.top == TopStyle::Coat {
        for (i, t) in [(3usize, 0.2f32), (3, 0.8), (4, 0.6)] {
            let ring = rings[i];
            let next = rings[i + 1];
            let c = ring.center.lerp(next.center, t);
            let depth = lerp(ring.r.x, next.r.x, t) * 0.96;
            block(mesh, Vec3::new(0.0, c.y, c.z + depth + 0.003 * s), Vec3::new(0.008, 0.008, 0.004) * s, ring.skin, C::Metal);
        }
    }

    // Tabard: front and back panels from the shoulders to the knees, open at the sides.
    if o.top == TopStyle::Tabard {
        let at = |y: f32, z: f32, rd: f32, rw: f32, skin: Skin| ring_at(Vec3::new(0.0, y, z * s), u, v, Vec2::new(rd, rw) * s, 0.45, skin, C::Tertiary);
        let mut panel = vec![
            at(knee_y + 0.04 * s, rows[1].3, rows[1].2 + 0.1, rows[1].1 + 0.0, Skin::one(hips)),
            at(rows[1].0, rows[1].3, rows[1].2 + 0.03, rows[1].1 + 0.01, Skin::one(hips)),
        ];
        panel.extend(inflate(&rings[2..8], 0.014 * s).into_iter().map(|r| Ring { slot: C::Tertiary, side_skin: None, ..r }));
        let keep = |_: usize, a: f32| libm::cosf(a).abs() > 0.55;
        shell(mesh, &panel, &Shell { samples: 16, gaps: &[], keep: &keep, thickness: 0.008 * s, inner_slot: C::SkinShade, edge_slot: C::Secondary, trim_cols: 0, trim_width: 0.0, front_drop: 0.0, poly_from: usize::MAX });
    }

    // Vest: a V-neck front opening that narrows towards the waist, arm holes, dark trimmed
    // edges. Over a tunic or robe it starts at the waist, on top of the skirt.
    if o.vest {
        let from = if skirt_to.is_some() { 3 } else { 2 };
        let gap_for_row = [0.0, 0.0, 0.07, 0.08, 0.14, 0.3, 0.45, 0.5];
        let mut vest: Vec<Ring> = inflate(&rings[from..8], 0.012 * s);
        for ring in &mut vest {
            ring.slot = C::Tertiary;
        }
        let gaps: Vec<f32> = (from..8).map(|i| gap_for_row[i]).collect();
        let top_band = vest.len() - 2;
        // Arm holes: the top band is only straps near the neck, the band below opens around the
        // shoulder cap, so the vest never runs under the arm's root.
        let keep = move |band: usize, a: f32| {
            let side = libm::sinf(a).abs();
            if band >= top_band {
                side < 0.68
            } else if band + 1 == top_band {
                side < 0.78
            } else {
                true
            }
        };
        shell(mesh, &vest, &Shell { samples: 16, gaps: &gaps, keep: &keep, thickness: 0.008 * s, inner_slot: C::LeatherDark, edge_slot: C::LeatherDark, trim_cols: 1, trim_width: 0.07, front_drop: 0.035 * s, poly_from: usize::MAX });
    }

    // Belt with buckle.
    if o.belt {
        // The torso's own cross-section where the belt sits (the loft blends rings 2 and 3
        // linearly, so this is exact), with the same sides: the belt's inside lies on the body.
        // Over a skirt or vest it sits on those instead.
        let y = lerp(rows[2].0, rows[3].0, 0.25);
        let half = 0.022 * s;
        let thick = 0.008 * s;
        let inner = if any_skirt {
            0.012
        } else if o.vest {
            0.014
        } else {
            0.0015
        } * s;
        let at_y = |y: f32| {
            let t = ((y - rings[2].center.y) / (rings[3].center.y - rings[2].center.y)).clamp(0.0, 1.0);
            Ring { center: rings[2].center.lerp(rings[3].center, t), r: rings[2].r.lerp(rings[3].r, t) + Vec2::splat(inner + thick), slot: C::Leather, side_skin: None, ..rings[2] }
        };
        let belt = [at_y(y - half), at_y(y + half)];
        loft_panel(mesh, &belt, SIDES, 0, 0, thick, C::LeatherDark);
        // Buckle on the flat front face.
        let mid = Ring { center: belt[0].center.lerp(belt[1].center, 0.5), r: belt[0].r.lerp(belt[1].r, 0.5), ..belt[0] };
        let front = crate::mesh::ring_points(&mid, SIDES).iter().map(|v| v.p.z).fold(f32::MIN, f32::max);
        block(mesh, Vec3::new(0.0, y, front + 0.004 * s), Vec3::new(0.026, 0.03, 0.006) * s, Skin::one(sp1), C::Metal);
    }

    // Collar ring for everything but bare chests.
    if o.top != TopStyle::Bare {
        let top_ring = &rings[n - 1];
        // Long garments repeat the hem trim at the collar so the garment reads as one piece;
        // coats get a tall, wide collar.
        let trim = if matches!(o.top, TopStyle::Tunic | TopStyle::Robe | TopStyle::Dress | TopStyle::Coat) { C::Tertiary } else { C::Secondary };
        let (grow, rise, narrow) = if o.top == TopStyle::Coat { (0.02, 0.04, 0.98) } else { (0.012, 0.02, 0.92) };
        let collar = [
            Ring { center: top_ring.center - Vec3::Y * 0.012 * s, r: top_ring.r + Vec2::splat(grow * s), slot: trim, side_skin: None, skin: Skin::one(sp3), ..*top_ring },
            Ring { center: top_ring.center + Vec3::Y * rise * s, r: top_ring.r * narrow, slot: trim, side_skin: None, skin: Skin::one(sp3), ..*top_ring },
        ];
        loft(mesh, &collar, SIDES, false, false);
    }

    if o.cape {
        cape(mesh, &rows, u, v, s, knee_y, sk);
    }
    if o.scarf {
        scarf(mesh, sk, r, &rings, s);
    }
}

struct SkirtCtx<'a> {
    rows: &'a [(f32, f32, f32, f32, Skin, C); 8],
    u: Vec3,
    v: Vec3,
    s: f32,
    hips: usize,
    ul: usize,
    ur: usize,
}

struct SkirtSpec {
    bottom_y: f32,
    flare: f32,
    slot: C,
    /// Contrasting hem band, at this fraction of the way up the lowest segment.
    hem: Option<f32>,
    /// Open at the front (coats).
    open: bool,
    /// Added to every radius (negative: inside another skirt).
    pad: f32,
}

/// A skirt that continues the garment from the waist down (same color, so there is no step at
/// the belt line). Rings bottom-up, sampled smoothly so legs don't poke out.
fn skirt(mesh: &mut MeshData, c: &SkirtCtx, k: &SkirtSpec) {
    let (rows, s, hips) = (c.rows, c.s, c.hips);
    let (flare, pad) = (k.flare, k.pad);
    let mid_y = lerp(rows[1].0, k.bottom_y, 0.5);
    let waist_pad = if pad < 0.0 { 0.0015 } else { 0.004 };
    let at = |y: f32, z: f32, rd: f32, rw: f32, skin: Skin| ring_at(Vec3::new(0.0, y, z * s), c.u, c.v, Vec2::new(rd, rw) * s, 0.5, skin, k.slot);
    let mut rings = vec![
        at(k.bottom_y, -0.015, rows[1].2 + 0.06 + flare + pad, rows[1].1 + 0.045 + flare + pad, Skin::one(hips)),
        at(mid_y, -0.015, rows[1].2 + 0.05 + flare * 0.5 + pad, rows[1].1 + 0.035 + flare * 0.5 + pad, Skin::one(hips)),
        at(rows[1].0, -0.014, rows[1].2 + 0.026 + pad, rows[1].1 + 0.02 + pad, Skin::one(hips)),
        // The waistband hugs the torso: same outline as its loft (see `poly_from` below), just
        // outside it. A skirt under another sits a little closer.
        Ring { square: 0.45, ..at(rows[2].0, rows[2].3, rows[2].2 + waist_pad * 2.0, rows[2].1 + waist_pad * 2.0, rows[2].4) },
        Ring { square: 0.45, ..at(rows[3].0, rows[3].3, rows[3].2 + waist_pad, rows[3].1 + waist_pad, rows[3].4) },
    ];
    for (i, ring) in rings.iter_mut().enumerate().take(2) {
        let t = if i == 1 { 0.35 } else { 0.6 };
        ring.side_skin = Some((Skin::blend(hips, c.ul, t), Skin::blend(hips, c.ur, t)));
    }
    if let Some(t) = k.hem {
        // Hem trim: a contrasting band just above the bottom edge.
        let mut hem = rings[0];
        hem.center = rings[0].center.lerp(rings[1].center, t);
        hem.r = rings[0].r.lerp(rings[1].r, t);
        hem.slot = k.slot;
        hem.side_skin = Some((Skin::blend(hips, c.ul, 0.5), Skin::blend(hips, c.ur, 0.5)));
        rings[0].slot = C::Tertiary;
        rings.insert(1, hem);
    }
    let gaps: Vec<f32> = if k.open {
        let n = rings.len();
        // Wide open at the hem, closing up to the waist.
        (0..n).map(|i| lerp(0.5, 0.0, i as f32 / (n - 1) as f32)).collect()
    } else {
        Vec::new()
    };
    let edge = if k.open { C::Tertiary } else { k.slot };
    let poly_from = rings.len() - 2;
    shell(mesh, &rings, &Shell { samples: 16, gaps: &gaps, keep: &|_, _| true, thickness: 0.012 * s, inner_slot: C::SkinShade, edge_slot: edge, trim_cols: if k.open { 1 } else { 0 }, trim_width: 0.06, front_drop: 0.0, poly_from });
}

/// A cape hanging down the back from the shoulders to the knees.
fn cape(mesh: &mut MeshData, rows: &[(f32, f32, f32, f32, Skin, C); 8], u: Vec3, v: Vec3, s: f32, knee_y: f32, sk: &Skeleton) {
    let hips = sk.bone(Bone::Hips);
    let at = |i: usize, y: f32, z: f32, dd: f32, dw: f32, skin: Skin| {
        let row = rows[i];
        ring_at(Vec3::new(0.0, y, (row.3 + z) * s), u, v, Vec2::new(row.2 + dd, row.1 + dw) * s, 0.45, skin, C::Cloth)
    };
    let rings = [
        at(1, knee_y - 0.02 * s, -0.02, 0.15, 0.07, Skin::one(hips)),
        at(1, rows[1].0, -0.01, 0.075, 0.05, Skin::one(hips)),
        at(3, rows[3].0, 0.0, 0.045, 0.03, rows[3].4),
        at(5, rows[5].0, 0.0, 0.032, 0.026, rows[5].4),
        at(6, rows[6].0, 0.0, 0.028, 0.024, rows[6].4),
        at(7, rows[7].0, 0.0, 0.03, 0.02, rows[7].4),
    ];
    let top_band = rings.len() - 2;
    // Back only; narrower at the top so it hangs from behind the shoulders.
    let keep = move |band: usize, a: f32| libm::cosf(a) < if band >= top_band { -0.35 } else { -0.12 };
    shell(mesh, &rings, &Shell { samples: 20, gaps: &[], keep: &keep, thickness: 0.008 * s, inner_slot: C::Tertiary, edge_slot: C::Cloth, trim_cols: 0, trim_width: 0.0, front_drop: 0.0, poly_from: usize::MAX });
    // Clasps at the front of the shoulders.
    let top = rings[rings.len() - 1];
    for sx in [-1.0f32, 1.0] {
        let p = top.center + Vec3::new(sx * top.r.y * 0.55, -0.01 * s, top.r.x * 0.75);
        block(mesh, p, Vec3::splat(0.012) * s, top.skin, C::Metal);
    }
}

/// A thick scarf rolled around the neck and resting on the shoulders, with one end hanging down
/// the chest.
fn scarf(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe, torso: &[Ring], s: f32) {
    let sp3 = sk.bone(Bone::Spine3);
    let sp2 = sk.bone(Bone::Spine2);
    let neck = sk.bone(Bone::Neck);
    let pn = sk.world_pos[neck];
    let y_clav = sk.pos(Bone::ClavicleL).y;
    let m = r.body.masculinity.f();
    let nr = (lerp(0.06, 0.07, m) + r.body.muscle.f() * 0.008 + r.body.weight.f() * 0.01) * s;
    let top = torso[torso.len() - 1];
    let (u, v) = frame(Vec3::Y, Vec3::Z);
    // Rings from the shoulder line up the neck: outside the torso's top ring (and any collar)
    // at the bottom, snug around the neck at the top.
    let ring = |y: f32, z: f32, rd: f32, rw: f32, skin: Skin| ring_at(Vec3::new(pn.x, y, z), u, v, Vec2::new(rd, rw), 0.4, skin, C::Cloth);
    let z0 = top.center.z;
    let z1 = pn.z - 0.006 * s;
    let rings = [
        ring(top.center.y - 0.03 * s, z0, top.r.x + 0.018 * s, top.r.y + 0.012 * s, Skin::one(sp3)),
        ring(top.center.y + 0.005 * s, lerp(z0, z1, 0.3), top.r.x + 0.03 * s, top.r.y + 0.022 * s, Skin::one(sp3)),
        ring(lerp(top.center.y, pn.y, 0.6) + 0.01 * s, lerp(z0, z1, 0.7), nr + 0.05 * s, nr + 0.055 * s, Skin::blend(sp3, neck, 0.4)),
        ring(pn.y + 0.03 * s, z1, nr + 0.022 * s, nr + 0.026 * s, Skin::blend(sp3, neck, 0.7)),
    ];
    loft(mesh, &rings, SIDES, true, true);

    // The hanging end follows the chest's front, on the character's right.
    let x = -0.05 * s;
    let front_at = |y: f32| -> f32 {
        let i = (0..torso.len() - 1).find(|&i| y <= torso[i + 1].center.y).unwrap_or(torso.len() - 2);
        let (a, b) = (&torso[i], &torso[i + 1]);
        let t = ((y - a.center.y) / (b.center.y - a.center.y)).clamp(0.0, 1.0);
        lerp(a.center.z + a.r.x, b.center.z + b.r.x, t)
    };
    let (tu, tv) = frame(Vec3::NEG_Y, Vec3::Z);
    let end = |y: f32, w: f32, skin: Skin| {
        // In front of the torso, its collar and the roll itself.
        let z = front_at(y) + 0.02 * s;
        Ring { center: Vec3::new(x, y, z), u: tu, v: tv, r: Vec2::new(0.01, w) * s, square: 1.0, skin, side_skin: None, slot: C::Cloth }
    };
    let y_top = rings[1].center.y;
    let ys = [y_top, lerp(y_top, y_clav - 0.16 * s, 0.35), lerp(y_top, y_clav - 0.16 * s, 0.7), y_clav - 0.16 * s];
    let mut tail: Vec<Ring> = ys.iter().enumerate().map(|(i, &y)| end(y, 0.034 - i as f32 * 0.002, if i < 2 { Skin::one(sp3) } else { Skin::blend(sp3, sp2, 0.5) })).collect();
    // Tuck the top into the roll.
    tail[0].center.z = rings[1].center.z + rings[1].r.x * 0.6;
    loft(mesh, &tail, 4, true, true);
    // A fringe at the end.
    let last = tail[3];
    block(mesh, last.center - Vec3::Y * 0.012 * s, Vec3::new(last.r.y * 0.95, 0.012 * s, last.r.x * 0.8), last.skin, C::Tertiary);
}

fn neck(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe, s: f32) {
    let m = r.body.masculinity.f();
    let nr = lerp(0.06, 0.07, m) + r.body.muscle.f() * 0.008 + r.body.weight.f() * 0.01;
    let n = sk.bone(Bone::Neck);
    let h = sk.bone(Bone::Head);
    let sp3 = sk.bone(Bone::Spine3);
    let pn = sk.world_pos[n];
    let ph = sk.world_pos[h];
    let y_clav = sk.pos(Bone::ClavicleL).y;
    let (u, v) = frame(Vec3::Y, Vec3::Z);
    let sw = super::proportions(r).shoulder_width;
    // Trapezius: a wide base sloping up into the neck.
    let rings = [
        // Kept inside the torso's shoulder line so clothes cover the shoulders.
        ring_at(Vec3::new(pn.x, y_clav + 0.06 * s, pn.z - 0.014 * s), u, v, Vec2::new(0.058, lerp(0.064, 0.085, m) * sw) * s, 0.4, Skin::one(sp3), C::Skin),
        ring_at(pn + Vec3::new(0.0, 0.01, -0.004) * s, u, v, Vec2::new(nr, nr * 1.05) * s, 0.3, Skin::one(n), C::Skin),
        ring_at(ph + Vec3::new(0.0, 0.025, 0.004) * s, u, v, Vec2::splat(nr * 0.92 * s), 0.3, Skin::blend(n, h, 0.7), C::Skin),
    ];
    loft(mesh, &rings, SIDES, false, false);
}

fn side(left: bool) -> [Bone; 4] {
    if left {
        [Bone::ClavicleL, Bone::ShoulderL, Bone::ElbowL, Bone::HandL]
    } else {
        [Bone::ClavicleR, Bone::ShoulderR, Bone::ElbowR, Bone::HandR]
    }
}

fn arm(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe, s: f32, left: bool) {
    let b = &r.body;
    let mu = b.muscle.f();
    // Overall thickness follows weight and sex; muscle mostly shapes the bulges below.
    let th = (1.0 + mu * 0.08 + b.weight.f() * 0.2 - (1.0 - b.masculinity.f()) * 0.18) * s;
    let [cl, sh, el, ha] = side(left).map(|x| sk.bone(x));
    let (ps, pe, ph) = (sk.world_pos[sh], sk.world_pos[el], sk.world_pos[ha]);
    let dir = (ph - ps).normalize();
    let (u, v) = frame(dir, Vec3::Y);
    let o = &r.outfit;
    let top = top_slot(r);
    let sleeve = if o.top == TopStyle::Bare { SleeveStyle::None } else { o.sleeves };
    // A sleeveless top still covers the shoulder cap down to the arm hole.
    let root = if o.top == TopStyle::Bare { C::Skin } else { top };
    // Band colors: shoulder and upper arm, above the elbow, the elbow, the forearm.
    let (upper, mid, elbow, lower) = match sleeve {
        SleeveStyle::Long => (top, top, top, top),
        SleeveStyle::Elbow => (top, top, top, C::Skin),
        SleeveStyle::Short | SleeveStyle::Puffed => (top, C::Skin, C::Skin, C::Skin),
        SleeveStyle::None => (C::Skin, C::Skin, C::Skin, C::Skin),
    };
    // Muscle definition: some even at 0, much more at 1; cloth softens it.
    let def = (0.3 + mu * 1.2) * lerp(0.7, 1.0, b.masculinity.f());
    let (d_up, d_lo) = match sleeve {
        SleeveStyle::Long => (def * 0.45, def * 0.45),
        SleeveStyle::Elbow => (def * 0.45, def),
        SleeveStyle::Short | SleeveStyle::Puffed => (def * 0.6, def),
        SleeveStyle::None => (def, def),
    };
    // (center, vertical radius, front-back radius, world offset, skin, band color)
    let (up, front) = (Vec3::Y * th, Vec3::Z * th);
    let ring = |c: Vec3, ru: f32, rv: f32, off: Vec3, skin, slot| ring_at(c + off, u, v, Vec2::new(ru, rv) * th, 0.35, skin, slot);
    // Root the arm well inside the chest so narrow torsos still connect to it.
    let depth = ((ps.x.abs() - 0.065 * s) / dir.x.abs().max(0.3)).max(0.05 * s);
    let rings = [
        // Root rings sit low and slim, inside the torso, so the shoulder top is the torso's (or
        // the shirt's) and nothing pokes through clothes when the arm moves.
        ring(ps - dir * depth - Vec3::Y * 0.018 * s, 0.044, 0.05, Vec3::ZERO, Skin::one(cl), root),
        ring(ps - dir * 0.05 * s - Vec3::Y * 0.02 * s, 0.05, 0.056, Vec3::ZERO, Skin::blend(cl, sh, 0.3), root),
        // Deltoid cap.
        ring(ps + dir * 0.025 * s - Vec3::Y * 0.008 * s, 0.058 + 0.01 * d_up, 0.062 + 0.008 * d_up, up * 0.003 * d_up, Skin::blend(cl, sh, 0.8), upper),
        // Deltoid insertion: the arm narrows below the shoulder.
        ring(ps.lerp(pe, 0.28), 0.052, 0.055 + 0.003 * d_up, Vec3::ZERO, Skin::one(sh), upper),
        // Triceps (back), then biceps peak (front).
        ring(ps.lerp(pe, 0.42), 0.051 + 0.004 * d_up, 0.055 + 0.01 * d_up, -front * 0.005 * d_up, Skin::one(sh), upper),
        ring(ps.lerp(pe, 0.64), 0.048 + 0.004 * d_up, 0.052 + 0.014 * d_up, front * 0.006 * d_up, Skin::one(sh), mid),
        // Just above the elbow: narrow.
        ring(pe - dir * 0.035 * s, 0.042, 0.045, Vec3::ZERO, Skin::blend(sh, el, 0.3), mid),
        ring(pe, 0.043, 0.044, -front * 0.003, Skin::blend(sh, el, 0.5), elbow),
        // Forearm muscles bulge near the elbow, then taper.
        ring(pe.lerp(ph, 0.22), 0.048 + 0.008 * d_lo, 0.047 + 0.005 * d_lo, up * 0.004 * d_lo, Skin::one(el), lower),
        ring(pe.lerp(ph, 0.58), 0.04, 0.042 + 0.002 * d_lo, Vec3::ZERO, Skin::one(el), lower),
        // Wrist: flatter than wide.
        ring(ph - dir * 0.01 * s, 0.029, 0.037, Vec3::ZERO, Skin::blend(el, ha, 0.8), lower),
    ];
    loft(mesh, &rings, SIDES, false, true);

    // Sleeve ends: a flared cuff. (start, end, radius, bone, skin blend towards the hand at the end)
    let cuff_at = match sleeve {
        SleeveStyle::Long if !o.bracers => Some((ph - dir * 0.07 * s, ph - dir * 0.01 * s, 0.042, el, 0.6)),
        SleeveStyle::Elbow => Some((pe.lerp(ph, 0.1), pe.lerp(ph, 0.24), 0.05 + 0.006 * d_lo, el, 0.0)),
        SleeveStyle::Short => Some((ps.lerp(pe, 0.52), ps.lerp(pe, 0.66), 0.068 + 0.005 * d_up, sh, 0.0)),
        _ => None,
    };
    if let Some((a, z, rr, bone, to_hand)) = cuff_at {
        let wrist = to_hand > 0.0;
        // Tunics and robes trim their cuffs like their hem and collar; robes have bell sleeves.
        let (flare, slot) = match o.top {
            TopStyle::Robe if bone == el => (1.6, C::Tertiary),
            TopStyle::Tunic | TopStyle::Robe | TopStyle::Dress | TopStyle::Coat => (1.12, C::Tertiary),
            _ if bone == sh => (1.05, top),
            _ => (1.12, top),
        };
        let a = if flare > 1.2 && wrist { a - dir * 0.05 * s } else { a };
        let cuff = [
            ring(a, rr, rr, Vec3::ZERO, Skin::one(bone), slot),
            ring(z, rr * flare, rr * flare, Vec3::ZERO, Skin::blend(bone, ha, to_hand), slot),
        ];
        loft_panel(mesh, &cuff, SIDES, 0, 0, 0.008 * s, C::SkinShade);
    }
    // Puffed sleeves: a round puff over the shoulder, gathered by a trim band.
    if sleeve == SleeveStyle::Puffed {
        let puff = [
            ring(ps - dir * 0.01 * s, 0.06, 0.064, Vec3::ZERO, Skin::blend(cl, sh, 0.8), top),
            ring(ps + dir * 0.04 * s, 0.08, 0.082, up * 0.004, Skin::one(sh), top),
            ring(ps.lerp(pe, 0.32), 0.08, 0.082, Vec3::ZERO, Skin::one(sh), top),
            ring(ps.lerp(pe, 0.44), 0.062 + 0.003 * d_up, 0.066 + 0.008 * d_up, Vec3::ZERO, Skin::one(sh), C::Tertiary),
            ring(ps.lerp(pe, 0.5), 0.06 + 0.003 * d_up, 0.064 + 0.008 * d_up, Vec3::ZERO, Skin::one(sh), C::Tertiary),
        ];
        loft(mesh, &puff, SIDES, false, true);
    }
    // Pauldrons: a metal plate over the top of the shoulder.
    if o.pauldrons {
        let sk_p = Skin::blend(cl, sh, 0.7);
        let plate = [
            ring(ps - dir * 0.045 * s, 0.07, 0.078, up * 0.012, sk_p, C::Metal),
            ring(ps + dir * 0.03 * s, 0.088, 0.09, up * 0.014, sk_p, C::Metal),
            ring(ps + dir * 0.085 * s, 0.084, 0.086, up * 0.004, Skin::one(sh), C::LeatherDark),
            ring(ps + dir * 0.1 * s, 0.082, 0.084, Vec3::ZERO, Skin::one(sh), C::LeatherDark),
        ];
        loft_panel(mesh, &plate, SIDES, 5, 2, 0.012 * s, C::LeatherDark);
    }
    if o.bracers {
        let a = pe.lerp(ph, 0.3);
        let br = [
            ring(a, 0.056, 0.052, Vec3::ZERO, Skin::one(el), C::Leather),
            ring(ph - dir * 0.005 * s, 0.045, 0.048, Vec3::ZERO, Skin::blend(el, ha, 0.7), C::Leather),
        ];
        loft(mesh, &br, SIDES, true, true);
    }
}

fn hand(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe, s: f32, left: bool) {
    let hs = (0.95 + r.body.masculinity.f() * 0.1 + r.body.muscle.f() * 0.05) * s;
    let [_, sh, _, ha] = side(left).map(|x| sk.bone(x));
    let ph = sk.world_pos[ha];
    let dir = (ph - sk.world_pos[sh]).normalize();
    let finger = sk.child_with_prefix(ha, "Finger_01").unwrap_or(ha);
    let (u, v) = frame(dir, Vec3::Y);
    let slot = if r.outfit.gloves { C::Leather } else { C::Skin };
    let ring = |c: Vec3, ru: f32, rv: f32, skin| ring_at(c, u, v, Vec2::new(ru, rv) * hs, 0.65, skin, slot);
    // A closed, slightly curled mitten: palm, knuckles, then fingers bending down.
    let down = Vec3::NEG_Y;
    let rings = [
        ring(ph - dir * 0.005 * hs, 0.02, 0.028, Skin::one(ha)),
        ring(ph + dir * 0.045 * hs, 0.024, 0.038, Skin::one(ha)),
        ring(ph + dir * 0.085 * hs, 0.022, 0.039, Skin::blend(ha, finger, 0.3)),
        ring(ph + dir * 0.115 * hs + down * 0.012 * hs, 0.018, 0.036, Skin::blend(ha, finger, 0.7)),
        ring(ph + dir * 0.135 * hs + down * 0.032 * hs, 0.012, 0.03, Skin::one(finger)),
    ];
    loft(mesh, &rings, 6, true, true);
    // Glove cuffs flare over the wrist (bracers cover it otherwise).
    if r.outfit.gloves && !r.outfit.bracers {
        let el = side(left)[2];
        let el = sk.bone(el);
        let cuff = [ring(ph - dir * 0.045 * hs, 0.03, 0.04, Skin::blend(el, ha, 0.7)), ring(ph + dir * 0.005 * hs, 0.034, 0.045, Skin::one(ha))];
        loft_panel(mesh, &cuff, 6, 0, 0, 0.006 * hs, C::LeatherDark);
    }

    // Thumb: short and tucked along the hand.
    if let Some(t1) = sk.child_with_prefix(ha, "Thumb_01") {
        let t2 = sk.child_with_prefix(t1, "Thumb_02").unwrap_or(t1);
        let t3 = sk.child_with_prefix(t2, "Thumb_03").unwrap_or(t2);
        let (p1, p2, p3) = (sk.world_pos[t1], sk.world_pos[t2], sk.world_pos[t3]);
        // Pull the thumb towards the hand axis so it doesn't stick out like a fork.
        let toward = |p: Vec3, k: f32| p.lerp(ph + dir * (p - ph).dot(dir), k);
        let (p1, p2, p3) = (toward(p1, 0.25), toward(p2, 0.35), toward(p3, 0.45));
        let tdir = (p3 - p1).normalize();
        let (tu, tv) = frame(tdir, Vec3::Y);
        let tr = |c: Vec3, rr: f32, skin| ring_at(c, tu, tv, Vec2::splat(rr * hs), 0.5, skin, slot);
        let rings = [
            tr(p1 - tdir * 0.015 * hs, 0.016, Skin::one(t1)),
            tr(p2, 0.014, Skin::blend(t1, t2, 0.5)),
            tr(p3, 0.01, Skin::one(t3)),
        ];
        loft(mesh, &rings, 5, true, true);
    }
}

fn leg_thickness(r: &Recipe) -> f32 {
    let b = &r.body;
    (1.0 + b.weight.f() * 0.25 + b.muscle.f() * 0.1 + (1.0 - b.masculinity.f()) * 0.05) * super::proportions(r).scale
}

fn leg(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe, s: f32, left: bool) {
    let th = leg_thickness(r);
    let (ul, ll, an) = if left {
        (Bone::UpperLegL, Bone::LowerLegL, Bone::AnkleL)
    } else {
        (Bone::UpperLegR, Bone::LowerLegR, Bone::AnkleR)
    };
    let (ul, ll, an) = (sk.bone(ul), sk.bone(ll), sk.bone(an));
    let hips = sk.bone(Bone::Hips);
    let (pu, pl, pa) = (sk.world_pos[ul], sk.world_pos[ll], sk.world_pos[an]);
    let dir = (pa - pu).normalize();
    let (u, v) = frame(dir, Vec3::Z);
    let o = &r.outfit;
    let skirted = matches!(o.bottom, BottomStyle::Skirt | BottomStyle::LongSkirt);
    let thigh = if skirted { C::Skin } else { C::Primary };
    let below_knee = if matches!(o.bottom, BottomStyle::Trousers | BottomStyle::Baggy) { C::Primary } else { C::Skin };
    let (calf, shin) = match o.feet {
        FootStyle::Boots => (below_knee, C::LeatherDark),
        FootStyle::HighBoots => (C::LeatherDark, C::LeatherDark),
        FootStyle::Shoes | FootStyle::Sandals | FootStyle::Barefoot => (below_knee, below_knee),
    };
    // Baggy trousers: wide legs gathered at the ankle (or tucked into boots).
    let baggy = |i: usize, slot: C| -> f32 {
        if o.bottom != BottomStyle::Baggy || slot != C::Primary {
            return 1.0;
        }
        [1.0, 1.06, 1.2, 1.32, 1.3, 1.0][i]
    };
    let ring = |c: Vec3, ru: f32, rv: f32, skin, slot| ring_at(c, u, v, Vec2::new(ru, rv) * th, 0.35, skin, slot);
    let rows = [
        (pu - dir * 0.05 * s, 0.072, 0.074, Skin::one(hips), C::Primary),
        (pu + dir * 0.05 * s, 0.084, 0.084, Skin::blend(hips, ul, 0.7), thigh),
        (pu.lerp(pl, 0.45), 0.074, 0.071, Skin::one(ul), thigh),
        (pl, 0.058, 0.056, Skin::blend(ul, ll, 0.5), calf),
        (pl.lerp(pa, 0.3) - Vec3::Z * 0.01 * s, 0.064, 0.06, Skin::one(ll), shin),
        (pa - dir * 0.03 * s, 0.05, 0.05, Skin::blend(ll, an, 0.3), shin),
    ];
    let rings: Vec<Ring> = rows.iter().enumerate().map(|(i, &(c, ru, rv, skin, slot))| {
        let k = baggy(i, slot);
        ring(c, ru * k, rv * k, skin, slot)
    }).collect();
    loft(mesh, &rings, SIDES, false, true);
    if o.bottom == BottomStyle::Baggy && shin == C::Primary {
        let c = pa - dir * 0.04 * s;
        let cuff = [ring(c - dir * 0.02 * s, 0.056, 0.056, Skin::one(ll), C::Primary), ring(c + dir * 0.015 * s, 0.054, 0.054, Skin::blend(ll, an, 0.4), C::Primary)];
        loft_panel(mesh, &cuff, SIDES, 0, 0, 0.008 * s, C::Primary);
    }

    // Boot cuffs.
    let cuff = match o.feet {
        FootStyle::Boots => Some((pl.lerp(pa, 0.3), 0.07, ll)),
        FootStyle::HighBoots => Some((pl + dir * 0.02 * s, 0.068, ll)),
        FootStyle::Shoes | FootStyle::Sandals | FootStyle::Barefoot => None,
    };
    if let Some((c, rr, bone)) = cuff {
        let rings = [ring(c - dir * 0.015 * s, rr, rr, Skin::one(bone), C::LeatherDark), ring(c + dir * 0.035 * s, rr * 0.95, rr * 0.95, Skin::one(bone), C::LeatherDark)];
        loft_panel(mesh, &rings, SIDES, 0, 0, 0.01 * s, C::Leather);
    }
    // Shorts end in a hem.
    if o.bottom == BottomStyle::Shorts {
        let c = pu.lerp(pl, 0.7);
        let rings = [ring(c - dir * 0.03 * s, 0.075, 0.073, Skin::one(ul), C::Primary), ring(c + dir * 0.02 * s, 0.078, 0.076, Skin::one(ul), C::Primary)];
        loft_panel(mesh, &rings, SIDES, 0, 0, 0.008 * s, C::Primary);
    }
}

fn foot(mesh: &mut MeshData, sk: &Skeleton, r: &Recipe, s: f32, left: bool) {
    let (an, ba, to) = if left {
        (Bone::AnkleL, Bone::BallL, Bone::ToesL)
    } else {
        (Bone::AnkleR, Bone::BallR, Bone::ToesR)
    };
    let (an, ba, to) = (sk.bone(an), sk.bone(ba), sk.bone(to));
    let (pa, pb, pt) = (sk.world_pos[an], sk.world_pos[ba], sk.world_pos[to]);
    let x = pa.x;
    let feet = r.outfit.feet;
    let slot = match feet {
        FootStyle::Shoes => C::Leather,
        FootStyle::Sandals | FootStyle::Barefoot => C::Skin,
        _ => C::LeatherDark,
    };
    let (u, v) = frame(Vec3::Z, Vec3::Y);
    // Rings sit on the ground: center.y == radius along u.
    let ring = |z: f32, h: f32, w: f32, skin| ring_at(Vec3::new(x, h * s, z), u, v, Vec2::new(h, w) * s, 0.7, skin, slot);
    let rings = [
        ring(pa.z - 0.06 * s, 0.05, 0.045, Skin::one(an)),
        ring(pa.z + 0.02 * s, 0.06, 0.05, Skin::one(an)),
        ring(pb.z, 0.035, 0.052, Skin::blend(an, ba, 0.5)),
        ring(pt.z + 0.02 * s, 0.028, 0.045, Skin::blend(ba, to, 0.5)),
    ];
    loft(mesh, &rings, SIDES, true, true);
    if feet == FootStyle::Barefoot {
        return;
    }
    // Sandal straps: across the ball of the foot and around the instep.
    if feet == FootStyle::Sandals {
        let mut strap = |z: f32, h: f32, w: f32, skin| {
            let band = |dz: f32| ring_at(Vec3::new(x, h * s, z + dz * s), u, v, Vec2::new(h + 0.004, w + 0.004) * s, 0.7, skin, C::Leather);
            loft(mesh, &[band(-0.008), band(0.008)], SIDES, false, false);
        };
        strap(lerp(pa.z + 0.02 * s, pb.z, 0.6), lerp(0.06, 0.035, 0.6), lerp(0.05, 0.052, 0.6), Skin::blend(an, ba, 0.4));
        strap(pa.z - 0.01 * s, 0.056, 0.048, Skin::one(an));
    }
    // Sole.
    let sole = |z: f32, w: f32| ring_at(Vec3::new(x, 0.008 * s, z), u, v, Vec2::new(0.008 * s, w * s), 1.0, Skin::one(an), C::LeatherDark);
    loft(mesh, &[sole(pa.z - 0.065 * s, 0.047), sole(pt.z + 0.03 * s, 0.047)], 4, true, true);
}
