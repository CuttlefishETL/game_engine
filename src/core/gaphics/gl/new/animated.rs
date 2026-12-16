use anyhow::Result;
use glam::Mat4;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer,
    BufferDescriptor, BufferUsages, Device, Queue, RenderPass, RenderPipeline,
    SurfaceConfiguration, TextureFormat,
};
use crate::common::commons::Handle;
use crate::common::provider::ResourceProvider;
use crate::core::gaphics::common::structures::MaterialOverride;
use crate::core::gaphics::common::types::GpuMesh;
use crate::core::gaphics::common::Vertex;
use crate::core::gaphics::gl::animation::AnimationEvaluator;
use crate::core::gaphics::render::scene::RenderScene as Scene;
use super::common::InstanceData;

pub struct AnimatedGroup {
    pub instances: Vec<InstanceData>,
    pub bone_matrices: Vec<[f32; 16]>,
    pub instance_buffer: Buffer,
    pub instance_bind_group: BindGroup,
    pub instance_id_buffer: Buffer,
    pub instance_id_bind_group: BindGroup,
    pub submeshes: Vec<(usize, BindGroup)>,
    pub instance_ids: Vec<u32>,
    last_instance_count: usize,
}

pub struct AnimatedInstanceManager {
    pub groups: HashMap<(Handle, u64), AnimatedGroup>,
    bone_buffer: Buffer,
    bone_bind_group: BindGroup,
    bone_layout: Arc<BindGroupLayout>,        // изменено
    instance_layout: Arc<BindGroupLayout>,    // изменено
    instance_id_layout: Arc<BindGroupLayout>, // изменено
    material_layout: Arc<BindGroupLayout>,    // изменено
    animation_evaluator: AnimationEvaluator,
    total_bone_matrices_count: usize,
    device: &'static Device,
    queue: &'static Queue,
}

