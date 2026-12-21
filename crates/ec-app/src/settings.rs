//! Persistent application settings and lightweight UI localisation.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Ru,
}

impl Default for Lang {
    fn default() -> Self {
        // Hardware/legacy schematics use English instrument labels; Russian is
        // available in Settings → Language.
        Lang::En
    }
}

impl Lang {
    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Ru => "Русский",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SymbolStyle {
    Ewb,
    Gost,
}

impl Default for SymbolStyle {
    fn default() -> Self {
        SymbolStyle::Ewb
    }
}

/// How the Select tool behaves on the schematic sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlMode {
    /// Separate tools: Select moves/reroutes, Wire connects pins (classic mode).
    Separate,
    /// Combined: dragging a body moves it while clicking pins starts/ends wires.
    Combined,
}

impl Default for ControlMode {
    fn default() -> Self {
        ControlMode::Separate
    }
}

/// User preferences persisted as JSON in the platform config directory.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub language: Lang,
    pub symbol_style: SymbolStyle,
    pub control_mode: ControlMode,
    pub show_grid: bool,
    pub grid_snap: bool,
    /// Recently opened/saved schematic files, newest first.
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Lang::default(),
            symbol_style: SymbolStyle::default(),
            control_mode: ControlMode::default(),
            show_grid: false,
            grid_snap: true,
            recent_files: Vec::new(),
        }
    }
}

/// Localise a string pair: `tr(lang, "English", "Русский")`.
pub fn tr<'a>(lang: Lang, en: &'a str, ru: &'a str) -> &'a str {
    match lang {
        Lang::En => en,
        Lang::Ru => ru,
    }
}

pub fn config_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("EC_CONFIG") {
        return Some(PathBuf::from(p));
    }
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        if !dir.is_empty() {
            return Some(PathBuf::from(dir).join("electriccraft").join("settings.json"));
        }
    }
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join(".config").join("electriccraft").join("settings.json"))
}

impl AppSettings {
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        std::fs::read(&path)
            .ok()
            .and_then(|raw| serde_json::from_slice::<AppSettings>(&raw).ok())
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub fn load_from(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|raw| serde_json::from_slice::<AppSettings>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = config_path() else {
            return Err("cannot determine config directory".into());
        };
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_localisation() {
        let dir = std::env::temp_dir().join("ec_settings_test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        let s = AppSettings {
            language: Lang::Ru,
            symbol_style: SymbolStyle::Gost,
            control_mode: ControlMode::Combined,
            show_grid: true,
            grid_snap: false,
            recent_files: vec![PathBuf::from("/tmp/a.ewb"), PathBuf::from("/tmp/b.ecsch")],
        };
        s.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(&path);
        assert_eq!(loaded.language, Lang::Ru);
        assert_eq!(loaded.symbol_style, SymbolStyle::Gost);
        assert_eq!(loaded.control_mode, ControlMode::Combined);
        assert!(loaded.show_grid);
        assert!(!loaded.grid_snap);
        assert_eq!(
            loaded.recent_files,
            vec![PathBuf::from("/tmp/a.ewb"), PathBuf::from("/tmp/b.ecsch")]
        );
        assert_eq!(tr(Lang::En, "Settings", "Настройки"), "Settings");
        assert_eq!(tr(Lang::Ru, "Settings", "Настройки"), "Настройки");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
