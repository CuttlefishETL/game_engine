use anyhow::Result;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use wgpu::util::DeviceExt;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer, BufferUsages, Device, Queue,
    RenderPass, RenderPipeline, SurfaceConfiguration, TextureFormat, Texture, TextureUsages, TextureView,
    Sampler, SamplerDescriptor, Origin3d, ImageCopyTexture, ImageDataLayout,
};

use crate::common::commons::Handle;
use crate::core::gaphics::common::structures::MaterialOverride;
use crate::core::gaphics::common::types::GpuMesh;
use crate::core::gaphics::common::Vertex;
use crate::core::gaphics::gl::material_uniform::MaterialUniform;
use crate::core::gaphics::gl::new::instance_manager::MaterialGpu;
use crate::core::gaphics::render::scene::RenderInstance;
use super::common::InstanceData;

pub struct StaticGroup {
    pub instances: Vec<InstanceData>,
    pub buffer: Buffer,
    pub bind_group: BindGroup,
    pub instance_ids: Vec<u32>,
    /// id-Р±Р°Р№С‚С‹ РѕС‚РґРµР»СЊРЅС‹Рј storage-Р±СѓС„РµСЂРѕРј (binding 1) вЂ” РЅСѓР¶РµРЅ РґР»СЏ range write_buffer.
    pub instance_id_buffer: Buffer,
    pub mesh_index: usize,
    /// РєР°РЅР°Р» РІРµСЂСЃРёРё P2: max per-instance РІРµСЂСЃРёРё РіСЂСѓРїРїС‹ (0 РїРѕ СѓРјРѕР»С‡Р°РЅРёСЋ).
    pub version: u64,
    pub instance_versions: Vec<u64>,
    /// С„РѕР»Р±СЌРє РєРѕСЂСЂРµРєС‚РЅРѕСЃС‚Рё P2: РєРѕРЅС‚РµРЅС‚-С…РµС€ РіСЂСѓРїРїС‹ РґР»СЏ СЃР»СѓС‡Р°РµРІ, РєРѕРіРґР° РІРµСЂСЃРёСЏ РёРЅСЃС‚Р°РЅСЃР° РќР•
    /// Р±Р°Р№РјРїРёС‚СЃСЏ РїСЂРё РёР·РјРµРЅРµРЅРёРё (РєРѕРЅСЃС‚Р°РЅС‚РЅС‹Рµ С€С‚Р°РјРїС‹ С‚РµСЃС‚РѕРІ/РїСЂРёРјРµСЂРѕРІ). Р›РµРЅРёРІРѕ РІС‹С‡РёСЃР»СЏРµС‚СЃСЏ РЅР°
    /// СЂРµРґРєРѕРј РїСѓС‚Рё В«СЃС‡С‘С‚ СЃС‚Р°Р±РёР»РµРЅ + РІРµСЂСЃРёСЏ РіСЂСѓРїРїС‹ РЅРµ РјРµРЅСЏР»Р°СЃСЊВ»; Р°РЅРёРјР°С†РёСЏ (РІРµСЂСЃРёСЏ РІСЃРµРіРґР° С‡РµР№РЅРґР¶)
    /// С…РµС€ РЅРµ СЃС‡РёС‚Р°РµС‚ вЂ” O(N) С„РѕР»Рґ 76k РќР• РІРѕР·РІСЂР°С‰Р°РµС‚СЃСЏ РІ РіРѕСЂСЏС‡РёР№ РїСѓС‚СЊ.
    pub content_hash: u64,
}

pub struct StaticInstanceManager {
    pub groups: HashMap<(Handle, Handle, u64), StaticGroup>,
    pub static_instance_layout: Arc<BindGroupLayout>,
    material_layout: Arc<BindGroupLayout>,
    device: Arc<Device>,
    queue: Arc<Queue>,
    /// White 1x1 fallback texture pair (bind when a material has no texture handle) вЂ” keeps
    /// non-textured scenes pixel-identical (inst.color x white texel) while the bind group always
    /// satisfies the texture/sampler slots of the shared static instance layout.
    default_white_view: Arc<TextureView>,
    default_white_sampler: Arc<Sampler>,
}

