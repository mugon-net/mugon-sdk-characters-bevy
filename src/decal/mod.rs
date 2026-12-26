//! Decals: shapes painted onto a character's surface — tattoos, face paint and makeup from the
//! recipe, and anything a game adds at runtime (blood, mud, dirt, soot, paint, bruises, …).
//!
//! Decals are projected in the character's bind pose, so they stick to the skin and clothes
//! through every animation, and follow the body when its proportions change. They are drawn by
//! the character's material (no extra meshes), up to [`MAX_DECALS`] per character.
//!
//! ```no_run
//! # use bevy::prelude::*;
//! use mugon_sdk_characters_bevy::decal::{CharacterDecals, Decal, DecalAt, Splat};
//! use mugon_sdk_characters_bevy::recipe::BodySpot;
//! use mugon_sdk_characters_bevy::CharacterParts;
//!
//! /// A sword hit at `point` (world space) with the surface normal there.
//! fn on_hit(mut q: Query<(&CharacterParts, &mut CharacterDecals)>, joints: Query<&GlobalTransform>, point: Vec3, normal: Vec3) {
//!     for (parts, mut decals) in &mut q {
//!         if let Some(at) = parts.decal_at_world(&joints, point, normal) {
//!             decals.add(Decal::splat(Splat::Blood, at, 0.12, 7));
//!         }
//!     }
//! }
//!
//! /// Walked through a swamp.
//! fn muddy(mut q: Query<&mut CharacterDecals>) {
//!     for mut decals in &mut q {
//!         for (i, spot) in [BodySpot::ShinL, BodySpot::ShinR].into_iter().enumerate() {
//!             decals.add(Decal::splat(Splat::Mud, DecalAt::Spot(spot), 0.22, i as u32));
//!         }
//!     }
//! }
//! ```
//!
//! Custom shapes: [`DecalAtlas::add_mask`] / [`DecalAtlas::add_image`] return a [`DecalMask`]
//! for any decal.

pub mod bake;
pub mod masks;

use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageSampler};
use bevy::math::{Mat4, UVec4, Vec2, Vec3, Vec4};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, AsBindGroupShaderType, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;

use crate::generate::FaceLandmarks;
use crate::palette::ColorSlot;
use crate::recipe::{BodySpot, Markings, TattooDesign};
use crate::rig::{Bone, Skeleton};

/// Decals drawn per character (recipe tattoos and makeup first, then game decals).
pub const MAX_DECALS: usize = 32;

/// Which surfaces a decal paints, by colour slot. Combine with `|`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Surfaces(pub u16);

impl Surfaces {
    pub const SKIN: Surfaces = Surfaces(1 << ColorSlot::Skin as u16 | 1 << ColorSlot::SkinShade as u16);
    pub const LIPS: Surfaces = Surfaces(1 << ColorSlot::Lips as u16);
    pub const EYES: Surfaces = Surfaces(1 << ColorSlot::Eyes as u16 | 1 << ColorSlot::EyeWhite as u16);
    /// Hair, beards and brows.
    pub const HAIR: Surfaces = Surfaces(1 << ColorSlot::Hair as u16);
    pub const CLOTH: Surfaces = Surfaces(1 << ColorSlot::Primary as u16 | 1 << ColorSlot::Secondary as u16 | 1 << ColorSlot::Tertiary as u16 | 1 << ColorSlot::Cloth as u16);
    pub const LEATHER: Surfaces = Surfaces(1 << ColorSlot::Leather as u16 | 1 << ColorSlot::LeatherDark as u16);
    pub const METAL: Surfaces = Surfaces(1 << ColorSlot::Metal as u16);
    /// Skin and lips.
    pub const BODY: Surfaces = Surfaces(Self::SKIN.0 | Self::LIPS.0);
    /// Everything worn: cloth, leather, metal, eyewear.
    pub const GEAR: Surfaces = Surfaces(Self::CLOTH.0 | Self::LEATHER.0 | Self::METAL.0 | 1 << ColorSlot::Eyewear as u16);
    /// Everything but the eyes.
    pub const ALL: Surfaces = Surfaces(Self::BODY.0 | Self::HAIR.0 | Self::GEAR.0 | 1 << ColorSlot::MouthInside as u16);

    pub fn of(slot: ColorSlot) -> Surfaces {
        Surfaces(1 << slot as u16)
    }
}

impl core::ops::BitOr for Surfaces {
    type Output = Surfaces;
    fn bitor(self, o: Surfaces) -> Surfaces {
        Surfaces(self.0 | o.0)
    }
}

/// Body parts, by the joint that moves them most (per triangle, so near a joint triangles may
/// belong to either side: include both neighbours). Limits a decal to part of the body (a chest
/// tattoo doesn't spill onto the arms). Combine with `|`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BodyParts(pub u16);

