use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::core::gaphics::common::structures::Uniforms;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct LineVertex {
    position: [f32; 3],
}

pub struct BoneRenderer {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    num_vertices: u32,
    uniform_bind_group: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
}

impl BoneRenderer {
    pub fn new(
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        uniform_bind_group_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        // Шейдер для линий
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Bone Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("../shaders/bone_shader.wgsl"))),
        });

        // Layout для пайплайна (один uniform)
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Bone Pipeline Layout"),
            bind_group_layouts: &[uniform_bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Bone Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                }],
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
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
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

        // Буфер для вершин (пока пустой, заполним позже)
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Bone Vertex Buffer"),
            size: 1024 * std::mem::size_of::<LineVertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Uniform для камеры – используем ту же bind group, что и для модели, но в шейдере
        // мы будем брать только view_proj. Для этого нужно иметь доступ к существующему uniform.
        // Проще создать отдельный uniform для камеры, но чтобы не усложнять, мы будем использовать
        // существующий uniform_bind_group (который содержит view_proj и model). В шейдере
        // костей мы игнорируем model. Однако для этого uniform_bind_group должен иметь layout
        // с тем же binding 0. Мы не создаём здесь новый uniform, а будем использовать переданный
        // извне в render().
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Bone Uniform Buffer (dummy)"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Bone Uniform Bind Group"),
            layout: uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        Self {
            pipeline,
            vertex_buffer,
            num_vertices: 0,
            uniform_bind_group,
            uniform_buffer,
        }
    }

    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        global_matrices: &[glam::Mat4],
        joint_parents: &[Option<usize>],
    ) {
        // Строим список рёбер (линий) между родителем и ребёнком
        let mut vertices = Vec::new();
        for (child_idx, parent_opt) in joint_parents.iter().enumerate() {
            if let Some(parent_idx) = parent_opt {
                let child_pos = global_matrices[child_idx].col(3);
                let parent_pos = global_matrices[*parent_idx].col(3);
                vertices.push(LineVertex {
                    position: [parent_pos.x, parent_pos.y, parent_pos.z],
                });
                vertices.push(LineVertex {
                    position: [child_pos.x, child_pos.y, child_pos.z],
                });
            }
        }

        self.num_vertices = vertices.len() as u32;
        if self.num_vertices > 0 {
            // Обновляем буфер
            queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(&vertices));
        }
    }

    pub fn render<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>, uniform_bind_group: &'a wgpu::BindGroup) {
        if self.num_vertices == 0 {
            return;
        }
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, uniform_bind_group, &[]);
        render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        render_pass.draw(0..self.num_vertices, 0..1);
    }
}