impl StaticInstanceManager {
    pub fn new(
        device: Arc<Device>,
        queue: Arc<Queue>,
        static_instance_layout: Arc<BindGroupLayout>,
        material_layout: Arc<BindGroupLayout>,
    ) -> Self {
        // White 1x1 fallback texture pair: bound by every group whose material has no texture
        // handle, keeping the bind group shape stable (4 entries) and non-textured scenes
        // pixel-identical (inst.color x white texel).
        let white_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Default White 1x1"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture { texture: &white_tex, mip_level: 0, origin: Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &[255u8, 255, 255, 255],
            wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let white_view = white_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let white_sampler = device.create_sampler(&SamplerDescriptor { label: Some("Default White Sampler"), ..Default::default() });
        Self {
            groups: HashMap::new(),
            static_instance_layout,
            material_layout,
            device,
            queue,
            default_white_view: Arc::new(white_view),
            default_white_sampler: Arc::new(white_sampler),
        }
    }

    pub fn sync_render_scene(
        &mut self,
        instances: &[&RenderInstance],
        mesh_handle_to_index: &HashMap<Handle, usize>,
        material_pool: &HashMap<Handle, MaterialGpu>,
    ) -> Result<()> {
        // Phase E (P0/P1/P2): per-group version gate + content-hash fallback + range upload replaces
        // the whole-list content-hash fold + groups.clear() + whole-buffer rewrite.
        //  - group (key, count, max instance_version, content_hash) unchanged в†’ entry kept UNTOUCHED
        //    (no buffer write, no bind-group recreate). Membership key gone from new list в†’
        //    that group is dropped (not re-inserted; leftover old_groups at the end are dropped too).
        //  - count stable, version bumped (stamped) в†’ reuse buffers+bind group; write_buffer only the
        //    instance records whose instance_version differs (range) OR one whole-buffer write when
        //    >half the group is dirty (many small write_buffer calls cost more than one big one on
        //    fully-animated data вЂ” threshold mandatory). NO content-hash on this path (version is
        //    authoritative when stamped) в†’ the O(N) 76k fold does NOT return to the hot path.
        //  - count stable, version NOT bumped BUT content differs (constant-stamp callers вЂ” tests,
        //    example selection without version bump) в†’ content-hash fallback catches it: whole-buffer
        //    write once (blind case: versions can't name the dirty records, so range path is invalid).
        //  - count changed в†’ recreate buffers + bind group (same behaviour as before).
        let mut temp_groups: HashMap<(Handle, Handle, u64), (Vec<InstanceData>, Vec<u32>, Vec<u64>, Option<MaterialOverride>, u64)> = HashMap::new();
        for inst in instances {
            if !inst.visible { continue; }
            let override_hash = Self::material_override_hash(&inst.material.override_);
            let key = (inst.mesh_handle, inst.material.handle, override_hash);
            let entry = temp_groups.entry(key).or_insert((Vec::new(), Vec::new(), Vec::new(), inst.material.override_.clone(), 0));
            entry.0.push(InstanceData::new(inst.transform.to_cols_array_2d(), 0, inst.color));
            entry.1.push(inst.instance_id);
            entry.2.push(inst.instance_version);
            if inst.instance_version > entry.4 { entry.4 = inst.instance_version; }
        }
        let mut old_groups = std::mem::take(&mut self.groups);
        let mut new_groups = HashMap::new();
        for (key, (matrices, instance_ids, instance_versions, override_mat, max_version)) in temp_groups {
            if matrices.is_empty() { continue; }
            let count = matrices.len();
            let mesh_index = *mesh_handle_to_index.get(&key.0)
                .ok_or_else(|| anyhow::anyhow!("Mesh handle not found"))?;
            // Resolve the texture pair for this group (material handle is key.1): registered
            // material texture or the white 1x1 fallback so the 4-slot bind group always binds.
            let tex_view = material_pool.get(&key.1)
                .and_then(|m| m.texture_view.as_ref())
                .cloned()
                .unwrap_or_else(|| self.default_white_view.clone());
            let tex_sampler = material_pool.get(&key.1)
                .and_then(|m| m.texture_sampler.as_ref())
                .cloned()
                .unwrap_or_else(|| self.default_white_sampler.clone());
            if let Some(mut old_group) = old_groups.remove(&key) {
                if count == old_group.instances.len() && max_version == old_group.version {
                    // Untouched candidate: version stable вЂ” content may still have changed under a
                    // constant stamp. Content-hash decides (lazily, rare path only).
                    if Self::group_content_hash(&matrices, &instance_ids) == old_group.content_hash {
                        new_groups.insert(key, old_group); // reuse untouched, no write, no bind change
                        continue;
                    }
                    // Blind case: versions can't name dirty records в†’ one whole-buffer write.
                    old_group.instances = matrices;
                    old_group.instance_ids = instance_ids;
                    old_group.instance_versions = instance_versions;
                    old_group.content_hash = Self::group_content_hash(&old_group.instances, &old_group.instance_ids);
                    self.queue.write_buffer(&old_group.buffer, 0, bytemuck::cast_slice(&old_group.instances));
                    self.queue.write_buffer(&old_group.instance_id_buffer, 0, bytemuck::cast_slice(&old_group.instance_ids));
                    new_groups.insert(key, old_group);
                } else if count == old_group.instances.len() {
                    // Count stable, content dirty (version bumped, stamped): range-upload changed records only.
                    let mut dirty_indices = Vec::with_capacity(count);
                    for (i, &v) in instance_versions.iter().enumerate() {
                        if old_group.instance_versions.get(i).copied() != Some(v) { dirty_indices.push(i); }
                    }
                    old_group.instances = matrices;
                    old_group.instance_ids = instance_ids;
                    old_group.instance_versions = instance_versions;
                    old_group.version = max_version;
                    if !dirty_indices.is_empty() {
                        if dirty_indices.len() * 2 >= count {
                            self.queue.write_buffer(&old_group.buffer, 0, bytemuck::cast_slice(&old_group.instances));
                            self.queue.write_buffer(&old_group.instance_id_buffer, 0, bytemuck::cast_slice(&old_group.instance_ids));
                        } else {
                            for &i in &dirty_indices {
                                let record_base = (i as u64) * 96;
                                self.queue.write_buffer(&old_group.buffer, record_base, bytemuck::cast_slice(&old_group.instances[i..i + 1]));
                                self.queue.write_buffer(&old_group.instance_id_buffer, (i as u64) * 4, bytemuck::cast_slice(&old_group.instance_ids[i..i + 1]));
                            }
                        }
                    }
                    new_groups.insert(key, old_group);
                } else {
                    // Count changed: recreate buffers + bind group.
                    let _ = old_group;
                    let matrices_hash = Self::group_content_hash(&matrices, &instance_ids);
                    let (buffer, instance_id_buffer, bind_group) = Self::make_buffers_and_bind_group(
                        &self.device, &self.static_instance_layout, &matrices, &instance_ids, &tex_view, &tex_sampler,
                    )?;
                    new_groups.insert(key, StaticGroup {
                        instances: matrices, buffer, bind_group, instance_ids, instance_id_buffer, mesh_index,
                        version: max_version, instance_versions, content_hash: matrices_hash,
                    });
                }
            } else {
                let matrices_hash = Self::group_content_hash(&matrices, &instance_ids);
                let (buffer, instance_id_buffer, bind_group) = Self::make_buffers_and_bind_group(
                    &self.device, &self.static_instance_layout, &matrices, &instance_ids,
                    &*tex_view, &*tex_sampler,
                )?;
                new_groups.insert(key, StaticGroup {
                    instances: matrices, buffer, bind_group, instance_ids, instance_id_buffer, mesh_index,
                    version: max_version, instance_versions, content_hash: matrices_hash,
                });
            }
        }
        // Groups absent from the new list are dropped here (membership change) вЂ” no blanket clear.
        self.groups = new_groups;
        Ok(())
    }

