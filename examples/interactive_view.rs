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

fn make_scene(mesh: Handle, red: Handle, green: Handle, blue: Handle) -> RenderScene {
    RenderScene {
        version: 1,
        instances: vec![
            // Back quad: medium size, centered, drawn first (id 1). Visible red "canvas".
            RenderInstance { instance_id: 1, mesh_handle: mesh, transform: Mat4::from_scale(Vec3::splat(1.4)), material: MaterialRef { handle: red, override_: None }, skinning: None, color: [1.0, 0.15, 0.15, 1.0], visible: true },
            // Front quad: smaller, pulled 0.5 units toward camera so depth-LESS wins over the back
            // quad → a visible green square in the middle of the red one (id 2).
            RenderInstance { instance_id: 2, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(0.0, 0.0, -0.5)) * Mat4::from_scale(Vec3::splat(0.7)), material: MaterialRef { handle: green, override_: None }, skinning: None, color: [0.15, 1.0, 0.25, 1.0], visible: true },
            // Blue quad further right and nearer the camera (id 3) — clearly separate from the red.
            RenderInstance { instance_id: 3, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(1.6, 0.0, -0.3)) * Mat4::from_scale(Vec3::splat(0.7)), material: MaterialRef { handle: blue, override_: None }, skinning: None, color: [0.15, 0.35, 1.0, 1.0], visible: true },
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

    engine.register_mesh(mesh, quad_raw()).expect("register mesh");
    engine.register_material(red, &material("red", [1.0, 0.2, 0.2, 1.0])).expect("register red");
    engine.register_material(green, &material("green", [0.2, 1.0, 0.3, 1.0])).expect("register green");
    engine.register_material(blue, &material("blue", [0.2, 0.4, 1.0, 1.0])).expect("register blue");

    let scene = make_scene(mesh, red, green, blue);
    engine.sync_render_scene(&scene).expect("sync scene");
    engine.camera_mut().look_at(Vec3::ZERO);

    println!("Window open. Click a quad -> console prints Some(1|2|3); background -> None.");
    println!("Center = small FRONT (green, id 2); corners = big BACK (red, id 1); right = blue (id 3).");
    println!("Arrows/WASD move camera; Escape closes.");

    let mut cursor = (400u32, 300u32);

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
                    match ke.physical_key {
                        PhysicalKey::Code(KeyCode::Escape) => elwt.exit(),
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