//! Spike preview: a few generated characters next to an optional reference model.
//!
//! cargo run --release --example preview -- [--shot out.png] [--ref-lib /path/to/library]
//!     [--ref <gltf>] [--ref-node <node>]

use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::window::WindowResolution;
use mugon_sdk_characters_bevy::recipe::{u8n, HairStyle, HatStyle, TopStyle};
use mugon_sdk_characters_bevy::{BindRigAnimation, BodyParams, Character, CharacterPlugin, HeadParams, Recipe};

#[derive(Resource, Default, Clone)]
struct Args {
    shot: Option<String>,
    ref_lib: Option<String>,
    ref_path: Option<String>,
    ref_node: Option<String>,
    yaw: f32,
    anim: Option<String>,
    frames: Option<u32>,
    cam: Option<[f32; 6]>,
    seeds: Vec<u64>,
    /// Per-character overrides, cycled: hair style / hat labels, "masculinity,weight" pairs.
    hairs: Vec<String>,
    hats: Vec<String>,
    tops: Vec<String>,
    vests: Vec<bool>,
    muscles: Vec<f32>,
    bodies: Vec<(f32, f32)>,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--shot" => a.shot = it.next(),
            "--ref-lib" => a.ref_lib = it.next(),
            "--ref" => a.ref_path = it.next(),
            "--ref-node" => a.ref_node = it.next(),
            "--anim" => a.anim = it.next(),
            "--frames" => a.frames = it.next().and_then(|s| s.parse().ok()),
            "--cam" => {
                let v: Vec<f32> = it.next().unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect();
                if v.len() == 6 {
                    a.cam = Some([v[0], v[1], v[2], v[3], v[4], v[5]]);
                }
            }
            "--seeds" => a.seeds = it.next().unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect(),
            "--hairs" => a.hairs = it.next().unwrap_or_default().split(',').map(str::to_string).collect(),
            "--hats" => a.hats = it.next().unwrap_or_default().split(',').map(str::to_string).collect(),
            "--tops" => a.tops = it.next().unwrap_or_default().split(',').map(str::to_string).collect(),
            "--vests" => a.vests = it.next().unwrap_or_default().split(',').map(|x| x == "1").collect(),
            "--muscles" => a.muscles = it.next().unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect(),
            "--bodies" => {
                a.bodies = it
                    .next()
                    .unwrap_or_default()
                    .split(';')
                    .filter_map(|p| {
                        let (m, w) = p.split_once(',')?;
                        Some((m.parse().ok()?, w.parse().ok()?))
                    })
                    .collect()
            }
            "--yaw" => a.yaw = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0),
            _ => {}
        }
    }
    a
}

fn main() {
    let args = parse_args();
    let file_path = args.ref_lib.clone().unwrap_or_else(|| "assets".into());
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(AssetPlugin { file_path, ..default() })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        resolution: WindowResolution::new(1600, 900),
                        title: "character preview".into(),
                        ..default()
                    }),
                    ..default()
                }),
        )
        .add_plugins(CharacterPlugin)
        .insert_resource(ClearColor(Color::srgb(0.55, 0.6, 0.66)))
        .insert_resource(args)
        .add_systems(Startup, setup)
        .add_systems(Update, (hide_other_reference_nodes, screenshot_and_exit, report, start_animation))
        .run();
}

