// new/InstanceManager.rs вЂ” push-model aggregator (B.3 target):
// - 2-arg new (Arc<Device>, Arc<Queue>), no ResourceProvider anywhere in the push path.
// - register_* for meshes/materials/skeletons/animations (one-time GPU/assoc caches).
// - sync_render_scene(&RenderScene) вЂ” partition flat instances into animated/static sub-managers.

use anyhow::Result;
use glam::Mat4;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer, BufferUsages, Device, Queue,
    RenderPass, RenderPipeline, SurfaceConfiguration, TextureFormat, Texture, TextureDescriptor,
    TextureDimension, TextureUsages, TextureView, TextureViewDescriptor, Sampler, SamplerDescriptor,
    Origin3d, ImageCopyTexture, ImageDataLayout,
};
use wgpu::util::DeviceExt;

use crate::common::commons::Handle;
use crate::core::gaphics::common::types::{GpuMesh, RawAnimation, RawMaterial, RawMesh, RawSkeleton};
use crate::core::gaphics::common::gl_types::SkinMode;
use crate::core::gaphics::gl::material_uniform::MaterialUniform;
use crate::core::gaphics::gl::new::{animated, common, static_};
use crate::core::gaphics::render::scene::{RenderInstance, RenderScene};

pub use common::InstanceData;
pub use animated::{AnimatedGroup, AnimatedInstanceManager, AnimatedRenderer};
pub use static_::{StaticGroup, StaticInstanceManager, StaticRenderer};

/// Per-instance pick/draw descriptor (mirrors `gl::instance_manager::InstanceInfo`).
pub struct InstanceInfo {
    pub mesh_handle: Handle,
    pub world_matrix: Mat4,
    pub instance_id: u32,
}

#[derive(Clone)]
pub struct MaterialGpu {
    pub buffer: Arc<Buffer>,
    pub bind_group: Arc<BindGroup>,
    pub texture_view: Option<Arc<TextureView>>,
    pub texture_sampler: Option<Arc<Sampler>>,
}

/// Registered texture resource (view+sampler) a material may reference.
/// Pooled per handle at register time; the per-group bind group binds it with the instance data.
pub struct TextureGpu {
    pub view: Arc<TextureView>,
    pub sampler: Arc<Sampler>,
}

pub struct InstanceManager {
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
    pub mesh_pool: Vec<GpuMesh>,
    mesh_handle_to_index: HashMap<Handle, usize>,
    material_pool: HashMap<Handle, MaterialGpu>,
    texture_pool: HashMap<Handle, TextureGpu>,
    skeleton_cache: HashMap<Handle, Arc<RawSkeleton>>,
    animation_cache: HashMap<Handle, Arc<RawAnimation>>,
    last_ground_version: u64,

    pub animated: AnimatedInstanceManager,
    pub static_: StaticInstanceManager,
    /// Phase E-lite: ground tiles live in their own static manager with their own version
    /// gate, so animating actors never re-hash/re-upload the static ground buffers.
    pub static_ground: StaticInstanceManager,
}

