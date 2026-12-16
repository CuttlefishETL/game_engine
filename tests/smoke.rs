#[path = "common/mod.rs"]
mod common;

use game_engine::{RenderScene, RenderInstance, MaterialRef, Handle, TacticalRenderEngine, RenderEngine};
use glam::Mat4;

#[test]
fn empty_scene_render_frame_ok() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let scene = RenderScene { version: 1, instances: vec![] };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
}
