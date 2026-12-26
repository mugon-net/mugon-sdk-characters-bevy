//! Deterministic randomization. Seeds only *fill in* recipe values; the recipe stores the
//! results, so changing this module never changes existing characters.

use crate::palette::{ColorSlot, Palette};
use crate::recipe::{
    u8n, BeardParams, BeardStyle, BodyParams, BodySpot, BottomStyle, BrowStyle, EarStyle, EyeStyle, Eyewear, FootStyle, HairParams, HairStyle, HatStyle, HeadParams, HeadShape,
    Makeup, MakeupLayer, Markings, MouthStyle, NoseStyle, Outfit, Recipe, SleeveStyle, Tattoo, TattooDesign, TopStyle, Unorm8,
};

/// SplitMix64: tiny, fast, and fixed forever (unlike `rand`'s default generators).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in 0..1.
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }

    /// Roughly bell-shaped around the middle of lo..hi.
    pub fn bell(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.f() + self.f() + self.f()) / 3.0
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next_u64() % items.len() as u64) as usize]
    }

    pub fn u(&mut self) -> Unorm8 {
        u8n(self.f())
    }

    pub fn ubell(&mut self) -> Unorm8 {
        u8n(self.bell(0.0, 1.0))
    }

    /// Centered slider, mostly near the middle: `spread` 1 = the whole range.
    pub fn around_mid(&mut self, spread: f32) -> Unorm8 {
        u8n(0.5 + (self.bell(0.0, 1.0) - 0.5) * spread)
    }

    /// `true` with probability `p`.
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
}

pub const SKIN_TONES: &[[u8; 3]] = &[
    [255, 228, 206],
    [255, 220, 190],
    [241, 194, 160],
    [232, 176, 140],
    [224, 168, 120],
    [214, 156, 118],
    [190, 130, 95],
    [176, 120, 80],
    [160, 104, 72],
    [128, 82, 56],
    [110, 70, 48],
    [96, 62, 44],
    [72, 48, 36],
];

/// Fantasy skin tones (orcs, elementals, …): offered in the editor, never picked at random.
pub const FANTASY_SKIN_TONES: &[[u8; 3]] = &[[124, 150, 92], [88, 118, 72], [120, 150, 190], [160, 160, 172], [190, 120, 150], [170, 72, 60]];

pub const HAIR_COLORS: &[[u8; 3]] = &[
    [30, 24, 22],
    [62, 42, 30],
    [92, 58, 36],
    [118, 76, 44],
    [140, 92, 52],
    [196, 150, 90],
    [226, 200, 140],
    [240, 224, 180],
    [160, 64, 36],
    [196, 92, 44],
    [110, 104, 100],
    [150, 150, 150],
    [225, 225, 220],
];

/// Dyed hair: offered in the editor, rarely picked at random.
pub const DYED_HAIR_COLORS: &[[u8; 3]] = &[[52, 70, 130], [70, 140, 200], [60, 120, 70], [120, 60, 140], [210, 110, 160], [190, 40, 50]];

pub const EYE_COLORS: &[[u8; 3]] = &[[40, 32, 30], [60, 44, 34], [92, 64, 36], [110, 96, 50], [44, 70, 110], [80, 120, 160], [52, 86, 60], [100, 110, 116], [150, 110, 40], [110, 60, 130]];

/// Muted fantasy cloth colors (saturated but not neon).
pub const CLOTH_COLORS: &[[u8; 3]] = &[
    [62, 104, 150],
    [44, 70, 110],
    [36, 48, 78],
    [70, 130, 140],
    [140, 50, 46],
    [168, 72, 52],
    [110, 36, 44],
    [200, 120, 60],
    [196, 160, 98],
    [220, 186, 90],
    [210, 200, 180],
    [236, 232, 222],
    [92, 120, 64],
    [62, 84, 52],
    [130, 140, 70],
    [110, 76, 120],
    [70, 50, 90],
    [170, 100, 130],
    [90, 90, 96],
    [50, 50, 56],
    [150, 120, 84],
    [110, 90, 70],
];

pub const LEATHER_COLORS: &[[u8; 3]] = &[[150, 110, 70], [120, 80, 50], [96, 64, 40], [140, 100, 64], [70, 48, 34], [52, 40, 34], [40, 36, 36], [110, 60, 44]];

pub const EYEWEAR_COLORS: &[[u8; 3]] = &[[34, 32, 36], [90, 60, 40], [170, 172, 176], [210, 170, 80], [140, 50, 46], [44, 70, 110]];

pub const METAL_COLORS: &[[u8; 3]] = &[[170, 172, 176], [120, 124, 130], [70, 72, 78], [210, 170, 80], [176, 120, 70], [200, 200, 210]];

