use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct DirectionalLightUniform {
    pub direction: [f32; 3],
    pub _padding1: u32,      // выравнивание до 16 байт
    pub color: [f32; 3],
    pub intensity: f32,
}

impl DirectionalLightUniform {
    pub fn new(direction: Vec3, color: Vec3, intensity: f32) -> Self {
        Self {
            direction: direction.normalize().into(),
            _padding1: 0,
            color: color.into(),
            intensity,
        }
    }
}

pub struct DirectionalLight {
    uniform: DirectionalLightUniform,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    layout: wgpu::BindGroupLayout,
}

impl DirectionalLight {
    /// Создаёт источник света и его GPU-ресурсы.
    pub fn new(device: &wgpu::Device, initial: DirectionalLightUniform) -> Self {
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Directional Light Buffer"),
            contents: bytemuck::cast_slice(&[initial]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Directional Light Layout"),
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
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Directional Light Bind Group"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });

        Self {
            uniform: initial,
            buffer,
            bind_group,
            layout,
        }
    }

    /// Обновляет параметры света на GPU.
    pub fn update(&mut self, queue: &wgpu::Queue, uniform: DirectionalLightUniform) {
        self.uniform = uniform;
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&[uniform]));
    }

    /// Вращает свет вокруг оси Y (азимут) и по вертикали (угол места).
    pub fn set_direction(&mut self, queue: &wgpu::Queue, direction: Vec3) {
        let mut new_uniform = self.uniform;
        new_uniform.direction = direction.normalize().into();
        self.update(queue, new_uniform);
    }

    /// Изменяет цвет и интенсивность.
    pub fn set_color_intensity(&mut self, queue: &wgpu::Queue, color: Vec3, intensity: f32) {
        let mut new_uniform = self.uniform;
        new_uniform.color = color.into();
        new_uniform.intensity = intensity;
        self.update(queue, new_uniform);
    }

    /// Возвращает bind group для установки в рендер-пассе.
    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    /// Возвращает layout для использования в пайплайне.
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }
}