impl BodyParts {
    pub const NONE: BodyParts = BodyParts(0);
    pub const HEAD: BodyParts = BodyParts(1 << 0);
    pub const NECK: BodyParts = BodyParts(1 << 1);
    pub const TORSO: BodyParts = BodyParts(1 << 2);
    pub const ARM_L: BodyParts = BodyParts(1 << 3);
    pub const ARM_R: BodyParts = BodyParts(1 << 4);
    pub const HAND_L: BodyParts = BodyParts(1 << 5);
    pub const HAND_R: BodyParts = BodyParts(1 << 6);
    pub const LEG_L: BodyParts = BodyParts(1 << 7);
    pub const LEG_R: BodyParts = BodyParts(1 << 8);
    pub const FOOT_L: BodyParts = BodyParts(1 << 9);
    pub const FOOT_R: BodyParts = BodyParts(1 << 10);
    pub const ARMS: BodyParts = BodyParts(Self::ARM_L.0 | Self::ARM_R.0);
    pub const HANDS: BodyParts = BodyParts(Self::HAND_L.0 | Self::HAND_R.0);
    pub const LEGS: BodyParts = BodyParts(Self::LEG_L.0 | Self::LEG_R.0);
    pub const FEET: BodyParts = BodyParts(Self::FOOT_L.0 | Self::FOOT_R.0);
    pub const ALL: BodyParts = BodyParts((1 << 11) - 1);

    pub fn contains(self, other: BodyParts) -> bool {
        self.0 & other.0 == other.0
    }

    /// Index of the single part a joint moves (`log2` of its bit).
    fn index_of_joint(names: &[&str], parents: &[Option<usize>], mut i: usize) -> u8 {
        loop {
            let part = match names[i] {
                "Head" => Some(0),
                "Neck" => Some(1),
                "Hips" | "Root" | "Spine_01" | "Spine_02" | "Spine_03" | "Clavicle_L" | "Clavicle_R" => Some(2),
                "Shoulder_L" | "Elbow_L" => Some(3),
                "Shoulder_R" | "Elbow_R" => Some(4),
                "Hand_L" => Some(5),
                "Hand_R" => Some(6),
                "UpperLeg_L" | "LowerLeg_L" => Some(7),
                "UpperLeg_R" | "LowerLeg_R" => Some(8),
                "Ankle_L" => Some(9),
                "Ankle_R" => Some(10),
                _ => None,
            };
            if let Some(p) = part {
                return p;
            }
            match parents[i] {
                Some(p) => i = p,
                None => return 2,
            }
        }
    }
}

impl core::ops::BitOr for BodyParts {
    type Output = BodyParts;
    fn bitor(self, o: BodyParts) -> BodyParts {
        BodyParts(self.0 | o.0)
    }
}

/// Part index (see [`BodyParts`]) per joint of a skeleton.
pub fn joint_parts(sk: &Skeleton) -> Vec<u8> {
    (0..sk.names.len()).map(|i| BodyParts::index_of_joint(&sk.names, &sk.parents, i)).collect()
}

/// A shape in the [`DecalAtlas`]: a built-in one (the constants) or one added by the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DecalMask(pub u8);

impl DecalMask {
    /// The whole decal rectangle (rounded corners).
    pub const SOLID: DecalMask = DecalMask(0);
    /// A round blob; soft with a high `softness` (blush, bruises, grime).
    pub const SOFT: DecalMask = DecalMask(1);
    pub const EYESHADOW: DecalMask = DecalMask(2);
    pub const EYELINER: DecalMask = DecalMask(3);
    const DESIGNS: u8 = 4;
    /// Three liquid splats with droplets.
    pub const SPLATS: [DecalMask; 3] = [DecalMask(24), DecalMask(25), DecalMask(26)];
    /// A splat running down in streaks.
    pub const DRIPS: DecalMask = DecalMask(27);
    /// A streaky wipe.
    pub const SMEAR: DecalMask = DecalMask(28);
    /// Scattered small dots.
    pub const SPECKS: DecalMask = DecalMask(29);
    /// A big irregular patch.
    pub const PATCH: DecalMask = DecalMask(30);
    /// A thin cut.
    pub const SLASH: DecalMask = DecalMask(31);
    /// Number of built-in masks; game masks start here.
    pub const BUILTIN: u8 = 32;

    /// The mask of a tattoo design.
    pub fn design(d: TattooDesign) -> DecalMask {
        let i = TattooDesign::ALL.iter().position(|&x| x == d).unwrap_or(0);
        DecalMask(Self::DESIGNS + i as u8)
    }

    /// Atlas cell origin (uv) of this mask.
    fn cell(self) -> Vec2 {
        let i = self.0 as usize % (masks::GRID * masks::GRID);
        Vec2::new((i % masks::GRID) as f32, (i / masks::GRID) as f32) / masks::GRID as f32
    }
}

/// How a decal combines with the surface colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DecalBlend {
    /// Paint over it (ink, blood, mud, paint).
    #[default]
    Paint,
    /// Darken / tint it (dirt, soot, sweat stains).
    Multiply,
}

/// Where a decal goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DecalAt {
    /// A named spot of the body (the same spots tattoos use). Limb spots wrap around the limb.
    Spot(BodySpot),
    /// Any point: `offset` from `bone`'s bind-pose position (model axes, meters), projected
    /// along `-normal` (the surface normal there, in the bind pose). Usually made by
    /// [`CharacterParts::decal_at_world`](crate::CharacterParts::decal_at_world) from a hit.
    Point { bone: Bone, offset: Vec3, normal: Vec3, parts: BodyParts },
}

