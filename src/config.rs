use std::fs;
use std::path::PathBuf;

use crate::theme::ThemeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyPreset {
    OptCmdV,
    CtrlOptV,
    ShiftCmdV,
    Disabled,
}

impl HotkeyPreset {
    pub fn label(self) -> &'static str {
        match self {
            HotkeyPreset::OptCmdV => "⌥⌘V",
            HotkeyPreset::CtrlOptV => "⌃⌥V",
            HotkeyPreset::ShiftCmdV => "⇧⌘V",
            HotkeyPreset::Disabled => "Off",
        }
    }

    pub fn next(self) -> Self {
        match self {
            HotkeyPreset::OptCmdV => HotkeyPreset::CtrlOptV,
            HotkeyPreset::CtrlOptV => HotkeyPreset::ShiftCmdV,
            HotkeyPreset::ShiftCmdV => HotkeyPreset::Disabled,
            HotkeyPreset::Disabled => HotkeyPreset::OptCmdV,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            HotkeyPreset::OptCmdV => "opt_cmd_v",
            HotkeyPreset::CtrlOptV => "ctrl_opt_v",
            HotkeyPreset::ShiftCmdV => "shift_cmd_v",
            HotkeyPreset::Disabled => "disabled",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "ctrl_opt_v" => HotkeyPreset::CtrlOptV,
            "shift_cmd_v" => HotkeyPreset::ShiftCmdV,
            "disabled" => HotkeyPreset::Disabled,
            _ => HotkeyPreset::OptCmdV,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactStyle {
    SlimWings,
    Hidden,
    UnderNotch,
}

impl CompactStyle {
    pub fn label(self) -> &'static str {
        match self {
            CompactStyle::SlimWings => "Slim Wings",
            CompactStyle::Hidden => "Hidden",
            CompactStyle::UnderNotch => "Under Notch",
        }
    }

    pub fn next(self) -> Self {
        match self {
            CompactStyle::SlimWings => CompactStyle::Hidden,
            CompactStyle::Hidden => CompactStyle::UnderNotch,
            CompactStyle::UnderNotch => CompactStyle::SlimWings,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CompactStyle::SlimWings => "slim_wings",
            CompactStyle::Hidden => "hidden",
            CompactStyle::UnderNotch => "under_notch",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "hidden" => CompactStyle::Hidden,
            "under_notch" => CompactStyle::UnderNotch,
            _ => CompactStyle::SlimWings,
        }
    }
}

#[derive(Debug, Clone)]
pub struct IslandConfig {
    /// Extra width added to `notch_width` in compact mode so concave ears sit outside the hardware notch.
    pub notch_width_offset: f64,
    pub compact_style: CompactStyle,
    pub theme: ThemeId,
    pub volume_hud_enabled: bool,
    pub clipboard_enabled: bool,
    pub clipboard_hotkey: HotkeyPreset,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            notch_width_offset: 16.0,
            compact_style: CompactStyle::SlimWings,
            theme: ThemeId::AppleOled,
            volume_hud_enabled: true,
            clipboard_enabled: true,
            clipboard_hotkey: HotkeyPreset::OptCmdV,
        }
    }
}

impl IslandConfig {
    fn config_path() -> Option<PathBuf> {
        let home = std::env::var("HOME").ok()?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("rust-dynamic-island")
                .join("config.ini"),
        )
    }

    pub fn load() -> Self {
        let mut cfg = Self::default();
        let Some(path) = Self::config_path() else {
            return cfg;
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return cfg;
        };
        for line in contents.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "notch_width_offset" => {
                    if let Ok(val) = v.trim().parse::<f64>() {
                        cfg.notch_width_offset = val.clamp(-20.0, 60.0);
                    }
                }
                "compact_style" => {
                    cfg.compact_style = CompactStyle::from_str(v);
                }
                "theme" => {
                    cfg.theme = ThemeId::from_str(v);
                }
                "volume_hud_enabled" => {
                    cfg.volume_hud_enabled = v.trim() == "true";
                }
                "clipboard_enabled" => {
                    cfg.clipboard_enabled = v.trim() == "true";
                }
                "clipboard_hotkey" => {
                    cfg.clipboard_hotkey = HotkeyPreset::from_str(v);
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let data = format!(
            "notch_width_offset={:.1}\ncompact_style={}\ntheme={}\nvolume_hud_enabled={}\nclipboard_enabled={}\nclipboard_hotkey={}\n",
            self.notch_width_offset,
            self.compact_style.as_str(),
            self.theme.as_str(),
            self.volume_hud_enabled,
            self.clipboard_enabled,
            self.clipboard_hotkey.as_str()
        );
        let _ = fs::write(path, data);
    }
}
