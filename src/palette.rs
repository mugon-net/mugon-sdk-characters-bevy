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
}

impl ColorSlot {
    pub const COUNT: usize = 13;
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

    /// Set the skin tone and the colours derived from it (shade, lips).
    pub fn set_skin(&mut self, c: [u8; 3]) {
        let shade = |f: f32| c.map(|x| (x as f32 * f).clamp(0.0, 255.0) as u8);
        self.set(ColorSlot::Skin, c);
        self.set(ColorSlot::SkinShade, shade(0.88));
        self.set(ColorSlot::Lips, shade(0.8));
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
            [190, 112, 100], // Lips
            [62, 104, 150],  // Primary
            [196, 160, 98],  // Secondary
            [140, 50, 46],   // Tertiary
            [120, 80, 50],   // Leather
            [70, 48, 34],    // LeatherDark
            [170, 172, 176], // Metal
            [210, 200, 180], // Cloth
        ])
    }
}
