// new/InstanceManager.rs
use anyhow::Result;
use glam::Mat4;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{BindGroup, BindGroupLayout, Device, Queue};
use wgpu::util::DeviceExt;

use crate::common::commons::Handle;
use crate::common::provider::ResourceProvider;
use crate::core::gaphics::common::structures::Aabb;
use crate::core::gaphics::common::types::{GpuMesh, RawMesh};
use crate::core::gaphics::gl::new::{animated, common, static_};
use crate::core::gaphics::render::scene::RenderScene;

pub type Scene = RenderScene;

/// Per-instance pick/draw descriptor (mirrors `gl::instance_manager::InstanceInfo`).
pub struct InstanceInfo {
    pub mesh_handle: Handle,
    pub world_matrix: Mat4,
    pub instance_id: u32,
}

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

    pub fn update_from_scene(&mut self, scene: &Scene, time: f32) -> Result<()> {
        self.animated.update_from_scene(&self.mesh_handle_to_index, scene, time)?;
        self.static_.update_from_scene(&self.mesh_handle_to_index, scene)?;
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

    // ---- Parity API with `gl::instance_manager::InstanceManager` ----

    pub fn groups(&self) -> &HashMap<(Handle, u64), AnimatedGroup> {
        &self.animated.groups
    }

    pub fn static_groups(&self) -> &HashMap<(Handle, Handle, u64), StaticGroup> {
        &self.static_.groups
    }

    pub fn bone_bind_group(&self) -> &BindGroup {
        self.animated.bone_bind_group()
    }

    pub fn for_each_animated_pick_data<F>(&self, mut f: F)
    where
        F: FnMut(Handle, &[Mat4], &[u32]),
    {
        for ((model_handle, _), group) in &self.animated.groups {
            let matrices: Vec<Mat4> = group
                .instances
                .iter()
                .map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix))
                .collect();
            f(*model_handle, &matrices, &group.instance_ids);
        }
    }

    pub fn for_each_static_pick_data<F>(&self, mut f: F)
    where
        F: FnMut(Handle, &[Mat4], &[u32]),
    {
        for ((mesh_handle, _, _), group) in &self.static_.groups {
            let matrices: Vec<Mat4> = group
                .instances
                .iter()
                .map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix))
                .collect();
            f(*mesh_handle, &matrices, &group.instance_ids);
        }
    }

    pub fn for_each_instance<F, T: ResourceProvider>(&self, resource_manager: &T, mut f: F)
    where
        F: FnMut(InstanceInfo),
    {
        for ((model_handle, _), group) in &self.animated.groups {
            let Some(model_asset) = resource_manager.get_model_asset(*model_handle) else {
                continue;
            };
            for (mesh_handle, _) in &model_asset.meshes {
                for (instance_data, &id) in group.instances.iter().zip(&group.instance_ids) {
                    let world_matrix = Mat4::from_cols_array_2d(&instance_data.model_matrix);
                    f(InstanceInfo {
                        mesh_handle: *mesh_handle,
                        world_matrix,
                        instance_id: id,
                    });
                }
            }
        }
        for ((mesh_handle, _, _), group) in &self.static_.groups {
            for (instance, &id) in group.instances.iter().zip(&group.instance_ids) {
                let world_matrix = Mat4::from_cols_array_2d(&instance.model_matrix);
                f(InstanceInfo {
                    mesh_handle: *mesh_handle,
                    world_matrix,
                    instance_id: id,
                });
            }
        }
    }

    pub fn for_each_animated_draw_call<F>(&self, mut f: F)
    where
        F: FnMut(&[Mat4], &[u32], &[(usize, &BindGroup)]),
    {
        for ((_model_handle, _), group) in &self.animated.groups {
            let matrices: Vec<Mat4> = group
                .instances
                .iter()
                .map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix))
                .collect();
            let submeshes: Vec<(usize, &BindGroup)> = group
                .submeshes
                .iter()
                .map(|(idx, bg)| (*idx, bg))
                .collect();
            f(&matrices, &group.instance_ids, &submeshes);
        }
    }

    pub fn for_each_static_draw_call<F>(&self, mut f: F)
    where
        F: FnMut(usize, &[Mat4], &[u32], &BindGroup),
    {
        for ((_mesh_handle, _material_handle, _), group) in &self.static_.groups {
            let matrices: Vec<Mat4> = group
                .instances
                .iter()
                .map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix))
                .collect();
            f(group.mesh_index, &matrices, &group.instance_ids, &group.material_bind_group);
        }
    }
}