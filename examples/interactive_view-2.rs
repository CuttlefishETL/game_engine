//! Interactive windowed example (variant 3): 1 000Г—1 000 ground tiles + 100Г—100 multi-part
//! animated actors in ONE RenderScene / ONE engine вЂ” deliberately the known-stress config.
//!
//! Run with:
//!     cargo run --release --example interactive_view-2
//!
//! Ground = flat XZ quads (NOT 3D boxes), 1 000 000 tiles, 10 tile kinds by `(tx+tz)%10`
//! (10 genuinely different quad sizes), per-instance colour. Actors = the variant-2 humans
//! (6 rigid meshes each, pivot-animation, no skinning) placed at tile centres of a 100Г—100
//! sub-grid (spacing 10). Everything is one `RenderScene` в†’ one static instance manager, so
//! the animated actors bump the whole-scene content version every sync and the 1M ground
//! tiles get re-hashed and re-uploaded too. This is the "find out when it fails" build:
//! expect ~102 MB instance-buffer write + 1.06M-instance hash per sync at ~45 Hz and see
//! what the adapter does. TRACE_GPU=1 shows the 16 groups (10Г— ground 100k + 6Г— actors 10k).
//!
//! Arrow keys yaw/pitch the actors; left-click decodes pick (tile vs actor+part); Escape closes.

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

const GROUND_N: usize = 1000;      // tiles per side в†’ 1 000 000 tiles
const TILE_KINDS: usize = 10;      // distinct tile meshes (sizes 0.92..1.10)
const ACTORS_N: usize = 100;       // actors per side в†’ 10 000 actors
const SPACING: f32 = 10.0;         // actor spacing (= tile size), actors sit on tile centres
const K: usize = 6;                // parts per actor: torso, head, arm_l, arm_r, leg_l, leg_r
/// Re-sync cadence for animated content. At 1M + 60k instances the full content hash +
/// instance-buffer re-upload per frame is exactly the stress we want to observe; throttling
/// keeps the event loop responsive enough to see the failure mode instead of hard-stalling.
const SYNC_HZ: f32 = 45.0;

/// Flat XZ quad, NOT a box: 4 verts at y=0, normal up, 2 triangles.
fn quad_xz(size: f32) -> RawMesh {
    let s = size * 0.5;
    let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 1.0, 0.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
    let vertices = vec![
        v([-s, 0.0, -s]), // 0
        v([ s, 0.0, -s]), // 1
        v([ s, 0.0,  s]), // 2
        v([-s, 0.0,  s]), // 3
    ];
    RawMesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material_ids: vec![] }
}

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

/// Tile colour per kind (10 distinct).
fn tile_color(kind: usize) -> [f32; 4] {
    match kind % TILE_KINDS {
        0 => [0.55, 0.62, 0.50, 1.0],
        1 => [0.62, 0.55, 0.50, 1.0],
        2 => [0.50, 0.58, 0.66, 1.0],
        3 => [0.66, 0.52, 0.62, 1.0],
        4 => [0.52, 0.66, 0.52, 1.0],
        5 => [0.60, 0.55, 0.42, 1.0],
        6 => [0.48, 0.60, 0.68, 1.0],
        7 => [0.64, 0.48, 0.48, 1.0],
        8 => [0.50, 0.64, 0.58, 1.0],
        _ => [0.58, 0.58, 0.58, 1.0],
    }
}

