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