impl AnimatedInstanceManager {
    pub fn new(
        device: &'static Device,
        queue: &'static Queue,
        bone_layout: Arc<BindGroupLayout>,        // изменён тип
        instance_layout: Arc<BindGroupLayout>,    // изменён тип
        instance_id_layout: Arc<BindGroupLayout>, // изменён тип
        material_layout: Arc<BindGroupLayout>,    // изменён тип
        resources: Arc<dyn ResourceProvider + Send + Sync>,
    ) -> Self {
        let dummy_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Dummy Bone Buffer"),
            size: 1,
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let dummy_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Dummy Bone Bind Group"),
            layout: &bone_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: dummy_buffer.as_entire_binding(),
            }],
        });
        Self {
            groups: HashMap::new(),
            bone_buffer: dummy_buffer,
            bone_bind_group: dummy_bind_group,
            bone_layout,
            instance_layout,
            instance_id_layout,
            material_layout,
            animation_evaluator: AnimationEvaluator::new(resources),
            total_bone_matrices_count: 0,
            device,
            queue,
        }
    }


    fn update_bone_buffer(&mut self, all_bone_matrices: &[[f32; 16]]) -> Result<()> {
        let new_size = all_bone_matrices.len();
        let effective_size = if new_size == 0 { 1 } else { new_size };
        if effective_size != self.total_bone_matrices_count {
            let data = if new_size == 0 {
                vec![[1.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0, 0.0,0.0,1.0,0.0, 0.0,0.0,0.0,1.0]; 1]
            } else {
                all_bone_matrices.to_vec()
            };
            let new_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Global Bone Storage Buffer"),
                contents: bytemuck::cast_slice(&data),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            });
            let new_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                label: Some("Global Bone Storage Bind Group"),
                layout: &self.bone_layout,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: new_buffer.as_entire_binding(),
                }],
            });
            self.bone_buffer = new_buffer;
            self.bone_bind_group = new_bind_group;
            self.total_bone_matrices_count = effective_size;
        } else if new_size > 0 {
            self.queue.write_buffer(&self.bone_buffer, 0, bytemuck::cast_slice(all_bone_matrices));
        }
        Ok(())
    }

    pub fn update_from_scene(
        &mut self,
        _mesh_handle_to_index: &HashMap<Handle, usize>,
        scene: &Scene,
        _time: f32,
    ) -> Result<()> {
        let mut temp_groups: HashMap<(Handle, u64), (Vec<InstanceData>, Vec<[f32;16]>, Option<MaterialOverride>, Vec<u32>)> = HashMap::new();
        let mut all_bone_matrices = Vec::new();

        for actor in scene.actors() {
            if actor.parts.is_empty() { continue; }
            let (bone_matrices, bone_offset) = if let (Some(skel), Some(clip)) = (actor.skeleton.as_ref(), actor.skeleton.as_ref().and_then(|s| s.animation_state.clip_handle)) {
                let matrices = self.animation_evaluator.compute_bone_matrices(
                    skel.skeleton_handle,
                    clip,
                    skel.animation_state.time
                );
                let offset = all_bone_matrices.len() as u32;
                all_bone_matrices.extend(matrices.clone());
                (matrices, offset)
            } else {
                (Vec::new(), 0)
            };
            let opacity = 0.0;
            if opacity >= 1.0 { continue; }
            for part in &actor.parts {
                let instance_data = InstanceData::new(part.world_transform, bone_offset, [opacity, 0.0, 0.0, 1.0]);
                let key = (part.mesh_handle, Self::material_override_hash(&part.material_override));
                let entry = temp_groups.entry(key).or_insert((Vec::new(), bone_matrices.clone(), part.material_override.clone(), Vec::new()));
                entry.0.push(instance_data);
                entry.3.push(actor.id as u32);
            }
        }

        let mut old_groups = std::mem::take(&mut self.groups);
        let mut new_groups = HashMap::new();
        for (key, (instances_data, bone_matrices, _override_mat, instance_ids)) in temp_groups {
            let instances_len = instances_data.len();
            if let Some(mut old_group) = old_groups.remove(&key) {
                old_group.instances = instances_data;
                old_group.bone_matrices = bone_matrices;
                old_group.instance_ids = instance_ids;
                if old_group.instances.len() != old_group.last_instance_count {
                    let new_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Instance Buffer"),
                        contents: bytemuck::cast_slice(&old_group.instances),
                        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                    });
                    let new_bg = self.device.create_bind_group(&BindGroupDescriptor {
                        label: Some("Instance Bind Group"),
                        layout: &self.instance_layout,
                        entries: &[BindGroupEntry {
                            binding: 0,
                            resource: new_buffer.as_entire_binding(),
                        }],
                    });
                    let new_id_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Instance ID Buffer"),
                        contents: bytemuck::cast_slice(&old_group.instance_ids),
                        usage: BufferUsages::STORAGE,
                    });
                    let new_id_bg = self.device.create_bind_group(&BindGroupDescriptor {
                        label: Some("Instance ID Bind Group"),
                        layout: &self.instance_id_layout,
                        entries: &[BindGroupEntry {
                            binding: 0,
                            resource: new_id_buffer.as_entire_binding(),
                        }],
                    });
                    old_group.instance_buffer = new_buffer;
                    old_group.instance_bind_group = new_bg;
                    old_group.instance_id_buffer = new_id_buffer;
                    old_group.instance_id_bind_group = new_id_bg;
                    old_group.last_instance_count = instances_len;
                } else {
                    self.queue.write_buffer(&old_group.instance_buffer, 0, bytemuck::cast_slice(&old_group.instances));
                    self.queue.write_buffer(&old_group.instance_id_buffer, 0, bytemuck::cast_slice(&old_group.instance_ids));
                }
                new_groups.insert(key, old_group);
            } else {
                let instance_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Instance Buffer"),
                    contents: bytemuck::cast_slice(&instances_data),
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                });
                let instance_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Instance Bind Group"),
                    layout: &self.instance_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: instance_buffer.as_entire_binding(),
                    }],
                });
                let instance_id_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Instance ID Buffer"),
                    contents: bytemuck::cast_slice(&instance_ids),
                    usage: BufferUsages::STORAGE,
                });
                let instance_id_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Instance ID Bind Group"),
                    layout: &self.instance_id_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: instance_id_buffer.as_entire_binding(),
                    }],
                });
                let group = AnimatedGroup {
                    instances: instances_data,
                    bone_matrices,
                    instance_buffer,
                    instance_bind_group,
                    instance_id_buffer,
                    instance_id_bind_group,
                    submeshes: Vec::new(),
                    instance_ids,
                    last_instance_count: instances_len,
                };
                new_groups.insert(key, group);
            }
        }
        self.groups = new_groups;
        self.update_bone_buffer(&all_bone_matrices)?;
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

    pub fn bone_bind_group(&self) -> &BindGroup { &self.bone_bind_group }
    pub fn groups(&self) -> &HashMap<(Handle, u64), AnimatedGroup> { &self.groups }

    pub fn bone_layout(&self) -> &BindGroupLayout { &self.bone_layout }
    pub fn instance_layout(&self) -> &BindGroupLayout { &self.instance_layout }
    pub fn instance_id_layout(&self) -> &BindGroupLayout { &self.instance_id_layout }
    pub fn material_layout(&self) -> &BindGroupLayout { &self.material_layout }
    pub fn bone_bind_group(&self) -> &BindGroup { &self.bone_bind_group }
}

