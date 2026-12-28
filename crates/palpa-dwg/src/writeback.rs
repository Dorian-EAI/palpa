//! Native Tianzheng custom-entity DWG write-back (standard `bd` and v9 `sv` layouts).
//!
//! acadrust stores an unrecognised custom entity (`TCH_*` custom class) as
//! `EntityType::Unknown` with `raw_dwg_data` = the exact merged record payload,
//! and its DWG writer emits `raw_dwg_data` verbatim with fresh `ModularShort`
//! size, `ModularChar(handle_bits)` (R2010+) and CRC-16 framing.
//!
//! For R2010+ three-stream records (`DwgMergedWriter::merge_three_stream`), the
//! payload bit layout is:
//!
//! ```text
//! [0 .. body_start_bit]                    common entity prefix (unchanged)
//! [body_start_bit .. main_end]             main-stream bits
//! [main_end .. main_end + text_bits]       text-stream bits (numbers/strings
//!                                         for v9 `sv`/`stu` readers)
//! at main_end + text_bits:                 size words (`U` raw ushort LE,
//!                                         MSB-first per byte) when text > 0,
//!                                         then one `true` flag bit (or one
//!                                         `false` flag bit right after main
//!                                         when text == 0)
//! handle_start = just after the flag bit:  handle stream + final pad bits
//!                                         (`handle_bits = total_bytes*8 - handle_start`)
//! ```
//!
//! Both `new_main` and `new_text` may change bit length; the size words and
//! handle-stream offset are rebuilt from the new lengths. Every patch is
//! **verified by decoding the rebuilt record back before committing** to
//! `CadDocument`, and `DwgWriter` output is roundtrip-tested on real samples.

use acadrust::{CadDocument, Color, DwgReader, DwgWriter, EntityType, Handle, Layer, Vector3};
use palpa_codec::{
    decode_with_text, encode_fields, encode_text_stream, roundtrip, roundtrip_with_text,
    DecodeOptions, Value,
};
use palpa_schema::{Registry, SchemaFile};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::filer::{layout, main_stream, text_stream, BodyLayout};

#[derive(Debug, Clone)]
pub struct PatchReport {
    pub handle: String,
    pub class: String,
    pub schema_variant: Option<String>,
    pub old_main_bits: usize,
    pub new_main_bits: usize,
    pub old_text_bits: usize,
    pub new_text_bits: usize,
    pub old_record_bytes: usize,
    pub new_record_bytes: usize,
    pub changed: Vec<String>,
}

/// R2010+ raw three-stream record rebuilt with replacement main/text streams.
#[derive(Debug, Clone)]
pub struct SplicedRecord {
    pub raw: Vec<u8>,
    pub handle_bits: i64,
    pub handle_start_bit: usize,
}

#[inline]
fn bit_at(data: &[u8], pos: usize) -> bool {
    data.get(pos / 8)
        .is_some_and(|b| b & (0x80 >> (pos % 8)) != 0)
}

fn is_r2010_plus(v: acadrust::DxfVersion) -> bool {
    matches!(
        v,
        acadrust::DxfVersion::AC1024 | acadrust::DxfVersion::AC1027 | acadrust::DxfVersion::AC1032
    )
}

/// MSB-first bit accumulator matching `palpa_codec` and `filer::bit_slice`.
struct BitBuilder {
    out: Vec<u8>,
    bits: usize,
}

impl BitBuilder {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            bits: 0,
        }
    }
    fn push_bit(&mut self, b: bool) {
        if self.bits % 8 == 0 {
            self.out.push(0);
        }
        if b {
            let last = self.out.len() - 1;
            self.out[last] |= 0x80 >> (self.bits % 8);
        }
        self.bits += 1;
    }
    fn push_bits_from(&mut self, src: &[u8], start_bit: usize, len: usize) -> Result<(), String> {
        if start_bit.saturating_add(len) > src.len() * 8 {
            return Err(format!(
                "比特切片越界：请求 [{start_bit}, {})，缓冲共 {} 比特",
                start_bit + len,
                src.len() * 8
            ));
        }
        for i in 0..len {
            self.push_bit(bit_at(src, start_bit + i));
        }
        Ok(())
    }
    /// `DwgBitWriter::write_raw_ushort`: `v.to_le_bytes()` via `write_bytes`.
    fn push_ushort_le(&mut self, v: u16) -> Result<(), String> {
        self.push_bits_from(&v.to_le_bytes(), 0, 16)
    }
    fn position(&self) -> usize {
        self.bits
    }
}

/// Writer's `DwgBitWriter::set_position_by_flag(size)` size words (raw ushorts).
fn push_size_words(b: &mut BitBuilder, size: usize) -> Result<(), String> {
    if size < 0x8000 {
        b.push_ushort_le(size as u16)?;
    } else if size < 0x4000_0000 {
        b.push_ushort_le(((size >> 15) & 0xFFFF) as u16)?;
        b.push_ushort_le(((size & 0x7FFF) | 0x8000) as u16)?;
    } else {
        b.push_ushort_le(((size >> 30) & 0xFFFF) as u16)?;
        b.push_ushort_le((((size >> 15) & 0x7FFF) | 0x8000) as u16)?;
        b.push_ushort_le(((size & 0x7FFF) | 0x8000) as u16)?;
    }
    Ok(())
}

/// Rebuild an R2010+ raw record with replacement main/text streams.
/// - `main` stream = `new_main` (`new_main_bits` bits) followed by the original
///   main trailing pad bits (`old_used_bits .. at.main_bits`).
/// - `new_text` = `Some((bytes, significant_bits))` for replacement text stream,
///   or `None` to copy the original text bits verbatim.
pub fn rebuild_record_streams(
    raw: &[u8],
    at: &BodyLayout,
    version: acadrust::DxfVersion,
    new_main: &[u8],
    new_main_bits: usize,
    old_used_bits: usize,
    new_text: Option<(&[u8], usize)>,
) -> Result<SplicedRecord, String> {
    if !is_r2010_plus(version) {
        return Err(format!(
            "原生位流写回要求 R2010+（AC1024/1027/1032）三流记录，当前版本 {:?}",
            version
        ));
    }
    if old_used_bits > at.main_bits || new_main_bits > new_main.len() * 8 {
        return Err(format!(
            "主数据流比特长度不合法：used {old_used_bits} / main {} / new {new_main_bits}",
            at.main_bits
        ));
    }
    let total_old_bits = raw.len() * 8;
    if at.handle_start_bit >= total_old_bits || at.handle_body_start_bit > total_old_bits {
        return Err("原记录句柄流起点超出记录缓冲".into());
    }
    let old_main_end = at.body_start_bit + at.main_bits;
    if old_main_end + at.text_bits > at.handle_start_bit || old_main_end + at.text_bits > total_old_bits {
        return Err("原记录文本流超出句柄流起点".into());
    }

    let mut b = BitBuilder::new();
    // 1. common entity prefix verbatim
    b.push_bits_from(raw, 0, at.body_start_bit)?;
    // 2. new main body bits + original main trailing pad bits
    b.push_bits_from(new_main, 0, new_main_bits)?;
    b.push_bits_from(
        raw,
        at.body_start_bit + old_used_bits,
        at.main_bits - old_used_bits,
    )?;
    // 3. text stream bits (replacement or original verbatim)
    let text_len = match new_text {
        Some((tb, tb_bits)) => {
            b.push_bits_from(tb, 0, tb_bits)?;
            tb_bits
        }
        None => {
            b.push_bits_from(raw, old_main_end, at.text_bits)?;
            at.text_bits
        }
    };
    // 4. text-size words (when text present) + text-present flag bit
    if text_len > 0 {
        push_size_words(&mut b, text_len)?;
        b.push_bit(true);
    } else {
        b.push_bit(false);
    }
    let new_handle_start = b.position();
    // 5. handle stream + original final pad bits verbatim
    b.push_bits_from(raw, at.handle_start_bit, total_old_bits - at.handle_start_bit)?;
    // 6. final byte alignment with 1-fill
    while b.position() % 8 != 0 {
        b.push_bit(true);
    }
    let raw_out = b.out;
    let handle_bits = (raw_out.len() * 8 - new_handle_start) as i64;
    Ok(SplicedRecord {
        raw: raw_out,
        handle_bits,
        handle_start_bit: new_handle_start,
    })
}

fn bits_equal(a: &[u8], a_start: usize, b: &[u8], b_start: usize, len: usize) -> bool {
    (0..len).all(|i| bit_at(a, a_start + i) == bit_at(b, b_start + i))
}

fn parse_handle(s: &str) -> Result<u64, String> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|e| format!("句柄 {s} 不是合法十六进制：{e}"))
    } else {
        t.parse::<u64>().map_err(|e| format!("句柄 {s} 不是合法数字：{e}"))
    }
}

fn version_matches(versions: &[String], version: &str) -> bool {
    versions.is_empty()
        || versions.iter().any(|v| {
            v == version
                || v.strip_prefix(version)
                    .is_some_and(|rest| rest.starts_with('v') && rest[1..].chars().all(|c| c.is_ascii_digit()))
        })
}

/// A verified schema match on a record body.
pub struct VerifiedBody<'a> {
    pub schema: &'a SchemaFile,
    pub decoded: palpa_codec::Decoded,
    pub used_main_bits: usize,
    pub uses_text: bool,
}

/// Find a schema candidate that roundtrips the body's main (and, for v9, text)
/// stream bit-exactly. Accepts both plain `1027` and tagged `1027v9` layouts.
fn schema_has_text_reader(fields: &[palpa_schema::Field]) -> bool {
    fields.iter().any(|f| {
        matches!(f.reader, palpa_schema::Reader::Sv | palpa_schema::Reader::Stu)
            || (!f.fields.is_empty() && schema_has_text_reader(&f.fields))
    })
}