/// Part layout: (name, pivot from actor origin, local offset from pivot, half-extents, colour).
fn part_spec(which: usize) -> (&'static str, Vec3, Vec3, Vec3, [f32; 4]) {
    match which {
        0 => ("torso", Vec3::new( 0.0,  0.00, 0.0), Vec3::new( 0.0,  0.00, 0.0), Vec3::new(0.46, 0.62, 0.30), [0.85, 0.55, 0.45, 1.0]),
        1 => ("head",  Vec3::new( 0.0,  0.72, 0.0), Vec3::new( 0.0,  0.28, 0.0), Vec3::new(0.26, 0.26, 0.26), [0.92, 0.86, 0.76, 1.0]),
        2 => ("arm_l", Vec3::new(-0.62, 0.66, 0.0), Vec3::new( 0.0, -0.42, 0.0), Vec3::new(0.14, 0.44, 0.14), [0.70, 0.72, 0.90, 1.0]),
        3 => ("arm_r", Vec3::new( 0.62, 0.66, 0.0), Vec3::new( 0.0, -0.42, 0.0), Vec3::new(0.14, 0.44, 0.14), [0.70, 0.72, 0.90, 1.0]),
        4 => ("leg_l", Vec3::new(-0.26,-0.74, 0.0), Vec3::new( 0.0, -0.52, 0.0), Vec3::new(0.16, 0.52, 0.16), [0.55, 0.62, 0.90, 1.0]),
        _ => ("leg_r", Vec3::new( 0.26,-0.74, 0.0), Vec3::new( 0.0, -0.52, 0.0), Vec3::new(0.16, 0.52, 0.16), [0.55, 0.62, 0.90, 1.0]),
    }
}

/// Per-part animated rotation in its own pivot space. Torso is rigid (identity).
fn part_rotation(which: usize, time: f32, phase: f32) -> Mat4 {
    let swing = (time * 1.7 + phase).sin();
    match which {
        0 => Mat4::IDENTITY,
        1 => Mat4::from_rotation_y(0.35 * swing),
        2 => Mat4::from_rotation_z( 0.60 * swing),
        3 => Mat4::from_rotation_z(-0.60 * swing),
        4 => Mat4::from_rotation_z(-0.35 * (swing + 0.4)),
        _ => Mat4::from_rotation_z( 0.35 * (swing + 0.4)),
    }
}

/// Local part transform: T(pivot) * R(time) * T(offset) * S(scale).
fn part_local(which: usize, time: f32, phase: f32) -> Mat4 {
    let (_name, pivot, offset, scale, _color) = part_spec(which);
    Mat4::from_translation(pivot) * part_rotation(which, time, phase) * Mat4::from_translation(offset) * Mat4::from_scale(scale)
}

/// Actor world transform: tile-centre placement * whole-actor orientation * animated part frame.
fn actor_transform(node_x: usize, node_z: usize, yaw: f32, pitch: f32, time: f32, phase: f32, which: usize) -> Mat4 {
    let px = (node_x as f32) * SPACING - ((ACTORS_N - 1) as f32) * SPACING * 0.5;
    let pz = (node_z as f32) * SPACING - ((ACTORS_N - 1) as f32) * SPACING * 0.5;
    Mat4::from_translation(Vec3::new(px, 0.0, pz)) * Mat4::from_rotation_y(yaw) * Mat4::from_rotation_x(pitch) * part_local(which, time, phase)
}

/// Camera orbit (no camera-file edit): spherical position around look-at target ZERO.
/// az = bearing around Y, el = elevation above horizon, r = distance. Public set_position +
/// look_at do the rest; `process_keyboard` (W/S/A/D/Q/Z) still translates the eye directly.
fn orbit_pos(az: f32, el: f32, r: f32) -> Vec3 {
    Vec3::new(r * el.cos() * az.sin(), r * el.sin(), r * el.cos() * az.cos())
}

fn node_phase(node_x: usize, node_z: usize) -> f32 { (node_x as f32) * 0.37 + (node_z as f32) * 0.61 }

