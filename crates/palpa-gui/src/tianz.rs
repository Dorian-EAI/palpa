//! Tianzheng objects for the GUI.
//!
//! CADCraft's editor knows AutoCAD entities; it has no idea that `TCH_WALL`
//! exists. This module produces the other half: every `TCH_*` record decoded
//! through its schema, with the verification result and a placement anchor, so
//! the panel can list them and jump the canvas to one.

use palpa_codec::{roundtrip, DecodeOptions};
use palpa_schema::Registry;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct TchObject {
    pub handle: String,
    pub class: String,
    pub layer: Option<String>,
    pub variant: Option<String>,
    pub verified: bool,
    pub fields: BTreeMap<String, Value>,
    /// Placement point in model space: the decoded insert, else a wall's midpoint.
    pub anchor: Option<(f64, f64)>,
    pub wall: Option<palpa_dwg::wallgeom::WallGeom>,
    /// Edited in this GUI session through a parameter dialog (memory only;
    /// not written back to the DWG).
    pub modified: bool,
}

impl TchObject {
    /// Human-readable one-liner for the list.
    #[allow(dead_code)]
    pub fn summary(&self) -> String {
        let mark = if self.verified { "" } else { "  (unverified)" };
        format!("{}{mark}", self.class)
    }

    /// A scalar field as text, for the detail table.
    pub fn field_text(&self, key: &str) -> Option<String> {
        let v = self.fields.get(key)?;
        Some(match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => {
                let f = n.as_f64().unwrap_or(0.0);
                if f.fract() == 0.0 {
                    format!("{f:.0}")
                } else {
                    format!("{f:.3}")
                }
            }
            Value::Bool(b) => b.to_string(),
            Value::Null => "—".into(),
            other => {
                let s = other.to_string();
                if s.len() > 48 {
                    format!("{}…", &s[..48])
                } else {
                    s
                }
            }
        })
    }
}

/// Schema registry location: `PALPA_SCHEMA_DIR`, then app-bundle / portable
/// locations relative to the executable, then the workspace copy.
pub fn schema_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("PALPA_SCHEMA_DIR") {
        if !dir.is_empty() && PathBuf::from(&dir).exists() {
            return PathBuf::from(dir);
        }
    }
    let exe_candidates: Vec<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .map(|dir| {
            vec![
                dir.join("../Resources/schema/classes"),
                dir.join("schema/classes"),
                dir.join("../schema/classes"),
            ]
        })
        .unwrap_or_default();
    for candidate in exe_candidates {
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/classes")
}

/// Default drawing when launched without a file argument: bundled sample inside
/// a `.app` (if shipped), then workspace sample if present, else `None` (empty).
pub fn default_sample_dwg() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("PALPA_DEMO_DWG") {
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        let bundled = dir.join("../Resources/samples/t1-src.dwg");
        if bundled.exists() {
            return Some(bundled);
        }
    }
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../out/exp_space/t1-src.dwg");
    if workspace.exists() {
        return Some(workspace);
    }
    None
}

/// Decode every `TCH_*` record of the drawing.
pub fn load(path: &Path) -> Result<Vec<TchObject>, String> {
    let registry = Registry::load_dir(&schema_dir()).map_err(|e| e.to_string())?;
    let scan = palpa_dwg::scan(path).map_err(|e| e.to_string())?;
    let version = scan.version_code.to_string();

    let layers: std::collections::HashMap<(String, String), Option<String>> = scan
        .tch_records()
        .map(|r| ((r.name.clone(), r.handle.clone()), r.layer.clone()))
        .collect();

    let bodies = palpa_dwg::filer::bodies(path, None).map_err(|e| e.to_string())?;
    let opts = DecodeOptions::new(scan.version_code);
    let mut out = Vec::new();

    for body in bodies {
        let mut chosen: Option<(Option<String>, bool, BTreeMap<String, Value>)> = None;
        for schema in registry.candidates(&body.class) {
            if schema.fields.is_empty() {
                continue;
            }
            if !schema.versions.is_empty() && !schema.versions.iter().any(|v| v == &version) {
                continue;
            }
            let Ok((decoded, report)) = roundtrip(schema, &body.main, &opts) else {
                continue;
            };
            let mut fields = BTreeMap::new();
            if let Some(list) = decoded.to_json()["fields"].as_array() {
                for f in list {
                    if let (Some(name), Some(value)) =
                        (f.get("name").and_then(|v| v.as_str()), f.get("value"))
                    {
                        fields.insert(name.to_string(), value.clone());
                    }
                }
            }
            if report.equal {
                chosen = Some((schema.variant.clone(), true, fields));
                break;
            }
            if chosen.is_none() {
                chosen = Some((schema.variant.clone(), false, fields));
            }
        }

        let (variant, verified, fields) = chosen.unwrap_or((None, false, BTreeMap::new()));
        let wall = if matches!(body.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL") {
            fields
                .get("blob_raw")
                .and_then(|v| v.as_str())
                .and_then(hex_bytes)
                .and_then(|raw| palpa_dwg::wallgeom::from_blob(&raw))
        } else {
            None
        };
        let anchor = anchor_of(&fields, wall.as_ref());
        let layer = layers
            .get(&(body.class.clone(), body.handle.clone()))
            .cloned()
            .flatten();

        out.push(TchObject {
            handle: body.handle,
            class: body.class,
            layer,
            variant,
            verified,
            fields,
            anchor,
            wall,
            modified: false,
        });
    }
    out.sort_by(|a, b| a.class.cmp(&b.class).then(a.handle.cmp(&b.handle)));
    Ok(out)
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().trim_start_matches("0x");
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn anchor_of(
    fields: &BTreeMap<String, Value>,
    wall: Option<&palpa_dwg::wallgeom::WallGeom>,
) -> Option<(f64, f64)> {
    let num = |k: &str| fields.get(k).and_then(Value::as_f64);
    if let (Some(x), Some(y)) = (num("insert_x"), num("insert_y")) {
        return Some((x, y));
    }
    let w = wall?;
    Some((
        (w.start[0] + w.end[0]) / 2.0,
        (w.start[1] + w.end[1]) / 2.0,
    ))
}
