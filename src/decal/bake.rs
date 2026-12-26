//! Resolves a character's colours on the CPU, recipe markings (tattoos, face paint, makeup)
//! included, for consumers that cannot run the decal shader: the platform bakes glTF files and
//! mugshots with it.
//!
//! Decals are painted per fragment by the shader. Here the triangles a decal touches are
//! subdivided and every piece gets one colour, so the markings survive as vertex colours (at the
//! resolution of the pieces, a few centimetres). Runtime decals (blood, mud, …) are not part of
//! a recipe and are never baked. Glow and wetness have no vertex-colour equivalent and are left out.

use std::sync::OnceLock;

use bevy::color::Color;
use bevy::math::Vec3;

use super::masks;
use super::{gpu_decal, joint_parts, markings_decals, GpuDecal, MAX_DECALS};
use crate::generate::{proportions, Generated};
use crate::palette::{ColorSlot, Palette};
use crate::recipe::Recipe;

/// Pieces per triangle edge for a triangle a decal touches.
const SUBDIVISIONS: usize = 10;

/// Flat-shaded triangle soup with a linear colour per vertex and the skinning of [`crate::mesh::MeshData`].
#[derive(Debug, Default, Clone)]
pub struct BakedMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Linear RGB.
    pub colors: Vec<[f32; 3]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

fn atlas() -> &'static [u8] {
    static ATLAS: OnceLock<Vec<u8>> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let mut pixels = vec![0u8; masks::ATLAS * masks::ATLAS];
        for (index, shape) in masks::builtin().iter().enumerate() {
            let cell = masks::rasterize(shape.as_ref());
            let (cell_x, cell_y) = (index % masks::GRID * masks::CELL, index / masks::GRID * masks::CELL);
            for row in 0..masks::CELL {
                let start = (cell_y + row) * masks::ATLAS + cell_x;
                pixels[start..start + masks::CELL].copy_from_slice(&cell[row * masks::CELL..(row + 1) * masks::CELL]);
            }
        }
        pixels
    })
}

