//! Architectural IR built from decoded Tianzheng custom objects.
//!
//! Policy: values only enter the IR from a schema whose status is
//! [`Status::Confirmed`] for the payload's version. Hypothesis / partial
//! schemas may be decoded for inspection, but never promoted to geometry.

use serde::Serialize;
use palpa_codec::{Decoded, Value};
use palpa_schema::Status;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Wall {
    pub handle: u64,
    pub layer: String,
    pub start: [f64; 2],
    pub end: [f64; 2],
    pub thickness: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Opening {
    pub handle: u64,
    pub layer: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct IrDocument {
    pub version: i32,
    pub walls: Vec<Wall>,
    pub openings: Vec<Opening>,
}

#[derive(Debug, thiserror::Error)]
pub enum IrError {
    #[error("schema for {class} has status={status}; IR requires confirmed evidence")]
    NotConfirmed { class: String, status: &'static str },
    #[error("field `{field}`: {msg}")]
    Field { field: String, msg: String },
}

fn require_confirmed(decoded: &Decoded) -> Result<(), IrError> {
    if decoded.status != Status::Confirmed {
        return Err(IrError::NotConfirmed {
            class: decoded.class.clone(),
            status: decoded.status.as_str(),
        });
    }
    Ok(())
}

fn f64_field(decoded: &Decoded, name: &str) -> Result<f64, IrError> {
    decoded
        .field(name)
        .and_then(Value::as_f64)
        .ok_or_else(|| IrError::Field {
            field: name.to_string(),
            msg: "missing or non-numeric".into(),
        })
}

fn point2_field(decoded: &Decoded, name: &str) -> Result<[f64; 2], IrError> {
    match decoded.field(name) {
        Some(Value::Point2(p)) => Ok(*p),
        _ => Err(IrError::Field {
            field: name.to_string(),
            msg: "missing or not a 2D point".into(),
        }),
    }
}

pub fn wall_from_decoded(
    handle: u64,
    layer: &str,
    decoded: &Decoded,
) -> Result<Wall, IrError> {
    require_confirmed(decoded)?;
    Ok(Wall {
        handle,
        layer: layer.to_string(),
        start: point2_field(decoded, "start")?,
        end: point2_field(decoded, "end")?,
        thickness: f64_field(decoded, "thickness")?,
        height: f64_field(decoded, "height")?,
    })
}

pub fn opening_from_decoded(
    handle: u64,
    layer: &str,
    decoded: &Decoded,
) -> Result<Opening, IrError> {
    require_confirmed(decoded)?;
    Ok(Opening {
        handle,
        layer: layer.to_string(),
        width: f64_field(decoded, "width")?,
        height: f64_field(decoded, "height")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use palpa_codec::{encode_fields, DecodeOptions, DecodedField};
    use palpa_schema::SchemaFile;

    fn wall_schema(status: &str) -> SchemaFile {
        let toml = format!(
            r#"
schema = 1
class = "TCH_WALL"
status = "{status}"
versions = ["AC1018"]
[[fields]]
name = "start"
type = "point2"
reader = "bd"
[[fields]]
name = "end"
type = "point2"
reader = "bd"
[[fields]]
name = "thickness"
type = "f64"
reader = "bd"
[[fields]]
name = "height"
type = "f64"
reader = "bd"
"#
        );
        SchemaFile::parse_str(&toml, "TCH_WALL").unwrap()
    }

    fn encoded_wall(status: &str) -> Decoded {
        let schema = wall_schema(status);
        let fields = vec![
            DecodedField { name: "start".into(), value: Value::Point2([0.0, 0.0]) },
            DecodedField { name: "end".into(), value: Value::Point2([3000.0, 0.0]) },
            DecodedField { name: "thickness".into(), value: Value::Float(200.0) },
            DecodedField { name: "height".into(), value: Value::Float(3000.0) },
        ];
        let opts = DecodeOptions::new(1018);
        let enc = encode_fields(&schema, &fields, &opts).unwrap();
        palpa_codec::decode(&schema, &enc.bytes, &opts).unwrap()
    }

    #[test]
    fn confirmed_schema_builds_wall() {
        let decoded = encoded_wall("confirmed");
        let wall = wall_from_decoded(0x2A, "A-WALL", &decoded).unwrap();
        assert_eq!(wall.start, [0.0, 0.0]);
        assert_eq!(wall.end, [3000.0, 0.0]);
        assert_eq!(wall.thickness, 200.0);
        assert_eq!(wall.height, 3000.0);
    }

    #[test]
    fn hypothesis_schema_is_rejected() {
        let decoded = encoded_wall("hypothesis");
        let err = wall_from_decoded(0x2A, "A-WALL", &decoded).unwrap_err();
        assert!(matches!(err, IrError::NotConfirmed { .. }));
    }
}
