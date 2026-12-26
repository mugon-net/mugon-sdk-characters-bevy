//! Character codes: a recipe as a short, copy-pastable string.
//!
//! ```text
//! code    = "MC" base64url( format:u8 | body | checksum:u16le )
//! body    = record*                                  (format 2)
//! record  = tag:u8 | len:u8 | payload[len]
//! ```
//!
//! Compatibility rules (format 2), so codes survive library updates in both directions:
//! - **Records are tagged.** Decoders skip tags they don't know, so an older library can still
//!   read a code made by a newer one (it just ignores the new parts). New features get new tags;
//!   tags are never reused. Duplicate tags: the last one wins.
//! - **Payloads are append-only** (so are the entries of list records like `TATTOOS`). Fields inside a record are positional and only ever added at
//!   the end. A decoder ignores trailing bytes it doesn't know, and fills fields missing from
//!   older codes with defaults. A new field's default must reproduce what older versions did.
//! - **Enums use stable ids** (see `recipe::style_enum!`, `ColorSlot`);
//!   unknown ids decode to the default variant.
//! - **Missing records** decode to the recipe defaults.
//! - The format byte only changes for a truly incompatible layout; newer formats are rejected
//!   with [`CodeError::UnsupportedVersion`] ("made with a newer version").
//!
//! How to add, remove or change options without breaking codes: docs/CODE_FORMAT.md.
//!
//! The same code always decodes to the same recipe, and recipes contain only quantized values,
//! so the same code gives the same model for a given library version.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::palette::ColorSlot;
use crate::recipe::{
    BeardStyle, BodySpot, BottomStyle, BrowStyle, EarStyle, EyeStyle, Eyewear, FootStyle, HairStyle, HatStyle, HeadShape, MakeupLayer, Markings, MouthStyle, NoseStyle, Recipe,
    SleeveStyle, Tattoo, TattooDesign, TopStyle, Unorm8,
};

pub const PREFIX: &str = "MC";
/// Format written by [`encode`].
pub const FORMAT_VERSION: u8 = 2;

/// Record tags of format 2. Never reuse or renumber; add new ones at the end.
pub mod tag {
    // 1: retired (rig profile; every character now uses the RIG_Y rig).
    pub const BODY: u8 = 2;
    pub const FACE: u8 = 3;
    pub const HAIR: u8 = 4;
    pub const BEARD: u8 = 5;
    pub const OUTFIT: u8 = 6;
    pub const PALETTE: u8 = 7;
    /// `entry_len | entry*`, entry = `design, spot, r, g, b, size, angle, x, y, opacity, flags`.
    /// Entries are append-only like records: decoders read `entry_len` and ignore extra bytes.
    pub const TATTOOS: u8 = 8;
    /// `(amount, r, g, b)` for eyeshadow, eyeliner, blush, lipstick. Only written when worn.
    pub const MAKEUP: u8 = 9;
}

/// Bits of a tattoo's flags byte (append-only).
mod tattoo_flag {
    pub const MIRROR: u8 = 1 << 0;
    pub const GLOW: u8 = 1 << 1;
}

/// Bits of the outfit flags byte (append-only).
mod outfit_flag {
    pub const VEST: u8 = 1 << 0;
    pub const BELT: u8 = 1 << 1;
    pub const BRACERS: u8 = 1 << 2;
    pub const CAPE: u8 = 1 << 3;
    pub const SCARF: u8 = 1 << 4;
    pub const GLOVES: u8 = 1 << 5;
    pub const PAULDRONS: u8 = 1 << 6;
}

