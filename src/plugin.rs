//! Bevy integration: `Character(recipe)` (+ optional `CharacterOverrides`) component ->
//! skeleton entities + skinned mesh.

use bevy::animation::{AnimatedBy, AnimationTargetId};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::decal::{self, CharacterDecals, CharacterMaterial, DecalAt, DecalAtlas, DecalUniform, BodyParts, MAX_DECALS};
use crate::generate::{generate, FaceLandmarks, Generated};
use crate::palette::Palette;
use crate::rig::{Bone, Skeleton};
use crate::code::CodeError;
use crate::overrides::CharacterOverrides;
use crate::recipe::Recipe;
use crate::wear::{self, HiddenBodyParts};

/// Put this on an entity to get a generated character. Changing it regenerates the character.
/// Add [`CharacterOverrides`] next to it to force parts of the character (outfits, colours, …)
/// regardless of the recipe.
#[derive(Component, Clone, Debug, Default)]
#[require(Transform, Visibility)]
pub struct Character(pub Recipe);

impl Character {
    /// A character from a character code (`MC…`).
    pub fn from_code(code: &str) -> Result<Self, CodeError> {
        Recipe::from_code(code).map(Character)
    }
}

/// Entities created for a character (skeleton root + mesh), owned by the character entity.
#[derive(Component, Debug, Clone)]
pub struct CharacterParts {
    /// `RootNode`: the animation root (holds the `AnimationPlayer`), like in common humanoid glTF files.
    pub animation_root: Entity,
    pub joints: Vec<Entity>,
    pub mesh: Entity,
    /// The mesh and bind poses, updated in place when the recipe changes.
    pub mesh_handle: Handle<Mesh>,
    pub bindposes: Handle<SkinnedMeshInverseBindposes>,
    pub triangles: usize,
    /// The recipe the character was generated from: its [`Character`] recipe with any
    /// [`CharacterOverrides`] applied.
    pub recipe: Recipe,
    /// The character's own material (it holds its decals).
    pub material: Handle<CharacterMaterial>,
    /// The generated skeleton in bind pose.
    pub skeleton: Skeleton,
    pub face: FaceLandmarks,
    /// Parts left out of the mesh because the character [`Wear`](crate::Wear)s something over them.
    pub hidden: BodyParts,
}

/// Main bones used to find which part of the body a world-space point is on: (bone, segment
/// end). `None` ends extend the bone past its joint (head, hands).
const HIT_BONES: &[(Bone, Option<Bone>)] = &[
    (Bone::Hips, Some(Bone::Spine1)),
    (Bone::Spine1, Some(Bone::Spine2)),
    (Bone::Spine2, Some(Bone::Spine3)),
    (Bone::Spine3, Some(Bone::Neck)),
    (Bone::Neck, Some(Bone::Head)),
    (Bone::Head, None),
    (Bone::ClavicleL, Some(Bone::ShoulderL)),
    (Bone::ShoulderL, Some(Bone::ElbowL)),
    (Bone::ElbowL, Some(Bone::HandL)),
    (Bone::HandL, None),
    (Bone::ClavicleR, Some(Bone::ShoulderR)),
    (Bone::ShoulderR, Some(Bone::ElbowR)),
    (Bone::ElbowR, Some(Bone::HandR)),
    (Bone::HandR, None),
    (Bone::UpperLegL, Some(Bone::LowerLegL)),
    (Bone::LowerLegL, Some(Bone::AnkleL)),
    (Bone::AnkleL, Some(Bone::ToesL)),
    (Bone::UpperLegR, Some(Bone::LowerLegR)),
    (Bone::LowerLegR, Some(Bone::AnkleR)),
    (Bone::AnkleR, Some(Bone::ToesR)),
];

