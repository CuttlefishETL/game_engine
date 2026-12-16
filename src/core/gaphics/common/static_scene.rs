
// core/common/static_scene.rs
use crate::core::{common::commons::{Handle, MaterialOverride}, tactical::scene::actor::Actor};

/// Одна часть составного статического объекта: один меш + много инстансов.
pub struct StaticPart {
    pub mesh_handle: Handle,
    pub transforms: Vec<glam::Mat4>,
    pub instance_ids: Vec<u32>,
    pub material_handle: Handle,
    pub material_override: Option<MaterialOverride>,
    pub active: Vec<bool>,
}

/// Составной статический объект из одной или нескольких частей.
pub struct CompositeStaticObject {
    pub parts: Vec<StaticPart>,
}

/// Абстракция над сценой, предоставляющая данные статической геометрии
/// рендер-подсистеме без привязки к конкретному типу `Scene`.
pub trait StaticSceneProvider {
    /// Монотонно растущая версия, меняется при любом изменении статики.
    fn static_version(&self) -> u64;

    /// Все статические объекты сцены.
    fn static_objects(&self) -> &[CompositeStaticObject];

    fn actors(&self) -> &[Actor];

}