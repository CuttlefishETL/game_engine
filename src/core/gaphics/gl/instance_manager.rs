use anyhow::Result;
use glam::{Mat4};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{Device, Queue, Buffer, BufferUsages, BufferDescriptor, BufferAddress, BindGroup, BindGroupLayout, BindGroupDescriptor, BindGroupEntry};
use wgpu::util::DeviceExt;

use crate::core::common::commons::{Aabb, Handle, MaterialOverride};
use crate::core::ecs::components::*;
use crate::core::gaphics::gl::animation::animation::AnimationEvaluator;
use crate::core::resource::provider::ResourceProvider;
use crate::core::resource::{GpuMesh, RawMesh, ResourceManager};
use crate::core::gaphics::common::gl_types::SkinMode;
use crate::core::gaphics::gl::material_uniform::MaterialUniform;
use crate::core::gaphics::common::static_scene::StaticSceneProvider;
use crate::core::tactical::scene::scene::Scene;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceData {
    pub model_matrix: [[f32; 4]; 4], // 0-63
    pub bone_offset: u32,            // 64-67
    pub _pad1: [u32; 3],             // 68-79
    pub _pad2: [u32; 4],             // 80-95 (добавлен для выравнивания color на 96)
    pub color: [f32; 4],             // 96-111
    pub _padding: [u32; 4],          // 112-127
}

impl InstanceData {
    pub fn new(model_matrix: Mat4, bone_offset: u32, color: [f32; 4]) -> Self {
        Self {
            model_matrix: model_matrix.to_cols_array_2d(),
            bone_offset,
            _pad1: [0, 0, 0],
            _pad2: [0, 0, 0, 0],
            color,
            _padding: [0, 0, 0, 0],
        }
    }
}

pub struct InstanceInfo {
    pub mesh_handle: Handle,
    pub world_matrix: Mat4,
    pub instance_id: u32,
}

pub struct AnimatedGroup {
    pub instances: Vec<InstanceData>,
    pub bone_matrices: Vec<[f32; 16]>,
    pub instance_buffer: Buffer,
    pub instance_bind_group: BindGroup,
    //pub submeshes: Vec<(Handle, BindGroup)>,
    pub submeshes: Vec<(usize, BindGroup)>, // usize — индекс в mesh_pool
    // Для отслеживания изменений размера
    last_instance_count: usize,
    last_bone_count: usize,

    pub instance_ids: Vec<u32>,   // уникальные ID для каждого инстанса
}

pub struct StaticGroup {
    //pub instances: Vec<[f32; 16]>,
    pub instances: Vec<InstanceData>,
    pub buffer: Buffer,
    pub bind_group: BindGroup,
    pub material_bind_group: BindGroup,
    pub instance_ids: Vec<u32>,
    pub mesh_index: usize, 
}

//pub struct InstanceManager<'a> {
pub struct InstanceManager {
    groups: HashMap<(Handle, u64), AnimatedGroup>,  // анимированные
    bone_buffer: Buffer,
    bone_bind_group: BindGroup,
    bone_layout: BindGroupLayout,
    instance_layout: BindGroupLayout,
    static_groups: HashMap<(Handle, Handle, u64), StaticGroup>,
    static_instance_layout: BindGroupLayout,
    material_layout: BindGroupLayout,
    pub device: &'static  Device,
    pub queue: &'static  Queue,
    pub skin_mode: SkinMode,
    static_initialized: bool,
    last_static_version: u64,
    total_bone_matrices_count: usize,
    animation_evaluator: AnimationEvaluator,
    
    pub(crate) mesh_pool: Vec<GpuMesh>,           // ← новый пул
    mesh_handle_to_index: HashMap<Handle, usize>,
    resources: Arc<dyn ResourceProvider>,
}

