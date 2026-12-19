//! Wearing meshes made for characters with the common humanoid rig on generated characters: outfits, modular
//! parts, attachments (helmets, hair, capes, …) or whole characters.
//!
//! Spawn the loaded model (e.g. a glTF scene converted from an FBX) as a child of a
//! [`Character`](crate::Character) with a [`Wear`] on it:
//!
//! ```no_run
//! # use bevy::prelude::*;
//! # use mugon_sdk_characters_bevy::{BodyParts, Wear};
//! # fn f(mut commands: Commands, assets: Res<AssetServer>, hero: Entity) {
//! // A whole character (or a modular torso, legs, …), skinned to the humanoid rig.
//! let knight = assets.load(GltfAssetLabel::Scene(0).from_asset("SK_Chr_Knight_01.glb"));
//! commands.spawn((SceneRoot(knight), Wear::hiding(BodyParts::ALL), ChildOf(hero)));
//! // An attachment, modelled around its joint (e.g. a helmet or cape).
//! let helmet = assets.load(GltfAssetLabel::Scene(0).from_asset("SM_Chr_Attach_Helmet_01.glb"));
//! commands.spawn((SceneRoot(helmet), Wear::on_joint("Head"), ChildOf(hero)));
//! # }
//! ```
//!
//! How it works: every mesh below the [`Wear`] entity is re-skinned to the character's joints.
//! Joints are matched by name (humanoid names in both rig conventions, and UE mannequin names as
//! used by Unreal exports); unknown joints (twist, IK, cape bones) follow
//! their nearest known parent. Meshes are not copied or edited: the fit lives in their inverse
//! bind matrices. Per joint, the mesh is moved with the joint, stretched along the bone to the
//! character's bone length and scaled across it by how much thicker or thinner the
//! character's body is there than an average body ([`Wear::fit`]). Meshes that are not skinned
//! follow one joint and get a one-joint skin.
//!
//! Two kinds of source models are recognised:
//! - **Character space**: the skin has a humanoid skeleton (hips, legs, head); the model is
//!   placed by that skeleton, wherever it was spawned.
//! - **Joint space**: no humanoid skeleton (static attachments, capes with their own bones);
//!   the model's origin is the joint in [`Wear::attach_to`] (default `Head`), axes like the
//!   character's (Y up, Z forward), as attachments are commonly authored.
//!
//! The parts in [`Wear::hides`] are removed from the generated character while the model is
//! worn, so the body doesn't poke through. Despawn the model to take it off.

use std::collections::HashMap;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

use crate::decal::BodyParts;
use crate::generate::generate;
use crate::plugin::{Character, CharacterParts};
use crate::recipe::{BeardStyle, BottomStyle, FootStyle, HairStyle, HatStyle, Outfit, Recipe, SleeveStyle, TopStyle};
use crate::rig::Skeleton;

/// Put this on a model spawned as a child (or any descendant) of a character to wear it.
/// See the [module docs](self).
#[derive(Component, Clone, Debug, PartialEq)]
#[require(Transform, Visibility)]
pub struct Wear {
    /// Parts of the generated character removed while this is worn.
    pub hides: BodyParts,
    /// Joint for models without a humanoid skeleton (their origin is this joint), and for
    /// meshes that aren't skinned and aren't below a joint. Any joint naming the matcher knows
    /// (`Head`, `Spine_03`, `spine_03`, `head`, …). Default: `Head`.
    pub attach_to: Option<String>,
    /// Stretch the model with the character's bones and scale it with the body's girth.
    /// `false`: each joint carries its part of the model unchanged.
    pub fit: bool,
    /// Extra scale across the bones and around the head on top of the fit (1 = as fitted),
    /// e.g. 1.05 if the body pokes through somewhere that isn't hidden.
    pub girth: f32,
}

impl Default for Wear {
    fn default() -> Self {
        Self { hides: BodyParts::NONE, attach_to: None, fit: true, girth: 1.0 }
    }
}

impl Wear {
    /// Wear it and remove these parts of the generated character.
    pub fn hiding(parts: BodyParts) -> Self {
        Self { hides: parts, ..default() }
    }

    /// Wear a model whose origin is this joint (an attachment).
    pub fn on_joint(joint: impl Into<String>) -> Self {
        Self { attach_to: Some(joint.into()), ..default() }
    }

