//! Decals: tattoos and makeup from the recipe, and blood / mud / dirt a game adds at runtime.
//!
//! Left to right: tattoos (front), the same character from behind, makeup and face paint, and a
//! fighter the game splatters: mud on the shins, soot on the chest, then sword hits placed from
//! world-space points on its animated (bent) arm.
//!
//! cargo run --release -p mugon-sdk-characters-bevy --example decals -- [--face] [--shot out.png]

use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use mugon_sdk_characters_bevy::decal::{CharacterDecals, Decal, DecalAt, Splat};
use mugon_sdk_characters_bevy::recipe::{u8n, BodySpot, BottomStyle, FootStyle, HatStyle, MakeupLayer, Tattoo, TattooDesign, TopStyle};
use mugon_sdk_characters_bevy::rig::Bone;
use mugon_sdk_characters_bevy::{Character, CharacterParts, CharacterPlugin, Recipe};

#[derive(Resource)]
struct Args {
    shot: Option<String>,
    face: bool,
    /// Camera position and look-at point.
    cam: Option<[f32; 6]>,
}

#[derive(Component)]
struct Fighter;

fn main() {
    let mut args = Args { shot: None, face: false, cam: None };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--shot" => args.shot = it.next(),
            "--face" => args.face = true,
            "--cam" => {
                let v: Vec<f32> = it.next().unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect();
                args.cam = v.try_into().ok();
            }
            _ => {}
        }
    }
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(CharacterPlugin)
        .insert_resource(ClearColor(Color::srgb(0.55, 0.6, 0.66)))
        .insert_resource(args)
        .add_systems(Startup, setup)
        .add_systems(Update, (fight, screenshot))
        .run();
}

fn tattoo(design: TattooDesign, spot: BodySpot, color: [u8; 3]) -> Tattoo {
    Tattoo { design, spot, color, ..Default::default() }
}

fn bare(seed: u64) -> Recipe {
    let mut r = Recipe::random(seed);
    r.outfit.top = TopStyle::Bare;
    r.outfit.bottom = BottomStyle::Shorts;
    r.outfit.feet = FootStyle::Barefoot;
    r.outfit.hat = HatStyle::None;
    (r.outfit.cape, r.outfit.scarf, r.outfit.gloves, r.outfit.pauldrons, r.outfit.bracers, r.outfit.vest) = (false, false, false, false, false, false);
    r
}

