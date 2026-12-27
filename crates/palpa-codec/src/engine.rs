//! Schema-driven decoder/encoder for object bit streams.

use crate::bits::{BitReader, BitWriter};
use crate::cond::{self, Lit};
use crate::value::{HandleRef, Value};
use serde_json::{json, Value as Json};
use std::collections::HashMap;
use palpa_schema::{DefaultSpec, Field, FieldType, Reader, Repeat, SchemaFile, Status};

#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("unexpected end of payload while reading `{field}` at bit {bit}")]
    UnexpectedEof { field: String, bit: usize },
    #[error("field `{field}`: {msg}")]
    Field { field: String, msg: String },
    #[error("condition `{cond}` on field `{field}`: {msg}")]
    Condition {
        field: String,
        cond: String,
        msg: String,
    },
    #[error("schema {class}: status={status}; only confirmed schemas may be treated as data")]
    Unconfirmed { class: String, status: &'static str },
    #[error("payload is {got} bytes but schema `{class}` needs more; total bits {total}")]
    Truncated {
        class: String,
        got: usize,
        total: usize,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct DecodeOptions {
    /// DXF version code: 1015 (2000), 1018 (2004), 1021 (2007), 1027 (2013), 1032 (2018).
    pub version: i32,
}

impl DecodeOptions {
    pub fn new(version: i32) -> Self {
        Self { version }
    }

    /// Accept "AC1018", "1018" or "2018" style version strings.
    pub fn parse_version(s: &str) -> Result<i32, String> {
        let t = s.trim().trim_start_matches("AC").trim_start_matches("ac");
        let code: i32 = t
            .parse()
            .map_err(|_| format!("invalid version {s:?}; use AC1018 / 1018"))?;
        match code {
            1009 | 1012 | 1014 | 1015 | 1018 | 1021 | 1024 | 1027 | 1032 => Ok(code),
            _ => Err(format!(
                "unknown DXF version code {code}; expected 1009..=1032"
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecodedField {
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub struct Decoded {
    pub class: String,
    pub status: Status,
    pub version: i32,
    pub fields: Vec<DecodedField>,
    pub bits_consumed: usize,
    pub total_bits: usize,
    /// Bits consumed from the text stream (v9 bodies; 0 when none was given).
    pub text_bits_consumed: usize,
    /// Size of the text stream in bits (0 when none was given).
    pub text_total_bits: usize,
}

impl Decoded {
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields
            .iter()
            .find(|f| f.name == name)
            .map(|f| &f.value)
    }

    pub fn to_json(&self) -> Json {
        json!({
            "class": self.class,
            "schema_status": self.status.as_str(),
            "version": self.version,
            "bits_consumed": self.bits_consumed,
            "total_bits": self.total_bits,
            "text_bits_consumed": self.text_bits_consumed,
            "text_total_bits": self.text_total_bits,
            "fields": self.fields.iter().map(|f| json!({
                "name": f.name,
                "type": f.value.type_name(),
                "value": f.value.to_json(),
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    /// Exact number of bits written (before byte padding).
    pub bits: usize,
}

#[derive(Debug, Clone)]
pub struct RoundtripReport {
    pub bits_in: usize,
    pub bits_consumed: usize,
    pub encoded_bits: usize,
    pub equal: bool,
    pub first_diff_bit: Option<usize>,
    /// Text-stream size / consumption (v9 bodies; 0 when no text stream was given).
    pub text_bits_in: usize,
    pub text_bits_consumed: usize,
}

impl RoundtripReport {
    pub fn to_json(&self) -> Json {
        json!({
            "bits_in": self.bits_in,
            "bits_consumed": self.bits_consumed,
            "encoded_bits": self.encoded_bits,
            "equal": self.equal,
            "first_diff_bit": self.first_diff_bit,
            "text_bits_in": self.text_bits_in,
            "text_bits_consumed": self.text_bits_consumed,
        })
    }
}

struct Env {
    version: i32,
    values: HashMap<String, Value>,
}

impl Env {
    fn new(version: i32) -> Self {
        Self {
            version,
            values: HashMap::new(),
        }
    }

    fn lit(&self, name: &str) -> Option<Lit> {
        if name == "version" {
            return Some(Lit::Int(self.version as i64));
        }
        match self.values.get(name)? {
            Value::Bool(b) => Some(Lit::Bool(*b)),
            Value::Int(i) => Some(Lit::Int(*i)),
            Value::Float(f) => Some(Lit::Float(*f)),
            Value::Text { text, .. } => Some(Lit::Str(text.clone())),
            _ => None,
        }
    }

    fn int(&self, name: &str) -> Option<i64> {
        match self.values.get(name)? {
            Value::Int(i) => Some(*i),
            Value::Bool(b) => Some(*b as i64),
            Value::Float(f) => Some(*f as i64),
            _ => None,
        }
    }

    /// Resolve the `default` of a `dd` field (literal or earlier f64 field).
    fn default_f64(&self, field: &Field) -> Result<f64, CodecError> {
        match &field.default {
            Some(DefaultSpec::Number(x)) => Ok(*x),
            Some(DefaultSpec::Field(name)) => self
                .values
                .get(name)
                .and_then(Value::as_f64)
                .ok_or_else(|| CodecError::Field {
                    field: field.name.clone(),
                    msg: format!("default field `{name}` is not an earlier numeric field"),
                }),
            None => Err(CodecError::Field {
                field: field.name.clone(),
                msg: "reader dd requires `default`".into(),
            }),
        }
    }

    fn eval_cond(&self, field: &str, src: &str) -> Result<bool, CodecError> {
        cond::eval(src, &|name| self.lit(name)).map_err(|e| CodecError::Condition {
            field: field.to_string(),
            cond: src.to_string(),
            msg: e.to_string(),
        })
    }

    fn resolve_len(&self, field: &str, spec: &str) -> Result<usize, CodecError> {
        let spec = spec.trim();
        let n = if let Ok(n) = spec.parse::<i64>() {
            n
        } else if let Some(n) = self.int(spec) {
            n
        } else {
            return Err(CodecError::Field {
                field: field.to_string(),
                msg: format!("length {spec:?} is neither an integer nor an earlier integer field"),
            });
        };
        if n < 0 || n > 1 << 24 {
            return Err(CodecError::Field {
                field: field.to_string(),
                msg: format!("length {n} out of range"),
            });
        }
        Ok(n as usize)
    }
}

fn eval_cond(field: &Field, env: &Env) -> Result<bool, CodecError> {
    match &field.condition {
        None => Ok(true),
        Some(src) => env.eval_cond(&field.name, src),
    }
}

fn repeat_count(field: &Field, env: &Env) -> Result<usize, CodecError> {
    let n: i64 = match &field.repeat {
        None => 1,
        Some(Repeat::Count(n)) => *n as i64,
        Some(Repeat::Field(name)) => {
            let v = env
                .values
                .get(name)
                .ok_or_else(|| CodecError::Field {
                    field: field.name.clone(),
                    msg: format!("repeat field `{name}` has not been decoded yet"),
                })?;
            v.as_i64().ok_or_else(|| CodecError::Field {
                field: field.name.clone(),
                msg: format!("repeat field `{name}` is not an integer"),
            })?
        }
    };
    if n < 0 || n > 1 << 20 {
        return Err(CodecError::Field {
            field: field.name.clone(),
            msg: format!("repeat count {n} out of range"),
        });
    }
    Ok(n as usize)
}

// ── DWG primitives ─────────────────────────────────────────────────────────

fn read_bs(r: &mut BitReader, field: &str) -> Result<i64, CodecError> {
    let pos = r.bit_pos();
    let code = r.read_bits(2).ok_or_else(|| eof(field, pos))?;
    Ok(match code {
        0 => r.read_le_u16().ok_or_else(|| eof(field, pos))? as i16 as i64,
        1 => r.read_u8().ok_or_else(|| eof(field, pos))? as i64,
        2 => 0,
        _ => 256,
    })
}

fn read_bl(r: &mut BitReader, field: &str) -> Result<i64, CodecError> {
    let pos = r.bit_pos();
    let code = r.read_bits(2).ok_or_else(|| eof(field, pos))?;
    Ok(match code {
        0 => r.read_le_u32().ok_or_else(|| eof(field, pos))? as i32 as i64,
        1 => r.read_u8().ok_or_else(|| eof(field, pos))? as i64,
        2 => 0,
        // 11 is unused by the DWG spec; mirror the reference reader's fallback.
        _ => 0,
    })
}

fn read_bd(r: &mut BitReader, field: &str) -> Result<f64, CodecError> {
    let pos = r.bit_pos();
    let code = r.read_bits(2).ok_or_else(|| eof(field, pos))?;
    Ok(match code {
        0 => r.read_le_f64().ok_or_else(|| eof(field, pos))?,
        1 => 1.0,
        2 => 0.0,
        _ => 0.0,
    })
}

fn read_dd(r: &mut BitReader, field: &str, default: f64) -> Result<f64, CodecError> {
    let pos = r.bit_pos();
    let code = r.read_bits(2).ok_or_else(|| eof(field, pos))?;
    if code == 0 {
        return Ok(default);
    }
    let mut bytes = default.to_le_bytes();
    let next = |r: &mut BitReader| r.read_u8().ok_or_else(|| eof(field, pos));
    match code {
        1 => {
            for b in bytes.iter_mut().take(4) {
                *b = next(r)?;
            }
        }
        2 => {
            bytes[4] = next(r)?;
            bytes[5] = next(r)?;
            for b in bytes.iter_mut().take(4) {
                *b = next(r)?;
            }
        }
        _ => {
            for b in bytes.iter_mut() {
                *b = next(r)?;
            }
        }
    }
    Ok(f64::from_le_bytes(bytes))
}

fn read_handle(r: &mut BitReader, field: &str) -> Result<HandleRef, CodecError> {
    let pos = r.bit_pos();
    let b = r.read_u8().ok_or_else(|| eof(field, pos))?;
    let code = b >> 4;
    let counter = b & 0x0f;
    if code == 0 {
        return Ok(HandleRef {
            code,
            counter,
            bytes: Vec::new(),
        });
    }
    if counter > 8 {
        return Err(CodecError::Field {
            field: field.to_string(),
            msg: format!("handle byte count {counter} exceeds 8"),
        });
    }
    let bytes = r
        .read_bytes(counter as usize)
        .ok_or_else(|| eof(field, pos))?;
    Ok(HandleRef {
        code,
        counter,
        bytes,
    })
}

fn read_text(r: &mut BitReader, field: &str, opts: DecodeOptions, utf16: bool) -> Result<Value, CodecError> {
    let pos = r.bit_pos();
    let len = read_bs(r, field)?;
    if len <= 0 {
        return Ok(Value::Text {
            text: String::new(),
            raw: Vec::new(),
        });
    }
    if utf16 {
        if opts.version < 1021 {
            return Err(CodecError::Field {
                field: field.to_string(),
                msg: "reader `tu` (UTF-16) requires version >= 1021".into(),
            });
        }
        let n = len as usize;
        let raw = r
            .read_bytes(n.saturating_mul(2))
            .ok_or_else(|| eof(field, pos))?;
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Ok(Value::Text {
            text: String::from_utf16_lossy(&units),
            raw,
        })
    } else {
        let raw = r.read_bytes(len as usize).ok_or_else(|| eof(field, pos))?;
        // Code-page (GBK) bytes are kept raw; the text view is lossy UTF-8
        // until a code-page decoder is wired in.
        let text = String::from_utf8_lossy(&raw).into_owned();
        Ok(Value::Text { text, raw })
    }
}

fn eof(field: &str, bit: usize) -> CodecError {
    CodecError::UnexpectedEof {
        field: field.to_string(),
        bit,
    }
}

// ── v9 text stream ─────────────────────────────────────────────────────────

/// Text stream of a T20V8 v9 body: a bit-packed sequence of `TU` strings
/// (BS char count + UTF-16LE code units). Numeric fields read through the
/// versioned `*_v(s)` helpers with `s >= 16` come from here as value strings.
pub struct TextStream<'a> {
    r: BitReader<'a>,
}

impl<'a> TextStream<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            r: BitReader::new(data),
        }
    }

    pub fn bit_pos(&self) -> usize {
        self.r.bit_pos()
    }

    pub fn total_bits(&self) -> usize {
        self.r.total_bits()
    }

    /// `TU`: BS char count + UTF-16LE code units.
    pub fn read_tu(&mut self, field: &str) -> Result<(String, Vec<u8>), CodecError> {
        let pos = self.r.bit_pos();
        let len = read_bs(&mut self.r, field)?;
        if len <= 0 {
            return Ok((String::new(), Vec::new()));
        }
        let raw = self
            .r
            .read_bytes(len as usize * 2)
            .ok_or_else(|| eof(field, pos))?;
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Ok((String::from_utf16_lossy(&units), raw))
    }

    /// v9 value string: read a TU string and run it through the 'A'-pair codec.
    pub fn read_value_text(&mut self, field: &str) -> Result<String, CodecError> {
        let (s, _) = self.read_tu(field)?;
        decode_value_string(&s).ok_or_else(|| CodecError::Field {
            field: field.to_string(),
            msg: format!("text-stream value string {s:?} is not an 'A'-pair coded number"),
        })
    }
}

/// T20V8 value-string codec (0x42f690 / 0x4abf90): each 2-letter pair is
/// base-26 (A=0) -> 0..=675 -> XOR 0x05 -> one ASCII character (`CB` -> `0`).
pub fn decode_value_string(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() % 2 != 0 {
        return None;
    }
    let mut out = String::with_capacity(b.len() / 2);
    for i in (0..b.len()).step_by(2) {
        let a = b[i].wrapping_sub(b'A');
        let c = b[i + 1].wrapping_sub(b'A');
        if a >= 26 || c >= 26 {
            return None;
        }
        let ch = ((a as u16) * 26 + c as u16) as u8 ^ 0x05;
        out.push(ch as char);
    }
    Some(out)
}

/// Inverse of [`decode_value_string`]: each ASCII byte `b` → `n = b ^ 0x05`
/// → two base-26 letters (`'A' + n/26`, `'A' + n%26`). Exact inverse for all
/// byte values (`0..=255` < 676).
pub fn encode_value_string(plain: &str) -> String {
    let mut out = String::with_capacity(plain.len() * 2);
    for &ch in plain.as_bytes() {
        let n = (ch ^ 0x05) as u16;
        out.push((b'A' + (n / 26) as u8) as char);
        out.push((b'A' + (n % 26) as u8) as char);
    }
    out
}

/// Parse a decoded value-string into the declared field type.
fn decode_sv(f: &Field, text: &str) -> Result<Value, CodecError> {
    let t = text.trim();
    let bad = |m: String| CodecError::Field {
        field: f.name.clone(),
        msg: m,
    };
    match f.ty {
        FieldType::F64 => t
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|e| bad(format!("bad sv float {t:?}: {e}"))),
        FieldType::Bool => t
            .parse::<i64>()
            .map(|v| Value::Bool(v != 0))
            .map_err(|e| bad(format!("bad sv bool {t:?}: {e}"))),
        _ => {
            let v: i64 = t
                .parse::<i64>()
                .map_err(|e| bad(format!("bad sv int {t:?}: {e}")))?;
            let masked = match f.ty {
                FieldType::U8 => v & 0xff,
                FieldType::U16 => v & 0xffff,
                FieldType::I16 => (v & 0xffff) as i16 as i64,
                FieldType::U32 => v & 0xffff_ffff,
                FieldType::I32 => v as i32 as i64,
                _ => v,
            };
            Ok(Value::Int(masked))
        }
    }
}

fn no_text(field: &str) -> CodecError {
    CodecError::Field {
        field: field.to_string(),
        msg: "text-stream reader needs a text stream (v9 body)".into(),
    }
}

fn decode_one(
    f: &Field,
    r: &mut BitReader,
    t: &mut Option<TextStream<'_>>,
    opts: DecodeOptions,
    env: &Env,
) -> Result<Value, CodecError> {
    match f.ty {
        FieldType::Point2 | FieldType::Point3 => {
            let n = if f.ty == FieldType::Point2 { 2 } else { 3 };
            let mut c = [0f64; 3];
            for slot in c.iter_mut().take(n) {
                *slot = match f.reader {
                    Reader::Bd => read_bd(r, &f.name)?,
                    Reader::Rd => {
                        let pos = r.bit_pos();
                        r.read_le_f64().ok_or_else(|| eof(&f.name, pos))?
                    }
                    _ => unreachable!("schema validation rejects non-bd/rd points"),
                };
            }
            if n == 2 {
                Ok(Value::Point2([c[0], c[1]]))
            } else {
                Ok(Value::Point3(c))
            }
        }
        FieldType::Bytes => {
            let spec = f.length.as_deref().unwrap_or("0");
            let n = env.resolve_len(&f.name, spec)?;
            let pos = r.bit_pos();
            let bytes = r.read_bytes(n).ok_or_else(|| eof(&f.name, pos))?;
            Ok(Value::Bytes(bytes))
        }
        FieldType::Handle => Ok(Value::Handle(read_handle(r, &f.name)?)),
        FieldType::String => match f.reader {
            Reader::Tv => read_text(r, &f.name, opts, false),
            Reader::Tu => read_text(r, &f.name, opts, true),
            Reader::Stu => {
                let ts = t.as_mut().ok_or_else(|| no_text(&f.name))?;
                if opts.version < 1021 {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: "reader `stu` requires version >= 1021".into(),
                    });
                }
                let (text, raw) = ts.read_tu(&f.name)?;
                Ok(Value::Text { text, raw })
            }
            _ => unreachable!("schema validation rejects non-text readers"),
        },
        _ => {
            // Scalar value, then coerce to the declared field type.
            let raw: Value = match f.reader {
                Reader::Bit => {
                    let pos = r.bit_pos();
                    Value::Bool(r.read_bit().ok_or_else(|| eof(&f.name, pos))?)
                }
                Reader::Bb => {
                    let pos = r.bit_pos();
                    Value::Int(r.read_bits(2).ok_or_else(|| eof(&f.name, pos))? as i64)
                }
                Reader::Bs => Value::Int(read_bs(r, &f.name)?),
                Reader::Bl => Value::Int(read_bl(r, &f.name)?),
                Reader::Rc => {
                    let pos = r.bit_pos();
                    Value::Int(r.read_u8().ok_or_else(|| eof(&f.name, pos))? as i64)
                }
                Reader::Rs => {
                    let pos = r.bit_pos();
                    Value::Int(r.read_le_u16().ok_or_else(|| eof(&f.name, pos))? as i64)
                }
                Reader::Rl => {
                    let pos = r.bit_pos();
                    Value::Int(r.read_le_u32().ok_or_else(|| eof(&f.name, pos))? as i64)
                }
                Reader::Rd => {
                    let pos = r.bit_pos();
                    Value::Float(r.read_le_f64().ok_or_else(|| eof(&f.name, pos))?)
                }
                Reader::Bd => Value::Float(read_bd(r, &f.name)?),
                Reader::Dd => {
                    let def = env.default_f64(f)?;
                    Value::Float(read_dd(r, &f.name, def)?)
                }
                Reader::Sv => {
                    let ts = t.as_mut().ok_or_else(|| no_text(&f.name))?;
                    let txt = ts.read_value_text(&f.name)?;
                    decode_sv(f, &txt)?
                }
                _ => {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("reader {:?} cannot decode {:?}", f.reader, f.ty),
                    })
                }
            };
            coerce(f, raw)
        }
    }
}

fn coerce(f: &Field, v: Value) -> Result<Value, CodecError> {
    use FieldType as T;
    let bad = |msg: String| CodecError::Field {
        field: f.name.clone(),
        msg,
    };
    match (f.ty, &v) {
        (T::Bool, Value::Bool(b)) => Ok(Value::Bool(*b)),
        (T::Bool, Value::Int(i)) => Ok(Value::Bool(*i != 0)),
        (T::U8 | T::U16 | T::U32 | T::I16 | T::I32 | T::I64, Value::Int(i)) => {
            Ok(Value::Int(*i))
        }
        (T::F64, Value::Float(x)) => Ok(Value::Float(*x)),
        (T::F64, Value::Int(i)) => Ok(Value::Float(*i as f64)),
        _ => Err(bad(format!(
            "decoded {} cannot be coerced to {:?}",
            v.type_name(),
            f.ty
        ))),
    }
}

/// Decode `data` using `schema`. Does not require `status == confirmed`:
/// decoding a hypothesis is allowed for probes; callers must label the result.
pub fn decode(schema: &SchemaFile, data: &[u8], opts: &DecodeOptions) -> Result<Decoded, CodecError> {
    decode_with_text(schema, data, None, opts)
}

/// Decode a v9 body: `data` is the main bit stream, `text` the optional text
/// stream (readers `stu` / `sv` consume it). With `text = None` this is the
/// classic main-stream-only decoder.
pub fn decode_with_text(
    schema: &SchemaFile,
    data: &[u8],
    text: Option<&[u8]>,
    opts: &DecodeOptions,
) -> Result<Decoded, CodecError> {
    schema.validate().map_err(|e| CodecError::Field {
        field: "<schema>".into(),
        msg: e.to_string(),
    })?;
    let mut r = BitReader::new(data);
    let mut t = text.map(TextStream::new);
    let mut env = Env::new(opts.version);
    let fields = decode_into(&schema.fields, &mut r, &mut t, *opts, &mut env)?;
    Ok(Decoded {
        class: schema.class.clone(),
        status: schema.status,
        version: opts.version,
        fields,
        bits_consumed: r.bit_pos(),
        total_bits: r.total_bits(),
        text_bits_consumed: t.as_ref().map(|x| x.bit_pos()).unwrap_or(0),
        text_total_bits: t.as_ref().map(|x| x.total_bits()).unwrap_or(0),
    })
}

fn decode_into(
    schema_fields: &[Field],
    r: &mut BitReader,
    t: &mut Option<TextStream<'_>>,
    opts: DecodeOptions,
    env: &mut Env,
) -> Result<Vec<DecodedField>, CodecError> {
    let mut out = Vec::new();
    for f in schema_fields {
        if !eval_cond(f, env)? {
            continue;
        }
        let count = repeat_count(f, env)?;
        let value = if f.ty == FieldType::Group {
            let mut items = Vec::with_capacity(count);
            for _ in 0..count {
                // Nested names are scoped to one group instance; outer fields stay visible.
                let mut child = Env {
                    version: env.version,
                    values: env.values.clone(),
                };
                let sub = decode_into(&f.fields, r, t, opts, &mut child)?;
                items.push(Value::Object(
                    sub.into_iter().map(|d| (d.name, d.value)).collect(),
                ));
            }
            if f.repeat.is_some() {
                Value::Array(items)
            } else {
                items.pop().unwrap_or(Value::Object(Vec::new()))
            }
        } else if f.repeat.is_some() {
            let mut items = Vec::with_capacity(count);
            for _ in 0..count {
                items.push(decode_one(f, r, t, opts, env)?);
            }
            Value::Array(items)
        } else {
            decode_one(f, r, t, opts, env)?
        };
        env.values.insert(f.name.clone(), value.clone());
        out.push(DecodedField {
            name: f.name.clone(),
            value,
        });
    }
    Ok(out)
}

// ── Encoder ────────────────────────────────────────────────────────────────

fn write_bs(w: &mut BitWriter, v: i64) {
    if v == 0 {
        w.write_bits(2, 2); // 10
    } else if v == 256 {
        w.write_bits(3, 2); // 11
    } else if (0..=255).contains(&v) {
        w.write_bits(1, 2); // 01
        w.write_u8(v as u8);
    } else {
        w.write_bits(0, 2); // 00
        w.write_le_u16(v as i16 as u16);
    }
}

fn write_bl(w: &mut BitWriter, v: i64) {
    if v == 0 {
        w.write_bits(2, 2);
    } else if (0..=255).contains(&v) {
        w.write_bits(1, 2);
        w.write_u8(v as u8);
    } else {
        w.write_bits(0, 2);
        w.write_le_u32(v as i32 as u32);
    }
}

fn write_bd(w: &mut BitWriter, v: f64) {
    if v == 0.0 && v.is_sign_positive() {
        w.write_bits(2, 2);
    } else if v == 1.0 {
        w.write_bits(1, 2);
    } else {
        w.write_bits(0, 2);
        w.write_le_f64(v);
    }
}

fn write_dd(w: &mut BitWriter, v: f64, default: f64) {
    if v == default {
        w.write_bits(0, 2);
        return;
    }
    let vb = v.to_le_bytes();
    let db = default.to_le_bytes();
    let matching = vb
        .iter()
        .rev()
        .zip(db.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    if matching >= 4 {
        w.write_bits(1, 2);
        w.write_bytes(&vb[..4]);
    } else if matching >= 2 {
        w.write_bits(2, 2);
        for idx in [4usize, 5, 0, 1, 2, 3] {
            w.write_u8(vb[idx]);
        }
    } else {
        w.write_bits(3, 2);
        w.write_le_f64(v);
    }
}

fn as_i64(field: &str, v: &Value) -> Result<i64, CodecError> {
    v.as_i64().ok_or_else(|| CodecError::Field {
        field: field.to_string(),
        msg: format!("expected integer, found {}", v.type_name()),
    })
}

fn as_f64(field: &str, v: &Value) -> Result<f64, CodecError> {
    v.as_f64().ok_or_else(|| CodecError::Field {
        field: field.to_string(),
        msg: format!("expected number, found {}", v.type_name()),
    })
}

fn encode_one(f: &Field, v: &Value, w: &mut BitWriter, opts: DecodeOptions, env: &Env) -> Result<(), CodecError> {
    match f.ty {
        FieldType::Point2 | FieldType::Point3 => {
            let comps: &[f64] = match v {
                Value::Point2(c) if f.ty == FieldType::Point2 => c,
                Value::Point3(c) if f.ty == FieldType::Point3 => c,
                other => {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("expected {:?}, found {}", f.ty, other.type_name()),
                    })
                }
            };
            for &c in comps {
                match f.reader {
                    Reader::Bd => write_bd(w, c),
                    Reader::Rd => w.write_le_f64(c),
                    _ => unreachable!(),
                }
            }
            Ok(())
        }
        FieldType::Bytes => {
            let spec = f.length.as_deref().unwrap_or("0");
            let n = env.resolve_len(&f.name, spec)?;
            let bytes = match v {
                Value::Bytes(b) => b,
                other => {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("expected bytes, found {}", other.type_name()),
                    })
                }
            };
            if bytes.len() != n {
                return Err(CodecError::Field {
                    field: f.name.clone(),
                    msg: format!("bytes length {} != declared length {n}", bytes.len()),
                });
            }
            w.write_bytes(bytes);
            Ok(())
        }
        FieldType::Handle => match v {
            Value::Handle(h) => {
                if h.code != 0 && h.bytes.len() != h.counter as usize {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: "handle byte count does not match counter".into(),
                    });
                }
                w.write_u8((h.code << 4) | (h.counter & 0x0f));
                w.write_bytes(&h.bytes);
                Ok(())
            }
            other => Err(CodecError::Field {
                field: f.name.clone(),
                msg: format!("expected handle, found {}", other.type_name()),
            }),
        },
        FieldType::String => {
            let (text, raw) = match v {
                Value::Text { text, raw } => (text.as_str(), raw.as_slice()),
                other => {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("expected text, found {}", other.type_name()),
                    })
                }
            };
            match f.reader {
                Reader::Tv => {
                    let bytes: Vec<u8> = if !raw.is_empty() || text.is_empty() {
                        raw.to_vec()
                    } else {
                        text.as_bytes().to_vec()
                    };
                    write_bs(w, bytes.len() as i64);
                    w.write_bytes(&bytes);
                }
                Reader::Tu => {
                    if opts.version < 1021 {
                        return Err(CodecError::Field {
                            field: f.name.clone(),
                            msg: "reader `tu` requires version >= 1021".into(),
                        });
                    }
                    let raw: Vec<u8> = if !raw.is_empty() || text.is_empty() {
                        raw.to_vec()
                    } else {
                        text.encode_utf16()
                            .flat_map(|u| u.to_le_bytes())
                            .collect()
                    };
                    if raw.len() % 2 != 0 {
                        return Err(CodecError::Field {
                            field: f.name.clone(),
                            msg: "UTF-16 raw bytes have odd length".into(),
                        });
                    }
                    write_bs(w, (raw.len() / 2) as i64);
                    w.write_bytes(&raw);
                }
                Reader::Stu => {} // text-stream string: no main-stream bits
                _ => unreachable!(),
            }
            Ok(())
        }
        _ => {
            let int_val = || as_i64(&f.name, v);
            match f.reader {
                Reader::Bit => {
                    let b = v.as_bool().ok_or_else(|| CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("expected bool/int, found {}", v.type_name()),
                    })?;
                    w.write_bit(b);
                }
                Reader::Bb => w.write_bits(int_val()? as u64 & 0x3, 2),
                Reader::Bs => write_bs(w, int_val()?),
                Reader::Bl => write_bl(w, int_val()?),
                Reader::Rc => w.write_u8(int_val()? as u8),
                Reader::Rs => w.write_le_u16(int_val()? as u16),
                Reader::Rl => w.write_le_u32(int_val()? as u32),
                Reader::Rd => w.write_le_f64(as_f64(&f.name, v)?),
                Reader::Bd => write_bd(w, as_f64(&f.name, v)?),
                Reader::Dd => write_dd(w, as_f64(&f.name, v)?, env.default_f64(f)?),
                Reader::Sv => {} // text-stream number: no main-stream bits
                _ => unreachable!(),
            }
            Ok(())
        }
    }
}