impl CharacterParts {
    /// Where a world-space point on the animated character is in its bind pose, for putting a
    /// decal there (a hit, a splash). `normal` is the surface normal at the point (world space),
    /// e.g. from a ray cast, or the direction the hit came from, negated. `joints` gives the
    /// joints' current transforms. `None` if the joints aren't spawned yet.
    pub fn decal_at_world(&self, joints: &Query<&GlobalTransform>, point: Vec3, normal: Vec3) -> Option<DecalAt> {
        let sk = &self.skeleton;
        let world = |b: Bone| joints.get(self.joints[sk.bone(b)]).ok().map(|g| g.translation());
        let mut best: Option<(f32, Bone)> = None;
        for &(b, end) in HIT_BONES {
            let a = world(b)?;
            let e = match end {
                Some(e) => world(e)?,
                None => {
                    let parent = sk.parents[sk.bone(b)].and_then(|p| joints.get(self.joints[p]).ok()).map(|g| g.translation()).unwrap_or(a);
                    a + (a - parent) * if b == Bone::Head { 1.6 } else { 0.4 }
                }
            };
            let ab = e - a;
            let t = ((point - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let d = point.distance(a + ab * t);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, b));
            }
        }
        let (_, bone) = best?;
        let j = sk.bone(bone);
        // Skinning: world = joint · bind⁻¹ · rest, so rest = bind · joint⁻¹ · world.
        let to_rest = sk.bind[j] * joints.get(self.joints[j]).ok()?.to_matrix().inverse();
        let rest = to_rest.transform_point3(point);
        let n = to_rest.transform_vector3(normal).normalize_or(Vec3::Z);
        Some(DecalAt::Point { bone, offset: rest - sk.world_pos[j], normal: n, parts: BodyParts::ALL })
    }
}

pub struct CharacterPlugin;

/// Systems of [`CharacterPlugin`]. Order pose/animation code `.after(CharacterSystems::Rebuild)`
/// so it sees the joints of a character rebuilt this frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum CharacterSystems {
    Rebuild,
    /// Fits [`Wear`](crate::Wear)n models to their character (after transform propagation).
    FitWorn,
}

impl Plugin for CharacterPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::load_internal_asset!(app, decal::DECAL_SHADER, "decal/decal.wesl", Shader::from_wesl);
        app.add_plugins(MaterialPlugin::<CharacterMaterial>::default())
            .init_resource::<DecalAtlas>()
            .init_resource::<wear::SkinnedCopies>()
            .add_systems(PostUpdate, (wear::collect_hidden_parts, rebuild_characters, update_decals).chain().in_set(CharacterSystems::Rebuild).before(TransformSystems::Propagate))
            .add_systems(PostUpdate, wear::fit_worn_meshes.in_set(CharacterSystems::FitWorn).after(TransformSystems::Propagate))
            .add_systems(Update, bind_rig_animation_targets);
    }
}

/// Upload recipe markings + game decals into each character's material when either changes.
fn update_decals(
    characters: Query<(Entity, Ref<CharacterParts>, Option<Ref<CharacterDecals>>)>,
    mut removed: RemovedComponents<CharacterDecals>,
    mut materials: ResMut<Assets<CharacterMaterial>>,
) {
    let removed: Vec<Entity> = removed.read().collect();
    for (entity, parts, extra) in &characters {
        if !(parts.is_changed() || extra.as_ref().is_some_and(|d| d.is_changed()) || removed.contains(&entity)) {
            continue;
        }
        let scale = crate::generate::proportions(&parts.recipe).scale;
        let mut all = decal::markings_decals(&parts.recipe.markings, &parts.skeleton, &parts.face, scale);
        if let Some(extra) = &extra {
            // Over the budget: keep the newest game decals.
            let room = MAX_DECALS.saturating_sub(all.len());
            all.extend(extra.0.iter().skip(extra.0.len().saturating_sub(room)).cloned());
        }
        all.truncate(MAX_DECALS);
        let mut u = DecalUniform::default();
        u.count.x = all.len() as u32;
        for (slot, d) in u.decals.iter_mut().zip(&all) {
            *slot = decal::gpu_decal(d, &parts.skeleton, &parts.face, scale);
        }
        if let Some(m) = materials.get(&parts.material)
            && m.extension.decals == u
        {
            continue;
        }
        if let Some(mut m) = materials.get_mut(&parts.material) {
            m.extension.decals = u;
        }
    }
}

type RebuildTarget = (Entity, Ref<'static, Character>, Option<Ref<'static, CharacterOverrides>>, Option<&'static CharacterParts>, Option<&'static HiddenBodyParts>);

