//! Одноразовый runtime-гейт C.1: полный push-путь (sync_render_scene → render_frame → pick), headless.
//! Ожидаемо: прогон без паники/validation-ошибок wgpu; `C1_GATE_PICK` печатает Some/None (значение не важно —
//! сцена с dummy-мешем/без материалов, проверяется ПУТЬ, не результат).

use game_engine::{RenderEngine, TacticalRenderEngine, RenderScene, RenderInstance, MaterialRef, SkinningRef, Handle};
use glam::Mat4;

fn main() {
    if let Err(e) = pollster::block_on(run()) {
        eprintln!("C1_GATE_RUNTIME_ERROR={e}");
    }
}

async fn run() -> anyhow::Result<()> {
    let mut engine = TacticalRenderEngine::new_headless(64, 64).await?;

    let mut arena = thunderdome::Arena::<()>::new();
    let h: Handle = arena.insert(());

    // dummy-меш, чтобы статическому пути было куда резолвить mesh_index (slot 0)
    let mut raw_verts = vec![game_engine::RawMesh { vertices: vec![game_engine::Vertex {
        position: [0.0, 0.0, 0.0], normal: [0.0, 0.0, 1.0],
        tex_coord: [0.0, 0.0], joints: [0, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0],
    }], indices: vec![0u32], material_ids: vec![] }];
    let _mesh_idx = engine.register_mesh(h, raw_verts.pop().unwrap())?;

    let skin = SkinningRef { skeleton: h, clip: h, time: 0.0 };
    let mat_a = MaterialRef { handle: h, override_: None };
    let mat_b = MaterialRef { handle: h, override_: None };

    let scene = RenderScene {
        version: 1,
        instances: vec![
            RenderInstance { instance_id: 7, mesh_handle: h, transform: Mat4::IDENTITY, material: mat_a,
                skinning: Some(skin), color: [0.5, 0.5, 0.5, 1.0], visible: true },
            RenderInstance { instance_id: 42, mesh_handle: h, transform: Mat4::IDENTITY, material: mat_b,
                skinning: None, color: [0.2, 0.2, 0.2, 1.0], visible: true },
        ],
    };

    engine.sync_render_scene(&scene)?;
    engine.render_frame()?;
    let hit = engine.pick(32, 32);
    eprintln!("C1_GATE_PICK={:?}", hit);
    Ok(())
}