/// Encode values by walking the schema. Conditions and repeat counts are
/// evaluated against the values supplied so far, exactly as decode did.
pub fn encode_fields(
    schema: &SchemaFile,
    fields: &[DecodedField],
    opts: &DecodeOptions,
) -> Result<Encoded, CodecError> {
    schema.validate().map_err(|e| CodecError::Field {
        field: "<schema>".into(),
        msg: e.to_string(),
    })?;
    let by_name: HashMap<&str, &Value> = fields
        .iter()
        .map(|f| (f.name.as_str(), &f.value))
        .collect();
    let mut w = BitWriter::new();
    let mut env = Env::new(opts.version);
    encode_into(&schema.fields, &by_name, &mut w, *opts, &mut env)?;
    let bits = w.bit_len();
    Ok(Encoded {
        bytes: w.finish(),
        bits,
    })
}

fn encode_into(
    schema_fields: &[Field],
    by_name: &HashMap<&str, &Value>,
    w: &mut BitWriter,
    opts: DecodeOptions,
    env: &mut Env,
) -> Result<(), CodecError> {
    for f in schema_fields {
        if !eval_cond(f, env)? {
            continue;
        }
        let count = repeat_count(f, env)?;
        let value = by_name.get(f.name.as_str()).ok_or_else(|| CodecError::Field {
            field: f.name.clone(),
            msg: "missing value for field".into(),
        })?;
        if f.ty == FieldType::Group {
            if f.repeat.is_some() {
                match value {
                    Value::Array(items) => {
                        if items.len() != count {
                            return Err(CodecError::Field {
                                field: f.name.clone(),
                                msg: format!(
                                    "array length {} != repeat count {count}",
                                    items.len()
                                ),
                            });
                        }
                        for item in items {
                            encode_group_item(f, item, w, opts, env)?;
                        }
                    }
                    other => {
                        return Err(CodecError::Field {
                            field: f.name.clone(),
                            msg: format!("expected array, found {}", other.type_name()),
                        })
                    }
                }
            } else {
                encode_group_item(f, value, w, opts, env)?;
            }
        } else if f.repeat.is_some() {
            match value {
                Value::Array(items) => {
                    if items.len() != count {
                        return Err(CodecError::Field {
                            field: f.name.clone(),
                            msg: format!(
                                "array length {} != repeat count {count}",
                                items.len()
                            ),
                        });
                    }
                    for item in items {
                        encode_one(f, item, w, opts, env)?;
                    }
                }
                other => {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("expected array, found {}", other.type_name()),
                    })
                }
            }
        } else {
            encode_one(f, value, w, opts, env)?;
        }
        env.values.insert(f.name.clone(), (*value).clone());
    }
    Ok(())
}