    pub fn with_hides(mut self, parts: BodyParts) -> Self {
        self.hides = parts;
        self
    }

    pub fn with_girth(mut self, girth: f32) -> Self {
        self.girth = girth;
        self
    }
}

/// Parts of a character removed because of what it [`Wear`]s (kept up to date by the plugin).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HiddenBodyParts(pub BodyParts);

/// On each worn mesh: what it was before it was re-skinned.
#[derive(Component, Clone, Debug)]
pub struct WornMesh {
    /// The wearer.
    pub character: Entity,
    source_mesh: Handle<Mesh>,
    source_skin: Option<SkinnedMesh>,
    inverse_bindposes: Handle<SkinnedMeshInverseBindposes>,
}

/// On the [`Wear`] entity once its meshes are fitted to `character`.
#[derive(Component, Clone, Debug)]
pub(crate) struct WearFitted {
    character: Entity,
}

/// One-joint skinned copies of static meshes, shared by everyone wearing them.
#[derive(Resource, Default)]
pub(crate) struct SkinnedCopies(HashMap<AssetId<Mesh>, Handle<Mesh>>);

pub(crate) fn find_character(e: Entity, parents: &Query<&ChildOf>, is_character: impl Fn(Entity) -> bool) -> Option<Entity> {
    parents.iter_ancestors(e).find(|&a| is_character(a))
}

/// Keeps [`HiddenBodyParts`] on each character equal to what its [`Wear`]s hide.
pub(crate) fn collect_hidden_parts(
    mut commands: Commands,
    wears: Query<(Entity, &Wear)>,
    parents: Query<&ChildOf>,
    characters: Query<(Entity, Option<&HiddenBodyParts>), With<Character>>,
) {
    let mut hidden: HashMap<Entity, u16> = HashMap::new();
    for (e, wear) in &wears {
        if let Some(ch) = find_character(e, &parents, |a| characters.contains(a)) {
            *hidden.entry(ch).or_default() |= wear.hides.0;
        }
    }
    for (ch, current) in &characters {
        let want = hidden.get(&ch).copied().unwrap_or(0);
        match current {
            Some(c) if c.0.0 == want => {}
            None if want == 0 => {}
            Some(_) if want == 0 => {
                commands.entity(ch).remove::<HiddenBodyParts>();
            }
            _ => {
                commands.entity(ch).insert(HiddenBodyParts(BodyParts(want)));
            }
        }
    }
}

