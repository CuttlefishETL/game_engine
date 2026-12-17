// core/gaphics/render/tactical.rs
//
// TacticalRenderEngine — concrete implementation of `RenderEngine`.
//
// Owns all GPU resources: `Arc<Device>`, `Arc<Queue>`, the output target
// (window surface or offscreen texture), and all sub-systems. External code
// (main, examples, tests) never touches wgpu primitives directly.
//
// Written against the post-B.3 API:
//   * `InstanceManager::new(Arc<Device>, Arc<Queue>)` (2 args, no ResourceProvider)
//   * `InstanceManager::register_mesh/material/skeleton/animation`
//   * `InstanceManager::sync_render_scene(&RenderScene)`
//   * `InstanceManager::set_skin_mode` / `skin_mode`
//   * `InstancedRenderer` / `PickingManager` in `gl::new::*`
//   * new object-safe `RenderEngine` trait (see `render/engine.rs`)

use std::sync::Arc;

use anyhow::Result;
use winit::window::Window;
use wgpu::{
    Device, Instance, Queue, Surface, SurfaceConfiguration, Texture,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDescriptor,
};

use crate::common::commons::Handle;
use crate::core::gaphics::common::gl_types::SkinMode;
use crate::core::gaphics::common::types::{RawAnimation, RawMaterial, RawMesh, RawSkeleton};
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::lighting::DirectionalLightUniform;
use crate::core::gaphics::gl::new::instance_manager::InstanceManager;
use crate::core::gaphics::gl::new::instanced_renderer::InstancedRenderer;
use crate::core::gaphics::gl::new::picking::PickingManager;
use crate::core::gaphics::render::engine::RenderEngine;
use crate::core::gaphics::render::scene::RenderScene;

/// Where frames are rendered to.
enum OutputTarget {
    /// Window surface — `frame.present()` each frame.
    Surface(Surface<'static>),

    /// Offscreen RGBA texture — for tests and headless examples.
    /// No `present()`; the frame stays in the texture.
    Offscreen(Texture),
}

pub struct TacticalRenderEngine {
    device: Arc<Device>,
    queue: Arc<Queue>,
    target: OutputTarget,
    config: SurfaceConfiguration,

    instance_manager: InstanceManager,
    renderer: InstancedRenderer,
    picking: PickingManager,

    camera: Camera,
    light: DirectionalLightUniform,
    screen_tex: Texture,
    traced_frame: std::sync::atomic::AtomicBool,
}

impl TacticalRenderEngine {
    /// Create an engine backed by a window surface.
    pub async fn new(window: Arc<Window>) -> Result<Self> {
        let instance = Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone())?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| anyhow::anyhow!("No suitable graphics adapter"))?;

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
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_DST,
            format: surface.get_capabilities(&adapter).formats[0],
            width: size.width,
            height: size.height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let screen_tex = Self::make_screen_tex(&device, config.width, config.height, config.format);

        let (instance_manager, renderer, picking, camera, light) =
            Self::build_subsystems(&device, &queue, &config)?;

