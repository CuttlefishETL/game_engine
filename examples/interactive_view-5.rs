//! Interactive windowed example (variant 5, sphere-joint layer-set NPC assembly): 1M flat tiles + combinatorial actors.
//! Run: cargo run --release --example interactive_view-5
//!
//! = variant 4 (1M tiles per-kind checkers, per-kind/layer textures, layer-set assembly, split sync 45 Hz)
//!   + the user's articulated model: a joint is a SPHERE that swallows the ends of the tubes that meet
//!   there; each tube rotates around its far end (pivot = joint center). Junction = sphere layer (dz 0,
//!   depth solves order by real enclosure: end inside sphere is genuinely farther), clothing overlays keep
//!   micro dz 0.002 (flat same-socket sheets, no joint spheres needed there), no collars/belt-caps anywhere
//!   (the sphere IS the joint). Mesh pool stays ~14 (13 boxes + 1 unit sphere scaled by instance scale).
//!   Pick decodes (node, slot, set, layer) with wide layer width (spheres add a 3rd layer per slot = 4-wide).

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
const SLOT_COUNT: usize = 5; // torso(0) head(1) hair(2) arms(3) legs(4)
const SETS_PER_SLOT: usize = 3;
const LAYERS_PER_SET: usize = 4; // id width: bodies(0)/overlay(1)/joint-sphere(2) spare(3)
const SET_ID_W: usize = SETS_PER_SLOT;
const LAYER_ID_W: usize = 4;
const ACTOR_ID_BASE: u32 = 10_000_000;
const KIND_COUNT: usize = 5;
const TEXTURE_SIZE: usize = 8;
const SYNC_HZ: f32 = 45.0;
const SPHERE_SEGS: usize = 12;

