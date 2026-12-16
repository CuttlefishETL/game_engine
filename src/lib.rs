// src/lib.rs
pub mod common;
pub mod core;

pub use crate::core::gaphics::common::gl_types::SkinMode;
pub use crate::core::gaphics::common::structures::{MaterialOverride, Vertex};
pub use crate::core::gaphics::common::types::{RawMesh, RawMaterial, RawSkeleton, RawAnimation};
pub use crate::common::commons::Handle;