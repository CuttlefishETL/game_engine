//! Модуль для GPU picking (выбор объектов под курсором мыши).
//! Использует отдельный рендер-проход в offscreen текстуру, где каждый пиксель кодирует ID инстанса.

use anyhow::Result;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer, BufferDescriptor,
    BufferUsages, Device, Queue, RenderPipeline, SurfaceConfiguration,
    Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
};
use wgpu::util::DeviceExt;

use crate::common::provider::ResourceProvider;
use crate::core::gaphics::common::structures::Vertex;
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::instance_manager::InstanceManager;

// -----------------------------------------------------------------------------
// Структура per-instance данных для picking (только матрица и ID)
// -----------------------------------------------------------------------------
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct PickInstanceData {
    model_matrix: [[f32; 4]; 4], // 64 байта
    id: u32,                     // 4
    _padding: [u32; 3],          // 12 (выравнивание до 80 байт)
}

// -----------------------------------------------------------------------------
// Тип вызова отрисовки: анимированный (через ModelAsset) или статический (прямой меш)
// -----------------------------------------------------------------------------
enum DrawCall {
    Animated {
        mesh_index: usize,
        bind_idx: usize,
        instance_count: u32,
    },
    Static {
        mesh_index: usize,
        bind_idx: usize,
        instance_count: u32,
    },
}

// -----------------------------------------------------------------------------
// Публичный менеджер picking
// -----------------------------------------------------------------------------
pub struct PickingManager {
    texture: Texture,
    texture_view: TextureView,
    pipeline: RenderPipeline,
    instance_layout: BindGroupLayout,
    uniform_bind_group: BindGroup,
    uniform_buffer: Buffer,
    // Для временных буферов, создаваемых при каждом вызове pick()
    temp_buffers: Vec<Buffer>,
    temp_bind_groups: Vec<BindGroup>,
}

impl PickingManager {
    /// Создаёт новый PickingManager.
    pub async fn new(
        device: &Device,
        config: &SurfaceConfiguration,
        camera: &Camera,
    ) -> Result<Self> {
        // 1. Uniform buffer (view_proj)
        let view_proj = camera.projection_matrix() * camera.view_matrix();
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Picking Uniform Buffer"),
            contents: bytemuck::cast_slice(&[view_proj.to_cols_array_2d()]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let uniform_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Picking Uniform Bind Group"),
            layout: &uniform_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // 2. Layout для per-instance данных (PickInstanceData)
        let instance_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Picking Instance Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        // 3. Шейдер (встраиваем как строку)
        let shader_src = r#"
struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) joints: vec4<u32>,
    @location(3) weights: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) @interpolate(flat) instance_id: u32,
};

