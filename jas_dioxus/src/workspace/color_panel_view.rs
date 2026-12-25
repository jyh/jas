//! Color panel mode enum.
//!
//! The Color panel itself is rendered from `workspace/panels/color.yaml`.
//! This module retains `ColorMode`, shared across the web workspace and panel
//! modules, and stays ungated so its round-trip test runs in native builds too.

/// Panel-local color mode.
// Used by web-gated workspace/panel modules; ungated so tests run natively.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code)]
pub(crate) enum ColorMode {
    Grayscale,
    Hsb,
    Rgb,
    Cmyk,
    WebSafeRgb,
}

// Used by web-gated workspace/panel modules; ungated so tests run natively.
#[allow(dead_code)]
impl ColorMode {
    pub const ALL: &[ColorMode] = &[
        ColorMode::Grayscale,
        ColorMode::Hsb,
        ColorMode::Rgb,
        ColorMode::Cmyk,
        ColorMode::WebSafeRgb,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Grayscale => "Grayscale",
            Self::Hsb => "HSB",
            Self::Rgb => "RGB",
            Self::Cmyk => "CMYK",
            Self::WebSafeRgb => "Web Safe RGB",
        }
    }

    pub fn command(self) -> &'static str {
        match self {
            Self::Grayscale => "mode_grayscale",
            Self::Hsb => "mode_hsb",
            Self::Rgb => "mode_rgb",
            Self::Cmyk => "mode_cmyk",
            Self::WebSafeRgb => "mode_web_safe_rgb",
        }
    }

    pub fn from_command(cmd: &str) -> Option<Self> {
        match cmd {
            "mode_grayscale" => Some(Self::Grayscale),
            "mode_hsb" => Some(Self::Hsb),
            "mode_rgb" => Some(Self::Rgb),
            "mode_cmyk" => Some(Self::Cmyk),
            "mode_web_safe_rgb" => Some(Self::WebSafeRgb),
            _ => None,
        }
    }

    /// The slug color.yaml's `state.mode` enum declares for this mode, and the
    /// value its menu rows compare against (`panel.mode == "cmyk"`). The one
    /// spelling of the bundle's own vocabulary: the menu context publishes it
    /// and a `set_panel_state {panel: color, key: mode}` write parses it back.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Grayscale => "grayscale",
            Self::Hsb => "hsb",
            Self::Rgb => "rgb",
            Self::Cmyk => "cmyk",
            Self::WebSafeRgb => "web_safe_rgb",
        }
    }

    /// Inverse of [`ColorMode::slug`]; None for a value the enum does not name.
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|m| m.slug() == slug)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_mode_roundtrip() {
        for mode in ColorMode::ALL {
            let cmd = mode.command();
            let back = ColorMode::from_command(cmd);
            assert_eq!(back, Some(*mode));
        }
    }
}
