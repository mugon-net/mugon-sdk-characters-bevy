//! Generators: recipe -> skeleton + mesh.

mod body;
mod head;

use bevy::math::{Vec2, Vec3};

use crate::mesh::MeshData;
use crate::recipe::Recipe;
use crate::rig::{Proportions, Skeleton};

pub(crate) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Proportions derived from body sliders.
pub fn proportions(r: &Recipe) -> Proportions {
    let b = &r.body;
    let m = b.masculinity.f();
    let height_m = lerp(lerp(1.55, 1.68, m), lerp(1.75, 1.95, m), b.height.f());
    Proportions {
        scale: height_m / 1.82,
        leg_length: lerp(1.02, 1.0, m) * (1.0 + b.legs.c() * 0.08),
        torso_length: lerp(0.96, 1.0, m),
        neck_length: lerp(1.0, 0.95, m),
        arm_length: lerp(0.92, 1.0, m),
        shoulder_width: (lerp(0.86, 1.02, m) + b.muscle.f() * 0.08) * (1.0 + b.shoulders.c() * 0.12),
        hip_width: lerp(1.08, 0.95, m) + b.weight.f() * 0.1 + b.hips.c() * 0.12,
    }
}

/// Points on the generated face (bind pose, model space), for placing makeup and face paint.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FaceLandmarks {
    /// Eye centres on the face surface, character's left (+X) first.
    pub eyes: [Vec3; 2],
    /// Half width and half height of an eye (meters).
    pub eye_half: Vec2,
    /// Outer corners up (radians).
    pub eye_tilt: f32,
    pub mouth: Vec3,
    pub mouth_half_width: f32,
    pub forehead: Vec3,
    /// Character's left first.
    pub cheeks: [Vec3; 2],
    pub chin: Vec3,
    /// Head scale (1 = reference head size).
    pub head_scale: f32,
}

pub struct Generated {
    pub skeleton: Skeleton,
    pub mesh: MeshData,
    pub face: FaceLandmarks,
}

pub fn generate(recipe: &Recipe) -> Generated {
    let skeleton = Skeleton::build(&proportions(recipe));
    let mut mesh = MeshData::default();
    body::build(&mut mesh, &skeleton, recipe);
    let face = head::build(&mut mesh, &skeleton, recipe);
    Generated { skeleton, mesh, face }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::*;

    fn check(r: &Recipe, what: &str) {
        let g = generate(r);
        let bad = g.mesh.positions.iter().chain(&g.mesh.normals).any(|p| p.iter().any(|x| !x.is_finite()));
        assert!(!bad, "non-finite vertex for {what}: {}", r.to_code());
        // Everything stays near the body (a stray far-away vertex blows up the bounding box).
        let far = g.mesh.positions.iter().find(|p| p[0].abs() > 1.4 || p[2].abs() > 1.0 || p[1] < -0.1 || p[1] > 2.6);
        assert!(far.is_none(), "stray vertex {far:?} for {what}: {}", r.to_code());
    }

    /// Every slider position and every style must give a finite mesh (a NaN vertex breaks the
    /// bounding box and the whole character gets culled).
    #[test]
    fn meshes_are_finite() {
        for seed in 0..40 {
            check(&Recipe::random(seed), "random");
        }
        let base = Recipe::random(1);
        for v in 0..=255u8 {
            let u = Unorm8(v);
            let mut r = base.clone();
            let b = &mut r.body;
            (b.masculinity, b.height, b.weight, b.muscle, b.head_size, b.chest, b.shoulders, b.waist, b.hips, b.legs) = (u, u, u, u, u, u, u, u, u, u);
            let h = &mut r.head;
            (h.jaw_width, h.chin, h.nose_size, h.eye_spacing, h.brow_thickness, h.eye_size, h.eye_height, h.eye_tilt) = (u, u, u, u, u, u, u, u);
            (h.brow_height, h.brow_tilt, h.nose_width, h.nose_length, h.mouth_width, h.lips, h.ear_size, h.cheeks) = (u, u, u, u, u, u, u, u);
            (r.hair.length, r.hair.volume, r.beard.length) = (u, u, u);
            check(&r, &format!("sliders at {v}"));
        }
        for v in (0..=255u8).step_by(15) {
            let u = Unorm8(v);
            for (i, f) in ["masc", "height", "weight", "muscle", "head", "chest", "shoulders", "waist", "hips", "legs"].iter().enumerate() {
                let mut r = base.clone();
                let b = &mut r.body;
                *[&mut b.masculinity, &mut b.height, &mut b.weight, &mut b.muscle, &mut b.head_size, &mut b.chest, &mut b.shoulders, &mut b.waist, &mut b.hips, &mut b.legs][i] = u;
                check(&r, &format!("{f}={v}"));
            }
        }
        let mut r = base.clone();
        r.outfit.cape = true;
        r.outfit.scarf = true;
        r.outfit.gloves = true;
        r.outfit.pauldrons = true;
        r.outfit.vest = true;
        r.outfit.belt = true;
        for &hair in HairStyle::ALL {
            for &hat in HatStyle::ALL {
                for &beard in BeardStyle::ALL {
                    (r.hair.style, r.outfit.hat, r.beard.style) = (hair, hat, beard);
                    check(&r, "hair/hat/beard");
                }
            }
        }
        for &shape in HeadShape::ALL {
            for &eyewear in Eyewear::ALL {
                for &eyes in EyeStyle::ALL {
                    for &mouth in MouthStyle::ALL {
                        (r.head.head_shape, r.outfit.eyewear, r.head.eye_style, r.head.mouth_style) = (shape, eyewear, eyes, mouth);
                        check(&r, "shape/eyewear/eyes/mouth");
                    }
                }
            }
        }
        for &top in TopStyle::ALL {
            for &sleeves in SleeveStyle::ALL {
                for &bottom in BottomStyle::ALL {
                    for &feet in FootStyle::ALL {
                        (r.outfit.top, r.outfit.sleeves, r.outfit.bottom, r.outfit.feet) = (top, sleeves, bottom, feet);
                        check(&r, "outfit");
                    }
                }
            }
        }
        for (&e, (&b, (&n, (&m, &ear)))) in EyeStyle::ALL.iter().cycle().zip(BrowStyle::ALL.iter().cycle().zip(NoseStyle::ALL.iter().cycle().zip(MouthStyle::ALL.iter().cycle().zip(EarStyle::ALL.iter().cycle())))).take(7 * 6 * 5 * 3) {
            let h = &mut r.head;
            (h.eye_style, h.brow_style, h.nose_style, h.mouth_style, h.ear_style) = (e, b, n, m, ear);
            check(&r, "face");
        }
    }
}