/// A shape painted on a character. See the [module docs](self).
#[derive(Debug, Clone, PartialEq)]
pub struct Decal {
    pub mask: DecalMask,
    pub at: DecalAt,
    /// Width and height in meters.
    pub size: Vec2,
    /// Counter-clockwise as seen from outside, radians.
    pub angle: f32,
    /// Moves it across the surface (meters, right / up as seen from outside; around the limb on
    /// limb spots).
    pub shift: Vec2,
    /// Mirror the shape.
    pub flip: bool,
    /// Colour; alpha is the opacity.
    pub color: Color,
    pub blend: DecalBlend,
    pub surfaces: Surfaces,
    /// 0 = crisp edges, up to 0.5 = fully feathered.
    pub softness: f32,
    /// Emissive strength (glowing runes): 0 = none, ~1–3 = glowing.
    pub glow: f32,
    /// 0..1: makes the surface glossy (fresh blood, wet mud, lip gloss).
    pub wet: f32,
    /// Limb spots only: repeat the shape this many times all the way around (bands). 0 = once.
    pub repeat: f32,
}

impl Decal {
    pub fn new(mask: DecalMask, at: DecalAt, size: Vec2) -> Self {
        Decal {
            mask,
            at,
            size,
            angle: 0.0,
            shift: Vec2::ZERO,
            flip: false,
            color: Color::BLACK,
            blend: DecalBlend::Paint,
            surfaces: Surfaces::ALL,
            softness: 0.0,
            glow: 0.0,
            wet: 0.0,
            repeat: 0.0,
        }
    }

    pub fn with_color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }

    pub fn with_angle(mut self, radians: f32) -> Self {
        self.angle = radians;
        self
    }

    pub fn with_shift(mut self, shift: Vec2) -> Self {
        self.shift = shift;
        self
    }

    pub fn on(mut self, surfaces: Surfaces) -> Self {
        self.surfaces = surfaces;
        self
    }

    pub fn with_blend(mut self, blend: DecalBlend) -> Self {
        self.blend = blend;
        self
    }

    pub fn with_softness(mut self, softness: f32) -> Self {
        self.softness = softness;
        self
    }

    pub fn with_glow(mut self, glow: f32) -> Self {
        self.glow = glow;
        self
    }

    pub fn with_wet(mut self, wet: f32) -> Self {
        self.wet = wet;
        self
    }

    /// A ready-made splat of `kind`, `size` meters across; `seed` picks the shape and angle.
    pub fn splat(kind: Splat, at: DecalAt, size: f32, seed: u32) -> Self {
        let mut rng = crate::random::Rng::new(seed as u64 ^ 0x5EED_DECA);
        let angle = rng.range(-core::f32::consts::PI, core::f32::consts::PI);
        let splat = rng.pick(&DecalMask::SPLATS);
        let srgb = |r, g, b, a| Color::srgba_u8(r, g, b, a);
        let d = |mask| Decal::new(mask, at, Vec2::splat(size)).with_angle(angle).with_shift(Vec2::ZERO);
        match kind {
            Splat::Blood => d(if rng.chance(0.25) { DecalMask::DRIPS } else { splat }).with_angle(if rng.chance(0.25) { 0.0 } else { angle }).with_color(srgb(112, 8, 14, 235)).with_wet(0.7),
            Splat::DriedBlood => d(splat).with_color(srgb(70, 18, 16, 220)).with_softness(0.02),
            Splat::Mud => d(rng.pick(&[DecalMask::PATCH, DecalMask::SMEAR, splat])).with_color(srgb(88, 64, 42, 235)).with_wet(0.25).with_softness(0.03),
            Splat::Dirt => d(rng.pick(&[DecalMask::PATCH, DecalMask::SPECKS])).with_color(srgb(150, 128, 104, 200)).with_blend(DecalBlend::Multiply).with_softness(0.3),
            Splat::Soot => d(DecalMask::PATCH).with_color(srgb(48, 44, 42, 220)).with_blend(DecalBlend::Multiply).with_softness(0.4),
            Splat::Paint(c) => d(splat).with_color(c).with_wet(0.3),
            Splat::Bruise => d(DecalMask::SOFT).with_color(srgb(96, 62, 110, 140)).with_softness(0.5).on(Surfaces::SKIN),
            Splat::Cut => d(DecalMask::SLASH).with_color(srgb(120, 12, 18, 255)).with_wet(0.5).on(Surfaces::BODY | Surfaces::CLOTH | Surfaces::LEATHER),
        }
    }
}

/// Ready-made decal looks for games (see [`Decal::splat`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Splat {
    /// Fresh, glossy.
    Blood,
    DriedBlood,
    Mud,
    /// Darkens what's under it.
    Dirt,
    Soot,
    Paint(Color),
    /// Skin only, soft.
    Bruise,
    Cut,
}