/// Fits worn models to their character: when they appear, when the character is rebuilt and
/// when their [`Wear`] changes. Runs after transform propagation (it reads where the model's
/// own joints are).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn fit_worn_meshes(
    mut commands: Commands,
    wears: Query<(Entity, Ref<Wear>, Option<&WearFitted>)>,
    characters: Query<Ref<CharacterParts>>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    pieces: Query<(&Mesh3d, Option<&SkinnedMesh>, Option<&WornMesh>, &GlobalTransform)>,
    names: Query<&Name>,
    globals: Query<&GlobalTransform>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut copies: ResMut<SkinnedCopies>,
) {
    let mut fit_cache: HashMap<Entity, BodyFit> = HashMap::new();
    for (root, wear, fitted) in &wears {
        let Some(character) = find_character(root, &parents, |a| characters.contains(a)) else {
            continue;
        };
        let Ok(parts) = characters.get(character) else {
            continue;
        };
        let up_to_date = fitted.is_some_and(|f| f.character == character) && !parts.is_changed() && !wear.is_changed();
        if up_to_date {
            continue;
        }

        // The model's meshes, as they were before we touched them.
        let mut found: Vec<(Entity, Handle<Mesh>, Option<SkinnedMesh>, Option<Handle<SkinnedMeshInverseBindposes>>, Mat4)> = Vec::new();
        for e in core::iter::once(root).chain(children.iter_descendants(root)) {
            let Ok((mesh, skin, worn, global)) = pieces.get(e) else {
                continue;
            };
            let (source_mesh, source_skin, owned) = match worn {
                Some(w) => (w.source_mesh.clone(), w.source_skin.clone(), Some(w.inverse_bindposes.clone())),
                None => (mesh.0.clone(), skin.cloned(), None),
            };
            found.push((e, source_mesh, source_skin, owned, global.to_matrix()));
        }
        if found.is_empty() {
            continue; // not spawned yet
        }
        // Wait until everything we read is loaded.
        let loaded = found.iter().all(|(_, mesh, skin, _, _)| match skin {
            Some(s) => bindposes.contains(&s.inverse_bindposes),
            None => meshes.contains(mesh),
        });
        if !loaded {
            continue;
        }

        let sk = &parts.skeleton;
        let ours = OurJoints::new(sk);
        let attach = wear.attach_to.as_deref().and_then(|n| ours.find(n, None)).unwrap_or_else(|| sk.index("Head"));

        // The model's skeleton, in world space, from the bind poses of its skins.
        let mut source: HashMap<usize, Vec3> = HashMap::new();
        let mut skins: Vec<Option<(Mat4, Vec<usize>)>> = Vec::with_capacity(found.len());
        for (_, _, skin, _, _) in &found {
            let Some(skin) = skin else {
                skins.push(None);
                continue;
            };
            let ibm = &bindposes.get(&skin.inverse_bindposes).expect("checked above")[..];
            let mapped: Vec<Option<usize>> = skin.joints.iter().map(|&j| resolve_source_joint(j, root, &ours, &names, &parents)).collect();
            // World from mesh, through the hips (or any joint) in their bind pose.
            let anchor = mapped.iter().position(|m| *m == Some(sk.index("Hips"))).unwrap_or(0);
            let world_from_mesh = match (skin.joints.get(anchor).and_then(|&j| globals.get(j).ok()), ibm.get(anchor)) {
                (Some(g), Some(m)) => g.to_matrix() * *m,
                _ => Mat4::IDENTITY,
            };
            for (k, m) in mapped.iter().enumerate() {
                if let (Some(j), Some(ibm)) = (m, ibm.get(k)) {
                    source.entry(*j).or_insert_with(|| (world_from_mesh * ibm.inverse()).transform_point3(Vec3::ZERO));
                }
            }
            skins.push(Some((world_from_mesh, mapped.iter().map(|m| m.unwrap_or(attach)).collect())));
        }

        let root_world = globals.get(root).map(|g| g.to_matrix()).unwrap_or(Mat4::IDENTITY);
        let (char_from_world, source_pos) = match humanoid_frame(&source, sk) {
            Some((frame, unit)) => {
                let cfw = Mat4::from_scale(Vec3::splat(unit)) * frame.inverse();
                let pos = source.iter().map(|(&j, p)| (j, cfw.transform_point3(*p))).collect();
                (cfw, complete_source(sk, pos))
            }
            // Joint space: the model's origin is the attach joint, axes like the character's.
            None => {
                let (_, rot, t) = root_world.to_scale_rotation_translation();
                let cfw = Mat4::from_rotation_translation(rot, t).inverse();
                (cfw, reference_relative_to(attach))
            }
        };

        let body = fit_cache.entry(character).or_insert_with(|| BodyFit::measure(&parts.recipe, sk));
        let fits = joint_fits(sk, &source_pos, body, &wear);

        for ((e, source_mesh, source_skin, owned, global), skin) in found.into_iter().zip(skins) {
            let (char_from_mesh, joints, mesh) = match (&source_skin, skin) {
                (Some(_), Some((world_from_mesh, joints))) => (char_from_world * world_from_mesh, joints, source_mesh.clone()),
                _ => {
                    // Not skinned: follow the joint it sits under, or the attach joint.
                    let joint = parents
                        .iter_ancestors(e)
                        .take_while(|&a| a != root)
                        .find_map(|a| names.get(a).ok().and_then(|n| ours.find(n.as_str(), None)))
                        .unwrap_or(attach);
                    let Some(copy) = one_joint_copy(&source_mesh, &mut meshes, &mut copies) else {
                        continue;
                    };
                    (char_from_world * global, vec![joint], copy)
                }
            };
            let inverse: Vec<Mat4> = joints.iter().map(|&j| sk.bind[j].inverse() * fits[j] * char_from_mesh).collect();
            let handle = match owned {
                Some(h) => {
                    if let Some(mut asset) = bindposes.get_mut(&h) {
                        *asset = SkinnedMeshInverseBindposes::from(inverse);
                    }
                    h
                }
                None => bindposes.add(SkinnedMeshInverseBindposes::from(inverse)),
            };
            let skin = SkinnedMesh { inverse_bindposes: handle.clone(), joints: joints.iter().map(|&j| parts.joints[j]).collect() };
            commands.entity(e).insert((
                Mesh3d(mesh),
                skin,
                NoFrustumCulling,
                WornMesh { character, source_mesh, source_skin, inverse_bindposes: handle },
            ));
        }
        commands.entity(root).insert(WearFitted { character });
    }
}

