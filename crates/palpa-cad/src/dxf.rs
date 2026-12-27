//! DXF export/import via `cadcraft-io`.
//!
//! The substrate holds the drawing; this is the only place the file format is
//! written. Kept behind the `dxf` feature so the substrate itself stays a lean
//! data kernel — `cadcraft-io` pulls in the DXF/DWG codecs and plotters.
//!
//! `cadcraft-io` writes the entity kinds it models and skips
//! `EntityKind::Unknown` records; [`write`] therefore reports the counts it
//! wrote so a caller can compare them with the bridge report instead of
//! assuming a lossless export.

use cadcraft_doc::Drawing;
use std::path::Path;

/// Encode a drawing as ASCII DXF in the drawing's own version.
pub fn encode(drawing: &Drawing) -> Result<Vec<u8>, String> {
    cadcraft_io::write(drawing, "drawing.dxf").map_err(|e| e.to_string())
}

/// Write a drawing to `path` as DXF; returns the bytes written.
pub fn write(drawing: &Drawing, path: &Path) -> Result<Vec<u8>, String> {
    let bytes = encode(drawing)?;
    std::fs::write(path, &bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(bytes)
}

/// Read a drawing back from DXF bytes (roundtrip verification).
pub fn read(bytes: &[u8], name: &str) -> Result<Drawing, String> {
    cadcraft_io::read(bytes, name).map_err(|e| e.to_string())
}