/// Decals a game puts on a character, drawn over its recipe's tattoos and makeup. Change it
/// freely (push, remove, fade colours): only the material is updated, the mesh isn't rebuilt.
#[derive(Component, Debug, Clone, Default, PartialEq, Deref, DerefMut)]
pub struct CharacterDecals(pub Vec<Decal>);

impl CharacterDecals {
    /// How many game decals [`CharacterDecals::add`] keeps.
    pub const KEEP: usize = 24;

    /// Add a decal, dropping the oldest ones beyond [`CharacterDecals::KEEP`].
    pub fn add(&mut self, decal: Decal) {
        self.0.push(decal);
        if self.0.len() > Self::KEEP {
            let extra = self.0.len() - Self::KEEP;
            self.0.drain(..extra);
        }
    }
}

/// Where a spot sits and how decals are projected onto it (bind pose, model space).
#[derive(Debug, Clone, Copy)]
pub struct SpotFrame {
    pub center: Vec3,
    /// Image up (flat spots) or the limb's axis, pointing up / towards the body (wrapped spots).
    pub up: Vec3,
    /// Out of the surface, towards the viewer.
    pub out: Vec3,
    /// Wrapped around `up` (limbs, torso, neck) instead of projected flat.
    pub wrap: bool,
    /// Flat: how far in front of / behind `center` surfaces are painted. Wrapped: the radius.
    pub depth: f32,
    pub parts: BodyParts,
    /// Natural decal size on this spot (meters).
    pub size: f32,
    /// Built-in shift of this spot inside its frame (e.g. one side of the chest).
    pub shift: Vec2,
    /// How far tattoo sliders can move a decal (meters, each way).
    pub reach: Vec2,
}

impl SpotFrame {
    pub fn of(spot: BodySpot, sk: &Skeleton, face: &FaceLandmarks, scale: f32) -> SpotFrame {
        use BodySpot::*;
        let s = scale;
        let p = |b: Bone| sk.pos(b);
        let lerp = |a: Vec3, b: Vec3, t: f32| a.lerp(b, t);
        let base = SpotFrame { center: Vec3::ZERO, up: Vec3::Y, out: Vec3::Z, wrap: true, depth: 0.32 * s, parts: BodyParts::TORSO, size: 0.2 * s, shift: Vec2::ZERO, reach: Vec2::new(0.12, 0.08) * s };
        let chest_y = lerp(p(Bone::Spine2), p(Bone::ClavicleL), 0.5).y;
        let belly_y = lerp(p(Bone::Hips), p(Bone::Spine2), 0.55).y;
        let torso = |y: f32, z: f32, out: Vec3| SpotFrame { center: Vec3::new(0.0, y, z), out, ..base };
        let limb = |a: Bone, b: Bone, t: f32, out: Vec3, size: f32, reach: Vec2, depth: f32, parts: BodyParts| {
            let (pa, pb) = (p(a), p(b));
            SpotFrame { center: lerp(pa, pb, t), up: (pa - pb).normalize(), out, wrap: true, depth: depth * s, parts, size: size * s, shift: Vec2::ZERO, reach: reach * s }
        };
        let hs = face.head_scale;
        let face_spot = |center: Vec3, out: Vec3, size: f32, reach: Vec2| SpotFrame {
            center,
            up: Vec3::Y,
            out: out.normalize(),
            wrap: false,
            depth: 0.05 * hs,
            parts: BodyParts::HEAD,
            size: size * hs,
            shift: Vec2::ZERO,
            reach: reach * hs,
        };
        let arm = |left: bool, which: u8| {
            let (sh, el, ha, part, hand) =
                if left { (Bone::ShoulderL, Bone::ElbowL, Bone::HandL, BodyParts::ARM_L, BodyParts::HAND_L) } else { (Bone::ShoulderR, Bone::ElbowR, Bone::HandR, BodyParts::ARM_R, BodyParts::HAND_R) };
            match which {
                0 => SpotFrame { center: p(sh) + (p(el) - p(sh)).normalize() * 0.04 * s, ..limb(sh, el, 0.0, Vec3::Y, 0.13, Vec2::new(0.08, 0.05), 0.16, part | BodyParts::TORSO) },
                1 => limb(sh, el, 0.5, Vec3::Y, 0.12, Vec2::new(0.12, 0.08), 0.14, part | BodyParts::TORSO),
                2 => limb(el, ha, 0.5, Vec3::Y, 0.11, Vec2::new(0.1, 0.07), 0.12, part | hand),
                _ => {
                    let along = (p(ha) - p(el)).normalize();
                    SpotFrame { center: p(ha) + along * 0.045 * s, up: along, out: Vec3::Y, wrap: false, depth: 0.06 * s, parts: hand | part, size: 0.075 * s, shift: Vec2::ZERO, reach: Vec2::splat(0.03 * s) }
                }
            }
        };
        let leg = |left: bool, shin: bool| {
            let (up, lo, an, part, foot) =
                if left { (Bone::UpperLegL, Bone::LowerLegL, Bone::AnkleL, BodyParts::LEG_L, BodyParts::FOOT_L) } else { (Bone::UpperLegR, Bone::LowerLegR, Bone::AnkleR, BodyParts::LEG_R, BodyParts::FOOT_R) };
            if shin { limb(lo, an, 0.4, Vec3::Z, 0.12, Vec2::new(0.12, 0.1), 0.16, part | foot) } else { limb(up, lo, 0.45, Vec3::Z, 0.15, Vec2::new(0.14, 0.1), 0.2, part | BodyParts::TORSO) }
        };
        let side_out = |sx: f32| Vec3::new(sx * 0.6, 0.0, 1.0);
        let chest_z = p(Bone::Spine3).z + 0.02 * s;
        match spot {
            Chest => torso(chest_y, chest_z, Vec3::Z),
            // The character faces +Z, so its left (+X) is on the viewer's right (+x).
            ChestL => SpotFrame { size: 0.13 * s, shift: Vec2::new(0.075, 0.02) * s, reach: Vec2::splat(0.06 * s), ..torso(chest_y, chest_z, Vec3::Z) },
            ChestR => SpotFrame { size: 0.13 * s, shift: Vec2::new(-0.075, 0.02) * s, reach: Vec2::splat(0.06 * s), ..torso(chest_y, chest_z, Vec3::Z) },
            Belly => SpotFrame { size: 0.17 * s, ..torso(belly_y, p(Bone::Spine1).z + 0.02 * s, Vec3::Z) },
            UpperBack => SpotFrame { size: 0.23 * s, reach: Vec2::new(0.12, 0.1) * s, ..torso(chest_y, chest_z, Vec3::NEG_Z) },
            LowerBack => SpotFrame { size: 0.17 * s, ..torso(belly_y, p(Bone::Spine1).z + 0.02 * s, Vec3::NEG_Z) },
            Neck => SpotFrame { size: 0.08 * s, depth: 0.12 * s, parts: BodyParts::NECK, reach: Vec2::new(0.08, 0.03) * s, ..torso(lerp(p(Bone::Neck), p(Bone::Head), 0.35).y, p(Bone::Neck).z, Vec3::Z) },
            ShoulderL => arm(true, 0),
            ShoulderR => arm(false, 0),
            UpperArmL => arm(true, 1),
            UpperArmR => arm(false, 1),
            ForearmL => arm(true, 2),
            ForearmR => arm(false, 2),
            HandL => arm(true, 3),
            HandR => arm(false, 3),
            ThighL => leg(true, false),
            ThighR => leg(false, false),
            ShinL => leg(true, true),
            ShinR => leg(false, true),
            Forehead => face_spot(face.forehead, Vec3::Z, 0.06, Vec2::new(0.04, 0.02)),
            Eyes => SpotFrame { size: 0.07 * hs, ..face_spot((face.eyes[0] + face.eyes[1]) * 0.5, Vec3::Z, 0.07, Vec2::new(0.02, 0.03)) },
            CheekL => face_spot(face.cheeks[0], side_out(1.0), 0.05, Vec2::new(0.025, 0.03)),
            CheekR => face_spot(face.cheeks[1], side_out(-1.0), 0.05, Vec2::new(0.025, 0.03)),
            Chin => face_spot(face.chin, Vec3::Z, 0.045, Vec2::splat(0.02)),
        }
    }