/// Tattoo inks: black, faded blue-black, dark green, red, ochre, and fantasy white / blue.
pub const INK_COLORS: &[[u8; 3]] = &[[28, 30, 36], [34, 40, 58], [30, 60, 52], [44, 52, 96], [150, 36, 36], [176, 120, 50], [236, 234, 226], [70, 170, 230]];
/// Face and war paint.
pub const PAINT_COLORS: &[[u8; 3]] = &[[236, 234, 226], [24, 22, 24], [180, 36, 36], [44, 80, 160], [60, 130, 80], [200, 160, 60], [130, 60, 150]];
pub const EYESHADOW_COLORS: &[[u8; 3]] = &[[120, 80, 130], [96, 70, 60], [150, 110, 90], [70, 90, 140], [70, 110, 80], [170, 120, 60], [60, 56, 62]];
pub const EYELINER_COLORS: &[[u8; 3]] = &[[24, 20, 22], [60, 40, 30], [40, 50, 90]];
pub const BLUSH_COLORS: &[[u8; 3]] = &[[214, 110, 110], [220, 130, 120], [190, 90, 100], [200, 120, 90]];
pub const LIPSTICK_COLORS: &[[u8; 3]] = &[[170, 40, 56], [190, 70, 80], [140, 30, 40], [200, 100, 100], [110, 40, 70], [160, 80, 70], [60, 40, 60]];

/// Body spots random tattoos go on (no face: face paint is picked separately).
const TATTOO_SPOTS: &[BodySpot] = &[
    BodySpot::ShoulderL,
    BodySpot::ShoulderR,
    BodySpot::UpperArmL,
    BodySpot::UpperArmR,
    BodySpot::ForearmL,
    BodySpot::ForearmR,
    BodySpot::Chest,
    BodySpot::ChestL,
    BodySpot::ChestR,
    BodySpot::UpperBack,
    BodySpot::Neck,
    BodySpot::HandL,
    BodySpot::HandR,
    BodySpot::ShinL,
    BodySpot::ThighR,
];

const FACE_PAINT: &[(TattooDesign, BodySpot)] = &[
    (TattooDesign::Stripes, BodySpot::CheekL),
    (TattooDesign::Dots, BodySpot::CheekL),
    (TattooDesign::Stripes, BodySpot::Eyes),
    (TattooDesign::Chevrons, BodySpot::Chin),
    (TattooDesign::Moon, BodySpot::Forehead),
    (TattooDesign::Diamond, BodySpot::Forehead),
    (TattooDesign::Claws, BodySpot::CheekR),
];

pub fn random_tattoo(rng: &mut Rng) -> Tattoo {
    let design = rng.pick(TattooDesign::ALL);
    Tattoo {
        design,
        spot: rng.pick(TATTOO_SPOTS),
        color: if rng.chance(0.75) { rng.pick(&INK_COLORS[..4]) } else { rng.pick(INK_COLORS) },
        size: rng.around_mid(0.6),
        angle: if design == TattooDesign::Band { crate::recipe::MID } else { rng.around_mid(0.15) },
        x: rng.around_mid(0.4),
        y: rng.around_mid(0.4),
        opacity: u8n(rng.range(0.75, 0.95)),
        mirror: rng.chance(0.2),
        glow: rng.chance(0.04),
    }
}

pub fn random_makeup(rng: &mut Rng) -> Makeup {
    let mut m = Makeup::default();
    let layer = |rng: &mut Rng, p: f32, lo: f32, hi: f32, colors: &[[u8; 3]]| {
        let color = rng.pick(colors);
        if rng.chance(p) { MakeupLayer { amount: u8n(rng.range(lo, hi)), color } } else { MakeupLayer::none(color) }
    };
    m.eyeliner = layer(rng, 0.7, 0.5, 1.0, EYELINER_COLORS);
    m.eyeshadow = layer(rng, 0.45, 0.3, 0.8, EYESHADOW_COLORS);
    m.blush = layer(rng, 0.35, 0.3, 0.7, BLUSH_COLORS);
    m.lipstick = layer(rng, 0.5, 0.4, 0.9, LIPSTICK_COLORS);
    m
}

pub fn random_markings(rng: &mut Rng, masculine: bool) -> Markings {
    let mut m = Markings::default();
    if rng.chance(0.18) {
        let n = if rng.chance(0.3) { 2 } else { 1 };
        m.tattoos = (0..n).map(|_| random_tattoo(rng)).collect();
    }
    if rng.chance(0.05) {
        let (design, spot) = rng.pick(FACE_PAINT);
        m.tattoos.push(Tattoo { design, spot, color: rng.pick(PAINT_COLORS), opacity: u8n(0.95), mirror: spot.mirrored().is_some(), ..Tattoo::default() });
    }
    if !masculine && rng.chance(0.35) {
        m.makeup = random_makeup(rng);
    }
    m
}

