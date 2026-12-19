//! Humanoid skeleton compatible with the common humanoid rig (joints named `Hips`, `Spine_01`, …).
//!
//! The joint *names, hierarchy and rest rotations* come from the `RIG_Y` table (bones
//! along local +Y). Joint *positions* are recomputed from body
//! proportions, so a tall, short, wide or narrow character still has the same local rest
//! rotations as the reference rig — which is what rotation-only animation clips need. Clips made
//! for the other convention (`RIG_X`, bones along local +X) are converted with [`retarget`].

pub mod retarget;
mod tables;

use bevy::math::{Mat4, Quat, Vec3};

pub use tables::RIG_X;
/// The rig every generated character uses: `RIG_Y` (bones along local +Y).
pub use tables::RIG_Y as JOINTS;

/// One joint of a reference rig table.
#[derive(Debug, Clone, Copy)]
pub struct RigJoint {
    pub name: &'static str,
    pub parent: Option<usize>,
    /// Reference local translation (only used to derive reference proportions).
    pub t: [f32; 3],
    /// Local rest rotation (x, y, z, w). Kept as-is in generated skeletons.
    pub r: [f32; 4],
}

/// Named joints the generators care about. Finger joints are looked up separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bone {
    Root,
    Hips,
    Spine1,
    Spine2,
    Spine3,
    Neck,
    Head,
    Jaw,
    ClavicleL,
    ShoulderL,
    ElbowL,
    HandL,
    ClavicleR,
    ShoulderR,
    ElbowR,
    HandR,
    UpperLegL,
    LowerLegL,
    AnkleL,
    BallL,
    ToesL,
    UpperLegR,
    LowerLegR,
    AnkleR,
    BallR,
    ToesR,
}

impl Bone {
    pub fn name(self) -> &'static str {
        use Bone::*;
        match self {
            Root => "Root",
            Hips => "Hips",
            Spine1 => "Spine_01",
            Spine2 => "Spine_02",
            Spine3 => "Spine_03",
            Neck => "Neck",
            Head => "Head",
            Jaw => "Jaw",
            ClavicleL => "Clavicle_L",
            ShoulderL => "Shoulder_L",
            ElbowL => "Elbow_L",
            HandL => "Hand_L",
            ClavicleR => "Clavicle_R",
            ShoulderR => "Shoulder_R",
            ElbowR => "Elbow_R",
            HandR => "Hand_R",
            UpperLegL => "UpperLeg_L",
            LowerLegL => "LowerLeg_L",
            AnkleL => "Ankle_L",
            BallL => "Ball_L",
            ToesL => "Toes_L",
            UpperLegR => "UpperLeg_R",
            LowerLegR => "LowerLeg_R",
            AnkleR => "Ankle_R",
            BallR => "Ball_R",
            ToesR => "Toes_R",
        }
    }
}

/// Per-segment proportion factors applied to the reference rig.
#[derive(Debug, Clone, Copy)]
pub struct Proportions {
    /// Uniform scale of the whole skeleton (height / reference height).
    pub scale: f32,
    pub leg_length: f32,
    pub torso_length: f32,
    pub neck_length: f32,
    pub arm_length: f32,
    pub shoulder_width: f32,
    pub hip_width: f32,
}

impl Default for Proportions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            leg_length: 1.0,
            torso_length: 1.0,
            neck_length: 1.0,
            arm_length: 1.0,
            shoulder_width: 1.0,
            hip_width: 1.0,
        }
    }
}

/// A generated skeleton in bind pose (T-pose).
#[derive(Debug, Clone)]
pub struct Skeleton {
    pub names: Vec<&'static str>,
    pub parents: Vec<Option<usize>>,
    pub local_translation: Vec<Vec3>,
    pub local_rotation: Vec<Quat>,
    /// World-space (model-space) bind transforms.
    pub bind: Vec<Mat4>,
    pub world_pos: Vec<Vec3>,
}

pub(crate) fn reference_world(table: &[RigJoint]) -> (Vec<Vec3>, Vec<Quat>) {
    let mut pos = vec![Vec3::ZERO; table.len()];
    let mut rot = vec![Quat::IDENTITY; table.len()];
    for (i, j) in table.iter().enumerate() {
        let lt = Vec3::from_array(j.t);
        let lr = Quat::from_array(j.r).normalize();
        match j.parent {
            Some(p) => {
                pos[i] = pos[p] + rot[p] * lt;
                rot[i] = rot[p] * lr;
            }
            None => {
                pos[i] = lt;
                rot[i] = lr;
            }
        }
    }
    (pos, rot)
}

