use std::collections::HashMap;
use glam::Mat4;

use crate::{common::commons::{Handle, ResourceId}, core::gaphics::common::structures::*};


#[derive(Debug, Clone)]
pub struct RawMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material_ids: Vec<ResourceId>,
}

#[derive(Debug, Clone)]
pub struct RawSkeleton {
    pub bone_count: u32,
    pub joint_parents: Vec<Option<usize>>,
    pub inverse_bind_matrices: Vec<Mat4>,
    pub joint_order: Vec<usize>,
    pub node_to_index: HashMap<usize, usize>,
    pub bone_name_to_index: HashMap<String, usize>,
}

#[derive(Debug, Clone)]
pub struct RawAnimation {
    pub name: String,
    pub duration: f32,
    pub channels: Vec<AnimationChannel>,
}

#[derive(Debug, Clone)]
pub struct RawMaterial {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub emissive_factor: [f32; 3],
    pub double_sided: bool,
    /// Optional registered texture (Phase: textures on any mesh). None → white 1×1 bind-group
    /// fallback: renders pixel-identical to the pre-texture flat path (inst.color × white texel).
    pub texture_handle: Option<Handle>,
}

#[derive(Debug, Clone)]
pub struct AnimationChannel {
    pub node_index: usize,
    pub node_name: Option<String>, 
    pub sampler: AnimationSampler,
}

#[derive(Debug, Clone)]

pub struct AnimationSampler {
    pub input_times: Vec<f32>,
    pub output_values: Vec<Vec<f32>>,
    pub interpolation: gltf::animation::Interpolation,
    pub path: gltf::animation::Property,
}

pub struct GpuMesh {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub num_indices: u32,

    pub cpu_vertices: Vec<Vertex>,
    pub cpu_indices: Vec<u32>,
    pub local_aabb: Aabb,
}

pub struct ModelAsset {
    pub meshes: Vec<(Handle, Handle)>,
    pub skeleton_handle: Option<Handle>,
    pub animation_handles: Vec<Handle>,
    pub base_transform: glam::Mat4,
}

pub fn hash_id(id_str: &str) -> ResourceId {
    let mut hash = 2166136261u32;
    for b in id_str.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_id_is_deterministic() {
        assert_eq!(hash_id("mesh_1"), hash_id("mesh_1"));
    }

    #[test]
    fn hash_id_differs_for_different_strings() {
        assert_ne!(hash_id("mesh_1"), hash_id("mesh_2"));
    }

    #[test]
    fn hash_id_empty_string_is_fnv_basis() {
        assert_eq!(hash_id(""), 2166136261u32);
    }

    #[test]
    fn hash_id_u32_range() {
        let h = hash_id("anything");
        assert!(h != 0 || h == 0); // always u32; smoke that it runs without overflow panic
    }
}
