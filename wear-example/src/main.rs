//! Wearing Synty models on generated characters: whole POLYGON characters, attachments
//! (helmets, capes), fitted to each body. Loads Synty FBX source files directly (with `ufbx`,
//! building the same entities Bevy's glTF loader would: named joints + `SkinnedMesh`); a game
//! would usually convert them to glTF and spawn the scene instead.
//!
//! cargo run --release --manifest-path wear-example/Cargo.toml -- --dir /path/to/fbx
//!     --texture <atlas.png> [--shot out.png] [--pose] [--yaw 30]
//!     [--item "char:file.fbx[#MeshName]:hides:attach_joint"]…   (hides: all, none, head+torso+…)
//!     [--ref file.fbx#MeshName]   (the unchanged model next to the characters)

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::window::WindowResolution;
use mugon_sdk_characters_bevy::recipe::{u8n, HairStyle, HatStyle};
use mugon_sdk_characters_bevy::{BodyParams, BodyParts, Character, CharacterParts, CharacterPlugin, CharacterSystems, Recipe, Wear};

struct Item {
    character: usize,
    file: String,
    mesh: Option<String>,
    hides: BodyParts,
    attach: Option<String>,
}

#[derive(Resource)]
struct Args {
    dir: String,
    texture: String,
    shot: Option<String>,
    pose: bool,
    yaw: f32,
    items: Vec<Item>,
    reference: Option<(String, Option<String>)>,
    cam: Option<[f32; 6]>,
}

fn parse_hides(s: &str) -> BodyParts {
    s.split('+').fold(BodyParts::NONE, |acc, p| {
        acc | match p {
            "all" => BodyParts::ALL,
            "head" => BodyParts::HEAD,
            "neck" => BodyParts::NECK,
            "torso" => BodyParts::TORSO,
            "arms" => BodyParts::ARMS,
            "hands" => BodyParts::HANDS,
            "legs" => BodyParts::LEGS,
            "feet" => BodyParts::FEET,
            _ => BodyParts::NONE,
        }
    })
}

fn split_mesh(s: &str) -> (String, Option<String>) {
    match s.split_once('#') {
        Some((f, m)) => (f.to_string(), Some(m.to_string())),
        None => (s.to_string(), None),
    }
}

fn parse_args() -> Args {
    let mut a = Args { dir: ".".into(), texture: String::new(), shot: None, pose: false, yaw: 0.0, items: vec![], reference: None, cam: None };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--dir" => a.dir = it.next().unwrap_or_default(),
            "--texture" => a.texture = it.next().unwrap_or_default(),
            "--shot" => a.shot = it.next(),
            "--pose" => a.pose = true,
            "--yaw" => a.yaw = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0),
            "--ref" => a.reference = it.next().map(|s| split_mesh(&s)),
            "--cam" => {
                let v: Vec<f32> = it.next().unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect();
                if v.len() == 6 {
                    a.cam = Some([v[0], v[1], v[2], v[3], v[4], v[5]]);
                }
            }
            "--item" => {
                let s = it.next().unwrap_or_default();
                let f: Vec<&str> = s.split(':').collect();
                if f.len() >= 2 {
                    let (file, mesh) = split_mesh(f[1]);
                    a.items.push(Item {
                        character: f[0].parse().unwrap_or(0),
                        file,
                        mesh,
                        hides: f.get(2).map(|h| parse_hides(h)).unwrap_or(BodyParts::NONE),
                        attach: f.get(3).filter(|s| !s.is_empty()).map(|s| s.to_string()),
                    });
                }
            }
            _ => {}
        }
    }
    if a.texture.is_empty() {
        eprintln!("--texture <atlas.png> is required");
        std::process::exit(2);
    }
    if a.items.is_empty() {
        let item = |character, file: &str, mesh: Option<&str>, hides, attach: Option<&str>| Item { character, file: file.into(), mesh: mesh.map(Into::into), hides, attach: attach.map(Into::into) };
        a.items = vec![
            item(0, "SK_Chr_Solider_Male_01.fbx", None, BodyParts::ALL, None),
            item(1, "characters.fbx", Some("SM_Chr_Soldier_Female_02"), BodyParts::ALL, None),
            item(2, "SM_Chr_Attach_Helmet_01.fbx", None, BodyParts::NONE, Some("Head")),
            item(2, "SK_Chr_Attach_Cape_01.fbx", None, BodyParts::NONE, Some("Spine_03")),
        ];
        a.reference.get_or_insert(("characters.fbx".into(), Some("SM_Chr_Solider_Male_01".into())));
    }
    a
}

fn main() {
    let args = parse_args();
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(AssetPlugin { file_path: args.dir.clone(), ..default() })
                .set(WindowPlugin { primary_window: Some(Window { resolution: WindowResolution::new(1600, 900), title: "wear".into(), ..default() }), ..default() }),
        )
        .add_plugins(CharacterPlugin)
        .insert_resource(ClearColor(Color::srgb(0.55, 0.6, 0.66)))
        .insert_resource(args)
        .add_systems(Startup, setup)
        .add_systems(PostUpdate, pose.after(CharacterSystems::Rebuild).before(TransformSystems::Propagate))
        .add_systems(Update, screenshot_and_exit)
        .run();
}

