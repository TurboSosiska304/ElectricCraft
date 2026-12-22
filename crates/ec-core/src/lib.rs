//! ElectricCraft core: schematic model, EWB part catalog, pin geometry and nets.

pub mod catalog;
pub mod edit;
pub mod model;
pub mod project;

// Wave 4 ported symbols (pin geometry tables live in per-group modules).
pub(crate) mod wave4_a;
pub(crate) mod wave4_b;
pub(crate) mod wave4_c;

pub use catalog::{PartGroup, PartInfo};
pub use edit::SchematicFragment;
pub use model::{
    Component, ElementKind, Endpoint, InstrumentSettings, LogicAnalyzerSettings, Net, Point,
    Schematic, Wire, WordGenSettings,
};
pub use model::orientation_transform;

/// Crate version exposed for the CLI and UI about dialogs.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
