// core/gaphics/render/tactical.rs
use std::sync::Arc;
use anyhow::Result;
use winit::window::Window;
use wgpu::{Instance, Surface, SurfaceConfiguration, Device, Queue};

use crate::{common::commons::Handle, core::gaphics::{common::{gl_types::SkinMode, types::*}, gl::{camera::Camera, instance_manager::InstanceManager, instanced_renderer::InstancedRenderer, lighting::DirectionalLightUniform, picking::PickingManager, *}, render::RenderEngine}};
// ...

pub struct TacticalRenderEngine {
    device: Arc<Device>,
    queue: Arc<Queue>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    instance_manager: InstanceManager,
    renderer: InstancedRenderer,
    picking: PickingManager,
    camera: Camera,
    light: DirectionalLightUniform,
}

impl TacticalRenderEngine {
    pub async fn new(window: Arc<Window>) -> Result<Self> {
        // --- GPU init ---
        let instance = Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Main Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
            }, None)
            .await?;
        let device = Arc::new(device);
        let queue = Arc::new(queue);

        let size = window.inner_size();
        let config = SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface.get_capabilities(&adapter).formats[0],
            width: size.width,
            height: size.height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        // --- Подсистемы ---
        let instance_manager = InstanceManager::new(Arc::clone(&device), Arc::clone(&queue));
        let renderer = InstancedRenderer::new(&device, &config, &instance_manager)?;
        let picking = PickingManager::new(&device, config.width, config.height);
        let camera = Camera::new(config.width as f32 / config.height as f32);
        let light = DirectionalLightUniform::new(
            glam::Vec3::new(0.5, 1.0, 0.3).normalize(),
            glam::Vec3::new(1.0, 0.95, 0.9),
            1.2,
        );

        Ok(Self { device, queue, surface, config, instance_manager, renderer, picking, camera, light })
    }
}

impl RenderEngine for TacticalRenderEngine {
    fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()> {
        self.instance_manager.sync_render_scene(scene)
    }

    fn render_frame(&mut self) -> Result<()> {
        self.renderer.update_uniforms(&self.queue, &self.camera, &self.light);

        let frame = self.surface.get_current_texture()?;
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Main Encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Main Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.renderer.depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            // Единый путь рендера (см. Фазу 5 предыдущего плана — render_scene).
            self.renderer.render_static(&mut pass, &self.instance_manager, false)?;
            self.renderer.render_animated(&mut pass, &self.instance_manager, false)?;
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }

    fn pick(&mut self, x: u32, y: u32) -> Option<u32> {
        self.picking.pick(
            &self.device, &self.queue,
            &self.renderer, &self.instance_manager,
            x, y, self.config.width, self.config.height,
        )
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.renderer.resize(&self.device, width, height);
        self.picking.resize(&self.device, width, height);
        self.camera.set_aspect(width, height);
    }

    fn size(&self) -> (u32, u32) { (self.config.width, self.config.height) }
    fn camera_mut(&mut self) -> &mut Camera { &mut self.camera }
    fn camera(&self) -> &Camera { &self.camera }
    fn set_light(&mut self, light: DirectionalLightUniform) { self.light = light; }
    fn light(&self) -> &DirectionalLightUniform { &self.light }
    fn set_skin_mode(&mut self, mode: SkinMode) { self.instance_manager.set_skin_mode(mode); }
    fn skin_mode(&self) -> SkinMode { self.instance_manager.skin_mode() }

    fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> Result<usize> {
        Ok(self.instance_manager.register_mesh(handle, gpu_mesh))
    }
    fn register_material(&mut self, handle: Handle, raw: &RawMaterial) -> Result<()> {
        self.instance_manager.register_material(handle, raw);
        Ok(())
    }
    fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>) {
        self.instance_manager.register_skeleton(handle, skeleton);
    }
    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {
        self.instance_manager.register_animation(handle, animation);
    }
}