/// A copy of a static mesh with every vertex on joint 0.
fn one_joint_copy(source: &Handle<Mesh>, meshes: &mut Assets<Mesh>, copies: &mut SkinnedCopies) -> Option<Handle<Mesh>> {
    if let Some(h) = copies.0.get(&source.id()) {
        return Some(h.clone());
    }
    let mut mesh = meshes.get(source)?.clone();
    let n = mesh.count_vertices();
    mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(vec![[0; 4]; n]));
    mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, vec![[1.0f32, 0.0, 0.0, 0.0]; n]);
    let h = meshes.add(mesh);
    copies.0.insert(source.id(), h.clone());
    Some(h)
}

// ---------------------------------------------------------------------------------------------
// Joint names

/// The character's joints by canonical name.
struct OurJoints(HashMap<String, usize>);

impl OurJoints {
    fn new(sk: &Skeleton) -> Self {
        let mut map = HashMap::new();
        for i in 0..sk.names.len() {
            let side = side_from_ancestors(sk, i);
            if let Some(c) = canonical(sk.names[i], side) {
                map.entry(c).or_insert(i);
            }
        }
        Self(map)
    }

    fn find(&self, name: &str, side: Option<char>) -> Option<usize> {
        canonical(name, side).and_then(|c| self.0.get(&c).copied())
    }
}

fn side_from_ancestors(sk: &Skeleton, mut i: usize) -> Option<char> {
    while let Some(p) = sk.parents[i] {
        if let Some((_, Some(side))) = split_side(sk.names[p]) {
            return Some(side);
        }
        i = p;
    }
    None
}

/// Our joint for a joint of the model: by name, else its nearest known ancestor.
/// Only joints below the model's `root` count (not the character's, if it's worn under one).
fn resolve_source_joint(joint: Entity, root: Entity, ours: &OurJoints, names: &Query<&Name>, parents: &Query<&ChildOf>) -> Option<usize> {
    let chain = || core::iter::once(joint).chain(parents.iter_ancestors(joint)).take_while(move |&a| a != root);
    // Side from the nearest ancestor that has one (some FBX files name both hands' fingers
    // the same).
    let side = chain().skip(1).find_map(|a| names.get(a).ok().and_then(|n| split_side(n.as_str())).and_then(|(_, s)| s));
    chain().find_map(|e| names.get(e).ok().and_then(|n| ours.find(n.as_str(), side)))
}

fn is_finger(base: &str) -> bool {
    ["thumb_0", "indexfinger_0", "finger_0", "index_0", "middle_0", "ring_0", "pinky_0"].iter().any(|p| base.starts_with(p))
}

/// Lower-case base name and side (`L`/`R`) from a suffix (`_L`, `_r`, and `_1` on
/// right-hand fingers). Strips FBX/glTF namespaces (`rig:Hips`).
fn split_side(raw: &str) -> Option<(String, Option<char>)> {
    let name = raw.rsplit([':', '|']).next()?.to_ascii_lowercase();
    if let Some(b) = name.strip_suffix("_l") {
        return Some((b.to_string(), Some('L')));
    }
    if let Some(b) = name.strip_suffix("_r") {
        return Some((b.to_string(), Some('R')));
    }
    if let Some(b) = name.strip_suffix("_1")
        && is_finger(b)
    {
        return Some((b.to_string(), Some('R')));
    }
    Some((name, None))
}

