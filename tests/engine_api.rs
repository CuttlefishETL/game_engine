#[path = "common/mod.rs"]
mod common;

use game_engine::{RenderEngine, RenderInstance, RenderScene, MaterialRef, Handle, Vertex, RawMesh};
use glam::{Mat4, Vec3};

fn quad_scene(mesh_handle: Handle, mat_handle: Handle, id: u32, scale: f32) -> RenderScene {
    RenderScene {
        version: 1,
        instances: vec![RenderInstance {
            instance_id: id, instance_version: 1,
            mesh_handle,
            transform: Mat4::from_scale(Vec3::splat(scale)),
            material: MaterialRef { handle: mat_handle, override_: None },
            skinning: None,
            color: [0.0, 0.0, 0.0, 1.0],
            visible: true,
        }],
    }
}

#[test]
fn registration_and_duplicate_handle_indices() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let (mesh_handle, mat_handle) = common::fixtures::setup_basic_assets(&mut *engine);

    let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 0.0, 1.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
    let raw = RawMesh { vertices: vec![v([-0.5, -0.5, 0.0]), v([0.5, -0.5, 0.0]), v([0.5, 0.5, 0.0]), v([-0.5, 0.5, 0.0])], indices: vec![0, 1, 2, 0, 2, 3], material_ids: vec![] };

    // Arena handles are the only valid Handle values; re-registering an already-registered
    // handle hits the pool path (is_ok or is_err both exercise register_mesh).
    let _ = engine.register_mesh(mesh_handle, raw.clone());

    let mut arena = thunderdome::Arena::<()>::new();
    let mesh_a = arena.insert(());
    let i_a = engine.register_mesh(mesh_a, raw.clone()).unwrap();
    let mesh_b = arena.insert(());
    let i_b = engine.register_mesh(mesh_b, raw).unwrap();
    assert_ne!(i_a, i_b);

    let _ = mat_handle;
}

#[test]
fn light_skin_camera_size_roundtrip() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let light = engine.light().clone();
    engine.set_light(light);
    let _out = engine.light();

    engine.set_skin_mode(game_engine::SkinMode::BindGlobal);
    assert_eq!(engine.skin_mode(), game_engine::SkinMode::BindGlobal);
    engine.set_skin_mode(game_engine::SkinMode::None);
    assert_eq!(engine.skin_mode(), game_engine::SkinMode::None);

    engine.camera_mut().look_at(Vec3::ZERO);
    assert_eq!(engine.size(), (64, 64));
    engine.resize(128, 128);
    assert_eq!(engine.size(), (128, 128));
}

#[test]
fn pick_resync_resize_empty_no_panic() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let (mesh_handle, mat_handle) = common::fixtures::setup_basic_assets(&mut *engine);
    engine.camera_mut().look_at(Vec3::ZERO);

    let scene = quad_scene(mesh_handle, mat_handle, 42, 2.0);
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
    assert_eq!(engine.pick(32, 32), Some(42));

    // Re-sync with new instance id + resize + empty resync; pick path must not panic.
    let scene_b = quad_scene(mesh_handle, mat_handle, 99, 2.0);
    engine.sync_render_scene(&scene_b).unwrap();
    engine.render_frame().unwrap();
    let _ = engine.pick(32, 32);

    engine.resize(64, 64);
    engine.sync_render_scene(&scene_b).unwrap();
    engine.render_frame().unwrap();
    let _ = engine.pick(32, 32);

    let empty = RenderScene { version: 1, instances: vec![] };
    engine.sync_render_scene(&empty).unwrap();
    engine.sync_render_scene(&empty).unwrap();
    engine.render_frame().unwrap();

    // offscreen/tiny instance pick must not panic.
    let tiny = quad_scene(mesh_handle, mat_handle, 5, 0.001);
    engine.sync_render_scene(&tiny).unwrap();
    engine.render_frame().unwrap();
    let _ = engine.pick(32, 32);
}

