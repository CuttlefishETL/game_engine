//! Interactive windowed example (variant 3): 1 000×1 000 flat ground tiles + MIXED actor kinds
//! on the split-sync engine (Phase E-lite ground/actors version gates).
//!
//! Run with:
//!     cargo run --release --example interactive_view-3
//!
//! Ground = 1 000 000 flat XZ quads (10 tile kinds, per-instance colour), version 1 forever —
//! synced ONCE at startup (96 MB upload + 1M hash happen exactly once, then early-returns).
//! Actors = 100×100 field where each node is ONE of five DIFFERENT RIGS: human, snake-person,
//! roach, zerg, chuzhoy — kind = (x+z)%5. Each kind has its own part layout (rig table) and its
//! own animation semantics (anim table): snake = progressive sine wave along the spine segments
//! (slither), roach = fast small leg scuttle, zerg = slow sway + claw pitch, chuzhoy = slow
//! glide sway, human = the variant-2 pivot walk. Not one human with hash-tweaked phases — five
//! rigs with different motion mechanics. Keyboard rotation is per-kind: 1-5 select a kind
//! (selected kind tints brighter), arrows/R-F turn the SELECTED kind around ITS axes (snake's
//! "turn" redirects the spine wave; T resets). Click decodes tile vs (kind, node, part).
//! Camera: W/S forward/back · A/D strafe · Q/Z up/down · J/L orbit · U/O tilt (orbit is
//! example-side on the public Camera API; camera.rs untouched). Escape closes.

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

const GROUND_N: usize = 1000;   // tiles per side → 1 000 000 flat quads
const TILE_KINDS: usize = 10;   // distinct tile meshes (sizes 0.92..1.10), per-instance colour
const ACTORS_N: usize = 100;    // actors per side → 10 000 actors
const SPACING: f32 = 10.0;      // actor spacing (= tile size), actors sit on tile centres
const K_MAX: usize = 12;        // fixed part-id width so per-kind part counts decode unambiguously
const ACTOR_ID_BASE: u32 = 10_000_000; // actor ids start here (ground owns 1..=1_000_000)
const KIND_COUNT: usize = 5;
const SYNC_HZ: f32 = 45.0;

/// Five RIGS (not one human with tweaked phases). Part geo: pivot from actor origin, local
/// offset from pivot, half-extents, part name. Variable part counts are the point.
#[derive(Clone, Copy)]
struct PartGeo {
    pivot: Vec3,
    offset: Vec3,
    hx: f32,
    hy: f32,
    hz: f32,
    name: &'static str,
}

/// (axis: 0=Y/1=Z/2=X, amp, speed, progressive phase-per-part-index for spine chains).
#[derive(Clone, Copy)]
struct AnimParam {
    axis: u8,
    amp: f32,
    speed: f32,
    per_part: f32,
}

