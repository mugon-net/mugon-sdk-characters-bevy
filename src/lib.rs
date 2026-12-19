//! Procedural low-poly, stylized characters for Bevy.
//!
//! A [`Recipe`] (all choices, seeds and parameters) is turned into a rigged, skinned,
//! flat-shaded character. The skeleton follows the common humanoid rig layout so the same
//! animation clips work on generated characters and on other characters with that rig.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use mugon_sdk_characters_bevy::{Character, CharacterOverrides, CharacterPlugin, ColorSlot};
//! use mugon_sdk_characters_bevy::recipe::TopStyle;
//!
//! fn setup(mut commands: Commands) {
//!     // A character from a code made in the editor (or `Character(recipe)` directly).
//!     let player = Character::from_code("MC…").unwrap_or_default();
//!     commands.spawn(player.clone());
//!
//!     // The same character, with the game forcing parts of it (outfit, colours, body, …).
//!     let mut uniform = CharacterOverrides::default();
//!     uniform.outfit.top = Some(TopStyle::Shirt);
//!     commands.spawn((player, uniform.with_color(ColorSlot::Secondary, [150, 40, 40])));
//! }
//!
//! App::new().add_plugins((DefaultPlugins, CharacterPlugin)).add_systems(Startup, setup).run();
//! ```
//!
//! - [`Recipe::from_code`] / [`Recipe::to_code`] convert to and from character codes.
//! - [`CharacterOverrides`] force any part of a character without touching its recipe.
//! - [`CharacterParts`] (added by the plugin) has the joints, the mesh and the recipe that was
//!   actually generated.
//! - [`CharacterDecals`] paints blood, mud, dirt, paint, … onto a character at runtime, on top
//!   of the tattoos and makeup in its recipe (see [`decal`]).
//! - [`Wear`] puts models made for characters with the common humanoid rig (outfits, modular parts,
//!   attachments, whole characters) on a generated character, fitted to its body (see [`wear`]).

/// The crate version, which the platform records with every bake of a character.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod code;
pub mod decal;
pub mod generate;
pub mod mesh;
pub mod overrides;
pub mod palette;
pub mod plugin;
pub mod random;
pub mod recipe;
pub mod rig;
pub mod wear;

pub use code::CodeError;
pub use decal::{BodyParts, CharacterDecals, CharacterMaterial, Decal, DecalAt, DecalAtlas, DecalMask, Splat, Surfaces};
pub use overrides::CharacterOverrides;
pub use palette::{ColorSlot, Palette};
pub use plugin::{BindRigAnimation, Character, CharacterParts, CharacterPlugin, CharacterSystems};
pub use recipe::{BodyParams, HeadParams, Recipe};
pub use rig::retarget::retarget_x_clip;
pub use wear::{HiddenBodyParts, Wear, WornMesh};