impl Skeleton {
    pub fn build(p: &Proportions) -> Self {
        let table = JOINTS;
        let (ref_pos, ref_rot) = reference_world(table);
        let n = table.len();
        let mut names = Vec::with_capacity(n);
        let mut parents = Vec::with_capacity(n);
        let mut world_pos = vec![Vec3::ZERO; n];

        // Segment classification by walking up to a known ancestor.
        let class_of = |mut i: usize| -> &'static str {
            loop {
                let name = table[i].name;
                match name {
                    "UpperLeg_L" | "UpperLeg_R" | "LowerLeg_L" | "LowerLeg_R" | "Ankle_L"
                    | "Ankle_R" => return "leg",
                    "Ball_L" | "Ball_R" | "Toes_L" | "Toes_R" => return "foot",
                    "Spine_01" | "Spine_02" | "Spine_03" => return "torso",
                    "Neck" | "Head" => return "neck",
                    "Clavicle_L" | "Clavicle_R" => return "clavicle",
                    "Shoulder_L" | "Shoulder_R" | "Elbow_L" | "Elbow_R" | "Hand_L" | "Hand_R" => {
                        return "arm";
                    }
                    "Hips" | "Root" => return "root",
                    _ => {}
                }
                match table[i].parent {
                    Some(par) => i = par,
                    None => return "root",
                }
            }
        };

        const SHOULDER_FORWARD: f32 = 0.042;
        for (i, j) in table.iter().enumerate() {
            names.push(j.name);
            parents.push(j.parent);
            let Some(par) = j.parent else {
                world_pos[i] = ref_pos[i] * p.scale;
                continue;
            };
            let mut d = ref_pos[i] - ref_pos[par];
            let class = class_of(i);
            match (class, j.name) {
                // The hip joint height depends on leg length.
                (_, "Hips") => d.y *= p.leg_length,
                (_, "UpperLeg_L" | "UpperLeg_R") => d.x *= p.hip_width,
                ("leg", _) => d *= p.leg_length,
                ("torso", _) => d *= p.torso_length,
                ("neck", _) => d *= p.neck_length,
                ("clavicle", _) => d.x *= p.shoulder_width,
                // The reference rig's shoulders sit well behind the chest, which makes the arms look
                // attached at the back on our (fuller) torsos: bring them forward.
                (_, "Shoulder_L" | "Shoulder_R") => {
                    d.x *= p.shoulder_width;
                    d.z += SHOULDER_FORWARD;
                }
                ("arm", _) => d *= p.arm_length,
                _ => {}
            }
            world_pos[i] = world_pos[par] + d * p.scale;
        }

        let mut local_translation = vec![Vec3::ZERO; n];
        let mut local_rotation = vec![Quat::IDENTITY; n];
        let mut bind = vec![Mat4::IDENTITY; n];
        for (i, j) in table.iter().enumerate() {
            local_rotation[i] = Quat::from_array(j.r).normalize();
            local_translation[i] = match j.parent {
                Some(par) => ref_rot[par].inverse() * (world_pos[i] - world_pos[par]),
                None => world_pos[i],
            };
            bind[i] = Mat4::from_rotation_translation(ref_rot[i], world_pos[i]);
        }

        Self {
            names,
            parents,
            local_translation,
            local_rotation,
            bind,
            world_pos,
        }
    }

    pub fn index(&self, name: &str) -> usize {
        self.names
            .iter()
            .position(|n| *n == name)
            .unwrap_or_else(|| panic!("joint {name} missing"))
    }

    pub fn bone(&self, b: Bone) -> usize {
        self.index(b.name())
    }

    pub fn pos(&self, b: Bone) -> Vec3 {
        self.world_pos[self.bone(b)]
    }

    /// First child of `parent` whose name starts with `prefix` (the right-hand finger joints
    /// are suffixed `_1`, the left-hand ones not at all).
    pub fn child_with_prefix(&self, parent: usize, prefix: &str) -> Option<usize> {
        (0..self.names.len())
            .find(|&i| self.parents[i] == Some(parent) && self.names[i].starts_with(prefix))
    }

    pub fn inverse_bindposes(&self) -> Vec<Mat4> {
        self.bind.iter().map(|m| m.inverse()).collect()
    }
}