    /// Size multiplier for spots that are wider than tall (the band across the eyes).
    fn aspect(spot: BodySpot) -> Vec2 {
        match spot {
            BodySpot::Eyes => Vec2::new(2.0, 0.6),
            _ => Vec2::ONE,
        }
    }
}

impl BodySpot {
    /// The same spot on the other side, if it has one.
    pub fn mirrored(self) -> Option<BodySpot> {
        use BodySpot::*;
        Some(match self {
            ChestL => ChestR,
            ChestR => ChestL,
            ShoulderL => ShoulderR,
            ShoulderR => ShoulderL,
            UpperArmL => UpperArmR,
            UpperArmR => UpperArmL,
            ForearmL => ForearmR,
            ForearmR => ForearmL,
            HandL => HandR,
            HandR => HandL,
            ThighL => ThighR,
            ThighR => ThighL,
            ShinL => ShinR,
            ShinR => ShinL,
            CheekL => CheekR,
            CheekR => CheekL,
            _ => return None,
        })
    }

    /// "UpperArmL" -> "Upper arm (left)".
    pub fn pretty(self) -> String {
        let name = self.label();
        let (base, side) = match name.strip_suffix('L') {
            Some(b) if b.ends_with(|c: char| c.is_lowercase()) => (b, Some("left")),
            _ => match name.strip_suffix('R') {
                Some(b) if b.ends_with(|c: char| c.is_lowercase()) => (b, Some("right")),
                _ => (name, None),
            },
        };
        let mut out = String::new();
        for (i, c) in base.chars().enumerate() {
            if i > 0 && c.is_uppercase() {
                out.push(' ');
                out.extend(c.to_lowercase());
            } else {
                out.push(c);
            }
        }
        match side {
            Some(side) => format!("{out} ({side})"),
            None => out,
        }
    }
}

