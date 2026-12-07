//! How the bar looks (plan.md 6.11, Appearance page).

use serde::{Deserialize, Serialize};

/// Bar size and background.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// Bar height in logical pixels (scaled by the monitor's DPI).
    pub height: u32,
    /// Darkness of the background tint, 0.0 (clear) to 1.0 (solid).
    pub opacity: f32,
    /// Blur what is behind the bar (Windows' acrylic glass).
    pub blur: bool,
}

impl Appearance {
    pub const MIN_HEIGHT: u32 = 16;
    pub const MAX_HEIGHT: u32 = 96;
}

impl Default for Appearance {
    /// Behaviour from: original MainWindow and AppBarHelper2 (40 px high,
    /// acrylic blur under a dark tint).
    fn default() -> Self {
        Self {
            height: 40,
            opacity: 0.6,
            blur: true,
        }
    }
}

impl Appearance {
    /// Clamps out-of-range values, returning a message for each.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut issues = Vec::new();
        if !(Self::MIN_HEIGHT..=Self::MAX_HEIGHT).contains(&self.height) {
            let clamped = self.height.clamp(Self::MIN_HEIGHT, Self::MAX_HEIGHT);
            issues.push(format!(
                "height {} is outside {} to {}; using {clamped}",
                self.height,
                Self::MIN_HEIGHT,
                Self::MAX_HEIGHT
            ));
            self.height = clamped;
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            let fixed = if self.opacity.is_nan() {
                Self::default().opacity
            } else {
                self.opacity.clamp(0.0, 1.0)
            };
            issues.push(format!(
                "opacity {} is outside 0 to 1; using {fixed}",
                self.opacity
            ));
            self.opacity = fixed;
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps() {
        let mut a = Appearance {
            height: 4,
            opacity: 1.5,
            blur: true,
        };
        assert_eq!(a.sanitize().len(), 2);
        assert_eq!(
            a,
            Appearance {
                height: 16,
                opacity: 1.0,
                blur: true,
            }
        );
        assert!(a.sanitize().is_empty());

        let mut nan = Appearance {
            opacity: f32::NAN,
            ..Appearance::default()
        };
        assert_eq!(nan.sanitize().len(), 1);
        assert_eq!(nan.opacity, Appearance::default().opacity);
    }
}
