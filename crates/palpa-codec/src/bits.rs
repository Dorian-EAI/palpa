//! DWG-compatible bit stream (MSB-first within each byte, like acadrust's reader).

/// Bit reader over a byte slice. Bits are consumed MSB-first: bit 7 of byte 0
/// first, matching the DWG bitstream convention used by ObjectARX filers.
pub struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }

    pub fn bit_pos(&self) -> usize {
        self.bit_pos
    }

    pub fn total_bits(&self) -> usize {
        self.data.len() * 8
    }

    pub fn remaining_bits(&self) -> usize {
        self.total_bits().saturating_sub(self.bit_pos)
    }

    pub fn read_bit(&mut self) -> Option<bool> {
        if self.bit_pos >= self.total_bits() {
            return None;
        }
        let byte = self.data[self.bit_pos / 8];
        let shift = 7 - (self.bit_pos % 8);
        self.bit_pos += 1;
        Some((byte >> shift) & 1 == 1)
    }

    /// Read `n` bits (n <= 64) MSB-first into the low bits of a u64.
    pub fn read_bits(&mut self, n: u32) -> Option<u64> {
        if n > 64 || self.bit_pos + n as usize > self.total_bits() {
            return None;
        }
        let mut v = 0u64;
        for _ in 0..n {
            v = (v << 1) | self.read_bit()? as u64;
        }
        Some(v)
    }

    pub fn read_u8(&mut self) -> Option<u8> {
        self.read_bits(8).map(|v| v as u8)
    }

    pub fn read_bytes(&mut self, n: usize) -> Option<Vec<u8>> {
        if self.bit_pos + n * 8 > self.total_bits() {
            return None;
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.read_u8()?);
        }
        Some(out)
    }

    pub fn read_le_u16(&mut self) -> Option<u16> {
        let b = self.read_bytes(2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn read_le_u32(&mut self) -> Option<u32> {
        let b = self.read_bytes(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_le_f64(&mut self) -> Option<f64> {
        let b = self.read_bytes(8)?;
        Some(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

/// Bit writer, symmetric to [`BitReader`]. The final partial byte is padded
/// with zero bits.
#[derive(Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bit_len: usize,
}

impl BitWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bit_len(&self) -> usize {
        self.bit_len
    }

    pub fn write_bit(&mut self, bit: bool) {
        let idx = self.bit_len / 8;
        let shift = 7 - (self.bit_len % 8);
        if idx == self.bytes.len() {
            self.bytes.push(0);
        }
        if bit {
            self.bytes[idx] |= 1 << shift;
        }
        self.bit_len += 1;
    }

    /// Write the lowest `n` bits of `value`, MSB-first.
    pub fn write_bits(&mut self, value: u64, n: u32) {
        debug_assert!(n <= 64);
        for i in (0..n).rev() {
            self.write_bit((value >> i) & 1 == 1);
        }
    }

    pub fn write_u8(&mut self, v: u8) {
        self.write_bits(v as u64, 8);
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u8(b);
        }
    }

    pub fn write_le_u16(&mut self, v: u16) {
        self.write_bytes(&v.to_le_bytes());
    }

    pub fn write_le_u32(&mut self, v: u32) {
        self.write_bytes(&v.to_le_bytes());
    }

    pub fn write_le_f64(&mut self, v: f64) {
        self.write_bytes(&v.to_le_bytes());
    }

    /// Finish and pad the final partial byte with zero bits.
    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msb_first_roundtrip() {
        let mut w = BitWriter::new();
        w.write_bits(0b101, 3);
        w.write_u8(0xA5);
        w.write_bit(true);
        w.write_bits(0x3FF, 10);
        let buf = w.finish();
        let mut r = BitReader::new(&buf);
        assert_eq!(r.read_bits(3), Some(0b101));
        assert_eq!(r.read_u8(), Some(0xA5));
        assert_eq!(r.read_bit(), Some(true));
        assert_eq!(r.read_bits(10), Some(0x3FF));
        assert_eq!(r.bit_pos(), 3 + 8 + 1 + 10);
    }

    #[test]
    fn eof_returns_none() {
        let mut r = BitReader::new(&[0xFF]);
        assert_eq!(r.read_bits(8), Some(0xFF));
        assert_eq!(r.read_bit(), None);
        assert_eq!(r.read_bits(16), None);
    }
}
