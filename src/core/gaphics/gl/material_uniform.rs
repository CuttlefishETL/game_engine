#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MaterialUniform {
    pub base_color_factor: [f32; 4], // 0-15
    pub metallic_factor: f32,        // 16-19
    pub roughness_factor: f32,       // 20-23
    pub _pad1: [u32; 2],             // 24-31 (alignment 8 в WGSL → 24-31)
    pub emissive_factor: [f32; 3],   // 32-43 (alignment 16 → 32-47 с паддингом, но мы разделим)
    // В WGSL после emissive_factor автоматически добавляется 4 байта паддинга до 48.
    // Мы добавим явное поле _pad2, которое займёт эти 4 байта.
    pub _pad2: u32,                  // 44-47 (заполняет паддинг)
    pub double_sided: u32,           // 48-51
    // Следующее поле _padding (vec3<f32>) должно начинаться на 64 (alignment 16).
    // Добавляем 12 байт паддинга (52-63)
    pub _pad3: [u32; 3],             // 52-63
    pub _padding: [f32; 3],          // 64-75
    // В WGSL после _padding автоматически добавляется 4 байта паддинга до 80.
    pub _pad4: f32,                  // 76-79
    pub _padding2: [f32; 4],         // 80-95
}

impl Default for MaterialUniform {
    fn default() -> Self {
        Self {
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            metallic_factor: 0.0,
            roughness_factor: 0.5,
            _pad1: [0, 0],
            emissive_factor: [0.0, 0.0, 0.0],
            _pad2: 0,
            double_sided: 0,
            _pad3: [0, 0, 0],
            _padding: [0.0, 0.0, 0.0],
            _pad4: 0.0,
            _padding2: [0.0, 0.0, 0.0, 0.0],
        }
    }
}