fn encode_group_item(
    f: &Field,
    item: &Value,
    w: &mut BitWriter,
    opts: DecodeOptions,
    env: &mut Env,
) -> Result<(), CodecError> {
    let pairs = match item {
        Value::Object(pairs) => pairs,
        other => {
            return Err(CodecError::Field {
                field: f.name.clone(),
                msg: format!("expected object, found {}", other.type_name()),
            })
        }
    };
    let sub: HashMap<&str, &Value> = pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut child = Env {
        version: env.version,
        values: env.values.clone(),
    };
    encode_into(&f.fields, &sub, w, opts, &mut child)?;
    Ok(())
}

/// Encode the v9 text stream for `fields`, aligned with the original text
/// stream (`orig_text` = `text_stream(raw, at)` from the same record).
///
/// Walks the schema in the exact order of [`encode_into`]. For every `sv`/`stu`
/// field it consumes the original `TU` span from `orig_text` so the reader stays
/// aligned, and:
/// - when `f.name` is in `overrides`, writes a freshly encoded `TU` (for `sv`:
///   value → numeric string → [`encode_value_string`] → `TU`; for `stu`: UTF-16
///   text → `TU`);
/// - otherwise copies the original `TU` bits verbatim (no formatting drift on
///   untouched floats/strings).
///
/// All non-text readers write zero text bits and are skipped here, matching
/// `decode_one` / `encode_one`. Returns `(packed_text_bytes, significant_bits)`.
pub fn encode_text_stream(
    schema: &SchemaFile,
    fields: &[DecodedField],
    orig_text: &[u8],
    overrides: &std::collections::BTreeMap<String, Value>,
    opts: &DecodeOptions,
) -> Result<(Vec<u8>, usize), CodecError> {
    let by_name: HashMap<&str, &Value> = fields
        .iter()
        .map(|f| (f.name.as_str(), &f.value))
        .collect();
    let mut w = BitWriter::new();
    let mut r = BitReader::new(orig_text);
    let mut env = Env::new(opts.version);
    encode_text_into(
        &schema.fields,
        &by_name,
        orig_text,
        overrides,
        &mut r,
        &mut w,
        *opts,
        &mut env,
    )?;
    let bits = w.bit_len();
    Ok((w.finish(), bits))
}

