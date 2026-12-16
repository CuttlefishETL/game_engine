use game_engine::{RawMesh, RawMaterial, Vertex};

pub fn setup_basic_assets(engine: &mut dyn game_engine::RenderEngine) -> (game_engine::Handle, game_engine::Handle) {
    let mut arena = thunderdome::Arena::<()>::new();
    let mesh_handle = arena.insert(());
    let mat_handle = arena.insert(());
    let _idx = engine.register_mesh(mesh_handle, unit_quad()).expect("register mesh");
    let _mat_idx = engine.register_material(mat_handle, &white_material()).expect("register material");
    (mesh_handle, mat_handle)
}

pub fn unit_quad() -> RawMesh {
    let v = |p: [f32; 3]| Vertex {
        position: p,
        normal: [0.0, 0.0, 1.0],
        tex_coord: [0.0, 0.0],
        joints: [0; 4],
        weights: [0.0; 4],
    };
    RawMesh {
        vertices: vec![
            v([-0.5, -0.5, 0.0]), v([0.5, -0.5, 0.0]),
            v([0.5, 0.5, 0.0]), v([-0.5, 0.5, 0.0]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        material_ids: vec![],
    }
}

pub fn white_material() -> RawMaterial {
    RawMaterial {
        name: "white".into(),
        base_color_factor: [1.0, 1.0, 1.0, 1.0],
        metallic_factor: 0.0,
        roughness_factor: 0.5,
        emissive_factor: [0.0; 3],
        double_sided: false,
    }
}
