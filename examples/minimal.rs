// examples/minimal.rs
//
//! Minimal headless example: render one quad, pick it, print the result.
//!
//! Run with:
//!     cargo run --example minimal
//!
//! Demonstrates the full public contract of the library:
//! 1. Headless engine creation (no winit window required)
//! 2. Push-registration of assets (mesh + material)
//! 3. Building a `RenderScene` from library primitives only
//! 4. `sync_render_scene` + `render_frame`
//! 5. GPU picking
//!
//! Note: no `Scene`, `Actor`, `Faction`, `Tilemap` вЂ” only `RenderScene` /
//! `RenderInstance` / `MaterialRef` / `SkinningRef`. Game-side knows its
//! own entities; the library knows only primitives.
//!
//! # Prerequisites (must be implemented before this example compiles)
//!
//! Library additions required from phases B and D:
//!
//! * `TacticalRenderEngine::new_headless(width, height) -> Result<Self>`
//!   (async) вЂ” creates device/queue without a winit surface, renders to an
//!   offscreen color texture, skips `frame.present()`.
//! * `Camera::look_at(target: Vec3)` вЂ” orients the camera at a world point:
//!   ```ignore
//!   pub fn look_at(&mut self, target: Vec3) {
//!       let dir = (target - self.position).normalize();
//!       self.pitch = dir.y.clamp(-1.0, 1.0).asin();
//!       self.yaw = dir.z.atan2(dir.x);
//!   }
//!   ```
//! * `RenderEngine` trait (object-safe) with:
//!   `register_mesh`, `register_material`, `register_skeleton`,
//!   `register_animation`, `sync_render_scene`, `render_frame`, `pick`,
//!   `resize`, `size`, `camera_mut`, `camera`, `set_light`, `light`,
//!   `set_skin_mode`, `skin_mode`.
//! * Re-exports from `game_engine`:
//!   `RenderEngine`, `TacticalRenderEngine`,
//!   `RenderScene`, `RenderInstance`, `MaterialRef`, `SkinningRef`,
//!   `RawMesh`, `RawMaterial`, `Vertex`, `Handle`.

use glam::{Mat4, Vec3};

use game_engine::{
    Handle, MaterialRef, RawMaterial, RawMesh, RenderEngine, RenderInstance, RenderScene,
    TacticalRenderEngine, Vertex,
};

fn main() -> anyhow::Result<()> {
    env_logger::init();
    pollster::block_on(run())
}

async fn run() -> anyhow::Result<()> {
    // -----------------------------------------------------------------------
    // 1. Headless engine: no window, offscreen render target (256x256).
    // -----------------------------------------------------------------------
    let mut engine: Box<dyn RenderEngine> =
        Box::new(TacticalRenderEngine::new_headless(256, 256).await?);

    // Default camera sits at (0, 2, 15) looking down +X. Aim it at origin
    // so the quad is centered on screen.
    engine.camera_mut().look_at(Vec3::ZERO);

    // -----------------------------------------------------------------------
    // 2. Push-register assets.
    //
    // Handles are `thunderdome::Index`. In real code they come from
    // `ResourceManager` (allocated by the asset loader). For the example we
    // use a throwaway arena вЂ” the values only need to be unique and stable.
    // -----------------------------------------------------------------------
    let mut arena = thunderdome::Arena::<()>::new();
    let mesh_handle: Handle = arena.insert(());
    let mat_handle: Handle = arena.insert(());

    engine.register_mesh(mesh_handle, unit_quad())?;
    engine.register_material(mat_handle, &white_material())?;

    // -----------------------------------------------------------------------
    // 3. Build a RenderScene from library primitives вЂ” nothing game-specific.
    // -----------------------------------------------------------------------
    let scene = RenderScene {
        version: 1,
        instances: vec![RenderInstance {
            instance_id: 42, instance_version: 1, // non-zero в†’ pickable
            mesh_handle,
            transform: Mat4::from_scale(Vec3::splat(2.0)), // 2Г—2 quad at origin
            material: MaterialRef {
                handle: mat_handle,
                override_: None,
            },
            skinning: None,
            color: [0.0, 0.0, 0.0, 1.0], // shadow = 0 в†’ fully lit
            visible: true,
        }],
    };

    // -----------------------------------------------------------------------
    // 4. Sync + render one frame.
    // -----------------------------------------------------------------------
    engine.sync_render_scene(&scene)?;
    engine.render_frame()?;

    // -----------------------------------------------------------------------
    // 5. GPU pick center of screen. Expected: instance id 42.
    // -----------------------------------------------------------------------
    let hit = engine.pick(128, 128);
    println!("pick(128, 128) = {hit:?}");
    assert_eq!(hit, Some(42), "quad should cover screen center");

    println!("OK");
    Ok(())
}

// ---------------------------------------------------------------------------
// Fixtures вЂ” in a real app these come from glTF / ResourceManager.
// ---------------------------------------------------------------------------

/// Unit quad in the XY plane, normal +Z.
fn unit_quad() -> RawMesh {
    let v = |p: [f32; 3]| Vertex {
        position: p,
        normal: [0.0, 0.0, 1.0],
        tex_coord: [0.0, 0.0],
        joints: [0; 4],
        weights: [0.0; 4],
    };
    RawMesh {
        vertices: vec![
            v([-0.5, -0.5, 0.0]),
            v([0.5, -0.5, 0.0]),
            v([0.5, 0.5, 0.0]),
            v([-0.5, 0.5, 0.0]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        material_ids: vec![],
    }
}

fn white_material() -> RawMaterial {
    RawMaterial {
        name: "white".into(),
        base_color_factor: [1.0, 1.0, 1.0, 1.0],
        metallic_factor: 0.0,
        roughness_factor: 0.5,
        emissive_factor: [0.0, 0.0, 0.0],
        double_sided: false, texture_handle: None,
    }
}



