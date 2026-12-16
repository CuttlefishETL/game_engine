use glam::Mat4;

use crate::core::gaphics::common::structures::Vertex;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceData {
    pub model_matrix: [[f32; 4]; 4],
    pub bone_offset: u32,
    pub _pad1: [u32; 3],
    pub color: [f32; 4],
}

impl InstanceData {
    pub fn new(model_matrix: Mat4, bone_offset: u32, color: [f32; 4]) -> Self {
        Self {
            model_matrix: model_matrix.to_cols_array_2d(),
            bone_offset,
            _pad1: [0, 0, 0],
            color,
        }
    }
}

pub fn vertex_buffer_layout(animated: bool) -> wgpu::VertexBufferLayout<'static> {
    const fn make_attrs(animated: bool) -> &'static [wgpu::VertexAttribute] {
        if animated {
            &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 40, shader_location: 3 },
            ]
        } else {
            &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
            ]
        }
    }
    let stride = std::mem::size_of::<Vertex>() as u64;
    wgpu::VertexBufferLayout {
        array_stride: stride,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: make_attrs(animated),
    }
}