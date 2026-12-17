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

fn make_scene(mesh: Handle, red: Handle, green: Handle, blue: Handle, cyan: Handle) -> RenderScene {
    RenderScene {
        version: 1,
        instances: vec![
            // Big red back quad covering the center area, drawn first (id 1).
            RenderInstance { instance_id: 1, mesh_handle: mesh, transform: Mat4::from_scale(Vec3::splat(6.0)), material: MaterialRef { handle: red, override_: None }, skinning: None, color: [1.0, 0.15, 0.15, 1.0], visible: true },
            // Green front quad, clearly in front (z -1.8), big inset over the red (id 2).
            RenderInstance { instance_id: 2, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(0.0, 0.0, -1.8)) * Mat4::from_scale(Vec3::splat(3.6)), material: MaterialRef { handle: green, override_: None }, skinning: None, color: [0.15, 1.0, 0.25, 1.0], visible: true },
            // Blue quad right and nearer (id 3) — separate big square.
            RenderInstance { instance_id: 3, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(3.6, 0.0, -1.0)) * Mat4::from_scale(Vec3::splat(2.8)), material: MaterialRef { handle: blue, override_: None }, skinning: None, color: [0.15, 0.35, 1.0, 1.0], visible: true },
            // Cyan center marker, nearest (z -2.2), smallest — "always hit" center dot so a
            // click exactly at screen center always resolves an id (id 4).
            RenderInstance { instance_id: 4, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(0.0, 0.0, -2.2)) * Mat4::from_scale(Vec3::splat(1.0)), material: MaterialRef { handle: cyan, override_: None }, skinning: None, color: [0.1, 0.9, 1.0, 1.0], visible: true },
        ],
    }
}

fn main() {
    env_logger::init();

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
    let green = arena.insert(());
    let blue = arena.insert(());
    let cyan = arena.insert(());

    engine.register_mesh(mesh, quad_raw()).expect("register mesh");
    engine.register_material(red, &material("red", [1.0, 0.2, 0.2, 1.0])).expect("register red");
    engine.register_material(green, &material("green", [0.2, 1.0, 0.3, 1.0])).expect("register green");
    engine.register_material(blue, &material("blue", [0.2, 0.4, 1.0, 1.0])).expect("register blue");
    engine.register_material(cyan, &material("cyan", [0.1, 0.9, 1.0, 1.0])).expect("register cyan");

    let scene = make_scene(mesh, red, green, blue, cyan);
    engine.sync_render_scene(&scene).expect("sync scene");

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
