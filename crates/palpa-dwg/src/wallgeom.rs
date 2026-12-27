//! TDbWall v=10 geometry out of the 85-byte obfuscated blob.
//!
//! `TDbWall::dwgInFields` (tch_kernal.arx @0x186480, v=10 branch) reads
//! `readBytes(0x55)` and deobfuscates it in place: groups of 22 bytes are
//! rol4-ed and xored with the header byte, and the last byte of each group is
//! nibble-swapped first. The decoded blob holds the axis end/start points
//! (3 doubles each), the height, and two face scalars.
//!
//! Evidence: `tools/arx/sim_wall.py` exact-fit 134/134 bodies; T3 oracle
//! puts 54/134 start and 55/134 end points on `WALL` LINE endpoints (T3 draws
//! face lines, so an axis point is not always a vertex).

/// A decoded wall axis plus the scalars the blob carries.
#[derive(Debug, Clone, PartialEq)]
pub struct WallGeom {
    pub start: [f64; 3],
    pub end: [f64; 3],
    /// +0x1a0, 3000.0 in every sample-01 wall.
    pub height: f64,
    /// +0x190 / +0x198, 100.0 in every sample-01 wall (face scalar pair).
    pub faces: [f64; 2],
    /// +0x180 flag dword.
    pub flags: u32,
}

impl WallGeom {
    /// Axis length in drawing units (mm).
    pub fn length(&self) -> f64 {
        let dx = self.end[0] - self.start[0];
        let dy = self.end[1] - self.start[1];
        (dx * dx + dy * dy).sqrt()
    }
}

fn rol4(x: u8) -> u8 {
    x.rotate_left(4)
}

/// Deobfuscate the raw blob; `None` when the header byte is not a known
/// `0x?A` marker (the ARX checks `blob[0] & 0x0f == 0xa`).
pub fn deobfuscate(blob: &[u8]) -> Option<Vec<u8>> {
    const N: usize = 0x59;
    let mut b = vec![0u8; N];
    let n = blob.len().min(N);
    b[..n].copy_from_slice(&blob[..n]);
    let mut r8 = 3usize;
    loop {
        for i in r8 - 2..r8 + 0x13 {
            b[i] = rol4(b[i]) ^ b[0];
        }
        let i = r8 + 0x13;
        b[i] = rol4(b[i]) ^ b[0];
        r8 += 0x16;
        if r8 - 2 >= N {
            break;
        }
    }
    if b[0] & 0x0f != 0x0a {
        return None;
    }
    Some(b)
}

fn f64_at(b: &[u8], off: usize) -> f64 {
    f64::from_le_bytes(b[off..off + 8].try_into().unwrap())
}

/// Decode a wall blob (`blob_raw` in the schema) into geometry.
pub fn from_blob(blob: &[u8]) -> Option<WallGeom> {
    let b = deobfuscate(blob)?;
    Some(WallGeom {
        end: [f64_at(&b, 1), f64_at(&b, 9), f64_at(&b, 17)],
        start: [f64_at(&b, 25), f64_at(&b, 33), f64_at(&b, 41)],
        height: f64_at(&b, 0x3d),
        faces: [f64_at(&b, 0x4d), f64_at(&b, 0x45)],
        flags: u32::from_le_bytes(b[0x39..0x3d].try_into().unwrap()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sample-01 wall 0x10211E: start/end 600 mm apart, height 3000.
    const BLOB: &str = "4aea039ccd635932b01245d0a01f10e5b8a4a4a4a4a4a4a4a434239ccd635932b01245d0a015f1e5b8a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a6a4a4a4a4a4a4a4a3dea0a4a4a4a4a4a431a0a4a4a4a4a4a431a0";

    #[test]
    fn header_and_length() {
        let g = from_blob(&hex(BLOB)).expect("header 0x4a");
        assert_eq!(g.height, 3000.0);
        assert!((g.length() - 600.0).abs() < 1e-6, "length {}", g.length());
        assert_eq!(g.start[2], 0.0);
    }

    #[test]
    fn rejects_bad_header() {
        let mut blob = hex(BLOB);
        blob[0] = 0x00;
        assert!(from_blob(&blob).is_none());
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
}
