//! A game using the library: load a player's character from a code, then dress copies of it
//! in a guard uniform with `CharacterOverrides`. The last guard's uniform is removed after a
//! moment (the character regenerates in the player's own outfit).
//!
//! cargo run --release -p mugon-sdk-characters-bevy --example overrides -- [--code MC…] [--shot out.png]

use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use mugon_sdk_characters_bevy::recipe::{u8n, BottomStyle, FootStyle, HatStyle, SleeveStyle, TopStyle};
use mugon_sdk_characters_bevy::{Character, CharacterOverrides, CharacterPlugin, ColorSlot, Recipe};

#[derive(Resource)]
struct Args {
    code: String,
    shot: Option<String>,
}

#[derive(Component)]
struct Deserter;

fn main() {
    let mut args = Args { code: Recipe::random(31).to_code(), shot: None };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--code" => args.code = it.next().unwrap_or_default(),
            "--shot" => args.shot = it.next(),
            _ => {}
        }
    }
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(CharacterPlugin)
        .insert_resource(ClearColor(Color::srgb(0.55, 0.6, 0.66)))
        .insert_resource(args)
        .add_systems(Startup, setup)
        .add_systems(Update, (desert, screenshot))
        .run();
}

/// The game's guard uniform: forces the outfit and its colours, keeps body, face and hair.
fn uniform() -> CharacterOverrides {
    let mut o = CharacterOverrides::default();
    o.outfit.top = Some(TopStyle::Tunic);
    o.outfit.sleeves = Some(SleeveStyle::Long);
    o.outfit.vest = Some(true);
    o.outfit.belt = Some(true);
    o.outfit.bottom = Some(BottomStyle::Trousers);
    o.outfit.feet = Some(FootStyle::HighBoots);
    o.outfit.bracers = Some(true);
    o.outfit.hat = Some(HatStyle::None);
    o.body.muscle = Some(u8n(0.8));
    o.with_color(ColorSlot::Secondary, [150, 40, 40]).with_color(ColorSlot::Tertiary, [200, 170, 70]).with_color(ColorSlot::Primary, [60, 50, 45])
}

fn setup(mut commands: Commands, args: Res<Args>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    commands.spawn((Camera3d::default(), Transform::from_xyz(0.0, 1.3, 5.2).looking_at(Vec3::new(0.0, 0.95, 0.0), Vec3::Y)));
    commands.spawn((DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() }, Transform::from_xyz(2.0, 4.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y)));
    commands.insert_resource(GlobalAmbientLight { brightness: 900.0, ..default() });
    commands.spawn((Mesh3d(meshes.add(Plane3d::default().mesh().size(20.0, 20.0))), MeshMaterial3d(mats.add(Color::srgb(0.42, 0.46, 0.4)))));

    let player = match Character::from_code(&args.code) {
        Ok(c) => c,
        Err(e) => {
            error!("bad character code: {e}");
            Character::default()
        }
    };
    let at = |x: f32| Transform::from_xyz(x, 0.0, 0.0).with_rotation(Quat::from_rotation_y(0.25));
    commands.spawn((player.clone(), at(-1.8)));
    for (i, x) in [-0.6f32, 0.6, 1.8].into_iter().enumerate() {
        let mut guard = commands.spawn((player.clone(), uniform(), at(x)));
        if i == 2 {
            guard.insert(Deserter);
        }
    }
}

fn desert(mut commands: Commands, mut frame: Local<u32>, q: Query<Entity, With<Deserter>>) {
    *frame += 1;
    if *frame == 60 {
        for e in &q {
            commands.entity(e).remove::<CharacterOverrides>();
        }
    }
}

fn screenshot(mut commands: Commands, args: Res<Args>, mut frame: Local<u32>, mut exit: MessageWriter<AppExit>) {
    let Some(path) = &args.shot else { return };
    *frame += 1;
    if *frame == 120 {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path.clone()));
    }
    if *frame == 140 {
        exit.write(AppExit::Success);
    }
}