fn setup(mut commands: Commands, args: Res<Args>, assets: Res<AssetServer>, mut meshes: ResMut<Assets<Mesh>>, mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    commands.spawn((
        Camera3d::default(),
        match args.cam {
            Some([x, y, z, tx, ty, tz]) => Transform::from_xyz(x, y, z).looking_at(Vec3::new(tx, ty, tz), Vec3::Y),
            None => Transform::from_xyz(0.0, 1.2, 6.4).looking_at(Vec3::new(0.0, 0.9, 0.0), Vec3::Y),
        },
    ));
    commands.spawn((DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() }, Transform::from_xyz(2.0, 4.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y)));
    commands.insert_resource(GlobalAmbientLight { brightness: 900.0, ..default() });
    commands.spawn((Mesh3d(meshes.add(Plane3d::default().mesh().size(20.0, 20.0))), MeshMaterial3d(mats.add(Color::srgb(0.42, 0.46, 0.4)))));

    let material = mats.add(StandardMaterial { base_color_texture: Some(assets.load(args.texture.clone())), perceptual_roughness: 1.0, ..default() });
    let bodies = [
        BodyParams { masculinity: u8n(1.0), height: u8n(0.5), weight: u8n(0.3), muscle: u8n(0.5), ..default() },
        BodyParams { masculinity: u8n(0.0), height: u8n(0.9), weight: u8n(0.1), muscle: u8n(0.2), ..default() },
        BodyParams { masculinity: u8n(1.0), height: u8n(0.1), weight: u8n(1.0), muscle: u8n(0.3), head_size: u8n(0.9), ..default() },
    ];
    let yaw = Quat::from_rotation_y(args.yaw.to_radians());
    let characters: Vec<Entity> = bodies
        .into_iter()
        .enumerate()
        .map(|(i, body)| {
            let mut recipe = Recipe { body, ..Recipe::random(21 + i as u64) };
            // Under a helmet: no hair or hat of our own.
            if args.items.iter().any(|it| it.character == i && it.attach.as_deref() == Some("Head")) {
                recipe.hair.style = HairStyle::Bald;
                recipe.outfit.hat = HatStyle::None;
            }
            commands.spawn((Character(recipe), Transform::from_xyz(-2.4 + i as f32 * 1.6, 0.0, 0.0).with_rotation(yaw))).id()
        })
        .collect();

    for item in &args.items {
        let path = format!("{}/{}", args.dir, item.file);
        let Some(model) = spawn_fbx(&mut commands, &path, item.mesh.as_deref(), &mut meshes, &mut bindposes, &material) else { continue };
        let wear = Wear { hides: item.hides, attach_to: item.attach.clone(), ..default() };
        let host = characters[item.character.min(characters.len() - 1)];
        commands.entity(model).insert((wear, ChildOf(host)));
    }
    if let Some((file, mesh)) = &args.reference
        && let Some(model) = spawn_fbx(&mut commands, &format!("{}/{}", args.dir, file), mesh.as_deref(), &mut meshes, &mut bindposes, &material)
    {
        commands.entity(model).insert(Transform::from_xyz(2.4, 0.0, 0.0).with_rotation(yaw));
    }
}

/// Arms down, one knee bent, head turned: shows the worn models following the joints.
fn pose(args: Res<Args>, characters: Query<&CharacterParts>, mut transforms: Query<&mut Transform>) {
    if !args.pose {
        return;
    }
    for parts in &characters {
        let sk = &parts.skeleton;
        for (name, delta) in [
            ("Shoulder_L", Quat::from_rotation_z(-1.2)),
            ("Shoulder_R", Quat::from_rotation_z(1.2)),
            ("Elbow_L", Quat::from_rotation_y(-0.6)),
            ("UpperLeg_R", Quat::from_rotation_x(-0.5)),
            ("LowerLeg_R", Quat::from_rotation_x(0.9)),
            ("Head", Quat::from_rotation_y(0.5)),
        ] {
            let j = sk.index(name);
            let world = Quat::from_mat4(&sk.bind[j]);
            if let Ok(mut t) = transforms.get_mut(parts.joints[j]) {
                t.rotation = sk.local_rotation[j] * world.inverse() * delta * world;
            }
        }
    }
}

fn screenshot_and_exit(mut commands: Commands, args: Res<Args>, mut frame: Local<u32>, mut exit: MessageWriter<AppExit>) {
    let Some(path) = &args.shot else { return };
    *frame += 1;
    if *frame == 60 {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path.clone()));
    }
    if *frame == 75 {
        exit.write(AppExit::Success);
    }
}

