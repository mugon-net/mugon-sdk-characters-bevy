//! The recipe: everything needed to rebuild a character.

use serde::{Deserialize, Serialize};

use crate::palette::Palette;

/// A 0..=1 slider stored as one byte, so recipes are compact and exactly reproducible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Unorm8(pub u8);

impl Unorm8 {
    pub fn f(self) -> f32 {
        self.0 as f32 / 255.0
    }

    pub fn from_f32(v: f32) -> Self {
        Unorm8((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
    }

    /// The slider as -1..=1 around its middle (128 = exactly 0), for "less / more than usual"
    /// sliders whose default is the middle.
    pub fn c(self) -> f32 {
        ((self.0 as f32 - 128.0) / 127.0).max(-1.0)
    }
}

/// The middle of a centered slider (see [`Unorm8::c`]).
pub const MID: Unorm8 = Unorm8(128);

/// Shorthand for [`Unorm8::from_f32`].
pub fn u8n(v: f32) -> Unorm8 {
    Unorm8::from_f32(v)
}

/// Body sliders, all normalized to 0..=1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyParams {
    /// 0 = feminine, 1 = masculine.
    pub masculinity: Unorm8,
    pub height: Unorm8,
    /// 0 = thin, 1 = heavy.
    pub weight: Unorm8,
    pub muscle: Unorm8,
    pub head_size: Unorm8,
    // Proportions on top of the body type, centered (middle = what the body type gives).
    /// Bust / chest size, independent of the body type (0 = flat).
    pub chest: Unorm8,
    pub shoulders: Unorm8,
    pub waist: Unorm8,
    pub hips: Unorm8,
    /// Leg length relative to the torso.
    pub legs: Unorm8,
}

impl Default for BodyParams {
    fn default() -> Self {
        Self {
            masculinity: u8n(1.0),
            height: u8n(0.5),
            weight: u8n(0.3),
            muscle: u8n(0.4),
            head_size: u8n(0.5),
            chest: MID,
            shoulders: MID,
            waist: MID,
            hips: MID,
            legs: MID,
        }
    }
}

/// Head and face sliders, all normalized to 0..=1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeadParams {
    pub jaw_width: Unorm8,
    pub chin: Unorm8,
    pub nose_size: Unorm8,
    pub eye_spacing: Unorm8,
    pub brow_thickness: Unorm8,
    // Everything below is centered (middle = the plain default look).
    pub eye_size: Unorm8,
    pub eye_height: Unorm8,
    /// Outer corners down (0) or up (1).
    pub eye_tilt: Unorm8,
    pub eye_style: EyeStyle,
    pub brow_style: BrowStyle,
    pub brow_height: Unorm8,
    /// Inner ends up (0, worried) or down (1, stern).
    pub brow_tilt: Unorm8,
    pub nose_style: NoseStyle,
    pub nose_width: Unorm8,
    pub nose_length: Unorm8,
    pub mouth_style: MouthStyle,
    pub mouth_width: Unorm8,
    pub lips: Unorm8,
    pub ear_style: EarStyle,
    pub ear_size: Unorm8,
    pub cheeks: Unorm8,
    #[serde(default)]
    pub head_shape: HeadShape,
}

impl Default for HeadParams {
    fn default() -> Self {
        Self {
            jaw_width: u8n(0.5),
            chin: u8n(0.5),
            nose_size: u8n(0.5),
            eye_spacing: u8n(0.5),
            brow_thickness: u8n(0.5),
            eye_size: MID,
            eye_height: MID,
            eye_tilt: MID,
            eye_style: EyeStyle::default(),
            brow_style: BrowStyle::default(),
            brow_height: MID,
            brow_tilt: MID,
            nose_style: NoseStyle::default(),
            nose_width: MID,
            nose_length: MID,
            mouth_style: MouthStyle::default(),
            mouth_width: MID,
            lips: MID,
            ear_style: EarStyle::default(),
            ear_size: MID,
            cheeks: MID,
            head_shape: HeadShape::default(),
        }
    }
}

