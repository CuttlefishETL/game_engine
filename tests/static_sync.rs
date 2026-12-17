#[path = "common/mod.rs"]
mod common;

use game_engine::{RenderScene, RenderInstance, MaterialRef};
use glam::{Mat4, Vec3};

#[test]
fn one_static_instance_renders_and_picks() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let (mesh_handle, mat_handle) = common::fixtures::setup_basic_assets(&mut *engine);
    engine.camera_mut().look_at(Vec3::ZERO);

    let scene = RenderScene {
        version: 1,
        instances: vec![RenderInstance {
            instance_id: 42, instance_version: 1,
            mesh_handle,
            transform: Mat4::from_scale(Vec3::splat(2.0)),
            material: MaterialRef { handle: mat_handle, override_: None },
            skinning: None,
            color: [0.0, 0.0, 0.0, 1.0],
            visible: true,
        }],
    };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();

    let hit = engine.pick(32, 32);
    assert_eq!(hit, Some(42));
}