fn outfit_flags(o: &crate::recipe::Outfit) -> [(bool, u8); 7] {
    use outfit_flag::*;
    [(o.vest, VEST), (o.belt, BELT), (o.bracers, BRACERS), (o.cape, CAPE), (o.scarf, SCARF), (o.gloves, GLOVES), (o.pauldrons, PAULDRONS)]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeError {
    MissingPrefix,
    Base64,
    TooShort,
    Checksum,
    UnsupportedVersion(u8),
    Payload,
}

impl core::fmt::Display for CodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CodeError::MissingPrefix => write!(f, "not a character code (must start with {PREFIX})"),
            CodeError::Base64 => write!(f, "character code contains invalid characters"),
            CodeError::TooShort => write!(f, "character code is too short"),
            CodeError::Checksum => write!(f, "character code is damaged (checksum mismatch)"),
            CodeError::UnsupportedVersion(v) if *v > FORMAT_VERSION => {
                write!(f, "this character was made with a newer version (code format {v}); please update")
            }
            CodeError::UnsupportedVersion(v) => write!(f, "character code format {v} is not supported"),
            CodeError::Payload => write!(f, "character code could not be read"),
        }
    }
}

impl std::error::Error for CodeError {}

/// Fletcher-16: tiny, catches typos and truncation.
fn checksum(bytes: &[u8]) -> u16 {
    let (mut a, mut b) = (0u16, 0u16);
    for &x in bytes {
        a = (a + x as u16) % 255;
        b = (b + a) % 255;
    }
    (b << 8) | a
}

fn wrap(mut bytes: Vec<u8>) -> String {
    let sum = checksum(&bytes);
    bytes.extend(sum.to_le_bytes());
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

fn record(out: &mut Vec<u8>, tag: u8, payload: &[u8]) {
    let len = u8::try_from(payload.len()).expect("record payloads are < 256 bytes");
    out.push(tag);
    out.push(len);
    out.extend_from_slice(payload);
}

pub fn encode(r: &Recipe) -> String {
    let mut out = vec![FORMAT_VERSION];
    let b = &r.body;
    record(&mut out, tag::BODY, &[b.masculinity.0, b.height.0, b.weight.0, b.muscle.0, b.head_size.0, b.chest.0, b.shoulders.0, b.waist.0, b.hips.0, b.legs.0]);
    let h = &r.head;
    record(
        &mut out,
        tag::FACE,
        &[
            h.jaw_width.0,
            h.chin.0,
            h.nose_size.0,
            h.eye_spacing.0,
            h.brow_thickness.0,
            h.eye_size.0,
            h.eye_height.0,
            h.eye_tilt.0,
            h.eye_style.id(),
            h.brow_style.id(),
            h.brow_height.0,
            h.brow_tilt.0,
            h.nose_style.id(),
            h.nose_width.0,
            h.nose_length.0,
            h.mouth_style.id(),
            h.mouth_width.0,
            h.lips.0,
            h.ear_style.id(),
            h.ear_size.0,
            h.cheeks.0,
            h.head_shape.id(),
        ],
    );
    let hr = &r.hair;
    let [lo, hi] = hr.seed.to_le_bytes();
    record(&mut out, tag::HAIR, &[hr.style.id(), hr.length.0, hr.volume.0, lo, hi]);
    record(&mut out, tag::BEARD, &[r.beard.style.id(), r.beard.length.0]);
    let o = &r.outfit;
    let mut flags = 0;
    for (on, bit) in outfit_flags(o) {
        if on {
            flags |= bit;
        }
    }
    record(&mut out, tag::OUTFIT, &[o.top.id(), o.sleeves.id(), o.bottom.id(), o.feet.id(), o.hat.id(), flags, o.eyewear.id()]);
    let colors: Vec<u8> = r.palette.0.iter().flatten().copied().collect();
    record(&mut out, tag::PALETTE, &colors);
    let m = &r.markings;
    if !m.tattoos.is_empty() {
        const ENTRY: u8 = 11;
        let mut p = vec![ENTRY];
        for t in m.tattoos.iter().take(Markings::MAX_TATTOOS) {
            let mut flags = 0;
            if t.mirror {
                flags |= tattoo_flag::MIRROR;
            }
            if t.glow {
                flags |= tattoo_flag::GLOW;
            }
            let [cr, cg, cb] = t.color;
            p.extend([t.design.id(), t.spot.id(), cr, cg, cb, t.size.0, t.angle.0, t.x.0, t.y.0, t.opacity.0, flags]);
        }
        record(&mut out, tag::TATTOOS, &p);
    }
    if !m.makeup.is_none() {
        let mk = &m.makeup;
        let p: Vec<u8> = [mk.eyeshadow, mk.eyeliner, mk.blush, mk.lipstick].iter().flat_map(|l| [l.amount.0, l.color[0], l.color[1], l.color[2]]).collect();
        record(&mut out, tag::MAKEUP, &p);
    }
    wrap(out)
}

pub fn decode(code: &str) -> Result<Recipe, CodeError> {
    // Be forgiving about whitespace from copy & paste.
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let body = code.strip_prefix(PREFIX).ok_or(CodeError::MissingPrefix)?;
    let bytes = URL_SAFE_NO_PAD.decode(body).map_err(|_| CodeError::Base64)?;
    if bytes.len() < 3 {
        return Err(CodeError::TooShort);
    }
    let (data, sum) = bytes.split_at(bytes.len() - 2);
    if checksum(data) != u16::from_le_bytes([sum[0], sum[1]]) {
        return Err(CodeError::Checksum);
    }
    match data[0] {
        2 => decode_v2(&data[1..]),
        v => Err(CodeError::UnsupportedVersion(v)),
    }
}

impl Recipe {
    /// Decode a character code (`MC…`).
    pub fn from_code(code: &str) -> Result<Recipe, CodeError> {
        decode(code)
    }

    /// Encode as a character code (`MC…`).
    pub fn to_code(&self) -> String {
        encode(self)
    }
}

/// Positional fields of a record: missing ones read as `None` (caller keeps the default).
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn get(&self, i: usize) -> Option<u8> {
        self.0.get(i).copied()
    }

    fn unorm(&self, i: usize, into: &mut Unorm8) {
        if let Some(v) = self.get(i) {
            *into = Unorm8(v);
        }
    }

    /// Enum by stable id; unknown ids fall back to the default variant.
    fn id<T: Default>(&self, i: usize, into: &mut T, from_id: fn(u8) -> Option<T>) {
        if let Some(v) = self.get(i) {
            *into = from_id(v).unwrap_or_default();
        }
    }
}