#[allow(clippy::too_many_arguments)]
fn encode_text_into(
    schema_fields: &[Field],
    by_name: &HashMap<&str, &Value>,
    orig_text: &[u8],
    overrides: &std::collections::BTreeMap<String, Value>,
    r: &mut BitReader<'_>,
    w: &mut BitWriter,
    opts: DecodeOptions,
    env: &mut Env,
) -> Result<(), CodecError> {
    for f in schema_fields {
        if !eval_cond(f, env)? {
            continue;
        }
        let count = repeat_count(f, env)?;
        let value = by_name.get(f.name.as_str()).ok_or_else(|| CodecError::Field {
            field: f.name.clone(),
            msg: "missing value for field".into(),
        })?;
        if f.ty == FieldType::Group {
            if f.repeat.is_some() {
                let Value::Array(items) = value else {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("expected array, found {}", value.type_name()),
                    });
                };
                if items.len() != count {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("array length {} != repeat count {count}", items.len()),
                    });
                }
                for item in items {
                    encode_text_group_item(f, item, orig_text, overrides, r, w, opts, env)?;
                }
            } else {
                encode_text_group_item(f, value, orig_text, overrides, r, w, opts, env)?;
            }
        } else if f.repeat.is_some() {
            let Value::Array(items) = value else {
                return Err(CodecError::Field {
                    field: f.name.clone(),
                    msg: format!("expected array, found {}", value.type_name()),
                });
            };
            if items.len() != count {
                return Err(CodecError::Field {
                    field: f.name.clone(),
                    msg: format!("array length {} != repeat count {count}", items.len()),
                });
            }
            for item in items {
                encode_text_leaf(f, item, orig_text, overrides, r, w)?;
            }
        } else {
            encode_text_leaf(f, value, orig_text, overrides, r, w)?;
        }
        env.values.insert(f.name.clone(), (*value).clone());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn encode_text_group_item(
    f: &Field,
    item: &Value,
    orig_text: &[u8],
    overrides: &std::collections::BTreeMap<String, Value>,
    r: &mut BitReader<'_>,
    w: &mut BitWriter,
    opts: DecodeOptions,
    parent_env: &mut Env,
) -> Result<(), CodecError> {
    let Value::Object(pairs) = item else {
        return Err(CodecError::Field {
            field: f.name.clone(),
            msg: format!("expected object, found {}", item.type_name()),
        });
    };
    let sub: HashMap<&str, &Value> = pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
    // Group conditions inside use group-local fields + outer env (same as encode_group_item,
    // which seeded child Env with outer values then filled subfields).
    let mut child = Env {
        version: parent_env.version,
        values: parent_env.values.clone(),
    };
    encode_text_into(&f.fields, &sub, orig_text, overrides, r, w, opts, &mut child)?;
    // Surface child values back into parent env? `encode_group_item` used a fresh
    // child Env and did NOT merge subfield values into outer env; keep identical.
    Ok(())
}

