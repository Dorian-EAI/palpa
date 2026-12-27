//! DWG-side probe: find custom-class records (Tianzheng `TDb*` / `TCH_*` etc.)
//! in a drawing through acadrust's lossless unknown-object preservation.
//!
//! acadrust keeps unrecognised classes as `UnknownEntity` / `ObjectType::Unknown`
//! with `raw_dwg_data` = the record's raw object-stream bytes (the exact buffer
//! `dwgOutFields` wrote, after record framing). That blob is the input for
//! schema-driven decoding. We do not claim the blob layout beyond that.

pub mod filer;
pub mod native;
pub mod wallgeom;
pub mod writeback;

use acadrust::objects::ObjectType;
use acadrust::{CadDocument, DwgReader, EntityType};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Debug, Clone, Serialize)]
pub struct ClassInfo {
    pub dxf_name: String,
    pub cpp_name: String,
    pub app_name: String,
    pub class_number: i16,
    pub is_entity: bool,
    pub instance_count: i32,
    pub proxy_flags: u16,
    pub is_tch: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Record {
    pub kind: &'static str,
    pub name: String,
    pub cpp_name: Option<String>,
    pub handle: String,
    pub owner: Option<String>,
    pub layer: Option<String>,
    pub dwg_type_code: i16,
    pub is_tch: bool,
    pub payload_len: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload_file: Option<String>,
    #[serde(skip_serializing)]
    pub payload: Vec<u8>,
}

impl Record {
    pub fn to_json(&self, with_prefix: bool) -> serde_json::Value {
        let mut v = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
        if with_prefix {
            let n = self.payload.len().min(24);
            let prefix: String = self.payload[..n]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            if let Some(obj) = v.as_object_mut() {
                obj.insert("payload_prefix_hex".into(), prefix.into());
            }
        }
        v
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Scan {
    pub path: String,
    pub file_version: String,
    pub version_code: i32,
    pub class_total: usize,
    pub classes: Vec<ClassInfo>,
    pub app_ids: Vec<String>,
    pub entity_total: usize,
    pub unknown_entities: usize,
    pub object_total: usize,
    pub unknown_objects: usize,
    pub tch_counts: BTreeMap<String, usize>,
    pub records: Vec<Record>,
}

/// Name heuristic for objects belonging to Tianzheng / TArch.
/// This only steers triage; the class table is the authority for what is present.
pub fn is_tch_name(name: &str) -> bool {
    let n = name.trim();
    let lower = n.to_ascii_lowercase();
    n.starts_with("TDb")
        || n.starts_with("TCH_")
        || n.starts_with("Tch")
        || lower.starts_with("tarch")
        || lower.contains("tianzheng")
        || lower.contains("tangent")
        || lower.starts_with("tdb")
}

pub fn version_code(version: acadrust::DxfVersion) -> i32 {
    let s = format!("{version:?}");
    s.trim_start_matches("AC").parse().unwrap_or(0)
}

pub fn scan(path: &Path) -> Result<Scan> {
    let mut reader = DwgReader::from_file(path)?;
    let doc: CadDocument = reader.read()?;

    let class_by_dxf: BTreeMap<String, ClassInfo> = doc
        .classes
        .iter()
        .map(|c| {
            let is_tch = is_tch_name(&c.dxf_name)
                || is_tch_name(&c.cpp_class_name)
                || is_tch_name(&c.application_name);
            (
                c.dxf_name.clone(),
                ClassInfo {
                    dxf_name: c.dxf_name.clone(),
                    cpp_name: c.cpp_class_name.clone(),
                    app_name: c.application_name.clone(),
                    class_number: c.class_number,
                    is_entity: c.is_an_entity,
                    instance_count: c.instance_count,
                    proxy_flags: c.proxy_flags.0,
                    is_tch,
                },
            )
        })
        .collect();
    let mut classes: Vec<ClassInfo> = class_by_dxf.values().cloned().collect();
    classes.sort_by_key(|c| c.class_number);

    let app_ids: Vec<String> = doc.app_ids.iter().map(|a| a.name.clone()).collect();

    let mut records = Vec::new();
    let mut tch_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut entity_total = 0usize;
    let mut unknown_entities = 0usize;

    for ent in doc.entities() {
        entity_total += 1;
        if let EntityType::Unknown(u) = ent {
            unknown_entities += 1;
            let name = u.dxf_name.clone();
            let is_tch = is_tch_name(&name);
            let payload = u.raw_dwg_data.clone().unwrap_or_default();
            if is_tch {
                *tch_counts.entry(name.clone()).or_insert(0) += 1;
            }
            let cpp_name = class_by_dxf.get(&name).map(|c| c.cpp_name.clone());
            records.push(Record {
                kind: "entity",
                name,
                cpp_name,
                handle: format!("0x{:X}", u.common.handle.value()),
                owner: None,
                layer: Some(u.common.layer.clone()),
                dwg_type_code: u.dwg_type_code,
                is_tch,
                payload_len: payload.len(),
                payload_file: None,
                payload,
            });
        }
    }

    let object_total = doc.objects.len();
    let mut unknown_objects = 0usize;
    for obj in doc.objects.values() {
        if let ObjectType::Unknown {
            type_name,
            handle,
            owner,
            raw_dwg_data,
            ..
        } = obj
        {
            unknown_objects += 1;
            let name = type_name.clone();
            let is_tch = is_tch_name(&name);
            let payload = raw_dwg_data.clone().unwrap_or_default();
            if is_tch {
                *tch_counts.entry(name.clone()).or_insert(0) += 1;
            }
            let cpp_name = class_by_dxf.get(&name).map(|c| c.cpp_name.clone());
            records.push(Record {
                kind: "object",
                name,
                cpp_name,
                handle: format!("0x{:X}", handle.value()),
                owner: Some(format!("0x{:X}", owner.value())),
                layer: None,
                dwg_type_code: 0,
                is_tch,
                payload_len: payload.len(),
                payload_file: None,
                payload,
            });
        }
    }

    Ok(Scan {
        path: path.display().to_string(),
        file_version: format!("{:?}", doc.version),
        version_code: version_code(doc.version),
        class_total: classes.len(),
        classes,
        app_ids,
        entity_total,
        unknown_entities,
        object_total,
        unknown_objects,
        tch_counts,
        records,
    })
}

impl Scan {
    pub fn tch_records(&self) -> impl Iterator<Item = &Record> {
        self.records.iter().filter(|r| r.is_tch)
    }

    pub fn to_json(&self, include_records: bool, with_prefix: bool) -> serde_json::Value {
        let classes: Vec<serde_json::Value> = self
            .classes
            .iter()
            .map(|c| serde_json::to_value(c).unwrap_or(serde_json::Value::Null))
            .collect();
        let mut v = serde_json::json!({
            "path": self.path,
            "file_version": self.file_version,
            "version_code": self.version_code,
            "class_total": self.class_total,
            "classes": classes,
            "app_ids": self.app_ids,
            "entity_total": self.entity_total,
            "unknown_entities": self.unknown_entities,
            "object_total": self.object_total,
            "unknown_objects": self.unknown_objects,
            "tch_counts": self.tch_counts,
        });
        if include_records {
            let recs: Vec<serde_json::Value> = self
                .tch_records()
                .map(|r| r.to_json(with_prefix))
                .collect();
            v["tch_records"] = serde_json::Value::Array(recs);
        }
        v
    }
}

#[derive(Debug, Serialize)]
pub struct ExtractManifest {
    pub source: String,
    pub out_dir: String,
    pub files: Vec<ExtractEntry>,
}

#[derive(Debug, Serialize)]
pub struct ExtractEntry {
    pub class: String,
    pub handle: String,
    pub kind: &'static str,
    pub payload_len: usize,
    pub file: String,
}

/// Write every TCH_* (or `class_filter`-matching) record payload to
/// `<out_dir>/<class>/<handle>.bin` plus `manifest.json`. Returns the manifest.
pub fn extract(scan: &Scan, out_dir: &Path, class_filter: Option<&str>) -> Result<ExtractManifest> {
    fs::create_dir_all(out_dir)?;
    let mut files = Vec::new();
    for r in scan.records.iter().filter(|r| {
        if let Some(c) = class_filter {
            r.name.eq_ignore_ascii_case(c)
        } else {
            r.is_tch
        }
    }) {
        if r.payload.is_empty() {
            continue;
        }
        let class_dir: PathBuf = out_dir.join(sanitize(&r.name));
        fs::create_dir_all(&class_dir)?;
        let handle = r.handle.trim_start_matches("0x");
        let file_name = format!("{handle}.bin");
        let path = class_dir.join(&file_name);
        fs::write(&path, &r.payload)?;
        files.push(ExtractEntry {
            class: r.name.clone(),
            handle: r.handle.clone(),
            kind: r.kind,
            payload_len: r.payload.len(),
            file: path.display().to_string(),
        });
    }
    let manifest = ExtractManifest {
        source: scan.path.clone(),
        out_dir: out_dir.display().to_string(),
        files,
    };
    fs::write(
        out_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    Ok(manifest)
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_tch_names() {
        assert!(is_tch_name("TDbWall"));
        assert!(is_tch_name("TDbOpening"));
        assert!(is_tch_name("TCH_TEXT"));
        assert!(is_tch_name("TArch"));
        assert!(!is_tch_name("LINE"));
        assert!(!is_tch_name("AcDbWall"));
    }
}
