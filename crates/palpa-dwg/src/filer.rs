//! Typed value stream of one custom-class body, decoded through acadrust's
//! DWG filer tokenizer (`acadrust::io::dwg::filer_record`).
//!
//! The tokenizer splits the class body into the values `dwgOutFields` wrote:
//! bit-coded longs, bit-coded doubles and single bits from the main stream,
//! strings from the R2007+ text stream, references from the handle stream. It
//! only returns a record when re-encoding reproduces the source bytes exactly,
//! so every value below is a value the writer can be held to.
//!
//! What it does NOT give: field names, field types (BS vs BL vs BD vs RC all
//! read as a number) or condition structure. A value stream is evidence for
//! writing a schema, not a schema.

use acadrust::io::dwg::dwg_stream_readers::object_reader::DwgObjectReader;
use acadrust::io::dwg::filer_record::{decode_checked, FilerRecord, FilerValue};
use acadrust::objects::ObjectType;
use acadrust::types::DxfVersion;
use acadrust::{CadDocument, DwgReader, EntityType};
use serde::Serialize;
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::path::Path;

use crate::{is_tch_name, Result};

/// Where a record's class body sits, in bits of the record's merged buffer.
///
/// `body_start_bit` is the first bit after the AcDbObject/AcDbEntity common
/// header — the first bit `dwgOutFields` wrote. The three streams of an
/// R2007+ record are separate: `main` (numbers and bits), `text` (strings)
/// and `handle` (references).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct BodyLayout {
    pub body_start_bit: usize,
    pub main_bits: usize,
    pub text_bits: usize,
    pub handle_start_bit: usize,
    pub handle_body_start_bit: usize,
    pub own_handle: u64,
}

/// Measure the body of one record. `None` when the common header does not
/// decode (e.g. the record is not R2007+, or the handle-bit count is wrong).
pub fn layout(
    raw: &[u8],
    handle_bits: i64,
    version: DxfVersion,
    is_entity: bool,
) -> Option<BodyLayout> {
    let objects = DwgObjectReader::new(Vec::new(), version, Default::default()).ok()?;
    let (type_code, mut reader) = objects.read_raw_record(raw, handle_bits).ok()?;
    let handle_bits_before = reader.handle_remaining_bits();
    let own_handle = if is_entity {
        objects
            .read_common_entity_data(&mut reader, type_code)
            .common
            .handle
    } else {
        objects
            .read_common_non_entity_data(&mut reader, type_code)
            .common
            .handle
    };
    reader.check_error().ok()?;
    let body_start_bit = usize::try_from(reader.position_in_bits()).ok()?;
    let main_bits = usize::try_from(reader.main_remaining_bits()).ok()?;
    let text_bits = usize::try_from(reader.text_remaining_bits()).ok()?;
    let handle_start_bit = usize::try_from(reader.handle_start()).ok()?;
    let common_handle_bits = (handle_bits_before - reader.handle_remaining_bits()).max(0);
    Some(BodyLayout {
        body_start_bit,
        main_bits,
        text_bits,
        handle_start_bit,
        handle_body_start_bit: handle_start_bit + usize::try_from(common_handle_bits).ok()?,
        own_handle,
    })
}

/// Copy `len` bits starting at `start` into a fresh MSB-first buffer.
fn bit_slice(data: &[u8], start: usize, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len.div_ceil(8)];
    for i in 0..len {
        let src = start + i;
        let set = data
            .get(src / 8)
            .is_some_and(|b| b & (0x80 >> (src % 8)) != 0);
        if set {
            out[i / 8] |= 0x80 >> (i % 8);
        }
    }
    out
}

/// The class body's main stream, packed from bit 0 — the buffer a schema
/// decodes.
pub fn main_stream(raw: &[u8], at: BodyLayout) -> Vec<u8> {
    bit_slice(raw, at.body_start_bit, at.main_bits)
}

pub fn text_stream(raw: &[u8], at: BodyLayout) -> Vec<u8> {
    bit_slice(raw, at.body_start_bit + at.main_bits, at.text_bits)
}

pub fn handle_stream(raw: &[u8], at: BodyLayout) -> Vec<u8> {
    let len = raw.len() * 8 - at.handle_body_start_bit;
    bit_slice(raw, at.handle_body_start_bit, len)
}


#[derive(Debug)]
pub enum Decode {
    Ok(FilerRecord),
    Failed(&'static str),
}

#[derive(Debug)]
pub struct Dumped {
    pub class: String,
    pub kind: &'static str,
    pub handle: String,
    pub payload_len: usize,
    pub decode: Decode,
}

impl Dumped {
    pub fn record(&self) -> Option<&FilerRecord> {
        match &self.decode {
            Decode::Ok(r) => Some(r),
            Decode::Failed(_) => None,
        }
    }