/// Bilinear sample of the mask atlas at `uv` (0..1), like the shader's linear sampler.
fn sample_mask(uv: [f32; 2]) -> f32 {
    let size = masks::ATLAS as f32;
    let (x, y) = (uv[0] * size - 0.5, uv[1] * size - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let pixel = |px: f32, py: f32| {
        let (px, py) = (px.clamp(0.0, size - 1.0) as usize, py.clamp(0.0, size - 1.0) as usize);
        atlas()[py * masks::ATLAS + px] as f32 / 255.0
    };
    let top = pixel(x0, y0) * (1.0 - fx) + pixel(x0 + 1.0, y0) * fx;
    let bottom = pixel(x0, y0 + 1.0) * (1.0 - fx) + pixel(x0 + 1.0, y0 + 1.0) * fx;
    top * (1.0 - fy) + bottom * fy
}

fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What the character shader does for one surface point: the decals painted over `base`.
fn shade(decals: &[GpuDecal], rest: Vec3, normal: Vec3, slot: ColorSlot, part: u8, base: [f32; 3]) -> [f32; 3] {
    let mut color = base;
    let (slot_bit, part_bit) = (1u32 << slot as u32, 1u32 << part as u32);
    for decal in decals {
        if decal.masks.x & slot_bit == 0 || decal.masks.y & part_bit == 0 {
            continue;
        }
        let q = decal.to_decal.transform_point3(rest);
        let decal_normal = decal.to_decal.transform_vector3(normal);
        let (mut p, facing);
        if decal.shape.z > 0.5 {
            let radius = (q.x * q.x + q.z * q.z).sqrt();
            if radius > decal.shape.x || radius < 1e-5 {
                continue;
            }
            facing = (decal_normal.x * q.x + decal_normal.z * q.z) / radius;
            let angle = q.x.atan2(q.z);
            if decal.turn.w > 0.0 {
                let around = (angle / core::f32::consts::TAU * decal.turn.w + 0.5).rem_euclid(1.0);
                p = [around, (q.y - decal.size.w) / decal.size.y + 0.5];
            } else {
                p = [angle * radius, q.y];
            }
        } else {
            if q.z.abs() > decal.shape.x {
                continue;
            }
            facing = decal_normal.z;
            p = [q.x, q.y];
        }
        if decal.turn.w <= 0.0 || decal.shape.z <= 0.5 {
            let (shift_x, shift_y) = (p[0] - decal.size.z, p[1] - decal.size.w);
            p = [
                (decal.turn.x * shift_x + decal.turn.y * shift_y) / decal.size.x + 0.5,
                (-decal.turn.y * shift_x + decal.turn.x * shift_y) / decal.size.y + 0.5,
            ];
        }
        if facing < 0.02 || p[0] < 0.0 || p[1] < 0.0 || p[0] > 1.0 || p[1] > 1.0 {
            continue;
        }
        if decal.turn.z > 0.5 {
            p[0] = 1.0 - p[0];
        }
        let half_texel = 0.5 / masks::CELL as f32;
        let cell_uv = [
            decal.look.x + (p[0].clamp(half_texel, 1.0 - half_texel)) / masks::GRID as f32,
            decal.look.y + ((1.0 - p[1]).clamp(half_texel, 1.0 - half_texel)) / masks::GRID as f32,
        ];
        let mask = sample_mask(cell_uv);
        let softness = decal.shape.y.max(0.025);
        let alpha = smoothstep(0.5 - softness, 0.5 + softness, mask) * decal.color.w * smoothstep(0.02, 0.25, facing);
        if alpha <= 0.0 {
            continue;
        }
        let ink = [decal.color.x, decal.color.y, decal.color.z];
        for channel in 0..3 {
            color[channel] = if decal.shape.w > 0.5 {
                color[channel] * (1.0 + (ink[channel] - 1.0) * alpha)
            } else {
                color[channel] + (ink[channel] - color[channel]) * alpha
            };
        }
    }
    color
}

fn slot_color(palette: &Palette, slot: ColorSlot) -> [f32; 3] {
    let [red, green, blue] = palette.get(slot);
    let linear = Color::srgb_u8(red, green, blue).to_linear();
    [linear.red, linear.green, linear.blue]
}

/// Blend the (up to 4) joint influences of three corners with barycentric weights.
fn blend_skin(corners: [([u16; 4], [f32; 4]); 3], bary: [f32; 3]) -> ([u16; 4], [f32; 4]) {
    let mut influences: Vec<(u16, f32)> = Vec::with_capacity(12);
    for (corner, (joints, weights)) in corners.iter().enumerate() {
        for k in 0..4 {
            let weight = weights[k] * bary[corner];
            if weight <= 0.0 {
                continue;
            }
            match influences.iter_mut().find(|(joint, _)| *joint == joints[k]) {
                Some(entry) => entry.1 += weight,
                None => influences.push((joints[k], weight)),
            }
        }
    }
    influences.sort_by(|a, b| b.1.total_cmp(&a.1));
    influences.truncate(4);
    let total: f32 = influences.iter().map(|(_, weight)| weight).sum::<f32>().max(1e-6);
    let (mut joints, mut weights) = ([0u16; 4], [0.0f32; 4]);
    for (k, (joint, weight)) in influences.iter().enumerate() {
        joints[k] = *joint;
        weights[k] = weight / total;
    }
    (joints, weights)
}

/// Resolve the colours of `generated`'s mesh for `recipe`, subdividing where markings are painted.
pub fn bake_colors(generated: &Generated, recipe: &Recipe) -> BakedMesh {
    let mesh = &generated.mesh;
    let scale = proportions(recipe).scale;
    let decals: Vec<GpuDecal> = markings_decals(&recipe.markings, &generated.skeleton, &generated.face, scale)
        .iter()
        .take(MAX_DECALS)
        .map(|decal| gpu_decal(decal, &generated.skeleton, &generated.face, scale))
        .collect();
    let part_of = joint_parts(&generated.skeleton);
    let mut palette = recipe.palette.clone();
    palette.upgrade_lips();

    let mut out = BakedMesh::default();
    for triangle in 0..mesh.positions.len() / 3 {
        let corners = [triangle * 3, triangle * 3 + 1, triangle * 3 + 2];
        let slot = mesh.slots[corners[0]];
        let base = slot_color(&palette, slot);
        let normal = Vec3::from_array(mesh.normals[corners[0]]);
        let points = corners.map(|corner| Vec3::from_array(mesh.positions[corner]));
        let skin = corners.map(|corner| (mesh.joints[corner], mesh.weights[corner]));

        let part = dominant_part(&part_of, &skin);
        let sample = |bary: [f32; 3]| {
            let rest = points[0] * bary[0] + points[1] * bary[1] + points[2] * bary[2];
            shade(&decals, rest, normal, slot, part, base)
        };

        let touched = !decals.is_empty()
            && cells(SUBDIVISIONS).any(|cell| sample(cell.center()) != base);
        if !touched {
            for (index, corner) in corners.iter().enumerate() {
                out.positions.push(mesh.positions[*corner]);
                out.normals.push(mesh.normals[*corner]);
                out.colors.push(base);
                out.joints.push(skin[index].0);
                out.weights.push(skin[index].1);
            }
            continue;
        }
        for cell in cells(SUBDIVISIONS) {
            let color = sample(cell.center());
            for bary in cell.corners() {
                let point = points[0] * bary[0] + points[1] * bary[1] + points[2] * bary[2];
                let (joints, weights) = blend_skin(skin, bary);
                out.positions.push(point.to_array());
                out.normals.push(mesh.normals[corners[0]]);
                out.colors.push(color);
                out.joints.push(joints);
                out.weights.push(weights);
            }
        }
    }
    out
}

/// The body part of the joint that moves a triangle most, as the shader tags it.
fn dominant_part(part_of: &[u8], skin: &[([u16; 4], [f32; 4]); 3]) -> u8 {
    let mut totals: Vec<(u16, f32)> = Vec::new();
    for (joints, weights) in skin {
        for k in 0..4 {
            match totals.iter_mut().find(|(joint, _)| *joint == joints[k]) {
                Some(entry) => entry.1 += weights[k],
                None => totals.push((joints[k], weights[k])),
            }
        }
    }
    let main = totals.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(joint, _)| *joint).unwrap_or(0);
    part_of.get(main as usize).copied().unwrap_or(2)
}

