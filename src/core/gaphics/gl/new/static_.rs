use anyhow::Result;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use wgpu::util::DeviceExt;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer,
    BufferUsages, Device, Queue, RenderPass, RenderPipeline, SurfaceConfiguration, TextureFormat,
};

use crate::common::commons::Handle;
use crate::core::gaphics::common::structures::MaterialOverride;
use crate::core::gaphics::common::types::GpuMesh;
use crate::core::gaphics::common::Vertex;
use crate::core::gaphics::gl::material_uniform::MaterialUniform;
use crate::core::gaphics::gl::new::instance_manager::MaterialGpu;
use crate::core::gaphics::render::scene::RenderInstance;
use super::common::InstanceData;

pub struct StaticGroup {
    pub instances: Vec<InstanceData>,
    pub buffer: Buffer,
    pub bind_group: BindGroup,
    pub instance_ids: Vec<u32>,
    pub mesh_index: usize,
}

pub struct StaticInstanceManager {
    pub groups: HashMap<(Handle, Handle, u64), StaticGroup>,
    pub static_instance_layout: Arc<BindGroupLayout>,
    material_layout: Arc<BindGroupLayout>,
    device: Arc<Device>,
    queue: Arc<Queue>,
    initialized: bool,
    last_static_version: u64,
}

impl StaticInstanceManager {
    pub fn new(
        device: Arc<Device>,
        queue: Arc<Queue>,
        static_instance_layout: Arc<BindGroupLayout>,
        material_layout: Arc<BindGroupLayout>,
    ) -> Self {
        Self {
            groups: HashMap::new(),
            static_instance_layout,
            material_layout,
            device,
            queue,
            initialized: false,
            last_static_version: 0,
        }
    }

    pub fn sync_render_scene(
        &mut self,
        instances: &[&RenderInstance],
        mesh_handle_to_index: &HashMap<Handle, usize>,
        material_pool: &HashMap<Handle, MaterialGpu>,
    ) -> Result<()> {
        // Хеш содержимого: id, меш, материал, матрица и цвет каждого инстанса.
        let current_version = instances.iter().fold(0u64, |acc, i| {
            let mut h = DefaultHasher::new();
            i.instance_id.hash(&mut h);
            i.mesh_handle.hash(&mut h);
            i.material.handle.hash(&mut h);
            for f in i.transform.to_cols_array() { f.to_bits().hash(&mut h); }
            for f in i.color { f.to_bits().hash(&mut h); }
            acc.wrapping_mul(31).wrapping_add(h.finish())
        });
        if current_version != self.last_static_version || !self.initialized {
            self.initialized = true;
            self.last_static_version = current_version;
            self.groups.clear();
            let mut temp_groups: HashMap<(Handle, Handle, u64), (Vec<InstanceData>, Vec<u32>, Option<MaterialOverride>)> = HashMap::new();
            for inst in instances {
                if !inst.visible { continue; }
                let override_hash = Self::material_override_hash(&inst.material.override_);
                let key = (inst.mesh_handle, inst.material.handle, override_hash);
                let entry = temp_groups.entry(key).or_insert((Vec::new(), Vec::new(), inst.material.override_.clone()));
                let instance_data = InstanceData::new(inst.transform.to_cols_array_2d(), 0, inst.color);
                entry.0.push(instance_data);
                entry.1.push(inst.instance_id);
            }
            for ((mesh_handle, material_handle, _), (matrices, instance_ids, override_mat)) in temp_groups {
                if matrices.is_empty() { continue; }
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Instance Buffer"),
                    contents: bytemuck::cast_slice(&matrices),
                    usage: BufferUsages::STORAGE,
                });
                let id_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Instance ID Buffer"),
                    contents: bytemuck::cast_slice(&instance_ids),
                    usage: BufferUsages::STORAGE,
                });
                let bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Static Instance Bind Group"),
                    layout: &self.static_instance_layout,
                    entries: &[
                        BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                        BindGroupEntry { binding: 1, resource: id_buffer.as_entire_binding() },
                    ],
                });
                let mesh_index = *mesh_handle_to_index.get(&mesh_handle)
                    .ok_or_else(|| anyhow::anyhow!("Mesh handle not found"))?;
                let group = StaticGroup { instances: matrices, buffer, bind_group, instance_ids, mesh_index };
                self.groups.insert((mesh_handle, material_handle, Self::material_override_hash(&override_mat)), group);
            }
        }
        Ok(())
    }

    fn material_override_hash(override_mat: &Option<MaterialOverride>) -> u64 {
        let mut hasher = DefaultHasher::new();
        if let Some(ov) = override_mat {
            ov.base_color_factor.map(|c| c.iter().fold(0, |a, &b| a ^ (b.to_bits() as u64))).hash(&mut hasher);
            ov.metallic_factor.map(|f| f.to_bits() as u64).hash(&mut hasher);
            ov.roughness_factor.map(|f| f.to_bits() as u64).hash(&mut hasher);
            ov.emissive_factor.map(|c| c.iter().fold(0, |a, &b| a ^ (b.to_bits() as u64))).hash(&mut hasher);
            ov.double_sided.hash(&mut hasher);
        } else {
            0.hash(&mut hasher);
        }
        hasher.finish()
    }

    pub fn groups(&self) -> &HashMap<(Handle, Handle, u64), StaticGroup> { &self.groups }

    pub fn static_instance_layout(&self) -> &BindGroupLayout { &self.static_instance_layout }
    pub fn static_instance_id_layout(&self) -> &BindGroupLayout { &self.static_instance_layout }
}

