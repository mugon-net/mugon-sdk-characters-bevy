//! Game-side overrides: force any part of a character, whatever its recipe says.
//!
//! A game loads a player's character (e.g. from a code) and may need to change some of it: a
//! guard uniform, a team colour, no hats, its own clothing meshes on a bare torso. Put a
//! [`CharacterOverrides`] next to the [`Character`](crate::Character): every field that is
//! `Some` replaces the recipe's value before the character is generated; `None` keeps the
//! player's choice. The recipe itself is left untouched (so it can still be saved or shown),
//! and changing or removing the overrides regenerates the character.
//!
//! ```no_run
//! # use bevy::prelude::*;
//! use mugon_sdk_characters_bevy::{Character, CharacterOverrides, ColorSlot};
//! use mugon_sdk_characters_bevy::recipe::{HatStyle, TopStyle};
//!
//! fn spawn_guard(mut commands: Commands, player_code: &str) {
//!     let mut uniform = CharacterOverrides::default();
//!     uniform.outfit.top = Some(TopStyle::Shirt);
//!     uniform.outfit.hat = Some(HatStyle::None);
//!     uniform.outfit.vest = Some(true);
//!     let uniform = uniform.with_color(ColorSlot::Secondary, [40, 60, 120]);
//!     commands.spawn((Character::from_code(player_code).unwrap_or_default(), uniform));
//! }
//! ```

use bevy::prelude::Component;
use serde::{Deserialize, Serialize};

use crate::palette::{ColorSlot, Palette};
use crate::recipe::{
    BeardParams, BeardStyle, BodyParams, BottomStyle, BrowStyle, EarStyle, EyeStyle, Eyewear, FootStyle, HairParams, HairStyle, HatStyle, HeadParams, HeadShape, Makeup, Markings,
    MouthStyle, NoseStyle, Outfit, Recipe, SleeveStyle, Tattoo, TopStyle, Unorm8,
};

/// A struct with the same fields as `$target`, each optional.
macro_rules! partial {
    ($(#[$m:meta])* $name:ident for $target:ty { $($f:ident: $t:ty),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name {
            $(pub $f: Option<$t>),+
        }

        impl $name {
            /// Replace the fields of `to` that are set here.
            pub fn apply(&self, to: &mut $target) {
                $(if let Some(v) = &self.$f {
                    to.$f = v.clone();
                })+
            }

            /// Nothing is overridden.
            pub fn is_empty(&self) -> bool {
                true $(&& self.$f.is_none())+
            }
        }
    };
}

partial!(
    /// Body overrides (see [`BodyParams`]).
    BodyOverrides for BodyParams {
        masculinity: Unorm8,
        height: Unorm8,
        weight: Unorm8,
        muscle: Unorm8,
        head_size: Unorm8,
        chest: Unorm8,
        shoulders: Unorm8,
        waist: Unorm8,
        hips: Unorm8,
        legs: Unorm8,
    }
);
partial!(
    /// Face overrides (see [`HeadParams`]).
    HeadOverrides for HeadParams {
        jaw_width: Unorm8,
        chin: Unorm8,
        nose_size: Unorm8,
        eye_spacing: Unorm8,
        brow_thickness: Unorm8,
        eye_size: Unorm8,
        eye_height: Unorm8,
        eye_tilt: Unorm8,
        eye_style: EyeStyle,
        brow_style: BrowStyle,
        brow_height: Unorm8,
        brow_tilt: Unorm8,
        nose_style: NoseStyle,
        nose_width: Unorm8,
        nose_length: Unorm8,
        mouth_style: MouthStyle,
        mouth_width: Unorm8,
        lips: Unorm8,
        ear_style: EarStyle,
        ear_size: Unorm8,
        cheeks: Unorm8,
        head_shape: HeadShape,
    }
);
partial!(
    /// Hair overrides (see [`HairParams`]).
    HairOverrides for HairParams { style: HairStyle, length: Unorm8, volume: Unorm8, seed: u16 }
);
partial!(
    /// Beard overrides (see [`BeardParams`]).
    BeardOverrides for BeardParams { style: BeardStyle, length: Unorm8 }
);
partial!(
    /// Outfit overrides (see [`Outfit`]). E.g. `top: Some(TopStyle::Bare)` and
    /// `bottom`/`feet` as plain as possible when the game dresses characters with its own meshes.
    OutfitOverrides for Outfit {
        top: TopStyle,
        sleeves: SleeveStyle,
        vest: bool,
        belt: bool,
        bottom: BottomStyle,
        feet: FootStyle,
        bracers: bool,
        hat: HatStyle,
        cape: bool,
        scarf: bool,
        gloves: bool,
        pauldrons: bool,
        eyewear: Eyewear,
    }
);

