use std::sync::Arc;
use anyhow::Result;
use winit::window::Window;
use wgpu::{Device, Queue, Instance, Adapter, Surface, SurfaceConfiguration};

use crate::core::resource::ResourceManager;
use crate::core::resource::provider::ResourceProvider;
use crate::core::tactical::scene::scene::Scene;
use crate::core::tactical::gl::camera::Camera;
use crate::core::tactical::gl::lighting::DirectionalLightUniform;
use crate::core::tactical::gl::new::instance_manager::InstanceManager;
use crate::core::tactical::gl::new::instanced_renderer::InstancedRenderer;
use crate::core::tactical::gl::new::picking::PickingManager;
use crate::core::gaphics::common::gl_types::SkinMode;
use super::engine::RenderEngine;

pub struct TacticalRenderEngine {
    // Low-level GPU state — приватно, main не видит.
    device: Arc<Device>,
    queue: Arc<Queue>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,

    // Подсистемы рендера.
    instance_manager: InstanceManager,
    renderer: InstancedRenderer,
    picking: PickingManager,

    // Состояние вида.
    camera: Camera,
    light: DirectionalLightUniform,
}

impl TacticalRenderEngine {
    pub async fn new(
        window: Arc<Window>,
        resources: Arc<dyn ResourceProvider + Send + Sync>,
    ) -> Result<Self> {
        // --- GPU init (бывший GraphicsContext + surface) ---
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
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("Main Device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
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

        // --- Подсистемы рендера ---
        let instance_manager = InstanceManager::new(
            Arc::clone(&device),
            Arc::clone(&queue),
            resources,
        );
        let renderer = InstancedRenderer::new(&device, &config, &instance_manager)?;
        let picking = PickingManager::new(&device, config.width, config.height);

        // --- Вид ---
        let camera = Camera::new(config.width as f32 / config.height as f32);
        let light = DirectionalLightUniform::new(
            glam::Vec3::new(0.5, 1.0, 0.3).normalize(),
            glam::Vec3::new(1.0, 0.95, 0.9),
            1.2,
        );

        Ok(Self {
            device,
            queue,
            surface,
            config,
            instance_manager,
            renderer,
            picking,
            camera,
            light,
        })
    }
}

impl RenderEngine for TacticalRenderEngine {
    fn update_scene(
        &mut self,
        scene: &Scene,
        resources: &ResourceManager,
        time: f32,
    ) -> Result<()> {
        self.instance_manager.update_from_scene(scene, resources, time)
    }

    fn render_frame(&mut self) -> Result<()> {
        // Uniform'ы обновляются здесь же — единая точка.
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

            // Единый путь рендера — и для main, и для picking.
            // (требует Фазы 5 из предыдущего плана — фасада render_scene)
            self.renderer.render_scene(&mut pass, &self.instance_manager, false)?;
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }

    fn pick(&mut self, x: u32, y: u32) -> Option<u32> {
        self.picking.pick(
            &self.device,
            &self.queue,
            &self.renderer,
            &self.instance_manager,
            x, y,
            self.config.width,
            self.config.height,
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
    fn device_handle(&self) -> Arc<Device> { Arc::clone(&self.device) }
    fn queue_handle(&self) -> Arc<Queue> { Arc::clone(&self.queue) }
}
