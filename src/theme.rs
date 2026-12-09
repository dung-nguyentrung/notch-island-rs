use objc2::rc::Retained;
use objc2_app_kit::NSColor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    AppleOled,
    MidnightGlass,
    Aurora,
    Sakura,
    Sunset,
    Monochrome,
    Tet,
    Christmas,
    Minions,
}

impl ThemeId {
    pub fn label(self) -> &'static str {
        match self {
            ThemeId::AppleOled => "Apple OLED",
            ThemeId::MidnightGlass => "Midnight",
            ThemeId::Aurora => "Aurora",
            ThemeId::Sakura => "Sakura",
            ThemeId::Sunset => "Sunset",
            ThemeId::Monochrome => "Monochrome",
            ThemeId::Tet => "Tết",
            ThemeId::Christmas => "Christmas",
            ThemeId::Minions => "Minions",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeId::AppleOled => ThemeId::MidnightGlass,
            ThemeId::MidnightGlass => ThemeId::Aurora,
            ThemeId::Aurora => ThemeId::Sakura,
            ThemeId::Sakura => ThemeId::Sunset,
            ThemeId::Sunset => ThemeId::Monochrome,
            ThemeId::Monochrome => ThemeId::Tet,
            ThemeId::Tet => ThemeId::Christmas,
            ThemeId::Christmas => ThemeId::Minions,
            ThemeId::Minions => ThemeId::AppleOled,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeId::AppleOled => "apple_oled",
            ThemeId::MidnightGlass => "midnight",
            ThemeId::Aurora => "aurora",
            ThemeId::Sakura => "sakura",
            ThemeId::Sunset => "sunset",
            ThemeId::Monochrome => "monochrome",
            ThemeId::Tet => "tet",
            ThemeId::Christmas => "christmas",
            ThemeId::Minions => "minions",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "midnight" => ThemeId::MidnightGlass,
            "aurora" => ThemeId::Aurora,
            "sakura" => ThemeId::Sakura,
            "sunset" => ThemeId::Sunset,
            "monochrome" => ThemeId::Monochrome,
            "tet" => ThemeId::Tet,
            "christmas" => ThemeId::Christmas,
            "minions" => ThemeId::Minions,
            _ => ThemeId::AppleOled,
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            ThemeId::AppleOled => ThemePalette {
                bg_expanded: (0.0, 0.0, 0.0),
                rim: (1.0, 1.0, 1.0, 0.14),
                accent: (0.039, 0.518, 1.0),          // Apple Blue #0A84FF
                wave_start: (1.0, 0.24, 0.40),        // Apple Music Pink
                wave_end: (0.75, 0.40, 0.95),         // Violet
                scrubber: (1.0, 1.0, 1.0),
            },
            ThemeId::MidnightGlass => ThemePalette {
                bg_expanded: (0.035, 0.055, 0.125),   // Deep Space Indigo
                rim: (0.42, 0.72, 1.0, 0.24),
                accent: (0.353, 0.784, 0.980),        // Apple Cyan #5AC8FA
                wave_start: (0.28, 0.84, 1.0),
                wave_end: (0.22, 0.46, 1.0),
                scrubber: (0.58, 0.86, 1.0),
            },
            ThemeId::Aurora => ThemePalette {
                bg_expanded: (0.018, 0.075, 0.078),   // Deep Obsidian Teal
                rim: (0.24, 0.92, 0.68, 0.22),
                accent: (0.188, 0.820, 0.345),        // Emerald #30D158
                wave_start: (0.20, 0.94, 0.56),
                wave_end: (0.25, 0.80, 0.98),
                scrubber: (0.40, 0.95, 0.74),
            },
            ThemeId::Sakura => ThemePalette {
                bg_expanded: (0.085, 0.032, 0.062),   // Deep Rose Black
                rim: (1.0, 0.46, 0.68, 0.24),
                accent: (1.0, 0.216, 0.373),          // Apple Pink #FF375F
                wave_start: (1.0, 0.42, 0.68),
                wave_end: (1.0, 0.68, 0.56),
                scrubber: (1.0, 0.68, 0.82),
            },
            ThemeId::Sunset => ThemePalette {
                bg_expanded: (0.085, 0.042, 0.022),   // Warm Espresso Black
                rim: (1.0, 0.65, 0.20, 0.24),
                accent: (1.0, 0.624, 0.039),          // Apple Orange #FF9F0A
                wave_start: (1.0, 0.74, 0.18),
                wave_end: (1.0, 0.32, 0.26),
                scrubber: (1.0, 0.76, 0.36),
            },
            ThemeId::Monochrome => ThemePalette {
                bg_expanded: (0.015, 0.015, 0.018),   // Pure Matte Black
                rim: (1.0, 1.0, 1.0, 0.22),
                accent: (0.92, 0.92, 0.94),           // Crisp Silver
                wave_start: (1.0, 1.0, 1.0),
                wave_end: (0.58, 0.58, 0.62),
                scrubber: (0.96, 0.96, 0.98),
            },
            ThemeId::Tet => ThemePalette {
                bg_expanded: (0.145, 0.022, 0.024),   // Lucky Crimson Red
                rim: (1.0, 0.82, 0.14, 0.38),         // Imperial Gold Rim
                accent: (1.0, 0.84, 0.08),            // Mai Blossom Gold #FFD614
                wave_start: (1.0, 0.86, 0.12),        // Gold
                wave_end: (1.0, 0.24, 0.18),          // Festive Red
                scrubber: (1.0, 0.84, 0.14),
            },
            ThemeId::Christmas => ThemePalette {
                bg_expanded: (0.020, 0.095, 0.052),   // Deep Pine Forest Green
                rim: (1.0, 0.30, 0.28, 0.34),         // Holly Berry Red Rim
                accent: (1.0, 0.27, 0.24),            // Christmas Red #FF453A
                wave_start: (1.0, 0.26, 0.24),        // Red
                wave_end: (0.24, 0.88, 0.46),         // Pine Green
                scrubber: (0.95, 0.98, 1.0),          // Snow White
            },
            ThemeId::Minions => ThemePalette {
                bg_expanded: (0.040, 0.075, 0.135),   // Overalls Denim Navy
                rim: (1.0, 0.86, 0.12, 0.42),         // Banana Yellow Rim
                accent: (1.0, 0.88, 0.14),            // Minion Banana Yellow #FFE024
                wave_start: (1.0, 0.88, 0.14),        // Banana Yellow
                wave_end: (0.22, 0.56, 0.96),         // Denim Blue
                scrubber: (1.0, 0.88, 0.16),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg_expanded: (f64, f64, f64),
    pub rim: (f64, f64, f64, f64),
    pub accent: (f64, f64, f64),
    pub wave_start: (f64, f64, f64),
    pub wave_end: (f64, f64, f64),
    pub scrubber: (f64, f64, f64),
}

impl ThemePalette {
    /// Blends smoothly from pure `#000000` (when collapsed in the notch) to the theme's expanded body tint.
    pub fn body_color(&self, expand_progress: f64) -> Retained<NSColor> {
        let p = expand_progress.clamp(0.0, 1.0);
        NSColor::colorWithSRGBRed_green_blue_alpha(
            self.bg_expanded.0 * p,
            self.bg_expanded.1 * p,
            self.bg_expanded.2 * p,
            1.0,
        )
    }

    pub fn rim_color(&self, expand_progress: f64) -> Retained<NSColor> {
        let p = expand_progress.clamp(0.0, 1.0);
        NSColor::colorWithSRGBRed_green_blue_alpha(
            self.rim.0,
            self.rim.1,
            self.rim.2,
            self.rim.3 * p,
        )
    }

    pub fn accent_color(&self, alpha: f64) -> Retained<NSColor> {
        NSColor::colorWithSRGBRed_green_blue_alpha(self.accent.0, self.accent.1, self.accent.2, alpha)
    }

    pub fn scrubber_color(&self, alpha: f64) -> Retained<NSColor> {
        NSColor::colorWithSRGBRed_green_blue_alpha(
            self.scrubber.0,
            self.scrubber.1,
            self.scrubber.2,
            alpha,
        )
    }

    pub fn wave_color(&self, t: f64, alpha: f64) -> Retained<NSColor> {
        let t = t.clamp(0.0, 1.0);
        let r = self.wave_start.0 + (self.wave_end.0 - self.wave_start.0) * t;
        let g = self.wave_start.1 + (self.wave_end.1 - self.wave_start.1) * t;
        let b = self.wave_start.2 + (self.wave_end.2 - self.wave_start.2) * t;
        NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, alpha)
    }
}