fn rebuild_characters(
    mut commands: Commands,
    characters: Query<RebuildTarget>,
    mut removed_overrides: RemovedComponents<CharacterOverrides>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut materials: ResMut<Assets<CharacterMaterial>>,
    atlas: Res<DecalAtlas>,
) {
    let removed: Vec<Entity> = removed_overrides.read().collect();
    for (entity, character, overrides, parts, hidden) in &characters {
        let hidden = hidden.map(|h| h.0).unwrap_or(BodyParts::NONE);
        let dirty = parts.is_none_or(|p| p.hidden != hidden) || character.is_changed() || overrides.as_ref().is_some_and(|o| o.is_changed()) || removed.contains(&entity);
        if !dirty {
            continue;
        }
        let mut recipe = character.0.clone();
        recipe.palette.upgrade_lips();
        if let Some(overrides) = &overrides {
            overrides.apply(&mut recipe);
        }
        // Same effective recipe (e.g. an override hid the change): nothing to rebuild.
        if parts.is_some_and(|p| p.recipe == recipe && p.hidden == hidden) {
            continue;
        }
        let generated = generate(&recipe);
        let bevy_mesh = to_bevy_mesh(&generated, &recipe.palette, hidden);
        let triangles = bevy_mesh.count_vertices() / 3;
        let sk = &generated.skeleton;

        // Same skeleton layout (only proportions changed, e.g. while dragging a slider): update
        // the mesh asset, bind poses and joint transforms in place. Respawning the entities
        // instead makes the character miss frames on WebGL2 (new skinned meshes need their
        // skin data and mesh uploaded before they draw).
        if let Some(parts) = parts
            && parts.joints.len() == sk.names.len()
            && let Some(mut mesh) = meshes.get_mut(&parts.mesh_handle)
            && let Some(mut ibp) = bindposes.get_mut(&parts.bindposes)
        {
            *mesh = bevy_mesh;
            *ibp = SkinnedMeshInverseBindposes::from(sk.inverse_bindposes());
            for (i, &joint) in parts.joints.iter().enumerate() {
                commands.entity(joint).insert(Transform::from_translation(sk.local_translation[i]).with_rotation(sk.local_rotation[i]));
            }
            let parts = CharacterParts { triangles, recipe, skeleton: generated.skeleton, face: generated.face, hidden, ..parts.clone() };
            commands.entity(entity).insert(parts);
            continue;
        }
        // Keep the animation root (and its AnimationPlayer state) across rebuilds.
        let animation_root = match parts {
            Some(parts) => {
                if let Some(&root) = parts.joints.first() {
                    commands.entity(root).despawn();
                }
                commands.entity(parts.mesh).despawn();
                parts.animation_root
            }
            None => {
                let root_name = Name::new(ANIMATION_ROOT);
                let id = AnimationTargetId::from_names(core::iter::once(&root_name));
                let e = commands.spawn((root_name, Transform::default(), Visibility::default(), AnimationPlayer::default(), ChildOf(entity))).id();
                commands.entity(e).insert((id, AnimatedBy(e)));
                e
            }
        };
        let material = match parts {
            Some(p) => p.material.clone(),
            None => materials.add(decal::new_material(atlas.image().clone())),
        };
        let mesh = meshes.add(bevy_mesh);
        let ibp = bindposes.add(SkinnedMeshInverseBindposes::from(sk.inverse_bindposes()));

        let mut joints: Vec<Entity> = Vec::with_capacity(sk.names.len());
        let mut paths: Vec<Vec<Name>> = Vec::with_capacity(sk.names.len());
        for i in 0..sk.names.len() {
            let name = Name::new(sk.names[i]);
            let (parent, mut path) = match sk.parents[i] {
                Some(p) => (joints[p], paths[p].clone()),
                None => (animation_root, vec![Name::new(ANIMATION_ROOT)]),
            };
            path.push(name.clone());
            let id = commands
                .spawn((
                    name,
                    Transform::from_translation(sk.local_translation[i]).with_rotation(sk.local_rotation[i]),
                    AnimationTargetId::from_names(path.iter()),
                    AnimatedBy(animation_root),
                    ChildOf(parent),
                ))
                .id();
            joints.push(id);
            paths.push(path);
        }
        let mesh_entity = commands
            .spawn((
                Name::new("CharacterMesh"),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                SkinnedMesh { inverse_bindposes: ibp.clone(), joints: joints.clone() },
                ChildOf(entity),
            ))
            .id();
        let Generated { skeleton, face, .. } = generated;
        commands.entity(entity).insert(CharacterParts { animation_root, joints, mesh: mesh_entity, mesh_handle: mesh, bindposes: ibp, triangles, recipe, material, skeleton, face, hidden });
    }
}

/// Name of the animation root node in common humanoid glTF exports.
pub const ANIMATION_ROOT: &str = "RootNode";