pub fn verified_body_schema<'a>(
    registry: &'a Registry,
    class: &str,
    main: &[u8],
    text: &[u8],
    opts: &DecodeOptions,
) -> Result<VerifiedBody<'a>, String> {
    let version = opts.version.to_string();
    let mut first_err = None;
    let candidates = registry.candidates(class);
    // Pass 1: schemas that also consume & verify the text stream (`sv`/`stu`), if text is present.
    if !text.is_empty() {
        for schema in candidates.iter() {
            if schema.fields.is_empty() || !version_matches(&schema.versions, &version) {
                continue;
            }
            if !schema_has_text_reader(&schema.fields) {
                continue;
            }
            match roundtrip_with_text(schema, main, Some(text), opts) {
                Ok((decoded, report)) if report.equal => {
                    if report.encoded_bits <= main.len() * 8 {
                        return Ok(VerifiedBody {
                            schema,
                            decoded,
                            used_main_bits: report.encoded_bits,
                            uses_text: true,
                        });
                    }
                }
                Ok((_, report)) => {
                    first_err = Some(format!(
                        "变体 {:?} 主/文本流未逐位闭合（差异比特 {:?}）",
                        schema.variant, report.first_diff_bit
                    ));
                }
                Err(e) => first_err = Some(e.to_string()),
            }
        }
    }
    // Pass 2: main-stream bit-exact schemas (for non-text v9 bodies or pure main layouts).
    for schema in candidates {
        if schema.fields.is_empty() || !version_matches(&schema.versions, &version) {
            continue;
        }
        if schema_has_text_reader(&schema.fields) && !text.is_empty() {
            // Already tried and failed strict main+text closure in Pass 1 — do not accept main-only closure.
            continue;
        }
        if let Ok((decoded, report)) = roundtrip(schema, main, opts) {
            if report.equal {
                if report.encoded_bits <= main.len() * 8 {
                    return Ok(VerifiedBody {
                        schema,
                        decoded,
                        used_main_bits: report.encoded_bits,
                        uses_text: false,
                    });
                }
            }
        }
        if !text.is_empty() {
            match roundtrip_with_text(schema, main, Some(text), opts) {
                Ok((decoded, report)) if report.equal => {
                    if report.encoded_bits <= main.len() * 8 {
                        return Ok(VerifiedBody {
                            schema,
                            decoded,
                            used_main_bits: report.encoded_bits,
                            uses_text: true,
                        });
                    }
                }
                Ok((_, report)) => {
                    first_err = Some(format!(
                        "变体 {:?} 主/文本流未逐位闭合（差异比特 {:?}）",
                        schema.variant, report.first_diff_bit
                    ));
                }
                Err(e) => first_err = Some(e.to_string()),
            }
        } else {
            first_err = Some(format!("schema {} 未通过主数据流逐位校验", schema.class));
        }
    }
    Err(format!(
        "{class} 没有逐位验证通过的 schema（{version}），拒绝改写原生 DWG：{}",
        first_err.unwrap_or_else(|| "schema 字段为空或版本不符".into())
    ))
}

fn value_semantic_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => (*x - *y).abs() <= 1e-9_f64.max(x.abs() * 1e-12),
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Int(y)) | (Value::Int(y), Value::Float(x)) => (*x - *y as f64).abs() < 1e-9,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Bytes(x), Value::Bytes(y)) => x == y,
        (Value::Point2(x), Value::Point2(y)) => (x[0] - y[0]).abs() < 1e-7 && (x[1] - y[1]).abs() < 1e-7,
        (Value::Point3(x), Value::Point3(y)) => {
            (x[0] - y[0]).abs() < 1e-7 && (x[1] - y[1]).abs() < 1e-7 && (x[2] - y[2]).abs() < 1e-7
        }
        (Value::Text { text: tx, .. }, Value::Text { text: ty, .. }) => tx == ty,
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| value_semantic_eq(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((kx, vx), (ky, vy))| kx == ky && value_semantic_eq(vx, vy))
        }
        (Value::Handle(x), Value::Handle(y)) => x == y,
        _ => false,
    }
}

/// Patch one native `TCH_*` entity's schema fields inside `doc` (loaded from an
/// R2010+ DWG), supporting both main-stream fields and v9 `sv` text-stream
/// numeric fields. Nothing is written to disk; call [`save_dwg`] afterwards to
/// write a **new** file. Refuses unverified schemas or failed self-checks.
struct PreparedBody {
    main_bytes: Vec<u8>,
    main_bits: usize,
    text: Option<(Vec<u8>, usize)>,
    old_used_bits: usize,
    uses_text: bool,
    expect_text_bits: usize,
    changed: Vec<String>,
    schema_variant: Option<String>,
    target_values: Vec<(String, Value)>,
}

fn prepare_class_body(
    vb: &VerifiedBody,
    orig_main: &[u8],
    orig_text: &[u8],
    at: &BodyLayout,
    opts: &DecodeOptions,
    overrides: &BTreeMap<String, Value>,
    allow_no_change: bool,
) -> Result<PreparedBody, String> {
    let class = vb.schema.class.as_str();
    if overrides.is_empty() && !allow_no_change {
        return Err("覆盖字段为空，无需改写".into());
    }
    let mut fields = vb.decoded.fields.clone();
    let mut changed = Vec::new();
    for (key, val) in overrides {
        let slot = fields
            .iter_mut()
            .find(|f| &f.name == key)
            .ok_or_else(|| format!("schema {class} 中不存在字段 `{key}`，拒绝臆造写入"))?;
        if !value_semantic_eq(&slot.value, val) {
            changed.push(format!("{key}: {} → {}", short_val(&slot.value), short_val(val)));
            slot.value = val.clone();
        }
    }
    let target_values: Vec<(String, Value)> = fields.iter().map(|f| (f.name.clone(), f.value.clone())).collect();
    if changed.is_empty() {
        return Ok(PreparedBody {
            main_bytes: orig_main.to_vec(),
            main_bits: vb.used_main_bits,
            text: None,
            old_used_bits: vb.used_main_bits,
            uses_text: vb.uses_text,
            expect_text_bits: at.text_bits,
            changed,
            schema_variant: vb.schema.variant.clone(),
            target_values,
        });
    }
    let encoded = encode_fields(vb.schema, &fields, &opts).map_err(|e| format!("主数据流重编码失败：{e}"))?;
    let text_enc: Option<(Vec<u8>, usize)> = if vb.uses_text {
        let (tb, tbits) = encode_text_stream(vb.schema, &fields, orig_text, overrides, opts)
            .map_err(|e| format!("文本流重编码失败：{e}"))?;
        Some((tb, tbits))
    } else {
        None
    };
    let expect_text_bits = text_enc.as_ref().map(|(_, n)| *n).unwrap_or(at.text_bits);
    Ok(PreparedBody {
        main_bytes: encoded.bytes,
        main_bits: encoded.bits,
        text: text_enc,
        old_used_bits: vb.used_main_bits,
        uses_text: vb.uses_text,
        expect_text_bits,
        changed,
        schema_variant: vb.schema.variant.clone(),
        target_values,
    })
}

fn verify_spliced_body(
    schema: &SchemaFile,
    raw_out: &[u8],
    handle_bits: i64,
    version: acadrust::DxfVersion,
    expected_own: u64,
    prep: &PreparedBody,
) -> Result<BodyLayout, String> {
    let opts = DecodeOptions::new(crate::version_code(version));
    let at2 = layout(raw_out, handle_bits, version, true)
        .ok_or_else(|| "回填后的记录公共头无法被 acadrust 解析，已放弃提交".to_string())?;
    if at2.own_handle != expected_own {
        return Err(format!(
            "回填后自身句柄 0x{:X} != 预期 0x{:X}，已放弃提交",
            at2.own_handle, expected_own
        ));
    }
    if at2.text_bits != prep.expect_text_bits {
        return Err(format!(
            "回填后文本流比特长度 {} != 预期 {}，已放弃提交",
            at2.text_bits, prep.expect_text_bits
        ));
    }
    let main2 = main_stream(raw_out, at2);
    let text2 = text_stream(raw_out, at2);
    let decoded2 = decode_with_text(
        schema,
        &main2,
        if prep.uses_text { Some(&text2) } else { None },
        &opts,
    )
    .map_err(|e| format!("回填后解码失败：{e}"))?;
    if decoded2.fields.len() != prep.target_values.len() {
        return Err(format!("回填后字段数 {} != {}", decoded2.fields.len(), prep.target_values.len()));
    }
    for (f, (name, val)) in decoded2.fields.iter().zip(&prep.target_values) {
        if &f.name != name || !value_semantic_eq(&f.value, val) {
            return Err(format!("回填后字段 `{name}` 解码值与目标不一致，已放弃提交"));
        }
    }
    let re2 = encode_fields(schema, &decoded2.fields, &opts)
        .map_err(|e| format!("回填后重编码失败：{e}"))?;
    if re2.bits != prep.main_bits || !bits_equal(&re2.bytes, 0, &prep.main_bytes, 0, prep.main_bits) {
        return Err("回填后主数据流重编码与目标比特流不一致，已放弃提交".into());
    }
    if prep.uses_text {
        let (rt, rt_bits) = encode_text_stream(schema, &decoded2.fields, &text2, &BTreeMap::new(), &opts)
            .map_err(|e| format!("回填后文本流自编码失败：{e}"))?;
        if rt_bits != prep.expect_text_bits || !bits_equal(&rt, 0, &text2, 0, rt_bits) {
            return Err("回填后文本流自编码不闭合，已放弃提交".into());
        }
    }
    Ok(at2)
}

