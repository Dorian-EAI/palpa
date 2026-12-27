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

/// Inverse of the byte loop in [`deobfuscate`]: re-obfuscate a deobfuscated
/// 0x55-byte buffer back into its on-wire `blob_raw` bytes.
///
/// Decode maps every raw byte at indices `1..85` as `b[i] = rol4(raw[i]) ^ key`
/// (the four 22-byte groups cover `1..=22`, `23..=44`, `45..=66`, `67..=84` for a
/// 0x55-byte blob; index 0 is the `0x?A` key itself and never changes).
/// Therefore `raw[i] = ror4(b[i] ^ key)`.
pub fn obfuscate(decoded: &[u8]) -> Option<Vec<u8>> {
    if decoded.len() < 85 {
        return None;
    }
    let key = decoded[0];
    if key & 0x0f != 0x0a {
        return None;
    }
    let mut raw = vec![0u8; 85];
    raw[0] = key;
    for i in 1..85 {
        raw[i] = (decoded[i] ^ key).rotate_right(4);
    }
    Some(raw)
}

/// Deobfuscate one 0x55 wall blob, let `f` mutate the decoded buffer, then
/// re-obfuscate back to exactly 85 raw bytes. Fails closed when the input is
/// not a valid wall blob.
pub fn patch_blob(
    blob: &[u8],
    f: impl FnOnce(&mut Vec<u8>),
) -> Result<Vec<u8>, String> {
    let mut decoded = deobfuscate(blob).ok_or("blob_raw 不是合法的 0x55 墙 blob（解混淆失败）")?;
    if blob.len() != 85 {
        return Err(format!("墙 blob 长度应为 85 字节，实得 {}", blob.len()));
    }
    decoded.resize(85, 0);
    f(&mut decoded);
    obfuscate(&decoded).ok_or_else(|| "重新混淆墙 blob 失败".to_string())
}

/// Write wall face scalars (`faces` → `0x4d`/`0x45`) and wall height
/// (`0x3d`) into a 0x55 `blob_raw`, returning new raw 85 bytes.
/// Also returns the updated decoded scalar tuple for convenience.
pub fn set_wall_faces_height(
    blob: &[u8],
    faces: [f64; 2],
    height: f64,
) -> Result<Vec<u8>, String> {
    patch_blob(blob, |d| {
        d[0x3d..0x45].copy_from_slice(&height.to_le_bytes());
        d[0x45..0x4d].copy_from_slice(&faces[1].to_le_bytes());
        d[0x4d..0x55].copy_from_slice(&faces[0].to_le_bytes());
    })
}

/// Set wall axis start/end (`blob` 25/33 and 1/9 x/y), height (`0x3d`) and
/// direction angle (`0x31`, radians — confirmed by `{0.0, π/2}` vs vertical walls).
pub fn set_wall_axis_height(
    blob: &[u8],
    start: (f64, f64),
    end: (f64, f64),
    height: f64,
) -> Result<Vec<u8>, String> {
    let angle = (end.1 - start.1).atan2(end.0 - start.0);
    patch_blob(blob, |d| {
        d[1..9].copy_from_slice(&end.0.to_le_bytes());
        d[9..17].copy_from_slice(&end.1.to_le_bytes());
        d[25..33].copy_from_slice(&start.0.to_le_bytes());
        d[33..41].copy_from_slice(&start.1.to_le_bytes());
        d[0x31..0x39].copy_from_slice(&angle.to_le_bytes());
        d[0x3d..0x45].copy_from_slice(&height.to_le_bytes());
    })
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
    fn set_wall_axis_height_roundtrip_preserves_faces_and_coords() {
        let raw = hex(BLOB);
        let g = from_blob(&raw).unwrap();
        let ns = (g.start[0] + 500.0, g.start[1] - 300.0);
        let ne = (g.end[0] + 500.0, g.end[1] - 300.0);
        let nb = set_wall_axis_height(&raw, ns, ne, 3450.0).unwrap();
        assert_eq!(nb.len(), 85);
        let g2 = from_blob(&nb).unwrap();
        assert_eq!(g2.faces, [100.0, 100.0], "face scalars untouched");
        assert_eq!(g2.start[2], 0.0, "z untouched");
        assert!((g2.start[0] - ns.0).abs() < 1e-6 && (g2.start[1] - ns.1).abs() < 1e-6);
        assert!((g2.end[0] - ne.0).abs() < 1e-6 && (g2.end[1] - ne.1).abs() < 1e-6);
        assert!((g2.height - 3450.0).abs() < 1e-9);
        let ang = (ne.1 - ns.1).atan2(ne.0 - ns.0);
        let dec = deobfuscate(&nb).unwrap();
        let got_ang = f64::from_le_bytes(dec[0x31..0x39].try_into().unwrap());
        assert!((got_ang - ang).abs() < 1e-12, "angle rad written at 0x31");
        assert_eq!(obfuscate(&dec).unwrap(), nb, "re-obfuscate exact");
    }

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

    #[test]
    fn obfuscate_is_exact_inverse_of_deobfuscate() {
        let raw = hex(BLOB);
        let dec = deobfuscate(&raw).unwrap();
        assert_eq!(obfuscate(&dec).unwrap(), raw, "encode(decode(x)) == x");
        assert_eq!(patch_blob(&raw, |_| {}).unwrap(), raw, "no-op patch preserves bytes");
    }

    #[test]
    fn patch_faces_height_updates_decoded_geometry() {
        let raw = hex(BLOB);
        let patched = set_wall_faces_height(&raw, [150.0, 120.0], 3600.0).unwrap();
        assert_eq!(patched.len(), 85);
        let g = from_blob(&patched).unwrap();
        assert_eq!(g.height, 3600.0);
        assert_eq!(g.faces, [150.0, 120.0]);
        assert!((g.length() - 600.0).abs() < 1e-6, "axis unchanged");
    }
}
