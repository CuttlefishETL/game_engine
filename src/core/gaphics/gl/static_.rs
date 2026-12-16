use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer,
    BufferUsages, Device, Queue, RenderPass, RenderPipeline, SurfaceConfiguration,
    TextureFormat,
};
use crate::core::common::commons::{Handle, MaterialOverride, Vertex};
use crate::core::gaphics::common::static_scene::StaticSceneProvider;
use crate::core::gaphics::gl::material_uniform::MaterialUniform;
use crate::core::resource::{GpuMesh, ResourceManager};
use super::common::InstanceData;

pub struct StaticGroup {
    pub instances: Vec<InstanceData>,
    pub buffer: Buffer,
    pub bind_group: BindGroup,
    pub instance_id_buffer: Buffer,
    pub instance_id_bind_group: BindGroup,
    pub material_bind_group: BindGroup,
    pub instance_ids: Vec<u32>,
    pub mesh_index: usize,
}

pub struct StaticInstanceManager {
    pub groups: HashMap<(Handle, Handle, u64), StaticGroup>,
    static_instance_layout: Arc<BindGroupLayout>,      // изменено
    static_instance_id_layout: Arc<BindGroupLayout>,   // изменено
    material_layout: Arc<BindGroupLayout>,             // изменено
    last_static_version: u64,
    initialized: bool,
    device: std::sync::Arc<wgpu::Device>,
    queue: std::sync::Arc<wgpu::Queue>,
}

impl StaticInstanceManager {
    pub fn new(
        device: std::sync::Arc<wgpu::Device>,
        queue: std::sync::Arc<wgpu::Queue>,
        static_instance_layout: Arc<BindGroupLayout>,      // изменён тип
        static_instance_id_layout: Arc<BindGroupLayout>,   // изменён тип
        material_layout: Arc<BindGroupLayout>,             // изменён тип
    ) -> Self {
        let _ = (&*device, &*queue);
        Self {
            groups: HashMap::new(),
            static_instance_layout,
            static_instance_id_layout,
            material_layout,
            last_static_version: 0,
            initialized: false,
            device,
            queue,
        }
    }

    pub fn update_from_scene(
        &mut self,
        mesh_handle_to_index: &HashMap<Handle, usize>,
        scene: &dyn StaticSceneProvider,
        _resource_manager: &ResourceManager,
    ) -> Result<()> {
        let current_version = scene.static_version();
        if current_version != self.last_static_version {
            self.initialized = false;
            self.last_static_version = current_version;
        }
        if !self.initialized {
            self.groups.clear();
            let mut temp_groups: HashMap<(Handle, Handle, u64), (Vec<InstanceData>, Vec<u32>, Option<MaterialOverride>)> = HashMap::new();
            for obj in scene.static_objects() {
                for part in &obj.parts {
                    let override_hash = Self::material_override_hash(&part.material_override);
                    let key = (part.mesh_handle, part.material_handle, override_hash);
                    let entry = temp_groups.entry(key).or_insert((Vec::new(), Vec::new(), part.material_override.clone()));
                    for (i, &transform) in part.transforms.iter().enumerate() {
                        let instance_id = part.instance_ids[i];
                        let fog_factor = 0.0;
                        let instance_data = InstanceData::new(transform, 0, [fog_factor, fog_factor, fog_factor, 1.0]);
                        entry.0.push(instance_data);
                        entry.1.push(instance_id);
                    }
                }
            }
            for ((mesh_handle, material_handle, _), (matrices, instance_ids, override_mat)) in temp_groups {
                if matrices.is_empty() { continue; }
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Instance Buffer"),
                    contents: bytemuck::cast_slice(&matrices),
                    usage: BufferUsages::STORAGE,
                });
                let bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Static Instance Bind Group"),
                    layout: &self.static_instance_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                });
                let instance_id_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Instance ID Buffer"),
                    contents: bytemuck::cast_slice(&instance_ids),
                    usage: BufferUsages::STORAGE,
                });
                let instance_id_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Static Instance ID Bind Group"),
                    layout: &self.static_instance_id_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: instance_id_buffer.as_entire_binding(),
                    }],
                });
                let material_uniform = MaterialUniform::default();
                let material_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Material Buffer"),
                    contents: bytemuck::cast_slice(&[material_uniform]),
                    usage: BufferUsages::UNIFORM,
                });
                let material_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Static Material Bind Group"),
                    layout: &self.material_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: material_buffer.as_entire_binding(),
                    }],
                });
                let mesh_index = *mesh_handle_to_index.get(&mesh_handle)
                    .ok_or_else(|| anyhow::anyhow!("Mesh handle not found"))?;
                let group = StaticGroup {
                    instances: matrices,
                    buffer,
                    bind_group,
                    instance_id_buffer,
                    instance_id_bind_group,
                    material_bind_group,
                    instance_ids,
                    mesh_index,
                };
                self.groups.insert((mesh_handle, material_handle, Self::material_override_hash(&override_mat)), group);
            }
            self.initialized = true;
        }
        Ok(())
    }

    fn material_override_hash(override_mat: &Option<MaterialOverride>) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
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
    pub fn static_instance_id_layout(&self) -> &BindGroupLayout { &self.static_instance_id_layout }
}

pub struct StaticRenderer {
    pipeline: RenderPipeline,
    picking_pipeline: RenderPipeline,
}

impl StaticRenderer {
    pub fn new(
        device: std::sync::Arc<wgpu::Device>,
        config: &SurfaceConfiguration,
        uniform_layout: &BindGroupLayout,
        static_instance_layout: &BindGroupLayout,
        material_layout: &BindGroupLayout,
        static_instance_id_layout: &BindGroupLayout,
        picking_uniform_layout: &BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Static Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("shaders/static.txt"))),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Static Pipeline Layout"),
            bind_group_layouts: &[uniform_layout, static_instance_layout, material_layout],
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
                cull_mode: Some(wgpu::Face::Back),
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
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("shaders/picking.txt"))),
        });
        let picking_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Picking Pipeline Layout Static"),
            bind_group_layouts: &[uniform_layout, static_instance_layout, material_layout, static_instance_id_layout],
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
        if is_picking {
            render_pass.set_bind_group(1, picking_uniform_bg, &[]);
        }
        for group in static_manager.groups().values() {
            let gpu_mesh = &mesh_pool[group.mesh_index];
            render_pass.set_bind_group(2, &group.material_bind_group, &[]);
            render_pass.set_bind_group(3, &group.bind_group, &[]);
            if is_picking {
                render_pass.set_bind_group(4, &group.instance_id_bind_group, &[]);
            }
            render_pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
            render_pass.set_index_buffer(gpu_mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..group.instances.len() as u32);
        }
        Ok(())
    }
}