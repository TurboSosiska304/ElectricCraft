//! ElectricCraft native project format (`.ecsch`): versioned JSON with the
//! schematic model.

use crate::model::Schematic;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub const FORMAT_NAME: &str = "electriccraft-schematic";
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub description: String,
    pub schematic: Schematic,
}

/// Serialize a schematic to pretty-printed JSON.
pub fn to_json(schematic: &Schematic, description: &str) -> Result<String, String> {
    let mut sch = schematic.clone();
    // Derived pins are recovered from wire routes on load.
    sch.derived_pins.clear();
    let file = ProjectFile {
        format: FORMAT_NAME.to_string(),
        version: FORMAT_VERSION,
        description: description.to_string(),
        schematic: sch,
    };
    serde_json::to_string_pretty(&file).map_err(|e| e.to_string())
}

/// Parse an `.ecsch` JSON document. A leading UTF-8 BOM (common from Windows
/// editors) is ignored.
pub fn from_json(text: &str) -> Result<(Schematic, String), String> {
    let text = text.trim_start_matches('\u{feff}');
    let file: ProjectFile = serde_json::from_str(text).map_err(|e| format!("invalid .ecsch file: {e}"))?;
    if file.format != FORMAT_NAME {
        return Err(format!(
            "unsupported project format {:?} (expected {FORMAT_NAME:?})",
            file.format
        ));
    }
    if file.version > FORMAT_VERSION {
        return Err(format!(
            "project version {} is newer than supported {}",
            file.version, FORMAT_VERSION
        ));
    }
    let mut sch = file.schematic;
    sch.derive_pins();
    for (i, c) in sch.components.iter_mut().enumerate() {
        c.id = i;
    }
    Ok((sch, file.description))
}

/// Write bytes atomically via a temporary file in the same directory, fsync and
/// replace the target. Prevents truncated project files on crash/full disk and
/// works consistently on Linux, macOS and Windows (where rename-over-existing
/// is not permitted by std::fs::rename).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.is_dir() {
            return Err(format!("directory not found: {}", parent.display()));
        }
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| format!("invalid file path: {}", path.display()))?;
    let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{file_name}.tmp-{}-{seq}", std::process::id()));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        replace_file_atomic(&tmp, path)
    })();
    if let Err(e) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    Ok(())
}

fn replace_file_atomic(tmp: &Path, target: &Path) -> std::io::Result<()> {
    match std::fs::rename(tmp, target) {
        Ok(()) => Ok(()),
        Err(first_err) => {
            // Windows cannot rename over an existing file. Move the old file to
            // a sibling backup first, then install the new one; restore the
            // backup if replacing fails.
            if !target.exists() {
                return Err(first_err);
            }
            let name = target
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());
            let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let backup = target.with_file_name(format!(
                ".{name}.bak-{}-{seq}",
                std::process::id()
            ));
            std::fs::rename(target, &backup)?;
            match std::fs::rename(tmp, target) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&backup);
                    Ok(())
                }
                Err(second_err) => {
                    let _ = std::fs::rename(&backup, target);
                    Err(second_err)
                }
            }
        }
    }
}

pub fn save_project(path: &Path, schematic: &Schematic, description: &str) -> Result<(), String> {
    let json = to_json(schematic, description)?;
    write_atomic(path, json.as_bytes())
}

pub fn load_project(path: &Path) -> Result<(Schematic, String), String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let (mut sch, description) = from_json(&text)?;
    sch.name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok((sch, description))
}