fn decode_v2(mut data: &[u8]) -> Result<Recipe, CodeError> {
    let mut r = Recipe::default();
    while !data.is_empty() {
        let [tag, len, rest @ ..] = data else { return Err(CodeError::Payload) };
        let len = *len as usize;
        if rest.len() < len {
            return Err(CodeError::Payload);
        }
        let (payload, next) = rest.split_at(len);
        data = next;
        let f = Fields(payload);
        match *tag {
            tag::BODY => {
                let b = &mut r.body;
                let fields = [&mut b.masculinity, &mut b.height, &mut b.weight, &mut b.muscle, &mut b.head_size, &mut b.chest, &mut b.shoulders, &mut b.waist, &mut b.hips, &mut b.legs];
                for (i, v) in fields.into_iter().enumerate() {
                    f.unorm(i, v);
                }
            }
            tag::FACE => {
                let h = &mut r.head;
                for (i, v) in [&mut h.jaw_width, &mut h.chin, &mut h.nose_size, &mut h.eye_spacing, &mut h.brow_thickness, &mut h.eye_size, &mut h.eye_height, &mut h.eye_tilt]
                    .into_iter()
                    .enumerate()
                {
                    f.unorm(i, v);
                }
                f.id(8, &mut h.eye_style, EyeStyle::from_id);
                f.id(9, &mut h.brow_style, BrowStyle::from_id);
                f.unorm(10, &mut h.brow_height);
                f.unorm(11, &mut h.brow_tilt);
                f.id(12, &mut h.nose_style, NoseStyle::from_id);
                f.unorm(13, &mut h.nose_width);
                f.unorm(14, &mut h.nose_length);
                f.id(15, &mut h.mouth_style, MouthStyle::from_id);
                f.unorm(16, &mut h.mouth_width);
                f.unorm(17, &mut h.lips);
                f.id(18, &mut h.ear_style, EarStyle::from_id);
                f.unorm(19, &mut h.ear_size);
                f.unorm(20, &mut h.cheeks);
                f.id(21, &mut h.head_shape, HeadShape::from_id);
            }
            tag::HAIR => {
                f.id(0, &mut r.hair.style, HairStyle::from_id);
                f.unorm(1, &mut r.hair.length);
                f.unorm(2, &mut r.hair.volume);
                if let (Some(lo), Some(hi)) = (f.get(3), f.get(4)) {
                    r.hair.seed = u16::from_le_bytes([lo, hi]);
                }
            }
            tag::BEARD => {
                f.id(0, &mut r.beard.style, BeardStyle::from_id);
                f.unorm(1, &mut r.beard.length);
            }
            tag::OUTFIT => {
                let o = &mut r.outfit;
                f.id(0, &mut o.top, TopStyle::from_id);
                f.id(1, &mut o.sleeves, SleeveStyle::from_id);
                f.id(2, &mut o.bottom, BottomStyle::from_id);
                f.id(3, &mut o.feet, FootStyle::from_id);
                f.id(4, &mut o.hat, HatStyle::from_id);
                if let Some(flags) = f.get(5) {
                    use outfit_flag::*;
                    for (field, bit) in [(&mut o.vest, VEST), (&mut o.belt, BELT), (&mut o.bracers, BRACERS), (&mut o.cape, CAPE), (&mut o.scarf, SCARF), (&mut o.gloves, GLOVES), (&mut o.pauldrons, PAULDRONS)] {
                        *field = flags & bit != 0;
                    }
                }
                f.id(6, &mut o.eyewear, Eyewear::from_id);
            }
            tag::PALETTE => {
                for (slot, rgb) in payload.as_chunks::<3>().0.iter().take(ColorSlot::COUNT).enumerate() {
                    r.palette.0[slot] = [rgb[0], rgb[1], rgb[2]];
                }
            }
            tag::TATTOOS => {
                r.markings.tattoos.clear();
                let entry = f.get(0).unwrap_or(0) as usize;
                if entry > 0 {
                    for e in payload[1..].chunks_exact(entry).take(Markings::MAX_TATTOOS) {
                        let e = Fields(e);
                        let mut t = Tattoo::default();
                        e.id(0, &mut t.design, TattooDesign::from_id);
                        e.id(1, &mut t.spot, BodySpot::from_id);
                        if let (Some(cr), Some(cg), Some(cb)) = (e.get(2), e.get(3), e.get(4)) {
                            t.color = [cr, cg, cb];
                        }
                        e.unorm(5, &mut t.size);
                        e.unorm(6, &mut t.angle);
                        e.unorm(7, &mut t.x);
                        e.unorm(8, &mut t.y);
                        e.unorm(9, &mut t.opacity);
                        if let Some(flags) = e.get(10) {
                            t.mirror = flags & tattoo_flag::MIRROR != 0;
                            t.glow = flags & tattoo_flag::GLOW != 0;
                        }
                        r.markings.tattoos.push(t);
                    }
                }
            }
            tag::MAKEUP => {
                let mk = &mut r.markings.makeup;
                for (i, layer) in [&mut mk.eyeshadow, &mut mk.eyeliner, &mut mk.blush, &mut mk.lipstick].into_iter().enumerate() {
                    let (a, cr, cg, cb) = (f.get(i * 4), f.get(i * 4 + 1), f.get(i * 4 + 2), f.get(i * 4 + 3));
                    if let (Some(a), Some(cr), Some(cg), Some(cb)) = (a, cr, cg, cb) {
                        *layer = MakeupLayer { amount: Unorm8(a), color: [cr, cg, cb] };
                    }
                }
            }
            // A newer library's record: skip it.
            _ => {}
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Palette;
    use crate::recipe::*;

    /// A recipe with every field away from its default.
    fn sample() -> Recipe {
        let mut p = Palette([[0; 3]; ColorSlot::COUNT]);
        for i in 0..ColorSlot::COUNT {
            p.0[i] = [i as u8 * 10 + 1, i as u8 * 10 + 2, i as u8 * 10 + 3];
        }
        Recipe {
            body: BodyParams {
                masculinity: Unorm8(11),
                height: Unorm8(22),
                weight: Unorm8(33),
                muscle: Unorm8(44),
                head_size: Unorm8(55),
                chest: Unorm8(12),
                shoulders: Unorm8(13),
                waist: Unorm8(14),
                hips: Unorm8(15),
                legs: Unorm8(16),
            },
            head: HeadParams {
                jaw_width: Unorm8(66),
                chin: Unorm8(77),
                nose_size: Unorm8(88),
                eye_spacing: Unorm8(99),
                brow_thickness: Unorm8(111),
                eye_size: Unorm8(21),
                eye_height: Unorm8(23),
                eye_tilt: Unorm8(24),
                eye_style: EyeStyle::Sleepy,
                brow_style: BrowStyle::Unibrow,
                brow_height: Unorm8(25),
                brow_tilt: Unorm8(26),
                nose_style: NoseStyle::Hooked,
                nose_width: Unorm8(27),
                nose_length: Unorm8(28),
                mouth_style: MouthStyle::Smirk,
                mouth_width: Unorm8(29),
                lips: Unorm8(31),
                ear_style: EarStyle::Elf,
                ear_size: Unorm8(32),
                cheeks: Unorm8(34),
                head_shape: HeadShape::Heart,
            },
            hair: HairParams { style: HairStyle::Ponytail, length: Unorm8(122), volume: Unorm8(133), seed: 40000 },
            beard: BeardParams { style: BeardStyle::Full, length: Unorm8(144) },
            outfit: Outfit {
                top: TopStyle::Robe,
                sleeves: SleeveStyle::Short,
                vest: true,
                belt: false,
                bottom: BottomStyle::Shorts,
                feet: FootStyle::Shoes,
                bracers: true,
                hat: HatStyle::Wizard,
                cape: true,
                scarf: false,
                gloves: true,
                pauldrons: false,
                eyewear: Eyewear::EyePatch,
            },
            palette: p,
            markings: Markings {
                tattoos: vec![
                    Tattoo { design: TattooDesign::Runes, spot: BodySpot::ForearmR, color: [10, 20, 30], size: Unorm8(140), angle: Unorm8(100), x: Unorm8(90), y: Unorm8(160), opacity: Unorm8(200), mirror: true, glow: true },
                    Tattoo { design: TattooDesign::Stripes, spot: BodySpot::CheekL, color: [200, 30, 40], size: Unorm8(110), angle: Unorm8(128), x: Unorm8(128), y: Unorm8(128), opacity: Unorm8(255), mirror: false, glow: false },
                ],
                makeup: Makeup {
                    eyeshadow: MakeupLayer { amount: Unorm8(150), color: [90, 60, 120] },
                    eyeliner: MakeupLayer { amount: Unorm8(255), color: [20, 20, 20] },
                    blush: MakeupLayer { amount: Unorm8(0), color: [214, 110, 110] },
                    lipstick: MakeupLayer { amount: Unorm8(90), color: [160, 30, 50] },
                },
            },
        }
    }

    /// `sample()` in format 2. Pre-release (no codes in the wild yet): update it when changing
    /// the format on purpose. Once codes have been published, never update it; see
    /// docs/CODE_FORMAT.md.
    const V2_SAMPLE: &str = "MCAgIKCxYhLDcMDQ4PEAMWQk1YY28VFxgDBhkaAhscAx0fAiAiBAQFBXqFQJwFAgOQBgcCAQECAi0EBy0BAgMLDA0VFhcfICEpKiszNDU9Pj9HSElRUlNbXF1lZmdvcHF5enuDhIWNjo8IFwsCDAoUHoxkWqDIAw8VyB4oboCAgP8ACRCWWjx4_xQUFADWbm5aoB4yDak";

    /// `sample()` as version 0.1 wrote it.
    const V2_SAMPLE_0_1: &str = "MCAgIKCxYhLDcMDQ4PEAMVQk1YY28VFxgDBhkaAhscAx0fAiAiBAUFeoVAnAUCA5AGBgIBAQICLQcnAQIDCwwNFRYXHyAhKSorMzQ1PT4_R0hJUVJTW1xdZWZnb3BxeXp7CBcLAgwKFB6MZFqgyAMPFcgeKG6AgID_AAkQllo8eP8UFBQA1m5uWqAeMsMR";

    #[test]
    fn codes_from_0_1_decode_with_defaults_for_new_fields() {
        let mut expected = sample();
        expected.head.head_shape = HeadShape::default();
        expected.outfit.eyewear = Eyewear::default();
        for slot in [ColorSlot::Eyewear, ColorSlot::MouthInside] {
            expected.palette.set(slot, Palette::default().get(slot));
        }
        assert_eq!(decode(V2_SAMPLE_0_1).unwrap(), expected);
    }

    /// Raw bytes of a code (without checksum).
    fn bytes(code: &str) -> Vec<u8> {
        let mut b = URL_SAFE_NO_PAD.decode(code.strip_prefix(PREFIX).unwrap()).unwrap();
        b.truncate(b.len() - 2);
        b
    }

    #[test]
    fn roundtrip() {
        for r in [Recipe::default(), sample(), Recipe::random(7)] {
            let code = encode(&r);
            // Tattoos and makeup add up to ~140 characters on top of the rest.
            let limit = if r.markings == Markings::default() { 150 } else { 260 };
            assert!(code.len() < limit, "code too long: {} chars: {code}", code.len());
            assert_eq!(decode(&code).unwrap(), r);
        }
        eprintln!("example code ({} chars): {}", encode(&Recipe::random(7)).len(), encode(&Recipe::random(7)));
    }

    #[test]
    fn format_2_is_frozen() {
        assert_eq!(encode(&sample()), V2_SAMPLE);
        assert_eq!(decode(V2_SAMPLE).unwrap(), sample());
    }

    #[test]
    fn newer_codes_decode_in_older_versions() {
        // A future version adds a field to BODY and a whole new record: this version reads the
        // parts it knows and ignores the rest.
        let mut b = vec![FORMAT_VERSION];
        let old = bytes(V2_SAMPLE);
        let mut rest = &old[1..];
        while let [tag, len, tail @ ..] = rest {
            let (payload, next) = tail.split_at(*len as usize);
            let mut payload = payload.to_vec();
            if *tag == tag::BODY {
                payload.push(200);
            }
            record(&mut b, *tag, &payload);
            rest = next;
        }
        record(&mut b, 250, &[1, 2, 3, 4]);
        assert_eq!(decode(&wrap(b)).unwrap(), sample());
    }

    #[test]
    fn older_codes_decode_in_newer_versions() {
        // A code from before some fields/records existed: missing parts become defaults.
        let mut b = vec![FORMAT_VERSION];
        record(&mut b, tag::BODY, &[11, 22]);
        record(&mut b, tag::HAIR, &[HairStyle::Bun.id()]);
        let r = decode(&wrap(b)).unwrap();
        let d = Recipe::default();
        assert_eq!((r.body.masculinity, r.body.height), (Unorm8(11), Unorm8(22)));
        assert_eq!(r.body.weight, d.body.weight);
        assert_eq!(r.hair.style, HairStyle::Bun);
        assert_eq!(r.hair.length, d.hair.length);
        assert_eq!(r.outfit, d.outfit);
        assert_eq!(r.palette, d.palette);
    }

    #[test]
    fn longer_tattoo_entries_from_newer_versions() {
        // A future version appends a byte to every tattoo entry: this version reads the fields
        // it knows from each entry.
        let r = sample();
        let mut p = vec![12u8];
        for t in &r.markings.tattoos {
            let flags = t.mirror as u8 | (t.glow as u8) << 1;
            p.extend([t.design.id(), t.spot.id(), t.color[0], t.color[1], t.color[2], t.size.0, t.angle.0, t.x.0, t.y.0, t.opacity.0, flags, 99]);
        }
        let mut b = vec![FORMAT_VERSION];
        record(&mut b, tag::TATTOOS, &p);
        assert_eq!(decode(&wrap(b)).unwrap().markings.tattoos, r.markings.tattoos);
    }

    #[test]
    fn unknown_ids_fall_back_to_defaults() {
        let mut b = vec![FORMAT_VERSION];
        record(&mut b, tag::OUTFIT, &[TopStyle::Robe.id(), 99, 0, 0, 77, 0]);
        let r = decode(&wrap(b)).unwrap();
        assert_eq!(r.outfit.top, TopStyle::Robe);
        assert_eq!(r.outfit.sleeves, SleeveStyle::default());
        assert_eq!(r.outfit.hat, HatStyle::default());
    }

    #[test]
    fn rejects_newer_formats_and_damage() {
        assert_eq!(decode(&wrap(vec![9, 1, 0])), Err(CodeError::UnsupportedVersion(9)));
        // A record claiming more bytes than there are.
        assert_eq!(decode(&wrap(vec![FORMAT_VERSION, tag::BODY, 10, 1])), Err(CodeError::Payload));
        let code = encode(&Recipe::default());
        let mut chars: Vec<char> = code.chars().collect();
        let i = chars.len() / 2;
        chars[i] = if chars[i] == 'A' { 'B' } else { 'A' };
        assert!(decode(&chars.into_iter().collect::<String>()).is_err());
        assert_eq!(decode("hello"), Err(CodeError::MissingPrefix));
    }

    #[test]
    fn style_ids_are_unique_and_roundtrip() {
        fn check<T: Copy + PartialEq + core::fmt::Debug>(all: &[T], retired: &[u8], id: fn(T) -> u8, from: fn(u8) -> Option<T>) {
            let mut seen = std::collections::HashSet::new();
            for &v in all {
                assert!(seen.insert(id(v)), "duplicate id {}", id(v));
                assert_eq!(from(id(v)), Some(v));
            }
            for &r in retired {
                assert!(seen.insert(r), "retired id {r} reused by a live variant");
                assert!(from(r).is_some(), "retired id {r} has no replacement");
            }
        }
        check(HairStyle::ALL, HairStyle::RETIRED_IDS, HairStyle::id, HairStyle::from_id);
        check(BeardStyle::ALL, BeardStyle::RETIRED_IDS, BeardStyle::id, BeardStyle::from_id);
        check(TopStyle::ALL, TopStyle::RETIRED_IDS, TopStyle::id, TopStyle::from_id);
        check(SleeveStyle::ALL, SleeveStyle::RETIRED_IDS, SleeveStyle::id, SleeveStyle::from_id);
        check(BottomStyle::ALL, BottomStyle::RETIRED_IDS, BottomStyle::id, BottomStyle::from_id);
        check(FootStyle::ALL, FootStyle::RETIRED_IDS, FootStyle::id, FootStyle::from_id);
        check(HatStyle::ALL, HatStyle::RETIRED_IDS, HatStyle::id, HatStyle::from_id);
        check(EyeStyle::ALL, EyeStyle::RETIRED_IDS, EyeStyle::id, EyeStyle::from_id);
        check(BrowStyle::ALL, BrowStyle::RETIRED_IDS, BrowStyle::id, BrowStyle::from_id);
        check(NoseStyle::ALL, NoseStyle::RETIRED_IDS, NoseStyle::id, NoseStyle::from_id);
        check(MouthStyle::ALL, MouthStyle::RETIRED_IDS, MouthStyle::id, MouthStyle::from_id);
        check(EarStyle::ALL, EarStyle::RETIRED_IDS, EarStyle::id, EarStyle::from_id);
        check(TattooDesign::ALL, TattooDesign::RETIRED_IDS, TattooDesign::id, TattooDesign::from_id);
        check(BodySpot::ALL, BodySpot::RETIRED_IDS, BodySpot::id, BodySpot::from_id);
        check(HeadShape::ALL, HeadShape::RETIRED_IDS, HeadShape::id, HeadShape::from_id);
        check(Eyewear::ALL, Eyewear::RETIRED_IDS, Eyewear::id, Eyewear::from_id);
    }

    #[test]
    fn same_code_same_mesh() {
        let code = encode(&Recipe::default());
        let a = crate::generate::generate(&decode(&code).unwrap());
        let b = crate::generate::generate(&decode(&code).unwrap());
        assert_eq!(a.mesh.positions, b.mesh.positions);
    }
}
