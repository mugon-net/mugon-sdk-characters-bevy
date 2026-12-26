//! Named color slots. Meshes reference slots; the palette resolves them to colors.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum ColorSlot {
    // Discriminants are stable ids (character codes store colors in this order): never
    // renumber, only append.
    Skin = 0,
    SkinShade = 1,
    Hair = 2,
    Eyes = 3,
    EyeWhite = 4,
    Lips = 5,
    Primary = 6,
    Secondary = 7,
    Tertiary = 8,
    Leather = 9,
    LeatherDark = 10,
    Metal = 11,
    Cloth = 12,
    Eyewear = 13,
    MouthInside = 14,
}

impl ColorSlot {
    pub const COUNT: usize = 15;
}

/// sRGB colors, one per slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette(pub [[u8; 3]; ColorSlot::COUNT]);

impl Palette {
    pub fn get(&self, slot: ColorSlot) -> [u8; 3] {
        self.0[slot as usize]
    }

    pub fn set(&mut self, slot: ColorSlot, c: [u8; 3]) {
        self.0[slot as usize] = c;
    }

    /// Codes made before 0.2.0 store lips as skin × 0.8; those get the current lip tone.
    pub fn upgrade_lips(&mut self) {
        let skin = self.get(ColorSlot::Skin);
        if self.get(ColorSlot::Lips) == shade(skin, 0.8) {
            self.set(ColorSlot::Lips, lip_tone(skin));
        }
    }

    /// Set the skin tone and the colours derived from it (shade, lips).
    pub fn set_skin(&mut self, c: [u8; 3]) {
        self.set(ColorSlot::Skin, c);
        self.set(ColorSlot::SkinShade, shade(c, 0.88));
        self.set(ColorSlot::Lips, lip_tone(c));
    }
}

fn shade(color: [u8; 3], factor: f32) -> [u8; 3] {
    color.map(|channel| (channel as f32 * factor).clamp(0.0, 255.0) as u8)
}

/// Darker and warmer than the skin; lighter on dark skin, where darker lips vanish.
pub fn lip_tone(skin: [u8; 3]) -> [u8; 3] {
    let [red, green, blue] = skin.map(f32::from);
    if 0.3 * red + 0.59 * green + 0.11 * blue < 105.0 {
        let tone = [204.0, 118.0, 108.0];
        std::array::from_fn(|channel| (skin[channel] as f32 * 0.62 + tone[channel] * 0.38) as u8)
    } else {
        [(red * 0.82) as u8, (green * 0.6) as u8, (blue * 0.61) as u8]
    }
}

impl Default for Palette {
    fn default() -> Self {
        Palette([
            [232, 176, 140], // Skin
            [205, 145, 112], // SkinShade
            [92, 58, 36],    // Hair
            [40, 32, 30],    // Eyes
            [240, 236, 228], // EyeWhite
            [190, 105, 85],  // Lips
            [62, 104, 150],  // Primary
            [196, 160, 98],  // Secondary
            [140, 50, 46],   // Tertiary
            [120, 80, 50],   // Leather
            [70, 48, 34],    // LeatherDark
            [170, 172, 176], // Metal
            [210, 200, 180], // Cloth
            [34, 32, 36],    // Eyewear
            [84, 28, 34],    // MouthInside
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_old_derived_lip_colour_is_upgraded() {
        for skin in [[232, 176, 140], [72, 48, 36]] {
            let mut palette = Palette::default();
            palette.set(ColorSlot::Skin, skin);
            palette.set(ColorSlot::Lips, shade(skin, 0.8));
            palette.upgrade_lips();
            assert_eq!(palette.get(ColorSlot::Lips), lip_tone(skin));

            palette.set(ColorSlot::Lips, [1, 2, 3]);
            palette.upgrade_lips();
            assert_eq!(palette.get(ColorSlot::Lips), [1, 2, 3]);
        }
    }
}
