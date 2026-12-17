use anyhow::Result;
use std::sync::Arc;
use crate::common::commons::Handle;
use crate::core::gaphics::common::gl_types::SkinMode;
use crate::core::gaphics::common::types::{RawAnimation, RawMaterial, RawMesh, RawSkeleton};
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::lighting::DirectionalLightUniform;
use crate::core::gaphics::render::scene::RenderScene;

pub trait RenderEngine {
    /// Per-frame
    fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()>;

    /// Phase: textures on any mesh. Registers flat RGBA8 bytes under handle (register BEFORE
    /// any material referencing it; None handle material → white 1x1 fallback in static bind).
    fn register_texture(&mut self, handle: Handle, rgba: &[u8], width: u32, height: u32) -> Result<()>;

    /// Batch-split sync (Phase E-lite). Ground tiles and animated actors go through
    /// SEPARATE version gates: ground keeps a stable version (never re-hashed/re-uploaded
    /// after the first sync), actors bump theirs on animation. Same shape as sync_render_scene,
    /// object-safe; additive to the trait.
    fn sync_render_ground(&mut self, scene: &RenderScene) -> Result<()>;
    fn sync_render_actors(&mut self, scene: &RenderScene) -> Result<()>;
    fn render_frame(&mut self) -> Result<()>;
    fn pick(&mut self, x: u32, y: u32) -> Option<u32>;
    fn resize(&mut self, width: u32, height: u32);
    fn size(&self) -> (u32, u32);

    // View
    fn camera_mut(&mut self) -> &mut Camera;
    fn camera(&self) -> &Camera;
    fn set_light(&mut self, light: DirectionalLightUniform);
    fn light(&self) -> &DirectionalLightUniform;
    fn set_skin_mode(&mut self, mode: SkinMode);
    fn skin_mode(&self) -> SkinMode;

    // Push — регистрация ресурсов (одноразово)
    fn register_mesh(&mut self, handle: Handle, raw: RawMesh) -> Result<usize>;
    fn register_material(&mut self, handle: Handle, raw: &RawMaterial) -> Result<()>;
    fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>);
    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>);

    /// Read ONE texel of the last rendered frame as raw RGBA8 (headless-readback path,
    /// used by self-analyzing pixel tests "какая точка какого цвета" + simulated clicks).
    /// Returns None when (x,y) is outside the framebuffer.
    fn read_pixel(&mut self, x: u32, y: u32) -> Option<[u8; 4]>;
}