fn srgb(c: [u8; 3], a: f32) -> Color {
    Color::srgba_u8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// The decals a recipe's tattoos, face paint and makeup make on its generated body, in drawing
/// order.
pub fn markings_decals(m: &Markings, sk: &Skeleton, face: &FaceLandmarks, scale: f32) -> Vec<Decal> {
    let mut out = Vec::new();
    let head = sk.pos(Bone::Head);
    let mk = &m.makeup;
    let hs = face.head_scale;
    // Eyes, character's left first. The masks have the outer corner on +x (the viewer's right),
    // where the character's left eye has it; the right eye's shapes are mirrored.
    for (i, &eye) in face.eyes.iter().enumerate() {
        let (flip, angle) = if i == 0 { (false, face.eye_tilt) } else { (true, -face.eye_tilt) };
        let half = face.eye_half;
        let at = |p: Vec3| DecalAt::Point { bone: Bone::Head, offset: p - head, normal: Vec3::new(if i == 0 { 0.25 } else { -0.25 }, 0.0, 1.0), parts: BodyParts::HEAD };
        if mk.eyeshadow.is_on() {
            let mut d = Decal::new(DecalMask::EYESHADOW, at(eye + Vec3::Y * half.y * 0.8), Vec2::new(half.x * 2.7, half.y * 2.0 + 0.016 * hs))
                .with_color(srgb(mk.eyeshadow.color, mk.eyeshadow.amount.f() * 0.85))
                .with_angle(angle)
                .with_softness(0.3)
                .on(Surfaces::SKIN);
            d.flip = flip;
            out.push(d);
        }
        if mk.eyeliner.is_on() {
            let mut d = Decal::new(DecalMask::EYELINER, at(eye), Vec2::new(half.x * 2.0 / 0.6, half.y * 2.0 / 0.33).max(Vec2::splat(0.004 * hs)))
                .with_color(srgb(mk.eyeliner.color, mk.eyeliner.amount.f()))
                .with_angle(angle)
                .on(Surfaces::SKIN);
            d.flip = flip;
            out.push(d);
        }
    }
    if mk.blush.is_on() {
        for (i, &cheek) in face.cheeks.iter().enumerate() {
            let sx = if i == 0 { 1.0 } else { -1.0 };
            let at = DecalAt::Point { bone: Bone::Head, offset: cheek - head, normal: Vec3::new(sx * 0.6, 0.0, 1.0), parts: BodyParts::HEAD };
            out.push(Decal::new(DecalMask::SOFT, at, Vec2::splat(0.075 * hs)).with_color(srgb(mk.blush.color, mk.blush.amount.f() * 0.6)).with_softness(0.5).on(Surfaces::SKIN));
        }
    }
    if mk.lipstick.is_on() {
        let at = DecalAt::Point { bone: Bone::Head, offset: face.mouth - head, normal: Vec3::Z, parts: BodyParts::HEAD };
        out.push(Decal::new(DecalMask::SOLID, at, Vec2::new(face.mouth_half_width * 2.8, 0.035 * hs)).with_color(srgb(mk.lipstick.color, mk.lipstick.amount.f())).with_wet(0.35).on(Surfaces::LIPS));
    }
    for t in &m.tattoos {
        let mut copies = vec![(t.spot, false)];
        if t.mirror
            && let Some(other) = t.spot.mirrored()
        {
            copies.push((other, true));
        }
        for (spot, mirrored) in copies {
            let f = SpotFrame::of(spot, sk, face, scale);
            let mut d = Decal::new(DecalMask::design(t.design), DecalAt::Spot(spot), Vec2::ONE);
            d.size = Vec2::splat(libm::exp2f(t.size.c()) * f.size) * SpotFrame::aspect(spot);
            d.shift = Vec2::new(t.x.c(), t.y.c()) * f.reach;
            d.angle = t.angle.c() * core::f32::consts::PI;
            if mirrored {
                d.flip = true;
                d.angle = -d.angle;
                d.shift.x = -d.shift.x;
            }
            d.color = srgb(t.color, t.opacity.f());
            d.surfaces = Surfaces::SKIN;
            d.glow = if t.glow { 2.0 } else { 0.0 };
            if t.design == TattooDesign::Band {
                d.repeat = 3.0;
            }
            out.push(d);
        }
    }
    out
}

/// One decal as the shader reads it.
#[derive(ShaderType, Debug, Clone, Copy, Default, PartialEq)]
pub struct GpuDecal {
    /// Bind pose (model space) -> decal space (x right and y up as seen from outside, z out of
    /// the surface).
    pub to_decal: Mat4,
    /// size.xy, shift.xy
    pub size: Vec4,
    /// cos(angle), sin(angle), flip, repeat
    pub turn: Vec4,
    /// depth, softness, wrap, blend
    pub shape: Vec4,
    /// linear rgb, opacity
    pub color: Vec4,
    /// atlas cell uv origin, glow, wet
    pub look: Vec4,
    /// surfaces, body parts
    pub masks: UVec4,
}

/// The decals of one character, as uploaded.
#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
pub struct DecalUniform {
    /// x = number of decals.
    pub count: UVec4,
    pub decals: [GpuDecal; MAX_DECALS],
}

impl Default for DecalUniform {
    fn default() -> Self {
        DecalUniform { count: UVec4::ZERO, decals: [GpuDecal::default(); MAX_DECALS] }
    }
}

/// Resolve a decal against a character's skeleton (bind pose).
pub fn gpu_decal(d: &Decal, sk: &Skeleton, face: &FaceLandmarks, scale: f32) -> GpuDecal {
    let (frame, size, shift) = match d.at {
        DecalAt::Spot(spot) => {
            let f = SpotFrame::of(spot, sk, face, scale);
            (f, d.size, f.shift + d.shift)
        }
        DecalAt::Point { bone, offset, normal, parts } => {
            let center = sk.pos(bone) + offset;
            let out = normal.normalize_or(Vec3::Z);
            let up = if out.y.abs() > 0.9 { Vec3::Z } else { Vec3::Y };
            let f = SpotFrame { center, up, out, wrap: false, depth: d.size.max_element() * 0.6 + 0.01, parts, size: 0.0, shift: Vec2::ZERO, reach: Vec2::ZERO };
            (f, d.size, d.shift)
        }
    };
    let out = frame.out.normalize();
    // Flat: `up` is the image's up made perpendicular to `out`. Wrapped: `up` is the axis and
    // `out` is made perpendicular to it.
    let (up, out) = if frame.wrap {
        let up = frame.up.normalize();
        (up, (out - up * out.dot(up)).normalize())
    } else {
        ((frame.up - out * frame.up.dot(out)).normalize(), out)
    };
    // The viewer's right when looking at the surface from outside.
    let right = up.cross(out);
    let world_from_decal = Mat4::from_cols(right.extend(0.0), up.extend(0.0), out.extend(0.0), frame.center.extend(1.0));
    let lin = d.color.to_linear();
    let cell = d.mask.cell();
    GpuDecal {
        to_decal: world_from_decal.inverse(),
        size: Vec4::new(size.x.max(1e-4), size.y.max(1e-4), shift.x, shift.y),
        turn: Vec4::new(libm::cosf(d.angle), libm::sinf(d.angle), if d.flip { 1.0 } else { 0.0 }, if frame.wrap { d.repeat } else { 0.0 }),
        shape: Vec4::new(frame.depth, d.softness.clamp(0.0, 0.5), if frame.wrap { 1.0 } else { 0.0 }, if d.blend == DecalBlend::Multiply { 1.0 } else { 0.0 }),
        color: Vec4::new(lin.red, lin.green, lin.blue, lin.alpha),
        look: Vec4::new(cell.x, cell.y, d.glow.max(0.0), d.wet.clamp(0.0, 1.0)),
        masks: UVec4::new(d.surfaces.0 as u32, frame.parts.0 as u32, 0, 0),
    }
}

/// The material extension that draws decals (bound next to the `StandardMaterial`).
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[uniform(100, DecalUniform)]
pub struct DecalMaterial {
    pub decals: DecalUniform,
    #[texture(101)]
    #[sampler(102)]
    pub masks: Handle<Image>,
}

impl AsBindGroupShaderType<DecalUniform> for DecalMaterial {
    fn as_bind_group_shader_type(&self, _images: &bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>) -> DecalUniform {
        self.decals
    }
}

pub(crate) const DECAL_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("6f0d3c2e-8a1b-4f57-9a43-1c5e2b7d9e10");

impl MaterialExtension for DecalMaterial {
    fn fragment_shader() -> ShaderRef {
        DECAL_SHADER.into()
    }
}

/// The material of generated characters: flat, matte, vertex-coloured, with decals.
pub type CharacterMaterial = ExtendedMaterial<StandardMaterial, DecalMaterial>;

pub(crate) fn new_material(masks: Handle<Image>) -> CharacterMaterial {
    ExtendedMaterial {
        base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 1.0, metallic: 0.0, reflectance: 0.2, ..default() },
        extension: DecalMaterial { decals: DecalUniform::default(), masks },
    }
}

