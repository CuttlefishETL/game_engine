use anyhow::Result;
use wgpu::{BindGroup, BindGroupDescriptor, BindGroupEntry, Buffer, Device, Queue, RenderPass, RenderPipeline, SurfaceConfiguration, Texture, TextureDescriptor, TextureDimension, TextureUsages, TextureView};
use wgpu::util::DeviceExt;

use crate::core::common::commons::Vertex;
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::instance_manager::InstanceManager;
use crate::core::gaphics::gl::lighting::DirectionalLightUniform;

pub struct InstancedRenderer {
    animated_pipeline: RenderPipeline,
    uniform_bind_group: BindGroup,
    uniform_buffer: Buffer,
    depth_texture: Texture,
    depth_view: TextureView,
    static_pipeline: RenderPipeline,
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    light_direction: [f32; 3],
    _pad1: u32,
    light_color: [f32; 3],
    light_intensity: f32,
}

impl Default for Uniforms {
    fn default() -> Self {
        Self {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            light_direction: [0.5, 1.0, 0.3],
            _pad1: 0,
            light_color: [1.0, 1.0, 1.0],
            light_intensity: 1.0,
        }
    }
}

impl InstancedRenderer {
    pub fn new(
        device: &Device,
        config: &SurfaceConfiguration,
        instance_manager: &InstanceManager,
    ) -> Result<Self> {
        // Uniform buffer
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Instanced Uniform Buffer"),
            contents: bytemuck::cast_slice(&[Uniforms::default()]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Uniform Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Uniform Bind Group"),
            layout: &uniform_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // Анимированный pipeline
        let animated_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Instanced Shader"),
            //source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("instanced_shader.wgsl"))),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("./shaders/instanced_shader.txt"))),            
        });
        let animated_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Instanced Pipeline Layout"),
            bind_group_layouts: &[
                &uniform_layout,                     // группа 0
                instance_manager.instance_layout(),  // группа 1
                instance_manager.bone_layout(),      // группа 2
                instance_manager.material_layout(),  // группа 3
            ],
            push_constant_ranges: &[],
        });
        let animated_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Instanced Pipeline"),
            layout: Some(&animated_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &animated_shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 24, shader_location: 2 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 40, shader_location: 3 },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &animated_shader,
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

        // Статический pipeline
        let static_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Static Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("./shaders/static_shader.txt"))),
        });
        let static_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Static Pipeline Layout"),
            bind_group_layouts: &[
                &uniform_layout,                            // группа 0
                instance_manager.static_instance_layout(),  // группа 1
                instance_manager.material_layout(),         // группа 2
            ],
            push_constant_ranges: &[],
        });
        let static_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Static Pipeline"),
            layout: Some(&static_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &static_shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &static_shader,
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

        // Depth texture
        let depth_texture = device.create_texture(&TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d {
                width: config.width,
                height: config.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            animated_pipeline,
            uniform_bind_group,
            uniform_buffer,
            depth_texture,
            depth_view,
            static_pipeline,
        })
    }

    pub fn update_uniforms(&mut self, queue: &Queue, camera: &Camera, light: &DirectionalLightUniform) {
        let view = camera.view_matrix();
        let proj = camera.projection_matrix();
        let view_proj = proj * view;
        let uniforms = Uniforms {
            view_proj: view_proj.to_cols_array_2d(),
            light_direction: light.direction,
            _pad1: 0,
            light_color: light.color,
            light_intensity: light.intensity,
        };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[uniforms]));
    }

    pub fn render_animated<'a>(
        &'a self,
        render_pass: &mut RenderPass<'a>,
        instance_manager: &'a InstanceManager,   // добавлен 'a
    ) -> Result<()> {
        render_pass.set_pipeline(&self.animated_pipeline);
        render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        render_pass.set_bind_group(2, instance_manager.bone_bind_group(), &[]);

        for ((_model_handle, _), group) in instance_manager.groups() {
            for (mesh_handle, material_bg) in &group.submeshes {
                
                let gpu_mesh = &instance_manager.mesh_pool[*mesh_handle];
//                let gpu_mesh = resource_manager.get_gpu_mesh(*mesh_handle)
//                    .ok_or_else(|| anyhow::anyhow!("GPU mesh not found"))?;
                render_pass.set_bind_group(3, material_bg, &[]);
                render_pass.set_bind_group(1, &group.instance_bind_group, &[]);
                render_pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
                render_pass.set_index_buffer(gpu_mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                /*if gpu_mesh.num_indices == 0 {
                    eprintln!("Mesh has no indices!");
                }*/
                render_pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..group.instances.len() as u32);
            }
        }
        Ok(())
    }

    pub fn render_static<'a>(
        &'a self,
        render_pass: &mut RenderPass<'a>,
        instance_manager: &'a InstanceManager,   // добавлен 'a
    ) -> Result<()> {
        render_pass.set_pipeline(&self.static_pipeline);
        render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);

        for ((_mesh_handle, _, _), group) in instance_manager.static_groups() {
            let gpu_mesh = &instance_manager.mesh_pool[group.mesh_index];
            //let gpu_mesh = resource_manager.get_gpu_mesh(*mesh_handle)
            //    .ok_or_else(|| anyhow::anyhow!("GPU mesh not found for static object"))?;            
            render_pass.set_bind_group(2, &group.material_bind_group, &[]);
            render_pass.set_bind_group(1, &group.bind_group, &[]);
            render_pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
            render_pass.set_index_buffer(gpu_mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..group.instances.len() as u32);
        }
        Ok(())
    }

    pub fn depth_view(&self) -> &TextureView { &self.depth_view }

    pub fn resize(&mut self, device: &Device, width: u32, height: u32) {


        self.depth_texture = device.create_texture(&TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.depth_view = self.depth_texture.create_view(&wgpu::TextureViewDescriptor::default());
    }
        
}