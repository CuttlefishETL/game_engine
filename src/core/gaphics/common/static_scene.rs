// core/gaphics/common/static_scene.rs

use crate::{common::commons::Handle, core::gaphics::common::structures::MaterialOverride};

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