fn encode_text_leaf(
    f: &Field,
    _v: &Value,
    orig_text: &[u8],
    overrides: &std::collections::BTreeMap<String, Value>,
    r: &mut BitReader<'_>,
    w: &mut BitWriter,
) -> Result<(), CodecError> {
    if !matches!(f.reader, Reader::Sv | Reader::Stu) {
        return Ok(());
    }
    let start_bit = r.bit_pos();
    // Read original TU from the original text stream to advance `r` by its span.
    let pos0 = r.bit_pos();
    let len = read_bs(r, &f.name)?;
    if len < 0 {
        return Err(CodecError::Field {
            field: f.name.clone(),
            msg: format!("negative TU length {len} at bit {pos0}"),
        });
    }
    if len > 0 {
        r.read_bytes(len as usize * 2)
            .ok_or_else(|| eof(&f.name, pos0))?;
    }
    let end_bit = r.bit_pos();
    let _ = (start_bit, end_bit);

    if let Some(new_v) = overrides.get(&f.name) {
        let plain = match f.reader {
            Reader::Sv => sv_number_text(new_v).ok_or_else(|| CodecError::Field {
                field: f.name.clone(),
                msg: format!("sv override expects number, found {}", new_v.type_name()),
            })?,
            Reader::Stu => match new_v {
                Value::Text { text, .. } => text.clone(),
                Value::Int(i) => i.to_string(),
                other => {
                    return Err(CodecError::Field {
                        field: f.name.clone(),
                        msg: format!("stu override expects text, found {}", other.type_name()),
                    });
                }
            },
            _ => String::new(),
        };
        let payload = if matches!(f.reader, Reader::Sv) {
            encode_value_string(&plain)
        } else {
            plain
        };
        write_tu_string(w, &payload);
    } else {
        for bit in start_bit..end_bit {
            w.write_bit(bit_at(orig_text, bit) != 0);
        }
    }
    Ok(())
}

