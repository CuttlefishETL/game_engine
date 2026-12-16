use crate::{common::commons::Handle, core::gaphics::common::types::*};


pub trait ResourceProvider {
    //fn get_gpu_mesh(&self, handle: Handle) -> Option<&GpuMesh>;
    fn get_model_asset(&self, handle: Handle) -> Option<&ModelAsset>;
    fn get_raw_material(&self, handle: Handle) -> Option<&RawMaterial>;
    fn get_raw_skeleton(&self, handle: Handle) -> Option<&RawSkeleton>;
    fn get_raw_animation(&self, handle: Handle) -> Option<&RawAnimation>;
    fn get_raw_mesh(&self, handle: Handle) -> Option<&RawMesh>;
}