pub fn patch_custom_entity(
    doc: &mut CadDocument,
    handle_hex: &str,
    schema_dir: &Path,
    overrides: &BTreeMap<String, Value>,
) -> Result<PatchReport, String> {
    let want = parse_handle(handle_hex)?;
    let doc_version = doc.version;
    let mut target: Option<&mut acadrust::entities::UnknownEntity> = None;
    for ent in doc.entities_mut() {
        if let EntityType::Unknown(u) = ent {
            if u.common.handle.value() == want {
                target = Some(u);
                break;
            }
        }
    }
    let u = target.ok_or_else(|| format!("CadDocument 中找不到句柄 {handle_hex} 的原生自定义对象"))?;
    let class = u.dxf_name.clone();
    let raw = u
        .raw_dwg_data
        .clone()
        .ok_or_else(|| format!("{handle_hex} 缺少 raw_dwg_data（非 DWG 原始载入）"))?;
    let version = u.dwg_source_version.unwrap_or(doc_version);
    let handle_bits = u.dwg_handle_bits;
    if !is_r2010_plus(version) {
        return Err(format!(
            "{class} {handle_hex} 为 {:?} 记录；原生位流写回目前支持 R2010+（如 AC1027），AC1018 请走另存几何 DXF/DWG",
            version
        ));
    }
    let at = layout(&raw, handle_bits, version, true)
        .ok_or_else(|| format!("{class} {handle_hex} 公共头布局解析失败"))?;
    if at.own_handle != want {
        return Err(format!(
            "{class} {handle_hex} 内部句柄 0x{:X} 与对象句柄不一致，拒绝改写",
            at.own_handle
        ));
    }
    let main = main_stream(&raw, at);
    let orig_text = text_stream(&raw, at);
    let registry = Registry::load_dir(schema_dir).map_err(|e| format!("加载 schema 失败：{e}"))?;
    let opts = DecodeOptions::new(crate::version_code(version));
    let vb = verified_body_schema(&registry, &class, &main, &orig_text, &opts)?;
    let prep = prepare_class_body(&vb, &main, &orig_text, &at, &opts, overrides, false)?;
    let schema_file = vb.schema;
    if prep.changed.is_empty() {
        return Ok(PatchReport {
            handle: handle_hex.to_string(),
            class,
            schema_variant: prep.schema_variant,
            old_main_bits: at.main_bits,
            new_main_bits: at.main_bits,
            old_text_bits: at.text_bits,
            new_text_bits: at.text_bits,
            old_record_bytes: raw.len(),
            new_record_bytes: raw.len(),
            changed: prep.changed,
        });
    }
    let rebuilt = rebuild_record_streams(
        &raw,
        &at,
        version,
        &prep.main_bytes,
        prep.main_bits,
        prep.old_used_bits,
        prep.text.as_ref().map(|(b, n)| (b.as_slice(), *n)),
    )?;
    let at2 = verify_spliced_body(schema_file, &rebuilt.raw, rebuilt.handle_bits, version, at.own_handle, &prep)?;
    let new_rec_len = rebuilt.raw.len();
    u.raw_dwg_data = Some(rebuilt.raw);
    u.dwg_handle_bits = rebuilt.handle_bits;
    Ok(PatchReport {
        handle: handle_hex.to_string(),
        class,
        schema_variant: prep.schema_variant,
        old_main_bits: at.main_bits,
        new_main_bits: at2.main_bits,
        old_text_bits: at.text_bits,
        new_text_bits: at2.text_bits,
        old_record_bytes: raw.len(),
        new_record_bytes: new_rec_len,
        changed: prep.changed,
    })
}

/// Re-encode a record's handle stream relative to a new `own_handle` (so all
/// offset-coded handles 6/8/A/C resolve to the exact same absolute targets).
/// References to `old_layer_handle` inside the common-entity handle area are
/// rewritten to `new_layer_handle` when given. Self-references to `old_own_handle`
/// are retargeted to `new_own_handle`.
/// Returns `(bytes, significant_bits, expected_refs)`.
fn reencode_handle_stream(
    raw: &[u8],
    at: &BodyLayout,
    handle_bits: i64,
    version: acadrust::DxfVersion,
    new_own_handle: u64,
    new_layer_handle: Option<u64>,
    old_layer_handle: u64,
    owner_remap: Option<(u64, u64)>,
) -> Result<(Vec<u8>, usize, Vec<(u64, acadrust::io::dwg::DwgReferenceType)>), String> {
    use acadrust::io::dwg::dwg_stream_readers::bit_reader::DwgBitReader;
    use acadrust::io::dwg::dwg_stream_writers::bit_writer::DwgBitWriter;
    use acadrust::io::dwg::DwgVersion;
    let dwg_ver = DwgVersion::from_dxf_version(version).map_err(|e| format!("未知 DWG 版本 {version:?}: {e}"))?;
    let shared: std::sync::Arc<[u8]> = std::sync::Arc::from(raw.to_vec());
    let mut hr = DwgBitReader::from_shared(shared, dwg_ver, version);
    hr.set_position_in_bits(at.handle_start_bit as i64);
    let mut hw = DwgBitWriter::new(dwg_ver, version);
    let old_own = at.own_handle;
    let total_h = (handle_bits.max(0) as usize).min(raw.len() * 8 - at.handle_start_bit);
    let mut remaining = total_h;
    let mut expected_refs = Vec::new();
    while remaining >= 8 {
        let before_pos = hr.position_in_bits();
        let mut ref_type = acadrust::io::dwg::DwgReferenceType::SoftPointer;
        let target = hr.read_handle_reference(old_own, &mut ref_type);
        let after_pos = hr.position_in_bits();
        let consumed = (after_pos - before_pos).max(0) as usize;
        if consumed == 0 || consumed > remaining {
            break;
        }
        let mut t = if target == old_own { new_own_handle } else { target };
        let is_common_area = before_pos < at.handle_body_start_bit as i64;
        if let Some(nl) = new_layer_handle {
            if is_common_area && t == old_layer_handle && old_layer_handle != 0 {
                t = nl;
            }
        }
        if let Some((oo, no)) = owner_remap {
            if is_common_area && t == oo && oo != 0 {
                t = no;
            }
        }
        hw.write_handle(ref_type, t);
        expected_refs.push((t, ref_type));
        remaining -= consumed;
    }
    let h_bits = hw.position_in_bits() as usize;
    let h_bytes = hw.into_bytes();
    Ok((h_bytes, h_bits, expected_refs))
}

/// Verify that reading the handle stream of `raw` at `handle_start_bit` with
/// reference base `own_handle` yields exactly `expected_refs` in order.
fn verify_handle_stream_refs(
    raw: &[u8],
    handle_start_bit: usize,
    handle_bits: i64,
    own_handle: u64,
    version: acadrust::DxfVersion,
    expected_refs: &[(u64, acadrust::io::dwg::DwgReferenceType)],
) -> Result<(), String> {
    use acadrust::io::dwg::dwg_stream_readers::bit_reader::DwgBitReader;
    use acadrust::io::dwg::DwgVersion;
    let dwg_ver = DwgVersion::from_dxf_version(version).map_err(|e| format!("版本无效: {e}"))?;
    let shared: std::sync::Arc<[u8]> = std::sync::Arc::from(raw.to_vec());
    let mut hr = DwgBitReader::from_shared(shared, dwg_ver, version);
    hr.set_position_in_bits(handle_start_bit as i64);
    let mut remaining = (handle_bits.max(0) as usize).min(raw.len() * 8 - handle_start_bit);
    let mut got = Vec::new();
    while remaining >= 8 {
        let before = hr.position_in_bits();
        let mut rt = acadrust::io::dwg::DwgReferenceType::SoftPointer;
        let t = hr.read_handle_reference(own_handle, &mut rt);
        let after = hr.position_in_bits();
        let c = (after - before).max(0) as usize;
        if c == 0 || c > remaining {
            break;
        }
        got.push((t, rt));
        remaining -= c;
    }
    if got.len() != expected_refs.len() {
        return Err(format!("句柄流重编码后引用数 {} != 预期 {}", got.len(), expected_refs.len()));
    }
    for (i, ((gt, grt), (et, ert))) in got.iter().zip(expected_refs).enumerate() {
        if gt != et || grt != ert {
            return Err(format!("句柄流第 {i} 项重编码不匹配：({gt:#X}, {grt:?}) != ({et:#X}, {ert:?})"));
        }
    }
    Ok(())
}

/// Result of cloning one native `TCH_*` custom entity to a new handle.
#[derive(Debug, Clone)]
pub struct CloneReport {
    pub new_handle_hex: String,
    pub new_handle: u64,
    pub class: String,
    pub template_handle: String,
    pub layer: String,
    pub native_patched: bool,
    pub changed: Vec<String>,
}