fn rig_parts(kind: usize) -> Vec<PartGeo> {
    match kind {
        // Human — torso/head/arms/legs, pivot walk (variant-2 semantics kept verbatim).
        0 => vec![
            PartGeo { pivot: Vec3::new( 0.00, 0.00, 0.0), offset: Vec3::new( 0.0,  0.00, 0.0), hx: 0.46, hy: 0.62, hz: 0.30, name: "torso" },
            PartGeo { pivot: Vec3::new( 0.00, 0.72, 0.0), offset: Vec3::new( 0.0,  0.28, 0.0), hx: 0.26, hy: 0.26, hz: 0.26, name: "head" },
            PartGeo { pivot: Vec3::new(-0.62, 0.66, 0.0), offset: Vec3::new( 0.0, -0.42, 0.0), hx: 0.14, hy: 0.44, hz: 0.14, name: "arm_l" },
            PartGeo { pivot: Vec3::new( 0.62, 0.66, 0.0), offset: Vec3::new( 0.0, -0.42, 0.0), hx: 0.14, hy: 0.44, hz: 0.14, name: "arm_r" },
            PartGeo { pivot: Vec3::new(-0.26,-0.74, 0.0), offset: Vec3::new( 0.0, -0.52, 0.0), hx: 0.16, hy: 0.52, hz: 0.16, name: "leg_l" },
            PartGeo { pivot: Vec3::new( 0.26,-0.74, 0.0), offset: Vec3::new( 0.0, -0.52, 0.0), hx: 0.16, hy: 0.52, hz: 0.16, name: "leg_r" },
        ],
        // Snake-person: head + 8 spine segments along +Z.
        1 => {
            let mut v = vec![PartGeo { pivot: Vec3::new(0.0, 0.25, 0.55), offset: Vec3::new(0.0, 0.05, 0.0), hx: 0.16, hy: 0.16, hz: 0.28, name: "head" }];
            for seg in 0..8 {
                let z = 0.55 - (seg as f32 + 1.0) * 0.62;
                v.push(PartGeo { pivot: Vec3::new(0.0, 0.10, z), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.12, hy: 0.12, hz: 0.55, name: "spine" });
            }
            v
        }
        // Roach: flat body + head + 6 legs (thin fast boxes).
        2 => {
            let mut v = vec![
                PartGeo { pivot: Vec3::new(0.0, 0.04, 0.0), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.55, hy: 0.10, hz: 0.85, name: "body" },
                PartGeo { pivot: Vec3::new(0.0, 0.10, 0.45), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.20, hy: 0.18, hz: 0.26, name: "head" },
            ];
            for leg in 0..6 {
                let side = if leg % 2 == 0 { -1.0 } else { 1.0 };
                let row = leg / 2;
                let z = 0.25 - (row as f32) * 0.28;
                v.push(PartGeo { pivot: Vec3::new(side * 0.52, 0.06, z), offset: Vec3::new(0.0, -0.28, 0.0), hx: 0.07, hy: 0.30, hz: 0.08, name: "leg" });
            }
            v
        }
        // Zerg: body + head + 2 claws + 2 hind legs + tail.
        3 => vec![
            PartGeo { pivot: Vec3::new(0.0, 0.00, 0.0), offset: Vec3::new(0.0, 0.00, 0.0), hx: 0.50, hy: 0.30, hz: 0.95, name: "body" },
            PartGeo { pivot: Vec3::new(0.0, 0.32, 0.45), offset: Vec3::new(0.0, 0.06, 0.0), hx: 0.26, hy: 0.24, hz: 0.30, name: "head" },
            PartGeo { pivot: Vec3::new(-0.55, 0.24, 0.30), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.10, hy: 0.10, hz: 0.55, name: "claw_l" },
            PartGeo { pivot: Vec3::new( 0.55, 0.24, 0.30), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.10, hy: 0.10, hz: 0.55, name: "claw_r" },
            PartGeo { pivot: Vec3::new(-0.28, -0.28, -0.40), offset: Vec3::new(0.0, -0.30, 0.0), hx: 0.12, hy: 0.32, hz: 0.12, name: "leg_l" },
            PartGeo { pivot: Vec3::new( 0.28, -0.28, -0.40), offset: Vec3::new(0.0, -0.30, 0.0), hx: 0.12, hy: 0.32, hz: 0.12, name: "leg_r" },
            PartGeo { pivot: Vec3::new(0.0, 0.16, -0.62), offset: Vec3::new(0.0, 0.0, -0.32), hx: 0.08, hy: 0.08, hz: 0.40, name: "tail" },
        ],
        // Chuzhoy: long body + long head + 2 tube arms + 2 dorsal tubes.
        _ => vec![
            PartGeo { pivot: Vec3::new(0.0, 0.00, 0.0), offset: Vec3::new(0.0, 0.00, 0.0), hx: 0.34, hy: 0.30, hz: 1.15, name: "body" },
            PartGeo { pivot: Vec3::new(0.0, 0.30, 0.70), offset: Vec3::new(0.0, 0.10, 0.22), hx: 0.16, hy: 0.16, hz: 0.60, name: "head" },
            PartGeo { pivot: Vec3::new(-0.42, 0.26, 0.25), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.08, hy: 0.08, hz: 0.70, name: "arm_l" },
            PartGeo { pivot: Vec3::new( 0.42, 0.26, 0.25), offset: Vec3::new(0.0, 0.0, 0.0), hx: 0.08, hy: 0.08, hz: 0.70, name: "arm_r" },
            PartGeo { pivot: Vec3::new(-0.20, 0.46, -0.10), offset: Vec3::new(0.0, 0.22, 0.0), hx: 0.07, hy: 0.30, hz: 0.07, name: "dorsal_l" },
            PartGeo { pivot: Vec3::new( 0.20, 0.46, -0.10), offset: Vec3::new(0.0, 0.22, 0.0), hx: 0.07, hy: 0.30, hz: 0.07, name: "dorsal_r" },
        ],
    }
}