/// Humanoid (RIG_X-style, sides always suffixed) name for a joint name of any known rig.
fn canonical(raw: &str, side_hint: Option<char>) -> Option<String> {
    let (base, side) = split_side(raw)?;
    let num = |prefix: &str| base.strip_prefix(prefix).filter(|n| n.len() == 2 && n.starts_with('0')).map(str::to_string);
    let (name, sided): (String, bool) = match base.as_str() {
        "root" => ("Root".into(), false),
        "hips" | "pelvis" => ("Hips".into(), false),
        "spine_01" | "spine_02" | "spine_03" => (format!("Spine_{}", &base[6..]), false),
        "neck" | "neck_01" => ("Neck".into(), false),
        "head" => ("Head".into(), false),
        "eyes" => ("Eyes".into(), false),
        "eyebrows" => ("Eyebrows".into(), false),
        "jaw" => ("Jaw".into(), false),
        "clavicle" => ("Clavicle".into(), true),
        "shoulder" | "upperarm" => ("Shoulder".into(), true),
        "elbow" | "lowerarm" => ("Elbow".into(), true),
        "hand" => ("Hand".into(), true),
        "upperleg" | "thigh" => ("UpperLeg".into(), true),
        "lowerleg" | "calf" => ("LowerLeg".into(), true),
        "ankle" | "foot" => ("Ankle".into(), true),
        "ball" => ("Ball".into(), true),
        "toes" => ("Toes".into(), true),
        _ => {
            if let Some(n) = num("thumb_") {
                (format!("Thumb_{n}"), true)
            } else if let Some(n) = num("indexfinger_").or_else(|| num("index_")) {
                (format!("IndexFinger_{n}"), true)
            } else {
                let n = num("finger_").or_else(|| num("middle_")).or_else(|| num("ring_")).or_else(|| num("pinky_"))?;
                (format!("Finger_{n}"), true)
            }
        }
    };
    if !sided {
        return Some(name);
    }
    let side = side.or(side_hint).or_else(|| is_finger(&base).then_some('L'))?;
    Some(format!("{name}_{side}"))
}

// ---------------------------------------------------------------------------------------------
// Source skeleton

/// Character frame of a humanoid source skeleton (world space, rigid) and the factor that
/// brings it to meters, if the skeleton has hips, legs and a head (or neck / chest).
fn humanoid_frame(source: &HashMap<usize, Vec3>, sk: &Skeleton) -> Option<(Mat4, f32)> {
    let get = |n: &str| source.get(&sk.index(n)).copied();
    let hips = get("Hips")?;
    let (l, r) = (get("UpperLeg_L")?, get("UpperLeg_R")?);
    let top = get("Head").or_else(|| get("Neck")).or_else(|| get("Spine_03"))?;
    let x = (l - r).normalize_or_zero();
    let up = top - hips;
    let y = (up - x * x.dot(up)).normalize_or_zero();
    if x == Vec3::ZERO || y == Vec3::ZERO {
        return None;
    }
    let z = x.cross(y);
    // Ground: the root joint, else below the ankles.
    let origin = match get("Root") {
        Some(root) if (hips - root).dot(y) > 0.2 * up.length() => hips - y * (hips - root).dot(y),
        _ => {
            let ankles = match (get("Ankle_L"), get("Ankle_R")) {
                (Some(a), Some(b)) => (a + b) * 0.5,
                _ => hips - y * up.length() * 1.2,
            };
            hips - y * ((hips - ankles).dot(y) * 1.1)
        }
    };
    let frame = Mat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), origin.extend(1.0));
    // A model in centimeters (an FBX imported without unit conversion) is 100× too big.
    let reference_hips = reference_world()[sk.index("Hips")].y;
    let hips_height = (hips - origin).dot(y);
    let ratio = reference_hips / hips_height.max(1e-6);
    let unit = if (0.5..2.0).contains(&ratio) { 1.0 } else { ratio };
    Some((frame, unit))
}

/// World positions of the reference humanoid rig.
fn reference_world() -> Vec<Vec3> {
    crate::rig::reference_world(crate::rig::JOINTS).0
}

/// Fill in joints the model's skeleton doesn't have (by reference offsets from their parent).
fn complete_source(sk: &Skeleton, mut pos: HashMap<usize, Vec3>) -> Vec<Vec3> {
    let reference = reference_world();
    let mut out = vec![Vec3::ZERO; sk.names.len()];
    for i in 0..sk.names.len() {
        out[i] = match (pos.remove(&i), sk.parents[i]) {
            (Some(p), _) => p,
            (None, Some(parent)) => out[parent] + reference[i] - reference[parent],
            (None, None) => Vec3::ZERO,
        };
    }
    out
}

