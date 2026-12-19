// Character material: the standard PBR fragment, with decals painted onto the base colour first.
//
// The mesh carries each vertex's bind-pose position (uv.xy, uv_b.x) and a tag (uv_b.y: colour
// slot + 16 * body part), so decals are projected in the bind pose and stick to the surface
// through any animation.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

const MAX_DECALS: u32 = 32u;
const GRID: f32 = 8.0;
const CELL_PX: f32 = 128.0;
const TAU: f32 = 6.28318530718;

struct Decal {
    to_decal: mat4x4<f32>,
    size: vec4<f32>,   // size.xy, shift.xy
    turn: vec4<f32>,   // cos, sin, flip, repeat
    shape: vec4<f32>,  // depth, softness, wrap, blend
    color: vec4<f32>,  // linear rgb, opacity
    look: vec4<f32>,   // cell uv origin, glow, wet
    masks: vec4<u32>,  // surfaces, body parts
}

struct Decals {
    count: vec4<u32>,
    decals: array<Decal, 32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> decals: Decals;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var mask_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var mask_sampler: sampler;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

@if(VERTEX_UVS_B) {
    let rest = vec3<f32>(in.uv.x, in.uv.y, in.uv_b.x);
    let tag = u32(in.uv_b.y + 0.5);
    let slot_bit = 1u << (tag & 15u);
    let part_bit = 1u << (tag >> 4u);
    // Flat shading: the triangle's bind-pose normal from screen-space derivatives, turned to
    // agree with the (skinned) world normal.
    let c = cross(dpdx(rest), dpdy(rest));
    var n = c * inverseSqrt(max(dot(c, c), 1e-30));
    if dot(cross(dpdx(in.world_position.xyz), dpdy(in.world_position.xyz)), in.world_normal) < 0.0 {
        n = -n;
    }

    var base = pbr_input.material.base_color.rgb;
    var glow = vec3<f32>(0.0);
    var rough = pbr_input.material.perceptual_roughness;
    let count = min(decals.count.x, MAX_DECALS);
    for (var i = 0u; i < count; i += 1u) {
        let d = decals.decals[i];
        if (d.masks.x & slot_bit) == 0u || (d.masks.y & part_bit) == 0u {
            continue;
        }
        let q = (d.to_decal * vec4<f32>(rest, 1.0)).xyz;
        let nd = (d.to_decal * vec4<f32>(n, 0.0)).xyz;
        var p: vec2<f32>;
        var facing: f32;
        var band = false;
        if d.shape.z > 0.5 {
            // Wrapped around the decal's y axis: x is the distance around it.
            let r = length(q.xz);
            if r > d.shape.x || r < 1e-5 {
                continue;
            }
            facing = dot(nd.xz, q.xz) / r;
            let a = atan2(q.x, q.z);
            if d.turn.w > 0.0 {
                band = true;
                p = vec2<f32>(fract(a / TAU * d.turn.w + 0.5), (q.y - d.size.w) / d.size.y + 0.5);
            } else {
                p = vec2<f32>(a * r, q.y);
            }
        } else {
            if abs(q.z) > d.shape.x {
                continue;
            }
            facing = nd.z;
            p = q.xy;
        }
        if !band {
            let s = p - d.size.zw;
            p = vec2<f32>(d.turn.x * s.x + d.turn.y * s.y, -d.turn.y * s.x + d.turn.x * s.y) / d.size.xy + 0.5;
        }
        if facing < 0.02 || p.x < 0.0 || p.y < 0.0 || p.x > 1.0 || p.y > 1.0 {
            continue;
        }
        if d.turn.z > 0.5 {
            p.x = 1.0 - p.x;
        }
        // Inside the cell (half a texel in, so neighbours never bleed in); rows go top-down.
        let h = 0.5 / CELL_PX;
        let cuv = d.look.xy + clamp(vec2<f32>(p.x, 1.0 - p.y), vec2<f32>(h), vec2<f32>(1.0 - h)) / GRID;
        let m = textureSampleLevel(mask_texture, mask_sampler, cuv, 0.0).r;
        let soft = max(d.shape.y, 0.025);
        let a = smoothstep(0.5 - soft, 0.5 + soft, m) * d.color.a * smoothstep(0.02, 0.25, facing);
        if a <= 0.0 {
            continue;
        }
        if d.shape.w > 0.5 {
            base = base * mix(vec3<f32>(1.0), d.color.rgb, a);
        } else {
            base = mix(base, d.color.rgb, a);
        }
        glow += d.color.rgb * d.look.z * a;
        rough = mix(rough, 0.2, d.look.w * a);
    }
    pbr_input.material.base_color = vec4<f32>(base, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = rough;
    pbr_input.material.emissive = vec4<f32>(pbr_input.material.emissive.rgb + glow * 2.0, pbr_input.material.emissive.a);
}

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
