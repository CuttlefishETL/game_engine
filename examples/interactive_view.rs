//! Interactive windowed example: real on-screen render + click-to-pick.
//!
//! Run with:
//!     cargo run --example interactive_view
//!
//! A window opens with a 100Г—100 grid of cubes (nodes of a lattice in the X/Z plane,
//! centered at origin, spacing 1.0, node scale 0.35). Arrow keys yaw/pitch the whole grid
//! (version bump в†’ resync). Click anywhere: the console prints the picked instance id
//! (1..=10000, or None for cleared background). Overlapping cubes resolve via the real
//! depth/stencil path, so a click reports the front-most cube per pixel.

use std::sync::Arc;

use game_engine::{RenderEngine, RenderInstance, RenderScene, MaterialRef, Handle, Vertex, RawMesh, RawMaterial, TacticalRenderEngine};
use glam::{Mat4, Vec3};
use winit::{
    event::{ElementState, Event, MouseButton, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::WindowBuilder,
};

fn cube_raw_1() -> RawMesh {
    // Robust "square" vertex layout: 5 verts (center + 4 corners) and a triangle FAN (4
    // triangles). Even if the backend mysteriously drops one triangle of every quad, the
    // remaining 3 of 4 still fill a solid square on screen вЂ” so what the user sees is
    // unambiguous: square = draw path + indices + raster OK; the dropped-tri mystery (if
    // any) is diagnosed separately instead of blocking the whole render from being visible.
    let c = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 0.0, 1.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
    let half = 0.1f32;
    RawMesh {
        vertices: vec![
            c([0.0, 0.0, 0.0]),                    // 0 center
            c([-half, -half, 0.0]),                // 1 bottom-left
            c([half, -half, 0.0]),                 // 2 bottom-right
            c([half, half, 0.0]),                  // 3 top-right
            c([-half, half, 0.0]),                 // 4 top-left
        ],
        indices: vec![0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1],
        material_ids: vec![],
    }
}

fn cube_raw() -> RawMesh {
    let v = |p: [f32; 3], n: [f32; 3]| Vertex {
        position: p, normal: n, tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4],
    };
    let h = 0.5f32;
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0., 0., 1.],  [[-h,-h, h],[ h,-h, h],[ h, h, h],[-h, h, h]]),
        ([0., 0., -1.], [[ h,-h,-h],[-h,-h,-h],[-h, h,-h],[ h, h,-h]]),
        ([1., 0., 0.],  [[ h,-h, h],[ h,-h,-h],[ h, h,-h],[ h, h, h]]),
        ([-1., 0., 0.], [[-h,-h,-h],[-h,-h, h],[-h, h, h],[-h, h,-h]]),
        ([0., 1., 0.],  [[-h, h, h],[ h, h, h],[ h, h,-h],[-h, h,-h]]),
        ([0., -1., 0.], [[-h,-h,-h],[ h,-h,-h],[ h,-h, h],[-h,-h, h]]),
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

fn material(name: &str, color: [f32; 4]) -> RawMaterial {
    RawMaterial { name: name.into(), base_color_factor: color, metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true, texture_handle: None }
}

fn make_scene_1(mesh: Handle, red: Handle) -> RenderScene {
    RenderScene {
        version: 1,
        instances: vec![
            // ONE square: fan quad (5 verts, 12 idx = 4 tris) centered at origin, no extra scale
            // (half extent 2.2 world units; visible half-height at dist 22/fov45 в‰€ 9.1 в†’ ~quarter screen).
            RenderInstance { instance_id: 1, instance_version: 1, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(0.0, 0.0, -2.0)) * Mat4::from_scale(Vec3::splat(4.0)), material: MaterialRef { handle: red, override_: None }, skinning: None, color: [1.0, 0.15, 0.15, 1.0], visible: true },
        ],
    }
}

const GRID_N: usize = 100;
const GRID_SPACING: f32 = 1.0;
const GRID_HALF: f32 = (GRID_N - 1) as f32 * GRID_SPACING * 0.5;
const NODE_SCALE: f32 = 0.35;

fn make_scene(mesh: Handle, red: Handle, yaw: f32, pitch: f32, version: u64) -> RenderScene {
    // Common orientation/scale for every node; translation only differs per grid point.
    let rot = Mat4::from_rotation_y(yaw) * Mat4::from_rotation_x(pitch) * Mat4::from_scale(Vec3::splat(NODE_SCALE));
    let mut instances = Vec::with_capacity(GRID_N * GRID_N);
    for z in 0..GRID_N {
        for x in 0..GRID_N {
            let px = (x as f32) * GRID_SPACING - GRID_HALF;
            let pz = (z as f32) * GRID_SPACING - GRID_HALF;
            let row_t = z as f32 / (GRID_N - 1) as f32;
            instances.push(RenderInstance {
                // 1..=10000, never 0 в†’ every node is pickable.
                instance_id: (z * GRID_N + x) as u32 + 1,
                instance_version: 1,
                mesh_handle: mesh,
                transform: Mat4::from_translation(Vec3::new(px, 0.0, pz)) * rot,
                material: MaterialRef { handle: red, override_: None },
                skinning: None,
                color: [0.15 + row_t * 0.7, 0.35, 0.9 - row_t * 0.55, 1.0],
                visible: true,
            });
        }
    }
    RenderScene { version: version as _, instances }
}