fn mat(m: &ufbx::Matrix) -> Mat4 {
    Mat4::from_cols_array(&[m.m00, m.m10, m.m20, 0.0, m.m01, m.m11, m.m21, 0.0, m.m02, m.m12, m.m22, 0.0, m.m03, m.m13, m.m23, 1.0].map(|x| x as f32))
}

/// Spawns an FBX file's node hierarchy (named entities) and its meshes (skinned to those
/// entities), like a glTF scene. `only`: keep just the mesh with this name.
fn spawn_fbx(commands: &mut Commands, path: &str, only: Option<&str>, meshes: &mut Assets<Mesh>, bindposes: &mut Assets<SkinnedMeshInverseBindposes>, material: &Handle<StandardMaterial>) -> Option<Entity> {
    let opts = ufbx::LoadOpts { target_axes: ufbx::CoordinateAxes::right_handed_y_up(), target_unit_meters: 1.0, ..Default::default() };
    let scene = match ufbx::load_file(path, opts) {
        Ok(s) => s,
        Err(e) => {
            error!("{path}: {:?}", e.description);
            return None;
        }
    };
    let root = commands.spawn((Name::new(path.rsplit('/').next().unwrap_or(path).to_string()), Transform::default(), Visibility::default())).id();
    let mut entities: HashMap<u32, Entity> = HashMap::new();
    fn spawn_node(commands: &mut Commands, node: &ufbx::Node, parent: Entity, entities: &mut HashMap<u32, Entity>) {
        let e = commands.spawn((Name::new(node.element.name.to_string()), Transform::from_matrix(mat(&node.node_to_parent)), Visibility::default(), ChildOf(parent))).id();
        entities.insert(node.element.element_id, e);
        for c in node.children.as_ref().iter() {
            spawn_node(commands, c, e, entities);
        }
    }
    spawn_node(commands, &scene.root_node, root, &mut entities);

    for node in scene.nodes.as_ref().iter() {
        let Some(mesh) = node.mesh.as_ref() else { continue };
        if only.is_some_and(|o| node.element.name.as_ref() != o) {
            continue;
        }
        let skin = mesh.skin_deformers.as_ref().first();
        let mut tri = Vec::new();
        let (mut pos, mut nor, mut uv, mut jo, mut we) = (vec![], vec![], vec![], vec![], vec![]);
        for face in mesh.faces.as_ref().iter() {
            let n = ufbx::triangulate_face_vec(&mut tri, mesh, *face);
            for &i in &tri[..n as usize * 3] {
                let i = i as usize;
                let p = mesh.vertex_position[i];
                pos.push([p.x as f32, p.y as f32, p.z as f32]);
                let nn = if mesh.vertex_normal.exists { mesh.vertex_normal[i] } else { ufbx::Vec3 { x: 0.0, y: 1.0, z: 0.0 } };
                nor.push([nn.x as f32, nn.y as f32, nn.z as f32]);
                let t = if mesh.vertex_uv.exists { mesh.vertex_uv[i] } else { ufbx::Vec2 { x: 0.0, y: 0.0 } };
                uv.push([t.x as f32, 1.0 - t.y as f32]);
                if let Some(skin) = skin {
                    let v = &skin.vertices[mesh.vertex_indices[i] as usize];
                    let mut ws: Vec<(u16, f32)> = (0..v.num_weights).map(|k| skin.weights[(v.weight_begin + k) as usize]).map(|w| (w.cluster_index as u16, w.weight as f32)).collect();
                    ws.sort_by(|a, b| b.1.total_cmp(&a.1));
                    ws.resize(4, (0, 0.0));
                    let sum: f32 = ws.iter().map(|w| w.1).sum::<f32>().max(1e-6);
                    jo.push([ws[0].0, ws[1].0, ws[2].0, ws[3].0]);
                    we.push([ws[0].1 / sum, ws[1].1 / sum, ws[2].1 / sum, ws[3].1 / sum]);
                }
            }
        }
        let count = pos.len() as u32;
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_indices(Indices::U32((0..count).collect()));
        let parent = entities[&node.element.element_id];
        let mut e = commands.spawn((Name::new(format!("{}_mesh", node.element.name)), MeshMaterial3d(material.clone()), ChildOf(parent)));
        match skin {
            Some(skin) => {
                m.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(jo));
                m.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, we);
                let clusters = skin.clusters.as_ref();
                let joints = clusters.iter().map(|c| c.bone_node.as_ref().map(|b| entities[&b.element.element_id]).unwrap_or(parent)).collect();
                let ibm = clusters.iter().map(|c| mat(&c.geometry_to_bone)).collect::<Vec<_>>();
                e.insert((Mesh3d(meshes.add(m)), SkinnedMesh { inverse_bindposes: bindposes.add(SkinnedMeshInverseBindposes::from(ibm)), joints }));
            }
            None => {
                e.insert((Mesh3d(meshes.add(m)), Transform::from_matrix(mat(&node.geometry_to_node))));
            }
        }
    }
    Some(root)
}