    /// Content hash over one group's instance records (lazy, rare path: stable count + stable
    /// version under constant stamps). Not on the version-bumped hot path.
    fn group_content_hash(matrices: &[InstanceData], instance_ids: &[u32]) -> u64 {
        let mut h = 0u64;
        for inst in matrices {
            for row in &inst.model_matrix { for f in row { h = h.wrapping_mul(31).wrapping_add(f.to_bits() as u64); } }
            h = h.wrapping_mul(31).wrapping_add(inst.bone_offset as u64);
            for f in &inst.color { h = h.wrapping_mul(31).wrapping_add(f.to_bits() as u64); }
        }
        for &id in instance_ids { h = h.wrapping_mul(31).wrapping_add(id as u64); }
        h
    }

    /// Creates the STORAGE buffers + bind group for one static group (count ~100k tiles / 10k actors).
    fn make_buffers_and_bind_group(
        device: &Device,
        layout: &BindGroupLayout,
        matrices: &[InstanceData],
        instance_ids: &[u32],
        tex_view: &TextureView,
        tex_sampler: &Sampler,
    ) -> Result<(Buffer, Buffer, BindGroup)> {
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Static Instance Buffer"),
            contents: bytemuck::cast_slice(matrices),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        let instance_id_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Static Instance ID Buffer"),
            contents: bytemuck::cast_slice(instance_ids),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Static Instance Bind Group"),
            layout,
            entries: &[
                BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                BindGroupEntry { binding: 1, resource: instance_id_buffer.as_entire_binding() },
                BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(tex_view) },
                BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(tex_sampler) },
            ],
        });
        Ok((buffer, instance_id_buffer, bind_group))
    }

    fn material_override_hash(override_mat: &Option<MaterialOverride>) -> u64 {
        let mut hasher = DefaultHasher::new();
        if let Some(ov) = override_mat {
            ov.base_color_factor.map(|c| c.iter().fold(0, |a, &b| a ^ (b.to_bits() as u64))).hash(&mut hasher);
            ov.metallic_factor.map(|f| f.to_bits() as u64).hash(&mut hasher);
            ov.roughness_factor.map(|f| f.to_bits() as u64).hash(&mut hasher);
            ov.emissive_factor.map(|c| c.iter().fold(0, |a, &b| a ^ (b.to_bits() as u64))).hash(&mut hasher);
            ov.double_sided.hash(&mut hasher);
        } else {
            0.hash(&mut hasher);
        }
        hasher.finish()
    }

    pub fn groups(&self) -> &HashMap<(Handle, Handle, u64), StaticGroup> { &self.groups }

    pub fn static_instance_layout(&self) -> &BindGroupLayout { &self.static_instance_layout }
    pub fn static_instance_id_layout(&self) -> &BindGroupLayout { &self.static_instance_layout }
}

