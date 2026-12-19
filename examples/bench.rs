//! Generation speed: cargo run --release -p mugon-sdk-characters-bevy --example bench

use mugon_sdk_characters_bevy::generate::generate;
use mugon_sdk_characters_bevy::Recipe;

fn main() {
    let recipes: Vec<Recipe> = (0..500).map(Recipe::random).collect();
    let start = std::time::Instant::now();
    let mut tris = 0;
    for r in &recipes {
        tris += generate(r).mesh.triangle_count();
    }
    let dt = start.elapsed();
    println!(
        "{} characters in {:.1} ms: {:.3} ms each, avg {} triangles",
        recipes.len(),
        dt.as_secs_f64() * 1e3,
        dt.as_secs_f64() * 1e3 / recipes.len() as f64,
        tris / recipes.len()
    );
}
