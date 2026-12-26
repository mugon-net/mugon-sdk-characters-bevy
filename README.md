# mugon-sdk-characters-bevy

Procedural low-poly characters for Bevy. A character is a short text code (`MC…`) made in the Mugon character editor; this crate turns
the code into a rigged, skinned, flat-shaded character at runtime, exactly as the Mugon platform renders it.

On the Mugon platform every player has `Player.character.code`; spawn it and you have the player's character:

```rust
use bevy::prelude::*;
use mugon_sdk_characters_bevy::{Character, CharacterPlugin};

fn spawn(mut commands: Commands, code: &str) {
    commands.spawn(Character::from_code(code).unwrap_or_default());
}

App::new().add_plugins((DefaultPlugins, CharacterPlugin));
```

The skeleton follows the common humanoid rig (joints named `Hips`, `Spine_01`, …), so animation clips made for that rig play on
generated characters. Clips for the variant with bones along +X are converted with `retarget_x_clip`; `BindRigAnimation` binds
animation targets on other models with the same rig. `CharacterOverrides` force parts of a character (outfit, colours, body),
`CharacterDecals` paints onto it at runtime, and `Wear` fits your own meshes (outfits, attachments) to it.

Run the examples with `cargo run --example preview --features examples` (also `decals`, `overrides`, `bench`).

## Compatibility

| `mugon-sdk-characters-bevy` | Bevy |
| --- | --- |
| 0.1 | 0.20 |
| 0.2 | 0.20 |

## Versions and output

A release that changes any generated output (the mesh, colours, or what a code decodes to) is at least a minor version bump;
patch releases never change output. Codes made with an older version keep decoding. A game built against a newer version can
therefore render a code slightly differently from the mugshot the platform baked with the deployed version.

## Licence

MIT. The joint names, hierarchy and rest transforms in `src/rig/tables.rs` are interoperability data: they describe the rig that
existing animation clips and models target.