/// The reference rig moved so that `joint` is at the origin (joint-space models).
fn reference_relative_to(joint: usize) -> Vec<Vec3> {
    let reference = reference_world();
    reference.iter().map(|p| *p - reference[joint]).collect()
}

// ---------------------------------------------------------------------------------------------
// Fitting

/// How much thicker the character's body is than an average one, per joint.
struct BodyFit {
    /// Across the bone (side, front) per joint, `None` where the body has too few vertices.
    girth: Vec<Option<Vec2>>,
    /// Head size per axis.
    head: Vec3,
    /// Centre of the head's box from the head joint: the character's, the reference's.
    head_center: (Vec3, Vec3),
}

/// Size and centre (from the head joint) of the bald reference heads, measured on the
/// Ancient Empire soldiers (male, female): (size, centre).
const REFERENCE_HEAD_MASCULINE: (Vec3, Vec3) = (Vec3::new(0.266, 0.299, 0.257), Vec3::new(0.0, 0.069, 0.011));
const REFERENCE_HEAD_FEMININE: (Vec3, Vec3) = (Vec3::new(0.283, 0.279, 0.257), Vec3::new(0.0, 0.080, 0.006));

/// The joint a joint's bone points to: the child continuing the parent's direction (spine →
/// neck rather than the clavicles), or for the hips the first spine joint.
fn bone_end(sk: &Skeleton, j: usize, pos: &[Vec3]) -> Option<usize> {
    let parent = sk.parents[j]?;
    let dir = (pos[j] - pos[parent]).normalize_or(Vec3::Y);
    (0..sk.names.len())
        .filter(|&c| sk.parents[c] == Some(j) && pos[c].distance(pos[j]) > 1e-4)
        .max_by(|&a, &b| dir.dot((pos[a] - pos[j]).normalize()).total_cmp(&dir.dot((pos[b] - pos[j]).normalize())))
        .filter(|&c| dir.dot((pos[c] - pos[j]).normalize()) > 0.3)
}

fn is_head(sk: &Skeleton, mut j: usize) -> bool {
    loop {
        if sk.names[j] == "Head" {
            return true;
        }
        match sk.parents[j] {
            Some(p) => j = p,
            None => return false,
        }
    }
}

/// Side and front directions across a bone.
fn across(axis: Vec3) -> (Vec3, Vec3) {
    let front = if axis.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
    let front = (front - axis * axis.dot(front)).normalize();
    (axis.cross(front), front)
}

/// The body without clothes, hair or markings (what the girth is measured on).
fn bare(r: &Recipe) -> Recipe {
    let mut b = r.clone();
    b.outfit = Outfit { top: TopStyle::Bare, sleeves: SleeveStyle::None, bottom: BottomStyle::Trousers, feet: FootStyle::Barefoot, hat: HatStyle::None, ..default() };
    b.hair.style = HairStyle::Bald;
    b.beard.style = BeardStyle::None;
    b
}

/// Absolute girth per joint, head size and head centre (from the head joint) of a recipe's
/// bare body.
fn measure(recipe: &Recipe) -> (Vec<Option<Vec2>>, Vec3, Vec3) {
    let g = generate(&bare(recipe));
    let sk = &g.skeleton;
    let n = sk.names.len();
    let mut sum = vec![(Vec2::ZERO, 0u32); n];
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let ends: Vec<Option<usize>> = (0..n).map(|j| bone_end(sk, j, &sk.world_pos)).collect();
    for (v, p) in g.mesh.positions.iter().enumerate() {
        let p = Vec3::from_array(*p);
        let (w, k) = g.mesh.weights[v].iter().zip(&g.mesh.joints[v]).fold((0.0f32, 0u16), |best, (&w, &j)| if w > best.0 { (w, j) } else { best });
        let j = k as usize;
        if is_head(sk, j) {
            lo = lo.min(p);
            hi = hi.max(p);
            continue;
        }
        let Some(c) = ends[j] else { continue };
        if w < 0.5 {
            continue;
        }
        let (a, b) = (sk.world_pos[j], sk.world_pos[c]);
        let axis = (b - a).normalize();
        let d = p - a;
        let d = d - axis * d.dot(axis).clamp(0.0, (b - a).length());
        let (side, front) = across(axis);
        sum[j].0 += Vec2::new(d.dot(side).abs(), d.dot(front).abs());
        sum[j].1 += 1;
    }
    let girth = sum.into_iter().map(|(s, c)| (c >= 6).then(|| s / c as f32)).collect();
    let center = (hi + lo) * 0.5 - sk.world_pos[sk.index("Head")];
    (girth, (hi - lo).max(Vec3::splat(1e-3)), center)
}

