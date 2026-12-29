//! Tianzheng objects for the GUI.
//!
//! CADCraft's editor knows AutoCAD entities; it has no idea that `TCH_WALL`
//! exists. This module produces the other half: every `TCH_*` record decoded
//! through its verified schema (both standard `1027` main-stream and v9
//! `1027v9` main+text-stream layouts via `palpa_dwg::writeback`), with the
//! verification result, placement anchor and column outline so the panel can
//! list, edit and place them.

use palpa_codec::DecodeOptions;
use palpa_schema::Registry;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum ColumnOutline {
    Circle { cx: f64, cy: f64, r: f64 },
    Poly(Vec<(f64, f64)>),
}

impl ColumnOutline {
    /// Bounding-box span `(width, depth)` in mm.
    pub fn bbox(&self) -> (f64, f64) {
        match self {
            ColumnOutline::Circle { r, .. } => (2.0 * r, 2.0 * r),
            ColumnOutline::Poly(pts) => {
                if pts.is_empty() {
                    return (0.0, 0.0);
                }
                let mut xmin = f64::MAX;
                let mut xmax = f64::MIN;
                let mut ymin = f64::MAX;
                let mut ymax = f64::MIN;
                for (x, y) in pts {
                    xmin = xmin.min(*x);
                    xmax = xmax.max(*x);
                    ymin = ymin.min(*y);
                    ymax = ymax.max(*y);
                }
                ((xmax - xmin).max(0.0), (ymax - ymin).max(0.0))
            }
        }
    }

    pub fn center(&self) -> (f64, f64) {
        match self {
            ColumnOutline::Circle { cx, cy, .. } => (*cx, *cy),
            ColumnOutline::Poly(pts) => {
                if pts.is_empty() {
                    return (0.0, 0.0);
                }
                let (mut xmin, mut xmax, mut ymin, mut ymax) =
                    (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                for (x, y) in pts {
                    xmin = xmin.min(*x);
                    xmax = xmax.max(*x);
                    ymin = ymin.min(*y);
                    ymax = ymax.max(*y);
                }
                ((xmin + xmax) / 2.0, (ymin + ymax) / 2.0)
            }
        }
    }
}

/// Ordered `(field_name, [x, y])` pairs for standard column outline fields
/// `o{n}_pt{i}` (`n` from `n_outline`). Returns empty for nested `poly1e0` (v9)
/// schemas, which are left untouched by outline scaling.
pub fn column_point_entries(fields: &BTreeMap<String, Value>) -> Vec<(String, [f64; 2])> {
    let Some(n) = fields.get("n_outline").and_then(Value::as_f64).map(|v| v as i64) else {
        return Vec::new();
    };
    if n <= 0 || n > 512 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 1..=n {
        let key = format!("o{n}_pt{i}");
        if let Some(arr) = fields.get(&key).and_then(Value::as_array) {
            if let (Some(x), Some(y)) = (
                arr.first().and_then(Value::as_f64),
                arr.get(1).and_then(Value::as_f64),
            ) {
                out.push((key, [x, y]));
            }
        }
    }
    out
}

/// Build a drawable column outline from decoded fields (`o{n}_pt*` for
/// standard layout). Circular columns (`n_outline == 2`, `d1d8 == 2`) become a
/// circle through `pt1`/`pt2`; polygon outlines drop duplicate junction
/// vertices for drawing (scaling still uses the raw `o{n}_pt*` entries).
pub fn column_outline_of(fields: &BTreeMap<String, Value>) -> Option<ColumnOutline> {
    let n = fields.get("n_outline").and_then(Value::as_f64).unwrap_or(0.0) as i64;
    let entries = column_point_entries(fields);
    if entries.len() < 2 {
        return None;
    }
    if n == 2 {
        let (x1, y1) = (entries[0].1[0], entries[0].1[1]);
        let (x2, y2) = (entries[1].1[0], entries[1].1[1]);
        let r = ((x1 - x2).powi(2) + (y1 - y2).powi(2)).sqrt() / 2.0;
        if r > 0.0 {
            return Some(ColumnOutline::Circle {
                cx: (x1 + x2) / 2.0,
                cy: (y1 + y2) / 2.0,
                r,
            });
        }
        return None;
    }
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for (_, p) in &entries {
        let q = (p[0], p[1]);
        if pts.last().is_none_or(|last| {
            (last.0 - q.0).hypot(last.1 - q.1) > 1e-5
        }) {
            pts.push(q);
        }
    }
    if pts.len() >= 2 {
        if let (Some(first), Some(last)) = (pts.first().copied(), pts.last().copied()) {
            if (first.0 - last.0).hypot(first.1 - last.1) < 1e-5 && pts.len() > 3 {
                pts.pop();
            }
        }
    }
    if pts.len() >= 2 {
        Some(ColumnOutline::Poly(pts))
    } else {
        Some(ColumnOutline::Poly(
            entries.iter().map(|(_, p)| (p[0], p[1])).collect(),
        ))
    }
}

/// Bookkeeping for live canvas/native edits on one object.
#[derive(Clone, Debug, Default)]
pub struct EditState {
    /// Measured left/right wall face offsets from the drawing's base lines (mm).
    pub measured_faces: Option<[f64; 2]>,
    /// Native `TCH_*` handle hex for newly cloned native instances; overrides
    /// `handle` as the target of native bitstream write-back.
    pub native_tch_handle: Option<String>,
    /// Accumulated rotation (degrees) applied to a column outline this session.
    pub applied_angle_deg: f64,
    /// True when base drawing entities (wall face lines / column outline) were
    /// moved in place, so `sync_object_*` must NOT draw duplicate overlay lines.
    pub base_faces_moved: bool,
}

#[derive(Clone)]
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
    /// Edited through a parameter dialog in this GUI session.
    pub modified: bool,
    /// Created by「放置新构件」in this session (no native TCH bitstream of its
    /// own; saved as standard CAD geometry on `PALPA_TCH` layer).
    pub is_new: bool,
    /// Canvas (`Drawing`) model-space handles of Palpa-drawn geometry for this
    /// object (replaced on each sync, removed on undo).
    pub canvas_handles: Vec<u64>,
    /// Native `CadDocument` handles of Palpa-drawn standard geometry for this
    /// object (so saved DWG also carries edited/new geometry).
    pub native_handles: Vec<u64>,
    /// Column outline used for 特性 display and canvas drawing.
    pub outline: Option<ColumnOutline>,
    pub edit: EditState,
}

