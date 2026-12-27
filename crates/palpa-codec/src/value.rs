//! Decoded field values and their JSON projection.

use serde_json::{json, Value as Json};

/// A DWG handle reference as stored by ObjectARX filers: one header byte
/// (`code << 4 | counter`) followed by `counter` big-endian bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandleRef {
    pub code: u8,
    pub counter: u8,
    pub bytes: Vec<u8>,
}

impl HandleRef {
    /// Resolve absolute handle codes (0..=5). Relative codes (6, 8, A, C)
    /// need the containing object's handle; they are kept raw until the
    /// caller supplies a reference.
    pub fn absolute(&self) -> Option<u64> {
        if self.code == 0 {
            return Some(0);
        }
        if self.code > 5 {
            return None;
        }
        let mut v = 0u64;
        for &b in &self.bytes {
            v = (v << 8) | b as u64;
        }
        Some(v)
    }

    pub fn hex(&self) -> String {
        self.bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    /// Text keeps the raw bytes so a decode/encode roundtrip does not lose
    /// code-page (GBK) or UTF-16 details.
    Text { text: String, raw: Vec<u8> },
    Handle(HandleRef),
    Bytes(Vec<u8>),
    Point2([f64; 2]),
    Point3([f64; 3]),
    Array(Vec<Value>),
    /// One decoded `type = "group"` instance: ordered (field name, value) pairs.
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            Value::Bool(b) => Some(*b as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(v) => Some(*v),
            Value::Int(v) => Some(*v as f64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Int(v) => Some(*v != 0),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Text { .. } => "text",
            Value::Handle(_) => "handle",
            Value::Bytes(_) => "bytes",
            Value::Point2(_) => "point2",
            Value::Point3(_) => "point3",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        }
    }

    pub fn to_json(&self) -> Json {
        match self {
            Value::Bool(b) => json!(b),
            Value::Int(v) => json!(v),
            Value::Float(v) => {
                if v.is_finite() {
                    json!(v)
                } else {
                    json!(v.to_string())
                }
            }
            Value::Text { text, raw } => json!({
                "text": text,
                "raw_hex": hex(raw),
            }),
            Value::Handle(h) => json!({
                "code": h.code,
                "counter": h.counter,
                "hex": h.hex(),
                "absolute": h.absolute(),
            }),
            Value::Bytes(b) => json!(format!("0x{}", hex(b))),
            Value::Point2([x, y]) => json!([x, y]),
            Value::Point3([x, y, z]) => json!([x, y, z]),
            Value::Array(items) => Json::Array(items.iter().map(Value::to_json).collect()),
            Value::Object(items) => {
                let mut map = serde_json::Map::new();
                for (k, v) in items {
                    map.insert(k.clone(), v.to_json());
                }
                Json::Object(map)
            }
        }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_absolute_resolution() {
        let h = HandleRef {
            code: 5,
            counter: 2,
            bytes: vec![0x1A, 0xB2],
        };
        assert_eq!(h.absolute(), Some(0x1AB2));
        let rel = HandleRef {
            code: 0xA,
            counter: 1,
            bytes: vec![0x10],
        };
        assert_eq!(rel.absolute(), None);
    }
}