fn shade(c: [u8; 3], f: f32) -> [u8; 3] {
    c.map(|x| (x as f32 * f).clamp(0.0, 255.0) as u8)
}

pub fn random_body(rng: &mut Rng) -> BodyParams {
    BodyParams {
        masculinity: if rng.f() < 0.5 { u8n(rng.range(0.0, 0.2)) } else { u8n(rng.range(0.8, 1.0)) },
        height: rng.ubell(),
        weight: u8n(rng.bell(0.0, 0.8)),
        muscle: rng.ubell(),
        head_size: rng.ubell(),
        chest: rng.around_mid(0.6),
        shoulders: rng.around_mid(0.6),
        waist: rng.around_mid(0.6),
        hips: rng.around_mid(0.6),
        legs: rng.around_mid(0.5),
    }
}

pub fn random_head(rng: &mut Rng) -> HeadParams {
    let mut head = HeadParams {
        jaw_width: rng.ubell(),
        chin: rng.ubell(),
        nose_size: rng.ubell(),
        eye_spacing: rng.ubell(),
        brow_thickness: rng.u(),
        eye_size: rng.around_mid(0.8),
        eye_height: rng.around_mid(0.6),
        eye_tilt: rng.around_mid(0.8),
        eye_style: rng.pick(&{
            use EyeStyle::*;
            [Slit, Slit, Round, Round, Almond, Almond, Sleepy, Sleepy, Lashes, Lashes, Wide, Happy, Angry]
        }),
        brow_style: rng.pick(&[BrowStyle::Straight, BrowStyle::Straight, BrowStyle::Arched, BrowStyle::Angled, BrowStyle::Tapered, BrowStyle::Bushy, BrowStyle::Thin]),
        brow_height: rng.around_mid(0.6),
        brow_tilt: rng.around_mid(0.8),
        nose_style: rng.pick(NoseStyle::ALL),
        nose_width: rng.around_mid(0.8),
        nose_length: rng.around_mid(0.8),
        mouth_style: rng.pick(&{
            use MouthStyle::*;
            [Neutral, Neutral, Neutral, Smile, Smile, Frown, Frown, Smirk, Smirk, Pout, OpenGrin, Surprised, TongueOut]
        }),
        mouth_width: rng.around_mid(0.8),
        lips: rng.around_mid(0.8),
        ear_style: rng.pick(&[EarStyle::Round, EarStyle::Round, EarStyle::Round, EarStyle::Round, EarStyle::Pointed, EarStyle::Elf]),
        ear_size: rng.around_mid(0.7),
        cheeks: rng.around_mid(0.8),
        head_shape: rng.pick(&{
            use HeadShape::*;
            [Classic, Classic, Classic, Round, Square, Long, Heart]
        }),
    };
    exaggerate(rng, &mut head);
    head
}

/// Pushes one or two features towards an extreme, so faces differ from each other.
fn exaggerate(rng: &mut Rng, head: &mut HeadParams) {
    let features = [
        &mut head.jaw_width,
        &mut head.chin,
        &mut head.cheeks,
        &mut head.eye_size,
        &mut head.eye_tilt,
        &mut head.brow_thickness,
        &mut head.brow_tilt,
        &mut head.nose_size,
        &mut head.nose_width,
        &mut head.nose_length,
        &mut head.mouth_width,
        &mut head.lips,
        &mut head.ear_size,
    ];
    let count = if rng.chance(0.5) { 2 } else { 1 };
    for _ in 0..count {
        let index = (rng.next_u64() % features.len() as u64) as usize;
        let value = rng.range(0.0, 0.18);
        *features[index] = u8n(if rng.chance(0.5) { value } else { 1.0 - value });
    }
}

pub fn random_palette(rng: &mut Rng) -> Palette {
    let mut p = Palette::default();
    let skin = rng.pick(SKIN_TONES);
    p.set_skin(skin);
    p.set(ColorSlot::Hair, if rng.chance(0.06) { rng.pick(DYED_HAIR_COLORS) } else { rng.pick(HAIR_COLORS) });
    p.set(ColorSlot::Eyes, rng.pick(EYE_COLORS));
    let primary = rng.pick(CLOTH_COLORS);
    let mut secondary = rng.pick(CLOTH_COLORS);
    if secondary == primary {
        secondary = shade(primary, 0.7);
    }
    p.set(ColorSlot::Primary, primary);
    p.set(ColorSlot::Secondary, secondary);
    // Accent (trims, vests, hoods) must contrast with both garment colors.
    let mut tertiary = rng.pick(CLOTH_COLORS);
    for _ in 0..8 {
        if tertiary != primary && tertiary != secondary {
            break;
        }
        tertiary = rng.pick(CLOTH_COLORS);
    }
    p.set(ColorSlot::Tertiary, tertiary);
    // Extra cloth (capes, scarves, bandanas).
    p.set(ColorSlot::Cloth, rng.pick(CLOTH_COLORS));
    p.set(ColorSlot::Metal, rng.pick(METAL_COLORS));
    let leather = rng.pick(LEATHER_COLORS);
    p.set(ColorSlot::Leather, leather);
    p.set(ColorSlot::LeatherDark, shade(leather, 0.7));
    p.set(ColorSlot::Eyewear, rng.pick(EYEWEAR_COLORS));
    p
}

