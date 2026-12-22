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

/// Visual theme of the application chrome.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppTheme {
    Dark,
    Win98,
}

impl Default for AppTheme {
    fn default() -> Self {
        AppTheme::Dark
    }
}

impl AppTheme {
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            AppTheme::Dark => match lang {
                Lang::En => "Dark",
                Lang::Ru => "Тёмная",
            },
            AppTheme::Win98 => "Win98",
        }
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
    pub theme: AppTheme,
    pub symbol_style: SymbolStyle,
    pub control_mode: ControlMode,
    pub show_grid: bool,
    pub grid_snap: bool,
    /// Editing/snapping grid step in schematic units.
    pub grid_step: u32,
    /// Zoom with the mouse wheel; pinch zoom still works when disabled.
    pub scroll_zoom: bool,
    /// Fit the schematic to the canvas when a file is opened.
    pub fit_on_open: bool,
    /// Automatically open Word Generator / Logic Analyzer windows found in a file.
    pub auto_open_instruments: bool,
    /// Show the bottom status bar with hints, zoom and cursor coordinates.
    pub show_status_bar: bool,
    /// Keep the left schematic browser panel expanded.
    pub left_panel_open: bool,
    /// Ask for confirmation before deleting components or wires.
    pub confirm_delete: bool,
    /// Recently opened/saved schematic files, newest first.
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Lang::default(),
            theme: AppTheme::default(),
            symbol_style: SymbolStyle::default(),
            control_mode: ControlMode::default(),
            show_grid: false,
            grid_snap: true,
            grid_step: 10,
            scroll_zoom: true,
            fit_on_open: true,
            auto_open_instruments: true,
            show_status_bar: true,
            left_panel_open: true,
            confirm_delete: false,
            recent_files: Vec::new(),
        }
    }
}

/// Grid step choices exposed in the Settings dialog.
pub const GRID_STEP_CHOICES: [u32; 5] = [5, 10, 20, 25, 50];

pub fn normalize_grid_step(step: u32) -> u32 {
    GRID_STEP_CHOICES
        .iter()
        .copied()
        .min_by_key(|choice| choice.abs_diff(step.clamp(1, 100)))
        .unwrap_or(10)
}

/// Localise a string pair: `tr(lang, "English", "Русский")`.
pub fn tr<'a>(lang: Lang, en: &'a str, ru: &'a str) -> &'a str {
    match lang {
        Lang::En => en,
        Lang::Ru => ru,
    }
}

/// Compute the per-user settings path for a platform. Separated from
/// [`config_path`] so Windows/macOS layouts can be unit-tested on any host.
pub fn settings_path_for(
    home: Option<&std::path::Path>,
    xdg_config_home: Option<&std::path::Path>,
    appdata: Option<&std::path::Path>,
    macos: bool,
    windows: bool,
) -> Option<PathBuf> {
    fn non_empty(p: Option<&std::path::Path>) -> Option<&std::path::Path> {
        p.filter(|p| !p.as_os_str().is_empty())
    }
    if windows {
        if let Some(appdata) = non_empty(appdata) {
            return Some(appdata.join("electriccraft").join("settings.json"));
        }
        if let Some(home) = non_empty(home) {
            return Some(
                home.join("AppData")
                    .join("Roaming")
                    .join("electriccraft")
                    .join("settings.json"),
            );
        }
        return None;
    }
    if macos {
        if let Some(home) = non_empty(home) {
            return Some(
                home.join("Library")
                    .join("Application Support")
                    .join("electriccraft")
                    .join("settings.json"),
            );
        }
        return None;
    }
    if let Some(xdg) = non_empty(xdg_config_home) {
        return Some(xdg.join("electriccraft").join("settings.json"));
    }
    non_empty(home).map(|h| {
        h.join(".config")
            .join("electriccraft")
            .join("settings.json")
    })
}

pub fn config_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("EC_CONFIG") {
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    settings_path_for(
        home.as_deref(),
        xdg.as_deref(),
        appdata.as_deref(),
        cfg!(target_os = "macos"),
        cfg!(target_os = "windows"),
    )
}

fn legacy_config_path() -> Option<PathBuf> {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)?;
        return Some(home.join(".config").join("electriccraft").join("settings.json"));
    }
    None
}

impl AppSettings {
    /// Normalize values that could be corrupted or hand-edited in settings.json:
    /// snap the grid step to a supported choice and keep recent files unique,
    /// non-empty and bounded.
    pub fn sanitize(mut self) -> Self {
        self.grid_step = normalize_grid_step(self.grid_step);
        let mut seen = std::collections::HashSet::new();
        self.recent_files = self
            .recent_files
            .into_iter()
            .filter(|p| !p.as_os_str().is_empty() && seen.insert(p.clone()))
            .take(6)
            .collect();
        self
    }