struct Uniforms {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct PickInstanceData {
    model_matrix: mat4x4<f32>,
    id: u32,
};
@group(1) @binding(0) var<storage> instances: array<PickInstanceData>;

@vertex
fn vs_main(in: VertexInput, @builtin(instance_index) instance_idx: u32) -> VertexOutput {
    let instance = instances[instance_idx];
    let world_position = instance.model_matrix * vec4(in.position, 1.0);
    let clip_position = uniforms.view_proj * world_position;
    var output: VertexOutput;
    output.clip_position = clip_position;
    output.instance_id = instance.id;
    return output;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<u32> {
    return vec4<u32>(in.instance_id, 0, 0, 0);
}
"#;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Picking Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(shader_src)),
        });

        // 4. Pipeline layout
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Picking Pipeline Layout"),
            bind_group_layouts: &[&uniform_layout, &instance_layout],
            push_constant_ranges: &[],
        });

        // 5. Pipeline
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Picking Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 12,
                            shader_location: 1,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Uint32x4,
                            offset: 24,
                            shader_location: 2,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 40,
                            shader_location: 3,
                        },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: TextureFormat::Rgba32Uint,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None, // Для picking culling не нужен
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        // 6. Текстура для picking (RGBA32Uint)
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("Picking Texture"),
            size: wgpu::Extent3d {
                width: config.width,
                height: config.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba32Uint,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            texture,
            texture_view,
            pipeline,
            instance_layout,
            uniform_bind_group,
            uniform_buffer,
            temp_buffers: Vec::new(),
            temp_bind_groups: Vec::new(),
        })
    }

    /// Обновляет uniform-буфер (матрицу view_proj) для текущей камеры.
    pub fn update_uniforms(&mut self, queue: &Queue, camera: &Camera) {
        let view_proj = camera.projection_matrix() * camera.view_matrix();
        let data = view_proj.to_cols_array_2d();
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[data]));
    }

    /// Обрабатывает анимированные группы InstanceManager, создаёт временные буферы и
    /// добавляет соответствующие DrawCall'и в переданный вектор.
    fn add_animated_draw_calls(
        &mut self,
        device: &Device,
        instance_manager: &InstanceManager,   // используйте полный тип, если нужно
        draw_calls: &mut Vec<DrawCall>,
    ) {
        /*
        instance_manager.for_each_animated_draw_call(|matrices, ids, submeshes| {
            if matrices.is_empty() {
                return;
            }
            let pick_data: Vec<PickInstanceData> = matrices
                .iter()
                .zip(ids.iter())
                .map(|(mat, id)| PickInstanceData {
                    model_matrix: mat.to_cols_array_2d(),
                    id: *id,
                    _padding: [0, 0, 0],
                })
                .collect();

            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Picking Animated Temp Buffer"),
                contents: bytemuck::cast_slice(&pick_data),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Picking Animated Temp Bind Group"),
                layout: &self.instance_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });

            let bind_idx = self.temp_bind_groups.len();
            self.temp_buffers.push(buffer);
            self.temp_bind_groups.push(bind_group);

            /*
            // Для каждого submesh (каждый меш модели) создаём отдельный DrawCall
            for (mesh_idx, _material_bg) in submeshes {
                draw_calls.push(DrawCall::Animated {
                    mesh_index: mesh_idx,
                    bind_idx,
                    instance_count: pick_data.len() as u32,
                });
            }
             */
        });
         */
    }

    /// Обрабатывает статические группы InstanceManager, создаёт временные буферы и
    /// добавляет соответствующие DrawCall'и в переданный вектор.
    fn add_static_draw_calls(
        &mut self,
        device: &Device,
        instance_manager: &InstanceManager,
        draw_calls: &mut Vec<DrawCall>,
    ) {
        /*
        instance_manager.for_each_static_draw_call(|mesh_index, matrices, ids, _material_bg| {
            if matrices.is_empty() {
                return;
            }
            let pick_data: Vec<PickInstanceData> = matrices
                .iter()
                .zip(ids.iter())
                .map(|(mat, id)| PickInstanceData {
                    model_matrix: mat.to_cols_array_2d(),
                    id: *id,
                    _padding: [0, 0, 0],
                })
                .collect();

            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Picking Static Temp Buffer"),
                contents: bytemuck::cast_slice(&pick_data),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Picking Static Temp Bind Group"),
                layout: &self.instance_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });

            let bind_idx = self.temp_bind_groups.len();
            self.temp_buffers.push(buffer);
            self.temp_bind_groups.push(bind_group);

            draw_calls.push(DrawCall::Static {
                mesh_index,
                bind_idx,
                instance_count: pick_data.len() as u32,
            });
        });
         */
    }

    /// Выполняет picking: рендерит все объекты в offscreen текстуру,
    /// читает пиксель под координатами (mouse_x, mouse_y) и возвращает ID объекта.
    pub fn pick<T: ResourceProvider>(
        &mut self,
        device: &Device,
        queue: &Queue,
        instance_manager: &InstanceManager,
        resource_manager: &T,
        mouse_x: u32,
        mouse_y: u32,
        width: u32,
        height: u32,
        depth_view: &TextureView,
    ) -> Option<u32> {
        if mouse_x >= width || mouse_y >= height {
            println!(
                "Invalid pick coordinates: ({}, {}) vs size {}x{}",
                mouse_x, mouse_y, width, height
            );
            return None;
        }

        // Очищаем временные буферы от предыдущего вызова
        self.temp_buffers.clear();
        self.temp_bind_groups.clear();

        let mut draw_calls: Vec<DrawCall> = Vec::new();

         // Заполняем draw_calls через вспомогательные методы
        self.add_animated_draw_calls(device, instance_manager, &mut draw_calls);
        self.add_static_draw_calls(device, instance_manager, &mut draw_calls);
        
        if draw_calls.is_empty() {
            return None;
        }

        // ----- 3. Рендер в offscreen текстуру -----
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Picking Encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Picking Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.texture_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);

            for call in draw_calls {
                match call {
                    DrawCall::Animated {
                        //model_handle,
                        bind_idx,
                        instance_count,
                        mesh_index,
                    } => {
                        /*
                        let model_asset = match resource_manager.get_model_asset(model_handle) {
                            Some(asset) => asset,
                            None => continue,
                        };
                        // Рисуем ВСЕ меши модели
                        for (mesh_handle, _material_handle) in &model_asset.meshes {
                            let gpu_mesh = match resource_manager.get_gpu_mesh(*mesh_handle) {
                                Some(m) => m,
                                None => continue,
                            };
                            let bind_group = &self.temp_bind_groups[bind_idx];
                            pass.set_bind_group(1, bind_group, &[]);
                            pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
                            pass.set_index_buffer(
                                gpu_mesh.index_buffer.slice(..),
                                wgpu::IndexFormat::Uint32,
                            );
                            pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..instance_count);
                        }
                         */
                    }
                    DrawCall::Static {
                        //mesh_handle,
                        bind_idx,
                        instance_count,
                        mesh_index,
                    } => {
                        /*
                        let gpu_mesh = match resource_manager.get_gpu_mesh(mesh_handle) {
                            Some(m) => m,
                            None => continue,
                        };
                        let bind_group = &self.temp_bind_groups[bind_idx];
                        pass.set_bind_group(1, bind_group, &[]);
                        pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
                        pass.set_index_buffer(
                            gpu_mesh.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..instance_count);
                         */
                    }
                }
            }
        }
        queue.submit(Some(encoder.finish()));

        // ----- 4. Чтение пикселя из текстуры -----
        let buffer_size = 4 * 4; // 16 байт (RGBA32Uint)
        let read_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Picking Read Buffer"),
            size: buffer_size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut copy_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Picking Copy Encoder"),
        });
        copy_encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: mouse_x,
                    y: mouse_y,
                    z: 0,
                },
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
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(copy_encoder.finish()));

        // Синхронное чтение (блокирующее)
        let buffer_slice = read_buffer.slice(..);
        buffer_slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::Maintain::Wait);
        let data = buffer_slice.get_mapped_range();

        let result = if data.len() >= 4 {
            let id_bytes: [u8; 4] = [data[0], data[1], data[2], data[3]];
            let id = u32::from_le_bytes(id_bytes);
            if id == 0 {
                None
            } else {
                Some(id)
            }
        } else {
            None
        };

        // Не забываем дропнуть mapped range, чтобы буфер можно было удалить
        drop(data);
        read_buffer.unmap();

        result
    }

    /// Изменяет размер текстуры при изменении размеров окна
    pub fn resize(&mut self, device: &Device, width: u32, height: u32) {
        let new_texture = device.create_texture(&TextureDescriptor {
            label: Some("Picking Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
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