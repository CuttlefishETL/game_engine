use game_engine::TacticalRenderEngine;

pub async fn make_engine(w: u32, h: u32) -> anyhow::Result<Box<dyn game_engine::RenderEngine>> {
    Ok(Box::new(TacticalRenderEngine::new_headless(w, h).await?))
}

pub fn setup_basic_assets(engine: &mut dyn game_engine::RenderEngine) -> (usize, ()) {
    let mesh = engine.register_mesh(game_engine::Handle::from_bits(1).unwrap(), unit_quad()).unwrap();
    let mat = engine.register_material(game_engine::Handle::from_bits(2).unwrap(), &white_material()).unwrap();
    (mesh, mat)
}

fn unit_quad() -> game_engine::RawMesh {
    let v = |p: [f32; 3]| game_engine::Vertex {
        position: p,
        normal: [0.0, 0.0, 1.0],
        tex_coord: [0.0, 0.0],
        joints: [0; 4],
        weights: [0.0; 4],
    };
    game_engine::RawMesh {
        vertices: vec![
            v([-0.5, -0.5, 0.0]), v([0.5, -0.5, 0.0]),
            v([0.5, 0.5, 0.0]), v([-0.5, 0.5, 0.0]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        material_ids: vec![],
    }
}

fn white_material() -> game_engine::RawMaterial {
    game_engine::RawMaterial {
        name: "white".into(),
        base_color_factor: [1.0, 1.0, 1.0, 1.0],
        metallic_factor: 0.0,
        roughness_factor: 0.5,
        emissive_factor: [0.0; 3],
        double_sided: false, texture_handle: None,
    }
}


