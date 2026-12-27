//! Schema model for Tianzheng (TArch) custom DWG objects.
//!
//! A schema is a declarative description of the bit stream an ObjectARX class
//! writes in `dwgOutFields` / reads in `dwgInFields`. Nothing here claims a
//! schema is correct: every schema carries an explicit [`Status`] and the
//! evidence versions it was verified against.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Field order, types and widths verified against an oracle (byte-exact roundtrip).
    Confirmed,
    /// Some fields verified, others still inferred from decompiled code.
    Partial,
    /// Placeholder / guess from public class names. Do NOT treat decoded values as data.
    Hypothesis,
}

impl Default for Status {
    fn default() -> Self {
        Status::Hypothesis
    }
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Confirmed => "confirmed",
            Status::Partial => "partial",
            Status::Hypothesis => "hypothesis",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Bool,
    U8,
    U16,
    I16,
    U32,
    I32,
    I64,
    F64,
    String,
    Handle,
    Bytes,
    Point2,
    Point3,
    /// Compound nested field group; uses `fields` instead of a scalar encoding.
    Group,
}

impl FieldType {
    pub fn is_point(self) -> bool {
        matches!(self, FieldType::Point2 | FieldType::Point3)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reader {
    /// One bit (DWG `B`).
    Bit,
    /// Two bits (DWG `BB`).
    Bb,
    /// Bit short, 2-bit prefix (DWG `BS`).
    Bs,
    /// Bit long, 2-bit prefix (DWG `BL`).
    Bl,
    /// Raw char: 8 bits, unaligned (DWG `RC`).
    Rc,
    /// Raw short: 2 bytes LE, bit-packed (DWG `RS`).
    Rs,
    /// Raw long: 4 bytes LE, bit-packed (DWG `RL`).
    Rl,
    /// Raw double: 8 bytes LE, bit-packed (DWG `RD`).
    Rd,
    /// Bit double, 2-bit prefix (DWG `BD`: 00 = 8 bytes, 01 = 1.0, 10 = 0.0).
    Bd,
    /// Text: BS byte length + code-page bytes (`TV`, pre-2007 path).
    Tv,
    /// Text: BS char count + UTF-16LE (`TU`, 2007+ path). Requires version >= 1021.
    Tu,
    /// Text-stream `TU` string: BS char count + UTF-16LE read from the *text*
    /// bit stream (what T20V8 `readString` does for class strings in v9 bodies).
    Stu,
    /// Text-stream value string (T20V8 v9 `*_v(s)` helpers when `s >= 16`): the
    /// text stream holds a `TU` string of 'A'-pair coded characters that decodes
    /// to an ASCII number (`CB` -> `0`), then parsed per the field type.
    Sv,
    /// DWG handle reference: 1 byte (code<<4 | counter) + counter bytes big-endian.
    Handle,
    /// Raw bytes; requires `length` (field name or integer literal).
    Bytes,
    /// Bit double with default (`DD`: 2-bit code, 00 default / 01 low 4 bytes /
    /// 10 bytes 4,5 then 0..4 / 11 full RD). Requires `default`.
    Dd,
    /// Compound nested field group; requires nested `fields`.
    Group,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DefaultSpec {
    /// Float literal default.
    Number(f64),
    /// Name of an earlier f64 field holding the default.
    Field(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Repeat {
    /// Fixed repetition count.
    Count(usize),
    /// Name of an earlier integer field holding the count.
    Field(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: FieldType,
    pub reader: Reader,
    #[serde(rename = "if", default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<String>,
    /// Default for `reader = "dd"`: a float literal or the name of an earlier f64 field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<DefaultSpec>,
    /// Nested fields of a `type = "group"` field. Names are scoped to the group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub doc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaFile {
    pub schema: u32,
    pub class: String,
    /// Disambiguates layouts of the same class. Absent = the only layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpp_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub versions: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default)]
    pub fields: Vec<Field>,
}

#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    #[error("io error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("parse error in {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("invalid schema {class}: {msg}")]
    Invalid { class: String, msg: String },
}

impl SchemaFile {
    /// Parse a schema from TOML text. `origin` is only used in error messages.
    pub fn parse_str(text: &str, class_hint: &str) -> Result<Self, SchemaError> {
        let schema: SchemaFile = toml::from_str(text).map_err(|source| SchemaError::Parse {
            path: PathBuf::from(format!("{class_hint}.toml")),
            source,
        })?;
        schema.validate()?;
        Ok(schema)
    }

    pub fn load(path: &Path) -> Result<Self, SchemaError> {
        let text = fs::read_to_string(path).map_err(|source| SchemaError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let schema: SchemaFile = toml::from_str(&text).map_err(|source| SchemaError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        schema.validate()?;
        Ok(schema)
    }

    pub fn validate(&self) -> Result<(), SchemaError> {
        let err = |msg: String| SchemaError::Invalid {
            class: self.class.clone(),
            msg,
        };
        if self.schema != SCHEMA_VERSION {
            return Err(err(format!(
                "schema version {} unsupported (expected {})",
                self.schema, SCHEMA_VERSION
            )));
        }
        if self.class.trim().is_empty() {
            return Err(err("class is empty".into()));
        }
        if self.status == Status::Confirmed && self.versions.is_empty() {
            return Err(err(
                "status=confirmed requires at least one evidence version".into(),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for f in &self.fields {
            validate_field(f, &mut seen).map_err(&err)?;
        }
        Ok(())
    }
}

fn validate_field(
    f: &Field,
    seen: &mut std::collections::BTreeSet<String>,
) -> Result<(), String> {
    if !is_ident(&f.name) {
        return Err(format!(
            "field name {:?} is not a lowercase identifier",
            f.name
        ));
    }
    if !seen.insert(f.name.clone()) {
        return Err(format!("duplicate field {:?}", f.name));
    }
    check_pair(f).map_err(|m| format!("field {}: {m}", f.name))?;
    if f.ty == FieldType::Group {
        let mut inner = std::collections::BTreeSet::new();
        for sub in &f.fields {
            validate_field(sub, &mut inner).map_err(|m| format!("field {}.{m}", f.name))?;
        }
    }
    Ok(())
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !s.starts_with(|c: char| c.is_ascii_digit())
}

/// Reader/type pairs that make sense together.
fn check_pair(f: &Field) -> Result<(), String> {
    use FieldType as T;
    use Reader as R;
    let ok = match f.ty {
        T::Bool => matches!(f.reader, R::Bit | R::Bb | R::Bs | R::Bl),
        T::U8 => matches!(f.reader, R::Bb | R::Rc | R::Bs | R::Bl),
        T::U16 => matches!(f.reader, R::Bs | R::Rs),
        T::I16 => matches!(f.reader, R::Bs | R::Rs),
        T::U32 => matches!(f.reader, R::Bl | R::Rl),
        T::I32 => matches!(f.reader, R::Bl | R::Rl | R::Bs),
        T::I64 => matches!(f.reader, R::Bl | R::Rl),
        T::F64 | T::Point2 | T::Point3 => matches!(f.reader, R::Bd | R::Rd),
        T::Group => f.reader == R::Group,
        T::String => matches!(f.reader, R::Tv | R::Tu | R::Stu),
        T::Handle => matches!(f.reader, R::Handle),
        T::Bytes => f.reader == R::Bytes,
    };
    let ok = ok || (f.ty == T::F64 && f.reader == R::Dd);
    // `sv` (text-stream number) can feed any numeric/bool field.
    let ok = ok
        || (f.reader == R::Sv
            && matches!(
                f.ty,
                T::Bool | T::U8 | T::U16 | T::I16 | T::U32 | T::I32 | T::I64 | T::F64
            ));
    if f.reader == R::Dd && f.ty != T::F64 {
        return Err("reader dd requires type=f64".into());
    }
    if !ok {
        return Err(format!(
            "reader {:?} cannot decode type {:?}",
            f.reader, f.ty
        ));
    }
    if f.ty == T::Bytes && f.length.is_none() {
        return Err("type=bytes requires `length`".into());
    }
    if f.reader == R::Dd && f.default.is_none() {
        return Err("reader dd requires `default`".into());
    }
    if let Some(DefaultSpec::Field(name)) = &f.default {
        if !is_ident(name) {
            return Err(format!("default field {name:?} is not a lowercase identifier"));
        }
    }
    if f.ty == T::Group {
        if f.fields.is_empty() {
            return Err("type=group requires nested `fields`".into());
        }
        if f.length.is_some() || f.default.is_some() {
            return Err("type=group does not take `length` or `default`".into());
        }
    } else if !f.fields.is_empty() {
        return Err("nested `fields` are only allowed on type=group".into());
    }
    if let Some(cond) = &f.condition {
        if cond.trim().is_empty() {
            return Err("`if` must not be empty".into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    /// Keyed by lowercased class name; one entry per layout variant.
    schemas: BTreeMap<String, Vec<SchemaFile>>,
}

impl Registry {
    /// Load every `*.toml` in `dir`. Several files may share a class when each
    /// names a distinct `variant`.
    pub fn load_dir(dir: &Path) -> Result<Self, SchemaError> {
        let mut schemas: BTreeMap<String, Vec<SchemaFile>> = BTreeMap::new();
        let entries = fs::read_dir(dir).map_err(|source| SchemaError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| SchemaError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let schema = SchemaFile::load(&path)?;
            let slot = schemas.entry(schema.class.to_lowercase()).or_default();
            if slot.iter().any(|s| s.variant == schema.variant) {
                return Err(SchemaError::Invalid {
                    class: schema.class.clone(),
                    msg: format!(
                        "duplicate schema for class + variant {:?}",
                        schema.variant.as_deref().unwrap_or("<none>")
                    ),
                });
            }
            slot.push(schema);
        }
        for slot in schemas.values_mut() {
            slot.sort_by(|a, b| a.variant.cmp(&b.variant));
        }
        Ok(Self { schemas })
    }

    /// Every layout of `class`, in variant order.
    pub fn candidates(&self, class: &str) -> &[SchemaFile] {
        self.schemas
            .get(&class.to_lowercase())
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// The one layout of `class`, or `None` when the class has several (use
    /// [`Self::candidates`] then).
    pub fn get(&self, class: &str) -> Option<&SchemaFile> {
        match self.candidates(class) {
            [one] => Some(one),
            _ => None,
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &SchemaFile> {
        self.schemas.values().flatten()
    }

    pub fn len(&self) -> usize {
        self.schemas.values().map(|v| v.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.schemas.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_schema() {
        let toml = r#"
schema = 1
class = "TDbWall"
status = "hypothesis"
notes = "unverified"
[[fields]]
name = "flag"
type = "bool"
reader = "bit"
[[fields]]
name = "thickness"
type = "f64"
reader = "bd"
"#;
        let s = SchemaFile::parse_str(toml, "TDbWall").unwrap();
        assert_eq!(s.class, "TDbWall");
        assert_eq!(s.status, Status::Hypothesis);
        assert_eq!(s.fields.len(), 2);
    }

    #[test]
    fn rejects_duplicate_and_bad_pair() {
        let dup = r#"
schema = 1
class = "X"
[[fields]]
name = "a"
type = "bool"
reader = "bit"
[[fields]]
name = "a"
type = "bool"
reader = "bit"
"#;
        assert!(SchemaFile::parse_str(dup, "X").is_err());

        let bad = r#"
schema = 1
class = "X"
[[fields]]
name = "a"
type = "f64"
reader = "bs"
"#;
        assert!(SchemaFile::parse_str(bad, "X").is_err());
    }

    #[test]
    fn confirmed_requires_version() {
        let toml = r#"
schema = 1
class = "X"
status = "confirmed"
[[fields]]
name = "a"
type = "bool"
reader = "bit"
"#;
        assert!(SchemaFile::parse_str(toml, "X").is_err());
    }
}
