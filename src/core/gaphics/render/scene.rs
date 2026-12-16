use glam::Mat4;

use crate::{common::commons::Handle, core::gaphics::common::structures::MaterialOverride};

/// Полный render-снимок. Не зависит от Scene/Actor/ECS.
pub struct RenderScene {
    pub version: u64,
    pub instances: Vec<RenderInstance>,
}

pub struct RenderInstance {
    /// Уникальный id для picking. Game-side резолвит (actor.id или part.instance_id).
    pub instance_id: u32,

    pub mesh_handle: Handle,
    pub transform: Mat4,

    pub material: MaterialRef,
    pub skinning: Option<SkinningRef>,

    /// Tint/fog/opacity. Как именно интерпретируется — решает шейдер.
    pub color: [f32; 4],

    /// false → instance не рендерится (можно просто не класть в Vec).
    pub visible: bool,
}

pub struct MaterialRef {
    pub handle: Handle,
    pub override_: Option<MaterialOverride>,
}

/// Если skinning есть — графика сама посчитает костные матрицы
/// из зарегистрированных skeleton/animation.
pub struct SkinningRef {
    pub skeleton: Handle,
    pub clip: Handle,
    pub time: f32,
}