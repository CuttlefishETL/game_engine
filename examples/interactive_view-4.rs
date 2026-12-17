//! Interactive windowed example (variant 4): texture support applied procedurally.
//! Run: cargo run --release --example interactive_view-4
//!
//! = variant 3 (1M flat tiles + 100×100 mixed 5-rig field, per-kind rig colours, split sync at 45 Hz,
//!   numpad camera speed, selection 1..5, arrows/R-F/T turn selected kind, click decode) PLUS the
//!   texture channel: each tile kind AND each actor kind gets a PROCEDURAL 8×8 RGBA checkerboard
//!   registered via `engine.register_texture` and bound per (mesh,material) group by the material's
//!   `texture_handle` (None → white 1x1 fallback: non-textured scenes render pixel-identical to the
//!   flat path). Tile quads use per-corner UV (checker visible on the field); box parts use uv=0
//!   (single-texel fallback — correct). No image crate, no PNG — raw bytes.

use std::sync::Arc;

use game_engine::{
    Handle, MaterialRef, RawMaterial, RawMesh, RenderEngine, RenderInstance, RenderScene, TacticalRenderEngine, Vertex,
};
use glam::{Mat4, Vec3};
use thunderdome::Arena;
use winit::{
    event::{ElementState, Event, MouseButton, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::WindowBuilder,
};

const GROUND_N: usize = 1000;
const TILE_KINDS: usize = 10;
const ACTORS_N: usize = 100;
const SPACING: f32 = 10.0;
const K_MAX: usize = 12;
const ACTOR_ID_BASE: u32 = 10_000_000;
const KIND_COUNT: usize = 5;
const TEXTURE_SIZE: usize = 8;
const SYNC_HZ: f32 = 45.0;

#[derive(Clone, Copy)]
struct PartGeo { pivot: Vec3, offset: Vec3, hx: f32, hy: f32, hz: f32, name: &'static str, color: [f32; 4] }
#[derive(Clone, Copy)]
struct AnimParam { axis: u8, amp: f32, speed: f32, per_part: f32 }

fn rgba(hi: u8, lo: u8) -> [u8; 4] { [hi, lo, (hi as u16 * 7 / 10) as u8, 255] }

/// Procedural 8×8 RGBA checkerboard (kind picks hue pair). Rows-major raw bytes, zero crates.
fn checkerboard(kind: usize) -> Vec<u8> {
    let (h0, h1) = match kind % KIND_COUNT {
        0 => (240u8, 215u8), 1 => (60u8, 190u8), 2 => (150u8, 110u8), 3 => (128u8, 200u8), _ => (230u8, 170u8),
    };
    let mut bytes = Vec::with_capacity(TEXTURE_SIZE * TEXTURE_SIZE * 4);
    for z in 0..TEXTURE_SIZE { for x in 0..TEXTURE_SIZE { let p = if (x + z) % 2 == 0 { rgba(h0, h0) } else { rgba(h1, h1) }; bytes.extend_from_slice(&p); } }
    bytes
}

fn white_meta_no_tex() -> RawMaterial {
    RawMaterial { name: "white-no-tex".into(), base_color_factor: [1.0, 1.0, 1.0, 1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true, texture_handle: None }
}

fn quad_xz(size: f32) -> RawMesh {
    let s = size * 0.5;
    let c = |p: [f32; 3], uv: [f32; 2]| Vertex { position: p, normal: [0.0, 1.0, 0.0], tex_coord: uv, joints: [0; 4], weights: [0.0; 4] };
    let corners: [([f32; 3], [f32; 2]); 4] = [([-s, 0.0, -s], [0.0, 0.0]), ([s, 0.0, -s], [1.0, 0.0]), ([s, 0.0, s], [1.0, 1.0]), ([-s, 0.0, s], [0.0, 1.0])];
    RawMesh { vertices: corners.iter().map(|(p, uv)| c(*p, *uv)).collect(), indices: vec![0, 1, 2, 0, 2, 3], material_ids: vec![] }
}

fn box_mesh(hx: f32, hy: f32, hz: f32) -> RawMesh {
    let v = |p: [f32; 3], n: [f32; 3], ci: usize| Vertex { position: p, normal: n, tex_coord: [(ci % 2) as f32, (ci / 2) as f32], joints: [0; 4], weights: [0.0; 4] };
    let f = [
        ([0.0, 0.0, 1.0], [[-hx,-hy, hz],[ hx,-hy, hz],[ hx, hy, hz],[-hx, hy, hz]]),
        ([0.0, 0.0,-1.0], [[ hx,-hy,-hz],[-hx,-hy,-hz],[-hx, hy,-hz],[ hx, hy,-hz]]),
        ([1.0, 0.0, 0.0],  [[ hx,-hy, hz],[ hx,-hy,-hz],[ hx, hy,-hz],[ hx, hy, hz]]),
        ([-1.0, 0.0, 0.0], [[-hx,-hy,-hz],[-hx,-hy, hz],[-hx, hy, hz],[-hx, hy,-hz]]),
        ([0.0, 1.0, 0.0],  [[-hx, hy, hz],[ hx, hy, hz],[ hx, hy,-hz],[-hx, hy,-hz]]),
        ([0.0,-1.0, 0.0],  [[-hx,-hy,-hz],[ hx,-hy,-hz],[ hx,-hy, hz],[-hx,-hy, hz]]),
    ];
    let mut vertices = Vec::with_capacity(24);
    let mut indices: Vec<u32> = Vec::with_capacity(36);
    for (n, corners) in f { let base = vertices.len() as u32; for (ci, c) in corners.iter().enumerate() { vertices.push(v(*c, n, ci)); } indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]); }
    RawMesh { vertices, indices, material_ids: vec![] }
}

fn rig_parts(kind: usize) -> Vec<PartGeo> {
    match kind {
        0 => vec![
            PartGeo { pivot: Vec3::new( 0.00, 0.00, 0.0), offset: Vec3::new( 0.0,  0.00, 0.0), hx: 0.46, hy: 0.62, hz: 0.30, name: "torso",  color: [0.90, 0.86, 0.82, 1.0] },
            PartGeo { pivot: Vec3::new( 0.00, 0.72, 0.0), offset: Vec3::new( 0.0,  0.28, 0.0), hx: 0.26, hy: 0.26, hz: 0.26, name: "head",   color: [0.92, 0.66, 0.58, 1.0] },
            PartGeo { pivot: Vec3::new(-0.62, 0.66, 0.0), offset: Vec3::new( 0.0, -0.42, 0.0), hx: 0.14, hy: 0.44, hz: 0.14, name: "arm_l",  color: [0.93, 0.68, 0.60, 1.0] },
            PartGeo { pivot: Vec3::new( 0.62, 0.66, 0.0), offset: Vec3::new( 0.0, -0.42, 0.0), hx: 0.14, hy: 0.44, hz: 0.14, name: "arm_r",  color: [0.93, 0.68, 0.60, 1.0] },
            PartGeo { pivot: Vec3::new(-0.26,-0.74, 0.0), offset: Vec3::new( 0.0, -0.52, 0.0), hx: 0.16, hy: 0.52, hz: 0.16, name: "leg_l",  color: [0.15, 0.15, 0.17, 1.0] },
            PartGeo { pivot: Vec3::new( 0.26,-0.74, 0.0), offset: Vec3::new( 0.0, -0.52, 0.0), hx: 0.16, hy: 0.52, hz: 0.16, name: "leg_r",  color: [0.15, 0.15, 0.17, 1.0] },
        ],
        1 => { let mut v = vec![PartGeo { pivot: Vec3::new(0.0, 0.25, 0.55), offset: Vec3::new(0.0, 0.05, 0.0), hx: 0.16, hy: 0.16, hz: 0.28, name: "head", color: [0.45, 0.72, 0.40, 1.0] }]; for s in 0..8 { let z = 0.55 - (s as f32 + 1.0) * 0.62; v.push(PartGeo { pivot: Vec3::new(0.0, 0.10, z), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.12, hy: 0.12, hz: 0.55, name: "spine", color: [0.34, 0.63, 0.37, 1.0] }); } v }
        2 => { let mut v = vec![
            PartGeo { pivot: Vec3::new(0.0, 0.04, 0.0), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.55, hy: 0.10, hz: 0.85, name: "body",  color: [0.34, 0.30, 0.26, 1.0] },
            PartGeo { pivot: Vec3::new(0.0, 0.10, 0.45), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.20, hy: 0.18, hz: 0.26, name: "head",  color: [0.42, 0.38, 0.33, 1.0] },
        ]; for leg in 0..6 { let side = if leg % 2 == 0 { -1.0 } else { 1.0 }; let row = leg / 2; let z = 0.25 - (row as f32) * 0.28; v.push(PartGeo { pivot: Vec3::new(side * 0.52, 0.06, z), offset: Vec3::new(0.0, -0.28, 0.0), hx: 0.07, hy: 0.30, hz: 0.08, name: "leg", color: [0.24, 0.22, 0.20, 1.0] }); } v }
        3 => vec![
            PartGeo { pivot: Vec3::new(0.0, 0.00, 0.0), offset: Vec3::new(0.0, 0.00, 0.0), hx: 0.50, hy: 0.30, hz: 0.95, name: "body", color: [0.42, 0.34, 0.62, 1.0] },
            PartGeo { pivot: Vec3::new(0.0, 0.32, 0.45), offset: Vec3::new(0.0, 0.06, 0.0), hx: 0.26, hy: 0.24, hz: 0.30, name: "head", color: [0.50, 0.42, 0.70, 1.0] },
            PartGeo { pivot: Vec3::new(-0.55, 0.24, 0.30), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.10, hy: 0.10, hz: 0.55, name: "claw_l", color: [0.60, 0.55, 0.34, 1.0] },
            PartGeo { pivot: Vec3::new( 0.55, 0.24, 0.30), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.10, hy: 0.10, hz: 0.55, name: "claw_r", color: [0.60, 0.55, 0.34, 1.0] },
            PartGeo { pivot: Vec3::new(-0.28, -0.28, -0.40), offset: Vec3::new(0.0, -0.30, 0.0), hx: 0.12, hy: 0.32, hz: 0.12, name: "leg_l", color: [0.34, 0.28, 0.48, 1.0] },
            PartGeo { pivot: Vec3::new( 0.28, -0.28, -0.40), offset: Vec3::new(0.0, -0.30, 0.0), hx: 0.12, hy: 0.32, hz: 0.12, name: "leg_r", color: [0.34, 0.28, 0.48, 1.0] },
            PartGeo { pivot: Vec3::new(0.0, 0.16, -0.62), offset: Vec3::new(0.0, 0.0, -0.32), hx: 0.08, hy: 0.08, hz: 0.40, name: "tail", color: [0.50, 0.42, 0.70, 1.0] },
        ],
        _ => vec![
            PartGeo { pivot: Vec3::new(0.0, 0.00, 0.0), offset: Vec3::new(0.0, 0.00, 0.0), hx: 0.34, hy: 0.30, hz: 1.15, name: "body", color: [0.16, 0.17, 0.19, 1.0] },
            PartGeo { pivot: Vec3::new(0.0, 0.30, 0.70), offset: Vec3::new(0.0, 0.10, 0.22), hx: 0.16, hy: 0.16, hz: 0.60, name: "head", color: [0.22, 0.22, 0.26, 1.0] },
            PartGeo { pivot: Vec3::new(-0.42, 0.26, 0.25), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.08, hy: 0.08, hz: 0.70, name: "arm_l", color: [0.18, 0.19, 0.22, 1.0] },
            PartGeo { pivot: Vec3::new( 0.42, 0.26, 0.25), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.08, hy: 0.08, hz: 0.70, name: "arm_r", color: [0.18, 0.19, 0.22, 1.0] },
            PartGeo { pivot: Vec3::new(-0.20, 0.46, -0.10), offset: Vec3::new(0.0, 0.22, 0.0), hx: 0.07, hy: 0.30, hz: 0.07, name: "dorsal_l", color: [0.30, 0.28, 0.34, 1.0] },
            PartGeo { pivot: Vec3::new( 0.20, 0.46, -0.10), offset: Vec3::new(0.0, 0.22, 0.0), hx: 0.07, hy: 0.30, hz: 0.07, name: "dorsal_r", color: [0.30, 0.28, 0.34, 1.0] },
        ],
    }
}

fn anim_param(kind: usize, part_idx: usize, _parts_len: usize) -> AnimParam {
    match kind {
        0 => match part_idx { 1 => AnimParam { axis: 0, amp: 0.35, speed: 1.7, per_part: 0.0 }, 2 => AnimParam { axis: 1, amp: 0.60, speed: 1.7, per_part: 0.0 }, 3 => AnimParam { axis: 1, amp: 0.60, speed: 1.7, per_part: 0.0 }, _ => AnimParam { axis: 1, amp: 0.35, speed: 1.7, per_part: 0.0 } },
        1 => { let is_head = part_idx == 0; AnimParam { axis: 1, amp: if is_head { 0.10 } else { 0.55 }, speed: 1.9, per_part: if is_head { 0.0 } else { 0.5 } } }
        2 => match part_idx { 0 => AnimParam { axis: 2, amp: 0.08, speed: 2.6, per_part: 0.0 }, 1 => AnimParam { axis: 1, amp: 0.06, speed: 1.0, per_part: 0.0 }, _ => AnimParam { axis: 1, amp: 0.16, speed: 2.6, per_part: 0.0 } },
        3 => match part_idx { 0 => AnimParam { axis: 0, amp: 0.10, speed: 0.9, per_part: 0.0 }, 1 => AnimParam { axis: 2, amp: 0.08, speed: 0.7, per_part: 0.0 }, 2 | 3 => AnimParam { axis: 2, amp: 0.42, speed: 1.4, per_part: 0.0 }, 6 => AnimParam { axis: 1, amp: 0.30, speed: 1.1, per_part: 0.0 }, _ => AnimParam { axis: 1, amp: 0.22, speed: 1.3, per_part: 0.0 } },
        _ => match part_idx { 0 => AnimParam { axis: 1, amp: 0.06, speed: 0.7, per_part: 0.0 }, 1 => AnimParam { axis: 1, amp: 0.22, speed: 0.8, per_part: 0.0 }, 2 | 3 => AnimParam { axis: 1, amp: 0.30, speed: 0.8, per_part: 0.0 }, _ => AnimParam { axis: 0, amp: 0.28, speed: 0.9, per_part: 0.0 } },
    }
}

const KIND_NAMES: [&str; KIND_COUNT] = ["human", "snake", "roach", "zerg", "chuzhoy"];

fn white_meta_tile(kind: usize) -> RawMaterial { RawMaterial { name: format!("tile-mat-{kind}"), base_color_factor: [1.0, 1.0, 1.0, 1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true, texture_handle: None } }

fn node_phase(node_x: usize, node_z: usize) -> f32 { (node_x as f32) * 0.37 + (node_z as f32) * 0.61 }
fn kind_from_node(node_x: usize, node_z: usize) -> usize { (node_x + node_z) % KIND_COUNT }

fn part_local(kind: usize, part_idx: usize, geo: PartGeo, time: f32, phase: f32, orient: [f32; 3]) -> Mat4 {
    let parts_len = rig_parts(kind).len();
    let a = anim_param(kind, part_idx, parts_len);
    let swing = if a.per_part > 0.0 { (time * a.speed + phase + (part_idx as f32) * a.per_part).sin() } else { (time * a.speed + phase).sin() };
    let sign = match kind { 0 if part_idx == 3 || part_idx >= 4 => -1.0, 2 if part_idx >= 2 && part_idx % 2 == 1 => -1.0, 3 if part_idx == 3 => -1.0, _ => 1.0 };
    let rot = match a.axis { 0 => Mat4::from_rotation_y(sign * a.amp * swing), 1 => Mat4::from_rotation_z(sign * a.amp * swing), _ => Mat4::from_rotation_x(sign * a.amp * swing) };
    Mat4::from_translation(geo.pivot) * rot * Mat4::from_translation(geo.offset) * Mat4::from_scale(Vec3::new(geo.hx, geo.hy, geo.hz))
}

fn actor_transform(node_x: usize, node_z: usize, time: f32, phase: f32, kind: usize, orient: [f32; 3]) -> Mat4 {
    let px = (node_x as f32) * SPACING - ((ACTORS_N - 1) as f32) * SPACING * 0.5;
    let pz = (node_z as f32) * SPACING - ((ACTORS_N - 1) as f32) * SPACING * 0.5;
    Mat4::from_translation(Vec3::new(px, 0.0, pz)) * Mat4::from_rotation_y(orient[0]) * Mat4::from_rotation_x(orient[1]) * Mat4::from_rotation_z(orient[2])
}

fn part_color(kind: usize, part_idx: usize, role: usize) -> [f32; 4] {
    match kind {
        0 => match part_idx { 0 => if role == 0 { [0.96, 0.94, 0.90, 1.0] } else { [0.22, 0.50, 0.86, 1.0] }, 1 => [0.92, 0.66, 0.58, 1.0], 2 | 3 => [0.93, 0.68, 0.60, 1.0], _ => [0.15, 0.15, 0.17, 1.0] },
        1 => match part_idx { 0 => [0.45, 0.72, 0.40, 1.0], _ => if part_idx % 2 == 0 { [0.30, 0.60, 0.34, 1.0] } else { [0.38, 0.66, 0.40, 1.0] } },
        2 => match part_idx { 0 => [0.34, 0.30, 0.26, 1.0], 1 => [0.42, 0.38, 0.33, 1.0], _ => [0.24, 0.22, 0.20, 1.0] },
        3 => match part_idx { 0 => [0.42, 0.34, 0.62, 1.0], 1 => [0.50, 0.42, 0.70, 1.0], 2 | 3 => [0.60, 0.55, 0.34, 1.0], 6 => [0.50, 0.42, 0.70, 1.0], _ => [0.34, 0.28, 0.48, 1.0] },
        _ => match part_idx { 0 => [0.16, 0.17, 0.19, 1.0], 1 => [0.22, 0.22, 0.26, 1.0], 2 | 3 => [0.18, 0.19, 0.22, 1.0], _ => [0.30, 0.28, 0.34, 1.0] },
    }
}

fn kind_base_orient(kind: usize) -> [f32; 3] { match kind { 0 => [0.6, 0.05, 0.0], 1 => [1.4, 0.0, 0.02], 2 => [0.2, -0.12, 0.0], 3 => [2.0, 0.05, -0.05], _ => [2.9, 0.0, 0.04] } }

fn orbit_pos(az: f32, el: f32, r: f32) -> Vec3 { Vec3::new(r * el.cos() * az.sin(), r * el.sin(), r * el.cos() * az.cos()) }

fn make_ground_scene(tile_meshes: &[Handle; TILE_KINDS], tile_materials: &[Handle; TILE_KINDS], version: u64, instances: &mut Vec<RenderInstance>) -> RenderScene {
    instances.clear();
    for tz in 0..GROUND_N { for tx in 0..GROUND_N { let kind = (tx + tz) % TILE_KINDS; instances.push(RenderInstance {
        instance_id: (tz * GROUND_N + tx) as u32 + 1, instance_version: 1,
        mesh_handle: tile_meshes[kind], transform: Mat4::from_translation(Vec3::new(tx as f32 - 499.5, 0.0, tz as f32 - 499.5)),
        material: MaterialRef { handle: tile_materials[kind], override_: None }, skinning: None,
        color: [1.0, 1.0, 1.0, 1.0], visible: true }); } }
    RenderScene { version, instances: std::mem::take(instances) }
}

fn make_actors_scene(kind_parts: &[Vec<Handle>], actor_materials: &[Handle; KIND_COUNT], orient: &[[f32; 3]; KIND_COUNT], selected: usize, time: f32, version: u64, instances: &mut Vec<RenderInstance>) -> RenderScene {
    instances.clear();
    for z in 0..ACTORS_N { for x in 0..ACTORS_N { let kind = kind_from_node(x, z); let phase = node_phase(x, z); let role = (x + z) % 2; let tint = if kind == selected { 1.55 } else { 1.0 };
        let base_id = ACTOR_ID_BASE + ((z * ACTORS_N + x) * K_MAX) as u32; let parts = rig_parts(kind);
        for (part_idx, geo) in parts.iter().copied().enumerate() { let orient_k = orient[kind]; let pc = part_color(kind, part_idx, role); instances.push(RenderInstance {
            instance_id: base_id + part_idx as u32 + 1, instance_version: version,
            mesh_handle: kind_parts[kind][part_idx],
            transform: actor_transform(x, z, time, phase, kind, orient_k) * part_local(kind, part_idx, geo, time, phase, orient_k),
            material: MaterialRef { handle: actor_materials[kind], override_: None }, skinning: None,
            color: [pc[0] * tint, pc[1] * tint, pc[2] * tint, 1.0], visible: true }); } } }
    RenderScene { version, instances: std::mem::take(instances) }
}

fn decode_pick(id: u32) -> String {
    if id == 0 { return "background".into(); }
    if id <= 1_000_000 { let k = (id - 1) as usize; format!("ground tile ({}, {}) kind {}", k % GROUND_N, k / GROUND_N, (k % GROUND_N + k / GROUND_N) % TILE_KINDS) }
    else { let k = (id - ACTOR_ID_BASE - 1) as usize; let node = k / K_MAX; let part = k % K_MAX; let x = node % ACTORS_N; let z = node / ACTORS_N; let kind = kind_from_node(x, z); let name = rig_parts(kind).get(part).map(|g| g.name).unwrap_or("-"); format!("actor kind '{}' node ({x},{z}) part '{name}'", KIND_NAMES[kind]) }
}

fn main() {
    env_logger::init();
    let event_loop = EventLoop::new().expect("event loop");
    let window = Arc::new(WindowBuilder::new().with_title("game_engine: 1M tiles + 5 mixed rigs + procedural textures (variant 4) — 1..5 sel, arrows/R-F turn SEL, T reset, click decode").with_inner_size(winit::dpi::LogicalSize::new(800.0, 600.0)).build(&event_loop).expect("build window"));
    let mut engine = pollster::block_on(TacticalRenderEngine::new(window.clone())).expect("create engine");
    let mut arena = Arena::<()>::new();
    let mat_white = arena.insert(());
    engine.register_material(mat_white, &white_meta_no_tex()).expect("register white");

    // --- procedural textures (raw RGBA bytes, zero crates) registered BEFORE materials ---
    let mut tile_tex: [Handle; TILE_KINDS] = [arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(())];
    let mut actor_tex: [Handle; KIND_COUNT] = [arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(())];
    for k in 0..TILE_KINDS { engine.register_texture(tile_tex[k], &checkerboard(k), TEXTURE_SIZE as u32, TEXTURE_SIZE as u32).expect("register tile texture"); }
    for k in 0..KIND_COUNT { engine.register_texture(actor_tex[k], &checkerboard(4 + k), TEXTURE_SIZE as u32, TEXTURE_SIZE as u32).expect("register actor texture"); }

    // --- per-kind materials: tile kinds carry tile texture, actor kinds carry actor texture ---
    let mut tile_materials: [Handle; TILE_KINDS] = [mat_white; TILE_KINDS];
    for k in 0..TILE_KINDS { let h = arena.insert(()); engine.register_material(h, &RawMaterial { name: format!("tile-mat-{k}"), base_color_factor: [1.0,1.0,1.0,1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0;3], double_sided: true, texture_handle: Some(tile_tex[k]) }).expect("register tile material"); tile_materials[k] = h; }
    let mut actor_materials: [Handle; KIND_COUNT] = [mat_white; KIND_COUNT];
    for k in 0..KIND_COUNT { let h = arena.insert(()); engine.register_material(h, &RawMaterial { name: format!("actor-mat-{k}"), base_color_factor: [1.0,1.0,1.0,1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0;3], double_sided: true, texture_handle: Some(actor_tex[k]) }).expect("register actor material"); actor_materials[k] = h; }

    // --- meshes: 10 flat tile quads (per-corner UV) + per-kind per-part box meshes ---
    let tile_meshes: [Handle; TILE_KINDS] = [arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(())];
    for (i, h) in tile_meshes.iter().enumerate() { engine.register_mesh(*h, quad_xz(0.92 + 0.02 * i as f32)).expect("register tile mesh"); }
    let mut kind_parts: Vec<Vec<Handle>> = Vec::with_capacity(KIND_COUNT);
    for kind in 0..KIND_COUNT { let parts = rig_parts(kind); let handles: Vec<Handle> = (0..parts.len()).map(|_| arena.insert(())).collect(); for (part_idx, h) in handles.iter().enumerate() { let geo = parts[part_idx]; engine.register_mesh(*h, box_mesh(geo.hx, geo.hy, geo.hz)).expect("register actor part mesh"); } kind_parts.push(handles); }

    let mut cursor = (400u32, 300u32);
    let mut orient: [[f32; 3]; KIND_COUNT] = [kind_base_orient(0), kind_base_orient(1), kind_base_orient(2), kind_base_orient(3), kind_base_orient(4)];
    let mut selected: usize = 0;
    let mut cam_az: f32 = 0.0; let mut cam_el: f32 = 0.7854; let mut cam_r: f32 = 990.0;
    let start = std::time::Instant::now();
    let mut ground_buf: Vec<RenderInstance> = Vec::with_capacity(GROUND_N * GROUND_N);
    let mut actors_buf: Vec<RenderInstance> = Vec::with_capacity(ACTORS_N * ACTORS_N * K_MAX);
    let mut dirty = false; let mut last_sync_time = 0.0f32; let sync_period = 1.0 / SYNC_HZ;
    let mut move_scale: f32 = 0.016;

    engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r));
    engine.camera_mut().look_at(Vec3::ZERO);
    let ground_scene = make_ground_scene(&tile_meshes, &tile_materials, 1, &mut ground_buf);
    engine.sync_render_ground(&ground_scene).expect("sync ground");
    let mut actors_scene = make_actors_scene(&kind_parts, &actor_materials, &orient, selected, 0.0, 1, &mut actors_buf);
    engine.sync_render_actors(&actors_scene).expect("sync actors");
    last_sync_time = start.elapsed().as_secs_f32();

    println!("Window: {}×{} tiles texture-checker per kind + 100×100 mixed rigs texture-checker per kind (~{} actor instances). 1..5 sel kind, arrows/R-F turn SEL, T reset kinds. Camera W/S/A/D/Q/Z · J/L orbit · U/O tilt · Numpad +/-/0 speed. Click decode. Escape closes.", GROUND_N, GROUND_N, ACTORS_N * ACTORS_N * K_MAX);

    let _ = event_loop.run(move |event, elwt| {
        elwt.set_control_flow(ControlFlow::Poll);
        match event {
            Event::WindowEvent { event: WindowEvent::CursorMoved { position, .. }, .. } => cursor = (position.x as u32, position.y as u32),
            Event::WindowEvent { event: WindowEvent::MouseInput { button: MouseButton::Left, state: ElementState::Pressed, .. }, .. } => match engine.pick(cursor.0, cursor.1) {
                Some(id) => println!("pick({}, {}) = Some({id}) → {}", cursor.0, cursor.1, decode_pick(id)),
                None => println!("pick({}, {}) = None (background)", cursor.0, cursor.1),
            },
            Event::WindowEvent { event: WindowEvent::KeyboardInput { event: ke, .. }, .. } if ke.state == ElementState::Pressed => {
                let step = 0.08; match ke.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => elwt.exit(),
                    PhysicalKey::Code(KeyCode::ArrowLeft) => { orient[selected][0] += step; dirty = true; }
                    PhysicalKey::Code(KeyCode::ArrowRight) => { orient[selected][0] -= step; dirty = true; }
                    PhysicalKey::Code(KeyCode::ArrowUp) => { orient[selected][1] += step; dirty = true; }
                    PhysicalKey::Code(KeyCode::ArrowDown) => { orient[selected][1] -= step; dirty = true; }
                    PhysicalKey::Code(KeyCode::KeyR) => { orient[selected][2] += step; dirty = true; }
                    PhysicalKey::Code(KeyCode::KeyF) => { orient[selected][2] -= step; dirty = true; }
                    PhysicalKey::Code(KeyCode::KeyT) => { for (k, o) in orient.iter_mut().enumerate() { *o = kind_base_orient(k); } dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit1) => { selected = 0; dirty = true; } PhysicalKey::Code(KeyCode::Digit2) => { selected = 1; dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit3) => { selected = 2; dirty = true; } PhysicalKey::Code(KeyCode::Digit4) => { selected = 3; dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit5) => { selected = 4; dirty = true; }
                    PhysicalKey::Code(KeyCode::NumpadAdd) => { move_scale *= 1.6; move_scale = move_scale.min(2.0); println!("[cam] move scale {:.4}", move_scale); }
                    PhysicalKey::Code(KeyCode::NumpadSubtract) => { move_scale *= 0.6; move_scale = move_scale.max(0.002); println!("[cam] move scale {:.4}", move_scale); }
                    PhysicalKey::Code(KeyCode::Numpad0) => { move_scale = 0.016; println!("[cam] move scale reset {:.4}", move_scale); }
                    PhysicalKey::Code(KeyCode::KeyW) => { engine.camera_mut().process_keyboard(KeyCode::KeyW, true, move_scale); }
                    PhysicalKey::Code(KeyCode::KeyS) => { engine.camera_mut().process_keyboard(KeyCode::KeyS, true, move_scale); }
                    PhysicalKey::Code(KeyCode::KeyA) => { engine.camera_mut().process_keyboard(KeyCode::KeyA, true, move_scale); }
                    PhysicalKey::Code(KeyCode::KeyD) => { engine.camera_mut().process_keyboard(KeyCode::KeyD, true, move_scale); }
                    PhysicalKey::Code(KeyCode::KeyQ) => { engine.camera_mut().process_keyboard(KeyCode::KeyQ, true, move_scale); }
                    PhysicalKey::Code(KeyCode::KeyZ) => { engine.camera_mut().process_keyboard(KeyCode::KeyZ, true, move_scale); }
                    PhysicalKey::Code(KeyCode::KeyJ) => { cam_az += 0.09; engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                    PhysicalKey::Code(KeyCode::KeyL) => { cam_az -= 0.09; engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                    PhysicalKey::Code(KeyCode::KeyU) => { cam_el = (cam_el + 0.07).min(1.4); engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                    PhysicalKey::Code(KeyCode::KeyO) => { cam_el = (cam_el - 0.07).max(0.05); engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                    PhysicalKey::Code(_) => {} _ => {} }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),
            Event::AboutToWait => {
                let now = start.elapsed().as_secs_f32();
                if dirty || (now - last_sync_time) >= sync_period {
                    let ver = 1u64.wrapping_add((now * 45.0) as u64);
                    actors_scene = make_actors_scene(&kind_parts, &actor_materials, &orient, selected, now, ver, &mut actors_buf);
                    if let Err(e) = engine.sync_render_actors(&actors_scene) { eprintln!("[ERR] sync_render_actors: {e:#}"); }
                    last_sync_time = now; dirty = false;
                }
                if let Err(e) = engine.render_frame() { eprintln!("[ERR] render_frame: {e:#}"); }
                window.request_redraw();
            }
            _ => {}
        }
    });
}