use anyhow::Result;
use crate::core::resource::ResourceManager;
use crate::core::tactical::scene::scene::Scene;
use crate::core::tactical::gl::camera::Camera;
use crate::core::tactical::gl::lighting::DirectionalLightUniform;
use crate::core::gaphics::common::gl_types::SkinMode;

/// Высокоуровневый интерфейс рендер-подсистемы.
/// Владеет всеми GPU-ресурсами (Device, Queue, Surface, pipelines, буферы).
/// Внешний код (main) не имеет доступа к низкоуровневым wgpu-объектам.
pub trait RenderEngine {
    /// Загрузить/обновить рендер-состояние из сцены:
    /// инстансы, костные матрицы, материалы, submeshes, статику.
    fn update_scene(
        &mut self,
        scene: &Scene,
        resources: &ResourceManager,
        time: f32,
    ) -> Result<()>;

    /// Полный цикл кадра: acquire → render → submit → present.
    fn render_frame(&mut self) -> Result<()>;

    /// GPU picking под координатами пикселя. Возвращает `instance_id` или `None`.
    /// Вызывать **вне** `render_frame` (после него), не во время.
    fn pick(&mut self, x: u32, y: u32) -> Option<u32>;

    /// Изменение размеров окна/свопа.
    fn resize(&mut self, width: u32, height: u32);
    fn size(&self) -> (u32, u32);

    /// Доступ к камере (для обработки ввода в main).
    fn camera_mut(&mut self) -> &mut Camera;
    fn camera(&self) -> &Camera;

    /// Установить/получить источник света.
    fn set_light(&mut self, light: DirectionalLightUniform);
    fn light(&self) -> &DirectionalLightUniform;

    /// Скиннинг-режим (переключатель для отладки).
    fn set_skin_mode(&mut self, mode: SkinMode);
    fn skin_mode(&self) -> SkinMode;

    /// Временный escape-hatch: доступ к GPU для регистрации raw-мешей
    /// (сцены/фабрики пока создают GPU-меши снаружи).
    /// TODO: заменить на `register_raw_mesh(handle, raw) -> Result<()>`
    ///       после того, как фабрика переедет на CPU-описание.
    fn device_handle(&self) -> std::sync::Arc<wgpu::Device>;
    fn queue_handle(&self) -> std::sync::Arc<wgpu::Queue>;
}