fn setup(mut commands: Commands, args: Res<Args>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let cam = if args.face { Transform::from_xyz(0.9, 1.6, 0.9).looking_at(Vec3::new(0.9, 1.57, 0.0), Vec3::Y) } else { Transform::from_xyz(0.0, 1.3, 7.0).looking_at(Vec3::new(0.0, 1.0, 0.0), Vec3::Y) };
    let cam = match args.cam {
        Some([x, y, z, tx, ty, tz]) => Transform::from_xyz(x, y, z).looking_at(Vec3::new(tx, ty, tz), Vec3::Y),
        None => cam,
    };
    commands.spawn((Camera3d::default(), cam));
    commands.spawn((DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() }, Transform::from_xyz(2.0, 4.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y)));
    commands.insert_resource(GlobalAmbientLight { brightness: 900.0, ..default() });
    commands.spawn((Mesh3d(meshes.add(Plane3d::default().mesh().size(20.0, 20.0))), MeshMaterial3d(mats.add(Color::srgb(0.42, 0.46, 0.4)))));

    let ink = [30, 38, 56];
    let mut inked = bare(4);
    inked.body.masculinity = u8n(1.0);
    inked.markings.tattoos = vec![
        tattoo(TattooDesign::Tribal, BodySpot::ShoulderL, ink),
        Tattoo { mirror: true, ..tattoo(TattooDesign::Band, BodySpot::UpperArmR, ink) },
        tattoo(TattooDesign::Sun, BodySpot::Chest, [150, 40, 40]),
        tattoo(TattooDesign::Spiral, BodySpot::ForearmL, ink),
        Tattoo { glow: true, ..tattoo(TattooDesign::Runes, BodySpot::ForearmR, [70, 170, 230]) },
        tattoo(TattooDesign::Dagger, BodySpot::ShinR, ink),
        tattoo(TattooDesign::Triskele, BodySpot::UpperBack, [40, 90, 60]),
        tattoo(TattooDesign::Star, BodySpot::HandR, ink),
        tattoo(TattooDesign::Skull, BodySpot::ThighL, ink),
        tattoo(TattooDesign::Feather, BodySpot::Neck, ink),
    ];
    let at = |x: f32, yaw: f32| Transform::from_xyz(x, 0.0, 0.0).with_rotation(Quat::from_rotation_y(yaw));
    commands.spawn((Character(inked.clone()), at(-2.7, 0.0)));
    commands.spawn((Character(inked), at(-0.9, core::f32::consts::PI)));
    // (1.8 m apart: T-posed arms would overlap otherwise.)

    let mut made_up = Recipe::random(8);
    made_up.body.masculinity = u8n(0.0);
    made_up.beard = Default::default();
    made_up.outfit.hat = HatStyle::None;
    let mk = &mut made_up.markings.makeup;
    mk.eyeshadow = MakeupLayer { amount: u8n(0.8), color: [110, 70, 150] };
    mk.eyeliner = MakeupLayer { amount: u8n(1.0), color: [20, 16, 18] };
    mk.blush = MakeupLayer { amount: u8n(0.7), color: [220, 100, 110] };
    mk.lipstick = MakeupLayer { amount: u8n(0.9), color: [170, 30, 60] };
    made_up.markings.tattoos = vec![Tattoo { mirror: true, ..tattoo(TattooDesign::Dots, BodySpot::CheekL, [240, 240, 240]) }, tattoo(TattooDesign::Moon, BodySpot::Forehead, [60, 80, 170])];
    commands.spawn((Character(made_up), at(0.9, 0.0)));

    let mut fighter = Recipe::random(12);
    fighter.outfit.hat = HatStyle::None;
    fighter.outfit.top = TopStyle::Shirt;
    let decals = CharacterDecals(vec![
        Decal::splat(Splat::Mud, DecalAt::Spot(BodySpot::ShinL), 0.22, 1),
        Decal::splat(Splat::Mud, DecalAt::Spot(BodySpot::ShinR), 0.2, 2),
        Decal::splat(Splat::Soot, DecalAt::Spot(BodySpot::Belly), 0.25, 3),
        Decal::splat(Splat::Bruise, DecalAt::Spot(BodySpot::CheekR), 0.05, 4),
    ]);
    commands.spawn((Character(fighter), decals, Fighter, at(2.7, 0.0)));
}

/// Bend the fighter's arm, then hit it (and its chest) at world-space points.
fn fight(
    mut frame: Local<u32>,
    mut fighters: Query<(&CharacterParts, &mut CharacterDecals), With<Fighter>>,
    mut transforms: Query<&mut Transform>,
    joints: Query<&GlobalTransform>,
) {
    *frame += 1;
    for (parts, mut decals) in &mut fighters {
        let j = |b: Bone| parts.joints[parts.skeleton.bone(b)];
        if *frame == 20 {
            // Like an animation would: raise the forearm.
            if let Ok(mut t) = transforms.get_mut(j(Bone::ElbowR)) {
                t.rotation *= Quat::from_rotation_z(1.0) * Quat::from_rotation_y(-0.6);
            }
        }
        if *frame == 40 {
            let (Ok(elbow), Ok(hand), Ok(chest)) = (joints.get(j(Bone::ElbowR)), joints.get(j(Bone::HandR)), joints.get(j(Bone::Spine3))) else { continue };
            // A point on the front of the bent forearm and one on the chest.
            let mid = elbow.translation().lerp(hand.translation(), 0.5) + Vec3::Z * 0.045;
            for (i, (point, size)) in [(mid, 0.09), (chest.translation() + Vec3::new(0.06, -0.05, 0.14), 0.13)].into_iter().enumerate() {
                if let Some(at) = parts.decal_at_world(&joints, point, Vec3::Z) {
                    decals.add(Decal::splat(Splat::Blood, at, size, 10 + i as u32));
                }
            }
        }
    }
}

fn screenshot(mut commands: Commands, args: Res<Args>, mut frame: Local<u32>, mut exit: MessageWriter<AppExit>) {
    let Some(path) = &args.shot else { return };
    *frame += 1;
    if *frame == 90 {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path.clone()));
    }
    if *frame == 110 {
        exit.write(AppExit::Success);
    }
}
