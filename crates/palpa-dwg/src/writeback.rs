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
pub fn verified_body_schema<'a>(
    registry: &'a Registry,
    class: &str,
    main: &[u8],
    text: &[u8],
    opts: &DecodeOptions,
) -> Result<VerifiedBody<'a>, String> {
    let version = opts.version.to_string();
    let mut first_err = None;
    for schema in registry.candidates(class) {
        if schema.fields.is_empty() || !version_matches(&schema.versions, &version) {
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
pub fn patch_custom_entity(
    doc: &mut CadDocument,
    handle_hex: &str,
    schema_dir: &Path,
    overrides: &BTreeMap<String, Value>,
) -> Result<PatchReport, String> {
    if overrides.is_empty() {
        return Err("覆盖字段为空，无需改写".into());
    }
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
    if changed.is_empty() {
        // Idempotent no-op: leave the original record bytes untouched.
        return Ok(PatchReport {
            handle: handle_hex.to_string(),
            class,
            schema_variant: vb.schema.variant.clone(),
            old_main_bits: at.main_bits,
            new_main_bits: at.main_bits,
            old_text_bits: at.text_bits,
            new_text_bits: at.text_bits,
            old_record_bytes: raw.len(),
            new_record_bytes: raw.len(),
            changed,
        });
    }

    let encoded = encode_fields(vb.schema, &fields, &opts).map_err(|e| format!("主数据流重编码失败：{e}"))?;
    let text_enc: Option<(Vec<u8>, usize)> = if vb.uses_text {
        let (tb, tbits) = encode_text_stream(vb.schema, &fields, &orig_text, overrides, &opts)
            .map_err(|e| format!("文本流重编码失败：{e}"))?;
        Some((tb, tbits))
    } else {
        None
    };
    let rebuilt = rebuild_record_streams(
        &raw,
        &at,
        version,
        &encoded.bytes,
        encoded.bits,
        vb.used_main_bits,
        text_enc.as_ref().map(|(b, n)| (b.as_slice(), *n)),
    )?;
    let new_bytes = rebuilt.raw.len();

    // Self-verify the rebuilt record BEFORE touching `CadDocument`.
    let at2 = layout(&rebuilt.raw, rebuilt.handle_bits, version, true)
        .ok_or_else(|| "回填后的记录公共头无法被 acadrust 解析，已放弃提交".to_string())?;
    if at2.own_handle != at.own_handle {
        return Err("回填后自身句柄变化，已放弃提交".into());
    }
    let expect_text_bits = text_enc.as_ref().map(|(_, n)| *n).unwrap_or(at.text_bits);
    if at2.text_bits != expect_text_bits {
        return Err(format!(
            "回填后文本流比特长度 {} != 预期 {expect_text_bits}，已放弃提交",
            at2.text_bits
        ));
    }
    let main2 = main_stream(&rebuilt.raw, at2);
    let text2 = text_stream(&rebuilt.raw, at2);
    let decoded2 = decode_with_text(
        vb.schema,
        &main2,
        if vb.uses_text { Some(&text2) } else { None },
        &opts,
    )
    .map_err(|e| format!("回填后解码失败：{e}"))?;
    if decoded2.fields.len() != fields.len() {
        return Err(format!("回填后字段数 {} != {}", decoded2.fields.len(), fields.len()));
    }
    for (a, b) in fields.iter().zip(&decoded2.fields) {
        if a.name != b.name || !value_semantic_eq(&a.value, &b.value) {
            return Err(format!(
                "回填后字段 `{}` 解码值与目标不一致，已放弃提交",
                a.name
            ));
        }
    }
    let re2 = encode_fields(vb.schema, &decoded2.fields, &opts)
        .map_err(|e| format!("回填后重编码失败：{e}"))?;
    if re2.bits != encoded.bits || !bits_equal(&re2.bytes, 0, &encoded.bytes, 0, encoded.bits) {
        return Err("回填后主数据流重编码与目标比特流不一致，已放弃提交".into());
    }
    if vb.uses_text {
        let (rt, rt_bits) = encode_text_stream(vb.schema, &decoded2.fields, &text2, &BTreeMap::new(), &opts)
            .map_err(|e| format!("回填后文本流自编码失败：{e}"))?;
        if rt_bits != expect_text_bits || !bits_equal(&rt, 0, &text2, 0, rt_bits) {
            return Err("回填后文本流自编码不闭合，已放弃提交".into());
        }
    }

    u.raw_dwg_data = Some(rebuilt.raw);
    u.dwg_handle_bits = rebuilt.handle_bits;
    Ok(PatchReport {
        handle: handle_hex.to_string(),
        class,
        schema_variant: vb.schema.variant.clone(),
        old_main_bits: at.main_bits,
        new_main_bits: at2.main_bits,
        old_text_bits: at.text_bits,
        new_text_bits: at2.text_bits,
        old_record_bytes: raw.len(),
        new_record_bytes: new_bytes,
        changed,
    })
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
pub fn add_lines(doc: &mut CadDocument, layer: &str, segs: &[([f64; 2], [f64; 2])]) -> Vec<u64> {
    let mut out = Vec::new();
    for (a, b) in segs {
        let mut l = acadrust::Line::from_coords(a[0], a[1], 0.0, b[0], b[1], 0.0);
        l.common.layer = layer.to_string();
        if let Ok(h) = doc.add_entity(EntityType::Line(l)) {
            out.push(h.value());
        }
    }
    out
}

/// Add model-space CIRCLEs `(cx, cy, r)` to `doc`, returning their handles.
pub fn add_circles(doc: &mut CadDocument, layer: &str, circles: &[(f64, f64, f64)]) -> Vec<u64> {
    let mut out = Vec::new();
    for (x, y, r) in circles {
        let mut c = acadrust::Circle::new();
        c.common.layer = layer.to_string();
        c.center = Vector3::new(*x, *y, 0.0);
        c.radius = *r;
        if let Ok(h) = doc.add_entity(EntityType::Circle(c)) {
            out.push(h.value());
        }
    }
    out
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