/// Clone a native `TCH_*` entity record from the **same document** onto a new
/// handle, remap its own handle and handle-stream deltas, optionally apply
/// schema field overrides (with full pre-commit self-verification) and place it
/// on `target_layer` (or template's layer) in the template's owner block record
/// (model space for model-space templates). Never writes to disk by itself.
pub fn clone_custom_entity(
    doc: &mut CadDocument,
    template_handle_hex: &str,
    schema_dir: &Path,
    overrides: &BTreeMap<String, Value>,
    target_layer: Option<&str>,
) -> Result<CloneReport, String> {
    use acadrust::io::dwg::dwg_stream_readers::bit_reader::DwgBitReader;
    use acadrust::io::dwg::dwg_stream_readers::object_reader::DwgObjectReader;
    use acadrust::io::dwg::dwg_stream_writers::bit_writer::DwgBitWriter;
    use acadrust::io::dwg::DwgVersion;

    let tpl_val = parse_handle(template_handle_hex)?;
    let template = doc
        .entities()
        .find(|e| e.common().handle.value() == tpl_val)
        .cloned()
        .ok_or_else(|| format!("找不到模板实体 {template_handle_hex}"))?;
    let EntityType::Unknown(tu) = template else {
        return Err(format!("模板 {template_handle_hex} 不是原生自定义对象（TCH_*）"));
    };
    let version = tu.dwg_source_version.unwrap_or(doc.version);
    if version != doc.version {
        return Err(format!(
            "模板记录版本 {:?} 与文档版本 {:?} 不一致，拒绝跨版本克隆",
            version, doc.version
        ));
    }
    if !is_r2010_plus(version) {
        return Err("原生克隆要求 R2010+（AC1024/1027/1032）文档".into());
    }
    let raw = tu
        .raw_dwg_data
        .clone()
        .ok_or_else(|| "模板实体缺少 raw_dwg_data".to_string())?;
    let handle_bits = tu.dwg_handle_bits;
    let at = layout(&raw, handle_bits, version, true).ok_or_else(|| "模板公共头布局解析失败".to_string())?;
    let class = tu.dxf_name.clone();
    let old_own = at.own_handle;

    // Locate type_code end and own_handle span in the main stream prefix.
    let dwg_ver = DwgVersion::from_dxf_version(version).map_err(|e| format!("版本无效: {e}"))?;
    let shared: std::sync::Arc<[u8]> = std::sync::Arc::from(raw.clone());
    let mut tr = DwgBitReader::from_shared(shared.clone(), dwg_ver, version);
    let _tc = tr.read_object_type();
    let data_start_bit = tr.position_in_bits().max(0) as usize;
    tr.set_position_in_bits(data_start_bit as i64);
    let own_in_stream = tr.read_handle();
    let own_h_end = tr.position_in_bits().max(0) as usize;
    if own_in_stream != old_own || own_h_end > at.body_start_bit {
        return Err(format!(
            "main 流头部句柄 0x{own_in_stream:X} 与 layout 句柄 0x{old_own:X} 不一致，拒绝克隆"
        ));
    }

    // Read layer_handle via official common entity reader.
    let objects = DwgObjectReader::new(Vec::new(), version, Default::default()).map_err(|e| format!("{e}"))?;
    let (tc2, mut mreader) = objects.read_raw_record(&raw, handle_bits).map_err(|e| format!("{e}"))?;
    let ecd = objects.read_common_entity_data(&mut mreader, tc2);
    let old_layer_handle = ecd.layer_handle;

    // Prepare class-body patch first (if overrides given and non-trivial).
    let main0 = main_stream(&raw, at);
    let text0 = text_stream(&raw, at);
    let registry = Registry::load_dir(schema_dir).map_err(|e| format!("加载 schema 失败：{e}"))?;
    let opts = DecodeOptions::new(crate::version_code(version));
    let vb0 = verified_body_schema(&registry, &class, &main0, &text0, &opts)?;
    let prep = prepare_class_body(&vb0, &main0, &text0, &at, &opts, overrides, true)?;
    let schema_file = vb0.schema;
    let native_patched = !prep.changed.is_empty();

    // Resolve target layer handle in document tables.
    let layer_name = target_layer
        .map(|s| s.to_string())
        .unwrap_or_else(|| tu.common.layer.clone());
    if !layer_name.is_empty() {
        ensure_layer(doc, &layer_name, None);
    }
    let new_layer_handle: Option<u64> = doc
        .layers
        .get(&layer_name)
        .and_then(|l| if l.handle.is_null() { None } else { Some(l.handle.value()) })
        .or(Some(old_layer_handle));

    // Allocate new handle up-front so own_handle is embedded everywhere consistently.
    let new_own = doc.allocate_handle().value();
    if new_own == 0 || new_own == old_own {
        return Err("分配新句柄失败或与模板冲突".into());
    }

    // Encode new own_handle into a fresh bit writer (absolute handle form).
    let mut own_w = DwgBitWriter::new(dwg_ver, version);
    own_w.write_handle(acadrust::io::dwg::DwgReferenceType::SoftPointer, new_own);
    let own_new_bits = own_w.position_in_bits() as usize;
    let own_new_bytes = own_w.into_bytes();

    // Place the new native instance in model space (never inside a template's block definition).
    let ms_owner = doc.header.model_space_block_handle;
    let owner_remap = if ms_owner.is_null() {
        None
    } else {
        Some((tu.common.owner_handle.value(), ms_owner.value()))
    };
    let (hs_bytes, hs_bits, expected_refs) = reencode_handle_stream(
        &raw,
        &at,
        handle_bits,
        version,
        new_own,
        new_layer_handle.filter(|_| !layer_name.is_empty()),
        old_layer_handle,
        owner_remap,
    )?;

    // Assemble full three-stream payload.
    let mut b = BitBuilder::new();
    b.push_bits_from(&raw, 0, data_start_bit)?; // type_code
    b.push_bits_from(&own_new_bytes, 0, own_new_bits)?; // new own handle
    b.push_bits_from(&raw, own_h_end, at.body_start_bit - own_h_end)?; // rest of common entity main prefix

    // Class main bits: if prep.changed empty and main copied verbatim from class start, use prep.main_bytes[0..main_bits]
    // plus original main tail pad (`at.main_bits - prep.old_used_bits`).
    b.push_bits_from(&prep.main_bytes, 0, prep.main_bits)?;
    b.push_bits_from(
        &raw,
        at.body_start_bit + prep.old_used_bits,
        at.main_bits.saturating_sub(prep.old_used_bits),
    )?;
    let expected_main_bits_total = prep.main_bits + at.main_bits.saturating_sub(prep.old_used_bits);

    let old_main_end = at.body_start_bit + at.main_bits;
    let text_len = match &prep.text {
        Some((tb, tb_bits)) => {
            b.push_bits_from(tb, 0, *tb_bits)?;
            *tb_bits
        }
        None => {
            b.push_bits_from(&raw, old_main_end, at.text_bits)?;
            at.text_bits
        }
    };
    if text_len > 0 {
        push_size_words(&mut b, text_len)?;
        b.push_bit(true);
    } else {
        b.push_bit(false);
    }
    let new_handle_start = b.position();
    b.push_bits_from(&hs_bytes, 0, hs_bits)?;
    while b.position() % 8 != 0 {
        b.push_bit(true);
    }
    let raw_out = b.out;
    let new_handle_bits = (raw_out.len() * 8 - new_handle_start) as i64;

    // Pre-commit verification: full layout + own handle + class field values + handle refs.
    let at_new = verify_spliced_body(schema_file, &raw_out, new_handle_bits, version, new_own, &prep)?;
    if at_new.main_bits != expected_main_bits_total {
        return Err(format!(
            "克隆后 main 流总长 {} != 预期 {expected_main_bits_total}，已放弃提交",
            at_new.main_bits
        ));
    }
    verify_handle_stream_refs(&raw_out, at_new.handle_start_bit, new_handle_bits, new_own, version, &expected_refs)?;

    // Commit to document: update cloned UnknownEntity metadata and push to model space.
    let mut nu = tu;
    nu.common.handle = Handle::new(new_own);
    nu.common.layer = layer_name.clone();
    nu.common.layer_handle = new_layer_handle.map(Handle::new);
    if !ms_owner.is_null() {
        nu.common.owner_handle = ms_owner;
    }
    nu.dwg_source_version = Some(version);
    nu.dwg_handle_bits = new_handle_bits;
    nu.raw_dwg_data = Some(raw_out);
    let added = doc
        .add_entity(EntityType::Unknown(nu))
        .map_err(|e| format!("add_entity 原生克隆失败：{e}"))?;
    if added.value() != new_own {
        return Err(format!("add_entity 返回句柄 {:#X} != 预分配 {new_own:#X}", added.value()));
    }

    Ok(CloneReport {
        new_handle_hex: format!("0x{new_own:X}"),
        new_handle: new_own,
        class,
        template_handle: template_handle_hex.to_string(),
        layer: layer_name,
        native_patched: native_patched || overrides.is_empty(),
        changed: prep.changed,
    })
}

/// Read one decoded schema field's native `palpa_codec::Value` from an existing
/// native custom entity in `doc` (e.g. `blob_raw`, `pt138`, `o6_pt1`).
pub fn read_entity_field_value(
    doc: &CadDocument,
    handle_hex: &str,
    schema_dir: &Path,
    field_key: &str,
) -> Result<Value, String> {
    let want = parse_handle(handle_hex)?;
    let (raw, hbits, ver, class) = doc
        .entities()
        .find_map(|e| match e {
            EntityType::Unknown(u) if u.common.handle.value() == want => {
                u.raw_dwg_data.as_ref().map(|r| {
                    (r.clone(), u.dwg_handle_bits, u.dwg_source_version.unwrap_or(doc.version), u.dxf_name.clone())
                })
            }
            _ => None,
        })
        .ok_or_else(|| format!("找不到原生自定义对象 {handle_hex}"))?;
    let at = layout(&raw, hbits, ver, true).ok_or_else(|| "布局解析失败".to_string())?;
    let m = main_stream(&raw, at);
    let t = text_stream(&raw, at);
    let reg = Registry::load_dir(schema_dir).map_err(|e| format!("{e}"))?;
    let opts = DecodeOptions::new(crate::version_code(ver));
    let vb = verified_body_schema(&reg, &class, &m, &t, &opts)?;
    vb.decoded
        .field(field_key)
        .cloned()
        .ok_or_else(|| format!("对象 {handle_hex} 解码结果中没有字段 `{field_key}`"))
}

/// Find native `EntityType::Unknown` template handles of `class` in `doc`
/// (sorted by handle, most recent/last first optional — returns ascending).
pub fn find_native_templates(doc: &CadDocument, class: &str, max: usize) -> Vec<String> {
    let mut hs: Vec<u64> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Unknown(u) if u.dxf_name == class && u.raw_dwg_data.is_some() => {
                Some(u.common.handle.value())
            }
            _ => None,
        })
        .collect();
    hs.sort_unstable();
    hs.dedup();
    // Prefer model-space owned templates first for cleaner local coordinates.
    let ms = doc.header.model_space_block_handle.value();
    let is_ms_owned: std::collections::HashSet<u64> = doc
        .block_records
        .iter()
        .filter(|br| br.handle.value() == ms || br.name.eq_ignore_ascii_case("*Model_Space"))
        .flat_map(|br| br.entity_handles.iter().map(|h| h.value()))
        .collect();
    hs.sort_by_key(|h| if is_ms_owned.contains(h) { 0u8 } else { 1u8 });
    hs.truncate(max);
    hs.into_iter().map(|h| format!("0x{h:X}")).collect()
}