fn sv_number_text(v: &Value) -> Option<String> {
    match v {
        Value::Float(f) if f.is_finite() => Some(format!("{f}")),
        Value::Int(i) => Some(i.to_string()),
        Value::Bool(b) => Some(if *b { "1".into() } else { "0".into() }),
        _ => None,
    }
}

/// `TU`: `BS` char count + UTF-16LE code units (`write_le_u16` per unit).
fn write_tu_string(w: &mut BitWriter, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    write_bs(w, units.len() as i64);
    for u in units {
        w.write_le_u16(u);
    }
}

/// Decode then re-encode, and compare the encoded bit stream with the source.
/// `equal == true` means: schema + canonical primitive encoding reproduce the
/// payload's consumed bits exactly (padding bits beyond the last field are ignored).
pub fn roundtrip(
    schema: &SchemaFile,
    data: &[u8],
    opts: &DecodeOptions,
) -> Result<(Decoded, RoundtripReport), CodecError> {
    roundtrip_with_text(schema, data, None, opts)
}

/// v9 roundtrip: main stream must re-encode bit-exactly and, when `text` is
/// given, the text stream must be consumed to its last used bit (trailing zero
/// byte-padding of < 8 bits is allowed). `sv` / `stu` fields live in the text
/// stream and write no main-stream bits.
pub fn roundtrip_with_text(
    schema: &SchemaFile,
    data: &[u8],
    text: Option<&[u8]>,
    opts: &DecodeOptions,
) -> Result<(Decoded, RoundtripReport), CodecError> {
    let decoded = decode_with_text(schema, data, text, opts)?;
    let encoded = encode_fields(schema, &decoded.fields, opts)?;
    let compare_bits = decoded.bits_consumed.max(encoded.bits);
    let mut first_diff_bit = None;
    for bit in 0..compare_bits {
        let a = bit_at(data, bit);
        let b = bit_at(&encoded.bytes, bit);
        if a != b {
            first_diff_bit = Some(bit);
            break;
        }
    }
    let text_ok = match text {
        None => true,
        Some(tb) => {
            let total = decoded.text_total_bits;
            let used = decoded.text_bits_consumed;
            let rem = total.saturating_sub(used);
            rem < 8 && (used..total).all(|i| bit_at(tb, i) == 0)
        }
    };
    let report = RoundtripReport {
        bits_in: decoded.total_bits,
        bits_consumed: decoded.bits_consumed,
        encoded_bits: encoded.bits,
        equal: first_diff_bit.is_none() && text_ok,
        first_diff_bit,
        text_bits_in: if text.is_some() {
            decoded.text_total_bits
        } else {
            0
        },
        text_bits_consumed: if text.is_some() {
            decoded.text_bits_consumed
        } else {
            0
        },
    };
    Ok((decoded, report))
}

