use glam::{Mat4, Quat, Vec3};
use gltf::animation::Property;

use crate::core::gaphics::common::gl_types::SkinMode;
use crate::core::gaphics::common::types::{RawAnimation, RawSkeleton};

/// РЎРµСЂРІРёСЃ РґР»СЏ РІС‹С‡РёСЃР»РµРЅРёСЏ РјР°С‚СЂРёС† РєРѕСЃС‚РµР№.
/// Р”Р°РЅРЅС‹Рµ СЃРєРµР»РµС‚Р°/Р°РЅРёРјР°С†РёРё РїСЂРёС…РѕРґСЏС‚ РїР°СЂР°РјРµС‚СЂР°РјРё вЂ” Р±РµР· `ResourceProvider`.
pub struct AnimationEvaluator {
    skin_mode: SkinMode,
}

impl AnimationEvaluator {
    /// РЎРѕР·РґР°С‘С‚ РЅРѕРІС‹Р№ `AnimationEvaluator` Р±РµР· РїСЂРёРІСЏР·РєРё Рє СЂРµСЃСѓСЂСЃР°Рј.
    pub fn new() -> Self {
        Self { skin_mode: SkinMode::None }
    }

    pub fn set_skin_mode(&mut self, mode: SkinMode) {
        self.skin_mode = mode;
    }

    pub fn skin_mode(&self) -> SkinMode {
        self.skin_mode
    }

    pub fn compute_bone_matrices_from(
        &self,
        skeleton: &RawSkeleton,
        animation: &RawAnimation,
        time: f32,
    ) -> Vec<[f32; 16]> {
        let bone_count = skeleton.bone_count as usize;
        let mut local_matrices = vec![Mat4::IDENTITY; bone_count];

        let duration = animation.duration;
        let time = time % duration;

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

        // РџРѕСЃС‚СЂРѕРµРЅРёРµ РіР»РѕР±Р°Р»СЊРЅС‹С… РјР°С‚СЂРёС†
        let mut global_matrices = vec![Mat4::IDENTITY; bone_count];
        for &j in skeleton.joint_order.iter().rev() {
            if let Some(parent) = skeleton.joint_parents[j] {
                global_matrices[j] = global_matrices[parent] * local_matrices[j];
            } else {
                global_matrices[j] = local_matrices[j];
            }
        }

        // РџСЂРёРјРµРЅРµРЅРёРµ inverse bind matrices СЃРѕРіР»Р°СЃРЅРѕ РІС‹Р±СЂР°РЅРЅРѕРјСѓ СЂРµР¶РёРјСѓ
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
#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;
    use gltf::animation::{Interpolation, Property};

    fn skeleton() -> RawSkeleton {
        RawSkeleton {
            bone_count: 2,
            joint_parents: vec![None, Some(0)],
            inverse_bind_matrices: vec![Mat4::IDENTITY, Mat4::IDENTITY],
            joint_order: vec![0, 1],
            node_to_index: [(0usize, 0usize), (1usize, 1usize)].into_iter().collect(),
            bone_name_to_index: std::collections::HashMap::new(),
        }
    }

    fn translation_channel(node: usize, t0: f32, t1: f32) -> crate::core::gaphics::common::types::AnimationChannel {
        crate::core::gaphics::common::types::AnimationChannel {
            node_index: node,
            node_name: None,
            sampler: crate::core::gaphics::common::types::AnimationSampler {
                input_times: vec![0.0, 1.0],
                output_values: vec![vec![t0, 0.0, 0.0], vec![t1, 0.0, 0.0]],
                interpolation: Interpolation::Linear,
                path: Property::Translation,
            },
        }
    }

    #[test]
    fn new_defaults_to_none_skin_mode() {
        let ev = AnimationEvaluator::new();
        assert_eq!(ev.skin_mode(), SkinMode::None);
    }

    #[test]
    fn set_skin_mode_changes_mode() {
        let mut ev = AnimationEvaluator::new();
        ev.set_skin_mode(SkinMode::BindGlobal);
        assert_eq!(ev.skin_mode(), SkinMode::BindGlobal);
    }

    #[test]
    fn compute_bone_matrices_identity_for_empty_animation() {
        let ev = AnimationEvaluator::new();
        let skel = skeleton();
        let anim = RawAnimation { name: "a".into(), duration: 1.0, channels: vec![] };
        let mats = ev.compute_bone_matrices_from(&skel, &anim, 0.5);
        assert_eq!(mats.len(), 2);
        assert_eq!(mats[0], Mat4::IDENTITY.to_cols_array());
    }

    #[test]
    fn compute_bone_matrices_translation_interpolates() {
        let ev = AnimationEvaluator::new();
        let skel = skeleton();
        let anim = RawAnimation { name: "a".into(), duration: 1.0, channels: vec![translation_channel(0, 0.0, 2.0)] };
        let mats = ev.compute_bone_matrices_from(&skel, &anim, 0.5);
        let expected = Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)).to_cols_array();
        assert_eq!(mats[0], expected);
    }

    #[test]
    fn compute_bone_matrices_time_wraps_duration() {
        let ev = AnimationEvaluator::new();
        let skel = skeleton();
        let anim = RawAnimation { name: "a".into(), duration: 1.0, channels: vec![translation_channel(0, 0.0, 2.0)] };
        // time 1.5 wraps to 0.5 -> translation = 1.0
        let mats = ev.compute_bone_matrices_from(&skel, &anim, 1.5);
        assert_eq!(mats[0], Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)).to_cols_array());
    }

    #[test]
    fn compute_bone_matrices_includes_child_parent_multiply() {
        let ev = AnimationEvaluator::new();
        let skel = skeleton();
        let anim = RawAnimation { name: "a".into(), duration: 1.0, channels: vec![translation_channel(1, 0.0, 3.0)] };
        let mats = ev.compute_bone_matrices_from(&skel, &anim, 0.0);
        assert_eq!(mats[1], Mat4::IDENTITY.to_cols_array());
    }

    #[test]
    fn compute_bone_matrices_skin_mode_global_bind_applies_inverse() {
        let mut ev = AnimationEvaluator::new();
        ev.set_skin_mode(SkinMode::GlobalBind);
        let mut skel = skeleton();
        skel.inverse_bind_matrices = vec![Mat4::from_scale(Vec3::splat(2.0)), Mat4::IDENTITY];
        let anim = RawAnimation { name: "a".into(), duration: 1.0, channels: vec![] };
        let mats = ev.compute_bone_matrices_from(&skel, &anim, 0.0);
        assert_eq!(mats[0], Mat4::from_scale(Vec3::splat(2.0)).to_cols_array());
    }
}