impl BodyFit {
    fn measure(recipe: &Recipe, sk: &Skeleton) -> Self {
        // An average body of the same sex and rig: what the model is assumed to be made for.
        let mut average = Recipe::default();
        average.body.masculinity = recipe.body.masculinity;
        let (ours, ours_head, ours_center) = measure(recipe);
        let (avg, _, _) = measure(&average);
        let mut girth = vec![None; sk.names.len()];
        for j in 0..sk.names.len() {
            if let (Some(a), Some(b)) = (ours[j], avg[j]) {
                girth[j] = Some((a / b.max(Vec2::splat(1e-3))).clamp(Vec2::splat(0.5), Vec2::splat(2.0)));
            }
        }
        // Heads are fitted to the reference base head (hats and helmets are made for it, and our
        // heads are taller on top).
        let m = recipe.body.masculinity.f();
        let (ref_size, ref_center) = (REFERENCE_HEAD_FEMININE.0.lerp(REFERENCE_HEAD_MASCULINE.0, m), REFERENCE_HEAD_FEMININE.1.lerp(REFERENCE_HEAD_MASCULINE.1, m));
        let head = (ours_head / ref_size).clamp(Vec3::splat(0.5), Vec3::splat(2.0));
        Self { girth, head, head_center: (ours_center, ref_center) }
    }
}