//impl<'a> InstanceManager<'a> {
impl InstanceManager {    
    //pub fn new(device: &'a Device, queue: &'a Queue) -> Self {
    pub fn new(
        device: &'static  Device,
        queue: &'static  Queue,
        resources: Arc<dyn ResourceProvider + Send + Sync>,
    ) -> Self {
        const _: () = assert!(std::mem::size_of::<MaterialUniform>() == 96);
        const _: () = assert!(std::mem::size_of::<InstanceData>() == 128); // должно уже быть 128

        let animation_evaluator = AnimationEvaluator::new(resources.clone());


        let bone_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Bone Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let instance_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Instance Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let static_instance_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Static Instance Storage Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Material Layout"),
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
        let dummy_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Dummy Bone Buffer"),
            size: 1,
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let dummy_bone_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Dummy Bone Bind Group"),
            layout: &bone_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: dummy_buffer.as_entire_binding(),
            }],
        });
        Self {
            groups: HashMap::new(),
            bone_buffer: dummy_buffer,
            bone_bind_group: dummy_bone_bind_group,
            bone_layout,
            instance_layout,
            static_groups: HashMap::new(),
            static_instance_layout,
            material_layout,
            device,
            queue,
            skin_mode: SkinMode::None,
            static_initialized: false,
            last_static_version: 0,
            total_bone_matrices_count: 0,
            animation_evaluator,
            mesh_pool: Vec::new(),
            mesh_handle_to_index: HashMap::new(),
            resources: resources,
        }
    }

    fn update_bone_buffer(&mut self, all_bone_matrices: &[[f32; 16]]) -> Result<()> {
        let new_size = all_bone_matrices.len();
        // Если нет реальных костей, используем одну единичную матрицу
        let effective_size = if new_size == 0 { 1 } else { new_size };
        let size_bytes = (effective_size * std::mem::size_of::<[f32; 16]>()) as BufferAddress;

        // Если размер изменился (или это первый вызов с new_size == 0)
        if effective_size != self.total_bone_matrices_count {
            // Подготавливаем данные
            let data = if new_size == 0 {
                // Единичная матрица 4x4 в столбцовом порядке (как требует шейдер)
                vec![[1.0, 0.0, 0.0, 0.0,
                    0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, 1.0, 0.0,
                    0.0, 0.0, 0.0, 1.0]; 1]
            } else {
                all_bone_matrices.to_vec()
            };

            let new_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Global Bone Storage Buffer"),
                contents: bytemuck::cast_slice(&data),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });

            let new_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                label: Some("Global Bone Storage Bind Group"),
                layout: &self.bone_layout,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: new_buffer.as_entire_binding(),
                }],
            });

            self.bone_buffer = new_buffer;
            self.bone_bind_group = new_bind_group;
            self.total_bone_matrices_count = effective_size;
        } else if new_size > 0 {
            // Размер не изменился, просто обновляем содержимое
            self.queue.write_buffer(&self.bone_buffer, 0, bytemuck::cast_slice(all_bone_matrices));
        }

        Ok(())
    }

    fn update_static_groups(&mut self, scene: &Scene, resource_manager: &ResourceManager) -> Result<()> {
        let current_version = scene.static_version();
        if current_version != self.last_static_version {
            self.static_initialized = false;
            self.last_static_version = current_version;
        }

        if !self.static_initialized {
            self.static_groups.clear();
            // Ключ: (mesh_handle, material_handle, override_hash)
            //let mut temp_groups: HashMap<(Handle, Handle, u64), (Vec<[f32;16]>, Option<MaterialOverride>)> = HashMap::new();

            // Ключ: (mesh_handle, material_handle, override_hash)
            // Значение: (матрицы, ID, override)
            //let mut temp_groups: HashMap<(Handle, Handle, u64), (Vec<[f32;16]>, Vec<u32>, Option<MaterialOverride>)> = HashMap::new();
            let mut temp_groups: HashMap<(Handle, Handle, u64), (Vec<InstanceData>, Vec<u32>, Option<MaterialOverride>)> = HashMap::new();

            for obj in scene.static_objects() {
                for part in &obj.parts {
                    let override_hash = Self::material_override_hash(&part.material_override);
                    let key = (part.mesh_handle, part.material_handle, Self::material_override_hash(&part.material_override));
                    let entry = temp_groups.entry(key).or_insert((Vec::new(), Vec::new(), part.material_override.clone()));
                    for (i, &transform) in part.transforms.iter().enumerate() {
    //                    entry.0.push(transform.to_cols_array());
    //                    entry.1.push(part.instance_ids[i]);   // используем переданные ID
                        let instance_id = part.instance_ids[i];
                        let fog_factor = if let Some((x, z, level)) = scene.tilemap.get_tile_by_instance(instance_id) {
                            if let Some(tile) = scene.tilemap.get_tile(x, z, level) {
                                match tile.visibility {
                                    2 => 0.0,
                                    1 => 0.6,
                                    _ => continue,
                                }
                            } else { 0.0 }
                        } else { 0.0 };
                        /*
                        if fog_factor == 0.0 {
                            continue; // не исследован – не рендерим
                        }
                        */
                        let instance_data = InstanceData {
                            model_matrix: transform.to_cols_array_2d(),
                            bone_offset: 0,
                            color: [fog_factor, fog_factor, fog_factor, 1.0],
                            _padding: [0, 0, 0, 0],
                            _pad1: [0, 0, 0],
                            _pad2: [0, 0, 0, 0],
                        };

                        entry.0.push(instance_data);
                        entry.1.push(instance_id);                    
                    }
                }
            }

            for ((mesh_handle, material_handle, _), (matrices, instance_ids, override_mat)) in temp_groups {
                    if matrices.is_empty() {
                        continue;
                    }     
                    // println!("  mesh={:?}, mat={:?}, matrices count={}, ids first few: {:?}", 
                    //        mesh_handle, material_handle, matrices.len(), &instance_ids[..instance_ids.len().min(5)]);

                    /*
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Instance Buffer"),
                    contents: bytemuck::cast_slice(&matrices),
                    usage: wgpu::BufferUsages::STORAGE,
                });
                */
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Instance Buffer"),
                    contents: bytemuck::cast_slice(&matrices),
                    usage: wgpu::BufferUsages::STORAGE,
                });            
                let bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Static Instance Bind Group"),
                    layout: &self.static_instance_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                });

                let base_material = resource_manager.get_raw_material(material_handle)
                    .ok_or_else(|| anyhow::anyhow!("Material not found"))?;
                let mut material_uniform = MaterialUniform {
                    base_color_factor: base_material.base_color_factor,
                    metallic_factor: base_material.metallic_factor,
                    roughness_factor: base_material.roughness_factor,
                    _pad1: [0, 0],
                    emissive_factor: base_material.emissive_factor,
                    _pad2: 0,
                    double_sided: if base_material.double_sided { 1 } else { 0 },
                    _padding: [0.0, 0.0, 0.0],
                    _padding2: [0.0, 0.0, 0.0, 0.0],
                    ..Default::default()
                };
                if let Some(override_mat) = &override_mat {
                    if let Some(color) = override_mat.base_color_factor {
                        material_uniform.base_color_factor = color;
                    }
                    if let Some(metal) = override_mat.metallic_factor {
                        material_uniform.metallic_factor = metal;
                    }
                    if let Some(rough) = override_mat.roughness_factor {
                        material_uniform.roughness_factor = rough;
                    }
                    if let Some(emissive) = override_mat.emissive_factor {
                        material_uniform.emissive_factor = emissive;
                    }
                    if let Some(double) = override_mat.double_sided {
                        material_uniform.double_sided = if double { 1 } else { 0 };
                    }
                }
                let material_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Static Material Buffer"),
                    contents: bytemuck::cast_slice(&[material_uniform]),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let material_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Static Material Bind Group"),
                    layout: &self.material_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: material_buffer.as_entire_binding(),
                    }],
                });

                let mesh_index = *self.mesh_handle_to_index.get(&mesh_handle)
                        .ok_or_else(|| anyhow::anyhow!("Mesh handle not found in pool"))?;

                //let instance_ids: Vec<u32> = (0..matrices.len() as u32).map(|i| i + 1000000).collect();
                let group = StaticGroup {
                    instances: matrices,
                    buffer,
                    bind_group,
                    material_bind_group,
                    instance_ids,
                    mesh_index,
                };
                self.static_groups.insert((mesh_handle, material_handle, Self::material_override_hash(&override_mat)), group);
            }
            self.static_initialized = true;
        }
        Ok(())
    }

    pub fn update_from_scene(
        &mut self,
        scene: &Scene,
        resource_manager: &ResourceManager,
        time: f32,
    ) -> Result<()> {
        // ---- 1. Сбор данных для анимированных акторов с учётом material_override и уникальных ID ----
        // Ключ: (model_asset_handle, hash от material_override)
        // Значение: (список InstanceData, общие костные матрицы, сам override, список ID инстансов)
        let mut temp_groups: HashMap<(Handle, u64), (Vec<InstanceData>, Vec<[f32; 16]>, Option<MaterialOverride>, Vec<u32>)> = HashMap::new();
        let mut all_bone_matrices = Vec::new();

        for actor in scene.actors() {
            if actor.parts.is_empty() {
                eprintln!("Warning: Actor has no parts, skipping");
                continue;
            }

            // Для каждого актора вычисляем костные матрицы (один раз на актора)
            let (bone_matrices, bone_offset) = if let (Some(skel), Some(clip)) = (actor.skeleton.as_ref(), actor.skeleton.as_ref().and_then(|s| s.animation_state.clip_handle)) {
                let matrices = self.animation_evaluator.compute_bone_matrices(
                    skel.skeleton_handle,
                    clip,
                    skel.animation_state.time
                );
                let offset = all_bone_matrices.len() as u32;
                all_bone_matrices.extend(matrices.clone());
                (matrices, offset)
            } else {
                (Vec::new(), 0)
            };

            let opacity = self.get_actor_opacity(scene, actor.id);
            // Пропускаем акторов на неисследованных тайлах (visibility == 0)
            if opacity >= 1.0 {
                continue;
            }
            for part in &actor.parts {
                let instance_data = InstanceData::new(part.world_transform, bone_offset, [opacity, 0.0, 0.0, 1.0]);
                let key = (part.mesh_handle, Self::material_override_hash(&part.material_override));
                let entry = temp_groups.entry(key).or_insert((Vec::new(), bone_matrices.clone(), part.material_override.clone(), Vec::new()));
                entry.0.push(instance_data);
                entry.3.push(actor.id as u32);
            }
        }

        // ---- 2. Обновление групп анимированных акторов (создание/переиспользование буферов) ----
        let mut old_groups = std::mem::take(&mut self.groups);
        let mut new_groups: HashMap<(Handle, u64), AnimatedGroup> = HashMap::new();

        for (key, (instances_data, bone_matrices, override_mat, instance_ids)) in temp_groups {
            let (model_handle, override_hash) = key;
            let instances_len = instances_data.len();
            let bone_len = bone_matrices.len();

            if let Some(old_group) = old_groups.remove(&key) {
                // Существующая группа – обновляем данные (буфер переиспользуется)
                let mut group = old_group;
                let old_count = group.instances.len();
                group.instances = instances_data;
                group.bone_matrices = bone_matrices;
                group.instance_ids = instance_ids;   // обновляем ID
                if group.instances.len() != old_count {
                    let new_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Instance Buffer"),
                        contents: bytemuck::cast_slice(&group.instances),
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    });
                    let new_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                        label: Some("Instance Bind Group"),
                        layout: &self.instance_layout,
                        entries: &[BindGroupEntry {
                            binding: 0,
                            resource: new_buffer.as_entire_binding(),
                        }],
                    });
                    group.instance_buffer = new_buffer;
                    group.instance_bind_group = new_bind_group;
                } else {
                    self.queue.write_buffer(&group.instance_buffer, 0, bytemuck::cast_slice(&group.instances));
                }
                new_groups.insert(key, group);
            } else {
                // Создаём новую группу
                let instance_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Instance Buffer"),
                    contents: bytemuck::cast_slice(&instances_data),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                });
                let instance_bind_group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("Instance Bind Group"),
                    layout: &self.instance_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: instance_buffer.as_entire_binding(),
                    }],
                });

                // Получаем ModelAsset для создания submeshes (один раз)
                let part_model_asset = resource_manager.get_model_asset(model_handle)
                    .ok_or_else(|| anyhow::anyhow!("Model asset not found"))?;

                let mut submeshes = Vec::new();
                for (mesh_handle, mat_handle) in &part_model_asset.meshes {
                    let base_material = resource_manager.get_raw_material(*mat_handle)
                        .ok_or_else(|| anyhow::anyhow!("Material not found"))?;
                    let mut material_uniform = MaterialUniform {
                        base_color_factor: base_material.base_color_factor,
                        metallic_factor: base_material.metallic_factor,
                        roughness_factor: base_material.roughness_factor,
                        _pad1: [0, 0],
                        emissive_factor: base_material.emissive_factor,
                        _pad2: 0,
                        double_sided: if base_material.double_sided { 1 } else { 0 },
                        _padding: [0.0, 0.0, 0.0],
                        _padding2: [0.0, 0.0, 0.0, 0.0],
                        ..Default::default()
                    };
                    // Применяем переопределение материала, если есть
                    if let Some(override_mat) = &override_mat {
                        if let Some(color) = override_mat.base_color_factor {
                            material_uniform.base_color_factor = color;
                        }
                        if let Some(metal) = override_mat.metallic_factor {
                            material_uniform.metallic_factor = metal;
                        }
                        if let Some(rough) = override_mat.roughness_factor {
                            material_uniform.roughness_factor = rough;
                        }
                        if let Some(emissive) = override_mat.emissive_factor {
                            material_uniform.emissive_factor = emissive;
                        }
                        if let Some(double) = override_mat.double_sided {
                            material_uniform.double_sided = if double { 1 } else { 0 };
                        }
                    }

                    let material_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Material Buffer"),
                        contents: bytemuck::cast_slice(&[material_uniform]),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    let material_bg = self.device.create_bind_group(&BindGroupDescriptor {
                        label: Some("Material Bind Group"),
                        layout: &self.material_layout,
                        entries: &[BindGroupEntry {
                            binding: 0,
                            resource: material_buffer.as_entire_binding(),
                        }],
                    });
//                    submeshes.push((*mesh_handle, material_bg));
                    let mesh_index = *self.mesh_handle_to_index
                        .get(mesh_handle)
                        .ok_or_else(|| anyhow::anyhow!("Mesh handle not found in pool"))?;
                    submeshes.push((mesh_index, material_bg));                    
                }

                let group = AnimatedGroup {
                    instances: instances_data,
                    bone_matrices,
                    instance_buffer,
                    instance_bind_group,
                    submeshes,
                    last_instance_count: instances_len,
                    last_bone_count: bone_len,
                    instance_ids,   // сохраняем уникальные ID
                };
                new_groups.insert(key, group);
            }
        }

        self.groups = new_groups;
        self.update_bone_buffer(&all_bone_matrices)?;

        // ---- 3. Обновление статических групп (составные статические объекты) ----
        self.update_static_groups(scene, resource_manager)?;

        Ok(())
    }

    pub fn groups(&self) -> &HashMap<(Handle, u64), AnimatedGroup> { &self.groups }
    pub fn bone_bind_group(&self) -> &BindGroup { &self.bone_bind_group }
    pub fn bone_layout(&self) -> &BindGroupLayout { &self.bone_layout }
    pub fn instance_layout(&self) -> &BindGroupLayout { &self.instance_layout }
    pub fn static_groups(&self) -> &HashMap<(Handle, Handle, u64), StaticGroup> { &self.static_groups }
    pub fn static_instance_layout(&self) -> &BindGroupLayout { &self.static_instance_layout }
    pub fn material_layout(&self) -> &BindGroupLayout { &self.material_layout }

    fn material_override_hash(override_mat: &Option<MaterialOverride>) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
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

    pub fn for_each_animated_pick_data<F>(&self, mut f: F)
    where
        F: FnMut(Handle, &[Mat4], &[u32]),
    {
        for ((model_handle, _), group) in &self.groups {
            let matrices: Vec<Mat4> = group.instances
                .iter()
                .map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix))
                .collect();
            f(*model_handle, &matrices, &group.instance_ids);

            //println!("Animated group: ids len = {}, first few: {:?}", group.instance_ids.len(), &group.instance_ids[..group.instance_ids.len().min(5)]);
            //println!("Model {:?}: ids = {:?}", model_handle, &group.instance_ids[..group.instance_ids.len().min(5)]);
        }
    }

    pub fn for_each_static_pick_data<F>(&self, mut f: F)
    where
        F: FnMut(Handle, &[Mat4], &[u32]),
    {
        for ((mesh_handle, _, _), group) in &self.static_groups {
            let matrices: Vec<Mat4> = group.instances
                .iter()
                .map(|instance| Mat4::from_cols_array_2d(&instance.model_matrix))
                .collect();
            f(*mesh_handle, &matrices, &group.instance_ids);
        }
    }

    pub fn for_each_instance<F>(&self, resource_manager: &ResourceManager, mut f: F)
    where
        F: FnMut(InstanceInfo),
    {
        // Анимированные группы
        for ((model_handle, _), group) in &self.groups {
            let Some(model_asset) = resource_manager.get_model_asset(*model_handle) else { continue };
            for (mesh_handle, _) in &model_asset.meshes {
                for (instance_data, &id) in group.instances.iter().zip(&group.instance_ids) {
                    let world_matrix = Mat4::from_cols_array_2d(&instance_data.model_matrix);
                    f(InstanceInfo {
                        mesh_handle: *mesh_handle,
                        world_matrix,
                        instance_id: id,
                    });
                }
            }
        }
        // Статические группы
        for ((mesh_handle, _, _), group) in &self.static_groups {
            for (instance, &id) in group.instances.iter().zip(&group.instance_ids) {
                let world_matrix = Mat4::from_cols_array_2d(&instance.model_matrix);
                f(InstanceInfo {
                    mesh_handle: *mesh_handle,
                    world_matrix,
                    instance_id: id,
                });
            }
        }
    }

    fn get_actor_opacity(&self, scene: &Scene, actor_id: usize) -> f32 {
        // Найти актора по id
        let actor = match scene.get_actor(actor_id) {
            Some(a) => a,
            None => return 0.0,
        };
        // Получить его entity
        let entity = match actor.entity {
            Some(e) => e,
            None => return 0.0,
        };
        
        // Проверяем фракцию
        let faction = match scene.world.get::<&Faction>(entity) {
            Ok(f) => f,
            Err(_) => return 0.0,
        };
        // Если не враг и не гражданский, всегда видим (opacity 0.0)
        if *faction != Faction::Alien && *faction != Faction::Civilian {
            return 0.0;
        }

        // Прочитать компонент TilePosition из ECS
        let tile_pos = match scene.world.get::<&TilePosition>(entity) {
            Ok(pos) => pos,
            Err(_) => return 0.0,
        };
        // Получить тайл и его visibility
        let tile = match scene.tilemap.get_tile(tile_pos.x, tile_pos.z, tile_pos.level) {
            Some(t) => t,
            None => return 0.0,
        };
        match tile.visibility {
            2 => 0.0,   // видимый – без затемнения
            1 => 0.5,   // исследованный – полупрозрачный чёрный
            _ => 1.0,   // неисследованный – полностью чёрный (можно также пропустить рендер)
        }
    }      

    pub fn get_mesh(&self, index: usize) -> &GpuMesh {
        &self.mesh_pool[index]
    }

    /// Итерация по анимированным группам с предоставлением всех данных для отрисовки.
    pub fn for_each_animated_draw_call<F>(&self, mut f: F)
    where
        F: FnMut(&[Mat4], &[u32], &[(usize, &BindGroup)]),
    {
        for ((_model_handle, _), group) in &self.groups {
            let matrices: Vec<Mat4> = group.instances
                .iter()
                .map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix))
                .collect();
            let submeshes: Vec<(usize, &BindGroup)> = group.submeshes
                .iter()
                .map(|(idx, bg)| (*idx, bg))
                .collect();
            f(&matrices, &group.instance_ids, &submeshes);
        }
    }

    /// Итерация по статическим группам с предоставлением всех данных для отрисовки.
    pub fn for_each_static_draw_call<F>(&self, mut f: F)
    where
        F: FnMut(usize, &[Mat4], &[u32], &BindGroup),
    {
        for ((_mesh_handle, _material_handle, _), group) in &self.static_groups {
            let matrices: Vec<Mat4> = group.instances
                .iter()
                .map(|inst| Mat4::from_cols_array_2d(&inst.model_matrix))
                .collect();
            f(group.mesh_index, &matrices, &group.instance_ids, &group.material_bind_group);
        }
    }

    pub fn create_gpu_mesh_from_raw(
        &mut self,
        id:usize,
        raw: RawMesh,
        device: &Device,
    ) -> Result<GpuMesh> {
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("mesh_{}_vb", id)),
            contents: bytemuck::cast_slice(&raw.vertices),
            usage: BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("mesh_{}_ib", id)),
            contents: bytemuck::cast_slice(&raw.indices),
            usage: BufferUsages::INDEX,
        });
        let gpu_mesh = GpuMesh {
            vertex_buffer,
            index_buffer,
            num_indices: raw.indices.len() as u32,
            cpu_vertices: raw.vertices.clone(),
            cpu_indices: raw.indices.clone(),
            local_aabb: Aabb::from_vertices(&raw.vertices),            
        };
        Ok(gpu_mesh)
    }

    pub fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> usize {
        let index = self.mesh_pool.len();
        self.mesh_pool.push(gpu_mesh);
        self.mesh_handle_to_index.insert(handle, index);
        index
    }
        
}