impl InstanceManager {
    pub fn new(device: Arc<Device>, queue: Arc<Queue>) -> Result<Self> {
        let bone_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Bone Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        }));

        let instance_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Instance Storage Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        }));
        let instance_id_layout = instance_layout.clone();

        let material_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Material Uniform Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        }));

        let static_instance_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Static Instance Storage Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                // Texture channel (Phase: textures on any mesh). Same bind group as instance data so
                // the static pick pipeline shares one layout; bound per group, white 1x1 default
                // keeps non-textured scenes byte-identical (inst.color x white texel).
                wgpu::BindGroupLayoutEntry {
                    binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        }));
        let static_instance_id_layout = static_instance_layout.clone();

        let picking_uniform_layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Picking Uniform Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        }));

        let animated = animated::AnimatedInstanceManager::new(
            Arc::clone(&device), Arc::clone(&queue),
            Arc::clone(&bone_layout), Arc::clone(&instance_layout), Arc::clone(&material_layout),
        );
        let static_ = static_::StaticInstanceManager::new(
            Arc::clone(&device), Arc::clone(&queue),
            Arc::clone(&static_instance_layout), Arc::clone(&material_layout),
        );
        let static_ground = static_::StaticInstanceManager::new(
            Arc::clone(&device), Arc::clone(&queue),
            Arc::clone(&static_instance_layout), Arc::clone(&material_layout),
        );

        Ok(Self {
            device,
            queue,
            mesh_pool: Vec::new(),
            mesh_handle_to_index: HashMap::new(),
            material_pool: HashMap::new(),
            texture_pool: HashMap::new(),
            skeleton_cache: HashMap::new(),
            animation_cache: HashMap::new(),
            last_ground_version: 0,
            animated,
            static_,
            static_ground,
        })
    }

    // ---- Push registration (B.3.1 / plan row 3.1) ----

    pub fn register_mesh(&mut self, handle: Handle, raw: RawMesh) -> Result<usize> {
        let gpu = self.create_gpu_mesh_from_raw(&raw)?;
        let index = self.mesh_pool.len();
        if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
            eprintln!("[TRACE_GPU] register_mesh handle_index={index} verts={} idx={} vbuf_bytes={} ibuf_bytes={}",
                raw.vertices.len(), raw.indices.len(), gpu.vertex_buffer.size(), gpu.index_buffer.size());
        }
        self.mesh_pool.push(gpu);
        self.mesh_handle_to_index.insert(handle, index);
        Ok(index)
    }

    pub fn register_material(&mut self, handle: Handle, raw: &RawMaterial) -> Result<()> {
        let mut uniform = MaterialUniform::default();
        uniform.base_color_factor = raw.base_color_factor;
        uniform.metallic_factor = raw.metallic_factor;
        uniform.roughness_factor = raw.roughness_factor;
        uniform.emissive_factor = raw.emissive_factor;
        uniform.double_sided = raw.double_sided as u32;
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Material Buffer (registered)"),
            contents: bytemuck::cast_slice(&[uniform]),
            usage: BufferUsages::UNIFORM,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Material Bind Group (registered)"),
            layout: &self.animated.material_layout(),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let (texture_view, texture_sampler) = raw.texture_handle.as_ref()
            .and_then(|h| self.texture_pool.get(h))
            .map(|g| (Some(g.view.clone()), Some(g.sampler.clone())))
            .unwrap_or((None, None));
        self.material_pool.insert(handle, MaterialGpu { buffer: Arc::new(buffer), bind_group: Arc::new(bind_group), texture_view, texture_sampler });
        Ok(())
    }

    /// Register a procedural/preloaded RGBA texture (Phase: textures on any mesh). Plain RGBA8 bytes,
    /// one miplevel. The handle must be registered BEFORE any RawMaterial referencing it (material
    /// resolution at register_material reads texture_pool; None handle → white 1x1 fallback at bind).
    pub fn register_texture(&mut self, handle: Handle, rgba: &[u8], width: u32, height: u32) -> Result<()> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Registered Texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::ImageCopyTexture { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba, wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor { label: Some("Registered Sampler"), ..Default::default() });
        self.texture_pool.insert(handle, TextureGpu { view: Arc::new(view), sampler: Arc::new(sampler) });
        Ok(())
    }

    pub fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>) {
        self.skeleton_cache.insert(handle, skeleton);
    }

    pub fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {
        self.animation_cache.insert(handle, animation);
    }

    // ---- Per-frame sync (B.3.3; replaces update_from_scene) ----

    /// Compat path (single version gate for the whole scene). Retained for existing callers
    /// (tests, examples that don't batch); delegates to sync_render_actors semantics:
    /// animated (skinning Some) → animated manager, static (skinning None) → static_ actors
    /// manager. For per-batch versions (ground stable + actors animated) use the two
    /// batch methods below instead — that is the fast path interactive_view-2 uses.
    pub fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()> {
        self.sync_render_actors(scene)
    }

    /// Phase E-lite: ground batch. Own version gate (`last_ground_version`): ground tiles
    /// carry version 1 forever, so every call after the first early-returns WITHOUT touching
    /// the ground static groups / instance buffers (no re-hash, no write_buffer). Broken
    /// only when the caller actually bumps ground's scene.version (never in the example).
    pub fn sync_render_ground(&mut self, scene: &RenderScene) -> Result<()> {
        if scene.version == self.last_ground_version { return Ok(()); }
        let mesh_idx = self.mesh_handle_to_index.clone();
        let mat_pool = self.material_pool.clone();
        let ground_instances: Vec<&RenderInstance> = scene.instances.iter().filter(|i| i.visible).collect();
        self.static_ground.sync_render_scene(&ground_instances, &mesh_idx, &mat_pool)?;
        self.last_ground_version = scene.version;
        Ok(())
    }

    /// Phase E-lite: actors batch (animated skinning Some → animated manager; rigid
    /// skinning None → the actors static manager). Version gated on `last_render_version`
    /// (animation bumps it each sync); ground groups live in `static_ground` and are
    /// untouched here.
    pub fn sync_render_actors(&mut self, scene: &RenderScene) -> Result<()> {
        // No scene-wide version gate: per-group instance_version/content_hash gates in static_.rs
        // are the authority (untouched groups reuse buffers). The ground manager keeps its own
        // version gate in sync_render_ground; ground is not touched here.
        if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
            eprintln!("[TRACE_GPU] sync_render_actors version={} total={} visible={}", scene.version, scene.instances.len(), scene.instances.iter().filter(|i| i.visible).count());
            for (qi, inst) in scene.instances.iter().filter(|i| i.visible).enumerate() {
                let s = inst.transform.to_cols_array();
                eprintln!("[TRACE_GPU]   inst[{qi}] id={} mesh_key={:?} color={:?} scale=({:.2},{:.2},{:.2}) z={:.2}", inst.instance_id, inst.mesh_handle, inst.color, s[0], s[5], s[10], s[14]);
            }
        }
        // Disjoint clones: sync_* take &mut on sub-managers while caches are &self-owned, so clone maps up front.
        let mesh_idx = self.mesh_handle_to_index.clone();
        let mat_pool = self.material_pool.clone();
        let skel_cache = self.skeleton_cache.clone();
        let anim_cache = self.animation_cache.clone();
        let (mut animated_instances, mut static_instances): (Vec<&RenderInstance>, Vec<&RenderInstance>) =
            scene.instances.iter().filter(|i| i.visible).partition(|i| i.skinning.is_some());
        if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
            eprintln!("[TRACE_GPU]   partition animated={} static={}", animated_instances.len(), static_instances.len());
        }
        self.animated.sync_render_scene(&animated_instances, &mesh_idx, &skel_cache, &anim_cache)?;
        self.static_.sync_render_scene(&static_instances, &mesh_idx, &mat_pool)?;
        // Version gate removed: per-group gates in static_.rs decide uploads; see sync_render_actors head.
        Ok(())
    }

    pub fn set_skin_mode(&mut self, mode: SkinMode) { self.animated.set_skin_mode(mode); }
    pub fn skin_mode(&self) -> SkinMode { self.animated.skin_mode() }

    // ---- Parity API (delegating; `gl::instance_manager::InstanceManager` surface) ----

    pub fn groups(&self) -> &HashMap<(Handle, u64), AnimatedGroup> { self.animated.groups() }
    pub fn static_groups(&self) -> &HashMap<(Handle, Handle, u64), StaticGroup> { self.static_.groups() }
    pub fn bone_bind_group(&self) -> &BindGroup { self.animated.bone_bind_group() }

    pub fn bone_layout(&self) -> &BindGroupLayout { self.animated.bone_layout() }
    pub fn instance_layout(&self) -> &BindGroupLayout { self.animated.instance_layout() }
    pub fn material_layout(&self) -> &BindGroupLayout { self.animated.material_layout() }
    pub fn static_instance_layout(&self) -> &BindGroupLayout { self.static_.static_instance_layout() }

    pub fn for_each_animated_pick_data<F>(&self, mut f: F)
    where F: FnMut(Handle, &[Mat4], &[u32]) {
        for ((mesh_handle, _), group) in &self.animated.groups {
            let matrices: Vec<Mat4> = group.instances.iter().map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix)).collect();
            f(*mesh_handle, &matrices, &group.instance_ids);
        }
    }

    pub fn for_each_static_pick_data<F>(&self, mut f: F)
    where F: FnMut(Handle, &[Mat4], &[u32]) {
        for ((mesh_handle, _, _), group) in &self.static_.groups {
            let matrices: Vec<Mat4> = group.instances.iter().map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix)).collect();
            f(*mesh_handle, &matrices, &group.instance_ids);
        }
    }

    pub fn for_each_instance<F>(&self, mut f: F)
    where F: FnMut(InstanceInfo) {
        for ((mesh_handle, _), group) in &self.animated.groups {
            for (instance_data, &id) in group.instances.iter().zip(&group.instance_ids) {
                f(InstanceInfo { mesh_handle: *mesh_handle, world_matrix: Mat4::from_cols_array_2d(&instance_data.model_matrix), instance_id: id });
            }
        }
        for ((mesh_handle, _, _), group) in &self.static_.groups {
            for (instance_data, &id) in group.instances.iter().zip(&group.instance_ids) {
                f(InstanceInfo { mesh_handle: *mesh_handle, world_matrix: Mat4::from_cols_array_2d(&instance_data.model_matrix), instance_id: id });
            }
        }
    }

    pub fn for_each_animated_draw_call<F>(&self, mut f: F)
    where F: FnMut(&[Mat4], &[u32], &[(usize, &BindGroup)]) {
        for ((_mesh_handle, _), group) in &self.animated.groups {
            let matrices: Vec<Mat4> = group.instances.iter().map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix)).collect();
            let submeshes: Vec<(usize, &BindGroup)> = group.submeshes.iter().map(|(idx, bg)| (*idx, bg)).collect();
            f(&matrices, &group.instance_ids, &submeshes);
        }
    }

    pub fn for_each_static_draw_call<F>(&self, mut f: F)
    where F: FnMut(usize, &[Mat4], &[u32]) {
        for ((_mesh_handle, _material_handle, _), group) in &self.static_.groups {
            let matrices: Vec<Mat4> = group.instances.iter().map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix)).collect();
            f(group.mesh_index, &matrices, &group.instance_ids);
        }
    }

    // ---- Legacy helper (kept: used by tests/examples; register_mesh is the push path) ----

    pub fn get_mesh(&self, index: usize) -> &GpuMesh { &self.mesh_pool[index] }

    pub fn create_gpu_mesh_from_raw(&self, raw: &RawMesh) -> Result<GpuMesh> {
        let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Vertex Buffer"),
            contents: bytemuck::cast_slice(&raw.vertices),
            usage: BufferUsages::VERTEX,
        });
        let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Index Buffer"),
            contents: bytemuck::cast_slice(&raw.indices),
            usage: BufferUsages::INDEX,
        });
        Ok(GpuMesh {
            vertex_buffer,
            index_buffer,
            num_indices: raw.indices.len() as u32,
            cpu_vertices: raw.vertices.clone(),
            cpu_indices: raw.indices.clone(),
            local_aabb: crate::core::gaphics::common::structures::Aabb { min: glam::Vec3::ZERO, max: glam::Vec3::ZERO },
        })
    }
}