pub struct AnimatedRenderer {
    pipeline: RenderPipeline,
    picking_pipeline: RenderPipeline,
}

impl AnimatedRenderer {
    pub fn new(
        device: &Device,
        config: &SurfaceConfiguration,
        uniform_layout: &BindGroupLayout,
        instance_layout: &BindGroupLayout,
        bone_layout: &BindGroupLayout,
        material_layout: &BindGroupLayout,
        instance_id_layout: &BindGroupLayout,
        picking_uniform_layout: &BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Instanced Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("../shaders/instanced.wgsl"))),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Instanced Pipeline Layout"),
            bind_group_layouts: &[uniform_layout, instance_layout, bone_layout, material_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Instanced Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[super::common::vertex_buffer_layout(true)],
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
            label: Some("Picking Shader Animated"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("../shaders/picking.wgsl"))),
        });
        let picking_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Picking Pipeline Layout Animated"),
            bind_group_layouts: &[uniform_layout, instance_layout, bone_layout, material_layout, instance_id_layout],
            push_constant_ranges: &[],
        });
        let picking_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Picking Pipeline Animated"),
            layout: Some(&picking_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &picking_shader,
                entry_point: "vs_main",
                buffers: &[super::common::vertex_buffer_layout(true)],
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
        animated_manager: &'a AnimatedInstanceManager,
        mesh_pool: &'a [GpuMesh],
        is_picking: bool,
        picking_uniform_bg: &'a BindGroup,
    ) -> Result<()> {
        render_pass.set_pipeline(if is_picking { &self.picking_pipeline } else { &self.pipeline });
        render_pass.set_bind_group(0, uniform_bg, &[]);
        render_pass.set_bind_group(2, animated_manager.bone_bind_group(), &[]);
        if is_picking {
            render_pass.set_bind_group(1, picking_uniform_bg, &[]);
        }
        for group in animated_manager.groups().values() {
            for (mesh_index, material_bg) in &group.submeshes {
                let gpu_mesh = &mesh_pool[*mesh_index];
                render_pass.set_bind_group(3, material_bg, &[]);
                render_pass.set_bind_group(4, &group.instance_bind_group, &[]);
                if is_picking {
                    render_pass.set_bind_group(5, &group.instance_id_bind_group, &[]);
                }
                render_pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
                render_pass.set_index_buffer(gpu_mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..group.instances.len() as u32);
            }
        }
        Ok(())
    }
}