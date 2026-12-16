#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SkinMode {
    None,
    GlobalBind,
    BindGlobal,
    GlobalBindTranspose,
    BindGlobalTranspose,
}

impl SkinMode {
    pub fn all() -> [Self; 5] {
        [
            SkinMode::None,
            SkinMode::GlobalBind,
            SkinMode::BindGlobal,
            SkinMode::GlobalBindTranspose,
            SkinMode::BindGlobalTranspose,
        ]
    }
}
