//! Electronics Workbench 5.x (`.ewb`) container codec, document parser and
//! importer into [`ec_core::Schematic`].

pub mod builder;
pub mod container;
pub mod convert;
pub mod dcl;
pub mod doc;

use ec_core::Schematic;

pub use container::{decode, encode_document, DecodedEwb, Header};
pub use doc::{Block, Document, Node};

#[derive(Debug, thiserror::Error)]
pub enum EwbError {
    #[error("container error: {0}")]
    Container(String),
    #[error("document error: {0}")]
    Document(String),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

/// Everything produced by importing an `.ewb` file.
pub struct ImportedEwb {
    pub decoded: DecodedEwb,
    pub document: Document,
    pub schematic: Schematic,
    /// Document after parse + serialize is byte-identical to the decoded one.
    pub document_roundtrip_exact: bool,
}

/// Import an `.ewb` file from raw bytes.
pub fn import_bytes(raw: &[u8], name: &str) -> Result<ImportedEwb, EwbError> {
    let decoded = decode(raw)?;
    let document = Document::parse(&decoded.document)?;
    let document_roundtrip_exact = document.to_bytes() == decoded.document;
    let schematic = convert::schematic_from_document(
        &document,
        &decoded.header.description,
        name,
    )?;
    Ok(ImportedEwb {
        decoded,
        document,
        schematic,
        document_roundtrip_exact,
    })
}

/// Import an `.ewb` file from disk.
pub fn import_file(path: &std::path::Path) -> Result<ImportedEwb, EwbError> {
    let raw = std::fs::read(path)?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    import_bytes(&raw, &name)
}

/// Encode a schematic back to `.ewb` (EncryptionType 2, literal DCL blocks).
pub fn export_ewb(schematic_doc: &Document, header: &Header) -> Result<Vec<u8>, EwbError> {
    encode_document(&schematic_doc.to_bytes(), header, 2)
}

/// Build a fresh `Project_5_1` document from a schematic and encode it as
/// `.ewb` (EncryptionType 2).
pub fn export_schematic_ewb(schematic: &Schematic, header: &Header) -> Result<Vec<u8>, EwbError> {
    let doc = builder::schematic_to_document(schematic);
    encode_document(&doc.to_bytes(), header, 2)
}