    pub fn load() -> Self {
        let current_path = config_path();
        if let Some(path) = &current_path {
            if let Some(s) = std::fs::read(path)
                .ok()
                .and_then(|raw| serde_json::from_slice::<AppSettings>(&raw).ok())
            {
                return s.sanitize();
            }
        }
        // Migration fallback for older macOS/Windows builds that used ~/.config.
        if let Some(legacy) = legacy_config_path() {
            if let Some(s) = std::fs::read(&legacy)
                .ok()
                .and_then(|raw| serde_json::from_slice::<AppSettings>(&raw).ok())
            {
                let s = s.sanitize();
                // Persist the migrated settings at the new platform path so the
                // legacy file is not needed on every launch.
                if let Some(path) = &current_path {
                    let _ = s.save_to(path);
                }
                return s;
            }
        }
        Self::default()
    }

    #[cfg(test)]
    pub fn load_from(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|raw| serde_json::from_slice::<AppSettings>(&raw).ok())
            .map(AppSettings::sanitize)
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
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Reuse the same cross-platform atomic replace (with Windows overwrite
        // fallback) as project files.
        ec_core::project::write_atomic(path, json.as_bytes())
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
            theme: AppTheme::Win98,
            symbol_style: SymbolStyle::Gost,
            control_mode: ControlMode::Combined,
            show_grid: true,
            grid_snap: false,
            grid_step: 20,
            scroll_zoom: false,
            fit_on_open: false,
            auto_open_instruments: false,
            show_status_bar: false,
            left_panel_open: false,
            confirm_delete: true,
            recent_files: vec![PathBuf::from("/tmp/a.ewb"), PathBuf::from("/tmp/b.ecsch")],
        };
        s.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(&path);
        assert_eq!(loaded.language, Lang::Ru);
        assert_eq!(loaded.theme, AppTheme::Win98);
        assert_eq!(loaded.symbol_style, SymbolStyle::Gost);
        assert_eq!(loaded.control_mode, ControlMode::Combined);
        assert!(loaded.show_grid);
        assert!(!loaded.grid_snap);
        assert_eq!(loaded.grid_step, 20);
        assert!(!loaded.scroll_zoom);
        assert!(!loaded.fit_on_open);
        assert!(!loaded.auto_open_instruments);
        assert!(!loaded.show_status_bar);
        assert!(!loaded.left_panel_open);
        assert!(loaded.confirm_delete);
        assert_eq!(
            loaded.recent_files,
            vec![PathBuf::from("/tmp/a.ewb"), PathBuf::from("/tmp/b.ecsch")]
        );
        assert_eq!(normalize_grid_step(18), 20);
        assert_eq!(normalize_grid_step(1), 5);
        assert_eq!(normalize_grid_step(80), 50);
        assert_eq!(tr(Lang::En, "Settings", "Настройки"), "Settings");
        assert_eq!(tr(Lang::Ru, "Settings", "Настройки"), "Настройки");
        // Atomic overwrite leaves valid JSON and no temp files behind.
        let updated = AppSettings {
            language: Lang::En,
            ..AppSettings::default()
        };
        updated.save_to(&path).unwrap();
        assert_eq!(AppSettings::load_from(&path).language, Lang::En);
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn platform_specific_settings_paths() {
        let home = PathBuf::from("home").join("user");
        let xdg = PathBuf::from("config-root");
        let appdata = PathBuf::from("appdata-root").join("Roaming");
        assert_eq!(
            settings_path_for(Some(&home), Some(&xdg), None, false, false).unwrap(),
            xdg.join("electriccraft").join("settings.json")
        );
        assert_eq!(
            settings_path_for(Some(&home), None, None, false, false).unwrap(),
            home.join(".config").join("electriccraft").join("settings.json")
        );
        assert_eq!(
            settings_path_for(Some(&home), None, None, true, false).unwrap(),
            home.join("Library")
                .join("Application Support")
                .join("electriccraft")
                .join("settings.json")
        );
        assert_eq!(
            settings_path_for(Some(&home), None, Some(&appdata), false, true).unwrap(),
            appdata.join("electriccraft").join("settings.json")
        );
        assert_eq!(
            settings_path_for(Some(&home), None, None, false, true).unwrap(),
            home.join("AppData")
                .join("Roaming")
                .join("electriccraft")
                .join("settings.json")
        );
        assert!(settings_path_for(None, None, None, true, false).is_none());
        assert!(settings_path_for(None, None, None, false, true).is_none());
    }
    #[test]
    fn settings_sanitize_normalizes_hand_edited_values() {
        let s = AppSettings {
            grid_step: 999,
            recent_files: vec![
                PathBuf::from("/tmp/a.ewb"),
                PathBuf::from(""),
                PathBuf::from("/tmp/a.ewb"),
                PathBuf::from("/tmp/b.ecsch"),
                PathBuf::from("/tmp/c.ecsch"),
                PathBuf::from("/tmp/d.ecsch"),
                PathBuf::from("/tmp/e.ecsch"),
                PathBuf::from("/tmp/f.ecsch"),
                PathBuf::from("/tmp/g.ecsch"),
            ],
            ..AppSettings::default()
        }
        .sanitize();
        assert_eq!(s.grid_step, 50);
        assert_eq!(s.recent_files.len(), 6);
        assert_eq!(s.recent_files[0], PathBuf::from("/tmp/a.ewb"));
        assert_eq!(s.recent_files[1], PathBuf::from("/tmp/b.ecsch"));
        assert!(s.recent_files.iter().all(|p| !p.as_os_str().is_empty()));
    }

}
