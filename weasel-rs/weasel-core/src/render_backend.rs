//! Rabbit's global renderer preference; independent of IPC and UIStyle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderBackend {
    #[default]
    D2d,
    Vello,
}
impl RenderBackend {
    pub const KEY: &str = "experimental/render_backend";
    pub fn from_config(value: Option<&str>) -> Self {
        if value == Some("vello") {
            Self::Vello
        } else {
            Self::D2d
        }
    }
    pub const fn as_config(self) -> &'static str {
        match self {
            Self::D2d => "d2d",
            Self::Vello => "vello",
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_or_unknown_backend_keeps_d2d() {
        for value in [None, Some("d2d"), Some("unknown"), Some("")] {
            assert_eq!(RenderBackend::from_config(value), RenderBackend::D2d);
        }
        assert_eq!(
            RenderBackend::from_config(Some("vello")),
            RenderBackend::Vello
        );
    }
}
