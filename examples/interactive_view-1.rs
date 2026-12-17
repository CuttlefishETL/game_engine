//! Interactive windowed example (variant 2): multi-part rigid actor on the static path, no skinning.
//!
//! Run with:
//!     cargo run --example interactive_view-1
//!
//! An actor = a human made of several SEPARATE meshes (torso / head / two arms / two legs),
//! each its own `RenderInstance` with `skinning: None`. Parts are not skinned: the head "mesh"
//! simply rotates relative to the torso "mesh" at a pivot point (the neck), arms/legs swing at
//! shoulder/hip pivots. Animation = per-part transform composition on the CPU every frame, which
//! is exactly the "what changes per-frame vs on-change" split: the static path already versions
//! instance buffers by content hash, so an animated actor bumps the hash with its transform each
//! frame while a static actor costs nothing.
//!
//! Arrow keys yaw/pitch the whole actor; a per-node phase keeps neighbouring humans out of sync.
//! Left-click prints the picked instance id decoded to (node, part). Escape closes.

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

const GRID_N: usize = 100;         // nodes per side of the lattice (100Г—100Г—K = 60000 instances)
const SPACING: f32 = 1.2;          // distance between neighbouring actor origins
const K: usize = 6;                // parts per actor: torso, head, arm_l, arm_r, leg_l, leg_r
/// Re-sync cadence for animated content. The static path versions instance buffers by content
/// hash, so a per-part transform animation would otherwise hash 60000 instances AND upload
/// 6Г— ~960KB to the queue every frame at ~60 Hz. Rendering itself keeps running every frame;
/// only (hash + upload) work is throttled to this rate. Arrow-key edits force a sync next frame.
const SYNC_HZ: f32 = 45.0;

fn box_mesh(hx: f32, hy: f32, hz: f32) -> RawMesh {
    let v = |p: [f32; 3], n: [f32; 3]| Vertex {
        position: p, normal: n, tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4],
    };
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0],  [[-hx,-hy, hz],[ hx,-hy, hz],[ hx, hy, hz],[-hx, hy, hz]]),
        ([0.0, 0.0,-1.0],  [[ hx,-hy,-hz],[-hx,-hy,-hz],[-hx, hy,-hz],[ hx, hy,-hz]]),
        ([1.0, 0.0, 0.0],  [[ hx,-hy, hz],[ hx,-hy,-hz],[ hx, hy,-hz],[ hx, hy, hz]]),
        ([-1.0, 0.0, 0.0], [[-hx,-hy,-hz],[-hx,-hy, hz],[-hx, hy, hz],[-hx, hy,-hz]]),
        ([0.0, 1.0, 0.0],  [[-hx, hy, hz],[ hx, hy, hz],[ hx, hy,-hz],[-hx, hy,-hz]]),
        ([0.0,-1.0, 0.0],  [[-hx,-hy,-hz],[ hx,-hy,-hz],[ hx,-hy, hz],[-hx,-hy, hz]]),
    ];
    let mut vertices = Vec::with_capacity(24);
    let mut indices: Vec<u32> = Vec::with_capacity(36);
    for (n, corners) in faces {
        let base = vertices.len() as u32;
        for c in corners { vertices.push(v(c, n)); }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    RawMesh { vertices, indices, material_ids: vec![] }
}