        Ok(Self {
            device,
            queue,
            target: OutputTarget::Surface(surface),
            config,
            screen_tex,
            traced_frame: std::sync::atomic::AtomicBool::new(false),
            instance_manager,
            renderer,
            picking,
            camera,
            light,
        })
    }

    fn make_screen_tex(device: &Device, width: u32, height: u32, format: TextureFormat) -> Texture {
        device.create_texture(&TextureDescriptor {
            label: Some("Screen Readback"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    /// Create an engine that renders to an offscreen texture.
    /// No winit window required — used by tests and `examples/minimal.rs`.
    pub async fn new_headless(width: u32, height: u32) -> Result<Self> {
        let instance = Instance::new(wgpu::InstanceDescriptor::default());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| anyhow::anyhow!("No suitable headless adapter"))?;

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("Headless Device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await?;
        let device = Arc::new(device);
        let queue = Arc::new(queue);

        let format = TextureFormat::Bgra8UnormSrgb;
        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_DST,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };

        let color_texture = Self::create_offscreen_texture(&device, width, height, format);
        let screen_tex = Self::make_screen_tex(&device, width, height, format);

        let (instance_manager, renderer, picking, camera, light) =
            Self::build_subsystems(&device, &queue, &config)?;

        Ok(Self {
            device,
            queue,
            target: OutputTarget::Offscreen(color_texture),
            config,
            screen_tex,
            traced_frame: std::sync::atomic::AtomicBool::new(false),
            instance_manager,
            renderer,
            picking,
            camera,
            light,
        })
    }

    fn create_offscreen_texture(
        device: &Device,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Texture {
        device.create_texture(&TextureDescriptor {
            label: Some("Headless Color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn build_subsystems(
        device: &Arc<Device>,
        queue: &Arc<Queue>,
        config: &SurfaceConfiguration,
    ) -> Result<(
        InstanceManager,
        InstancedRenderer,
        PickingManager,
        Camera,
        DirectionalLightUniform,
    )> {
        let instance_manager = InstanceManager::new(Arc::clone(device), Arc::clone(queue))?;
        let renderer = InstancedRenderer::new(device.as_ref(), config, &instance_manager)?;
        let picking = PickingManager::new(device.as_ref(), config.width, config.height);
        let camera = Camera::new(config.width as f32 / config.height as f32);
        let light = DirectionalLightUniform::new(
            glam::Vec3::new(0.5, 1.0, 0.3).normalize(),
            glam::Vec3::new(1.0, 0.95, 0.9),
            1.2,
        );
        Ok((instance_manager, renderer, picking, camera, light))
    }
}

impl RenderEngine for TacticalRenderEngine {
    // ---- Per-frame ----

    fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()> {
        self.instance_manager.sync_render_scene(scene)
    }

    fn register_texture(&mut self, handle: Handle, rgba: &[u8], width: u32, height: u32) -> Result<()> {
        self.instance_manager.register_texture(handle, rgba, width, height)
    }

    /// Phase E-lite batch sync: ground tiles (stable version → never re-uploaded after first sync).
    fn sync_render_ground(&mut self, scene: &RenderScene) -> Result<()> {
        self.instance_manager.sync_render_ground(scene)
    }

    /// Phase E-lite batch sync: animated actors batch (skinning Some → animated manager,
    /// rigid None → actors static manager). Version bumped by animation each sync.
    fn sync_render_actors(&mut self, scene: &RenderScene) -> Result<()> {
        self.instance_manager.sync_render_actors(scene)
    }

    fn render_frame(&mut self) -> Result<()> {
        // 1. Camera / light uniforms.
        self.renderer
            .update_uniforms(&self.queue, &self.camera, &self.light);

        // 2. Acquire surface frame (present only); drawing always goes to screen_tex view.
        let surface_frame = match &self.target {
            OutputTarget::Surface(surface) => {
                let frame = surface.get_current_texture()?;
                let _view = frame.texture.create_view(&TextureViewDescriptor::default());
                Some(frame)
            }
            OutputTarget::Offscreen(_) => None,
        };
        let color_view = self.screen_tex.create_view(&TextureViewDescriptor::default());

        // 3. Render pass.
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Main Encoder"),
            });
        {
            if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
                eprintln!("[TRACE_GPU] frame pass color_fmt={:?} w={} h={} depth_fmt=Depth32Float(gpu) present={:?}", self.config.format, self.config.width, self.config.height, self.config.present_mode);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Main Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // TRACE: bright-green clear proves the color attachment path (surface + store)
                        // is alive. If the window shows GREEN, drawing works and the quad fragment
                        // path is the only suspect; if it stays BLACK, color writes to the
                        // surface are dead entirely (attachment/format/ viewport), not the mesh.
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.05, g: 0.85, b: 0.1, a: 1.0 }),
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

            // Phase E-lite: ground static batch → actors static batch → animated (same order as pick pass).
            self.renderer
                .render_static_split(&mut pass, &self.instance_manager, false)?;
            self.renderer
                .render_animated(&mut pass, &self.instance_manager, false)?;
        }

        // 3b. Blit screen_tex -> swapchain texture (surface path).
        if let Some(ref frame) = surface_frame {
            encoder.copy_texture_to_texture(
                    wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },
                );
        }
        // 4. Submit + present — surface only.
        self.queue.submit(Some(encoder.finish()));
        if let Some(frame) = surface_frame {
            frame.present();
        }
        Ok(())
    }

    fn pick(&mut self, x: u32, y: u32) -> Option<u32> {
        self.picking.pick(
            &self.device,
            &self.queue,
            &self.renderer,
            &self.instance_manager,
            x,
            y,
            self.config.width,
            self.config.height,
        )
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width;
        self.config.height = height;

        match &mut self.target {
            OutputTarget::Surface(surface) => {
                surface.configure(&self.device, &self.config);
            }
            OutputTarget::Offscreen(texture) => {
                *texture = Self::create_offscreen_texture(
                    &self.device,
                    width,
                    height,
                    self.config.format,
                );
            }
        }

        self.renderer.resize(&self.device, width, height);
        self.picking.resize(&self.device, width, height);
        self.screen_tex = Self::make_screen_tex(&self.device, width, height, self.config.format);
        self.config.width = width;
        self.config.height = height;
        self.camera.set_aspect(width, height);
    }

    fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    // ---- View ----

    fn camera_mut(&mut self) -> &mut Camera {
        &mut self.camera
    }

    fn camera(&self) -> &Camera {
        &self.camera
    }

    fn set_light(&mut self, light: DirectionalLightUniform) {
        self.light = light;
    }

    fn light(&self) -> &DirectionalLightUniform {
        &self.light
    }

    fn set_skin_mode(&mut self, mode: SkinMode) {
        self.instance_manager.set_skin_mode(mode);
    }

    fn skin_mode(&self) -> SkinMode {
        self.instance_manager.skin_mode()
    }

    // ---- Push: one-time resource registration ----

    fn register_mesh(&mut self, handle: Handle, raw: RawMesh) -> Result<usize> {
        self.instance_manager.register_mesh(handle, raw)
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
    fn read_pixel(&mut self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.config.width || y >= self.config.height { return None; }
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("Readback 1x1"), size: 4, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("Readback") });
            enc.copy_texture_to_buffer(
                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
                wgpu::ImageCopyBuffer { buffer: &buf, layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: None, rows_per_image: None } },
                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 });
            self.queue.submit(Some(enc.finish()));
            let slice = buf.slice(..);
            let (tx, rx) = std::sync::mpsc::channel::<bool>();
            slice.map_async(wgpu::MapMode::Read, move |res| { let _ = tx.send(res.is_ok()); });
            self.device.poll(wgpu::Maintain::Wait);
            if rx.recv_timeout(std::time::Duration::from_secs(5)).ok() != Some(true) { return None; }
            let mapped = buf.slice(..).get_mapped_range();
            let bytes: &[u8] = &mapped;
            let out = if bytes.len() >= 4 { Some([bytes[0], bytes[1], bytes[2], bytes[3]]) } else { None };
            drop(mapped);
            buf.unmap();
            out
        }));
        match res {
            Ok(v) => v,
            Err(_) => { eprintln!("[TRACE_GPU] read_pixel panicked (map_async) -> None"); None }
        }
    }
}

