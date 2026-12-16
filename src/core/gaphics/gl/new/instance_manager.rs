// src/core/tactical/gl/new/instance_manager.rs

use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{BindGroupLayout, Device, Queue};
use wgpu::util::DeviceExt;
use crate::core::common::commons::{Aabb, Handle};
use crate::core::resource::{GpuMesh, RawMesh, ResourceManager};
use crate::core::tactical::common::provider::ResourceProvider;
use crate::core::tactical::scene::scene::Scene;

use crate::core::tactical::gl::new::{animated, common, static_};

pub use common::InstanceData;
pub use animated::{AnimatedGroup, AnimatedInstanceManager, AnimatedRenderer};
pub use static_::{StaticGroup, StaticInstanceManager, StaticRenderer};

pub struct InstanceManager {
    pub device: &'static Device,
    pub queue: &'static Queue,
    pub mesh_pool: Vec<GpuMesh>,
    mesh_handle_to_index: HashMap<Handle, usize>,
    resources: Arc<dyn ResourceProvider + Send + Sync>,

    pub animated: AnimatedInstanceManager,
    pub static_: StaticInstanceManager,
}

impl InstanceManager {
    pub fn new(device: &'static Device, queue: &'static Queue, resources: Arc<dyn ResourceProvider + Send + Sync>) -> Self {
        // Создаём layouts и сразу оборачиваем в Arc
        let bone_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Bone Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        }));

        let instance_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Instance Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        }));

        let instance_id_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Instance ID Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        }));

        let material_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Material Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        }));

        let static_instance_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Static Instance Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        }));

        let static_instance_id_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Static Instance ID Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        }));

        // Передаём в подменеджеры клоны Arc (увеличиваем счётчик ссылок)
        let animated = AnimatedInstanceManager::new(
            device, queue,
            Arc::clone(&bone_layout),
            Arc::clone(&instance_layout),
            Arc::clone(&instance_id_layout),
            Arc::clone(&material_layout),
            resources.clone(),
        );

        let static_ = StaticInstanceManager::new(
            device, queue,
            Arc::clone(&static_instance_layout),
            Arc::clone(&static_instance_id_layout),
            Arc::clone(&material_layout), // используем тот же material_layout – он в Arc, можно клонировать
        );

        Self {
            device,
            queue,
            mesh_pool: Vec::new(),
            mesh_handle_to_index: HashMap::new(),
            resources,
            animated,
            static_,
        }
    }

    pub fn update_from_scene(&mut self, scene: &Scene, resource_manager: &ResourceManager, time: f32) -> Result<()> {
        self.animated.update_from_scene(&self.mesh_handle_to_index, scene, time)?;
        self.static_.update_from_scene(&self.mesh_handle_to_index, scene, resource_manager)?;
        Ok(())
    }

    // Геттеры для layouts – возвращаем ссылки на BindGroupLayout внутри Arc
    pub fn bone_layout(&self) -> &BindGroupLayout { &self.animated.bone_layout() }
    pub fn instance_layout(&self) -> &BindGroupLayout { &self.animated.instance_layout() }
    pub fn instance_id_layout(&self) -> &BindGroupLayout { &self.animated.instance_id_layout() }
    pub fn material_layout(&self) -> &BindGroupLayout { &self.animated.material_layout() }
    pub fn static_instance_layout(&self) -> &BindGroupLayout { &self.static_.static_instance_layout() }
    pub fn static_instance_id_layout(&self) -> &BindGroupLayout { &self.static_.static_instance_id_layout() }

    pub fn create_gpu_mesh_from_raw(&mut self, id: usize, raw: RawMesh, device: &Device) -> Result<GpuMesh> {
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("mesh_{}_vb", id)),
            contents: bytemuck::cast_slice(&raw.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("mesh_{}_ib", id)),
            contents: bytemuck::cast_slice(&raw.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let gpu_mesh = GpuMesh {
            vertex_buffer,
            index_buffer,
            num_indices: raw.indices.len() as u32,
            cpu_vertices: raw.vertices.clone(),
            cpu_indices: raw.indices.clone(),
            local_aabb: Aabb::from_vertices(&raw.vertices),
        };
        Ok(gpu_mesh)
    }

    pub fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> usize {
        let index = self.mesh_pool.len();
        self.mesh_pool.push(gpu_mesh);
        self.mesh_handle_to_index.insert(handle, index);
        index
    }

    pub fn get_mesh(&self, index: usize) -> &GpuMesh {
        &self.mesh_pool[index]
    }
}