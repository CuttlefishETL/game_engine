use glam::{Mat4};
use std::collections::HashMap;
use gltf;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub view_proj: [[f32; 4]; 4],
    pub model: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BoneMatrices {
    pub matrices: [[[f32; 4]; 4]; 256],
}

#[derive(Debug, Clone)]
pub struct Material {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub emissive_factor: [f32; 3],
    pub double_sided: bool,
}

pub struct Primitive {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material: Option<Material>,
}

pub struct LoadedModel {
    pub primitives: Vec<Primitive>,

    pub bone_matrices: Vec<Mat4>,
    pub joint_names: Vec<String>,
    pub node_to_index: HashMap<usize, usize>,
    pub animations: Vec<Animation>,
    
    pub joint_parents: Vec<Option<usize>>,      // для джоинтов (индексы в bone_matrices)
    pub joint_order: Vec<usize>,                // топологический порядок джоинтов

    // Для всех узлов
    pub all_node_parents: HashMap<usize, Option<usize>>,
    pub all_node_order: Vec<usize>,              // топологический порядок всех узлов}
     pub max_node_index: usize, // максимальный индекс узла
}

pub struct Animation {
    pub name: String,
    pub channels: Vec<AnimationChannel>,
    pub duration: f32,
}

pub struct AnimationChannel {
    pub node_index: usize,
    pub sampler: AnimationSampler,
}

pub struct AnimationSampler {
    pub input_times: Vec<f32>,
    pub output_values: Vec<Vec<f32>>,
    pub interpolation: gltf::animation::Interpolation,
    pub path: gltf::animation::Property,
}



#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tex_coord: [f32; 2],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

/// Переопределение параметров материала для части актора.
/// Если поле `None`, используется значение из исходного материала.
#[derive(Debug, Clone, Default)]
pub struct MaterialOverride {
    pub base_color_factor: Option<[f32; 4]>,
    pub metallic_factor: Option<f32>,
    pub roughness_factor: Option<f32>,
    pub emissive_factor: Option<[f32; 3]>,
    pub double_sided: Option<bool>,
}


#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub min: glam::Vec3,
    pub max: glam::Vec3,
}

impl Aabb {
    pub fn from_vertices(vertices: &[Vertex]) -> Self {
        let mut min = glam::Vec3::splat(f32::INFINITY);
        let mut max = glam::Vec3::splat(f32::NEG_INFINITY);
        for v in vertices {
            let pos = glam::Vec3::from(v.position);
            min = min.min(pos);
            max = max.max(pos);
        }
        Self { min, max }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aabb_from_vertices_computes_min_max() {
        let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 0.0, 1.0], tex_coord: [0.0, 0.0], joints: [0; 4], weights: [0.0; 4] };
        let vertices = vec![v([1.0, 2.0, 3.0]), v([-1.0, -2.0, -3.0]), v([0.5, 0.5, 0.5])];
        let aabb = Aabb::from_vertices(&vertices);
        assert_eq!(aabb.min, glam::Vec3::new(-1.0, -2.0, -3.0));
        assert_eq!(aabb.max, glam::Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn aabb_from_empty_vertices_is_inf_splat() {
        let aabb = Aabb::from_vertices(&[]);
        assert!(aabb.min.x.is_infinite());
        assert!(aabb.max.x.is_infinite());
    }

    #[test]
    fn material_override_defaults_to_none() {
        let ov = MaterialOverride::default();
        assert!(ov.base_color_factor.is_none());
        assert!(ov.metallic_factor.is_none());
        assert!(ov.roughness_factor.is_none());
        assert!(ov.emissive_factor.is_none());
        assert!(ov.double_sided.is_none());
    }

    #[test]
    fn material_override_clone_preserves_values() {
        let mut ov = MaterialOverride::default();
        ov.metallic_factor = Some(0.42);
        ov.double_sided = Some(true);
        let ov2 = ov.clone();
        assert_eq!(ov2.metallic_factor, Some(0.42));
        assert_eq!(ov2.double_sided, Some(true));
    }
}