/// Apply a point transform `(x, y) -> (nx, ny)` to standard native `Line` and
/// `LwPolyline` entities in `doc` selected by handle values. Returns count changed.
pub fn transform_native_geometry(
    doc: &mut CadDocument,
    handles: &[u64],
    f: &dyn Fn(f64, f64) -> Option<(f64, f64)>,
) -> usize {
    if handles.is_empty() {
        return 0;
    }
    let hset: std::collections::HashSet<u64> = handles.iter().copied().collect();
    let mut n = 0;
    for ent in doc.entities_mut() {
        let ch = ent.common().handle.value();
        if !hset.contains(&ch) {
            continue;
        }
        match ent {
            EntityType::Line(l) => {
                if let Some((x1, y1)) = f(l.start.x, l.start.y) {
                    l.start.x = x1;
                    l.start.y = y1;
                }
                if let Some((x2, y2)) = f(l.end.x, l.end.y) {
                    l.end.x = x2;
                    l.end.y = y2;
                }
                n += 1;
            }
            EntityType::LwPolyline(pl) => {
                for v in &mut pl.vertices {
                    if let Some((nx, ny)) = f(v.location.x, v.location.y) {
                        v.location.x = nx;
                        v.location.y = ny;
                    }
                }
                n += 1;
            }
            EntityType::Text(t) => {
                let (x0, y0) = (t.insertion_point.x, t.insertion_point.y);
                if let Some((nx, ny)) = f(x0, y0) {
                    t.insertion_point.x = nx;
                    t.insertion_point.y = ny;
                    if let Some(ap) = &mut t.alignment_point {
                        let (ax, ay) = f(ap.x, ap.y).unwrap_or((ap.x, ap.y));
                        ap.x = ax;
                        ap.y = ay;
                    }
                    n += 1;
                }
            }
            EntityType::Circle(c) => {
                if let Some((nx, ny)) = f(c.center.x, c.center.y) {
                    c.center.x = nx;
                    c.center.y = ny;
                    n += 1;
                }
            }
            EntityType::Arc(a) => {
                if let Some((nx, ny)) = f(a.center.x, a.center.y) {
                    a.center.x = nx;
                    a.center.y = ny;
                    n += 1;
                }
            }
            EntityType::Ellipse(e) => {
                if let Some((nx, ny)) = f(e.center.x, e.center.y) {
                    e.center.x = nx;
                    e.center.y = ny;
                    n += 1;
                }
            }
            EntityType::MText(m) => {
                if let Some((nx, ny)) = f(m.insertion_point.x, m.insertion_point.y) {
                    m.insertion_point.x = nx;
                    m.insertion_point.y = ny;
                    n += 1;
                }
            }
            EntityType::Point(p) => {
                if let Some((nx, ny)) = f(p.location.x, p.location.y) {
                    p.location.x = nx;
                    p.location.y = ny;
                    n += 1;
                }
            }
            EntityType::Insert(i) => {
                if let Some((nx, ny)) = f(i.insert_point.x, i.insert_point.y) {
                    i.insert_point.x = nx;
                    i.insert_point.y = ny;
                    n += 1;
                }
            }
            _ => {}
        }
    }
    n
}

fn short_val(v: &Value) -> String {
    match v {
        Value::Float(f) => format!("{f:.3}"),
        Value::Int(i) => i.to_string(),
        Value::Bytes(b) => format!("<{}B>", b.len()),
        Value::Point2(p) => format!("({:.1},{:.1})", p[0], p[1]),
        Value::Point3(p) => format!("({:.1},{:.1},{:.1})", p[0], p[1], p[2]),
        other => format!("{other:?}"),
    }
}

/// Write `doc` to a **new** DWG path (the GUI never passes the source path).
pub fn save_dwg(doc: &CadDocument, path: &Path) -> Result<(), String> {
    DwgWriter::write_to_file(path, doc).map_err(|e| format!("写出 DWG {} 失败：{e}", path.display()))
}

/// Read a DWG into acadrust `CadDocument` (for keeping an editable native copy).
pub fn load_doc(path: &Path) -> Result<CadDocument, String> {
    let mut r = DwgReader::from_file(path).map_err(|e| format!("打开 {} 失败：{e}", path.display()))?;
    r.read().map_err(|e| format!("解析 {} 失败：{e}", path.display()))
}

/// Ensure a layer exists in `doc` with a non-null handle and optional ACI color.
pub fn ensure_layer(doc: &mut CadDocument, name: &str, aci: Option<u8>) {
    if doc.layers.get(name).is_some() {
        if let Some(c) = aci {
            if let Some(existing) = doc.layers.get_mut(name) {
                existing.color = Color::Index(c);
            }
        }
        let needs_handle = doc.layers.get(name).is_some_and(|l| l.handle.is_null());
        if needs_handle {
            let h = doc.allocate_handle();
            if let Some(existing) = doc.layers.get_mut(name) {
                existing.handle = h;
            }
        }
        return;
    }
    let mut layer = Layer::new(name);
    layer.handle = doc.allocate_handle();
    if let Some(c) = aci {
        layer.color = Color::Index(c);
    }
    let _ = doc.layers.add(layer);
}

/// Add model-space LINE segments to `doc`, returning their handles.
fn layer_handle_of(doc: &CadDocument, layer: &str) -> Option<Handle> {
    doc.layers.get(layer).and_then(|l| if l.handle.is_null() { None } else { Some(l.handle) })
}

pub fn add_lines(doc: &mut CadDocument, layer: &str, segs: &[([f64; 2], [f64; 2])]) -> Vec<u64> {
    ensure_layer(doc, layer, None);
    let lh = layer_handle_of(doc, layer);
    let mut out = Vec::new();
    for (a, b) in segs {
        let mut l = acadrust::Line::from_coords(a[0], a[1], 0.0, b[0], b[1], 0.0);
        l.common.layer = layer.to_string();
        l.common.layer_handle = lh;
        if let Ok(h) = doc.add_entity(EntityType::Line(l)) {
            out.push(h.value());
        }
    }
    out
}

/// Add model-space CIRCLEs `(cx, cy, r)` to `doc`, returning their handles.
pub fn add_circles(doc: &mut CadDocument, layer: &str, circles: &[(f64, f64, f64)]) -> Vec<u64> {
    ensure_layer(doc, layer, None);
    let lh = layer_handle_of(doc, layer);
    let mut out = Vec::new();
    for (x, y, r) in circles {
        let mut c = acadrust::Circle::new();
        c.common.layer = layer.to_string();
        c.common.layer_handle = lh;
        c.center = Vector3::new(*x, *y, 0.0);
        c.radius = *r;
        if let Ok(h) = doc.add_entity(EntityType::Circle(c)) {
            out.push(h.value());
        }
    }
    out
}

/// Add model-space TEXT entities `(x, y, height, value)` on `layer`, returning handles.
pub fn add_texts(doc: &mut CadDocument, layer: &str, items: &[(f64, f64, f64, &str)]) -> Vec<u64> {
    ensure_layer(doc, layer, None);
    let lh = layer_handle_of(doc, layer);
    let mut out = Vec::new();
    for &(x, y, h, text) in items {
        let mut t = acadrust::Text::new();
        t.common.layer = layer.to_string();
        t.common.layer_handle = lh;
        t.value = text.to_string();
        t.insertion_point = Vector3::new(x, y, 0.0);
        t.alignment_point = Some(Vector3::new(x, y, 0.0));
        t.height = h;
        t.style = "Standard".to_string();
        if let Ok(hd) = doc.add_entity(EntityType::Text(t)) {
            out.push(hd.value());
        }
    }
    out
}

/// Add rotated model-space TEXT entities `(x, y, height, rotation_rad, value)`.
pub fn add_rotated_texts(
    doc: &mut CadDocument,
    layer: &str,
    items: &[(f64, f64, f64, f64, &str)],
) -> Vec<u64> {
    ensure_layer(doc, layer, None);
    let lh = layer_handle_of(doc, layer);
    let mut out = Vec::new();
    for &(x, y, h, rot, text) in items {
        let mut t = acadrust::Text::new();
        t.common.layer = layer.to_string();
        t.common.layer_handle = lh;
        t.value = text.to_string();
        t.insertion_point = Vector3::new(x, y, 0.0);
        t.height = h;
        t.rotation = rot;
        t.style = "Standard".to_string();
        if let Ok(hd) = doc.add_entity(EntityType::Text(t)) {
            out.push(hd.value());
        }
    }
    out
}

/// Add model-space TEXT entities centered horizontally & vertically at `(cx, cy)`.
pub fn add_centered_texts(doc: &mut CadDocument, layer: &str, items: &[(f64, f64, f64, &str)]) -> Vec<u64> {
    use acadrust::entities::{TextHorizontalAlignment, TextVerticalAlignment};
    ensure_layer(doc, layer, None);
    let lh = layer_handle_of(doc, layer);
    let mut out = Vec::new();
    for &(x, y, h, text) in items {
        let mut t = acadrust::Text::new();
        t.common.layer = layer.to_string();
        t.common.layer_handle = lh;
        t.value = text.to_string();
        t.insertion_point = Vector3::new(x, y, 0.0);
        t.alignment_point = Some(Vector3::new(x, y, 0.0));
        t.horizontal_alignment = TextHorizontalAlignment::Center;
        t.vertical_alignment = TextVerticalAlignment::Middle;
        t.height = h;
        t.style = "Standard".to_string();
        if let Ok(hd) = doc.add_entity(EntityType::Text(t)) {
            out.push(hd.value());
        }
    }
    out
}

/// Rewrite `value` of standard TEXT entities in `doc` whose insertion point is
/// within `tol` mm of `(x, y)`. Returns count updated.
pub fn update_texts_near(doc: &mut CadDocument, x: f64, y: f64, new_text: &str, tol: f64) -> usize {
    let mut n = 0;
    for ent in doc.entities_mut() {
        if let EntityType::Text(t) = ent {
            let d = (t.insertion_point.x - x).hypot(t.insertion_point.y - y);
            if d <= tol {
                t.value = new_text.to_string();
                n += 1;
            }
        }
    }
    n
}

/// Rewrite `value` of a standard TEXT entity by numeric handle (for 重排轴号 / 标高改值).
pub fn set_text_value_by_handle(doc: &mut CadDocument, handle: u64, new_text: &str) -> bool {
    patch_native_text(doc, handle, Some(new_text), None, None, None)
}

