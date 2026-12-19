//! ElectricCraft native project format (`.ecsch`): versioned JSON with the
//! schematic model.

use crate::model::Schematic;
use serde::{Deserialize, Serialize};
use std::path::Path;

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

/// Parse an `.ecsch` JSON document.
pub fn from_json(text: &str) -> Result<(Schematic, String), String> {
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

pub fn save_project(path: &Path, schematic: &Schematic, description: &str) -> Result<(), String> {
    let json = to_json(schematic, description)?;
    std::fs::write(path, json).map_err(|e| format!("cannot write {}: {e}", path.display()))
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