fn main() {
    env_logger::init();
    // GPU-trace gate: when TRACE_GPU=1 the lib prints mesh registration, scene-sync partition,
    // per draw-call (static/animated) vertex/index/instance counts and pick-buffer texel
    // readback to stderr. Run the example with `TRACE_GPU=1 cargo run --example interactive_view`.
    //let mut arena = thunderdome::Arena::<()>::new();

    let event_loop = EventLoop::new().expect("event loop");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title("game_engine: click to pick (id printed to console)")
            .with_inner_size(winit::dpi::LogicalSize::new(800.0, 600.0))
            .build(&event_loop).expect("build window"),
    );

    let mut engine = pollster::block_on(TacticalRenderEngine::new(window.clone())).expect("create engine");

    let mut arena = thunderdome::Arena::<()>::new();
    let mesh = arena.insert(());
    let red = arena.insert(());

    engine.register_mesh(mesh, cube_raw()).expect("register mesh");
    engine.register_material(red, &material("red", [1.0, 0.2, 0.2, 1.0])).expect("register red");

     let mut cursor = (400u32, 300u32);
    let mut yaw: f32 = 0.6;
    let mut pitch: f32 = 0.5;
    // Grid 100Г—100 spans В±49.5 in X/Z; raise the camera so the whole lattice fits the frustum.
    let _dist: f32 = 22.0;
    let _center = Vec3::ZERO;

    let mut ver: u64 = 1;
    let mut dirty = false;
    let mut scene = make_scene(mesh, red, yaw, pitch, ver);

    engine.sync_render_scene(&scene).expect("sync scene");
    // Top-down vantage over the whole 100Г—100 grid (0..99 nodes, spacing 1.0).
    engine.camera_mut().set_position(Vec3::new(0.0, 95.0, 95.0));
    engine.camera_mut().look_at(Vec3::ZERO);

    println!("Window open: 100Г—100 cube grid (X/Z plane, spacing 1.0, node scale 0.35). Arrow keys yaw/pitch the grid (version bump в†’ resync). Left-click prints pick lines; Escape closes.");

  
    let diag_counter = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));

    let _ = event_loop.run(move |event, elwt| {
        elwt.set_control_flow(ControlFlow::Poll);

        match event {
            Event::WindowEvent { event: WindowEvent::CursorMoved { position, .. }, .. } => {
                cursor = (position.x as u32, position.y as u32);
            }
            Event::WindowEvent { event: WindowEvent::MouseInput { button: MouseButton::Left, state: ElementState::Pressed, .. }, .. } => {
                let hit = engine.pick(cursor.0, cursor.1);
                println!("pick({}, {}) = {:?}", cursor.0, cursor.1, hit);
            }
            Event::WindowEvent { event: WindowEvent::KeyboardInput { event: ke, .. }, .. } => {
                if ke.state == ElementState::Pressed {
                    let step = 1.0;
                    match ke.physical_key {
                        PhysicalKey::Code(KeyCode::Escape) => elwt.exit(),
                        
                        /*
                        PhysicalKey::Code(KeyCode::ArrowLeft) => {}
                        PhysicalKey::Code(KeyCode::ArrowRight) => {}
                        PhysicalKey::Code(KeyCode::ArrowUp) => {}
                        PhysicalKey::Code(KeyCode::ArrowDown) => {}
 */
                        PhysicalKey::Code(KeyCode::ArrowLeft)  => { yaw   -= step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowRight) => { yaw   += step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowUp)    => { pitch -= step; dirty = true; }
                        PhysicalKey::Code(KeyCode::ArrowDown)  => { pitch += step; dirty = true; }


                        PhysicalKey::Code(KeyCode::KeyQ) => { /* zoom out handled by dist change below */ }
                        PhysicalKey::Code(key) => engine.camera_mut().process_keyboard(key, true, 0.016),
                        _ => {}
                    }
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),
            Event::AboutToWait => {
                if dirty {
                    ver += 1;
                    scene = make_scene(mesh, red, yaw, pitch, ver);
                    dirty = false;
                    if let Err(e) = engine.sync_render_scene(&scene) {
                        eprintln!("[ERR] sync_render_scene: {e:#}");
                    }
                }
                if let Err(e) = engine.render_frame() {
                    eprintln!("[ERR] render_frame: {e:#}");
                }
                let n = diag_counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if n % 60 == 0 {
                    let px = engine.read_pixel(400, 300);
                    eprintln!("[DIAG] frame={n} read_pixel(400,300)={:?}", px);
                }
                window.request_redraw();
            }
            _ => {}
        }
    });
}