partial!(
    /// Tattoo / makeup overrides (see [`Markings`]): e.g. `tattoos: Some(vec![])` hides all
    /// tattoos. Game-applied decals (blood, mud, …) go in [`CharacterDecals`](crate::CharacterDecals) instead.
    MarkingsOverrides for Markings { tattoos: Vec<Tattoo>, makeup: Makeup }
);

/// Forces parts of a [`Character`](crate::Character) regardless of its recipe. Every `Some`
/// field wins over the recipe; see the [module docs](self).
#[derive(Component, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterOverrides {
    pub body: BodyOverrides,
    pub head: HeadOverrides,
    pub hair: HairOverrides,
    pub beard: BeardOverrides,
    pub outfit: OutfitOverrides,
    pub markings: MarkingsOverrides,
    /// Per colour slot, indexed by [`ColorSlot`] (`colors[ColorSlot::Primary as usize]`).
    pub colors: [Option<[u8; 3]>; ColorSlot::COUNT],
}

impl CharacterOverrides {
    /// Force one colour slot.
    pub fn with_color(mut self, slot: ColorSlot, rgb: [u8; 3]) -> Self {
        self.colors[slot as usize] = Some(rgb);
        self
    }

    /// Force the skin tone, including the derived shade and lip colours.
    pub fn with_skin(mut self, rgb: [u8; 3]) -> Self {
        let mut p = Palette::default();
        p.set_skin(rgb);
        for slot in [ColorSlot::Skin, ColorSlot::SkinShade, ColorSlot::Lips] {
            self.colors[slot as usize] = Some(p.get(slot));
        }
        self
    }

    /// Apply to a recipe in place.
    pub fn apply(&self, r: &mut Recipe) {
        self.body.apply(&mut r.body);
        self.head.apply(&mut r.head);
        self.hair.apply(&mut r.hair);
        self.beard.apply(&mut r.beard);
        self.outfit.apply(&mut r.outfit);
        self.markings.apply(&mut r.markings);
        for (i, c) in self.colors.iter().enumerate() {
            if let Some(c) = c {
                r.palette.0[i] = *c;
            }
        }
    }

    /// The recipe with these overrides applied.
    pub fn applied_to(&self, r: &Recipe) -> Recipe {
        let mut r = r.clone();
        self.apply(&mut r);
        r
    }

    /// Nothing is overridden.
    pub fn is_empty(&self) -> bool {
        self.body.is_empty()
            && self.head.is_empty()
            && self.hair.is_empty()
            && self.beard.is_empty()
            && self.outfit.is_empty()
            && self.markings.is_empty()
            && self.colors.iter().all(Option::is_none)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::u8n;

    #[test]
    fn overrides_replace_only_what_is_set() {
        let player = Recipe::random(5);
        let mut o = CharacterOverrides::default();
        assert!(o.is_empty());
        assert_eq!(o.applied_to(&player), player);

        o.outfit.top = Some(TopStyle::Shirt);
        o.outfit.vest = Some(false);
        o.body.height = Some(u8n(1.0));
        let o = o.with_color(ColorSlot::Secondary, [1, 2, 3]).with_skin([200, 150, 120]);
        let r = o.applied_to(&player);

        assert_eq!(r.outfit.top, TopStyle::Shirt);
        assert!(!r.outfit.vest);
        assert_eq!(r.body.height, u8n(1.0));
        assert_eq!(r.palette.get(ColorSlot::Secondary), [1, 2, 3]);
        assert_eq!(r.palette.get(ColorSlot::Skin), [200, 150, 120]);
        assert_ne!(r.palette.get(ColorSlot::SkinShade), player.palette.get(ColorSlot::SkinShade));
        // Untouched parts keep the player's choices.
        assert_eq!(r.head, player.head);
        assert_eq!(r.hair, player.hair);
        assert_eq!(r.outfit.hat, player.outfit.hat);
        assert_eq!(r.body.weight, player.body.weight);
        assert_eq!(r.palette.get(ColorSlot::Hair), player.palette.get(ColorSlot::Hair));
    }
}