/// Style enums. Every variant has a stable id used by character codes (see
/// docs/CODE_FORMAT.md):
/// - ids are never reused or renumbered; a new variant takes the next unused id;
/// - the declaration order only affects UI order (the first variant is the default, which is
///   also what unknown ids decode to, so keep it a plain, safe option);
/// - removing a variant moves its id to `retired { id => Replacement }`, so old codes still
///   load (as the replacement) and the id can't be reused.
macro_rules! style_enum {
    ($(#[$m:meta])* $name:ident { $($v:ident = $id:literal),+ $(,)? }) => {
        style_enum!($(#[$m])* $name { $($v = $id),+ } retired {});
    };
    ($(#[$m:meta])* $name:ident { $($v:ident = $id:literal),+ $(,)? } retired { $($rid:literal => $to:ident),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
        pub enum $name {
            #[default]
            $($v),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];
            /// Ids of removed variants (never reuse them).
            pub const RETIRED_IDS: &'static [u8] = &[$($rid),*];

            pub fn label(self) -> &'static str {
                match self {
                    $($name::$v => stringify!($v)),+
                }
            }

            /// Stable id for character codes.
            pub fn id(self) -> u8 {
                match self {
                    $($name::$v => $id),+
                }
            }

            /// Variant for an id; retired ids map to their replacement, unknown ids to `None`.
            pub fn from_id(id: u8) -> Option<Self> {
                match id {
                    $($id => Some($name::$v),)+
                    $($rid => Some($name::$to),)*
                    _ => None,
                }
            }
        }
    };
}

style_enum!(HairStyle { Short = 0, Bald = 1, Buzz = 2, Swept = 3, Spiky = 7, Mohawk = 8, Bob = 9, Long = 4, Afro = 10, Ponytail = 5, Pigtails = 11, Braid = 12, Bun = 6 });
style_enum!(BeardStyle { None = 0, Stubble = 1, Short = 2, Full = 3, Goatee = 5, Chinstrap = 6, Sideburns = 7, Mustache = 4, Handlebar = 8 });
style_enum!(TopStyle { Shirt = 0, Tunic = 1, Robe = 2, Dress = 4, Coat = 5, Tabard = 6, Bare = 3 });
style_enum!(SleeveStyle { Long = 0, Elbow = 3, Short = 1, Puffed = 4, None = 2 });
style_enum!(BottomStyle { Trousers = 0, Baggy = 4, Shorts = 1, Skirt = 2, LongSkirt = 3 });
style_enum!(FootStyle { Boots = 0, HighBoots = 1, Shoes = 2, Sandals = 3, Barefoot = 4 });
style_enum!(HatStyle { None = 0, Hood = 1, Wizard = 2, Cap = 3, Bandana = 4, Headband = 5, Brimmed = 6, Helmet = 7, Circlet = 8 });
style_enum!(EyeStyle { Slit = 0, Round = 1, Almond = 2, Sleepy = 3, Lashes = 4, Wide = 5, Happy = 6, Angry = 7 });
style_enum!(BrowStyle { Straight = 0, Arched = 1, Angled = 2, Tapered = 3, Bushy = 4, Thin = 5, Unibrow = 6 });
style_enum!(NoseStyle { Wedge = 0, Button = 1, Hooked = 2, Broad = 3, Pointed = 4, Snub = 5 });
style_enum!(MouthStyle { Neutral = 0, Smile = 1, Frown = 2, Smirk = 3, Pout = 4, OpenGrin = 5, Surprised = 6, TongueOut = 7 });
style_enum!(HeadShape { Classic = 0, Round = 1, Square = 2, Long = 3, Heart = 4 });
style_enum!(
    /// The eye patch covers the character's left eye.
    Eyewear { None = 0, RoundGlasses = 1, SquareGlasses = 2, Sunglasses = 3, EyePatch = 4 }
);
style_enum!(EarStyle { Round = 0, Pointed = 1, Elf = 2 });
style_enum!(
    /// Tattoo and face paint designs (see [`crate::decal::DecalMask::design`]).
    TattooDesign {
        Tribal = 0, Band = 1, Runes = 2, Sun = 3, Moon = 4, Star = 5, Spiral = 6, Triskele = 7, Skull = 8, Dagger = 9, Heart = 10, Feather = 11,
        Eye = 12, Paw = 13, Claws = 14, Stripes = 15, Dots = 16, Chevrons = 17, Diamond = 18, Scar = 19
    }
);
style_enum!(
    /// Where a tattoo sits. `L` / `R` are the character's own left and right.
    BodySpot {
        Chest = 0, ChestL = 1, ChestR = 2, Belly = 3, UpperBack = 4, LowerBack = 5, Neck = 6, ShoulderL = 7, ShoulderR = 8, UpperArmL = 9, UpperArmR = 10,
        ForearmL = 11, ForearmR = 12, HandL = 13, HandR = 14, ThighL = 15, ThighR = 16, ShinL = 17, ShinR = 18, Forehead = 19, Eyes = 20, CheekL = 21,
        CheekR = 22, Chin = 23
    }
);

impl HatStyle {
    /// Covers the crown, so the hair hugs the head and only shows below the rim.
    pub fn covers_crown(self) -> bool {
        matches!(self, HatStyle::Wizard | HatStyle::Cap | HatStyle::Bandana | HatStyle::Brimmed | HatStyle::Helmet)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HairParams {
    pub style: HairStyle,
    pub length: Unorm8,
    pub volume: Unorm8,
    /// Seed for clump placement jitter (stored, so codes stay stable).
    pub seed: u16,
}

impl Default for HairParams {
    fn default() -> Self {
        Self { style: HairStyle::Short, length: u8n(0.5), volume: u8n(0.5), seed: 1 }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BeardParams {
    pub style: BeardStyle,
    pub length: Unorm8,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Outfit {
    pub top: TopStyle,
    pub sleeves: SleeveStyle,
    pub vest: bool,
    pub belt: bool,
    pub bottom: BottomStyle,
    pub feet: FootStyle,
    pub bracers: bool,
    pub hat: HatStyle,
    pub cape: bool,
    pub scarf: bool,
    pub gloves: bool,
    pub pauldrons: bool,
    #[serde(default)]
    pub eyewear: Eyewear,
}

/// A tattoo or face paint: a design on a spot of the body, in one colour. Sliders are centered
/// (middle = the spot's natural size, upright, centered).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tattoo {
    pub design: TattooDesign,
    pub spot: BodySpot,
    /// sRGB ink colour.
    pub color: [u8; 3],
    /// Half to double the spot's natural size.
    pub size: Unorm8,
    /// -180° to 180°.
    pub angle: Unorm8,
    /// Shift sideways (around limbs) and up / down, within the spot's reach.
    pub x: Unorm8,
    pub y: Unorm8,
    pub opacity: Unorm8,
    /// A mirrored copy on the other side (spots with a left and a right).
    pub mirror: bool,
    /// Glows faintly (magic runes, …).
    pub glow: bool,
}

impl Default for Tattoo {
    fn default() -> Self {
        Self { design: TattooDesign::Tribal, spot: BodySpot::UpperArmL, color: [34, 40, 52], size: MID, angle: MID, x: MID, y: MID, opacity: u8n(0.9), mirror: false, glow: false }
    }
}

/// One layer of makeup: `amount` 0 = none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeupLayer {
    pub amount: Unorm8,
    /// sRGB.
    pub color: [u8; 3],
}

impl MakeupLayer {
    pub const fn none(color: [u8; 3]) -> Self {
        Self { amount: Unorm8(0), color }
    }

    pub fn is_on(&self) -> bool {
        self.amount.0 > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Makeup {
    pub eyeshadow: MakeupLayer,
    pub eyeliner: MakeupLayer,
    pub blush: MakeupLayer,
    pub lipstick: MakeupLayer,
}

impl Default for Makeup {
    fn default() -> Self {
        Self {
            eyeshadow: MakeupLayer::none([120, 80, 130]),
            eyeliner: MakeupLayer::none([24, 20, 22]),
            blush: MakeupLayer::none([214, 110, 110]),
            lipstick: MakeupLayer::none([170, 40, 56]),
        }
    }
}

impl Makeup {
    pub fn is_none(&self) -> bool {
        !(self.eyeshadow.is_on() || self.eyeliner.is_on() || self.blush.is_on() || self.lipstick.is_on())
    }
}

/// Painted on the skin: tattoos, face paint and makeup. Drawn as decals (see [`crate::decal`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Markings {
    /// At most [`Markings::MAX_TATTOOS`].
    pub tattoos: Vec<Tattoo>,
    pub makeup: Makeup,
}

impl Markings {
    pub const MAX_TATTOOS: usize = 8;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub body: BodyParams,
    pub head: HeadParams,
    pub hair: HairParams,
    pub beard: BeardParams,
    pub outfit: Outfit,
    pub palette: Palette,
    #[serde(default)]
    pub markings: Markings,
}

#[cfg(test)]
#[allow(dead_code)]
mod tests {
    use super::*;

    // "Plain" was removed: its id 1 is retired and old codes load it as `A`.
    style_enum!(TestStyle { A = 0, C = 2, D = 3 } retired { 1 => A });

    #[test]
    fn retired_ids_map_to_replacements() {
        assert_eq!(TestStyle::from_id(1), Some(TestStyle::A));
        assert_eq!(TestStyle::from_id(2), Some(TestStyle::C));
        assert_eq!(TestStyle::from_id(9), None);
        assert_eq!(TestStyle::RETIRED_IDS, &[1]);
        assert_eq!(TestStyle::C.id(), 2);
    }
}