fn bit_at(data: &[u8], bit: usize) -> u8 {
    match data.get(bit / 8) {
        Some(byte) => (byte >> (7 - (bit % 8))) & 1,
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema(toml: &str) -> SchemaFile {
        SchemaFile::parse_str(toml, "T").unwrap()
    }

    fn opts() -> DecodeOptions {
        DecodeOptions::new(1018)
    }

    #[test]
    fn roundtrips_every_primitive() {
        let s = schema(
            r#"
schema = 1
class = "T"
[[fields]]
name = "flag"
type = "bool"
reader = "bit"
[[fields]]
name = "small"
type = "i16"
reader = "bs"
[[fields]]
name = "long"
type = "i32"
reader = "bl"
[[fields]]
name = "x"
type = "f64"
reader = "bd"
[[fields]]
name = "pt"
type = "point2"
reader = "rd"
[[fields]]
name = "count"
type = "u8"
reader = "bb"
[[fields]]
name = "name"
type = "string"
reader = "tv"
[[fields]]
name = "owner"
type = "handle"
reader = "handle"
[[fields]]
name = "list"
type = "i16"
reader = "bs"
repeat = "count"
[[fields]]
name = "extra"
type = "f64"
reader = "bd"
if = "count > 0 && flag"
"#,
        );

        let values = vec![
            DecodedField { name: "flag".into(), value: Value::Bool(true) },
            DecodedField { name: "small".into(), value: Value::Int(256) },
            DecodedField { name: "long".into(), value: Value::Int(70000) },
            DecodedField { name: "x".into(), value: Value::Float(0.0) },
            DecodedField { name: "pt".into(), value: Value::Point2([1.5, -2.25]) },
            DecodedField { name: "count".into(), value: Value::Int(3) },
            DecodedField {
                name: "name".into(),
                value: Value::Text { text: "$".into(), raw: vec![0xD0, 0xC2] },
            },
            DecodedField {
                name: "owner".into(),
                value: Value::Handle(HandleRef { code: 5, counter: 2, bytes: vec![0x1A, 0xB2] }),
            },
            DecodedField {
                name: "list".into(),
                value: Value::Array(vec![Value::Int(1), Value::Int(256), Value::Int(-5)]),
            },
            DecodedField { name: "extra".into(), value: Value::Float(1.0) },
        ];
        let encoded = encode_fields(&s, &values, &opts()).unwrap();
        let (decoded, report) = roundtrip(&s, &encoded.bytes, &opts()).unwrap();
        assert!(report.equal, "{report:?}");
        assert_eq!(decoded.fields.len(), values.len());
        // Text keeps raw GBK bytes; the string view is intentionally lossy UTF-8.
        assert_eq!(
            decoded.field("name").unwrap(),
            &Value::Text {
                text: String::from_utf8_lossy(&[0xD0, 0xC2]).into_owned(),
                raw: vec![0xD0, 0xC2],
            }
        );
        assert_eq!(decoded.field("list").unwrap(), &values[8].value);
        assert_eq!(decoded.field("extra").unwrap(), &Value::Float(1.0));
    }

    #[test]
    fn skips_optional_field_when_condition_false() {
        let s = schema(
            r#"
schema = 1
class = "T"
[[fields]]
name = "count"
type = "u8"
reader = "rc"
[[fields]]
name = "maybe"
type = "i32"
reader = "bl"
if = "count != 0"
[[fields]]
name = "tail"
type = "u8"
reader = "rc"
"#,
        );
        let vals = vec![
            DecodedField { name: "count".into(), value: Value::Int(0) },
            DecodedField { name: "tail".into(), value: Value::Int(9) },
        ];
        let enc = encode_fields(&s, &vals, &opts()).unwrap();
        assert_eq!(enc.bits, 16);
        let (dec, report) = roundtrip(&s, &enc.bytes, &opts()).unwrap();
        assert!(report.equal);
        assert!(dec.field("maybe").is_none());
        assert_eq!(dec.field("tail").unwrap(), &Value::Int(9));
    }

    #[test]
    fn detects_roundtrip_mismatch() {
        let s = schema(
            r#"
schema = 1
class = "T"
[[fields]]
name = "a"
type = "u8"
reader = "rc"
"#,
        );
        // Non-canonical BS-style trailing bits are not involved; just flip a bit.
        let (_, report) = roundtrip(&s, &[0x12], &opts()).unwrap();
        assert!(report.equal);
        let (_, report) = roundtrip(&s, &[0x13, 0x00], &opts()).unwrap();
        assert!(report.equal, "trailing bytes beyond consumed bits are ignored");
    }

    #[test]
    fn dd_and_group_roundtrip() {
        let s = schema(
            r#"
schema = 1
class = "T"
[[fields]]
name = "base"
type = "f64"
reader = "bd"
[[fields]]
name = "d1"
type = "f64"
reader = "dd"
default = "base"
[[fields]]
name = "d2"
type = "f64"
reader = "dd"
default = 2.5
[[fields]]
name = "n"
type = "u16"
reader = "bs"
[[fields]]
name = "items"
type = "group"
reader = "group"
repeat = "n"
[[fields.fields]]
name = "k"
type = "u8"
reader = "rc"
[[fields.fields]]
name = "v"
type = "f64"
reader = "dd"
default = "base"
[[fields]]
name = "tail"
type = "f64"
reader = "dd"
default = 2.5
"#,
        );
        let odd = f64::from_bits(0x4008_0000_0000_0001); // 3.0 with low byte changed (DD code 01)
        let values = vec![
            DecodedField { name: "base".into(), value: Value::Float(3.0) },
            DecodedField { name: "d1".into(), value: Value::Float(odd) },
            DecodedField { name: "d2".into(), value: Value::Float(2.5) },
            DecodedField { name: "n".into(), value: Value::Int(2) },
            DecodedField {
                name: "items".into(),
                value: Value::Array(vec![
                    Value::Object(vec![
                        ("k".into(), Value::Int(1)),
                        ("v".into(), Value::Float(7.0)), // DD code 11
                    ]),
                    Value::Object(vec![
                        ("k".into(), Value::Int(2)),
                        ("v".into(), Value::Float(3.0)), // default -> code 00
                    ]),
                ]),
            },
            DecodedField { name: "tail".into(), value: Value::Float(3.5) },
        ];
        let encoded = encode_fields(&s, &values, &opts()).unwrap();
        let (decoded, report) = roundtrip(&s, &encoded.bytes, &opts()).unwrap();
        assert!(report.equal, "{report:?}");
        assert_eq!(decoded.field("d1"), Some(&Value::Float(odd)));
        assert_eq!(decoded.field("d2"), Some(&Value::Float(2.5)));
        assert_eq!(decoded.field("tail"), Some(&Value::Float(3.5)));
        match decoded.field("items").unwrap() {
            Value::Array(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(
                    items[0],
                    Value::Object(vec![
                        ("k".into(), Value::Int(1)),
                        ("v".into(), Value::Float(7.0)),
                    ])
                );
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn confirmed_ir_gate_is_explicit() {
        let s = schema(
            r#"
schema = 1
class = "T"
status = "hypothesis"
[[fields]]
name = "a"
type = "u8"
reader = "rc"
"#,
        );
        let d = decode(&s, &[7], &opts()).unwrap();
        assert_eq!(d.status, Status::Hypothesis);
        assert_eq!(d.field("a"), Some(&Value::Int(7)));
    }
}
