//! Interactive windowed example: real on-screen render + click-to-pick.
//!
//! Run with:
//!     cargo run --example interactive_view
//!
//! A window opens with three colored quads. Click anywhere: the console prints the picked
//! instance id (Some(1/2/3) or None for cleared background). Overlapping quads resolve via
//! the real depth/stencil path, so a click reports the front-most instance per pixel.

use std::sync::Arc;

use game_engine::{RenderEngine, RenderInstance, RenderScene, MaterialRef, Handle, Vertex, RawMesh, RawMaterial, TacticalRenderEngine};
use glam::{Mat4, Vec3};
use winit::{
    event::{ElementState, Event, MouseButton, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::WindowBuilder,
};

fn quad_raw() -> RawMesh {
    let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 0.0, 1.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
    RawMesh {
        vertices: vec![
            v([-0.5, -0.5, 0.0]), v([0.5, -0.5, 0.0]),
            v([0.5, 0.5, 0.0]), v([-0.5, 0.5, 0.0]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        material_ids: vec![],
    }
}

fn material(name: &str, color: [f32; 4]) -> RawMaterial {
    RawMaterial { name: name.into(), base_color_factor: color, metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true }
}

fn make_scene(mesh: Handle, red: Handle) -> RenderScene {
    RenderScene {
        version: 1,
        instances: vec![
            // ONE square: unit quad in the XY plane, scaled 6×, centered at origin, nearest (z -2).
            RenderInstance { instance_id: 1, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(0.0, 0.0, -2.0)) * Mat4::from_scale(Vec3::splat(6.0)), material: MaterialRef { handle: red, override_: None }, skinning: None, color: [1.0, 0.15, 0.15, 1.0], visible: true },
        ],
    }
}

fn main() {
    env_logger::init();
    // GPU-trace gate: when TRACE_GPU=1 the lib prints mesh registration, scene-sync partition,
    // per draw-call (static/animated) vertex/index/instance counts and pick-buffer texel
    // readback to stderr. Run the example with `TRACE_GPU=1 cargo run --example interactive_view`.
    let mut arena = thunderdome::Arena::<()>::new();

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

    engine.register_mesh(mesh, quad_raw()).expect("register mesh");
    engine.register_material(red, &material("red", [1.0, 0.2, 0.2, 1.0])).expect("register red");

    let scene = make_scene(mesh, red);
    engine.sync_render_scene(&scene).expect("sync scene");

    // Orbit state: yaw measured from +X in the camera's convention; yaw = -pi/2 makes the
    // initial "forward" point along -Z so eye = center - fwd*dist lands at (0, 0, +dist):
    // quads at world origin sit exactly at screen center. Arrow keys orbit around ZERO.
    let mut yaw: f32 = -1.57;
    let mut pitch: f32 = -0.05;
    let dist: f32 = 22.0;
    let center = Vec3::ZERO;

    // Initialize orbit: eye at distance 22 looking at center, yaw/pitch synced to camera state
    // so arrow keys start from the same pose the window first renders (no jump).
    let mut update_orbit = |engine: &mut TacticalRenderEngine| {
        let cp = pitch.clamp(-1.4, 1.4);
        let fwd = Vec3::new(cp.cos() * yaw.cos(), cp.sin(), cp.cos() * yaw.sin());
        let eye = center - fwd * dist;
        engine.camera_mut().set_position(eye);
        engine.camera_mut().look_at(center);
    };
    update_orbit(&mut engine);

    println!("Window open. Click a quad -> console prints Some(1|2|3|4); background -> None.");
    println!("Center cyan dot = id 4; green front square = id 2; red big back = id 1; right blue = id 3.");
    println!("Arrows orbit around center; WASD translates; Escape closes. dist=22 so quads ~half-screen.");

    let mut cursor = (400u32, 300u32);
    let mut yaw: f32 = -0.1;
    let mut pitch: f32 = 0.2;
    let _dist: f32 = 22.0;
    let _center = Vec3::ZERO;

    event_loop.run(move |event, elwt| {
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
                    let step = 0.08;
                    match ke.physical_key {
                        PhysicalKey::Code(KeyCode::Escape) => elwt.exit(),
                        PhysicalKey::Code(KeyCode::ArrowLeft) => { yaw -= step; update_orbit(&mut engine); }
                        PhysicalKey::Code(KeyCode::ArrowRight) => { yaw += step; update_orbit(&mut engine); }
                        PhysicalKey::Code(KeyCode::ArrowUp) => { pitch += step; update_orbit(&mut engine); }
                        PhysicalKey::Code(KeyCode::ArrowDown) => { pitch -= step; update_orbit(&mut engine); }
                        PhysicalKey::Code(KeyCode::KeyQ) => { /* zoom out handled by dist change below */ }
                        PhysicalKey::Code(key) => engine.camera_mut().process_keyboard(key, true, 0.016),
                        _ => {}
                    }
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),
            Event::AboutToWait => {
                let _ = engine.sync_render_scene(&scene);
                let _ = engine.render_frame();
                window.request_redraw();
            }
            _ => {}
        }
    });
}