#[derive(Clone, Copy)]
struct PartGeo { pivot: Vec3, offset: Vec3, hx: f32, hy: f32, hz: f32, name: &'static str, color: [f32; 4] }
#[derive(Clone, Copy)]
struct AnimParam { axis: u8, amp: f32, speed: f32, per_part: f32 }
#[derive(Clone, Copy)]
struct LayerDef { slot: usize, set: usize, layer: usize, mesh_i: usize, pivot: Vec3, offset: Vec3, hx: f32, hy: f32, hz: f32, color: [f32; 4], tex_i: usize, dz: f32 }

fn rgba(hi: u8, lo: u8) -> [u8; 4] { [hi, lo, (hi as u16 * 7 / 10) as u8, 255] }

fn checkerboard(kind: usize) -> Vec<u8> {
    let (h0, h1) = match kind % (KIND_COUNT + 4) { 0 => (240u8,215u8), 1 => (60u8,190u8), 2 => (150u8,110u8), 3 => (128u8,200u8), 4 => (230u8,170u8), 5 => (200u8,140u8), 6 => (90u8,160u8), _ => (180u8,220u8) };
    let mut bytes = Vec::with_capacity(TEXTURE_SIZE * TEXTURE_SIZE * 4);
    for z in 0..TEXTURE_SIZE { for x in 0..TEXTURE_SIZE { let p = if (x + z) % 2 == 0 { rgba(h0, h0) } else { rgba(h1, h1) }; bytes.extend_from_slice(&p); } }
    bytes
}

fn white_meta_no_tex() -> RawMaterial { RawMaterial { name: "white-no-tex".into(), base_color_factor: [1.0,1.0,1.0,1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0;3], double_sided: true, texture_handle: None } }

fn quad_xz(size: f32) -> RawMesh {
    let s = size * 0.5;
    let c = |p: [f32; 3], uv: [f32; 2]| Vertex { position: p, normal: [0.0,1.0,0.0], tex_coord: uv, joints: [0;4], weights: [0.0;4] };
    let corners: [([f32;3],[f32;2]);4] = [([-s,0.0,-s],[0.0,0.0]), ([s,0.0,-s],[1.0,0.0]), ([s,0.0,s],[1.0,1.0]), ([-s,0.0,s],[0.0,1.0])];
    RawMesh { vertices: corners.iter().map(|(p,uv)| c(*p,*uv)).collect(), indices: vec![0,1,2,0,2,3], material_ids: vec![] }
}

fn box_mesh(hx: f32, hy: f32, hz: f32) -> RawMesh {
    let v = |p: [f32;3], n: [f32;3], ci: usize| Vertex { position: p, normal: n, tex_coord: [(ci % 2) as f32, (ci / 2) as f32], joints: [0;4], weights: [0.0;4] };
    let f = [
        ([0.0,0.0,1.0], [[-hx,-hy,hz],[ hx,-hy,hz],[ hx, hy,hz],[-hx, hy,hz]]),
        ([0.0,0.0,-1.0],[[ hx,-hy,-hz],[-hx,-hy,-hz],[-hx, hy,-hz],[ hx, hy,-hz]]),
        ([1.0,0.0,0.0],  [[ hx,-hy,hz],[ hx,-hy,-hz],[ hx, hy,-hz],[ hx, hy,hz]]),
        ([-1.0,0.0,0.0], [[-hx,-hy,-hz],[-hx,-hy,hz],[-hx, hy,hz],[-hx, hy,-hz]]),
        ([0.0,1.0,0.0],  [[-hx, hy,hz],[ hx, hy,hz],[ hx, hy,-hz],[-hx, hy,-hz]]),
        ([0.0,-1.0,0.0], [[-hx,-hy,-hz],[ hx,-hy,-hz],[ hx,-hy, hz],[-hx,-hy, hz]]),
    ];
    let mut vertices = Vec::with_capacity(24);
    let mut indices: Vec<u32> = Vec::with_capacity(36);
    for (n, corners) in f { let base = vertices.len() as u32; for (ci, c) in corners.iter().enumerate() { vertices.push(v(*c, n, ci)); } indices.extend_from_slice(&[base, base+1, base+2, base, base+2, base+3]); }
    RawMesh { vertices, indices, material_ids: vec![] }
}

/// Unit sphere (r=1) mesh; junction balls scale it via instance scale in part_local (uniform hx/hy/hz = radius).
fn sphere_mesh(r: f32, segs: usize) -> RawMesh {
    let rings = segs;
    let mut vertices: Vec<Vertex> = Vec::with_capacity((rings + 1) * segs);
    let mut indices: Vec<u32> = Vec::with_capacity(rings * segs * 6);
    let inv_segs = 1.0 / segs as f32;
    for i in 0..=rings {
        let theta = std::f32::consts::PI * (i as f32) / (rings as f32);
        let y = r * theta.cos(); let ring_r = r * theta.sin();
        for j in 0..segs {
            let phi = 2.0 * std::f32::consts::PI * (j as f32) * inv_segs;
            let (sp, cp) = phi.sin_cos();
            vertices.push(Vertex { position: [ring_r * cp, y, ring_r * sp], normal: [ring_r * cp, y, ring_r * sp], tex_coord: [j as f32 * inv_segs, i as f32 / rings as f32], joints: [0;4], weights: [0.0;4] });
        }
    }
    for i in 0..rings {
        let ring0 = (i * segs) as u32;
        let ring1 = ((i + 1) * segs) as u32;
        for j in 0..segs {
            let a = ring0 + j as u32;
            let b = ring0 + ((j + 1) % segs) as u32;
            let c = ring1 + j as u32;
            let d = ring1 + ((j + 1) % segs) as u32;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    RawMesh { vertices, indices, material_ids: vec![] }
}

fn rig_part_geo(kind: usize) -> Vec<PartGeo> {
    let h = |px:f32,py:f32,pz:f32, ox:f32,oy:f32,oz:f32, hx:f32,hy:f32,hz:f32, name:&'static str, c:[f32;4]| PartGeo { pivot: Vec3::new(px,py,pz), offset: Vec3::new(ox,oy,oz), hx,hy,hz, name, color: c };
    match kind { _ => vec![
        h(0.0,0.0,0.0, 0.0,0.0,0.0, 0.46,0.62,0.30, "torso", [0.80,0.70,0.66,1.0]),
        h(0.0,0.72,0.0, 0.0,0.28,0.0, 0.26,0.26,0.26, "head", [0.92,0.66,0.58,1.0]),
        h(-0.62,0.66,0.0, 0.0,-0.42,0.0, 0.14,0.44,0.14, "arm_l", [0.85,0.70,0.62,1.0]),
        h(0.62,0.66,0.0, 0.0,-0.42,0.0, 0.14,0.44,0.14, "arm_r", [0.85,0.70,0.62,1.0]),
        h(-0.26,-0.74,0.0, 0.0,-0.52,0.0, 0.16,0.52,0.16, "leg_l", [0.18,0.18,0.22,1.0]),
        h(0.26,-0.74,0.0, 0.0,-0.52,0.0, 0.16,0.52,0.16, "leg_r", [0.18,0.18,0.22,1.0]),
    ] }
}

fn anim_param(kind: usize, part_idx: usize, _parts_len: usize) -> AnimParam {
    match kind {
        0 => match part_idx { 1 => AnimParam { axis:0, amp:0.35, speed:1.7, per_part:0.0 }, 2 => AnimParam { axis:1, amp:0.60, speed:1.7, per_part:0.0 }, 3 => AnimParam { axis:1, amp:0.60, speed:1.7, per_part:0.0 }, _ => AnimParam { axis:1, amp:0.35, speed:1.7, per_part:0.0 } },
        1 => { let is_head = part_idx == 0; AnimParam { axis:1, amp: if is_head {0.10} else {0.55}, speed:1.9, per_part: if is_head {0.0} else {0.5} } }
        2 => match part_idx { 0 => AnimParam { axis:2, amp:0.08, speed:2.6, per_part:0.0 }, 1 => AnimParam { axis:1, amp:0.06, speed:1.0, per_part:0.0 }, _ => AnimParam { axis:1, amp:0.16, speed:2.6, per_part:0.0 } },
        3 => match part_idx { 0 => AnimParam { axis:0, amp:0.10, speed:0.9, per_part:0.0 }, 1 => AnimParam { axis:2, amp:0.08, speed:0.7, per_part:0.0 }, 2|3 => AnimParam { axis:2, amp:0.42, speed:1.4, per_part:0.0 }, 6 => AnimParam { axis:1, amp:0.30, speed:1.1, per_part:0.0 }, _ => AnimParam { axis:1, amp:0.22, speed:1.3, per_part:0.0 } },
        _ => match part_idx { 0 => AnimParam { axis:1, amp:0.06, speed:0.7, per_part:0.0 }, 1 => AnimParam { axis:1, amp:0.22, speed:0.8, per_part:0.0 }, 2|3 => AnimParam { axis:1, amp:0.30, speed:0.8, per_part:0.0 }, _ => AnimParam { axis:0, amp:0.28, speed:0.9, per_part:0.0 } },
    }
}

const KIND_NAMES: [&str; KIND_COUNT] = ["role0","role1","role2","role3","role4"];

fn kind_color(kind: usize) -> [f32; 4] { match kind { 0 => [1.0,0.85,0.8,1.0], 1 => [0.8,1.0,0.85,1.0], 2 => [1.0,0.95,0.7,1.0], 3 => [0.85,0.8,1.0,1.0], _ => [1.0,0.8,1.0,1.0] } }

fn kind_base_orient(kind: usize) -> [f32; 3] { match kind { 0 => [0.6,0.05,0.0], 1 => [1.4,0.0,0.02], 2 => [0.2,-0.12,0.0], 3 => [2.0,0.05,-0.05], _ => [2.9,0.0,0.04] } }
fn node_phase(node_x: usize, node_z: usize) -> f32 { (node_x as f32)*0.37 + (node_z as f32)*0.61 }
fn kind_from_node(node_x: usize, node_z: usize) -> usize { (node_x + node_z) % KIND_COUNT }
fn socket_transform(node_x: usize, node_z: usize, yaw: f32, pitch: f32, time: f32, phase: f32, kind: usize, orient: [f32;3]) -> Mat4 {
    let px = (node_x as f32)*SPACING - ((ACTORS_N-1) as f32)*SPACING*0.5;
    let pz = (node_z as f32)*SPACING - ((ACTORS_N-1) as f32)*SPACING*0.5;
    Mat4::from_translation(Vec3::new(px,0.0,pz)) * Mat4::from_rotation_y(orient[0]) * Mat4::from_rotation_x(orient[1]) * Mat4::from_rotation_z(orient[2])
}
fn part_local(kind: usize, part_idx: usize, geo: PartGeo, time: f32, phase: f32, _orient: [f32;3]) -> Mat4 {
    let parts_len = rig_part_geo(kind).len();
    let a = anim_param(kind, part_idx, parts_len);
    let swing = if a.per_part > 0.0 { (time*a.speed + phase + (part_idx as f32)*a.per_part).sin() } else { (time*a.speed + phase).sin() };
    let sign = match kind { 0 if part_idx == 3 || part_idx >= 4 => -1.0, 2 if part_idx >= 2 && part_idx % 2 == 1 => -1.0, 3 if part_idx == 3 => -1.0, _ => 1.0 };
    let rot = match a.axis { 0 => Mat4::from_rotation_y(sign*a.amp*swing), 1 => Mat4::from_rotation_z(sign*a.amp*swing), _ => Mat4::from_rotation_x(sign*a.amp*swing) };
    Mat4::from_translation(geo.pivot) * rot * Mat4::from_translation(geo.offset) * Mat4::from_scale(Vec3::new(geo.hx, geo.hy, geo.hz))
}
fn orbit_pos(az: f32, el: f32, r: f32) -> Vec3 { Vec3::new(r*el.cos()*az.sin(), r*el.sin(), r*el.cos()*az.cos()) }

/// Layer-set library, variant 5: joint = sphere that swallows the ends of the tubes meeting there.
/// Body layer(0) = rig box whose pivot IS the joint center and whose near end terminates AT the pivot
/// (box center = pivot+offset, half-extent along axis = offset length → spans pivot .. outwards).
/// Clothing overlays keep micro dz (flat same-socket sheets). Joint spheres (layer 2) carry real
/// depth order (end inside sphere is genuinely farther → dz 0). No collar/belt caps anywhere.
fn layer_defs() -> Vec<LayerDef> {
    let mut v = Vec::new();
    let mut push = |slot:usize, set:usize, layer:usize, mesh_i:usize, pivot:Vec3, offset:Vec3, hx:f32,hy:f32,hz:f32, color:[f32;4], tex_i:usize, dz:f32| {
        v.push(LayerDef { slot, set, layer, mesh_i, pivot, offset, hx, hy, hz, color, tex_i, dz });
    };
    // slot torso(0): body (end at pivot 0 buried in neck/pelvis spheres) + clothing overlay (dz 0.002)
    push(0,0,0, 0, Vec3::new(0.0,0.0,0.0), Vec3::new(0.0,0.62,0.0), 0.46,0.62,0.30, [0.96,0.93,0.88,1.0], 0, 0.0);
    push(0,0,1, 7, Vec3::new(0.0,-0.02,0.0), Vec3::new(0.0,0.64,0.0), 0.48,0.64,0.32, [1.0,1.0,1.0,1.0], 5, 0.002);
    push(0,1,0, 0, Vec3::new(0.0,0.0,0.0), Vec3::new(0.0,0.62,0.0), 0.46,0.62,0.30, [0.88,0.78,0.74,1.0], 1, 0.0);
    push(0,1,1, 8, Vec3::new(0.0,-0.04,0.0), Vec3::new(0.0,0.74,0.0), 0.54,0.74,0.36, [0.22,0.50,0.86,1.0], 6, 0.002);
    push(0,2,0, 0, Vec3::new(0.0,0.0,0.0), Vec3::new(0.0,0.62,0.0), 0.46,0.62,0.30, [0.84,0.74,0.70,1.0], 2, 0.0);
    push(0,2,1, 9, Vec3::new(0.0,-0.06,0.0), Vec3::new(0.0,0.78,0.0), 0.56,0.78,0.38, [0.30,0.26,0.34,1.0], 7, 0.002);
    // pelvis joint sphere (torso layer2) — swallows torso bottom end (pivot 0,-0.62) and leg tops
    push(0,0,2, 13, Vec3::new(0.0,-0.62,0.0), Vec3::ZERO, 0.26,0.26,0.26, [0.88,0.74,0.64,1.0], 8, 0.0);
    push(0,1,2, 13, Vec3::new(0.0,-0.62,0.0), Vec3::ZERO, 0.26,0.26,0.26, [0.84,0.72,0.62,1.0], 8, 0.0);
    push(0,2,2, 13, Vec3::new(0.0,-0.62,0.0), Vec3::ZERO, 0.26,0.26,0.26, [0.82,0.70,0.60,1.0], 8, 0.0);
    // slot head(1): face (pivot neck 0.62, offset up → box spans 0.62..1.14, end AT neck sphere) + hair overlay + neck sphere (layer2)
    push(1,0,0, 1, Vec3::new(0.0,0.62,0.0), Vec3::new(0.0,0.26,0.0), 0.26,0.26,0.26, [0.92,0.66,0.58,1.0], 3, 0.0);
    push(1,0,1, 10, Vec3::new(0.0,1.0,0.12), Vec3::new(0.0,0.04,0.0), 0.30,0.20,0.30, [0.10,0.08,0.12,1.0], 8, 0.002);
    push(1,1,0, 1, Vec3::new(0.0,0.62,0.0), Vec3::new(0.0,0.26,0.0), 0.26,0.26,0.26, [0.90,0.64,0.56,1.0], 3, 0.0);
    push(1,1,1, 10, Vec3::new(0.0,1.0,0.14), Vec3::new(0.0,0.04,0.0), 0.30,0.22,0.30, [0.45,0.30,0.16,1.0], 9, 0.002);
    push(1,2,0, 1, Vec3::new(0.0,0.62,0.0), Vec3::new(0.0,0.26,0.0), 0.26,0.26,0.26, [0.88,0.62,0.54,1.0], 3, 0.0);
    push(1,2,1, 10, Vec3::new(0.0,1.0,0.10), Vec3::new(0.0,0.04,0.0), 0.30,0.18,0.30, [0.22,0.22,0.28,1.0], 10, 0.002);
    // neck joint sphere (head layer2) — swallows head bottom (0.74 area) and torso top (0.62)
    push(1,0,2, 13, Vec3::new(0.0,0.62,0.0), Vec3::ZERO, 0.18,0.18,0.18, [0.90,0.70,0.62,1.0], 3, 0.0);
    push(1,1,2, 13, Vec3::new(0.0,0.62,0.0), Vec3::ZERO, 0.18,0.18,0.18, [0.90,0.68,0.60,1.0], 3, 0.0);
    push(1,2,2, 13, Vec3::new(0.0,0.62,0.0), Vec3::ZERO, 0.18,0.18,0.18, [0.88,0.66,0.58,1.0], 3, 0.0);
    // slot arms(3): arm boxes pivot shoulder joint (end AT pivot up inside shoulder sphere), sleeves overlay (dz), shoulder sphere (layer2)
    push(3,0,0, 2, Vec3::new(-0.62,0.66,0.0), Vec3::new(0.0,-0.44,0.0), 0.14,0.44,0.14, [0.92,0.74,0.66,1.0], 4, 0.0);
    push(3,0,1, 11, Vec3::new(-0.62,0.66,0.0), Vec3::new(0.0,-0.46,0.0), 0.17,0.46,0.16, [1.0,1.0,1.0,1.0], 5, 0.002);
    push(3,1,0, 2, Vec3::new(-0.62,0.66,0.0), Vec3::new(0.0,-0.44,0.0), 0.14,0.44,0.14, [0.90,0.72,0.64,1.0], 4, 0.0);
    push(3,1,1, 11, Vec3::new(-0.62,0.66,0.0), Vec3::new(0.0,-0.46,0.0), 0.17,0.46,0.16, [0.22,0.50,0.86,1.0], 6, 0.002);
    push(3,2,0, 2, Vec3::new(-0.62,0.66,0.0), Vec3::new(0.0,-0.44,0.0), 0.14,0.44,0.14, [0.88,0.70,0.62,1.0], 4, 0.0);
    push(3,2,1, 11, Vec3::new(-0.62,0.66,0.0), Vec3::new(0.0,-0.46,0.0), 0.17,0.46,0.16, [0.30,0.26,0.34,1.0], 7, 0.002);
    push(3,0,2, 13, Vec3::new(-0.62,0.66,0.0), Vec3::ZERO, 0.24,0.24,0.24, [0.88,0.74,0.64,1.0], 4, 0.0);
    push(3,1,2, 13, Vec3::new(-0.62,0.66,0.0), Vec3::ZERO, 0.24,0.24,0.24, [0.86,0.72,0.62,1.0], 4, 0.0);
    push(3,2,2, 13, Vec3::new(-0.62,0.66,0.0), Vec3::ZERO, 0.24,0.24,0.24, [0.84,0.70,0.60,1.0], 4, 0.0);
    // mirrored right arm (pivot +0.62, mesh 3 body / 11 sleeve / 13 sphere)
    push(3,0,0, 3, Vec3::new(0.62,0.66,0.0), Vec3::new(0.0,-0.44,0.0), 0.14,0.44,0.14, [0.92,0.74,0.66,1.0], 4, 0.0);
    push(3,0,1, 11, Vec3::new(0.62,0.66,0.0), Vec3::new(0.0,-0.46,0.0), 0.17,0.46,0.16, [1.0,1.0,1.0,1.0], 5, 0.002);
    push(3,1,0, 3, Vec3::new(0.62,0.66,0.0), Vec3::new(0.0,-0.44,0.0), 0.14,0.44,0.14, [0.90,0.72,0.64,1.0], 4, 0.0);
    push(3,1,1, 11, Vec3::new(0.62,0.66,0.0), Vec3::new(0.0,-0.46,0.0), 0.17,0.46,0.16, [0.22,0.50,0.86,1.0], 6, 0.002);
    push(3,2,0, 3, Vec3::new(0.62,0.66,0.0), Vec3::new(0.0,-0.44,0.0), 0.14,0.44,0.14, [0.88,0.70,0.62,1.0], 4, 0.0);
    push(3,2,1, 11, Vec3::new(0.62,0.66,0.0), Vec3::new(0.0,-0.46,0.0), 0.17,0.46,0.16, [0.30,0.26,0.34,1.0], 7, 0.002);
    push(3,0,2, 13, Vec3::new(0.62,0.66,0.0), Vec3::ZERO, 0.24,0.24,0.24, [0.88,0.74,0.64,1.0], 4, 0.0);
    push(3,1,2, 13, Vec3::new(0.62,0.66,0.0), Vec3::ZERO, 0.24,0.24,0.24, [0.86,0.72,0.62,1.0], 4, 0.0);
    push(3,2,2, 13, Vec3::new(0.62,0.66,0.0), Vec3::ZERO, 0.24,0.24,0.24, [0.84,0.70,0.60,1.0], 4, 0.0);
    // slot legs(4): leg boxes pivot hip joint (0,-0.62) end AT pivot inside pelvis sphere + trousers overlay + hip sphere kept in torso slot already
    for (slot, pmesh, px) in [(4usize,4usize,-0.26f32),(4,5,0.26)] {
        push(slot,0,0, pmesh, Vec3::new(px,-0.62,0.0), Vec3::new(0.0,-0.52,0.0), 0.16,0.52,0.16, [0.18,0.18,0.22,1.0], 4, 0.0);
        push(slot,0,1, 12, Vec3::new(px,-0.62,0.0), Vec3::new(0.0,-0.54,0.0), 0.18,0.54,0.18, [0.16,0.18,0.24,1.0], 8, 0.002);
        push(slot,1,0, pmesh, Vec3::new(px,-0.62,0.0), Vec3::new(0.0,-0.52,0.0), 0.16,0.52,0.16, [0.20,0.16,0.20,1.0], 4, 0.0);
        push(slot,1,1, 12, Vec3::new(px,-0.62,0.0), Vec3::new(0.0,-0.54,0.0), 0.18,0.54,0.18, [0.34,0.52,0.30,1.0], 9, 0.002);
        push(slot,2,0, pmesh, Vec3::new(px,-0.62,0.0), Vec3::new(0.0,-0.52,0.0), 0.16,0.52,0.16, [0.22,0.20,0.18,1.0], 4, 0.0);
        push(slot,2,1, 12, Vec3::new(px,-0.62,0.0), Vec3::new(0.0,-0.54,0.0), 0.18,0.54,0.18, [0.60,0.50,0.34,1.0], 10, 0.002);
    }
    // slot 2 (hair) — head overlays already are hair in slot head(1) layer1; slot 2 kept empty sets (allowed: no push)
    v
}

fn set_for_slot(node_x: usize, node_z: usize, slot: usize) -> usize {
    let h = (node_x.wrapping_mul(73856093) ^ node_z.wrapping_mul(19349663) ^ slot.wrapping_mul(179424673)) as u32;
    (h % SETS_PER_SLOT as u32) as usize
}

fn mesh_sizes() -> Vec<(f32,f32,f32)> {
    // mesh_i 0..12 reused human part + overlay boxes (mesh_i 13 = unit sphere, registered separately)
    vec![(0.46,0.62,0.30),(0.26,0.26,0.26),(0.14,0.44,0.14),(0.14,0.44,0.14),(0.16,0.52,0.16),(0.16,0.52,0.16),
         (0.48,0.64,0.32),(0.54,0.74,0.36),(0.56,0.78,0.38),(0.30,0.20,0.30),(0.30,0.22,0.30),(0.17,0.46,0.16),(0.18,0.54,0.18)]
}

fn make_ground_scene(tile_meshes: &[Handle; TILE_KINDS], tile_materials: &[Handle; TILE_KINDS], version: u64, instances: &mut Vec<RenderInstance>) -> RenderScene {
    instances.clear();
    for tz in 0..GROUND_N { for tx in 0..GROUND_N { let kind = (tx+tz)%TILE_KINDS; instances.push(RenderInstance { instance_id: (tz*GROUND_N+tx) as u32 + 1, instance_version: 1, mesh_handle: tile_meshes[kind], transform: Mat4::from_translation(Vec3::new(tx as f32 - 499.5, 0.0, tz as f32 - 499.5)), material: MaterialRef { handle: tile_materials[kind], override_: None }, skinning: None, color: [1.0,1.0,1.0,1.0], visible: true }); } }
    RenderScene { version, instances: std::mem::take(instances) }
}

fn make_sets_scene(mesh_handles: &[Handle; 14], layer_materials: &[Handle; 11], lib_defs: &[LayerDef], orient: &[[f32;3]; KIND_COUNT], selected: usize, time: f32, version: u64, instances: &mut Vec<RenderInstance>) -> RenderScene {
    instances.clear();
    for z in 0..ACTORS_N { for x in 0..ACTORS_N { let kind = kind_from_node(x, z); let phase = node_phase(x, z); let tint = if kind == selected { 1.55 } else { 1.0 };
        let base_id = ACTOR_ID_BASE + ((z*ACTORS_N + x) * (SLOT_COUNT*SETS_PER_SLOT*LAYER_ID_W)) as u32; // widths: slot*set*layer (4-wide now: stride 60)
        for def in lib_defs { let set = set_for_slot(x, z, def.slot);
            if set != def.set { continue; }
            let socket = socket_transform(x, z, orient[kind][0], orient[kind][1], time, phase, kind, orient[kind]);
            let layer_t = Mat4::from_translation(Vec3::new(0.0, 0.0, def.dz)) * part_local(kind, 0, PartGeo { pivot: def.pivot, offset: def.offset, hx: def.hx, hy: def.hy, hz: def.hz, name: "part", color: def.color }, time, phase, orient[kind]);
            instances.push(RenderInstance { instance_id: base_id + ((def.slot*SETS_PER_SLOT*LAYER_ID_W + def.set*LAYER_ID_W + def.layer)) as u32 + 1, instance_version: version,
                mesh_handle: mesh_handles[def.mesh_i.max(0) % 14], transform: socket * layer_t,
                material: MaterialRef { handle: layer_materials[def.tex_i % 11], override_: None }, skinning: None,
                color: [def.color[0]*tint, def.color[1]*tint, def.color[2]*tint, 1.0], visible: true }); } } }
    RenderScene { version, instances: std::mem::take(instances) }
}

fn decode_pick(id: u32) -> String {
    if id == 0 { return "background".into(); }
    if id <= 1_000_000 { let k = (id-1) as usize; format!("ground tile ({}, {}) kind {}", k%GROUND_N, k/GROUND_N, (k%GROUND_N + k/GROUND_N)%TILE_KINDS) }
    else {
        let k = (id - ACTOR_ID_BASE - 1) as usize;              // k = node*60 + slot*12 + set*4 + layer
        let layer = k % LAYER_ID_W;
        let rem = k / LAYER_ID_W;                               // rem = node*15 + slot*3 + set
        let set = rem % SETS_PER_SLOT;
        let slot = (rem / SETS_PER_SLOT) % SLOT_COUNT;
        let node = rem / (SETS_PER_SLOT * SLOT_COUNT);
        let x = node % ACTORS_N;
        let z = node / ACTORS_N;
        let slot_name = match slot { 0 => "torso", 1 => "head", 3 => "arms", 4 => "legs", _ => "hair" };
        let kind = kind_from_node(x, z);
        format!("actor kind '{}' node ({x},{z}) slot '{slot_name}' set {set} layer {layer}", KIND_NAMES[kind])
    }
}

fn main() {
    env_logger::init();
    let event_loop = EventLoop::new().expect("event loop");
    let window = Arc::new(WindowBuilder::new().with_title("game_engine: 1M tiles + sphere-joint layer-set NPCs (variant 5) — 1..5 sel kind, arrows turn SEL, T reset, click decode").with_inner_size(winit::dpi::LogicalSize::new(800.0,600.0)).build(&event_loop).expect("build window"));
    let mut engine = pollster::block_on(TacticalRenderEngine::new(window.clone())).expect("create engine");
    let mut arena = Arena::<()>::new();
    let mat_white = arena.insert(());
    engine.register_material(mat_white, &white_meta_no_tex()).expect("register white");

    let mut tile_tex: [Handle; TILE_KINDS] = [arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(())];
    let mut tile_materials: [Handle; TILE_KINDS] = [mat_white; TILE_KINDS];
    for k in 0..TILE_KINDS { engine.register_texture(tile_tex[k], &checkerboard(k), TEXTURE_SIZE as u32, TEXTURE_SIZE as u32).expect("tile tex"); let h = arena.insert(()); engine.register_material(h, &RawMaterial { name: format!("tile-mat-{k}"), base_color_factor: [1.0,1.0,1.0,1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0;3], double_sided: true, texture_handle: Some(tile_tex[k]) }).expect("tile mat"); tile_materials[k] = h; }

    let mut layer_tex: [Handle; 11] = [arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(())];
    let mut layer_materials: [Handle; 11] = [mat_white; 11];
    for k in 0..11 { engine.register_texture(layer_tex[k], &checkerboard(2 + k), TEXTURE_SIZE as u32, TEXTURE_SIZE as u32).expect("layer tex"); let h = arena.insert(()); engine.register_material(h, &RawMaterial { name: format!("layer-mat-{k}"), base_color_factor: [1.0,1.0,1.0,1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0;3], double_sided: true, texture_handle: Some(layer_tex[k]) }).expect("layer mat"); layer_materials[k] = h; }

    let mesh_sizes = mesh_sizes();
    let mut mesh_handles: [Handle; 14] = [arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(())];
    for (i, h) in mesh_handles.iter().enumerate() {
        if i < mesh_sizes.len() { let (hx,hy,hz) = mesh_sizes[i]; engine.register_mesh(*h, box_mesh(hx, hy, hz)).expect("lib mesh"); } else { engine.register_mesh(*h, sphere_mesh(1.0, SPHERE_SEGS)).expect("unit sphere mesh"); }
    }

    let lib_defs: Vec<LayerDef> = layer_defs();

    let tile_meshes: [Handle; TILE_KINDS] = [arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(())];
    for (i, h) in tile_meshes.iter().enumerate() { engine.register_mesh(*h, quad_xz(0.92 + 0.02*i as f32)).expect("tile mesh"); }

    let mut cursor = (400u32, 300u32);
    let mut orient: [[f32;3]; KIND_COUNT] = [kind_base_orient(0), kind_base_orient(1), kind_base_orient(2), kind_base_orient(3), kind_base_orient(4)];
    let mut selected: usize = 0;
    let mut cam_az: f32 = 0.0; let mut cam_el: f32 = 0.7854; let mut cam_r: f32 = 990.0;
    let mut move_scale: f32 = 0.016;
    let start = std::time::Instant::now();
    let mut ground_buf: Vec<RenderInstance> = Vec::with_capacity(GROUND_N*GROUND_N);
    let mut actors_buf: Vec<RenderInstance> = Vec::with_capacity(ACTORS_N*ACTORS_N*SLOT_COUNT*SETS_PER_SLOT*LAYERS_PER_SET);
    let mut dirty = false; let mut last_sync = 0.0f32; let sync_period = 1.0/SYNC_HZ;

    engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r));
    engine.camera_mut().look_at(Vec3::ZERO);
    let ground_scene = make_ground_scene(&tile_meshes, &tile_materials, 1, &mut ground_buf);
    engine.sync_render_ground(&ground_scene).expect("sync ground");
    let mut actors_scene = make_sets_scene(&mesh_handles, &layer_materials, &lib_defs, &orient, selected, 0.0, 1, &mut actors_buf);
    engine.sync_render_actors(&actors_scene).expect("sync actors");
    last_sync = start.elapsed().as_secs_f32();

    println!("Window: 1M flat tiles (10 per-kind checkers) + 100x100 sphere-joint layer-set NPC assemblies (~14 meshes: 13 boxes + unit sphere scaled as joint balls; pivot=end-in-joint; neck/shoulder/pelvis spheres dz0, clothing overlays dz 0.002). 1..5 sel kind (tints), arrows/R-F turn SEL kind, T reset kinds. Camera W/S/A/D/Q/Z · J/L orbit · U/O tilt · Numpad +/-,/0 speed. Click decodes tile/(node,slot,set,layer). Escape closes.");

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
                if dirty || (now - last_sync) >= sync_period {
                    let ver = 1u64.wrapping_add((now * 45.0) as u64);
                    actors_scene = make_sets_scene(&mesh_handles, &layer_materials, &lib_defs, &orient, selected, now, ver, &mut actors_buf);
                    if let Err(e) = engine.sync_render_actors(&actors_scene) { eprintln!("[ERR] sync_render_actors: {e:#}"); }
                    last_sync = now; dirty = false;
                }
                if let Err(e) = engine.render_frame() { eprintln!("[ERR] render_frame: {e:#}"); }
                window.request_redraw();
            }
            _ => {}
        }
    });
}