impl TchObject {
    #[allow(dead_code)]
    pub fn summary(&self) -> String {
        let mark = if self.verified { "" } else { "  (unverified)" };
        format!("{}{mark}", self.class)
    }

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

/// Default drawing when launched without a file argument.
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
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../out/exp_space/t1-src.dwg");
    if workspace.exists() {
        return Some(workspace);
    }
    None
}

pub(crate) fn fields_map(decoded: &palpa_codec::Decoded) -> BTreeMap<String, Value> {
    let mut fields = BTreeMap::new();
    for f in &decoded.fields {
        fields.insert(f.name.clone(), f.value.to_json());
    }
    fields
}

/// Decode every `TCH_*` record of the drawing (standard `1027` and `1027v9`).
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
        // Fast path: bit-exact verified schema (supports text-stream v9 bodies).
        if let Ok(vb) = palpa_dwg::writeback::verified_body_schema(
            &registry,
            &body.class,
            &body.main,
            &body.text,
            &opts,
        ) {
            chosen = Some((vb.schema.variant.clone(), true, fields_map(&vb.decoded)));
        } else {
            // Fallback: partial decode for inspection (verified = false).
            for schema in registry.candidates(&body.class) {
                if schema.fields.is_empty() {
                    continue;
                }
                if !schema.versions.is_empty() && !schema.versions.iter().any(|v| v == &version) {
                    continue;
                }
                let Ok((decoded, report)) = palpa_codec::roundtrip(schema, &body.main, &opts) else {
                    continue;
                };
                let fields = fields_map(&decoded);
                if report.equal {
                    chosen = Some((schema.variant.clone(), true, fields));
                    break;
                }
                if chosen.is_none() {
                    chosen = Some((schema.variant.clone(), false, fields));
                }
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
        let outline = if body.class == "TCH_COLUMN" {
            column_outline_of(&fields)
        } else {
            None
        };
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
            is_new: false,
            canvas_handles: Vec::new(),
            native_handles: Vec::new(),
            outline,
            edit: EditState::default(),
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

fn json_point2(v: Option<&Value>) -> Option<(f64, f64)> {
    let arr = v?.as_array()?;
    Some((
        arr.first()?.as_f64()?,
        arr.get(1)?.as_f64()?,
    ))
}

fn anchor_of(
    fields: &BTreeMap<String, Value>,
    wall: Option<&palpa_dwg::wallgeom::WallGeom>,
) -> Option<(f64, f64)> {
    let num = |k: &str| fields.get(k).and_then(Value::as_f64);
    if let (Some(x), Some(y)) = (num("insert_x"), num("insert_y")) {
        return Some((x, y));
    }
    for k in ["pt138", "pt1b8", "insert_pt"] {
        if let Some(p) = json_point2(fields.get(k)) {
            return Some(p);
        }
    }
    let w = wall?;
    Some((
        (w.start[0] + w.end[0]) / 2.0,
        (w.start[1] + w.end[1]) / 2.0,
    ))
}

/// Extract `TCH_SPACE` boundary polygon (`poly1b0.pts[].xy`) from decoded JSON fields.
pub fn space_polygon_of(fields: &BTreeMap<String, Value>) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    if let Some(pts) = fields.get("poly1b0").and_then(|v| v.get("pts")).and_then(|v| v.as_array()) {
        for item in pts {
            if let Some(xy) = item.get("xy").and_then(|v| v.as_array()) {
                if xy.len() >= 2 {
                    if let (Some(x), Some(y)) = (xy[0].as_f64(), xy[1].as_f64()) {
                        out.push((x, y));
                    }
                }
            }
        }
    }
    out
}

/// Shoelace polygon area in mm² (unsigned magnitude).
pub fn polygon_area_mm2(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    for i in 0..n {
        let (x1, y1) = pts[i];
        let (x2, y2) = pts[(i + 1) % n];
        a += x1 * y2 - x2 * y1;
    }
    (a / 2.0).abs()
}

/// Native room net area in m² computed from its decoded boundary polygon.
pub fn space_area_m2(o: &TchObject) -> Option<f64> {
    if o.class != "TCH_SPACE" {
        return None;
    }
    let pts = space_polygon_of(&o.fields);
    if pts.len() < 3 {
        return None;
    }
    Some(polygon_area_mm2(&pts) / 1e6)
}