fn white_material() -> RawMaterial {
    RawMaterial { name: "white".into(), base_color_factor: [1.0, 1.0, 1.0, 1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true, texture_handle: None }
}

/// Part layout: (name, pivot from actor origin, local offset from pivot, half-extents, color).
fn part_spec(which: usize) -> (&'static str, Vec3, Vec3, Vec3, [f32; 4]) {
    match which {
        0 => ("torso",  Vec3::new( 0.0,  0.00, 0.0), Vec3::new( 0.0,  0.00, 0.0), Vec3::new(0.46, 0.62, 0.30), [0.85, 0.55, 0.45, 1.0]),
        1 => ("head",   Vec3::new( 0.0,  0.72, 0.0), Vec3::new( 0.0,  0.28, 0.0), Vec3::new(0.26, 0.26, 0.26), [0.92, 0.86, 0.76, 1.0]),
        2 => ("arm_l",  Vec3::new(-0.62, 0.66, 0.0), Vec3::new( 0.0, -0.42, 0.0), Vec3::new(0.14, 0.44, 0.14), [0.70, 0.72, 0.90, 1.0]),
        3 => ("arm_r",  Vec3::new( 0.62, 0.66, 0.0), Vec3::new( 0.0, -0.42, 0.0), Vec3::new(0.14, 0.44, 0.14), [0.70, 0.72, 0.90, 1.0]),
        4 => ("leg_l",  Vec3::new(-0.26,-0.74, 0.0), Vec3::new( 0.0, -0.52, 0.0), Vec3::new(0.16, 0.52, 0.16), [0.55, 0.62, 0.90, 1.0]),
        _ => ("leg_r",  Vec3::new( 0.26,-0.74, 0.0), Vec3::new( 0.0, -0.52, 0.0), Vec3::new(0.16, 0.52, 0.16), [0.55, 0.62, 0.90, 1.0]),
    }
}

/// Per-part animated rotation in its own pivot space. Torso is rigid (identity).
fn part_rotation(which: usize, time: f32, phase: f32) -> Mat4 {
    let swing = (time * 1.7 + phase).sin();
    match which {
        0 => Mat4::IDENTITY,
        1 => Mat4::from_rotation_y(0.35 * swing),                       // head nods/yaws at the neck
        2 => Mat4::from_rotation_z( 0.60 * swing),                      // arm_l swings forward-back at shoulder
        3 => Mat4::from_rotation_z(-0.60 * swing),                      // arm_r opposite phase
        4 => Mat4::from_rotation_z(-0.35 * (swing + 0.4)),              // leg_l walks in counter-phase to arms
        _ => Mat4::from_rotation_z( 0.35 * (swing + 0.4)),              // leg_r
    }
}

/// Local part transform: T(pivot) * R(time) * T(offset) * S(scale) вЂ” "rotates at the pivot point".
fn part_local(which: usize, time: f32, phase: f32) -> Mat4 {
    let (_name, pivot, offset, scale, _color) = part_spec(which);
    Mat4::from_translation(pivot) * part_rotation(which, time, phase) * Mat4::from_translation(offset) * Mat4::from_scale(scale)
}

/// Actor world transform: node placement * whole-actor orientation * animated part local frame.
fn actor_transform(node_x: usize, node_z: usize, yaw: f32, pitch: f32, time: f32, phase: f32, which: usize) -> Mat4 {
    let px = (node_x as f32) * SPACING - ((GRID_N - 1) as f32) * SPACING * 0.5;
    let pz = (node_z as f32) * SPACING - ((GRID_N - 1) as f32) * SPACING * 0.5;
    Mat4::from_translation(Vec3::new(px, 0.0, pz)) * Mat4::from_rotation_y(yaw) * Mat4::from_rotation_x(pitch) * part_local(which, time, phase)
}

/// Per-node phase so neighbouring humans move out of sync.
fn node_phase(node_x: usize, node_z: usize) -> f32 { (node_x as f32) * 0.37 + (node_z as f32) * 0.61 }

fn make_scene(
    meshes: &[Handle; K], mat: Handle, yaw: f32, pitch: f32, time: f32, version: u64,
    instances: &mut Vec<RenderInstance>,
) -> RenderScene {
    // Reuse the buffer across syncs: 60000 RenderInstance allocations per frame was a visible
    // chunk of the "extremely slow" report. `take` donates the allocation back to the scene.
    instances.clear();
    for z in 0..GRID_N {
        for x in 0..GRID_N {
            let phase = node_phase(x, z);
            let base_id = ((z * GRID_N + x) * K) as u32; // +part below в†’ ids 1..=GRID_N*GRID_N*K
            for which in 0..K {
                let (_name, _pivot, _offset, _scale, color) = part_spec(which);
                instances.push(RenderInstance {
                    instance_id: base_id + which as u32 + 1,
                    instance_version: 1,
                    mesh_handle: meshes[which],
                    transform: actor_transform(x, z, yaw, pitch, time, phase, which),
                    material: MaterialRef { handle: mat, override_: None },
                    skinning: None, // rigid parts вЂ” no skeleton/bone path on purpose
                    color,
                    visible: true,
                });
            }
        }
    }
    RenderScene { version, instances: std::mem::take(instances) }
}
fn decode_pick(id: u32) -> (usize, usize, &'static str) {
    let k = (id - 1) as usize;
    let node = k / K;
    let which = k % K;
    let (name, _, _, _, _) = part_spec(which);
    (node % GRID_N, node / GRID_N, name)
}

fn main() {
    env_logger::init();

    let event_loop = EventLoop::new().expect("event loop");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title("game_engine: multi-part rigid actors (variant 2) вЂ” arrows yaw/pitch, click picks node+part")
            .with_inner_size(winit::dpi::LogicalSize::new(800.0, 600.0))
            .build(&event_loop).expect("build window"),
    );

    let mut engine = pollster::block_on(TacticalRenderEngine::new(window.clone())).expect("create engine");

    let mut arena = Arena::<()>::new();
    let mat = arena.insert(());
    let meshes: [Handle; K] = [
        arena.insert(()), arena.insert(()), arena.insert(()),
        arena.insert(()), arena.insert(()), arena.insert(()),
    ];
    // Variant 2: SEPARATE meshes per part (arms/legs are stretched boxes, head/torso cubes).
    engine.register_mesh(meshes[0], box_mesh(0.46, 0.62, 0.30)).expect("register torso");
    engine.register_mesh(meshes[1], box_mesh(0.26, 0.26, 0.26)).expect("register head");
    engine.register_mesh(meshes[2], box_mesh(0.14, 0.44, 0.14)).expect("register arm_l");
    engine.register_mesh(meshes[3], box_mesh(0.14, 0.44, 0.14)).expect("register arm_r");
    engine.register_mesh(meshes[4], box_mesh(0.16, 0.52, 0.16)).expect("register leg_l");
    engine.register_mesh(meshes[5], box_mesh(0.16, 0.52, 0.16)).expect("register leg_r");
    engine.register_material(mat, &white_material()).expect("register material");

    let mut cursor = (400u32, 300u32);
    let mut yaw: f32 = 0.6;
    let mut pitch: f32 = 0.5;
    let start = std::time::Instant::now();
    let mut scene_buf: Vec<RenderInstance> = Vec::with_capacity(GRID_N * GRID_N * K); // reused across syncs
    let mut dirty = false;           // arrow-key edit forces next-frame sync
    let mut last_sync_time = 0.0f32; // throttled sync clock (see SYNC_HZ)
    let sync_period = 1.0 / SYNC_HZ;

    // Top-down vantage so the whole 100Г—100 actor field fits the frustum.
    engine.camera_mut().set_position(Vec3::new(0.0, 18.0, 18.0));
    engine.camera_mut().look_at(Vec3::ZERO);

    let mut ver: u64 = 1;
    let mut scene = make_scene(&meshes, mat, yaw, pitch, 0.0, ver, &mut scene_buf);
    engine.sync_render_scene(&scene).expect("sync scene");
    last_sync_time = start.elapsed().as_secs_f32();

    println!("Window open: {GRID_N}x{GRID_N} actors, {K} rigid meshes each ({} instances). Arrow keys yaw/pitch the field; left-click decodes pick to (node, part); Escape closes.", GRID_N * GRID_N * K);

    let _ = event_loop.run(move |event, elwt| {
        elwt.set_control_flow(ControlFlow::Poll);

        match event {
            Event::WindowEvent { event: WindowEvent::CursorMoved { position, .. }, .. } => {
                cursor = (position.x as u32, position.y as u32);
            }
            Event::WindowEvent { event: WindowEvent::MouseInput { button: MouseButton::Left, state: ElementState::Pressed, .. }, .. } => {
                let hit = engine.pick(cursor.0, cursor.1);
                match hit {
                    Some(id) => {
                        let (nx, nz, part) = decode_pick(id);
                        println!("pick({}, {}) = Some({id}) в†’ node ({nx},{nz}), part '{part}'", cursor.0, cursor.1);
                    }
                    None => println!("pick({}, {}) = None (background)", cursor.0, cursor.1),
                }
            }
            Event::WindowEvent { event: WindowEvent::KeyboardInput { event: ke, .. }, .. } => {
                if ke.state == ElementState::Pressed {
                    let step = 0.08;
                    match ke.physical_key {
                        PhysicalKey::Code(KeyCode::Escape) => elwt.exit(),
                        PhysicalKey::Code(KeyCode::ArrowLeft)  => { yaw   -= step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowRight) => { yaw   += step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowUp)    => { pitch -= step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowDown)  => { pitch += step; dirty = true; }
                        PhysicalKey::Code(key) => engine.camera_mut().process_keyboard(key, true, 0.016),
                        _ => {}
                    }
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),
            Event::AboutToWait => {
                // Animation = per-part transform rebuilt over time. The content hash of the scene
                // changes because transforms move в†’ the static path bumps its version automatically.
                // We do NOT sync every frame: hashing 60000 instances + 6Г— ~960KB upload is the
                // "extremely slow" report. Render keeps drawing the last synced buffers each frame.
                let now = start.elapsed().as_secs_f32();
                if dirty || (now - last_sync_time) >= sync_period {
                    ver += 1;
                    scene = make_scene(&meshes, mat, yaw, pitch, now, ver, &mut scene_buf);
                    if let Err(e) = engine.sync_render_scene(&scene) {
                        eprintln!("[ERR] sync_render_scene: {e:#}");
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