pub fn random_hair(rng: &mut Rng, masculine: bool) -> HairParams {
    use HairStyle::*;
    let styles: &[HairStyle] = if masculine {
        &[Short, Short, Swept, Swept, Buzz, Bald, Spiky, Mohawk, Long, Ponytail, Afro, Braid]
    } else {
        &[Long, Long, Ponytail, Bun, Bob, Bob, Pigtails, Braid, Swept, Short, Afro, Spiky]
    };
    HairParams { style: rng.pick(styles), length: rng.ubell(), volume: rng.ubell(), seed: (rng.next_u64() & 0xFFFF) as u16 }
}

pub fn random_beard(rng: &mut Rng, masculine: bool) -> BeardParams {
    if !masculine {
        return BeardParams::default();
    }
    use BeardStyle::*;
    let styles = [None, None, None, Stubble, Short, Full, Goatee, Chinstrap, Sideburns, Mustache, Handlebar];
    BeardParams { style: rng.pick(&styles), length: rng.ubell() }
}

pub fn random_outfit(rng: &mut Rng, masculine: bool) -> Outfit {
    use TopStyle::*;
    let top = if masculine {
        rng.pick(&[Shirt, Shirt, Tunic, Tunic, Robe, Coat, Tabard])
    } else {
        rng.pick(&[Shirt, Shirt, Tunic, Dress, Dress, Robe, Coat, Tabard])
    };
    let bottom = if masculine {
        rng.pick(&[BottomStyle::Trousers, BottomStyle::Trousers, BottomStyle::Baggy, BottomStyle::Shorts])
    } else {
        rng.pick(&[BottomStyle::Trousers, BottomStyle::Trousers, BottomStyle::Baggy, BottomStyle::Shorts, BottomStyle::Skirt, BottomStyle::LongSkirt])
    };
    let long_garment = matches!(top, Robe | Dress);
    Outfit {
        top,
        sleeves: rng.pick(&[SleeveStyle::Long, SleeveStyle::Long, SleeveStyle::Elbow, SleeveStyle::Short, SleeveStyle::Puffed, SleeveStyle::None]),
        vest: !long_garment && top != Tabard && rng.chance(0.3),
        belt: rng.chance(0.7),
        bottom,
        feet: rng.pick(&[FootStyle::Boots, FootStyle::Boots, FootStyle::HighBoots, FootStyle::Shoes, FootStyle::Shoes, FootStyle::Sandals]),
        bracers: rng.chance(0.25),
        hat: if top == Robe {
            rng.pick(&[HatStyle::Wizard, HatStyle::Hood, HatStyle::None, HatStyle::Circlet])
        } else {
            use HatStyle::*;
            rng.pick(&[None, None, None, None, Hood, Cap, Bandana, Headband, Brimmed, Helmet, Circlet])
        },
        cape: rng.chance(0.15),
        scarf: rng.chance(0.12),
        gloves: rng.chance(0.15),
        pauldrons: rng.chance(0.1),
        eyewear: if rng.chance(0.15) {
            use Eyewear::*;
            rng.pick(&[RoundGlasses, RoundGlasses, SquareGlasses, SquareGlasses, Sunglasses, EyePatch])
        } else {
            Eyewear::None
        },
    }
}

impl Recipe {
    pub fn random(seed: u64) -> Recipe {
        let mut rng = Rng::new(seed);
        let body = random_body(&mut rng);
        let masculine = body.masculinity.f() > 0.5;
        let hair = random_hair(&mut rng, masculine);
        let beard = random_beard(&mut rng, masculine);
        let outfit = random_outfit(&mut rng, masculine);
        let head = random_head(&mut rng);
        let palette = random_palette(&mut rng);
        // Drawn last, so adding markings left every other part of random characters unchanged.
        let markings = random_markings(&mut rng, masculine);
        Recipe { hair, beard, outfit, head, palette, body, markings }
    }
}
