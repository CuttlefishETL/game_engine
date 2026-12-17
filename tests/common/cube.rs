use game_engine::{RawMesh, Vertex, RawMaterial, Handle};

/// Solid unit cube centered at origin (half-extent 1.0), 8 verts + 36 indices (6 faces, 2 tris).
pub fn cube_raw() -> RawMesh {
    let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 1.0, 0.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
    let (x, y, z) = (1.0f32, 1.0f32, 1.0f32);
    RawMesh {
        vertices: vec![
            v([-x, -y, -z]), v([x, -y, -z]), v([x, y, -z]), v([-x, y, -z]),
            v([-x, -y, z]), v([x, -y, z]), v([x, y, z]), v([-x, y, z]),
        ],
        // back(-z), front(+z), left, right, bottom, top (CCW from outside)
        indices: vec![
            0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6, 0, 4, 5, 0, 5, 1, 1, 5, 6, 1, 6, 2, 2, 6, 7, 2, 7, 3, 3, 7, 4, 3, 4, 0,
        ],
        material_ids: vec![],
    }
}

/// Tiny quad kept for headless pick-path parity checks (triangle-count agnostic).
pub fn unit_quad() -> RawMesh {
    let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 0.0, 1.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
    RawMesh {
        vertices: vec![v([-1.0, -1.0, 0.0]), v([1.0, -1.0, 0.0]), v([1.0, 1.0, 0.0]), v([-1.0, 1.0, 0.0])],
        indices: vec![0, 1, 2, 0, 2, 3], material_ids: vec![],
    }
}
// Two-joint skeleton + one translation channel for skinned/animated render path coverage.
pub fn raw_skeleton_two_joint() -> game_engine::RawSkeleton {
    game_engine::RawSkeleton {
        bone_count: 2,
        joint_parents: vec![None, Some(0)],
        inverse_bind_matrices: vec![glam::Mat4::IDENTITY, glam::Mat4::IDENTITY],
        joint_order: vec![0, 1],
        node_to_index: [(0usize, 0usize), (1usize, 1usize)].into_iter().collect(),
        bone_name_to_index: std::collections::HashMap::new(),
    }
}

pub fn raw_animation_one_channel() -> game_engine::RawAnimation {
    game_engine::RawAnimation {
        name: "clip".into(),
        duration: 1.0,
        channels: vec![game_engine::AnimationChannel {
            node_index: 1,
            node_name: None,
            sampler: game_engine::AnimationSampler {
                input_times: vec![0.0, 1.0],
                output_values: vec![vec![0.0, 0.0, 0.0], vec![1.0, 0.0, 0.0]],
                interpolation: gltf::animation::Interpolation::Linear,
                path: gltf::animation::Property::Translation,
            },
        }],
    }
}

pub fn setup_cube_assets(engine: &mut dyn game_engine::RenderEngine) -> (game_engine::Handle, game_engine::Handle) {
    let mut arena = thunderdome::Arena::<()>::new();
    let mesh = arena.insert(());
    let mat = arena.insert(());
    let _ = engine.register_mesh(mesh, cube_raw());
    let _ = engine.register_material(mat, &RawMaterial { name: "red".into(), base_color_factor: [1.0, 0.15, 0.15, 1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true, texture_handle: None });
    (mesh, mat)
}
