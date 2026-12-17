use anyhow::Result;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor, Buffer,
    BufferUsages, Device, Queue, RenderPass, RenderPipeline, SurfaceConfiguration,
    Texture, TextureDescriptor, TextureDimension, TextureUsages, TextureView,
};
use wgpu::util::DeviceExt;
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::lighting::DirectionalLightUniform;
use crate::core::gaphics::gl::new::{animated, static_};
use crate::core::gaphics::gl::new::instance_manager::InstanceManager;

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

pub struct InstancedRenderer {
    uniform_bind_group: BindGroup,
    uniform_buffer: Buffer,
    depth_texture: Texture,
    depth_view: TextureView,
    picking_uniform_buffer: Buffer,
    picking_uniform_bind_group: BindGroup,
    animated_renderer: animated::AnimatedRenderer,
    static_renderer: static_::StaticRenderer,
}

impl InstancedRenderer {
    pub fn new(device: &Device, config: &SurfaceConfiguration, instance_manager: &InstanceManager) -> Result<Self> {
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Instanced Uniform Buffer"),
            contents: bytemuck::cast_slice(&[Uniforms::default()]),
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        let uniform_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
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

        let picking_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Picking Uniform Buffer"),
            contents: bytemuck::cast_slice(&[0u32, 0u32]),
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        let picking_uniform_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("Picking Uniform Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let picking_uniform_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Picking Uniform Bind Group"),
            layout: &picking_uniform_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: picking_uniform_buffer.as_entire_binding(),
            }],
        });

        let animated_renderer = animated::AnimatedRenderer::new(
            device, config,
            &uniform_layout,
            instance_manager.instance_layout(),
            instance_manager.bone_layout(),
            instance_manager.material_layout(),
            &picking_uniform_layout,
        );
        let static_renderer = static_::StaticRenderer::new(
            device, config,
            &uniform_layout,
            instance_manager.static_instance_layout(),
            instance_manager.material_layout(),
            &picking_uniform_layout,
        );

        let depth_texture = device.create_texture(&TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            uniform_bind_group,
            uniform_buffer,
            depth_texture,
            depth_view,
            picking_uniform_buffer,
            picking_uniform_bind_group,
            animated_renderer,
            static_renderer,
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

    pub fn update_picking_uniform(&self, queue: &Queue, instance_id: u32, alpha_threshold: f32) {
        let data = [instance_id, alpha_threshold.to_bits()];
        queue.write_buffer(&self.picking_uniform_buffer, 0, bytemuck::cast_slice(&data));
    }

    pub fn picking_uniform_bind_group(&self) -> &BindGroup { &self.picking_uniform_bind_group }

    pub fn render_animated<'a>(&'a self, render_pass: &mut RenderPass<'a>, instance_manager: &'a InstanceManager, is_picking: bool) -> Result<()> {
        self.animated_renderer.render(render_pass, &self.uniform_bind_group, &instance_manager.animated, &instance_manager.mesh_pool, is_picking, &self.picking_uniform_bind_group)
    }

    pub fn render_static_split<'a>(
        &'a self,
        render_pass: &mut RenderPass<'a>,
        instance_manager: &'a InstanceManager,
        is_picking: bool,
    ) -> Result<()> {
        // Phase E-lite draw/pick order: ground static batch (stable version → buffers never
        // re-uploaded while its version is stable) first, then the actors static batch, then
        // (render_frame/pick) the animated batch. Same private bind groups as render_static.
        self.static_renderer.render(render_pass, &self.uniform_bind_group, &instance_manager.static_ground, &instance_manager.mesh_pool, is_picking, &self.picking_uniform_bind_group)?;
        self.static_renderer.render(render_pass, &self.uniform_bind_group, &instance_manager.static_, &instance_manager.mesh_pool, is_picking, &self.picking_uniform_bind_group)?;
        Ok(())
    }

    pub fn render_static<'a>(&'a self, render_pass: &mut RenderPass<'a>, instance_manager: &'a InstanceManager, is_picking: bool) -> Result<()> {
        self.static_renderer.render(render_pass, &self.uniform_bind_group, &instance_manager.static_, &instance_manager.mesh_pool, is_picking, &self.picking_uniform_bind_group)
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