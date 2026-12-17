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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_returns_all_five_variants() {
        let all = SkinMode::all();
        assert_eq!(all.len(), 5);
        assert!(all.contains(&SkinMode::None));
        assert!(all.contains(&SkinMode::GlobalBind));
        assert!(all.contains(&SkinMode::BindGlobal));
        assert!(all.contains(&SkinMode::GlobalBindTranspose));
        assert!(all.contains(&SkinMode::BindGlobalTranspose));
    }

    #[test]
    fn variants_are_partial_eq_and_copy() {
        let a = SkinMode::BindGlobal;
        let b = a;
        assert_eq!(a, b);
    }
}