/// Per-kind animation SEMANTICS (different mechanics, not one sine with tweaked phases).
fn anim_param(kind: usize, part_idx: usize, parts_len: usize) -> AnimParam {
    match kind {
        0 => match part_idx {
            1 => AnimParam { axis: 0, amp: 0.35, speed: 1.7, per_part: 0.0 },   // head nod Y
            2 => AnimParam { axis: 1, amp: 0.60, speed: 1.7, per_part: 0.0 },   // arm_l Z
            3 => AnimParam { axis: 1, amp: 0.60, speed: 1.7, per_part: 0.0 },   // arm_r Z (sign flipped in swing)
            4 => AnimParam { axis: 1, amp: 0.35, speed: 1.7, per_part: 0.0 },   // legs
            _ => AnimParam { axis: 1, amp: 0.35, speed: 1.7, per_part: 0.0 },
        },
        // Snake: progressive wave along the spine (per_part adds seg_index*0.5); head tiny Y.
        1 => {
            let is_head = part_idx == 0;
            let per = if is_head { 0.0 } else { 0.5 };
            let amp = if is_head { 0.10 } else { 0.55 };
            AnimParam { axis: 1, amp, speed: 1.9, per_part: per }
        }
        // Roach: body low pitch, legs fast & small (scuttle), head quiet.
        2 => match part_idx {
            0 => AnimParam { axis: 2, amp: 0.08, speed: 2.6, per_part: 0.0 }, // body
            1 => AnimParam { axis: 1, amp: 0.06, speed: 1.0, per_part: 0.0 }, // head
            _ => AnimParam { axis: 1, amp: 0.16, speed: 2.6, per_part: 0.0 }, // legs
        },
        // Zerg: body slow Y sway, claws pitch alternate, tail slow Z, legs quiet-ish.
        3 => match part_idx {
            0 => AnimParam { axis: 0, amp: 0.10, speed: 0.9, per_part: 0.0 }, // body
            1 => AnimParam { axis: 2, amp: 0.08, speed: 0.7, per_part: 0.0 }, // head
            2 | 3 => AnimParam { axis: 2, amp: 0.42, speed: 1.4, per_part: 0.0 }, // claws
            6 => AnimParam { axis: 1, amp: 0.30, speed: 1.1, per_part: 0.0 }, // tail
            _ => AnimParam { axis: 1, amp: 0.22, speed: 1.3, per_part: 0.0 }, // legs
        },
        // Chuzhoy: head/tail slow long Z glide, tubes small Y, arms slow Z.
        _ => match part_idx {
            0 => AnimParam { axis: 1, amp: 0.06, speed: 0.7, per_part: 0.0 }, // body
            1 => AnimParam { axis: 1, amp: 0.22, speed: 0.8, per_part: 0.0 }, // head
            2 | 3 => AnimParam { axis: 1, amp: 0.30, speed: 0.8, per_part: 0.0 }, // arms
            _ => AnimParam { axis: 0, amp: 0.28, speed: 0.9, per_part: 0.0 }, // dorsal tubes
        },
    }
}