pub struct StaticRenderer {
    pipeline: RenderPipeline,
    picking_pipeline: RenderPipeline,
}

impl StaticRenderer {
    pub fn new(
        device: &Device,
        config: &SurfaceConfiguration,
        uniform_layout: &BindGroupLayout,
        static_instance_layout: &BindGroupLayout,
        _material_layout: &BindGroupLayout,
        picking_uniform_layout: &BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Static Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("../shaders/static.wgsl"))),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Static Pipeline Layout"),
            bind_group_layouts: &[uniform_layout, picking_uniform_layout, static_instance_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Static Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[super::common::vertex_buffer_layout(false)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let picking_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Picking Shader Static"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("../shaders/picking.wgsl"))),
        });
        let picking_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Picking Pipeline Layout Static"),
            bind_group_layouts: &[uniform_layout, picking_uniform_layout, static_instance_layout],
            push_constant_ranges: &[],
        });
        let picking_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Picking Pipeline Static"),
            layout: Some(&picking_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &picking_shader,
                entry_point: "vs_main",
                buffers: &[super::common::vertex_buffer_layout(false)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &picking_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: TextureFormat::Rgba32Uint,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                // Equal-depth overlap resolves to last-drawn (Less): pick returns the
                // front-most instance among equals per real depth/stencil path expectation.
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        Self { pipeline, picking_pipeline }
    }

    pub fn render<'a>(
        &'a self,
        render_pass: &mut RenderPass<'a>,
        uniform_bg: &'a BindGroup,
        static_manager: &'a StaticInstanceManager,
        mesh_pool: &'a [GpuMesh],
        is_picking: bool,
        picking_uniform_bg: &'a BindGroup,
    ) -> Result<()> {
        render_pass.set_pipeline(if is_picking { &self.picking_pipeline } else { &self.pipeline });
        render_pass.set_bind_group(0, uniform_bg, &[]);
        render_pass.set_bind_group(1, picking_uniform_bg, &[]);
        for group in static_manager.groups().values() {
            let gpu_mesh = &mesh_pool[group.mesh_index];
            if crate::core::gaphics::gl::new::common::gpu_trace_enabled() {
                eprintln!("[TRACE_GPU] static_draw is_pick={is_picking} mesh_idx={} verts={} idx={} instances={} ids_first={}", group.mesh_index, gpu_mesh.cpu_vertices.len(), gpu_mesh.cpu_indices.len(), group.instances.len(), group.instance_ids.first().copied().unwrap_or(u32::MAX));
            }
            render_pass.set_bind_group(2, &group.bind_group, &[]);
            render_pass.set_vertex_buffer(0, gpu_mesh.vertex_buffer.slice(..));
            render_pass.set_index_buffer(gpu_mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..group.instances.len() as u32);
        }
        Ok(())
    }
}
