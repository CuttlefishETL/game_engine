use wgpu::{
    Buffer, BufferDescriptor, BufferUsages, CommandEncoderDescriptor, Device, Queue,
    Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
};
use crate::core::gaphics::gl::new::instanced_renderer::InstancedRenderer;
use crate::core::gaphics::gl::new::instance_manager::InstanceManager;

pub struct PickingManager {
    texture: Texture,
    texture_view: TextureView,
}

impl PickingManager {
    pub fn new(device: &Device, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("Picking Texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba32Uint,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self { texture, texture_view }
    }

    pub fn pick(
        &mut self,
        device: &Device,
        queue: &Queue,
        renderer: &InstancedRenderer,
        instance_manager: &InstanceManager,
        mouse_x: u32,
        mouse_y: u32,
        width: u32,
        height: u32,
    ) -> Option<u32> {
        if mouse_x >= width || mouse_y >= height {
            return None;
        }

        // Один encoder, один путь — как в wgpu_sui_v2
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("Picking Encoder"),
        });

        // Обновляем per-draw uniform (id=0, threshold=0) — в будущем сюда пойдёт конкретный id
        renderer.update_picking_uniform(queue, 0, 0.0);

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Picking Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.texture_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: renderer.depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            // Один вызов: статика + анимация через единый путь с is_picking=true
            // Phase E-lite split: ground static batch first, then actors static (else ground pick misses).
            if let Err(e) = renderer.render_static_split(&mut pass, instance_manager, true) {
                eprintln!("Static picking error: {}", e);
                return None;
            }
            if let Err(e) = renderer.render_animated(&mut pass, instance_manager, true) {
                eprintln!("Animated picking error: {}", e);
                return None;
            }
        }
        queue.submit(Some(encoder.finish()));

        // Копирование одного пикселя
        let buffer_size = 4 * 4;
        let read_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Picking Read Buffer"),
            size: buffer_size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut copy_encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("Picking Copy Encoder"),
        });
        copy_encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: mouse_x, y: mouse_y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &read_buffer,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: None,
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        queue.submit(Some(copy_encoder.finish()));

        let buffer_slice = read_buffer.slice(..);
        buffer_slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::Maintain::Wait);
        let data = buffer_slice.get_mapped_range();
        let id = if data.len() >= 4 {
            let bytes: [u8; 4] = [data[0], data[1], data[2], data[3]];
            let id_val = u32::from_le_bytes(bytes);
            if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
                eprintln!("[TRACE_GPU] pick_readback texel({},{}) raw_le_u32={id_val} -> {}", mouse_x, mouse_y, if id_val == 0 { "None(clear=0)" } else { "Some(id)" });
            }
            if id_val == 0 { None } else { Some(id_val) }
        } else {
            if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
                eprintln!("[TRACE_GPU] pick_readback texel({},{}) mapped_bytes={} (no 4-byte payload)", mouse_x, mouse_y, data.len());
            }
            None
        };
        drop(data);
        read_buffer.unmap();
        id
    }

    pub fn resize(&mut self, device: &Device, width: u32, height: u32) {
        let new_texture = device.create_texture(&TextureDescriptor {
            label: Some("Picking Texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba32Uint,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.texture = new_texture;
        self.texture_view = self.texture.create_view(&wgpu::TextureViewDescriptor::default());
    }
}