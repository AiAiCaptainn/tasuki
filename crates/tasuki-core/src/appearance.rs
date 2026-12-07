//! How the bar looks (plan.md 6.11, Appearance page).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// An opaque colour, written as `"#RRGGBB"` in the settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Colour {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

impl fmt::Display for Colour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Why a colour could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColourError(String);

impl fmt::Display for ColourError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\" is not a colour like \"#1A2B3C\"", self.0)
    }
}

impl std::error::Error for ColourError {}

impl FromStr for Colour {
    type Err = ColourError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let error = || ColourError(text.to_owned());
        let hex = text.trim().strip_prefix('#').ok_or_else(error)?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(error());
        }
        let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| error());
        Ok(Self::rgb(part(0)?, part(2)?, part(4)?))
    }
}

impl Serialize for Colour {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Colour {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// Bar size and background.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// Bar height in logical pixels (scaled by the monitor's DPI).
    pub height: u32,
    /// Strength of the background tint, 0.0 (clear) to 1.0 (solid).
    pub opacity: f32,
    /// Colour of the background tint.
    pub tint: Colour,
    /// Blur what is behind the bar (Windows' acrylic glass).
    pub blur: bool,
}

impl Appearance {
    pub const MIN_HEIGHT: u32 = 16;
    pub const MAX_HEIGHT: u32 = 96;
}

impl Default for Appearance {
    /// Behaviour from: original MainWindow and AppBarHelper2 (40 px high,
    /// acrylic blur under a dark tint). The navy matches the original's
    /// look (human, 2026-12-07).
    fn default() -> Self {
        Self {
            height: 40,
            opacity: 0.6,
            tint: Colour::rgb(0x0B, 0x16, 0x2C),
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
            tint: Colour::rgb(0, 0, 0),
            blur: true,
        };
        assert_eq!(a.sanitize().len(), 2);
        assert_eq!(
            a,
            Appearance {
                height: 16,
                opacity: 1.0,
                tint: Colour::rgb(0, 0, 0),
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

    #[test]
    fn colours_parse_and_print() {
        let colour: Colour = "#0b162C".parse().unwrap();
        assert_eq!(colour, Colour::rgb(0x0B, 0x16, 0x2C));
        assert_eq!(colour.to_string(), "#0B162C");
        for bad in ["0B162C", "#0B162", "#0B162CC", "#GG0000", "", "#"] {
            assert!(bad.parse::<Colour>().is_err(), "{bad}");
        }
    }

    #[test]
    fn tint_round_trips_through_toml() {
        let appearance = Appearance::default();
        let text = toml::to_string(&appearance).unwrap();
        assert!(text.contains("tint = \"#0B162C\""), "{text}");
        assert_eq!(toml::from_str::<Appearance>(&text).unwrap(), appearance);
    }
}