/// Edit a native TEXT or MTEXT record in place: content, height, rotation (radians)
/// and insertion point. Only the `Some(..)` parts are touched.
pub fn patch_native_text(
    doc: &mut CadDocument,
    handle: u64,
    value: Option<&str>,
    height: Option<f64>,
    rotation: Option<f64>,
    insert: Option<(f64, f64)>,
) -> bool {
    let h = Handle::new(handle);
    for ent in doc.entities_mut() {
        match ent {
            EntityType::Text(t) if t.common.handle == h => {
                if let Some(v) = value {
                    t.value = v.to_string();
                }
                if let Some(ht) = height {
                    t.height = ht;
                }
                if let Some(r) = rotation {
                    t.rotation = r;
                }
                if let Some((x, y)) = insert {
                    t.insertion_point.x = x;
                    t.insertion_point.y = y;
                    if let Some(ap) = &mut t.alignment_point {
                        ap.x = x;
                        ap.y = y;
                    }
                }
                return true;
            }
            EntityType::MText(m) if m.common.handle == h => {
                if let Some(v) = value {
                    m.value = v.to_string();
                }
                if let Some(ht) = height {
                    m.height = ht;
                }
                if let Some(r) = rotation {
                    m.rotation = r;
                }
                if let Some((x, y)) = insert {
                    m.insertion_point.x = x;
                    m.insertion_point.y = y;
                }
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Re-anchor a native TEXT (to Left/Baseline) or MTEXT (to BottomLeft) at `(x, y)`
/// with no alignment point — used by 调字基点 (TTextChangeAlign).
pub fn patch_native_text_align(doc: &mut CadDocument, handle: u64, x: f64, y: f64, is_mtext: bool) -> bool {
    use acadrust::entities::{AttachmentPoint, TextHorizontalAlignment, TextVerticalAlignment};
    let h = Handle::new(handle);
    for ent in doc.entities_mut() {
        match ent {
            EntityType::Text(t) if t.common.handle == h && !is_mtext => {
                t.insertion_point.x = x;
                t.insertion_point.y = y;
                t.alignment_point = None;
                t.horizontal_alignment = TextHorizontalAlignment::Left;
                t.vertical_alignment = TextVerticalAlignment::Baseline;
                return true;
            }
            EntityType::MText(m) if m.common.handle == h && is_mtext => {
                m.insertion_point.x = x;
                m.insertion_point.y = y;
                m.attachment_point = AttachmentPoint::BottomLeft;
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Add model-space MTEXT entities `(x, y, height, value)` on `layer`, returning handles.
pub fn add_mtexts(doc: &mut CadDocument, layer: &str, items: &[(f64, f64, f64, &str)]) -> Vec<u64> {
    ensure_layer(doc, layer, None);
    let lh = layer_handle_of(doc, layer);
    let mut out = Vec::new();
    for &(x, y, h, text) in items {
        let mut m = acadrust::MText::new();
        m.common.layer = layer.to_string();
        m.common.layer_handle = lh;
        m.value = text.to_string();
        m.insertion_point = Vector3::new(x, y, 0.0);
        m.height = h;
        m.style = "Standard".to_string();
        if let Ok(hd) = doc.add_entity(EntityType::MText(Box::new(m))) {
            out.push(hd.value());
        }
    }
    out
}

/// Set the explicit lineweight (1/100 mm) of entities by handle; returns count changed.
pub fn set_native_lineweight(doc: &mut CadDocument, handles: &[u64], mm100: i16) -> usize {
    use acadrust::LineWeight;
    let hs: std::collections::HashSet<Handle> = handles.iter().map(|h| Handle::new(*h)).collect();
    let mut n = 0;
    for ent in doc.entities_mut() {
        let h = ent.common().handle;
        if hs.contains(&h) {
            ent.common_mut().line_weight = LineWeight::Value(mm100.clamp(0, 211));
            n += 1;
        }
    }
    n
}

/// Overwrite both endpoints of a native LINE entity by handle.
pub fn set_native_line_points(doc: &mut CadDocument, handle: u64, a: (f64, f64), b: (f64, f64)) -> bool {
    let h = Handle::new(handle);
    for ent in doc.entities_mut() {
        if let EntityType::Line(l) = ent {
            if l.common.handle == h {
                l.start.x = a.0;
                l.start.y = a.1;
                l.end.x = b.0;
                l.end.y = b.1;
                return true;
            }
        }
    }
    false
}

/// Remove every entity on `layer` (by name) from `doc`; returns removed count.
pub fn remove_native_entities_on_layer(doc: &mut CadDocument, layer: &str) -> usize {
    let hs: Vec<Handle> = doc
        .entities()
        .filter(|e| e.common().layer == layer)
        .map(|e| e.common().handle)
        .collect();
    let n = hs.len();
    if n > 0 {
        doc.remove_entities(hs);
    }
    n
}

/// Remove entities by handle from `doc` (unlists from block records too).
pub fn remove_entities(doc: &mut CadDocument, handles: &[u64]) {
    if handles.is_empty() {
        return;
    }
    let hs: Vec<Handle> = handles.iter().map(|h| Handle::new(*h)).collect();
    doc.remove_entities(hs);
}

/// Remove a native custom entity itself (for「删除选中构件」).
pub fn remove_native_entity(doc: &mut CadDocument, handle_hex: &str) -> bool {
    match parse_handle(handle_hex) {
        Ok(v) => doc.remove_entity(Handle::new(v)).is_some(),
        Err(_) => false,
    }
}

/// Workspace root (for locating sample DWGs in tests and default UI fixtures).
pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filer::{bodies, Body};
    use crate::wallgeom::{from_blob, set_wall_faces_height};

    fn sample_paths() -> (PathBuf, PathBuf) {
        let root = workspace_root();
        (
            root.join("out/exp_space/t1-src.dwg"),
            root.join("out/exp_space/space-base.dwg"),
        )
    }

    fn schema_dir() -> PathBuf {
        workspace_root().join("schema/classes")
    }

    fn value_p2(v: Option<&palpa_codec::Value>) -> Option<[f64; 2]> {
        match v {
            Some(Value::Point2(p)) => Some(*p),
            _ => None,
        }
    }

    fn body_main_equal(a: &Body, b: &Body) -> bool {
        a.at.main_bits == b.at.main_bits
            && a.at.text_bits == b.at.text_bits
            && bits_equal(&a.main, 0, &b.main, 0, a.at.main_bits)
            && bits_equal(&a.text, 0, &b.text, 0, a.at.text_bits)
    }

    #[test]
    fn unchanged_rebuild_is_byte_for_byte_identical_on_standard_and_v9_samples() {
        let (std_path, v9_path) = sample_paths();
        if !std_path.exists() || !v9_path.exists() {
            eprintln!("sample DWGs absent; skipping");
            return;
        }
        let reg = Registry::load_dir(&schema_dir()).unwrap();

        for (path, min_expected) in [(&std_path, 250usize), (&v9_path, 100usize)] {
            let doc = load_doc(path).unwrap();
            let version = doc.version;
            let vcode = crate::version_code(version);
            let mut checked = 0usize;
            for ent in doc.entities() {
                let EntityType::Unknown(u) = ent else { continue };
                if !crate::is_tch_name(&u.dxf_name) {
                    continue;
                }
                let (Some(raw), Some(v)) = (u.raw_dwg_data.as_deref(), u.dwg_source_version) else {
                    continue;
                };
                let Some(at) = layout(raw, u.dwg_handle_bits, v, true) else { continue };
                let main = main_stream(raw, at);
                let text = text_stream(raw, at);
                let opts = DecodeOptions::new(vcode);
                let Ok(vb) = verified_body_schema(&reg, &u.dxf_name, &main, &text, &opts) else {
                    continue;
                };
                let encoded = encode_fields(vb.schema, &vb.decoded.fields, &opts).unwrap();
                let text_enc = if vb.uses_text {
                    encode_text_stream(vb.schema, &vb.decoded.fields, &text, &BTreeMap::new(), &opts).ok()
                } else {
                    None
                };
                let rb = rebuild_record_streams(
                    raw,
                    &at,
                    version,
                    &encoded.bytes,
                    encoded.bits,
                    vb.used_main_bits,
                    text_enc.as_ref().map(|(b, n)| (b.as_slice(), *n)),
                )
                .unwrap();
                assert_eq!(
                    rb.raw, raw,
                    "{} handle 0x{:X} unchanged rebuild must equal original bytes (uses_text={})",
                    u.dxf_name,
                    u.common.handle.value(),
                    vb.uses_text
                );
                assert_eq!(rb.handle_bits, u.dwg_handle_bits, "handle_bits must be identical");
                checked += 1;
            }
            assert!(
                checked >= min_expected,
                "expected at least {min_expected} verified TCH entities in {}, got {checked}",
                path.display()
            );
            eprintln!("{}: {checked} records byte-identical (incl. v9 text streams)", path.display());
        }
    }

    #[test]
    fn native_patch_save_reopen_preserves_untouched_and_applies_edits() {
        let (w_path, o_path) = sample_paths();
        if !w_path.exists() || !o_path.exists() {
            eprintln!("sample DWGs absent; skipping");
            return;
        }
        let sdir = schema_dir();
        let opts = DecodeOptions::new(1027);
        let reg = Registry::load_dir(&sdir).unwrap();

        // ── 1. Walls + columns + native geometry add/remove on t1-src.dwg ──
        {
            let bodies_before: Vec<Body> = bodies(&w_path, None).unwrap();
            let wall_bs = bodies(&w_path, Some("TCH_WALL")).unwrap();
            let target = wall_bs
                .iter()
                .find(|b| b.handle == "0x10211E")
                .unwrap_or(&wall_bs[0]);
            let blob_in = {
                let vb = verified_body_schema(&reg, "TCH_WALL", &target.main, &target.text, &opts).unwrap();
                match vb.decoded.field("blob_raw") {
                    Some(Value::Bytes(b)) => b.clone(),
                    _ => panic!("blob_raw missing"),
                }
            };
            let new_blob = set_wall_faces_height(&blob_in, [130.0, 110.0], 3600.0).unwrap();
            let mut wov = BTreeMap::new();
            wov.insert("blob_raw".to_string(), Value::Bytes(new_blob));

            let mut doc = load_doc(&w_path).unwrap();
            let rep = patch_custom_entity(&mut doc, &target.handle, &sdir, &wov).unwrap();
            assert_eq!(rep.old_main_bits, rep.new_main_bits);

            let cols = bodies(&w_path, Some("TCH_COLUMN")).unwrap();
            let c = &cols[0];
            let vb = verified_body_schema(&reg, "TCH_COLUMN", &c.main, &c.text, &opts).unwrap();
            let mut cov = BTreeMap::new();
            cov.insert("d1d0".to_string(), Value::Float(4200.0));
            let mut pts: Vec<(String, [f64; 2])> = Vec::new();
            for f in &vb.decoded.fields {
                if f.name.starts_with('o') && f.name.contains("_pt") {
                    if let Some(p) = value_p2(Some(&f.value)) {
                        pts.push((f.name.clone(), p));
                    }
                }
            }
            assert!(!pts.is_empty());
            let xs: Vec<f64> = pts.iter().map(|(_, p)| p[0]).collect();
            let ys: Vec<f64> = pts.iter().map(|(_, p)| p[1]).collect();
            let cx = (xs.iter().cloned().fold(f64::MIN, f64::max) + xs.iter().cloned().fold(f64::MAX, f64::min)) / 2.0;
            let cy = (ys.iter().cloned().fold(f64::MIN, f64::max) + ys.iter().cloned().fold(f64::MAX, f64::min)) / 2.0;
            for (name, p) in &pts {
                cov.insert(name.clone(), Value::Point2([cx + (p[0] - cx) * 1.4, cy + (p[1] - cy) * 1.4]));
            }
            patch_custom_entity(&mut doc, &c.handle, &sdir, &cov).unwrap();

            ensure_layer(&mut doc, "PALPA_TEST", Some(5));
            let added = add_lines(&mut doc, "PALPA_TEST", &[([0.0, 0.0], [1000.0, 0.0])]);
            assert_eq!(added.len(), 1);
            assert!(doc.remove_entity(Handle::new(added[0])).is_some());
            let added2 = add_lines(&mut doc, "PALPA_TEST", &[([0.0, 0.0], [1000.0, 0.0])]);

            let out = std::env::temp_dir().join(format!("palpa-wb-test-{}-walls.dwg", std::process::id()));
            save_dwg(&doc, &out).unwrap();
            let doc2 = load_doc(&out).unwrap();

            let after = bodies(&out, None).unwrap();
            assert_eq!(after.len(), bodies_before.len(), "TCH record count must not change");

            let mut changed_set = std::collections::HashSet::new();
            changed_set.insert(target.handle.clone());
            changed_set.insert(c.handle.clone());
            for ab in &after {
                if let Some(ob) = bodies_before.iter().find(|b| b.handle == ab.handle && b.class == ab.class) {
                    if !changed_set.contains(&ab.handle) {
                        assert!(body_main_equal(ob, ab), "untouched {} {} changed!", ab.class, ab.handle);
                    }
                }
            }

            let w_after = after.iter().find(|b| b.handle == target.handle).unwrap();
            let vbw = verified_body_schema(&reg, "TCH_WALL", &w_after.main, &w_after.text, &opts).unwrap();
            let blob_after = match vbw.decoded.field("blob_raw") {
                Some(Value::Bytes(b)) => b.clone(),
                _ => panic!("blob_raw missing after"),
            };
            let wg = from_blob(&blob_after).unwrap();
            assert!((wg.height - 3600.0).abs() < 1e-6);
            assert_eq!(wg.faces, [130.0, 110.0]);

            let ca = after.iter().find(|b| b.handle == c.handle).unwrap();
            let vbc = verified_body_schema(&reg, "TCH_COLUMN", &ca.main, &ca.text, &opts).unwrap();
            assert_eq!(vbc.decoded.field("d1d0").and_then(|v| v.as_f64()), Some(4200.0));
            for (name, _) in &pts {
                assert!(vbc.decoded.field(name).is_some());
            }

            let test_lines: Vec<_> = doc2
                .entities()
                .filter(|e| matches!(e, EntityType::Line(l) if l.common.layer == "PALPA_TEST"))
                .collect();
            assert_eq!(test_lines.len(), 1, "one remaining PALPA_TEST line expected");
            assert!(doc2.get_entity(Handle::new(added[0])).is_none());
            assert!(doc2.get_entity(Handle::new(added2[0])).is_some());
            let _ = std::fs::remove_file(&out);
        }

        // ── 2. v9 TCH_OPENING (sv text-stream numbers) on space-base.dwg (41 openings) ──
        {
            let obodies = bodies(&o_path, Some("TCH_OPENING")).unwrap();
            assert!(obodies.len() >= 10);
            let all_before = bodies(&o_path, None).unwrap();
            let target = obodies[0].handle.clone();
            let mut doc = load_doc(&o_path).unwrap();
            let mut ov = BTreeMap::new();
            ov.insert("d150".to_string(), Value::Float(1250.0)); // width
            ov.insert("d160".to_string(), Value::Float(2150.0)); // height
            ov.insert("d158".to_string(), Value::Float(350.0)); // sill
            ov.insert("u174".to_string(), Value::Int(1)); // kind
            {
                let vb = verified_body_schema(&reg, "TCH_OPENING", &obodies[0].main, &obodies[0].text, &opts).unwrap();
                if let Some(palpa_codec::Value::Point3(p)) = vb.decoded.field("pt138") {
                    ov.insert("pt138".to_string(), Value::Point3([p[0], p[1], 350.0]));
                }
            }
            let rep = patch_custom_entity(&mut doc, &target, &sdir, &ov).unwrap();
            assert!(rep.changed.len() >= 4, "expected >=4 changed fields, got {}", rep.changed.len());

            let out = std::env::temp_dir().join(format!("palpa-wb-test-{}-v9open.dwg", std::process::id()));
            save_dwg(&doc, &out).unwrap();
            let after_all = bodies(&out, None).unwrap();
            assert_eq!(after_all.len(), all_before.len());

            for ab in &after_all {
                if ab.handle == target && ab.class == "TCH_OPENING" {
                    let vb = verified_body_schema(&reg, "TCH_OPENING", &ab.main, &ab.text, &opts).unwrap();
                    assert_eq!(vb.decoded.field("d150").and_then(|v| v.as_f64()), Some(1250.0));
                    assert_eq!(vb.decoded.field("d160").and_then(|v| v.as_f64()), Some(2150.0));
                    assert_eq!(vb.decoded.field("d158").and_then(|v| v.as_f64()), Some(350.0));
                    assert_eq!(vb.decoded.field("u174").and_then(|v| v.as_i64()), Some(1));
                } else if let Some(orig) = all_before.iter().find(|b| b.handle == ab.handle && b.class == ab.class) {
                    assert!(body_main_equal(orig, ab), "untouched body {} changed main or text stream", ab.handle);
                }
            }
            let _ = std::fs::remove_file(&out);
        }
    }
}


#[cfg(test)]
mod clone_tests {
    use super::*;
    use crate::wallgeom;

    #[test]
    fn clone_native_wall_and_column_to_new_handles_survives_disk_roundtrip() {
        let ws = workspace_root();
        let src = ws.join("out/exp_space/t1-src.dwg");
        if !src.exists() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("palpa-clone-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let in_dwg = tmp.join("in.dwg");
        std::fs::copy(&src, &in_dwg).unwrap();

        let bodies0 = crate::filer::bodies(&in_dwg, None).unwrap();
        let wall_body = bodies0.iter().find(|b| b.class == "TCH_WALL").expect("wall body");
        let col_body = bodies0.iter().find(|b| b.class == "TCH_COLUMN").expect("column body");

        let mut doc = load_doc(&in_dwg).unwrap();
        let schema_dir = ws.join("schema/classes");
        let reg = Registry::load_dir(&schema_dir).unwrap();
        let opts = DecodeOptions::new(crate::version_code(doc.version));

        // Template wall override: shift axis by (+1200, +800) and set height 3456.
        let vb0 = verified_body_schema(&reg, "TCH_WALL", &wall_body.main, &wall_body.text, &opts).unwrap();
        let blob0 = match vb0.decoded.field("blob_raw") {
            Some(Value::Bytes(b)) => b.clone(),
            _ => panic!("wall blob missing"),
        };
        let g0 = wallgeom::from_blob(&blob0).unwrap();
        let ns = (g0.start[0] + 1200.0, g0.start[1] + 800.0);
        let ne = (g0.end[0] + 1200.0, g0.end[1] + 800.0);
        let nblob = wallgeom::set_wall_axis_height(&blob0, ns, ne, 3456.0).unwrap();
        let mut ov_w = BTreeMap::new();
        ov_w.insert("blob_raw".to_string(), Value::Bytes(nblob));

        let rw = clone_custom_entity(
            &mut doc,
            &wall_body.handle,
            &schema_dir,
            &ov_w,
            Some("PALPA_NEW_TCH"),
        )
        .expect("clone native wall must succeed");
        assert_ne!(rw.new_handle_hex.to_uppercase(), wall_body.handle.to_uppercase());
        assert!(rw.native_patched);

        let mut ov_c = BTreeMap::new();
        ov_c.insert("d1d0".to_string(), Value::Float(4123.0));
        let rc = clone_custom_entity(
            &mut doc,
            &col_body.handle,
            &schema_dir,
            &ov_c,
            None,
        )
        .expect("clone native column must succeed");
        assert_ne!(rc.new_handle, rw.new_handle);

        // Write to disk and reload from disk — real file verification.
        let out_dwg = tmp.join("out.dwg");
        save_dwg(&doc, &out_dwg).unwrap();
        let bodies_after = crate::filer::bodies(&out_dwg, None).unwrap();
        assert_eq!(
            bodies_after.len(),
            bodies0.len() + 2,
            "native TCH body count must grow by exactly 2 on disk"
        );

        // Template body unchanged bit-for-bit on disk.
        let tpl_after = bodies_after
            .iter()
            .find(|b| b.handle.eq_ignore_ascii_case(&wall_body.handle))
            .expect("template still present");
        assert_eq!(tpl_after.main, wall_body.main, "template main unchanged");
        assert_eq!(tpl_after.text, wall_body.text, "template text unchanged");

        // Find new bodies in disk filer dump: they must carry TCH_WALL / TCH_COLUMN class names.
        let nw = bodies_after
            .iter()
            .find(|b| b.handle.parse::<u64>().ok() == Some(rw.new_handle) || {
                u64::from_str_radix(b.handle.trim_start_matches("0x"), 16).ok() == Some(rw.new_handle)
            })
            .expect("new wall body present on disk by handle");
        assert_eq!(nw.class, "TCH_WALL", "cloned entity must be native TCH_WALL class on disk");
        let vbw = verified_body_schema(&reg, "TCH_WALL", &nw.main, &nw.text, &opts).unwrap();
        let blob_w = match vbw.decoded.field("blob_raw") {
            Some(Value::Bytes(b)) => b.clone(),
            _ => panic!("new wall blob"),
        };
        let gw = wallgeom::from_blob(&blob_w).unwrap();
        assert!((gw.height - 3456.0).abs() < 1e-6);
        assert!((gw.start[0] - ns.0).abs() < 1e-6 && (gw.start[1] - ns.1).abs() < 1e-6);

        let nc = bodies_after
            .iter()
            .find(|b| u64::from_str_radix(b.handle.trim_start_matches("0x"), 16).ok() == Some(rc.new_handle))
            .expect("new column body on disk");
        assert_eq!(nc.class, "TCH_COLUMN");

        // Reload with acadrust and check model-space block record membership + layer handle resolution.
        let doc2 = load_doc(&out_dwg).unwrap();
        let e_w = doc2.get_entity(Handle::new(rw.new_handle)).expect("reloaded new entity in doc");
        let EntityType::Unknown(uw) = e_w else { panic!("reloaded must be Unknown custom entity") };
        assert_eq!(uw.dxf_name, "TCH_WALL");
        assert_eq!(uw.common.layer, "PALPA_NEW_TCH", "new layer handle resolved from remapped handle stream");
        let in_ms = doc2
            .block_records
            .iter()
            .find(|br| br.name.eq_ignore_ascii_case("*Model_Space"))
            .map(|br| br.entity_handles.iter().any(|h| h.value() == rw.new_handle))
            .unwrap_or(false);
        assert!(in_ms, "new native entity must be listed in model space entity_handles");
        assert_eq!(uw.common.owner_handle.value(), doc2.header.model_space_block_handle.value());
        // Column also in model space.
        let in_ms_c = doc2
            .block_records
            .iter()
            .find(|br| br.name.eq_ignore_ascii_case("*Model_Space"))
            .map(|br| br.entity_handles.iter().any(|h| h.value() == rc.new_handle))
            .unwrap_or(false);
        assert!(in_ms_c, "cloned column must also be in model space");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod text_and_space_tests {
    use super::*;

    #[test]
    fn standard_tch_text_decodes_text_str_and_patches_text_content_on_disk() {
        let ws = workspace_root();
        let src_real = ws.join("out/exp_space/t1-src.dwg");
        if !src_real.exists() { return; }
        let tmp = std::env::temp_dir().join(format!("palpa-text-write-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let src = tmp.join("src.dwg");
        std::fs::copy(&src_real, &src).unwrap();

        let reg = Registry::load_dir(&ws.join("schema/classes")).unwrap();
        let b0 = crate::filer::bodies(&src, None).unwrap();
        let texts: Vec<_> = b0.iter().filter(|b| b.class == "TCH_TEXT").collect();
        assert_eq!(texts.len(), 30, "t1-src has 30 TCH_TEXT bodies");
        let opts = DecodeOptions::new(1027);

        let mut contents = Vec::new();
        for t in &texts {
            let vb = verified_body_schema(&reg, "TCH_TEXT", &t.main, &t.text, &opts).unwrap();
            assert_eq!(vb.schema.variant.as_deref(), Some("textstr"), "must pick text-complete schema");
            assert!(vb.uses_text);
            let s = vb.decoded.field("text_str").and_then(|v| match v {
                Value::Text { text, .. } => Some(text.clone()),
                _ => None,
            }).unwrap_or_default();
            assert!(!s.is_empty(), "decoded non-empty text content");
            contents.push(s);
        }
        assert!(contents.iter().any(|s| s == "玄关") && contents.iter().any(|s| s == "卧室"),
            "expected Chinese room labels decoded, got {contents:?}");

        // Patch the first TCH_TEXT's text_str and save/reload from disk.
        let mut doc = load_doc(&src).unwrap();
        let target_handle = texts[0].handle.clone();
        let new_label = "入户花园TEST";
        let mut ov = BTreeMap::new();
        ov.insert("text_str".to_string(), Value::Text { text: new_label.to_string(), raw: Vec::new() });
        let rep = patch_custom_entity(&mut doc, &target_handle, &ws.join("schema/classes"), &ov)
            .expect("native text_str patch must pass self-verification");
        assert!(!rep.changed.is_empty());

        let out_dwg = tmp.join("out.dwg");
        save_dwg(&doc, &out_dwg).unwrap();
        let b_after = crate::filer::bodies(&out_dwg, None).unwrap();
        assert_eq!(b_after.len(), b0.len(), "entity body count unchanged");
        for orig_b in &b0 {
            let new_b = b_after.iter().find(|x| x.handle == orig_b.handle).unwrap();
            if orig_b.handle == target_handle {
                assert_eq!(new_b.class, "TCH_TEXT");
                let vb = verified_body_schema(&reg, "TCH_TEXT", &new_b.main, &new_b.text, &opts).unwrap();
                let got_s = match vb.decoded.field("text_str") {
                    Some(Value::Text { text, .. }) => text.clone(),
                    other => panic!("text_str after save: {other:?}"),
                };
                assert_eq!(got_s, new_label, "native TCH_TEXT text_str persisted on disk!");
                let ix = vb.decoded.field("insert_x").and_then(|v| v.as_f64());
                assert_eq!(ix, orig_pos_x(&reg, orig_b, &opts), "insert_x unchanged");
            } else {
                assert!(new_b.main == orig_b.main && new_b.text == orig_b.text, "untouched text record bitstreams unchanged");
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn orig_pos_x(reg: &Registry, b: &crate::filer::Body, opts: &DecodeOptions) -> Option<f64> {
        let vb = verified_body_schema(reg, "TCH_TEXT", &b.main, &b.text, opts).ok()?;
        vb.decoded.field("insert_x").and_then(|v| v.as_f64())
    }

    #[test]
    fn v9_tch_space_14_rooms_decode_polygons_and_rename_room_name_on_disk() {
        let ws = workspace_root();
        let real = ws.join("out/exp_space/space-base.dwg");
        if !real.exists() { return; }
        let tmp = std::env::temp_dir().join(format!("palpa-space-write-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let src = tmp.join("src.dwg");
        std::fs::copy(&real, &src).unwrap();

        let reg = Registry::load_dir(&ws.join("schema/classes")).unwrap();
        let b0 = crate::filer::bodies(&src, None).unwrap();
        let spaces: Vec<_> = b0.iter().filter(|b| b.class == "TCH_SPACE").collect();
        assert_eq!(spaces.len(), 14, "space-base has 14 TCH_SPACE bodies");
        let opts = DecodeOptions::new(1027);

        let mut names = Vec::new();
        for sp in &spaces {
            let vb = verified_body_schema(&reg, "TCH_SPACE", &sp.main, &sp.text, &opts)
                .expect("v9 TCH_SPACE must verify bit-exact main+text");
            assert_eq!(vb.schema.variant.as_deref(), Some("v9"));
            let name = match vb.decoded.field("s158") {
                Some(Value::Text { text, .. }) => text.clone(),
                _ => String::new(),
            };
            names.push(name);
            // Boundary polygon pts extraction & shoelace area check.
            let poly = vb.decoded.field("poly1b0");
            let pts = extract_poly_pts(poly);
            assert!(pts.len() >= 3, "room polygon has >=3 vertices");
            let area_m2 = shoelace_mm2(&pts).abs() / 1e6;
            assert!(area_m2 > 0.5, "room area > 0.5 m², got {area_m2}");
        }
        assert!(names.iter().any(|n| n == "餐厅") && names.iter().any(|n| n == "厨房"),
            "decoded real Chinese room names: {names:?}");

        // Rename a room's native s158 (room name) and persist to disk.
        let pick_idx = names.iter().position(|n| n == "储藏").unwrap_or(0);
        let target_h = spaces[pick_idx].handle.clone();
        let new_room_name = "储藏间";
        let mut ov = BTreeMap::new();
        ov.insert("s158".to_string(), Value::Text { text: new_room_name.to_string(), raw: Vec::new() });
        let mut doc = load_doc(&src).unwrap();
        let rep = patch_custom_entity(&mut doc, &target_h, &ws.join("schema/classes"), &ov)
            .expect("native room name s158 patch must pass self-verification");
        assert!(rep.new_text_bits != rep.old_text_bits || !rep.changed.is_empty());

        let out_dwg = tmp.join("out.dwg");
        save_dwg(&doc, &out_dwg).unwrap();
        let b_after = crate::filer::bodies(&out_dwg, None).unwrap();
        assert_eq!(b_after.len(), b0.len());
        for orig_b in &b0 {
            let new_b = b_after.iter().find(|x| x.handle == orig_b.handle).unwrap();
            if orig_b.handle == target_h {
                let vb = verified_body_schema(&reg, "TCH_SPACE", &new_b.main, &new_b.text, &opts).unwrap();
                let got = match vb.decoded.field("s158") {
                    Some(Value::Text { text, .. }) => text.clone(),
                    _ => String::new(),
                };
                assert_eq!(got, new_room_name, "room name persisted in native TCH_SPACE on disk");
            } else {
                assert!(new_b.main == orig_b.main && new_b.text == orig_b.text, "untouched room bitstreams unchanged");
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn kv<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
        if let Value::Object(pairs) = v {
            pairs.iter().find(|(k, _)| k == key).map(|(_, val)| val)
        } else {
            None
        }
    }

    fn extract_poly_pts(v: Option<&Value>) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let Some(v) = v else { return out; };
        let Some(pts_val) = kv(v, "pts") else { return out; };
        let Value::Array(items) = pts_val else { return out; };
        for it in items {
            if let Some(Value::Point2(p)) = kv(it, "xy") {
                out.push((p[0], p[1]));
            }
        }
        out
    }

    fn shoelace_mm2(pts: &[(f64, f64)]) -> f64 {
        let n = pts.len();
        if n < 3 { return 0.0; }
        let mut a = 0.0;
        for i in 0..n {
            let (x1, y1) = pts[i];
            let (x2, y2) = pts[(i + 1) % n];
            a += x1 * y2 - x2 * y1;
        }
        a / 2.0
    }
}

