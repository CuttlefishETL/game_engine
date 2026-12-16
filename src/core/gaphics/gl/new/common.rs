// new/common.rs — 96-byte per-instance data (push-model path).
// Layout: model_matrix: 4×f32x4 @0..63 · bone_offset: u32 @64..67 · _pad1: [u32;3] @68..79
//         color: f32x4 @80..95. Stride 96 (must match shaders/*.wgsl InstanceData).

use glam::Mat4;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceData {
    pub model_matrix: [[f32; 4]; 4],
    pub bone_offset: u32,
    pub _pad1: [u32; 3],
    pub color: [f32; 4],
}

impl Default for InstanceData {
    fn default() -> Self {
        Self {
            model_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            bone_offset: 0,
            _pad1: [0u32; 3],
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

pub fn vertex_buffer_layout(instance: bool) -> wgpu::VertexBufferLayout<'static> {
    let mut attributes: Vec<wgpu::VertexAttribute> = Vec::new();
    if instance {
        // model_matrix: 4 × Float32x4 @ 0 / 16 / 32 / 48 (locations 3..6)
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 3 });
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 4 });
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 5 });
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 6 });
        // bone_offset: Uint32 @ 64 (location 7); _pad1: Uint32x3 @ 68 (location 8)
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 64, shader_location: 7 });
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x3, offset: 68, shader_location: 8 });
        // color: Float32x4 @ 80 (location 9)
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 9 });
    } else {
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 });
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 });
        attributes.push(wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 });
    }
    wgpu::VertexBufferLayout {
        array_stride: if instance { 96 } else { 32 },
        step_mode: if instance { wgpu::VertexStepMode::Instance } else { wgpu::VertexStepMode::Vertex },
        attributes: &attributes,
    }
}