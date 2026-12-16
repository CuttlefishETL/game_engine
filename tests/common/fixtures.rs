use game_engine::{RawMesh, RawMaterial, Vertex, Aabb};
use glam::Vec3;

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
            v([-0.5, -0.5, 0.0]), v([ 0.5, -0.5, 0.0]),
            v([ 0.5,  0.5, 0.0]), v([-0.5,  0.5, 0.0]),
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

pub fn simple_skeleton() -> RawSkeleton { /* 2 кости, identity inverse bind */ }
pub fn simple_animation() -> RawAnimation { /* 1 канал, translation 0→1 */ }