const KIND_NAMES: [&str; KIND_COUNT] = ["human", "snake", "roach", "zerg", "chuzhoy"];

fn quad_xz(size: f32) -> RawMesh {
    let s = size * 0.5;
    let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 1.0, 0.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
    let vertices = vec![
        v([-s, 0.0, -s]), v([s, 0.0, -s]), v([s, 0.0, s]), v([-s, 0.0, s]),
    ];
    RawMesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material_ids: vec![] }
}

fn box_mesh(hx: f32, hy: f32, hz: f32) -> RawMesh {
    let v = |p: [f32; 3], n: [f32; 3]| Vertex { position: p, normal: n, tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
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
    for (n, corners) in f {
        let base = vertices.len() as u32;
        for c in corners { vertices.push(v(c, n)); }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    RawMesh { vertices, indices, material_ids: vec![] }
}

fn white_material() -> RawMaterial {
    RawMaterial { name: "white".into(), base_color_factor: [1.0, 1.0, 1.0, 1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true }
}

fn tile_color(kind: usize) -> [f32; 4] {
    match kind % TILE_KINDS {
        0 => [0.55, 0.62, 0.50, 1.0], 1 => [0.62, 0.55, 0.50, 1.0], 2 => [0.50, 0.58, 0.66, 1.0],
        3 => [0.66, 0.52, 0.62, 1.0], 4 => [0.52, 0.66, 0.52, 1.0], 5 => [0.60, 0.55, 0.42, 1.0],
        6 => [0.48, 0.60, 0.68, 1.0], 7 => [0.64, 0.48, 0.48, 1.0], 8 => [0.50, 0.64, 0.58, 1.0],
        _ => [0.58, 0.58, 0.58, 1.0],
    }
}

fn kind_color(kind: usize) -> [f32; 4] {
    match kind { 0 => [0.85, 0.55, 0.45, 1.0], 1 => [0.45, 0.82, 0.55, 1.0], 2 => [0.72, 0.62, 0.30, 1.0], 3 => [0.55, 0.45, 0.85, 1.0], _ => [0.90, 0.50, 0.78, 1.0] }
}

/// Per-part colours PER RIG (the "медик халат / брюки / лицо / кисти / ботинки" split).
/// role only affects human torso (kind 0 part 0): 0 = medic white coat, 1 = electrician blue jacket.
fn part_color(kind: usize, part_idx: usize, role: usize) -> [f32; 4] {
    match kind {
        0 => match part_idx {
            0 => if role == 0 { [0.96, 0.94, 0.90, 1.0] } else { [0.22, 0.50, 0.86, 1.0] }, // coat / jacket
            1 => [0.92, 0.66, 0.58, 1.0],   // face pink
            2 | 3 => [0.93, 0.68, 0.60, 1.0], // hands pink
            _ => [0.15, 0.15, 0.17, 1.0],   // pants + boots dark
        },
        1 => match part_idx { // snake: head green, spine segments alternate
            0 => [0.45, 0.72, 0.40, 1.0],
            _ => if part_idx % 2 == 0 { [0.30, 0.60, 0.34, 1.0] } else { [0.38, 0.66, 0.40, 1.0] },
        },
        2 => match part_idx { // roach: chitin body, darker legs
            0 => [0.34, 0.30, 0.26, 1.0],
            1 => [0.42, 0.38, 0.33, 1.0],
            _ => [0.24, 0.22, 0.20, 1.0],
        },
        3 => match part_idx { // zerg: purple body, amber claws, darker legs
            0 => [0.42, 0.34, 0.62, 1.0],
            1 => [0.50, 0.42, 0.70, 1.0],
            2 | 3 => [0.60, 0.55, 0.34, 1.0],
            6 => [0.50, 0.42, 0.70, 1.0], // tail
            4 | 5 => [0.34, 0.28, 0.48, 1.0],
            _ => [0.50, 0.42, 0.70, 1.0],
        },
        _ => match part_idx { // chuzhoy: glossy near-black body, grey tubes
            0 => [0.16, 0.17, 0.19, 1.0],
            1 => [0.22, 0.22, 0.26, 1.0],
            2 | 3 => [0.18, 0.19, 0.22, 1.0],
            _ => [0.30, 0.28, 0.34, 1.0],
        },
    }
}

fn kind_base_orient(kind: usize) -> [f32; 3] {
    // [yaw, pitch, roll] spawn poses so kinds already face/pose differently before any key.
    match kind { 0 => [0.6, 0.05, 0.0], 1 => [1.4, 0.0, 0.02], 2 => [0.2, -0.12, 0.0], 3 => [2.0, 0.05, -0.05], _ => [2.9, 0.0, 0.04] }
}

/// Deterministic per-node phase (keeps neighbours out of sync; rig/anim tables do the rest).
fn node_phase(node_x: usize, node_z: usize) -> f32 { (node_x as f32) * 0.37 + (node_z as f32) * 0.61 }

fn kind_from_node(node_x: usize, node_z: usize) -> usize { (node_x + node_z) % KIND_COUNT }

fn part_local(kind: usize, part_idx: usize, geo: PartGeo, time: f32, phase: f32, orient: [f32; 3]) -> Mat4 {
    let parts_len = rig_parts(kind).len();
    let a = anim_param(kind, part_idx, parts_len);
    // Snake spine keeps the progressive wave; human/roach/zerg/chuzhoy use per-kind amp/speed/axis.
    let swing = if a.per_part > 0.0 {
        (time * a.speed + phase + (part_idx as f32) * a.per_part).sin()
    } else {
        (time * a.speed + phase).sin()
    };
    // Arms/legs oppose per kind: human arm_r & legs flip sign; roach legs alternate by part_idx.
    let sign = match kind {
        0 if part_idx == 3 || part_idx >= 4 => -1.0,
        2 if part_idx >= 2 && part_idx % 2 == 1 => -1.0,
        3 if part_idx == 3 => -1.0,
        _ => 1.0,
    };
    let rot = match a.axis {
        0 => Mat4::from_rotation_y(sign * a.amp * swing),
        1 => Mat4::from_rotation_z(sign * a.amp * swing),
        _ => Mat4::from_rotation_x(sign * a.amp * swing),
    };
    Mat4::from_translation(geo.pivot) * rot * Mat4::from_translation(geo.offset) * Mat4::from_scale(Vec3::new(geo.hx, geo.hy, geo.hz))
}

/// Actor world transform: node placement * per-kind orientation (yaw/pitch/roll of THAT kind)
/// * animated part local frame (per-kind rig + anim semantics). Selection tint is colour-only.
fn actor_transform(node_x: usize, node_z: usize, time: f32, phase: f32, kind: usize, orient: [f32; 3]) -> Mat4 {
    let px = (node_x as f32) * SPACING - ((ACTORS_N - 1) as f32) * SPACING * 0.5;
    let pz = (node_z as f32) * SPACING - ((ACTORS_N - 1) as f32) * SPACING * 0.5;
    Mat4::from_translation(Vec3::new(px, 0.0, pz)) * Mat4::from_rotation_y(orient[0]) * Mat4::from_rotation_x(orient[1]) * Mat4::from_rotation_z(orient[2])
}

fn make_ground_scene(
    tile_meshes: &[Handle; TILE_KINDS],
    mat: Handle,
    version: u64,
    instances: &mut Vec<RenderInstance>,
) -> RenderScene {
    instances.clear();
    for tz in 0..GROUND_N {
        for tx in 0..GROUND_N {
            let kind = (tx + tz) % TILE_KINDS;
            instances.push(RenderInstance {
                instance_id: (tz * GROUND_N + tx) as u32 + 1, // 1..=1_000_000, never 0 → pickable
                instance_version: 1, // ground: version 1 forever (E-lite gate — never re-synced after first)
                mesh_handle: tile_meshes[kind],
                transform: Mat4::from_translation(Vec3::new(tx as f32 - 499.5, 0.0, tz as f32 - 499.5)),
                material: MaterialRef { handle: mat, override_: None },
                skinning: None,
                color: tile_color(kind),
                visible: true,
            });
        }
    }
    RenderScene { version, instances: std::mem::take(instances) }
}

fn make_actors_scene(
    kind_parts: &[Vec<Handle>], // kind_parts[kind][part] mesh handle
    mat: Handle,
    orient: &[[f32; 3]; KIND_COUNT],
    selected: usize,
    time: f32,
    version: u64,
    instances: &mut Vec<RenderInstance>,
) -> RenderScene {
    instances.clear();
    for z in 0..ACTORS_N {
        for x in 0..ACTORS_N {
            let kind = kind_from_node(x, z);
            let phase = node_phase(x, z);
            let base_id = ACTOR_ID_BASE + ((z * ACTORS_N + x) * K_MAX) as u32; // +part → unique ids
            let parts = rig_parts(kind);
            let role = (x + z) % 2; // human kind: node role → medic (0) white coat / electrician (1) blue jacket
            let tint = if kind == selected { 1.55 } else { 1.0 }; // selected kind reads brighter
            for (part_idx, geo) in parts.iter().copied().enumerate() {
                let orient_k = orient[kind];
                let pc = part_color(kind, part_idx, role);
                instances.push(RenderInstance {
                    instance_id: base_id + part_idx as u32 + 1,
                    instance_version: version, // actors: bumped each throttled sync (animation/dirty)
                    mesh_handle: kind_parts[kind][part_idx],
                    transform: actor_transform(x, z, time, phase, kind, orient_k) * part_local(kind, part_idx, geo, time, phase, orient_k),
                    material: MaterialRef { handle: mat, override_: None },
                    skinning: None,
                    color: [pc[0] * tint, pc[1] * tint, pc[2] * tint, 1.0],
                    visible: true,
                });
            }
        }
    }
    RenderScene { version, instances: std::mem::take(instances) }
}

/// Decode: 1..=1_000_000 → ground tile; ACTOR_ID_BASE+1.. → (kind name, node x/z, part name).
fn decode_pick(id: u32) -> String {
    if id == 0 { return "background".into(); }
    if id <= 1_000_000 {
        let k = (id - 1) as usize;
        format!("ground tile ({}, {}) kind {}", k % GROUND_N, k / GROUND_N, (k % GROUND_N + k / GROUND_N) % TILE_KINDS)
    } else {
        let k = (id - ACTOR_ID_BASE - 1) as usize; // k = node*K_MAX + part
        let node = k / K_MAX;
        let part = k % K_MAX;
        let x = node % ACTORS_N;
        let z = node / ACTORS_N;
        let kind = kind_from_node(x, z);
        let name = rig_parts(kind).get(part).map(|g| g.name).unwrap_or("—");
        format!("actor kind '{kind_name}' node ({x},{z}) part '{name}'", kind_name = KIND_NAMES[kind])
    }
}

fn orbit_pos(az: f32, el: f32, r: f32) -> Vec3 {
    Vec3::new(r * el.cos() * az.sin(), r * el.sin(), r * el.cos() * az.cos())
}

fn main() {
    env_logger::init();
    let event_loop = EventLoop::new().expect("event loop");
    let window = Arc::new(WindowBuilder::new().with_title("game_engine: 1M tiles + 5 mixed actor rigs (variant 3) — 1..5 sel kind, arrows/R-F turn SEL").with_inner_size(winit::dpi::LogicalSize::new(800.0, 600.0)).build(&event_loop).expect("build window"));

    let mut engine = pollster::block_on(TacticalRenderEngine::new(window.clone())).expect("create engine");
    let mut arena = Arena::<()>::new();
    let mat = arena.insert(());

    let tile_meshes: [Handle; TILE_KINDS] = [
        arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()),
        arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()),
    ];
    for (i, h) in tile_meshes.iter().enumerate() {
        engine.register_mesh(*h, quad_xz(0.92 + 0.02 * i as f32)).expect("register tile mesh");
    }
    engine.register_material(mat, &white_material()).expect("register material");

    // Actor rig meshes: kind_parts[kind][part] — one box per part geometry (mesh cache keeps 1 upload each).
    let mut kind_parts: Vec<Vec<Handle>> = Vec::with_capacity(KIND_COUNT);
    for kind in 0..KIND_COUNT {
        let parts = rig_parts(kind);
        let handles: Vec<Handle> = (0..parts.len()).map(|_| arena.insert(())).collect();
        for (part_idx, h) in handles.iter().enumerate() {
            let geo = parts[part_idx];
            engine.register_mesh(*h, box_mesh(geo.hx, geo.hy, geo.hz)).expect("register actor part mesh");
        }
        kind_parts.push(handles);
    }

    let mut cursor = (400u32, 300u32);
    let mut orient: [[f32; 3]; KIND_COUNT] = [kind_base_orient(0), kind_base_orient(1), kind_base_orient(2), kind_base_orient(3), kind_base_orient(4)];
    let mut selected: usize = 0;
    let mut cam_az: f32 = 0.0;
    let mut cam_el: f32 = 0.7854;
    let mut cam_r: f32 = 990.0;
    // Camera move speed scale (numpad controls this): process_keyboard multiplies by its internal
    // speed (10.0 default), so per-press distance = 10*move_scale. camera.rs untouched (speed field
    // private; the existing pattern already passes a fixed 0.016 "dt" here).
    let mut move_scale: f32 = 0.016;
    let start = std::time::Instant::now();

    let mut ground_buf: Vec<RenderInstance> = Vec::with_capacity(GROUND_N * GROUND_N);
    let mut actors_buf: Vec<RenderInstance> = Vec::with_capacity(ACTORS_N * ACTORS_N * K_MAX);
    let mut dirty = false;
    let mut last_sync_time = 0.0f32;
    let sync_period = 1.0 / SYNC_HZ;

    engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r));
    engine.camera_mut().look_at(Vec3::ZERO);

    // Ground: version 1 FOREVER — hash + ~96 MB upload once at startup, then early-return.
    let ground_scene = make_ground_scene(&tile_meshes, mat, 1, &mut ground_buf);
    engine.sync_render_ground(&ground_scene).expect("sync ground");
    let mut actors_scene = make_actors_scene(&kind_parts, mat, &orient, selected, 0.0, 1, &mut actors_buf);
    engine.sync_render_actors(&actors_scene).expect("sync actors");
    last_sync_time = start.elapsed().as_secs_f32();

    println!(
        "Window: {}×{} flat tiles ({}) + 100×100 MIXED rigs (human/snake/roach/zerg/chuzhoy, kind=(x+z)%5, ~{} actor instances). \
         1..5 select kind (tints brighter), arrows yaw/pitch SELECTED kind, R/F roll selected, T reset kinds. \
         Camera W/S/A/D/Q/Z move · J/L orbit · U/O tilt · Numpad +/−/0 move speed. Click decodes tile/(kind,node,part). Escape closes.",
        GROUND_N, GROUND_N, GROUND_N * GROUND_N, ACTORS_N * ACTORS_N * K_MAX,
    );

    let _ = event_loop.run(move |event, elwt| {
        elwt.set_control_flow(ControlFlow::Poll);
        match event {
            Event::WindowEvent { event: WindowEvent::CursorMoved { position, .. }, .. } => cursor = (position.x as u32, position.y as u32),
            Event::WindowEvent { event: WindowEvent::MouseInput { button: MouseButton::Left, state: ElementState::Pressed, .. }, .. } => {
                match engine.pick(cursor.0, cursor.1) {
                    Some(id) => println!("pick({}, {}) = Some({id}) → {}", cursor.0, cursor.1, decode_pick(id)),
                    None => println!("pick({}, {}) = None (background)", cursor.0, cursor.1),
                }
            }
            Event::WindowEvent { event: WindowEvent::KeyboardInput { event: ke, .. }, .. } if ke.state == ElementState::Pressed => {
                let step = 0.08;
                match ke.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => elwt.exit(),
                    PhysicalKey::Code(KeyCode::ArrowLeft)  => { orient[selected][0] += step; dirty = true; }
                    PhysicalKey::Code(KeyCode::ArrowRight) => { orient[selected][0] -= step; dirty = true; }
                    PhysicalKey::Code(KeyCode::ArrowUp)    => { orient[selected][1] += step; dirty = true; }
                    PhysicalKey::Code(KeyCode::ArrowDown)  => { orient[selected][1] -= step; dirty = true; }
                    PhysicalKey::Code(KeyCode::KeyR)       => { orient[selected][2] += step; dirty = true; }
                    PhysicalKey::Code(KeyCode::KeyF)       => { orient[selected][2] -= step; dirty = true; }
                    PhysicalKey::Code(KeyCode::KeyT)       => { for (k, o) in orient.iter_mut().enumerate() { *o = kind_base_orient(k); } dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit1) => { selected = 0; dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit2) => { selected = 1; dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit3) => { selected = 2; dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit4) => { selected = 3; dirty = true; }
                    PhysicalKey::Code(KeyCode::Digit5) => { selected = 4; dirty = true; }
                    // Numpad movement speed: + faster / - slower (clamped) / 0 reset to 0.016.
                    PhysicalKey::Code(KeyCode::NumpadAdd) => {
                        move_scale *= 1.6;
                        move_scale = move_scale.min(2.0);
                        println!("[cam] move scale {:.4} (numpad +)", move_scale);
                    }
                    PhysicalKey::Code(KeyCode::NumpadSubtract) => {
                        move_scale *= 0.6;
                        move_scale = move_scale.max(0.002);
                        println!("[cam] move scale {:.4} (numpad -)", move_scale);
                    }
                    PhysicalKey::Code(KeyCode::Numpad0) => {
                        move_scale = 0.016;
                        println!("[cam] move scale reset {:.4} (numpad 0)", move_scale);
                    }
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
                    PhysicalKey::Code(_) => {}
                    _ => {}
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),
            Event::AboutToWait => {
                // Animated kinds bump the actors content hash every throttled sync (per-kind
                // rig+anim semantics differ mathematically); ground version stays 1 → its manager
                // early-returns, ground buffers never re-upload. Key changes (orient/selection)
                // set dirty → one extra actors resync.
                let now = start.elapsed().as_secs_f32();
                if dirty || (now - last_sync_time) >= sync_period {
                    let ver = 1u64.wrapping_add((now * 45.0) as u64);
                    actors_scene = make_actors_scene(&kind_parts, mat, &orient, selected, now, ver, &mut actors_buf);
                    if let Err(e) = engine.sync_render_actors(&actors_scene) {
                        eprintln!("[ERR] sync_render_actors: {e:#}");
                    }
                    last_sync_time = now;
                    dirty = false;
                }
                if let Err(e) = engine.render_frame() {
                    eprintln!("[ERR] render_frame: {e:#}");
                }
                window.request_redraw();
            }
            _ => {}
        }
    });
}