/// The texture with every decal mask (built-in shapes and game-added ones).
#[derive(Resource)]
pub struct DecalAtlas {
    image: Handle<Image>,
    /// CPU copy (`ATLAS`² single channel), for adding masks and for UI previews.
    pixels: Vec<u8>,
    next: u8,
}

fn atlas_image(pixels: &[u8]) -> Image {
    let mut img = Image::new(
        Extent3d { width: masks::ATLAS as u32, height: masks::ATLAS as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        pixels.to_vec(),
        TextureFormat::R8Unorm,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::linear();
    img
}

impl FromWorld for DecalAtlas {
    fn from_world(world: &mut World) -> Self {
        let mut pixels = vec![0u8; masks::ATLAS * masks::ATLAS];
        for (i, shape) in masks::builtin().iter().enumerate() {
            write_cell(&mut pixels, i, &masks::rasterize(shape.as_ref()));
        }
        let image = world.resource_mut::<Assets<Image>>().add(atlas_image(&pixels));
        DecalAtlas { image, pixels, next: DecalMask::BUILTIN }
    }
}

fn write_cell(pixels: &mut [u8], index: usize, cell: &[u8]) {
    let (cx, cy) = (index % masks::GRID * masks::CELL, index / masks::GRID * masks::CELL);
    for row in 0..masks::CELL {
        let start = (cy + row) * masks::ATLAS + cx;
        pixels[start..start + masks::CELL].copy_from_slice(&cell[row * masks::CELL..(row + 1) * masks::CELL]);
    }
}

impl DecalAtlas {
    pub fn image(&self) -> &Handle<Image> {
        &self.image
    }

    /// The `CELL`² pixels of a mask (rows top-down; 128 = edge), e.g. for UI previews.
    pub fn mask_pixels(&self, mask: DecalMask) -> Vec<u8> {
        let i = mask.0 as usize;
        let (cx, cy) = (i % masks::GRID * masks::CELL, i / masks::GRID * masks::CELL);
        (0..masks::CELL).flat_map(|row| self.pixels[(cy + row) * masks::ATLAS + cx..][..masks::CELL].iter().copied()).collect()
    }

    /// Add a shape given as a signed distance (negative inside) over -1..=1 (y up). Keep it
    /// inside about ±0.85. `None` when the atlas is full.
    pub fn add_mask(&mut self, images: &mut Assets<Image>, sdf: impl Fn(Vec2) -> f32) -> Option<DecalMask> {
        let cell = masks::rasterize(&sdf);
        self.add_cell(images, &cell)
    }

    /// Add a shape from a single-channel image (`width`×`height`, rows top-down; above 128 =
    /// inside). Plain alpha works; a distance-field image keeps edges crisp when magnified.
    pub fn add_image(&mut self, images: &mut Assets<Image>, width: usize, height: usize, pixels: &[u8]) -> Option<DecalMask> {
        if width == 0 || height == 0 || pixels.len() < width * height {
            return None;
        }
        let n = masks::CELL;
        let cell: Vec<u8> = (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) * width / n, (i / n) * height / n);
                pixels[y * width + x]
            })
            .collect();
        self.add_cell(images, &cell)
    }

    fn add_cell(&mut self, images: &mut Assets<Image>, cell: &[u8]) -> Option<DecalMask> {
        if self.next as usize >= masks::GRID * masks::GRID {
            return None;
        }
        let mask = DecalMask(self.next);
        self.next += 1;
        write_cell(&mut self.pixels, mask.0 as usize, cell);
        if let Some(mut img) = images.get_mut(&self.image) {
            *img = atlas_image(&self.pixels);
        }
        Some(mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{Recipe, Tattoo};

    #[test]
    fn masks_fit_the_atlas() {
        assert_eq!(masks::builtin().len(), DecalMask::BUILTIN as usize);
        assert_eq!(DecalMask::design(*TattooDesign::ALL.last().unwrap()).0 + 1, DecalMask::SPLATS[0].0);
        for (i, shape) in masks::builtin().iter().enumerate() {
            let cell = masks::rasterize(shape.as_ref());
            let inside = cell.iter().filter(|&&v| v > 128).count();
            assert!(inside > 100, "mask {i} is (almost) empty");
            // The border must read "outside", or neighbours bleed in.
            for k in 0..masks::CELL {
                for v in [cell[k], cell[(masks::CELL - 1) * masks::CELL + k], cell[k * masks::CELL], cell[k * masks::CELL + masks::CELL - 1]] {
                    // The band tiles horizontally, so its left / right edges are inside.
                    assert!(v < 128 || i == DecalMask::design(TattooDesign::Band).0 as usize, "mask {i} touches the cell border");
                }
            }
        }
    }

    #[test]
    fn spots_and_markings_resolve() {
        let mut r = Recipe::random(3);
        r.markings.tattoos = BodySpot::ALL.iter().map(|&spot| Tattoo { spot, mirror: true, ..Default::default() }).collect();
        r.markings.makeup.eyeliner.amount = crate::recipe::u8n(1.0);
        let g = crate::generate::generate(&r);
        let scale = crate::generate::proportions(&r).scale;
        for d in markings_decals(&r.markings, &g.skeleton, &g.face, scale) {
            let gd = gpu_decal(&d, &g.skeleton, &g.face, scale);
            assert!(gd.to_decal.to_cols_array().iter().all(|x| x.is_finite()), "{d:?}");
            assert!(gd.size.x > 0.0 && gd.size.y > 0.0);
        }
    }
}

#[cfg(test)]
mod dump {
    /// `DUMP_DECAL_ATLAS=path.pgm cargo test dump_atlas` writes the built-in masks (for looking at them).
    #[test]
    fn dump_atlas() {
        let Ok(path) = std::env::var("DUMP_DECAL_ATLAS") else { return };
        let mut pixels = vec![0u8; super::masks::ATLAS * super::masks::ATLAS];
        for (i, shape) in super::masks::builtin().iter().enumerate() {
            super::write_cell(&mut pixels, i, &super::masks::rasterize(shape.as_ref()));
        }
        let mut out = format!("P5 {} {} 255\n", super::masks::ATLAS, super::masks::ATLAS).into_bytes();
        out.extend(pixels.iter().map(|&v| if v > 128 { 255 } else { v / 3 }));
        std::fs::write(path, out).unwrap();
    }
}