fn setup(mut commands: Commands, args: Res<Args>, assets: Res<AssetServer>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut graphs: ResMut<Assets<AnimationGraph>>) {
    commands.spawn((
        Camera3d::default(),
        match args.cam {
            Some([x, y, z, tx, ty, tz]) => Transform::from_xyz(x, y, z).looking_at(Vec3::new(tx, ty, tz), Vec3::Y),
            None => Transform::from_xyz(0.0, 1.2, 6.4).looking_at(Vec3::new(0.0, 0.9, 0.0), Vec3::Y),
        },
    ));
    commands.spawn((
        DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_xyz(2.0, 4.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight { brightness: 900.0, ..default() });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(20.0, 20.0))),
        MeshMaterial3d(mats.add(Color::srgb(0.42, 0.46, 0.4))),
    ));

    let yaw = Quat::from_rotation_y(args.yaw.to_radians());
    let variants = [
        BodyParams { masculinity: u8n(1.0), height: u8n(0.5), weight: u8n(0.3), muscle: u8n(0.5), head_size: u8n(0.5), ..default() },
        BodyParams { masculinity: u8n(0.0), height: u8n(0.5), weight: u8n(0.2), muscle: u8n(0.2), head_size: u8n(0.5), ..default() },
        BodyParams { masculinity: u8n(1.0), height: u8n(0.2), weight: u8n(1.0), muscle: u8n(0.3), head_size: u8n(0.8), ..default() },
    ];
    let mut recipes: Vec<Recipe> = variants.into_iter().map(|body| Recipe { body, head: HeadParams::default(), ..default() }).collect();
    if !args.seeds.is_empty() {
        recipes = args.seeds.iter().map(|&s| Recipe::random(s)).collect();
    }
    for (i, r) in recipes.iter_mut().enumerate() {
        if !args.hairs.is_empty() {
            let l = &args.hairs[i % args.hairs.len()];
            r.hair.style = *HairStyle::ALL.iter().find(|s| s.label() == l).unwrap_or(&r.hair.style);
        }
        if !args.hats.is_empty() {
            let l = &args.hats[i % args.hats.len()];
            r.outfit.hat = *HatStyle::ALL.iter().find(|s| s.label() == l).unwrap_or(&r.outfit.hat);
        }
        if !args.tops.is_empty() {
            let l = &args.tops[i % args.tops.len()];
            r.outfit.top = *TopStyle::ALL.iter().find(|s| s.label() == l).unwrap_or(&r.outfit.top);
        }
        if !args.vests.is_empty() {
            r.outfit.vest = args.vests[i % args.vests.len()];
        }
        if !args.muscles.is_empty() {
            r.body.muscle = u8n(args.muscles[i % args.muscles.len()]);
        }
        if !args.bodies.is_empty() {
            let (m, w) = args.bodies[i % args.bodies.len()];
            r.body.masculinity = u8n(m);
            r.body.weight = u8n(w);
        }
    }
    let n = recipes.len() as f32;
    let spacing = if n > 3.0 { 4.8 / (n - 1.0) } else { 1.6 };
    for (i, recipe) in recipes.into_iter().enumerate() {
        commands.spawn((Character(recipe), Transform::from_xyz(-2.4 + i as f32 * spacing, 0.0, 0.0).with_rotation(yaw)));
    }

    if let Some(path) = &args.ref_path {
        let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(path.clone()));
        commands.spawn((WorldAssetRoot(scene), BindRigAnimation, Transform::from_xyz(2.4, 0.0, 0.0).with_rotation(yaw)));
    }
    if let Some(anim) = &args.anim {
        let clip = assets.load(GltfAssetLabel::Animation(0).from_asset(anim.clone()));
        let (graph, node) = AnimationGraph::from_clip(clip);
        commands.insert_resource(Anim { graph: graphs.add(graph), node });
    }
}

/// Reference files contain many characters at the origin; keep only the requested one.
fn hide_other_reference_nodes(args: Res<Args>, mut q: Query<(&Name, &mut Visibility)>) {
    let Some(keep) = &args.ref_node else { return };
    for (name, mut vis) in &mut q {
        let n = name.as_str();
        let is_part = n.starts_with("Character_") || n.starts_with("Item_") || n.starts_with("SM_") || n.starts_with("Chr_");
        if is_part && !n.starts_with(keep.as_str()) && *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }
}

fn report(q: Query<&mugon_sdk_characters_bevy::plugin::CharacterParts, Added<mugon_sdk_characters_bevy::plugin::CharacterParts>>) {
    for p in &q {
        info!("character: {} triangles, {} joints", p.triangles, p.joints.len());
    }
}

fn screenshot_and_exit(mut commands: Commands, args: Res<Args>, mut frame: Local<u32>, mut exit: MessageWriter<AppExit>) {
    let Some(path) = &args.shot else { return };
    *frame += 1;
    let at = args.frames.unwrap_or(60);
    if *frame == at {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path.clone()));
    }
    if *frame == at + 15 {
        exit.write(AppExit::Success);
    }
}

#[derive(Resource)]
struct Anim {
    graph: Handle<AnimationGraph>,
    node: AnimationNodeIndex,
}

fn start_animation(mut commands: Commands, anim: Option<Res<Anim>>, mut players: Query<(Entity, &mut AnimationPlayer), Without<AnimationGraphHandle>>) {
    let Some(anim) = anim else { return };
    for (e, mut player) in &mut players {
        player.play(anim.node).repeat();
        commands.entity(e).insert(AnimationGraphHandle(anim.graph.clone()));
    }
}