fn make_ground_scene(
    tile_meshes: &[Handle; TILE_KINDS],
    mat: Handle,
    version: u64,
    instances: &mut Vec<RenderInstance>,
) -> RenderScene {
    // Ground batch: version 1 FOREVER вЂ” sync_render_ground early-returns on stable version, so the
    // 1M tiles are hashed + uploaded ONCE at startup and never re-touched while the ground sits
    // still. Reuse the allocation across calls (only the first call matters in this example).
    instances.clear();
    for tz in 0..GROUND_N {
        for tx in 0..GROUND_N {
            let kind = (tx + tz) % TILE_KINDS;
            instances.push(RenderInstance {
                instance_id: (tz * GROUND_N + tx) as u32 + 1, instance_version: 1, // 1..=1_000_000, never 0 в†’ pickable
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
    actor_meshes: &[Handle; K],
    mat: Handle,
    yaw: f32,
    pitch: f32,
    time: f32,
    version: u64,
    instances: &mut Vec<RenderInstance>,
) -> RenderScene {
    // Actors batch (skinning: None в†’ actors static manager, its own version gate). Animation
    // bumps `version` every throttled sync в†’ only this 60k list is re-hashed/re-uploaded.
    instances.clear();
    for z in 0..ACTORS_N {
        for x in 0..ACTORS_N {
            let phase = node_phase(x, z);
            let base_id = 1_000_000u32 + ((z * ACTORS_N + x) * K) as u32; // +part в†’ 1_000_001..=1_060_000
            for which in 0..K {
                let (_name, _pivot, _offset, _scale, color) = part_spec(which);
                instances.push(RenderInstance {
                    instance_id: base_id + which as u32 + 1,
                    instance_version: version,
                    mesh_handle: actor_meshes[which],
                    transform: actor_transform(x, z, yaw, pitch, time, phase, which),
                    material: MaterialRef { handle: mat, override_: None },
                    skinning: None,
                    color,
                    visible: true,
                });
            }
        }
    }
    RenderScene { version, instances: std::mem::take(instances) }
}

/// Decode a picked instance id: ground (tile x/z/kind) or actor (node x/z/part).
fn decode_pick(id: u32) -> String {
    if id == 0 { return "background".into(); }
    if id <= 1_000_000 {
        let k = (id - 1) as usize;
        let tx = k % GROUND_N;
        let tz = k / GROUND_N;
        format!("ground tile ({}, {}) kind {}", tx, tz, (tx + tz) % TILE_KINDS)
    } else {
        let k = (id - 1_000_001) as usize;
        let node = k / K;
        let which = k % K;
        let (name, _, _, _, _) = part_spec(which);
        format!("actor node ({}, {}) part '{}'", node % ACTORS_N, node / ACTORS_N, name)
    }
}

fn main() {
    env_logger::init();

    let event_loop = EventLoop::new().expect("event loop");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title("game_engine: 1M tiles + 100Г—100 actors (stress) вЂ” arrows yaw/pitch, click picks tile/actor")
            .with_inner_size(winit::dpi::LogicalSize::new(800.0, 600.0))
            .build(&event_loop).expect("build window"),
    );

    let mut engine = pollster::block_on(TacticalRenderEngine::new(window.clone())).expect("create engine");

    let mut arena = Arena::<()>::new();
    let mat = arena.insert(());
    let tile_meshes: [Handle; TILE_KINDS] = [
        arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()),
        arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()), arena.insert(()),
    ];
    let actor_meshes: [Handle; K] = [
        arena.insert(()), arena.insert(()), arena.insert(()),
        arena.insert(()), arena.insert(()), arena.insert(()),
    ];
    // Ground: 10 FLAT XZ quads, sizes 0.92..1.10 (genuinely different meshes, not 3D boxes).
    for (i, h) in tile_meshes.iter().enumerate() {
        engine.register_mesh(*h, quad_xz(0.92 + 0.02 * i as f32)).expect("register tile mesh");
    }
    // Actors: 6 separate meshes per part (arms/legs stretched boxes, head/torso cubes).
    engine.register_mesh(actor_meshes[0], box_mesh(0.46, 0.62, 0.30)).expect("register torso");
    engine.register_mesh(actor_meshes[1], box_mesh(0.26, 0.26, 0.26)).expect("register head");
    engine.register_mesh(actor_meshes[2], box_mesh(0.14, 0.44, 0.14)).expect("register arm_l");
    engine.register_mesh(actor_meshes[3], box_mesh(0.14, 0.44, 0.14)).expect("register arm_r");
    engine.register_mesh(actor_meshes[4], box_mesh(0.16, 0.52, 0.16)).expect("register leg_l");
    engine.register_mesh(actor_meshes[5], box_mesh(0.16, 0.52, 0.16)).expect("register leg_r");
    engine.register_material(mat, &white_material()).expect("register material");

    let mut cursor = (400u32, 300u32);
    let mut yaw: f32 = 0.6;
    let mut pitch: f32 = 0.5;
    // Camera orbit state (example-side; camera.rs untouched вЂ” public set_position + look_at).
    let mut cam_az: f32 = 0.0;      // bearing around Y (orbit left/right: J/L)
    let mut cam_el: f32 = 0.7854;   // elevation ~45В° (orbit up/down: U/O, clamped)
    let mut cam_r: f32 = 990.0;     // distance (forward/back already W/S via process_keyboard)
    let start = std::time::Instant::now();
    let mut ground_buf: Vec<RenderInstance> = Vec::with_capacity(GROUND_N * GROUND_N);
    let mut actors_buf: Vec<RenderInstance> = Vec::with_capacity(ACTORS_N * ACTORS_N * K);
    let mut dirty = false;           // arrow-key edit forces next actors sync
    let mut last_sync_time = 0.0f32; // throttled actors-sync clock (see SYNC_HZ)
    let sync_period = 1.0 / SYNC_HZ;

    // Closer top-down-ish orbit: rв‰€990 at 45В° в†’ eye в‰€ (0,700,700); the В±499.5 field fills
    // most of the frustum instead of one invisible pixel-per-tile at rв‰€1450. W/S/A/D/Q/Z move
    // the eye; J/L orbit the bearing, U/O tilt elevation; arrows keep yaw/pitching the ACTORS.
    engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r));
    engine.camera_mut().look_at(Vec3::ZERO);

    let mut ver: u64 = 1;
    // Ground: version 1 FOREVER. sync_render_ground hashes + uploads 1M tiles exactly once at
    // startup; every later call early-returns on the stable version (no re-hash, no upload).
    let ground_scene = make_ground_scene(&tile_meshes, mat, 1, &mut ground_buf);
    engine.sync_render_ground(&ground_scene).expect("sync ground");
    // Actors: their own version + their own manager; animated transform bumps `ver` each sync.
    let mut actors_scene = make_actors_scene(&actor_meshes, mat, yaw, pitch, 0.0, ver, &mut actors_buf);
    engine.sync_render_actors(&actors_scene).expect("sync actors");
    last_sync_time = start.elapsed().as_secs_f32();

    println!(
        "Window open: {}Г—{} tiles ({}) + {}Г—{}Г—{} actor instances ({}) = {} total. \
         Camera: W/S forward/back В· A/D strafe В· Q/Z up/down В· J/L orbit left/right В· U/O tilt up/down. \
         Arrows yaw/pitch the ACTORS; click decodes tile/actor; Escape closes. TRACE_GPU=1 shows 16 groups.",
        GROUND_N, GROUND_N, GROUND_N * GROUND_N, ACTORS_N, ACTORS_N, K, ACTORS_N * ACTORS_N * K,
        GROUND_N * GROUND_N + ACTORS_N * ACTORS_N * K,
    );

    let mut step = 5.0;

    let _ = event_loop.run(move |event, elwt| {
        elwt.set_control_flow(ControlFlow::Poll);

        match event {
            Event::WindowEvent { event: WindowEvent::CursorMoved { position, .. }, .. } => {
                cursor = (position.x as u32, position.y as u32);
            }
            Event::WindowEvent { event: WindowEvent::MouseInput { button: MouseButton::Left, state: ElementState::Pressed, .. }, .. } => {
                let hit = engine.pick(cursor.0, cursor.1);
                match hit {
                    Some(id) => println!("pick({}, {}) = Some({id}) в†’ {}", cursor.0, cursor.1, decode_pick(id)),
                    None => println!("pick({}, {}) = None (background)", cursor.0, cursor.1),
                }
            }
            Event::WindowEvent { event: WindowEvent::KeyboardInput { event: ke, .. }, .. } => {
                if ke.state == ElementState::Pressed {
                    match ke.physical_key {
                        PhysicalKey::Code(KeyCode::Numpad0) => { step = 5.0; }
                        PhysicalKey::Code(KeyCode::Numpad1) => { step = 10.0; }
                        PhysicalKey::Code(KeyCode::Numpad2) => { step = 20.0; }
                        PhysicalKey::Code(KeyCode::Numpad3) => { step = 40.0; }
                        PhysicalKey::Code(KeyCode::Numpad4) => { step = 80.0; }
                        PhysicalKey::Code(KeyCode::Numpad5) => { step = 160.0; }
                        PhysicalKey::Code(KeyCode::Numpad6) => { step = 320.0; }
                        PhysicalKey::Code(KeyCode::Numpad7) => { step = 740.0; }
                        PhysicalKey::Code(KeyCode::Numpad8) => { step = 1480.0; }
                        PhysicalKey::Code(KeyCode::Numpad9) => { step = 2960.0; }

                        PhysicalKey::Code(KeyCode::Escape) => elwt.exit(),
                        PhysicalKey::Code(KeyCode::ArrowLeft)  => { yaw   -= step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowRight) => { yaw   += step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowUp)    => { pitch -= step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowDown)  => { pitch += step; dirty = true; }
                        // Camera (example orbit via public Camera API; W/S/A/D/Q/Z keep translating
                        // the eye via process_keyboard). Need `pressed` so holds repeat smoothly.
                        PhysicalKey::Code(KeyCode::KeyJ) => { cam_az += 0.09; engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                        PhysicalKey::Code(KeyCode::KeyL) => { cam_az -= 0.09; engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                        PhysicalKey::Code(KeyCode::KeyU) => { cam_el = (cam_el + 0.07).min(1.4); engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                        PhysicalKey::Code(KeyCode::KeyO) => { cam_el = (cam_el - 0.07).max(0.05); engine.camera_mut().set_position(orbit_pos(cam_az, cam_el, cam_r)); engine.camera_mut().look_at(Vec3::ZERO); }
                        
                        /*
                        PhysicalKey::Code(KeyCode::KeyW) => { engine.camera_mut().process_keyboard(KeyCode::KeyW, true, 0.016); }
                        PhysicalKey::Code(KeyCode::KeyS) => { engine.camera_mut().process_keyboard(KeyCode::KeyS, true, 0.016); }
                        PhysicalKey::Code(KeyCode::KeyA) => { engine.camera_mut().process_keyboard(KeyCode::KeyA, true, 0.016); }
                        PhysicalKey::Code(KeyCode::KeyD) => { engine.camera_mut().process_keyboard(KeyCode::KeyD, true, 0.016); }
                        PhysicalKey::Code(KeyCode::KeyQ) => { engine.camera_mut().process_keyboard(KeyCode::KeyQ, true, 0.016); }
                        PhysicalKey::Code(KeyCode::KeyZ) => { engine.camera_mut().process_keyboard(KeyCode::KeyZ, true, 0.016); }
                        */
                                                PhysicalKey::Code(KeyCode::KeyW) => { engine.camera_mut().process_keyboard(KeyCode::KeyW, true, step); }
                        PhysicalKey::Code(KeyCode::KeyS) => { engine.camera_mut().process_keyboard(KeyCode::KeyS, true, step); }
                        PhysicalKey::Code(KeyCode::KeyA) => { engine.camera_mut().process_keyboard(KeyCode::KeyA, true, step); }
                        PhysicalKey::Code(KeyCode::KeyD) => { engine.camera_mut().process_keyboard(KeyCode::KeyD, true, step); }
                        PhysicalKey::Code(KeyCode::KeyQ) => { engine.camera_mut().process_keyboard(KeyCode::KeyQ, true, step); }
                        PhysicalKey::Code(KeyCode::KeyZ) => { engine.camera_mut().process_keyboard(KeyCode::KeyZ, true, step); }

                        PhysicalKey::Code(_) => {}
                        _ => {}
                    }
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),
            Event::AboutToWait => {
                // Phase E-lite split: actors version bumps each throttled sync (animation), ground
                // version stays 1 forever в†’ ground manager early-returns (no re-hash, no upload);
                // only the 60k actors manager re-hashes + re-uploads its ~5.7 MB. This is the
                // deliberate stress result check: 1M static tiles drawn every frame, ~0 CPU on
                // ground; actors cost = today's smooth 60k case (+draw 16 groups, GPU-side cheap).
                let now = start.elapsed().as_secs_f32();
                if dirty || (now - last_sync_time) >= sync_period {
                    ver += 1;
                    actors_scene = make_actors_scene(&actor_meshes, mat, yaw, pitch, now, ver, &mut actors_buf);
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

