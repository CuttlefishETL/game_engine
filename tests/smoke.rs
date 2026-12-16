
use game_engine::{RenderScene, RenderInstance, MaterialRef};
use glam::Mat4;

#[test]
fn empty_scene_render_frame_ok() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64));
    let scene = RenderScene { version: 1, instances: vec![] };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
}