/// Per joint (character space → character space): where a point of the model near that joint
/// goes on the character, in bind pose.
fn joint_fits(sk: &Skeleton, source: &[Vec3], body: &BodyFit, wear: &Wear) -> Vec<Mat4> {
    let n = sk.names.len();
    let ours = &sk.world_pos;
    let mut linear = vec![Mat3::IDENTITY; n];
    let mut fits = vec![Mat4::IDENTITY; n];
    let head = sk.index("Head");
    let hips = sk.index("Hips");
    let overall = ours[hips].y / source[hips].y.max(1e-3);
    let mut girth = vec![Vec2::splat(overall); n];
    for j in 0..n {
        // Joints are ordered parents first.
        let inherited = sk.parents[j].map(|p| girth[p]).unwrap_or(Vec2::splat(overall));
        girth[j] = body.girth[j].unwrap_or(inherited);
        if !wear.fit {
            fits[j] = Mat4::from_translation(ours[j] - source[j]);
            continue;
        }
        let (center_ours, center_src, l) = if is_head(sk, j) {
            // The head's box onto the character's head's box.
            let (ours_center, avg_center) = body.head_center;
            (ours[head] + ours_center, source[head] + avg_center, Mat3::from_diagonal(body.head * wear.girth))
        } else if let Some(c) = bone_end(sk, j, ours) {
            let (a_src, a_our) = (source[c] - source[j], ours[c] - ours[j]);
            let stretch = a_our.length() / a_src.length().max(1e-4);
            let (axis_src, axis_our) = (a_src.normalize_or(Vec3::Y), a_our.normalize_or(Vec3::Y));
            let (side, front) = across(axis_src);
            let basis = Mat3::from_cols(side, axis_src, front);
            let g = girth[j] * wear.girth;
            let scale = basis * Mat3::from_diagonal(Vec3::new(g.x, stretch, g.y)) * basis.transpose();
            (ours[j], source[j], Mat3::from_quat(Quat::from_rotation_arc(axis_src, axis_our)) * scale)
        } else {
            // Ends of chains (hands, toes, fingertips, root): like the parent bone.
            let l = sk.parents[j].map(|p| linear[p]).unwrap_or(Mat3::from_diagonal(Vec3::splat(overall)));
            (ours[j], source[j], l)
        };
        linear[j] = l;
        fits[j] = Mat4::from_translation(center_ours) * Mat4::from_mat3(l) * Mat4::from_translation(-center_src);
    }
    fits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joint_names_of_all_rigs_resolve() {
        let sk = crate::generate::generate(&Recipe::default()).skeleton;
        let ours = OurJoints::new(&sk);
        assert_eq!(ours.0.len(), sk.names.len(), "every joint has its own canonical name");
        let i = |n: &str| sk.index(n);
        for (name, side, want) in [
            ("Hips", None, "Hips"),
            ("pelvis", None, "Hips"),
            ("rig:Spine_03", None, "Spine_03"),
            ("upperarm_l", None, "Shoulder_L"),
            ("lowerarm_r", None, "Elbow_R"),
            ("thigh_r", None, "UpperLeg_R"),
            ("foot_l", None, "Ankle_L"),
            ("neck_01", None, "Neck"),
            ("Thumb_01_R", None, "Thumb_01_R"),
            ("Thumb_01_1", None, "Thumb_01_R"),
            ("Thumb_01", Some('R'), "Thumb_01_R"),
            ("Thumb_01", None, "Thumb_01_L"),
            ("middle_02_r", None, "Finger_02_R"),
        ] {
            let got = ours.find(name, side).map(|j| sk.names[j]);
            let want = canonical(want, None).and_then(|c| ours.0.get(&c).copied()).map(|j| sk.names[j]);
            assert!(got.is_some() && got == want, "{name} -> {got:?}, want {want:?}");
        }
        assert!(ours.find("ik_hand_gun", None).is_none());
        assert!(ours.find("Cape_01", None).is_none());
        let _ = i("Root");
    }

    /// A model made for the reference rig, worn by the average body, stays where it is
    /// (except on the head, which is fitted to the reference head).
    #[test]
    fn reference_model_on_average_body_is_unchanged() {
        let recipe = Recipe::default();
        let sk = crate::generate::generate(&recipe).skeleton;
        let body = BodyFit::measure(&recipe, &sk);
        let fits = joint_fits(&sk, &sk.world_pos, &body, &Wear::default());
        for (j, f) in fits.iter().enumerate().filter(|(j, _)| !is_head(&sk, *j)) {
            let p = sk.world_pos[j] + Vec3::new(0.03, 0.02, 0.05);
            assert!(f.transform_point3(p).distance(p) < 1e-4, "{} moved", sk.names[j]);
        }
    }

    /// A reference-sized head's top lands on the character's head top.
    #[test]
    fn helmets_reach_the_top_of_the_head() {
        for m in [0.0, 1.0] {
            let mut recipe = Recipe::default();
            recipe.body.masculinity = crate::recipe::u8n(m);
            recipe.body.head_size = crate::recipe::u8n(0.9);
            let sk = crate::generate::generate(&recipe).skeleton;
            let body = BodyFit::measure(&recipe, &sk);
            let (_, size, center) = measure(&recipe);
            let ours_top = sk.world_pos[sk.index("Head")] + center + Vec3::Y * size.y * 0.5;
            let reference = crate::rig::reference_world(crate::rig::JOINTS).0;
            let r = if m > 0.5 { REFERENCE_HEAD_MASCULINE } else { REFERENCE_HEAD_FEMININE };
            let head = sk.index("Head");
            let reference_top = reference[head] + r.1 + Vec3::Y * r.0.y * 0.5;
            let fits = joint_fits(&sk, &reference, &body, &Wear::default());
            assert!(fits[head].transform_point3(reference_top).distance(ours_top) < 1e-3);
        }
    }

    /// A heavier body makes the model wider around the belly, not taller.
    #[test]
    fn heavier_body_widens_the_model() {
        let average = Recipe::default();
        let reference = crate::generate::generate(&average).skeleton;
        let mut heavy = average.clone();
        heavy.body.weight = crate::recipe::u8n(1.0);
        let sk = crate::generate::generate(&heavy).skeleton;
        let fits = joint_fits(&sk, &reference.world_pos, &BodyFit::measure(&heavy, &sk), &Wear::default());
        let j = sk.index("Spine_01");
        let belly = reference.world_pos[j] + Vec3::new(0.0, 0.05, 0.15);
        let moved = fits[j].transform_point3(belly) - sk.world_pos[j];
        let before = belly - reference.world_pos[j];
        assert!(moved.z > before.z * 1.05, "belly {before} -> {moved}");
        assert!((moved.y - before.y).abs() < 0.02, "belly height {before} -> {moved}");
    }
}
