use std::sync::Arc;
use glam::{Mat4, Quat, Vec3};
use gltf::animation::Property;

use crate::core::{common::commons::Handle, gaphics::common::gl_types::SkinMode, resource::provider::ResourceProvider};

/// Сервис для вычисления матриц костей.
/// Использует `dyn ResourceProvider` для доступа к скелетам и анимациям.
pub struct AnimationEvaluator {
    resources: Arc<dyn ResourceProvider + Send + Sync>,
    skin_mode: SkinMode,
}

impl AnimationEvaluator {
    /// Создаёт новый `AnimationEvaluator`.
    ///
    /// # Arguments
    /// * `resources` - `Arc<dyn ResourceProvider>` (например, `Arc<ResourceManager>`).
    /// * `skin_mode` - начальный режим скиннинга.
    pub fn new(resources: Arc<dyn ResourceProvider + Send + Sync>) -> Self {
        Self { resources:resources, skin_mode:SkinMode::None, }
    }

    pub fn set_skin_mode(&mut self, mode: SkinMode) {
        self.skin_mode = mode;
    }

    pub fn skin_mode(&self) -> SkinMode {
        self.skin_mode
    }

    pub fn compute_bone_matrices(
        &self,
        skeleton_handle: Handle,
        animation_handle: Handle,
        time: f32,
    ) -> Vec<[f32; 16]> {
        let skeleton = self.resources
            .get_raw_skeleton(skeleton_handle)
            .expect("Skeleton not found");
        let animation = self.resources
            .get_raw_animation(animation_handle)
            .expect("Animation not found");
        
        let bone_count = skeleton.bone_count as usize;
        let mut local_matrices = vec![Mat4::IDENTITY; bone_count];

        let duration = animation.duration;
        let time = time % duration;

        // --- Анимационная логика (копия из вашего кода) ---
        for channel in &animation.channels {
            let node_idx = channel.node_index;
            let Some(&bone_idx) = skeleton.node_to_index.get(&node_idx) else { continue };
            if bone_idx >= bone_count { continue; }
            let sampler = &channel.sampler;
            let times = &sampler.input_times;
            let values = &sampler.output_values;
            if times.is_empty() || values.is_empty() { continue; }
            let idx = match times.binary_search_by(|&v| v.partial_cmp(&time).unwrap()) {
                Ok(i) => i,
                Err(i) => {
                    if i == 0 { 0 }
                    else if i >= times.len() { times.len() - 1 }
                    else { i - 1 }
                }
            };
            let t0 = times[idx];
            let t1 = if idx + 1 < times.len() { times[idx + 1] } else { times[idx] };
            let factor = if (t1 - t0).abs() > 1e-6 { (time - t0) / (t1 - t0) } else { 0.0 };
            let value0 = &values[idx];
            let value1 = if idx + 1 < values.len() { &values[idx + 1] } else { &values[idx] };
            let transform = match sampler.path {
                Property::Translation => {
                    let t0 = Vec3::new(value0[0], value0[1], value0[2]);
                    let t1 = Vec3::new(value1[0], value1[1], value1[2]);
                    let t = t0.lerp(t1, factor);
                    Mat4::from_translation(t)
                }
                Property::Rotation => {
                    let q0 = Quat::from_array([value0[0], value0[1], value0[2], value0[3]]);
                    let q1 = Quat::from_array([value1[0], value1[1], value1[2], value1[3]]);
                    let q = q0.normalize().slerp(q1.normalize(), factor);
                    Mat4::from_quat(q)
                }
                Property::Scale => {
                    let s0 = Vec3::new(value0[0], value0[1], value0[2]);
                    let s1 = Vec3::new(value1[0], value1[1], value1[2]);
                    let s = s0.lerp(s1, factor);
                    Mat4::from_scale(s)
                }
                _ => Mat4::IDENTITY,
            };
            local_matrices[bone_idx] = transform * local_matrices[bone_idx];
        }

        // Построение глобальных матриц
        let mut global_matrices = vec![Mat4::IDENTITY; bone_count];
        for &j in skeleton.joint_order.iter().rev() {
            if let Some(parent) = skeleton.joint_parents[j] {
                global_matrices[j] = global_matrices[parent] * local_matrices[j];
            } else {
                global_matrices[j] = local_matrices[j];
            }
        }

        // Применение inverse bind matrices согласно выбранному режиму
        let skin_matrices = match self.skin_mode {
            SkinMode::None => global_matrices,
            SkinMode::GlobalBind => global_matrices.iter().zip(&skeleton.inverse_bind_matrices)
                .map(|(g, b)| *g * *b).collect(),
            SkinMode::BindGlobal => global_matrices.iter().zip(&skeleton.inverse_bind_matrices)
                .map(|(g, b)| *b * *g).collect(),
            SkinMode::GlobalBindTranspose => global_matrices.iter().zip(&skeleton.inverse_bind_matrices)
                .map(|(g, b)| *g * b.transpose()).collect(),
            SkinMode::BindGlobalTranspose => global_matrices.iter().zip(&skeleton.inverse_bind_matrices)
                .map(|(g, b)| b.transpose() * *g).collect(),
        };

        skin_matrices.iter().map(|m| m.to_cols_array()).collect()
    }
}