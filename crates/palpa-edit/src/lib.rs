//! Shared edit core for Palpa.
//!
//! One operation serves both the desktop window and the MCP/CLI: a centred
//! wall-width change writes the verified `TDbWall.faces` scalars into the
//! native `TCH_WALL` blob, moves the two base wall face lines in place, and
//! (for file transactions) journals the request so a duplicate never rewrites
//! the output, a stale base revision is refused, and the reopened file is
//! checked against the confirmed preview.
pub mod scene_input;
pub mod tx;
pub mod wall;

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Space revision digest shared by `palpa space`, `cad_scene` and the edit
/// transaction (unpatched source, empty provenance).
pub fn space_revision(source: &str, patch: &str, provenance: &str) -> String {
    sha256_hex(format!("palpa-space-v1\n{source}\n{patch}\n{provenance}").as_bytes())
}