    pub fn to_json(&self) -> Json {
        let mut v = json!({
            "class": self.class,
            "kind": self.kind,
            "handle": self.handle,
            "payload_len": self.payload_len,
        });
        match &self.decode {
            Decode::Failed(reason) => {
                v["decode"] = json!("failed");
                v["reason"] = json!(reason);
            }
            Decode::Ok(r) => {
                v["decode"] = json!("ok");
                v["fields"] = Json::Array(r.fields.iter().map(|f| value_json(f.value)).collect());
                v["texts"] = json!(r.texts);
                v["references"] = Json::Array(
                    r.references
                        .iter()
                        .map(|h| json!({ "code": h.code, "handle": format!("0x{:X}", h.handle) }))
                        .collect(),
                );
                if !r.text_tail.is_empty() {
                    v["text_tail_bits"] = json!(r.text_tail.len());
                }
                if !r.handle_tail.is_empty() {
                    v["handle_tail_bits"] = json!(r.handle_tail.len());
                }
            }
        }
        v
    }
}

/// One main-stream value as JSON. `bits` is the token width, so a reader can
/// lay the stream back over the payload after the common-data prefix.
fn value_json(v: FilerValue) -> Json {
    match v {
        FilerValue::Bit(b) => json!({ "k": "bit", "v": b, "bits": 1 }),
        FilerValue::Long(i) => {
            let bits = match i {
                0 => 2,
                1..=255 => 10,
                _ => 34,
            };
            json!({ "k": "long", "v": i, "bits": bits })
        }
        FilerValue::Double(x) => {
            let bits = if x == 1.0 { 2 } else { 66 };
            json!({ "k": "double", "v": x, "bits": bits })
        }
    }
}

/// Compact one-line token stream: `L5` long, `D1.5` double, `B1` bit.
pub fn tokens(record: &FilerRecord) -> String {
    record
        .fields
        .iter()
        .map(|f| match f.value {
            FilerValue::Long(i) => format!("L{i}"),
            FilerValue::Double(x) => format!("D{x}"),
            FilerValue::Bit(b) => format!("B{}", b as u8),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Read a drawing and decode the class body of every palpa record (or of
/// `class_filter` only).
pub fn dump(path: &Path, class_filter: Option<&str>) -> Result<Vec<Dumped>> {
    let mut reader = DwgReader::from_file(path)?;
    let doc: CadDocument = reader.read()?;

    let wanted = |name: &str| match class_filter {
        Some(c) => name.eq_ignore_ascii_case(c),
        None => is_tch_name(name),
    };

    let mut out = Vec::new();
    for ent in doc.entities() {
        if let EntityType::Unknown(u) = ent {
            if !wanted(&u.dxf_name) {
                continue;
            }
            let raw = u.raw_dwg_data.as_deref().unwrap_or(&[]);
            let decode = match u.dwg_source_version {
                Some(version) if !raw.is_empty() => {
                    match decode_checked(&u.dxf_name, raw, u.dwg_handle_bits, version, true) {
                        Ok(r) => Decode::Ok(r),
                        Err(reason) => Decode::Failed(reason),
                    }
                }
                _ => Decode::Failed("no raw dwg record"),
            };
            out.push(Dumped {
                class: u.dxf_name.clone(),
                kind: "entity",
                handle: format!("0x{:X}", u.common.handle.value()),
                payload_len: raw.len(),
                decode,
            });
        }
    }
    for obj in doc.objects.values() {
        if let ObjectType::Unknown {
            type_name,
            handle,
            raw_dwg_data,
            raw_dwg_handle_bits,
            raw_dwg_version,
            ..
        } = obj
        {
            if !wanted(type_name) {
                continue;
            }
            let raw = raw_dwg_data.as_deref().unwrap_or(&[]);
            let decode = match raw_dwg_version {
                Some(version) if !raw.is_empty() => {
                    match decode_checked(type_name, raw, *raw_dwg_handle_bits, *version, false) {
                        Ok(r) => Decode::Ok(r),
                        Err(reason) => Decode::Failed(reason),
                    }
                }
                _ => Decode::Failed("no raw dwg record"),
            };
            out.push(Dumped {
                class: type_name.clone(),
                kind: "object",
                handle: format!("0x{:X}", handle.value()),
                payload_len: raw.len(),
                decode,
            });
        }
    }
    Ok(out)
}

#[derive(Debug)]
pub struct Body {
    pub class: String,
    pub kind: &'static str,
    pub handle: String,
    pub at: BodyLayout,
    pub main: Vec<u8>,
    pub text: Vec<u8>,
    pub handles: Vec<u8>,
}

/// Read a drawing and split the three streams of every TCH_* class body out of
/// its record, starting at the first bit `dwgOutFields` wrote.
pub fn bodies(path: &Path, class_filter: Option<&str>) -> Result<Vec<Body>> {
    let mut reader = DwgReader::from_file(path)?;
    let doc: CadDocument = reader.read()?;
    let wanted = |name: &str| match class_filter {
        Some(c) => name.eq_ignore_ascii_case(c),
        None => is_tch_name(name),
    };

    let mut out = Vec::new();
    for ent in doc.entities() {
        let EntityType::Unknown(u) = ent else { continue };
        if !wanted(&u.dxf_name) {
            continue;
        }
        let (Some(raw), Some(version)) = (u.raw_dwg_data.as_deref(), u.dwg_source_version) else {
            continue;
        };
        let Some(at) = layout(raw, u.dwg_handle_bits, version, true) else {
            continue;
        };
        out.push(Body {
            class: u.dxf_name.clone(),
            kind: "entity",
            handle: format!("0x{:X}", u.common.handle.value()),
            at,
            main: main_stream(raw, at),
            text: text_stream(raw, at),
            handles: handle_stream(raw, at),
        });
    }
    for obj in doc.objects.values() {
        let ObjectType::Unknown {
            type_name,
            handle,
            raw_dwg_data,
            raw_dwg_handle_bits,
            raw_dwg_version,
            ..
        } = obj
        else {
            continue;
        };
        if !wanted(type_name) {
            continue;
        }
        let (Some(raw), Some(version)) = (raw_dwg_data.as_deref(), *raw_dwg_version) else {
            continue;
        };
        let Some(at) = layout(raw, *raw_dwg_handle_bits, version, false) else {
            continue;
        };
        out.push(Body {
            class: type_name.clone(),
            kind: "object",
            handle: format!("0x{:X}", handle.value()),
            at,
            main: main_stream(raw, at),
            text: text_stream(raw, at),
            handles: handle_stream(raw, at),
        });
    }
    Ok(out)
}

/// Write `<out>/<class>/<handle>.main.bin`, `.text.bin`, `.handles.bin` and a
/// `manifest.json` with the bit lengths and body offsets.
pub fn write_bodies(bodies: &[Body], out_dir: &Path) -> Result<usize> {
    std::fs::create_dir_all(out_dir)?;
    let mut manifest = Vec::new();
    for b in bodies {
        let dir = out_dir.join(crate::sanitize(&b.class));
        std::fs::create_dir_all(&dir)?;
        let stem = b.handle.trim_start_matches("0x");
        for (suffix, bytes) in [
            ("main", &b.main),
            ("text", &b.text),
            ("handles", &b.handles),
        ] {
            std::fs::write(dir.join(format!("{stem}.{suffix}.bin")), bytes)?;
        }
        manifest.push(json!({
            "class": b.class,
            "kind": b.kind,
            "handle": b.handle,
            "own_handle": format!("0x{:X}", b.at.own_handle),
            "body_start_bit": b.at.body_start_bit,
            "main_bits": b.at.main_bits,
            "text_bits": b.at.text_bits,
            "files": {
                "main": format!("{}/{stem}.main.bin", crate::sanitize(&b.class)),
                "text": format!("{}/{stem}.text.bin", crate::sanitize(&b.class)),
                "handles": format!("{}/{stem}.handles.bin", crate::sanitize(&b.class)),
            }
        }));
    }
    let text = serde_json::to_string_pretty(&json!({
        "out_dir": out_dir.display().to_string(),
        "records": manifest,
    }))
    .map_err(|e| e.to_string())?;
    std::fs::write(out_dir.join("manifest.json"), text)?;
    Ok(bodies.len())
}

#[derive(Debug, Clone, Default)]
pub struct ClassStat {
    pub records: usize,
    pub decoded: usize,
    pub field_min: usize,
    pub field_max: usize,
    pub texts: usize,
    pub refs: usize,
    pub reasons: BTreeMap<&'static str, usize>,
}

pub fn summarize(records: &[Dumped]) -> BTreeMap<String, ClassStat> {
    let mut out: BTreeMap<String, ClassStat> = BTreeMap::new();
    for r in records {
        let s = out.entry(r.class.clone()).or_default();
        s.records += 1;
        match &r.decode {
            Decode::Failed(reason) => {
                *s.reasons.entry(reason).or_insert(0) += 1;
            }
            Decode::Ok(rec) => {
                s.decoded += 1;
                let n = rec.fields.len();
                if s.decoded == 1 {
                    s.field_min = n;
                    s.field_max = n;
                } else {
                    s.field_min = s.field_min.min(n);
                    s.field_max = s.field_max.max(n);
                }
                s.texts += rec.texts.len();
                s.refs += rec.references.len();
            }
        }
    }
    out
}