/// Insert on any loaded model (e.g. a humanoid glTF scene root): once its `RootNode` appears,
/// animation targets are bound by name path exactly like for generated characters, and an
/// `AnimationPlayer` is added to `RootNode`. Clips made for the rig then play on it.
#[derive(Component, Default)]
pub struct BindRigAnimation;

fn bind_rig_animation_targets(
    mut commands: Commands,
    pending: Query<Entity, With<BindRigAnimation>>,
    names: Query<&Name>,
    children: Query<&Children>,
) {
    for host in &pending {
        let Some(root) = children.iter_descendants(host).find(|&e| names.get(e).is_ok_and(|n| n.as_str() == ANIMATION_ROOT)) else {
            continue;
        };
        let mut stack = vec![(root, vec![Name::new(ANIMATION_ROOT)])];
        while let Some((e, path)) = stack.pop() {
            commands.entity(e).insert((AnimationTargetId::from_names(path.iter()), AnimatedBy(root)));
            for c in children.get(e).into_iter().flatten() {
                if let Ok(n) = names.get(*c) {
                    let mut p = path.clone();
                    p.push(n.clone());
                    stack.push((*c, p));
                }
            }
        }
        commands.entity(root).insert(AnimationPlayer::default());
        commands.entity(host).remove::<BindRigAnimation>();
    }
}

/// The generated mesh as a Bevy mesh, without the triangles of the `hidden` parts.
pub fn to_bevy_mesh(g: &Generated, palette: &Palette, hidden: BodyParts) -> Mesh {
    let m = &g.mesh;
    let color = |s| {
        let [r, g, b] = palette.get(s);
        Color::srgb_u8(r, g, b).to_linear().to_f32_array()
    };
    // For decals: the bind-pose position (uv.xy, uv_b.x) and a tag per triangle (uv_b.y: colour
    // slot + 16 * body part of the joint that moves the triangle most).
    let part_of = decal::joint_parts(&g.skeleton);
    let cap = m.positions.len();
    let (mut positions, mut normals, mut colors, mut joints, mut weights) = (Vec::with_capacity(cap), Vec::with_capacity(cap), Vec::with_capacity(cap), Vec::with_capacity(cap), Vec::with_capacity(cap));
    let mut uv0 = Vec::with_capacity(cap);
    let mut uv1 = Vec::with_capacity(cap);
    for t in 0..m.positions.len() / 3 {
        let mut weight = [0.0f32; 4];
        let mut joint = [0u16; 4];
        let mut n = 0;
        for v in t * 3..t * 3 + 3 {
            for k in 0..4 {
                let (j, w) = (m.joints[v][k], m.weights[v][k]);
                match joint[..n].iter().position(|&x| x == j) {
                    Some(i) => weight[i] += w,
                    None if n < 4 => {
                        joint[n] = j;
                        weight[n] = w;
                        n += 1;
                    }
                    None => {}
                }
            }
        }
        let main = (0..n).max_by(|&a, &b| weight[a].total_cmp(&weight[b])).map(|i| joint[i]).unwrap_or(0);
        let part = part_of.get(main as usize).copied().unwrap_or(2);
        if hidden.0 & (1 << part) != 0 {
            continue;
        }
        let tag = m.slots[t * 3] as u32 + 16 * part as u32;
        for v in t * 3..t * 3 + 3 {
            let p = m.positions[v];
            positions.push(p);
            normals.push(m.normals[v]);
            colors.push(color(m.slots[v]));
            joints.push(m.joints[v]);
            weights.push(m.weights[v]);
            uv0.push([p[0], p[1]]);
            uv1.push([p[2], tag as f32]);
        }
    }
    // Everything hidden: one zero-area triangle (empty vertex buffers upset Bevy's mesh allocator).
    if positions.is_empty() {
        positions = vec![[0.0; 3]; 3];
        normals = vec![[0.0, 1.0, 0.0]; 3];
        colors = vec![[0.0; 4]; 3];
        joints = vec![[0; 4]; 3];
        weights = vec![[1.0, 0.0, 0.0, 0.0]; 3];
        uv0 = vec![[0.0; 2]; 3];
        uv1 = vec![[0.0; 2]; 3];
    }
    let count = positions.len() as u32;
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv0)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uv1)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, bevy::mesh::VertexAttributeValues::Uint16x4(joints))
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, weights)
        .with_inserted_indices(Indices::U32((0..count).collect()))
}