pub struct StaticRenderer {
    pipeline: RenderPipeline,
    picking_pipeline: RenderPipeline,
}

impl StaticRenderer {
    pub fn new(
        device: &Device,
        config: &SurfaceConfiguration,
        uniform_layout: &BindGroupLayout,
        static_instance_layout: &BindGroupLayout,
        _material_layout: &BindGroupLayout,
        picking_uniform_layout: &BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Static Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("../shaders/static.wgsl"))),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Static Pipeline Layout"),
            bind_group_layouts: &[uniform_layout, picking_uniform_layout, static_instance_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Static Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[super::common::vertex_buffer_layout(false)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let picking_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Picking Shader Static"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("../shaders/picking.wgsl"))),
        });
        let picking_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Picking Pipeline Layout Static"),
            bind_group_layouts: &[uniform_layout, picking_uniform_layout, static_instance_layout],
            push_constant_ranges: &[],
        });
        let picking_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Picking Pipeline Static"),
            layout: Some(&picking_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &picking_shader,
                entry_point: "vs_main",
                buffers: &[super::common::vertex_buffer_layout(false)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &picking_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: TextureFormat::Rgba32Uint,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        Self { pipeline, picking_pipeline }
    }

    pub fn render<'a>(
        &'a self,
        render_pass: &mut RenderPass<'a>,
        uniform_bg: &'a BindGroup,
        static_manager: &'a StaticInstanceManager,
        mesh_pool: &'a [GpuMesh],
        is_picking: bool,
        picking_uniform_bg: &'a BindGroup,
    ) -> Result<()> {
        render_pass.set_pipeline(if is_picking { &self.picking_pipeline } else { &self.pipeline });
        render_pass.set_bind_group(0, uniform_bg, &[]);
        render_pass.set_bind_group(1, picking_uniform_bg, &[]);
        for group in static_manager.groups().values() {
            let gpu_mesh = &mesh_pool[group.mesh_index];
            if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
                eprintln!("[TRACE_GPU] static_draw is_pick={is_picking} mesh_idx={} verts={} idx={} instances={} ids_first={}", group.mesh_index, gpu_mesh.cpu_vertices.len(), gpu_mesh.cpu_indices.len(), group.instances.len(), group.instance_ids.first().copied().unwrap_or(u32::MAX));
            }
            render_pass.set_bind_group(2, &group.bind_group, &[]);
            render_pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
            render_pass.set_index_buffer(gpu_mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..group.instances.len() as u32);
        }
        Ok(())
    }
}