/// One piece of a subdivided triangle, in barycentric coordinates.
struct Cell([[f32; 3]; 3]);

impl Cell {
    fn corners(&self) -> [[f32; 3]; 3] {
        self.0
    }

    fn center(&self) -> [f32; 3] {
        let [a, b, c] = self.0;
        [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]
    }
}

/// The `n * n` triangles a triangle splits into, with the winding of the original.
fn cells(n: usize) -> impl Iterator<Item = Cell> {
    let step = 1.0 / n as f32;
    let point = move |i: usize, j: usize| {
        let (u, v) = (i as f32 * step, j as f32 * step);
        [1.0 - u - v, u, v]
    };
    (0..n).flat_map(move |i| {
        (0..n - i).flat_map(move |j| {
            let upward = Cell([point(i, j), point(i + 1, j), point(i, j + 1)]);
            let downward = (i + j + 1 < n).then(|| Cell([point(i + 1, j), point(i + 1, j + 1), point(i, j + 1)]));
            std::iter::once(upward).chain(downward)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::generate;
    use crate::recipe::{BodySpot, Tattoo, TattooDesign};

    fn with_tattoo(seed: u64, spot: BodySpot) -> Recipe {
        let mut recipe = Recipe::random(seed);
        recipe.markings.makeup = Default::default();
        recipe.markings.tattoos = vec![Tattoo { design: TattooDesign::ALL[0], spot, ..Tattoo::default() }];
        recipe
    }

    #[test]
    fn cells_tile_a_triangle() {
        assert_eq!(cells(SUBDIVISIONS).count(), SUBDIVISIONS * SUBDIVISIONS);
        let area: f32 = cells(SUBDIVISIONS)
            .map(|cell| {
                let [a, b, c] = cell.0;
                ((b[1] - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (b[2] - a[2])).abs() / 2.0
            })
            .sum();
        assert!((area - 0.5).abs() < 1e-4, "cells cover the triangle: {area}");
    }

    #[test]
    fn no_markings_keeps_the_mesh() {
        let mut recipe = Recipe::random(5);
        recipe.markings.tattoos.clear();
        recipe.markings.makeup = Default::default();
        let generated = generate(&recipe);
        let baked = bake_colors(&generated, &recipe);
        assert_eq!(baked.positions.len(), generated.mesh.positions.len());
    }

    /// Clothes can cover a spot, so look for one that shows ink among a few characters.
    #[test]
    fn a_visible_tattoo_adds_painted_pieces() {
        let mut found = false;
        for seed in 1..6 {
            for &spot in BodySpot::ALL {
                let recipe = with_tattoo(seed, spot);
                let generated = generate(&recipe);
                let baked = bake_colors(&generated, &recipe);
                assert_eq!(baked.positions.len(), baked.colors.len());
                assert_eq!(baked.positions.len(), baked.normals.len());
                assert_eq!(baked.positions.len() % 3, 0);
                found |= baked.positions.len() > generated.mesh.positions.len();
            }
        }
        assert!(found, "some tattoo shows on some character");
    }
}
