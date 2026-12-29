//! Minimal MCP (Model Context Protocol) stdio server over the palpa IR.
//!
//! Everything an agent can do is a tool call returning JSON text. The server
//! is deliberately read-only in this first version: it answers "what is in this
//! drawing" without pretending to change anything, and every decoded field
//! carries the verification status that produced it.

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use palpa_codec::{roundtrip, DecodeOptions};
use palpa_schema::Registry;

struct Object {
    handle: String,
    class: String,
    layer: Option<String>,
    variant: Option<String>,
    verified: bool,
    fields: BTreeMap<String, Value>,
    /// TDbWall axis geometry, decoded from the ARX-confirmed 85-byte blob.
    wall: Option<palpa_dwg::wallgeom::WallGeom>,
}

impl Object {
    /// Placement anchor: the decoded insertion point, else a wall's midpoint.
    fn anchor(&self) -> Option<(f64, f64)> {
        if let (Some(x), Some(y)) = (num(self, "insert_x"), num(self, "insert_y")) {
            return Some((x, y));
        }
        let w = self.wall.as_ref()?;
        Some((
            (w.start[0] + w.end[0]) / 2.0,
            (w.start[1] + w.end[1]) / 2.0,
        ))
    }

    /// Wall thickness from the two face offsets: the axis sits between the
    /// faces, so the thickness is `|左侧宽| + |右侧宽|` regardless of signs
    /// (the sample file stores them as +50 / +50; the Tianzheng panel can show
    /// 0 / 100 for the same 100 mm wall).
    fn wall_thickness(&self) -> Option<f64> {
        // The blob's faces are the authoritative 左侧宽 / 右侧宽 pair.
        if let Some(w) = &self.wall {
            let t = w.faces[0].abs() + w.faces[1].abs();
            if t > 0.0 {
                return Some(t);
            }
        }
        let v = |k: &str| num(self, k).filter(|x| *x != 0.0);
        for (a, b) in [("d1a8", "d1b0"), ("d1b8", "d1c0")] {
            if let (Some(a), Some(b)) = (v(a), v(b)) {
                let t = a.abs() + b.abs();
                if t > 0.0 {
                    return Some(t);
                }
            }
        }
        None
    }
}

/// Parse the schema's `0x…` hex encoding of `blob_raw`.
fn hex_bytes(v: Option<&Value>) -> Option<Vec<u8>> {
    let s = v?.as_str()?.trim_start_matches("0x");
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

struct Doc {
    path: PathBuf,
    version: String,
    objects: Vec<Object>,
}

type Result<T> = std::result::Result<T, String>;

fn load_doc(path: &Path, reg: &Registry) -> Result<Doc> {
    let scan = palpa_dwg::scan(path).map_err(|e| e.to_string())?;
    let version = scan.version_code.to_string();
    let layers: HashMap<(String, String), Option<String>> = scan
        .tch_records()
        .map(|r| ((r.name.clone(), r.handle.clone()), r.layer.clone()))
        .collect();

    let bodies = palpa_dwg::filer::bodies(path, None).map_err(|e| e.to_string())?;
    let opts = DecodeOptions::new(scan.version_code);
    let mut objects = Vec::new();
    for b in bodies {
        let mut chosen: Option<(Option<String>, bool, BTreeMap<String, Value>)> = None;
        for schema in reg.candidates(&b.class) {
            if schema.fields.is_empty() {
                continue;
            }
            if !schema.versions.is_empty() && !schema.versions.iter().any(|v| v == &version) {
                continue;
            }
            if let Ok((decoded, report)) = roundtrip(schema, &b.main, &opts) {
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
        }
        let (variant, verified, fields) = chosen.unwrap_or((None, false, BTreeMap::new()));
        // TDbCurtainWall embeds a TDbWall blob at the same offset, so both
        // classes yield an axis + two face offsets.
        let wall = if matches!(b.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL") {
            hex_bytes(fields.get("blob_raw")).and_then(|raw| palpa_dwg::wallgeom::from_blob(&raw))
        } else {
            None
        };
        let layer = layers
            .get(&(b.class.clone(), b.handle.clone()))
            .cloned()
            .flatten();
        objects.push(Object {
            handle: b.handle,
            class: b.class,
            layer,
            variant,
            verified,
            fields,
            wall,
        });
    }
    Ok(Doc {
        path: path.to_path_buf(),
        version,
        objects,
    })
}

fn num(o: &Object, key: &str) -> Option<f64> {
    o.fields.get(key).and_then(|v| v.as_f64())
}

/// Wall/opening geometry for the space module, in model-space millimetres.
pub(crate) struct SpaceInput {
    pub walls: Vec<palpa_plan::space::Wall>,
    pub openings: Vec<palpa_plan::space::Opening>,
    /// Objects the reconstruction refused, with the reason and what it costs.
    pub skipped: Vec<Skipped>,
}

impl SpaceInput {
    pub(crate) fn scene_skips(&self) -> Vec<Value> {
        self.skipped.iter().map(|s| json!({
            "handle":s.handle,"class":s.class,"reason":s.reason,
            "impact":s.impact,"at":s.at
        })).collect()
    }
}

/// One object kept out of the space graph. Raw objects stay queryable through
/// `cad_list` / `cad_get`; only the reconstruction is filtered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Skipped {
    pub handle: String,
    pub class: String,
    /// Stable code, e.g. `UNVERIFIED`, `MISSING_ROTATION`, `UNKNOWN_KIND`.
    pub reason: &'static str,
    /// What was actually seen, e.g. `kind=2` or `missing insert_x`.
    pub detail: String,
    /// Which downstream judgement this object can no longer support.
    pub impact: &'static str,
    /// Known model-space anchor (opening insertion point or wall midpoint).
    /// `None` = the object cannot be placed, so no draft can rule it out.
    pub at: Option<(f64, f64)>,
}

fn finite_num(o: &Object, key: &str) -> Option<f64> {
    num(o, key).filter(|v| v.is_finite())
}

/// Only verified objects with complete geometry enter reconstruction. A door
/// with an unknown kind or a missing rotation is not guessed: guessing would
/// invent both its host wall and whether it is a passage.
fn select_space_objects(objects: &[Object]) -> SpaceInput {
    let mut walls = Vec::new();
    let mut openings = Vec::new();
    let mut skipped = Vec::new();
    for o in objects {
        let is_wall = matches!(o.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL");
        if is_wall {
            if !o.verified {
                skipped.push(Skipped {
                    handle: o.handle.clone(),
                    class: o.class.clone(),
                    reason: "UNVERIFIED",
                    detail: "decode roundtrip mismatch".into(),
                    impact: "墙体未进入平面图：房间边界可能仍算开敞，面积与门归属不可信",
                at: o.anchor(),
                });
                continue;
            }
            match &o.wall {
                Some(w) => walls.push(palpa_plan::space::Wall {
                    a: (w.start[0], w.start[1]),
                    b: (w.end[0], w.end[1]),
                    left: w.faces[0],
                    right: w.faces[1],
                    handle: o.handle.clone(),
                }),
                None => skipped.push(Skipped {
                    handle: o.handle.clone(),
                    class: o.class.clone(),
                    reason: "MISSING_GEOMETRY",
                    detail: "no decodable blob_raw axis".into(),
                    impact: "墙体未进入平面图：该段边界消失，房间可能被合并或算开敞",
                at: o.anchor(),
                }),
            }
            continue;
        }
        if o.class != "TCH_OPENING" {
            continue;
        }
        if !o.verified {
            skipped.push(Skipped {
                handle: o.handle.clone(),
                class: o.class.clone(),
                reason: "UNVERIFIED",
                detail: "decode roundtrip mismatch".into(),
                impact: "洞口未计入：门/窗缺失，通行链与采光判断都会漏项",
            at: o.anchor(),
            });
            continue;
        }
        let (Some(x), Some(y)) = (finite_num(o, "insert_x"), finite_num(o, "insert_y")) else {
            skipped.push(Skipped {
                handle: o.handle.clone(),
                class: o.class.clone(),
                reason: "MISSING_INSERT",
                detail: "missing or non-finite insert_x / insert_y".into(),
                impact: "洞口未计入：无法定位，所在房间与墙侧都无法判断",
            at: o.anchor(),
            });
            continue;
        };
        let Some(width) = finite_num(o, "width").filter(|w| *w > 0.0) else {
            skipped.push(Skipped {
                handle: o.handle.clone(),
                class: o.class.clone(),
                reason: "MISSING_WIDTH",
                detail: "width missing, non-finite or <= 0".into(),
                impact: "洞口未计入：无法判断它是否构成可通行开口",
            at: o.anchor(),
            });
            continue;
        };
        let Some(rotation) = finite_num(o, "rotation") else {
            skipped.push(Skipped {
                handle: o.handle.clone(),
                class: o.class.clone(),
                reason: "MISSING_ROTATION",
                detail: "rotation missing or non-finite".into(),
                impact: "洞口未计入：无法确定开启方向与所在墙，可能漏门或错配墙侧",
            at: o.anchor(),
            });
            continue;
        };
        let kind = match finite_num(o, "kind") {
            Some(k) if k == 0.0 || k == 1.0 => k as i64,
            Some(k) => {
                skipped.push(Skipped {
                    handle: o.handle.clone(),
                    class: o.class.clone(),
                    reason: "UNKNOWN_KIND",
                    detail: format!("kind={k}"),
                    impact: "洞口未计入：门与窗不可区分，通行与采光判断都会漏",
                at: o.anchor(),
                });
                continue;
            }
            None => {
                skipped.push(Skipped {
                    handle: o.handle.clone(),
                    class: o.class.clone(),
                    reason: "MISSING_KIND",
                    detail: "kind field absent (not defaulted to door)".into(),
                    impact: "洞口未计入：不默认按门处理，避免凭空制造通道",
                at: o.anchor(),
                });
                continue;
            }
        };
        openings.push(palpa_plan::space::Opening {
            center: (x, y),
            width,
            rotation,
            handle: o.handle.clone(),
            kind,
        });
    }
    SpaceInput {
        walls,
        openings,
        skipped,
    }
}

/// Collect what `palpa space` needs from the same decoded objects the MCP
/// tools serve, so the two never disagree about a field.
pub(crate) fn space_input(path: &Path, reg: &Registry) -> Result<SpaceInput> {
    let doc = load_doc(path, reg)?;
    Ok(select_space_objects(&doc.objects))
}

fn object_json(o: &Object) -> Value {
    let mut v = json!({
        "handle": o.handle,
        "class": o.class,
        "layer": o.layer,
        "variant": o.variant,
        "verified": o.verified,
    });
    if let Some(w) = &o.wall {
        v["axis"] = json!([
            [w.start[0], w.start[1]],
            [w.end[0], w.end[1]]
        ]);
        v["length_mm"] = json!(w.length());
        if let Some(t) = o.wall_thickness() {
            v["thickness_mm"] = json!(t);
        }
        // Names taken from the Tianzheng wall dialog and the wall 特性 panel
        // (docs/palpa-GUI.md §6): faces are 左侧宽 / 右侧宽, 0x3d is 墙高.
        v["properties"] = json!({
            "left_width_mm": w.faces[0],
            "right_width_mm": w.faces[1],
            "height_mm": w.height,
        });
    }
    v
}

fn get_doc<'a>(docs: &'a mut HashMap<String, Arc<Doc>>, reg: &Registry, path: &str) -> Result<Arc<Doc>> {
    if let Some(d) = docs.get(path) {
        return Ok(d.clone());
    }
    let doc = Arc::new(load_doc(Path::new(path), reg)?);
    docs.insert(path.to_string(), doc.clone());
    Ok(doc)
}

fn require<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("missing `{key}`"))
}

/// Unified asynchronous job status vocabulary shared by every job response.
fn job_status_guide() -> Value {
    json!({
        "running": "后台求解中；继续轮询 plan_job",
        "cancelling": "已请求取消，求解器在下一个布局检查点停止",
        "cancelled": "已取消；保留已产出结果与诊断，不回滚",
        "feasible": "终态：有通过独立复核的候选（至多 k 个），按原排名交付",
        "infeasible": "终态：已证明无解，附规则、阈值、实测与缺口",
        "unsupported": "终态：模板无法表达该输入，未搜索",
        "validation_failed": "终态：生成器与独立复核器矛盾，禁止交付",
        "unknown": "终态：证据不足或预算/超时/取消/通行未证明，不构成无解证明",
        "needs_rerun": "存档只有请求没有结果；不自动重算，需 plan_solve rerun=true 生成独立运行记录",
    })
}

/// JSON Schema for the structuredContent of one `plan_*` tool.
fn plan_output_schema(tool: &str) -> Value {
    let required: Vec<&str> = match tool {
        "plan_import" => vec!["kind", "project", "revision", "status", "summary", "pending"],
        "plan_inspect" => vec!["kind", "project", "revision", "task", "pending"],
        "plan_validate" => vec!["kind", "project", "revision", "status", "lower_bound"],
        "plan_analyze" => vec!["kind", "project", "revision", "status", "candidates", "issues"],
        "plan_patch" => vec!["kind", "project", "revision", "status"],
        "plan_solve" => vec!["kind", "project", "revision", "job_id", "status"],
        "plan_job" => vec!["kind", "project", "revision", "job_id", "status"],
        "plan_compare" => vec!["kind", "project", "status", "baseline", "diffs", "incompatible"],
        "plan_export" => vec!["kind", "project", "revision", "job_id", "dir", "files", "selection"],
        _ => vec!["kind"],
    };
    let mut properties = json!({
        "kind": { "type": "string", "const": tool },
        "project": { "type": "string" },
        "revision": { "type": "string" },
        "status": { "type": "string" },
        "job_id": { "type": "string" },
        "candidates": { "type": "array", "items": { "type": "object" } },
        "issues": { "type": "array", "items": { "type": "object" } },
        "progress": { "type": "object" },
        "lower_bound": { "type": "object" },
        "pending": { "type": "array" },
        "summary": { "type": "object" },
        "task": { "type": "object" },
        "diffs": { "type": "array" },
        "incompatible": { "type": "array" },
        "files": {
            "type": "array",
            "items": {
                "type": "object",
                "required": ["path", "role", "bytes", "sha256"],
                "properties": {
                    "path": { "type": "string", "description": "Path relative to `dir` (never an absolute host path)" },
                    "role": { "type": "string" },
                    "bytes": { "type": "integer" },
                    "sha256": { "type": "string" }
                }
            }
        },
        "dir": { "type": "string" },
        "selection": { "type": "object" },
        "result_record": { "type": "object" },
        "status_guide": { "type": "object" },
    });
    if tool == "plan_job" {
        properties["notice"] = json!({ "type": "string" });
        properties["rerun"] = json!({ "type": "object" });
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": true,
    })
}

fn tools() -> Value {
    let doc_id = json!({ "type": "string", "description": "Absolute path of the DWG" });
    let mut list = json!([
        {
            "name": "cad_open",
            "description": "Open a Tianzheng DWG and report its class inventory and decode coverage.",
            "inputSchema": { "type": "object", "properties": { "path": doc_id }, "required": ["path"] }
        },
        {
            "name": "cad_list",
            "description": "List Tianzheng objects in a drawing, optionally filtered by class or layer.",
            "inputSchema": { "type": "object", "properties": {
                "path": doc_id,
                "class": { "type": "string", "description": "e.g. TCH_WALL, TCH_OPENING" },
                "layer": { "type": "string" },
                "limit": { "type": "integer", "default": 200 }
            }, "required": ["path"] }
        },
        {
            "name": "cad_get",
            "description": "Get one object's decoded fields with its verification status.",
            "inputSchema": { "type": "object", "properties": {
                "path": doc_id,
                "handle": { "type": "string", "description": "e.g. 0x2A" }
            }, "required": ["path", "handle"] }
        },
        {
            "name": "cad_query",
            "description": "Filter objects by class, layer, decoded field presence, a coordinate window, or a radius around a point.",
            "inputSchema": { "type": "object", "properties": {
                "path": doc_id,
                "class": { "type": "string" },
                "layer": { "type": "string" },
                "has_field": { "type": "string", "description": "e.g. insert_x" },
                "min_x": { "type": "number" }, "max_x": { "type": "number" },
                "min_y": { "type": "number" }, "max_y": { "type": "number" },
                "near_x": { "type": "number", "description": "centre of a radius search (mm)" },
                "near_y": { "type": "number" },
                "radius": { "type": "number", "description": "radius in mm, with near_x/near_y" },
                "limit": { "type": "integer", "default": 200 }
            }, "required": ["path"] }
        },
        {
            "name": "cad_stats",
            "description": "Counts by class and layer, plus how many objects decode and verify.",
            "inputSchema": { "type": "object", "properties": { "path": doc_id }, "required": ["path"] }
        },
        {
            "name": "cad_distance",
            "description": "Distance in mm between two objects (insertion point, or a wall's axis midpoint).",
            "inputSchema": { "type": "object", "properties": {
                "path": doc_id,
                "a": { "type": "string" }, "b": { "type": "string" }
            }, "required": ["path", "a", "b"] }
        },
        {
            "name": "cad_measure",
            "description": "Measure geometry in mm: wall axis length, wall gross area (length x height), opening area (width x height). Returns per-object rows and totals.",
            "inputSchema": { "type": "object", "properties": {
                "path": doc_id,
                "kind": { "type": "string", "enum": ["wall_length", "wall_area", "opening_area"] },
                "class": { "type": "string" },
                "limit": { "type": "integer", "default": 500 }
            }, "required": ["path", "kind"] }
        },
        {
            "name": "cad_scene",
            "outputSchema":{"type":"object","required":["revision"],"properties":{
                "revision":{"type":"string"},"items":{"type":"array"},
                "dry_run":{"type":"boolean"},"changed_openings":{"type":"array"},
                "added_rooms":{"type":"array"},"removed_rooms":{"type":"array"}
            }},
            "description": "Read fresh DWG topology (2 mm tolerance). Query walls for IDs and revision, then resize a wall symmetrically in memory to preview room and opening changes. No write or compliance check.",
            "inputSchema": {"type":"object","required":["path"],"additionalProperties":false,"properties":{
                "path":doc_id,
                "view":{"type":"string","enum":["summary","walls","rooms","openings","issues","skipped","full"]},
                "resize":{"type":"object","additionalProperties":false,"required":["base_revision","wall_id","thickness_mm"],"properties":{
                    "base_revision":{"type":"string"},"wall_id":{"type":"string"},
                    "thickness_mm":{"type":"number","exclusiveMinimum":0,"maximum":10000}
                }}
            }}
        },
        {
            "name": "cad_bbox",
            "description": "Bounding box (mm) of the selected objects, using insertion points and wall axis endpoints.",
            "inputSchema": { "type": "object", "properties": {
                "path": doc_id,
                "class": { "type": "string" },
                "layer": { "type": "string" }
            }, "required": ["path"] }
        },
        {
            "name": "plan_import",
            "description": "Import a Site task (JSON path or inline JSON), return its content revision and pending confirmations.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string", "description": "Site JSON path" },
                "site": { "type": "string", "description": "Inline Site JSON (takes precedence over path)" },
                "revision": { "type": "string", "description": "Expected revision; mismatch is refused" }
            } }
        },
        {
            "name": "plan_inspect",
            "description": "Inspect an imported revision: band, program, locks, search and pending items.",
            "inputSchema": { "type": "object", "properties": {
                "revision": { "type": "string" }
            }, "required": ["revision"] }
        },
        {
            "name": "plan_validate",
            "description": "Structural validation and lower bound for an imported revision; does not search.",
            "inputSchema": { "type": "object", "properties": {
                "revision": { "type": "string" }
            }, "required": ["revision"] }
        },
        {
            "name": "plan_analyze",
            "description": "Run the single-band solver on an imported revision and return status, candidates, issues and progress.",
            "inputSchema": { "type": "object", "properties": {
                "revision": { "type": "string" }
            }, "required": ["revision"] }
        },
        {
            "name": "plan_patch",
            "description": "Apply `set` operations to a Site revision and return a derived revision; dry_run validates without storing.",
            "inputSchema": { "type": "object", "properties": {
                "base_revision": { "type": "string" },
                "operations": { "type": "array", "items": { "type": "object", "properties": {
                    "op": { "type": "string", "enum": ["set"] },
                    "path": { "type": "string" },
                    "value": {}
                }, "required": ["op", "path", "value"] } },
                "dry_run": { "type": "boolean", "default": false },
                "request_id": { "type": "string", "description": "Idempotency key; same key with different content is refused" }
            }, "required": ["base_revision", "operations"] }
        },
        {
            "name": "plan_solve",
            "description": "Start a job for an imported revision and return a job id, status and candidate summaries. Statuses follow the shared guide (running/feasible/infeasible/unknown/...). Existing job ids are returned as-is; pass `rerun: true` to create an independent run record.",
            "inputSchema": { "type": "object", "properties": {
                "revision": { "type": "string" },
                "k": { "type": "integer", "description": "Candidate limit 1..3 (default 3)" },
                "max_layouts": { "type": "integer" },
                "time_limit_ms": { "type": "integer" },
                "rerun": { "type": "boolean", "default": false, "description": "Explicitly re-solve a missing/old archive or previous job as a new run record" }
            }, "required": ["revision"] }
        },
        {
            "name": "plan_job",
            "description": "Get a job's terminal result or diagnostics; `cancel` keeps completed results.",
            "inputSchema": { "type": "object", "properties": {
                "job_id": { "type": "string" },
                "cancel": { "type": "boolean", "default": false }
            }, "required": ["job_id"] }
        },
        {
            "name": "plan_compare",
            "description": "Compare the first candidate of a baseline job with the first candidate of each candidate job.",
            "inputSchema": { "type": "object", "properties": {
                "baseline": { "type": "string", "description": "Baseline job id" },
                "candidates": { "type": "array", "items": { "type": "string" } }
            }, "required": ["baseline", "candidates"] }
        },
        {
            "name": "plan_export",
            "description": "Export a solved job to a directory: plan.json/svg/csv/dxf and a sha256 manifest; optional single candidate.",
            "inputSchema": { "type": "object", "properties": {
                "job_id": { "type": "string" },
                "dir": { "type": "string" },
                "formats": { "type": "array", "items": { "type": "string", "enum": ["json", "svg", "csv", "dxf", "manifest"] } },
                "candidate": { "type": "integer", "description": "1-based candidate rank; omit to export all" }
            }, "required": ["job_id", "dir"] }
        }
    ]);
    if let Some(tools) = list.as_array_mut() {
        for tool in tools {
            let is_plan = tool["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("plan_"));
            if is_plan {
                let name = tool["name"].as_str().unwrap_or_default().to_string();
                tool["inputSchema"]["properties"]["project"] = json!({
                    "type": "string",
                    "description": "Project scope (default `default`); sessions and jobs are isolated per project",
                });
                tool["outputSchema"] = plan_output_schema(&name);
            }
        }
    }
    list
}

/// A Site task imported into the MCP session, addressed by project + content
/// digest.
struct PlanSession {
    project: String,
    site: palpa_plan::site::Site,
    revision: String,
    source: String,
    /// The exact Site JSON this revision was derived from, for `plan_patch`.
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobStatus {
    Running,
    Done,
    Cancelled,
    /// An archive record that has a request but no persisted result. The store
    /// never re-solves silently; an explicit `plan_solve` with `rerun: true`
    /// starts a new, independent run record.
    NeedsRerun,
}

struct JobState {
    status: JobStatus,
    outcome: Option<palpa_plan::Outcome>,
    /// Persisted result record: geometry digest, original ranking, rules and
    /// verification evidence. Present iff the job has a terminal result.
    record: Option<Value>,
}

/// A solved task. The worker runs on a thread so `plan_job` can poll or cancel
/// it; the request itself is persisted by `PlanStore` for a new process.
#[derive(Clone)]
struct PlanJob {
    id: String,
    project: String,
    revision: String,
    search: palpa_plan::Search,
    candidate_limit: usize,
    cancel: Arc<AtomicBool>,
    state: Arc<Mutex<JobState>>,
    /// Store directory, so the worker can persist its terminal result.
    store_dir: Option<PathBuf>,
    /// Explicit re-run lineage: the job this run re-solves, if any.
    parent_job_id: Option<String>,
    run_index: usize,
}

impl PlanJob {
    fn label(&self) -> &'static str {
        let state = self.state.lock().expect("job state");
        match state.status {
            JobStatus::Running => "running",
            JobStatus::Cancelled => "cancelled",
            JobStatus::NeedsRerun => "needs_rerun",
            JobStatus::Done => state
                .outcome
                .as_ref()
                .map(|outcome| outcome.status())
                .unwrap_or("unknown"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlanRole {
    /// Read-only: inspect/validate/analyze and poll jobs.
    Viewer,
    /// Import, patch, solve, compare and export.
    Planner,
    /// Reserved for project administration; same plan rights in this slice.
    Admin,
}

impl PlanRole {
    fn parse(value: &str) -> Result<PlanRole> {
        match value {
            "viewer" => Ok(PlanRole::Viewer),
            "planner" => Ok(PlanRole::Planner),
            "admin" => Ok(PlanRole::Admin),
            other => Err(format!(
                "ROLE_INVALID: `{other}`（viewer | planner | admin）"
            )),
        }
    }

    fn can_plan(self) -> bool {
        !matches!(self, PlanRole::Viewer)
    }

    fn can_export(self) -> bool {
        !matches!(self, PlanRole::Viewer)
    }

    fn label(self) -> &'static str {
        match self {
            PlanRole::Viewer => "viewer",
            PlanRole::Planner => "planner",
            PlanRole::Admin => "admin",
        }
    }
}

#[derive(Default)]
struct PlanStore {
    sessions: HashMap<String, Arc<PlanSession>>,
    /// Project -> current revision head. `plan_patch` only accepts the head as
    /// `base_revision`; an older base is a `REVISION_CONFLICT` that names the
    /// current head. Revisions stay content-addressed and immutable; the head
    /// is the single linear write chain per project.
    heads: HashMap<String, String>,
    jobs: HashMap<String, PlanJob>,
    /// Idempotency cache: request key -> (request digest, result).
    requests: HashMap<String, (String, Value)>,
    /// When set, sessions and job requests are persisted for a new process.
    dir: Option<PathBuf>,
    /// Fallback role when no per-project ACL applies.
    role: PlanRole,
    /// Local principal; asserted, not authenticated.
    principal: String,
    /// principal -> project -> role. With an ACL present, a missing project
    /// entry falls back to viewer, never to the process-wide role.
    acl: Option<HashMap<String, HashMap<String, PlanRole>>>,
}

fn write_atomic(path: &Path, text: &str) -> Result<()> {
    static TMP_COUNTER: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(0);
    let counter = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp-{}-{counter}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| format!("store {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("store {}: {e}", path.display())
    })
}

/// Full persisted record of a job: request fields plus, once terminal, the
/// lossless outcome and its record (geometry digest, original ranking, rules,
/// verification).
fn job_record_value(job: &PlanJob) -> Value {
    let state = job.state.lock().expect("job state");
    let mut value = json!({
        "schema": 2,
        "id": job.id,
        "project": job.project,
        "revision": job.revision,
        "candidate_limit": job.candidate_limit,
        "max_layouts": job.search.max_layouts,
        "time_limit_ms": job.search.time_limit_ms,
        "cancelled": job.cancel.load(Ordering::Relaxed),
        "parent_job_id": job.parent_job_id,
        "run_index": job.run_index,
    });
    if matches!(state.status, JobStatus::Done | JobStatus::Cancelled) {
        if let (Some(outcome), Some(record)) = (&state.outcome, &state.record) {
            value["result"] = json!({
                "outcome": palpa_plan::outcome_to_storage(outcome),
                "record": record,
            });
        }
    }
    value
}

fn persist_job_under(root: &Path, job: &PlanJob) -> Result<()> {
    let dir = root.join("jobs").join(&job.project);
    std::fs::create_dir_all(&dir).map_err(|e| format!("store {}: {e}", dir.display()))?;
    let value = job_record_value(job);
    let path = dir.join(format!("{}.json", job.id));
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    write_atomic(&path, &text)
}

impl PlanStore {
    fn role_for(&self, project: &str) -> PlanRole {
        match &self.acl {
            Some(acl) => acl
                .get(&self.principal)
                .and_then(|projects| projects.get(project))
                .copied()
                .unwrap_or(PlanRole::Viewer),
            None => self.role,
        }
    }
}

fn load_acl(path: Option<&Path>) -> Result<Option<HashMap<String, HashMap<String, PlanRole>>>> {
    let Some(path) = path else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("ACL_READ: {}: {e}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("ACL_PARSE: {e}"))?;
    let root = value
        .as_object()
        .ok_or("ACL_INVALID: the document must be an object")?;
    let mut acl = HashMap::new();
    for (principal, projects) in root {
        let projects = projects
            .as_object()
            .ok_or_else(|| format!("ACL_INVALID: principal `{principal}` must map to an object"))?;
        let mut entries = HashMap::new();
        for (project, role) in projects {
            let Some(role) = role.as_str() else {
                return Err(format!(
                    "ACL_INVALID: role for `{principal}` / `{project}` must be a string"
                ));
            };
            entries.insert(project.clone(), PlanRole::parse(role)?);
        }
        acl.insert(principal.clone(), entries);
    }
    Ok(Some(acl))
}

impl Default for PlanRole {
    fn default() -> Self {
        PlanRole::Planner
    }
}

fn store_key(project: &str, id: &str) -> String {
    format!("{project}\u{1f}{id}")
}

impl PlanStore {
    fn load(
        dir: Option<PathBuf>,
        role: PlanRole,
        principal: &str,
        acl_path: Option<&Path>,
    ) -> Result<PlanStore> {
        let mut store = PlanStore {
            dir,
            role,
            principal: principal.to_string(),
            acl: load_acl(acl_path)?,
            ..Default::default()
        };
        let Some(root) = store.dir.clone() else {
            return Ok(store);
        };
        let sessions = root.join("sessions");
        let mut latest_session: HashMap<String, (std::time::SystemTime, String)> = HashMap::new();
        if let Ok(projects) = std::fs::read_dir(&sessions) {
            for project in projects.flatten() {
                if !project.path().is_dir() {
                    continue;
                }
                let Ok(files) = std::fs::read_dir(project.path()) else {
                    continue;
                };
                for file in files.flatten() {
                    let path = file.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    let (Some(project), Some(revision), Some(site_text)) = (
                        value.get("project").and_then(|v| v.as_str()),
                        value.get("revision").and_then(|v| v.as_str()),
                        value.get("text").and_then(|v| v.as_str()),
                    ) else {
                        continue;
                    };
                    let Ok(site) = palpa_plan::site::Site::from_json(site_text) else {
                        continue;
                    };
                    let source = value
                        .get("source")
                        .and_then(|v| v.as_str())
                        .unwrap_or("restored")
                        .to_string();
                    if let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) {
                        let entry = latest_session
                            .entry(project.to_string())
                            .or_insert_with(|| (modified, revision.to_string()));
                        if modified > entry.0 {
                            *entry = (modified, revision.to_string());
                        }
                    }
                    store.sessions.insert(
                        store_key(project, revision),
                        Arc::new(PlanSession {
                            project: project.to_string(),
                            site,
                            revision: revision.to_string(),
                            source,
                            text: site_text.to_string(),
                        }),
                    );
                }
            }
        }
        // Heads: the explicit heads.json wins; a legacy store without it
        // falls back to the most recently written session file per project.
        if let Ok(text) = std::fs::read_to_string(root.join("heads.json")) {
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) {
                for (project, revision) in map {
                    let Some(revision) = revision.as_str() else {
                        continue;
                    };
                    if store.sessions.contains_key(&store_key(&project, revision)) {
                        store.heads.insert(project, revision.to_string());
                    }
                }
            }
        }
        for (project, (_, revision)) in latest_session {
            store.heads.entry(project).or_insert(revision);
        }
        let jobs = root.join("jobs");
        if let Ok(projects) = std::fs::read_dir(&jobs) {
            for project in projects.flatten() {
                if !project.path().is_dir() {
                    continue;
                }
                let Ok(files) = std::fs::read_dir(project.path()) else {
                    continue;
                };
                for file in files.flatten() {
                    let path = file.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    let (Some(id), Some(project), Some(revision)) = (
                        value.get("id").and_then(|v| v.as_str()),
                        value.get("project").and_then(|v| v.as_str()),
                        value.get("revision").and_then(|v| v.as_str()),
                    ) else {
                        continue;
                    };
                    if !store.sessions.contains_key(&store_key(project, revision)) {
                        continue;
                    }
                    let session = store
                        .sessions
                        .get(&store_key(project, revision))
                        .expect("session checked above")
                        .clone();
                    let mut search = session.site.search.clone();
                    if let Some(max) = value.get("max_layouts").and_then(|v| v.as_u64()) {
                        search.max_layouts = max as usize;
                    }
                    search.time_limit_ms = value
                        .get("time_limit_ms")
                        .and_then(|v| v.as_u64());
                    let candidate_limit = value
                        .get("candidate_limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(3) as usize;
                    let cancelled = value
                        .get("cancelled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let parent_job_id = value
                        .get("parent_job_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let run_index = value
                        .get("run_index")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;
                    // Restore only what was recorded. A record without a
                    // result (an old archive, or a process that died mid-run)
                    // becomes `needs_rerun` and is NEVER re-solved here.
                    let (status, outcome, record) = match value
                        .get("result")
                        .and_then(|r| r.get("outcome"))
                    {
                        Some(stored) => {
                            let Ok(decoded) = palpa_plan::outcome_from_storage(stored) else {
                                continue;
                            };
                            let record = value
                                .get("result")
                                .and_then(|r| r.get("record"))
                                .cloned();
                            (
                                if cancelled {
                                    JobStatus::Cancelled
                                } else {
                                    JobStatus::Done
                                },
                                Some(decoded),
                                record,
                            )
                        }
                        None => (JobStatus::NeedsRerun, None, None),
                    };
                    store.jobs.insert(
                        id.to_string(),
                        PlanJob {
                            id: id.to_string(),
                            project: project.to_string(),
                            revision: revision.to_string(),
                            search,
                            candidate_limit,
                            cancel: Arc::new(AtomicBool::new(cancelled)),
                            state: Arc::new(Mutex::new(JobState {
                                status,
                                outcome,
                                record,
                            })),
                            store_dir: store.dir.clone(),
                            parent_job_id,
                            run_index,
                        },
                    );
                }
            }
        }
        Ok(store)
    }

    fn persist_session(&self, session: &PlanSession) -> Result<()> {
        let Some(root) = &self.dir else {
            return Ok(());
        };
        let dir = root.join("sessions").join(&session.project);
        std::fs::create_dir_all(&dir).map_err(|e| format!("store {}: {e}", dir.display()))?;
        let value = json!({
            "project": session.project,
            "revision": session.revision,
            "source": session.source,
            "text": session.text,
        });
        let path = dir.join(format!("{}.json", session.revision));
        let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        write_atomic(&path, &text)
    }

    fn persist_job(&self, job: &PlanJob) -> Result<()> {
        let Some(root) = &self.dir else {
            return Ok(());
        };
        persist_job_under(root, job)
    }

    fn insert_session(&mut self, session: PlanSession) -> Result<()> {
        self.persist_session(&session)?;
        self.sessions.insert(
            store_key(&session.project, &session.revision),
            Arc::new(session),
        );
        Ok(())
    }

    fn insert_job(&mut self, job: PlanJob) -> Result<()> {
        self.persist_job(&job)?;
        self.jobs.insert(job.id.clone(), job);
        Ok(())
    }

    fn set_head(&mut self, project: &str, revision: &str) -> Result<()> {
        self.heads.insert(project.to_string(), revision.to_string());
        let Some(root) = &self.dir else {
            return Ok(());
        };
        let value = serde_json::to_value(&self.heads).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        write_atomic(&root.join("heads.json"), &text)
    }
}

fn plan_project(args: &Value) -> Result<&str> {
    let project = args
        .get("project")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    if project.is_empty()
        || !project
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Err(format!(
            "PROJECT_INVALID: `{project}` 只允许字母、数字、`-`、`_`、`.`"
        ));
    }
    Ok(project)
}

fn site_revision(text: &str) -> String {
    crate::sha256_hex(format!("palpa-site-v1\n{text}").as_bytes())
}

fn site_summary(site: &palpa_plan::site::Site) -> Value {
    json!({
        "title": site.title,
        "source": {
            "space": site.source.space,
            "revision": site.source.revision,
            "room": site.source.room,
        },
        "band": {
            "x0": site.band.x0,
            "x1": site.band.x1,
            "south_y": site.band.south_y,
            "depth_mm": site.band.depth_mm,
            "clearance_mm": site.band.clearance_mm,
            "window": palpa_plan::window_json(&site.band.window),
            "corridor_y": [site.band.corridor_y.0, site.band.corridor_y.1],
            "entry_x": site.band.entry_x,
            "obstacles": site.band.obstacles.iter().map(|o| json!({
                "id": o.id,
                "rect": [o.x0, o.y0, o.x1, o.y1],
            })).collect::<Vec<_>>(),
        },
        "program": {
            "rooms": site.demand.rooms.iter().map(|r| json!({
                "id": r.id,
                "kind": r.kind.label(),
                "min_width_mm": r.min_width_mm,
                "prefer_window": r.prefer_window,
            })).collect::<Vec<_>>(),
            "partition_mm": site.demand.partition_mm,
            "door_mm": site.demand.door_mm,
            "door_margin_mm": site.demand.door_margin_mm,
            "door_margin_source": if site.door_margin_defaulted { "default_0" } else { "declared" },
            "door_required_wall_mm": site.demand.door_required_wall_mm(),
            "door_basis": "effective_clear_opening",
            "step_mm": site.demand.step_mm,
            "min_band_width_mm": site.demand.band_min_width(),
        },
        "locks": site.locks.iter().map(|l| json!({
            "lock_id": format!("lock:{}", l.room_id),
            "room": l.room_id,
            "x0": l.x0,
            "x1": l.x1,
            "width_mm": l.x1 - l.x0,
        })).collect::<Vec<_>>(),
        "search": {
            "max_layouts": site.search.max_layouts,
            "time_limit_ms": site.search.time_limit_ms,
        },
        "counts": {
            "rooms": site.demand.rooms.len(),
            "locks": site.locks.len(),
            "obstacles": site.band.obstacles.len(),
        },
    })
}

fn site_pending(site: &palpa_plan::site::Site) -> Vec<Value> {
    let mut pending = Vec::new();
    if site.clearance_defaulted {
        pending.push(json!({
            "field": "band.clearance_mm",
            "reason": "未声明，使用默认 800 mm；求解结果会显式回报该默认值",
        }));
    }
    if site.door_margin_defaulted {
        pending.push(json!({
            "field": "program.door_margin_mm",
            "reason": "未声明门边距，按 0 mm 兼容（door_mm 即有效净开口）；求解结果会显式回报",
        }));
    }
    if site.band.window.is_empty() {
        pending.push(json!({
            "field": "band.window",
            "reason": "未声明北侧窗段；临窗偏好无法核验",
        }));
    }
    if site.source.revision.is_none() {
        pending.push(json!({
            "field": "source.revision",
            "reason": "未记录来源空间 revision，交付包无法追溯",
        }));
    }
    pending
}

fn plan_session(args: &Value, store: &PlanStore) -> Result<Arc<PlanSession>> {
    let project = plan_project(args)?;
    let revision = args
        .get("revision")
        .and_then(|v| v.as_str())
        .ok_or("missing `revision`")?;
    store
        .sessions
        .get(&store_key(project, revision))
        .cloned()
        .ok_or_else(|| {
            format!(
                "REVISION_NOT_FOUND: {revision} 在项目 {project} 中尚未导入；先调用 plan_import"
            )
        })
}

fn plan_import(args: &Value, store: &mut PlanStore) -> Result<Value> {
    let project = plan_project(args)?.to_string();
    let (text, source) = if let Some(site) = args.get("site").and_then(|v| v.as_str()) {
        (site.to_string(), "inline".to_string())
    } else if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
        let text = std::fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
        (text, path.to_string())
    } else {
        return Err("plan_import needs `site` (inline JSON) or `path`".into());
    };
    let site = palpa_plan::site::Site::from_json(&text)
        .map_err(|e| format!("plan_import: {e}"))?;
    let revision = site_revision(&text);
    if let Some(expected) = args.get("revision").and_then(|v| v.as_str()) {
        if !expected.eq_ignore_ascii_case(&revision) {
            return Err(format!(
                "REVISION_CONFLICT: 期望 {expected}，当前内容 revision 为 {revision}"
            ));
        }
    }
    let status = if store.sessions.contains_key(&store_key(&project, &revision)) {
        "unchanged"
    } else {
        "imported"
    };
    let summary = site_summary(&site);
    let pending = site_pending(&site);
    store.insert_session(PlanSession {
        project: project.clone(),
        site,
        revision: revision.clone(),
        source: source.clone(),
        text,
    })?;
    store.set_head(&project, &revision)?;
    Ok(json!({
        "kind": "plan_import",
        "project": project,
        "revision": revision,
        "status": status,
        "source": source,
        "summary": summary,
        "pending": pending,
        "next": ["plan_validate", "plan_analyze"],
    }))
}

fn plan_inspect(args: &Value, store: &PlanStore) -> Result<Value> {
    let session = plan_session(args, store)?;
    Ok(json!({
        "kind": "plan_inspect",
        "project": session.project.as_str(),
        "revision": session.revision.as_str(),
        "source": session.source.as_str(),
        "task": site_summary(&session.site),
        "pending": site_pending(&session.site),
        "note": "Site-level task; the space graph preview remains in `palpa space`",
    }))
}

fn lower_bound(site: &palpa_plan::site::Site) -> Value {
    let partitions =
        site.demand.partition_mm * site.demand.rooms.len().saturating_sub(1) as f64;
    let width_of = |room: &palpa_plan::RoomReq| {
        site.locks
            .iter()
            .find(|lock| lock.room_id == room.id)
            .map(|lock| lock.x1 - lock.x0)
            .unwrap_or_else(|| site.demand.required_room_width(room))
    };
    let required: f64 = site.demand.rooms.iter().map(width_of).sum::<f64>() + partitions;
    let band_mm = site.band.x1 - site.band.x0;
    json!({
        "required_mm": required,
        "band_mm": band_mm,
        "slack_mm": band_mm - required,
        "rooms": site.demand.rooms.len(),
        "partitions_mm": partitions,
        "locked_rooms": site.locks.iter().map(|l| l.room_id.clone()).collect::<Vec<_>>(),
        "door_mm": site.demand.door_mm,
        "door_margin_mm": site.demand.door_margin_mm,
        "door_required_wall_mm": site.demand.door_required_wall_mm(),
        "corridor_height_mm": site.band.corridor_y.1 - site.band.corridor_y.0,
        "clearance_mm": site.band.clearance_mm,
    })
}

fn plan_validate(args: &Value, store: &PlanStore) -> Result<Value> {
    let session = plan_session(args, store)?;
    let site = &session.site;
    let bound = lower_bound(site);
    if let Some(outcome) =
        palpa_plan::precheck(&site.demand, &site.band, &site.locks)
    {
        let mut value = palpa_plan::outcome_json(
            &outcome,
            &site.demand,
            &site.band,
            &site.locks,
            &site.search,
        );
        value["kind"] = json!("plan_validate");
        value["project"] = json!(session.project.as_str());
        value["revision"] = json!(session.revision.as_str());
        value["lower_bound"] = bound;
        value["task"] = site_summary(site);
        value["pending"] = json!(site_pending(site));
        return Ok(value);
    }
    Ok(json!({
        "kind": "plan_validate",
        "project": session.project.as_str(),
        "revision": session.revision.as_str(),
        "status": "valid",
        "scope": "single_band_full_depth",
        "lower_bound": bound,
        "issues": [],
        "task": site_summary(site),
        "pending": site_pending(site),
        "note": "结构校验通过；可行性与通行仍需 plan_analyze",
    }))
}

fn plan_analyze(args: &Value, store: &PlanStore) -> Result<Value> {
    let session = plan_session(args, store)?;
    let site = &session.site;
    let outcome = palpa_plan::solve_locked(
        &site.demand,
        &site.band,
        &site.locks,
        &site.search,
    );
    let mut value = palpa_plan::outcome_json(
        &outcome,
        &site.demand,
        &site.band,
        &site.locks,
        &site.search,
    );
    value["kind"] = json!("plan_analyze");
    value["project"] = json!(session.project.as_str());
    value["revision"] = json!(session.revision.as_str());
    value["source"] = json!(session.source.as_str());
    value["pending"] = json!(site_pending(site));
    Ok(value)
}

const PATCH_PATHS: &[&str] = &[
    "title",
    "band",
    "band.x0",
    "band.x1",
    "band.south_y",
    "band.depth_mm",
    "band.clearance_mm",
    "band.window",
    "band.corridor",
    "band.entry_x",
    "band.obstacles",
    "program",
    "program.rooms",
    "program.partition_mm",
    "program.door_mm",
    "program.step_mm",
    "locks",
    "search",
    "search.max_layouts",
    "search.time_limit_ms",
];

fn json_get(root: &Value, path: &str) -> Option<Value> {
    let mut current = root;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    Some(current.clone())
}

fn json_set(root: &mut Value, path: &str, value: Value) -> Result<()> {
    if !PATCH_PATHS.contains(&path) {
        return Err(format!("PATCH_PATH_UNSUPPORTED: {path}"));
    }
    let parts: Vec<&str> = path.split('.').collect();
    let mut current = root;
    for part in &parts[..parts.len() - 1] {
        current = current
            .get_mut(*part)
            .ok_or_else(|| format!("PATCH_PATH_MISSING: {path}"))?;
    }
    let object = current
        .as_object_mut()
        .ok_or_else(|| format!("PATCH_PATH_NOT_OBJECT: {path}"))?;
    object.insert(parts[parts.len() - 1].to_string(), value);
    Ok(())
}

fn plan_patch(args: &Value, store: &mut PlanStore) -> Result<Value> {
    let project = plan_project(args)?.to_string();
    let base_revision = args
        .get("base_revision")
        .and_then(|v| v.as_str())
        .ok_or("missing `base_revision`")?;
    let base = store
        .sessions
        .get(&store_key(&project, base_revision))
        .cloned()
        .ok_or_else(|| {
            format!("REVISION_NOT_FOUND: {base_revision} 在项目 {project} 中不存在")
        })?;
    let operations = args
        .get("operations")
        .and_then(|v| v.as_array())
        .ok_or("`operations` must be an array")?;
    if operations.is_empty() {
        return Err("`operations` must not be empty".into());
    }
    let dry_run = args
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let request_id = args.get("request_id").and_then(|v| v.as_str());
    let ops_text = serde_json::to_string(operations).map_err(|e| e.to_string())?;
    let digest = crate::sha256_hex(format!("{dry_run}\n{ops_text}").as_bytes());
    let cache_key =
        request_id.map(|id| format!("patch:{project}:{base_revision}:{id}:{dry_run}"));
    if let Some(key) = &cache_key {
        if let Some((seen, result)) = store.requests.get(key) {
            if seen == &digest {
                return Ok(result.clone());
            }
            return Err(format!(
                "REQUEST_CONFLICT: {key} 已用于不同的 patch 内容"
            ));
        }
    }

    // Project-level head: a patch whose base is no longer current is refused
    // with the current revision instead of silently deriving a branch. A
    // retried request id was answered above with its original result.
    if let Some(head) = store.heads.get(&project) {
        if !head.eq_ignore_ascii_case(base_revision) {
            return Err(format!(
                "REVISION_CONFLICT: base_revision {base_revision} 已过期，项目 {project} 当前版本为 {head}；请基于当前版本重新提交（历史 revision 只读，可 inspect/export）"
            ));
        }
    }

    let mut root: Value =
        serde_json::from_str(&base.text).map_err(|e| format!("PATCH_PARSE: {e}"))?;
    let mut affected = Vec::new();
    for (index, operation) in operations.iter().enumerate() {
        let kind = operation
            .get("op")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("operation #{index} has no `op`"))?;
        if kind != "set" {
            return Err(format!(
                "PATCH_OP_UNSUPPORTED: operation #{index} `{kind}`（仅支持 set）"
            ));
        }
        let path = operation
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("operation #{index} has no `path`"))?;
        let value = operation
            .get("value")
            .cloned()
            .ok_or_else(|| format!("operation #{index} has no `value`"))?;
        let before = json_get(&root, path);
        json_set(&mut root, path, value.clone())
            .map_err(|e| format!("operation #{index}: {e}"))?;
        affected.push(json!({
            "path": path,
            "before": before,
            "after": value,
        }));
    }

    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    let site = palpa_plan::site::Site::from_json(&text)
        .map_err(|e| format!("PATCH_INVALID: {e}"))?;
    let revision = site_revision(&text);
    let status = if revision == base_revision {
        "unchanged"
    } else if dry_run {
        "dry_run"
    } else {
        "patched"
    };
    let stored = !dry_run && revision != base_revision;
    if stored {
        store.insert_session(PlanSession {
            project: project.clone(),
            site,
            revision: revision.clone(),
            source: base.source.clone(),
            text,
        })?;
        store.set_head(&project, &revision)?;
    }
    let result = json!({
        "kind": "plan_patch",
        "project": project,
        "base_revision": base_revision,
        "revision": revision,
        "status": status,
        "stored": stored,
        "affected": affected,
        "next": if stored { json!(["plan_validate", "plan_analyze"]) } else { json!([]) },
    });
    if let Some(key) = cache_key {
        store.requests.insert(key, (digest, result.clone()));
    }
    Ok(result)
}

/// Path-free source reference for delivery artifacts: basenames only, so an
/// exported package never carries absolute host paths. `inline`/`restored`
/// markers pass through unchanged.
fn export_source_ref(source: &str) -> String {
    if source == "inline" {
        return "inline".to_string();
    }
    std::path::Path::new(source)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| source.to_string())
}

/// Stable identity of one candidate: its room order plus exact geometry.
fn candidate_identity(c: &palpa_plan::Candidate) -> String {
    let geometry = crate::candidate_geometry_json(c);
    crate::sha256_hex(format!("{}\n{}", c.order.join("\u{1f}"), geometry).as_bytes())
}

/// Original solver ranking (all delivered candidates, in order) with stable
/// candidate ids and geometry. Survives truncation by `k` and single-candidate
/// exports so the original rank is always traceable.
fn original_ranking(outcome: &palpa_plan::Outcome) -> Vec<Value> {
    match outcome {
        palpa_plan::Outcome::Feasible(list) => list
            .iter()
            .enumerate()
            .map(|(i, c)| {
                json!({
                    "rank": i + 1,
                    "candidate_id": candidate_identity(c),
                    "order": c.order,
                    "geometry": crate::candidate_geometry_json(c),
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn geometry_digest(outcome: &palpa_plan::Outcome) -> String {
    let ranking = original_ranking(outcome);
    crate::sha256_hex(serde_json::to_string(&ranking).unwrap_or_default().as_bytes())
}

/// The rule set a job was solved under, recorded next to its result.
fn rules_record(site: &palpa_plan::site::Site) -> Value {
    json!({
        "schema": "palpa-plan-rules-v1",
        "scope": "single_band_full_depth",
        "door": {
            "basis": "effective_clear_opening",
            "door_mm": site.demand.door_mm,
            "door_margin_mm": site.demand.door_margin_mm,
            "door_margin_defaulted": site.door_margin_defaulted,
            "required_wall_mm": site.demand.door_required_wall_mm(),
            "room_width": "max(min_width_mm, door_mm + 2*door_margin_mm)",
            "must_cover_clearance": true,
        },
        "clearance_mm": site.band.clearance_mm,
        "clearance_defaulted": site.clearance_defaulted,
        "corridor_proof": {
            "method": "exact_axis_aligned_slab",
            "lower_bound_inclusive": true,
            "grid_sampling": false,
            "precision_mm": 1e-6,
        },
        "partition_mm": site.demand.partition_mm,
        "step_mm": site.demand.step_mm,
        "max_layouts": site.search.max_layouts,
    })
}

fn verification_record(site: &palpa_plan::site::Site, outcome: &palpa_plan::Outcome) -> Value {
    match outcome {
        palpa_plan::Outcome::Feasible(candidates) => {
            match palpa_plan::verify_for_delivery(
                &site.demand,
                &site.band,
                &site.locks,
                candidates,
            ) {
                Ok(()) => json!({
                    "checker": "palpa_plan::verify_for_delivery",
                    "status": "passed",
                    "candidates_checked": candidates.len(),
                    "checks": ["room_chain", "areas", "locks", "doors", "door_segment",
                               "opening_zones", "clearance_paths", "preferences_scope"],
                }),
                Err(issues) => json!({
                    "checker": "palpa_plan::verify_for_delivery",
                    "status": "failed",
                    "issues": issues.iter().map(|i| json!({"code": i.code, "formula": i.formula})).collect::<Vec<_>>(),
                }),
            }
        }
        other => json!({
            "checker": "palpa_plan::verify_for_delivery",
            "status": "not_applicable",
            "reason": format!("outcome status is {}", other.status()),
        }),
    }
}

fn build_result_record(session: &PlanSession, outcome: &palpa_plan::Outcome) -> Value {
    json!({
        "schema": "palpa-job-result-v1",
        "geometry_digest": geometry_digest(outcome),
        "original_ranking": original_ranking(outcome),
        "rules": rules_record(&session.site),
        "verification": verification_record(&session.site, outcome),
    })
}

fn rerun_hint(job: &PlanJob) -> Value {
    json!({
        "tool": "plan_solve",
        "arguments": {
            "revision": job.revision,
            "project": job.project,
            "k": job.candidate_limit,
            "max_layouts": job.search.max_layouts,
            "time_limit_ms": job.search.time_limit_ms,
            "rerun": true,
        }
    })
}

fn job_candidates(job: &PlanJob) -> Vec<palpa_plan::Candidate> {
    let state = job.state.lock().expect("job state");
    match &state.outcome {
        Some(palpa_plan::Outcome::Feasible(list)) => list
            .iter()
            .take(job.candidate_limit)
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

fn job_summary(job: &PlanJob) -> Value {
    let state = job.state.lock().expect("job state");
    let status = match state.status {
        JobStatus::Running => "running",
        JobStatus::Cancelled => "cancelled",
        JobStatus::NeedsRerun => "needs_rerun",
        JobStatus::Done => state
            .outcome
            .as_ref()
            .map(|outcome| outcome.status())
            .unwrap_or("unknown"),
    };
    let candidates: Vec<Value> = match &state.outcome {
        Some(palpa_plan::Outcome::Feasible(list)) => list
            .iter()
            .take(job.candidate_limit)
            .enumerate()
            .map(|(index, candidate)| {
                json!({
                    "rank": index + 1,
                    "candidate_id": candidate_identity(candidate),
                    "order": candidate.order,
                    "net_area_m2": candidate.net_area_m2,
                    "partition_area_m2": candidate.partition_area_m2,
                    "efficiency": candidate.efficiency,
                    "preferences": {
                        "met": candidate.preferences_met,
                        "total": candidate.preferences_total,
                    },
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut value = json!({
        "kind": "plan_solve",
        "job_id": job.id,
        "project": job.project,
        "revision": job.revision,
        "status": status,
        "terminal": matches!(state.status, JobStatus::Done | JobStatus::Cancelled),
        "search": {
            "max_layouts": job.search.max_layouts,
            "time_limit_ms": job.search.time_limit_ms,
        },
        "candidate_limit": job.candidate_limit,
        "candidates": candidates,
        "parent_job_id": job.parent_job_id,
        "run_index": job.run_index,
        "status_guide": job_status_guide(),
    });
    if let Some(outcome) = &state.outcome {
        match outcome {
            palpa_plan::Outcome::Infeasible(issues)
            | palpa_plan::Outcome::Unsupported(issues)
            | palpa_plan::Outcome::ValidationFailed(issues) => {
                value["issues"] = json!(issues
                    .iter()
                    .map(|issue| json!({"code": issue.code, "refs": issue.refs}))
                    .collect::<Vec<_>>());
            }
            palpa_plan::Outcome::Unknown {
                explored,
                total,
                reason,
                detail,
            } => {
                let mut progress = json!({
                    "layouts_evaluated": u64::try_from(*explored).unwrap_or(u64::MAX),
                    "layouts_total": u64::try_from(*total).unwrap_or(u64::MAX),
                    "reason": reason,
                });
                if let Some(detail) = detail {
                    progress["detail"] = detail.clone();
                }
                value["progress"] = progress;
            }
            palpa_plan::Outcome::Feasible(_) => {}
        }
    }
    if let Some(record) = &state.record {
        value["result_record"] = record.clone();
    }
    if state.status == JobStatus::NeedsRerun {
        value["notice"] = json!(
            "JOB_RESULT_MISSING: 存档只有请求没有结果，未自动重算；调用 plan_solve 且 rerun=true 生成独立运行记录"
        );
        value["rerun"] = rerun_hint(job);
    }
    value
}

fn plan_solve(args: &Value, store: &mut PlanStore) -> Result<Value> {
    let session = plan_session(args, store)?;
    let k = args.get("k").and_then(|v| v.as_u64()).unwrap_or(3);
    if k == 0 {
        return Err("`k` must be positive".into());
    }
    let candidate_limit = k.min(3) as usize;
    let mut search = session.site.search.clone();
    if let Some(max) = args.get("max_layouts").and_then(|v| v.as_u64()) {
        if max == 0 {
            return Err("`max_layouts` must be positive".into());
        }
        search.max_layouts = max as usize;
    }
    if let Some(limit) = args.get("time_limit_ms").and_then(|v| v.as_u64()) {
        if limit == 0 {
            return Err("`time_limit_ms` must be positive".into());
        }
        search.time_limit_ms = Some(limit);
    }
    let rerun = args.get("rerun").and_then(|v| v.as_bool()).unwrap_or(false);
    let base_job_id = crate::sha256_hex(
        format!(
            "palpa-job-v1\n{}\n{}\n{}\n{}\n{:?}",
            session.project,
            session.revision,
            candidate_limit,
            search.max_layouts,
            search.time_limit_ms
        )
        .as_bytes(),
    );
    let existing = store.jobs.get(&base_job_id).cloned();
    if !rerun {
        if let Some(existing) = &existing {
            // Existing job ids are returned as recorded. A needs_rerun record
            // stays needs_rerun until the caller asks explicitly for a rerun.
            return Ok(job_summary(existing));
        }
    }
    let (job_id, parent_job_id, run_index) = if rerun {
        // Re-solving always creates an independent run record with a new id.
        let parent = existing
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_else(|| base_job_id.clone());
        let run_index = existing.as_ref().map(|job| job.run_index + 1).unwrap_or(1);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let id = crate::sha256_hex(
            format!("palpa-job-rerun-v1\n{parent}\n{run_index}\n{nanos}").as_bytes(),
        );
        (id, Some(parent), run_index)
    } else {
        (base_job_id.clone(), None, 0)
    };
    let job = PlanJob {
        id: job_id.clone(),
        project: session.project.clone(),
        revision: session.revision.clone(),
        search,
        candidate_limit,
        cancel: Arc::new(AtomicBool::new(false)),
        state: Arc::new(Mutex::new(JobState {
            status: JobStatus::Running,
            outcome: None,
            record: None,
        })),
        store_dir: store.dir.clone(),
        parent_job_id,
        run_index,
    };
    let summary = job_summary(&job);
    store.insert_job(job.clone())?;
    let worker = job.clone();
    let worker_session = session.clone();
    std::thread::spawn(move || {
        let outcome = palpa_plan::solve_locked_with_cancel(
            &worker_session.site.demand,
            &worker_session.site.band,
            &worker_session.site.locks,
            &worker.search,
            Some(&worker.cancel),
        );
        let cancelled = worker.cancel.load(Ordering::Relaxed);
        let record = build_result_record(&worker_session, &outcome);
        {
            let mut state = worker.state.lock().expect("job state");
            state.outcome = Some(outcome);
            state.record = Some(record);
            state.status = if cancelled {
                JobStatus::Cancelled
            } else {
                JobStatus::Done
            };
        }
        // Persist the terminal result so a new process restores it instead of
        // re-solving.
        if let Some(dir) = &worker.store_dir {
            let _ = persist_job_under(dir, &worker);
        }
    });
    Ok(summary)
}

fn plan_job(args: &Value, store: &mut PlanStore) -> Result<Value> {
    let project = plan_project(args)?;
    let job_id = args
        .get("job_id")
        .and_then(|v| v.as_str())
        .ok_or("missing `job_id`")?;
    let (revision, job_project) = {
        let job = store
            .jobs
            .get(job_id)
            .ok_or_else(|| format!("JOB_NOT_FOUND: {job_id}"))?;
        (job.revision.clone(), job.project.clone())
    };
    if job_project != project {
        return Err(format!(
            "PROJECT_MISMATCH: job {job_id} 属于项目 {job_project}，当前项目 {project}"
        ));
    }
    let session = store
        .sessions
        .get(&store_key(project, &revision))
        .cloned()
        .ok_or_else(|| format!("REVISION_NOT_FOUND: {revision}"))?;
    let job = store.jobs.get(job_id).expect("job was just found");
    let cancel_requested = args
        .get("cancel")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let state = job.state.lock().expect("job state");
    let needs_rerun = state.status == JobStatus::NeedsRerun;
    let was_running = state.status == JobStatus::Running;
    if cancel_requested && !needs_rerun {
        job.cancel.store(true, Ordering::Relaxed);
    }
    let status = match (state.status, cancel_requested) {
        (JobStatus::NeedsRerun, _) => "needs_rerun",
        (JobStatus::Running, true) => "cancelling",
        (JobStatus::Running, false) => "running",
        (_, true) => "cancelled",
        (JobStatus::Cancelled, false) => "cancelled",
        (JobStatus::Done, false) => state
            .outcome
            .as_ref()
            .map(|outcome| outcome.status())
            .unwrap_or("unknown"),
    };
    let mut value = if let Some(outcome) = &state.outcome {
        let mut value = palpa_plan::outcome_json(
            outcome,
            &session.site.demand,
            &session.site.band,
            &session.site.locks,
            &job.search,
        );
        if let Some(candidates) = value["candidates"].as_array_mut() {
            candidates.truncate(job.candidate_limit);
        }
        value
    } else if needs_rerun {
        json!({
            "status": "needs_rerun",
            "candidates": [],
            "issues": [],
            "progress": { "state": "needs_rerun" },
        })
    } else {
        json!({
            "status": "running",
            "candidates": [],
            "issues": [],
            "progress": { "state": "running" },
        })
    };
    value["kind"] = json!("plan_job");
    value["job_id"] = json!(job.id);
    value["project"] = json!(job.project);
    value["revision"] = json!(job.revision);
    value["status"] = json!(status);
    value["cancelled"] = json!(job.cancel.load(Ordering::Relaxed));
    value["terminal"] = json!(matches!(
        state.status,
        JobStatus::Done | JobStatus::Cancelled
    ));
    value["parent_job_id"] = json!(job.parent_job_id);
    value["run_index"] = json!(job.run_index);
    value["status_guide"] = job_status_guide();
    if let Some(record) = &state.record {
        value["result_record"] = record.clone();
    }
    if needs_rerun {
        value["notice"] = json!(
            "JOB_RESULT_MISSING: 存档只有请求没有结果，未自动重算；调用 plan_solve 且 rerun=true 生成独立运行记录"
        );
        value["rerun"] = rerun_hint(job);
    }
    if cancel_requested && was_running {
        value["sync_note"] = json!("取消已请求；求解器在下一个布局检查点停止");
    } else if status == "cancelled" && state.status == JobStatus::Cancelled {
        value["sync_note"] = json!("取消保留已产出的结果和诊断，不回滚");
    }
    drop(state);
    store.persist_job(job)?;
    Ok(value)
}

fn plan_compare(args: &Value, store: &PlanStore) -> Result<Value> {
    let project = plan_project(args)?;
    let baseline_id = args
        .get("baseline")
        .and_then(|v| v.as_str())
        .ok_or("missing `baseline` job id")?;
    let baseline = store
        .jobs
        .get(baseline_id)
        .ok_or_else(|| format!("JOB_NOT_FOUND: {baseline_id}"))?;
    if baseline.project != project {
        return Err(format!(
            "PROJECT_MISMATCH: baseline job {baseline_id} 属于项目 {}",
            baseline.project
        ));
    }
    let baseline_candidates = job_candidates(baseline);
    let Some(base) = baseline_candidates.first() else {
        return Ok(json!({
            "kind": "plan_compare",
            "status": "incomparable",
            "baseline": baseline_id,
            "reason": format!("baseline status is {}", baseline.label()),
            "diffs": [],
            "incompatible": [],
        }));
    };
    let ids = args
        .get("candidates")
        .and_then(|v| v.as_array())
        .ok_or("`candidates` must be an array of job ids")?;
    let mut diffs = Vec::new();
    let mut incompatible = Vec::new();
    for id in ids {
        let Some(id) = id.as_str() else {
            incompatible.push(json!({"error": "candidate id must be a string"}));
            continue;
        };
        let Some(job) = store.jobs.get(id) else {
            incompatible.push(json!({"job_id": id, "error": "JOB_NOT_FOUND"}));
            continue;
        };
        if job.project != project {
            incompatible.push(json!({
                "job_id": id,
                "error": "PROJECT_MISMATCH",
                "project": job.project,
            }));
            continue;
        }
        let candidates = job_candidates(job);
        let Some(candidate) = candidates.first() else {
            incompatible.push(json!({
                "job_id": id,
                "status": job.label(),
                "error": "no feasible candidate",
            }));
            continue;
        };
        diffs.push(palpa_plan::diff::between(1, base, 1, candidate).to_json());
    }
    Ok(json!({
        "kind": "plan_compare",
        "project": project,
        "status": if diffs.is_empty() { "incomparable" } else { "compared" },
        "baseline": baseline_id,
        "diffs": diffs,
        "incompatible": incompatible,
    }))
}

fn plan_export(args: &Value, store: &PlanStore) -> Result<Value> {
    let project = plan_project(args)?;
    let job_id = args
        .get("job_id")
        .and_then(|v| v.as_str())
        .ok_or("missing `job_id`")?;
    let job = store
        .jobs
        .get(job_id)
        .ok_or_else(|| format!("JOB_NOT_FOUND: {job_id}"))?;
    if job.project != project {
        return Err(format!(
            "PROJECT_MISMATCH: job {job_id} 属于项目 {}",
            job.project
        ));
    }
    let session = store
        .sessions
        .get(&store_key(project, &job.revision))
        .cloned()
        .ok_or_else(|| format!("REVISION_NOT_FOUND: {}", job.revision))?;
    let (full_outcome, job_record) = {
        let state = job.state.lock().expect("job state");
        (state.outcome.clone(), state.record.clone())
    };
    let Some(full_outcome) = full_outcome else {
        if job.label() == "running" {
            return Err(format!("JOB_RUNNING: job {job_id} has not finished"));
        }
        // Old archive or interrupted run: never export what was not recorded,
        // and never silently re-solve here.
        return Err(format!(
            "JOB_RESULT_MISSING: job {job_id} 存档只有请求没有结果，未自动重算；请用 plan_solve {} 显式重跑生成独立运行记录",
            rerun_hint(job)
        ));
    };
    let limited: Vec<palpa_plan::Candidate> = match &full_outcome {
        palpa_plan::Outcome::Feasible(list) => list
            .iter()
            .take(job.candidate_limit)
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    if limited.is_empty() {
        let status = job.label();
        return Err(format!("NOT_FEASIBLE: job {job_id} status is {status}"));
    }
    let dir = std::path::PathBuf::from(
        args.get("dir")
            .and_then(|v| v.as_str())
            .ok_or("missing `dir`")?,
    );
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;

    let selected = args
        .get("candidate")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize);
    let selected_candidate = match selected {
        Some(index) if index == 0 || index > limited.len() => {
            return Err(format!("CANDIDATE_NOT_FOUND: #{index}"));
        }
        Some(index) => Some((index, limited[index - 1].clone())),
        None => None,
    };
    let export_outcome = match &selected_candidate {
        Some((_, candidate)) => palpa_plan::Outcome::Feasible(vec![candidate.clone()]),
        None => palpa_plan::Outcome::Feasible(limited.clone()),
    };

    let site = &session.site;
    // Delivery gate: every exported candidate is re-checked from site geometry
    // before any file is written. A failed recheck blocks JSON/SVG/DXF too.
    if let palpa_plan::Outcome::Feasible(candidates) = &export_outcome {
        if let Err(issues) = palpa_plan::verify_for_delivery(
            &site.demand,
            &site.band,
            &site.locks,
            candidates,
        ) {
            return Err(format!(
                "VALIDATION_FAILED: 候选未通过独立复核，禁止导出：{}",
                issues
                    .iter()
                    .map(|i| format!("{}: {}", i.code, i.formula))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
    }

    // Original ranking is recorded in full (all solver candidates), so even a
    // single-candidate export can be traced back to its original rank.
    let ranking = original_ranking(&full_outcome);
    let origin_total = match &full_outcome {
        palpa_plan::Outcome::Feasible(list) => list.len(),
        _ => 0,
    };
    let selection = json!({
        "job_id": job.id,
        "project": job.project,
        "revision": session.revision,
        "candidate": selected,
        "candidate_limit": job.candidate_limit,
        "candidate_id": selected_candidate.as_ref().map(|(_, c)| candidate_identity(c)),
        "original_rank": selected,
        "original_order": selected_candidate.as_ref().map(|(_, c)| c.order.clone()),
        "original_total": origin_total,
        "original_ranking": ranking,
    });
    let record = job_record.unwrap_or_else(|| build_result_record(&session, &full_outcome));

    let mut formats: Vec<String> = match args.get("formats").and_then(|v| v.as_array()) {
        Some(list) => list
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        None => ["json", "svg", "csv", "dxf", "manifest"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
    };
    if formats.is_empty() {
        return Err("`formats` must not be empty".into());
    }
    formats.sort();
    formats.dedup();
    for format in &formats {
        if !["json", "svg", "csv", "dxf", "manifest"].contains(&format.as_str()) {
            return Err(format!("FORMAT_UNSUPPORTED: {format}"));
        }
    }

    let mut files: Vec<Value> = Vec::new();
    let mut verification: Vec<Value> = Vec::new();
    let mut write = |name: &str, role: &str, bytes: &[u8]| -> Result<()> {
        let path = dir.join(name);
        std::fs::write(&path, bytes)
            .map_err(|e| format!("write {}: {e}", path.display()))?;
        files.push(json!({
            "role": role,
            // Relative to `dir`: a delivery package never embeds host paths.
            "path": name,
            "bytes": bytes.len(),
            "sha256": crate::sha256_hex(bytes),
        }));
        Ok(())
    };

    if formats.iter().any(|f| f == "json") {
        let mut value = palpa_plan::outcome_json(
            &export_outcome,
            &site.demand,
            &site.band,
            &site.locks,
            &job.search,
        );
        value["job_id"] = json!(job.id);
        value["revision"] = json!(session.revision);
        value["source"] = json!(export_source_ref(&session.source));
        value["path_scope"] = json!({"files": "relative_to_export_dir", "source": "basename"});
        value["selection"] = selection.clone();
        value["result_record"] = record.clone();
        let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        write("plan.json", "json", text.as_bytes())?;
    }
    if formats.iter().any(|f| f == "svg") {
        // F6: only a named candidate is a selection; a whole-set export is a
        // draft and stays watermarked.
        let stamp = match &selected_candidate {
            Some((index, _)) => {
                palpa_plan::sheet::SheetStamp::confirmed(format!("{}#{index}", job.id))
            }
            None => palpa_plan::sheet::SheetStamp::draft("导出未指定候选"),
        };
        let svg = palpa_plan::sheet::sheet_svg(
            &export_outcome,
            &site.demand,
            &site.band,
            &site.locks,
            "方案导出",
            &stamp,
        );
        write("plan.svg", "svg", svg.as_bytes())?;
    }
    if formats.iter().any(|f| f == "csv") {
        let csv = palpa_plan::sheet::rooms_csv(&[("export", &export_outcome)]);
        write("plan.csv", "csv", csv.as_bytes())?;
    }
    if formats.iter().any(|f| f == "dxf") {
        let panels = crate::scheme_panels(
            &site.demand,
            &site.band,
            &site.locks,
            &export_outcome,
        );
        let (drawing, report) =
            palpa_cad::scheme::build(&panels).map_err(|e| format!("DXF_BUILD: {e}"))?;
        let bytes = palpa_cad::dxf::encode(&drawing).map_err(|e| format!("DXF_ENCODE: {e}"))?;
        let back = palpa_cad::dxf::read(&bytes, "plan.dxf")
            .map_err(|e| format!("DXF_READ_BACK: {e}"))?;
        let read_back = back.model.iter().count();
        if read_back != report.entities {
            return Err(format!(
                "DXF_READ_BACK_MISMATCH: wrote {}, read {read_back}",
                report.entities
            ));
        }
        write("plan.dxf", "dxf", &bytes)?;
        verification.push(json!({
            "path": "plan.dxf",
            "written_entities": report.entities,
            "read_back_entities": read_back,
        }));
    }

    let demand_json = json!({
        "rooms": site.demand.rooms.iter().map(|room| json!({
            "id": room.id,
            "kind": room.kind.label(),
            "min_width_mm": room.min_width_mm,
            "prefer_window": room.prefer_window,
        })).collect::<Vec<_>>(),
        "partition_mm": site.demand.partition_mm,
        "door_mm": site.demand.door_mm,
        "door_margin_mm": site.demand.door_margin_mm,
        "door_required_wall_mm": site.demand.door_required_wall_mm(),
        "door_basis": "effective_clear_opening",
        "step_mm": site.demand.step_mm,
    });
    let demand_sha = crate::sha256_hex(demand_json.to_string().as_bytes());
    let mut manifest_value = crate::manifest_json(crate::ManifestInput {
        title: &site.title,
        source: json!({
            "type": "site",
            "path": export_source_ref(&session.source),
            "project": session.project,
            "revision": session.revision,
            "job_id": job.id,
            "candidate": selected,
            "candidate_id": selection["candidate_id"],
            "original_rank": selected,
        }),
        transform: json!({"type": "identity", "units": "mm"}),
        demand: &demand_json,
        demand_sha256: &demand_sha,
        band: &site.band,
        locks: &site.locks,
        search: &job.search,
        outcome: &export_outcome,
        files: &files,
        verification: &verification,
        declared_site: true,
        clearance_defaulted: site.clearance_defaulted,
        door_margin_defaulted: site.door_margin_defaulted,
    });
    manifest_value["selection"] = selection.clone();
    manifest_value["original_ranking"] = json!(ranking);
    manifest_value["result_record"] = record.clone();
    manifest_value["path_scope"] = json!({
        "files": "relative_to_export_dir",
        "source": "basename",
    });
    let mut manifest_path = None;
    if formats.iter().any(|f| f == "manifest") {
        let path = dir.join("manifest.json");
        let text = serde_json::to_string_pretty(&manifest_value)
            .map_err(|e| format!("manifest: {e}"))?;
        std::fs::write(&path, text)
            .map_err(|e| format!("write {}: {e}", path.display()))?;
        manifest_path = Some(path);
    }

    Ok(json!({
        "kind": "plan_export",
        "job_id": job.id,
        "project": job.project,
        "revision": session.revision,
        "dir": dir.display().to_string(),
        "report_version": "1.0",
        "selection": selection,
        "result_record": record,
        "files": files,
        "manifest": manifest_path.map(|p| p.display().to_string()),
        "losses": manifest_value["losses"],
        "verification": verification,
    }))
}

fn call_plan(name: &str, args: &Value, store: &mut PlanStore) -> Result<Value> {
    let project = plan_project(args)?;
    let role = store.role_for(project);
    match name {
        "patch" => {
            if !role.can_plan() {
                return Err(format!(
                    "PERMISSION_DENIED: role {} cannot call plan_patch in project {project}",
                    role.label()
                ));
            }
            plan_patch(args, store)
        }
        "solve" => {
            if !role.can_plan() {
                return Err(format!(
                    "PERMISSION_DENIED: role {} cannot call plan_solve in project {project}",
                    role.label()
                ));
            }
            plan_solve(args, store)
        }
        "export" => {
            if !role.can_export() {
                return Err(format!(
                    "PERMISSION_DENIED: role {} cannot call plan_export in project {project}",
                    role.label()
                ));
            }
            plan_export(args, store)
        }
        "job" => {
            let cancel = args
                .get("cancel")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if cancel && !role.can_plan() {
                return Err(format!(
                    "PERMISSION_DENIED: role {} cannot cancel a job in project {project}",
                    role.label()
                ));
            }
            plan_job(args, store)
        }
        "import" => plan_import(args, store),
        "inspect" => plan_inspect(args, store),
        "validate" => plan_validate(args, store),
        "analyze" => plan_analyze(args, store),
        "compare" => plan_compare(args, store),
        other => Err(format!("unknown tool `plan_{other}`")),
    }
}

fn call(
    name: &str,
    args: &Value,
    docs: &mut HashMap<String, Arc<Doc>>,
    reg: &Registry,
    plan_store: &mut PlanStore,
) -> Result<Value> {
    if let Some(plan) = name.strip_prefix("plan_") {
        return call_plan(plan, args, plan_store);
    }
    let path = require(args, "path")?;
    if name == "cad_scene" {
        let file = Path::new(path);
        let hash = || std::fs::read(file).map(|b| crate::sha256_hex(&b)).map_err(|e| e.to_string());
        let source = hash()?;
        let input = space_input(file, reg)?;
        if hash()? != source {
            return Err("REVISION_CONFLICT: drawing changed during read".into());
        }
        let revision = crate::space_revision(&source, "", "");
        return palpa_plan::scene::preview(
            &source, &revision, &input.walls, &input.openings, &input.scene_skips(), args,
        );
    }
    let doc = get_doc(docs, reg, path)?;
    match name {
        "cad_open" => {
            let mut classes: BTreeMap<String, usize> = BTreeMap::new();
            for o in &doc.objects {
                *classes.entry(o.class.clone()).or_insert(0) += 1;
            }
            let verified = doc.objects.iter().filter(|o| o.verified).count();
            Ok(json!({
                "path": doc.path.display().to_string(),
                "version": doc.version,
                "objects": doc.objects.len(),
                "verified": verified,
                "classes": classes,
            }))
        }
        "cad_list" => {
            let class = args.get("class").and_then(|v| v.as_str());
            let layer = args.get("layer").and_then(|v| v.as_str());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
            let items: Vec<Value> = doc
                .objects
                .iter()
                .filter(|o| class.is_none_or(|c| o.class.eq_ignore_ascii_case(c)))
                .filter(|o| layer.is_none_or(|l| o.layer.as_deref() == Some(l)))
                .take(limit)
                .map(object_json)
                .collect();
            Ok(json!({ "count": items.len(), "objects": items }))
        }
        "cad_get" => {
            let handle = require(args, "handle")?;
            let o = doc
                .objects
                .iter()
                .find(|o| o.handle.eq_ignore_ascii_case(handle))
                .ok_or_else(|| format!("no object {handle}"))?;
            let mut fields = serde_json::Map::new();
            for (k, v) in &o.fields {
                fields.insert(k.clone(), v.clone());
            }
            Ok(json!({
                "handle": o.handle,
                "class": o.class,
                "layer": o.layer,
                "variant": o.variant,
                "verified": o.verified,
                "fields": fields,
            }))
        }
        "cad_query" => {
            let class = args.get("class").and_then(|v| v.as_str());
            let layer = args.get("layer").and_then(|v| v.as_str());
            let has_field = args.get("has_field").and_then(|v| v.as_str());
            let num_arg = |k: &str| args.get(k).and_then(|v| v.as_f64());
            let (min_x, max_x, min_y, max_y) =
                (num_arg("min_x"), num_arg("max_x"), num_arg("min_y"), num_arg("max_y"));
            let near = match (num_arg("near_x"), num_arg("near_y")) {
                (Some(x), Some(y)) => Some((x, y, num_arg("radius").unwrap_or(f64::INFINITY))),
                _ => None,
            };
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
            let base = doc
                .objects
                .iter()
                .filter(|o| class.is_none_or(|c| o.class.eq_ignore_ascii_case(c)))
                .filter(|o| layer.is_none_or(|l| o.layer.as_deref() == Some(l)))
                .filter(|o| has_field.is_none_or(|f| o.fields.contains_key(f)))
                .filter(|o| {
                    if min_x.is_none() && max_x.is_none() && min_y.is_none() && max_y.is_none() {
                        return true;
                    }
                    let Some((x, y)) = o.anchor() else { return false };
                    min_x.is_none_or(|v| x >= v)
                        && max_x.is_none_or(|v| x <= v)
                        && min_y.is_none_or(|v| y >= v)
                        && max_y.is_none_or(|v| y <= v)
                });
            let mut items: Vec<(f64, Value)> = Vec::new();
            for o in base {
                let mut v = object_json(o);
                if let Some((x, y)) = o.anchor() {
                    v["anchor"] = json!([x, y]);
                }
                if let Some((nx, ny, r)) = near {
                    let Some((x, y)) = o.anchor() else { continue };
                    let d = ((x - nx).powi(2) + (y - ny).powi(2)).sqrt();
                    if d > r {
                        continue;
                    }
                    v["distance_mm"] = json!(d);
                    items.push((d, v));
                } else {
                    items.push((0.0, v));
                }
            }
            if near.is_some() {
                items.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            let items: Vec<Value> = items.into_iter().take(limit).map(|(_, v)| v).collect();
            Ok(json!({ "count": items.len(), "objects": items }))
        }
        "cad_stats" => {
            let mut classes: BTreeMap<String, (usize, usize)> = BTreeMap::new();
            let mut layers: BTreeMap<String, usize> = BTreeMap::new();
            for o in &doc.objects {
                let e = classes.entry(o.class.clone()).or_insert((0, 0));
                e.0 += 1;
                if o.verified {
                    e.1 += 1;
                }
                *layers
                    .entry(o.layer.clone().unwrap_or_else(|| "<none>".into()))
                    .or_insert(0) += 1;
            }
            let classes: BTreeMap<String, Value> = classes
                .into_iter()
                .map(|(k, (n, v))| (k, json!({ "objects": n, "verified": v })))
                .collect();
            Ok(json!({
                "path": doc.path.display().to_string(),
                "version": doc.version,
                "classes": classes,
                "layers": layers,
            }))
        }
        "cad_distance" => {
            let a = require(args, "a")?;
            let b = require(args, "b")?;
            let find = |h: &str| {
                doc.objects
                    .iter()
                    .find(|o| o.handle.eq_ignore_ascii_case(h))
                    .ok_or_else(|| format!("no object {h}"))
            };
            let (oa, ob) = (find(a)?, find(b)?);
            let (Some((x1, y1)), Some((x2, y2))) = (oa.anchor(), ob.anchor()) else {
                return Err(format!(
                    "{} or {} has no decoded anchor point",
                    oa.handle, ob.handle
                ));
            };
            Ok(json!({
                "a": oa.handle, "b": ob.handle,
                "distance_mm": ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt(),
                "dx": x2 - x1, "dy": y2 - y1,
            }))
        }
        "cad_measure" => {
            let kind = require(args, "kind")?;
            let class = args.get("class").and_then(|v| v.as_str());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(500) as usize;
            let selected =
                |o: &Object| class.is_none_or(|c| o.class.eq_ignore_ascii_case(c));
            match kind {
                "wall_length" | "wall_area" => {
                    let mut rows = Vec::new();
                    let mut total = 0.0f64;
                    let mut skipped = 0usize;
                    for o in doc
                        .objects
                        .iter()
                        .filter(|o| selected(o) && o.wall.is_some())
                    {
                        if rows.len() >= limit {
                            break;
                        }
                        let Some(w) = &o.wall else {
                            skipped += 1;
                            continue;
                        };
                        let length = w.length();
                        if kind == "wall_area" {
                            let area = length * w.height;
                            total += area;
                            rows.push(json!({
                                "handle": o.handle, "layer": o.layer, "verified": o.verified,
                                "length_mm": length, "height_mm": w.height,
                                "area_mm2": area,
                                "thickness_mm": o.wall_thickness(),
                            }));
                        } else {
                            total += length;
                            rows.push(json!({
                                "handle": o.handle, "layer": o.layer, "verified": o.verified,
                                "length_mm": length,
                                "thickness_mm": o.wall_thickness(),
                            }));
                        }
                    }
                    let (unit, basis) = if kind == "wall_area" {
                        ("mm2", "TDbWall v=10 blob: axis length x +0x1a0 height (3000.0); gross area, openings not subtracted")
                    } else {
                        ("mm", "TDbWall v=10 blob axis (ARX-confirmed; T3 oracle start 54/134, end 55/134)")
                    };
                    Ok(json!({
                        "kind": kind, "unit": unit, "basis": basis,
                        "count": rows.len(), "skipped": skipped,
                        "total": total, "objects": rows,
                    }))
                }
                "opening_area" => {
                    let mut rows = Vec::new();
                    let mut total = 0.0f64;
                    let mut skipped = 0usize;
                    for o in doc
                        .objects
                        .iter()
                        .filter(|o| selected(o) && o.class == "TCH_OPENING")
                    {
                        if rows.len() >= limit {
                            break;
                        }
                        let (Some(w), Some(h)) = (num(o, "width"), num(o, "height")) else {
                            skipped += 1;
                            continue;
                        };
                        let area = w * h;
                        total += area;
                        let kind = match num(o, "insert_z") {
                            Some(z) if z > 0.0 => "window",
                            _ => "door",
                        };
                        rows.push(json!({
                            "handle": o.handle, "layer": o.layer, "verified": o.verified,
                            "kind": kind, "width_mm": w, "height_mm": h, "area_mm2": area,
                            "sill_mm": num(o, "insert_z"),
                        }));
                    }
                    Ok(json!({
                        "kind": kind, "unit": "mm2",
                        "basis": "TDbOpening v=5 fields width/height (T3 oracle width 40/40)",
                        "count": rows.len(), "skipped": skipped,
                        "total": total, "objects": rows,
                    }))
                }
                other => Err(format!(
                    "unknown measure kind `{other}` (wall_length | wall_area | opening_area)"
                )),
            }
        }
        "cad_bbox" => {
            let class = args.get("class").and_then(|v| v.as_str());
            let layer = args.get("layer").and_then(|v| v.as_str());
            let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
            let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            let (mut covered, mut skipped) = (0usize, 0usize);
            let keep = |o: &Object| {
                class.is_none_or(|c| o.class.eq_ignore_ascii_case(c))
                    && layer.is_none_or(|l| o.layer.as_deref() == Some(l))
            };
            for o in doc.objects.iter().filter(|o| keep(o)) {
                let mut pts = Vec::new();
                if let Some(a) = o.anchor() {
                    pts.push(a);
                }
                if let Some(w) = &o.wall {
                    pts.push((w.start[0], w.start[1]));
                    pts.push((w.end[0], w.end[1]));
                }
                if pts.is_empty() {
                    skipped += 1;
                    continue;
                }
                covered += 1;
                for (x, y) in pts {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
            if covered == 0 {
                return Err("no object in the selection has a decoded anchor".into());
            }
            // Which objects define the extremes, so an agent can spot and
            // exclude outliers (legend walls near the origin are a real case).
            let mut extremes: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            for o in doc.objects.iter().filter(|o| keep(o)) {
                let mut pts = Vec::new();
                if let Some(a) = o.anchor() {
                    pts.push(a);
                }
                if let Some(w) = &o.wall {
                    pts.push((w.start[0], w.start[1]));
                    pts.push((w.end[0], w.end[1]));
                }
                for (x, y) in pts {
                    for (key, hit) in [
                        ("min_x", x <= min_x),
                        ("max_x", x >= max_x),
                        ("min_y", y <= min_y),
                        ("max_y", y >= max_y),
                    ] {
                        if hit {
                            extremes.entry(key).or_default().push(&o.handle);
                        }
                    }
                }
            }
            Ok(json!({
                "min": [min_x, min_y], "max": [max_x, max_y],
                "width_mm": max_x - min_x, "height_mm": max_y - min_y,
                "covered": covered, "skipped": skipped,
                "extremes": extremes,
                "basis": "insertion points + wall axis endpoints (mm, WCS)",
            }))
        }
        other => Err(format!("unknown tool `{other}`")),
    }
}

fn respond(out: &mut impl Write, id: Value, result: Result<Value>) -> std::io::Result<()> {
    let msg = match result {
        Ok(v) => json!({ "jsonrpc": "2.0", "id": id, "result": v }),
        Err(e) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32603, "message": e }
        }),
    };
    writeln!(out, "{msg}")?;
    out.flush()
}

fn authenticate(
    path: Option<&Path>,
    token: Option<&str>,
    fallback: &str,
) -> Result<String> {
    let Some(path) = path else {
        return Ok(fallback.to_string());
    };
    let Some(token) = token.filter(|token| !token.is_empty()) else {
        return Err("AUTH_REQUIRED: --auth requires --token or PALPA_MCP_TOKEN".into());
    };
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("AUTH_READ: {}: {e}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("AUTH_PARSE: {e}"))?;
    let tokens = value
        .get("tokens")
        .and_then(|v| v.as_object())
        .ok_or("AUTH_INVALID: the document needs a `tokens` object")?;
    tokens
        .get(token)
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| "AUTH_INVALID: unknown token".to_string())
}

/// Serve MCP over stdin/stdout until EOF.
pub fn serve(
    schema_dir: &Path,
    store_dir: Option<&Path>,
    role: &str,
    principal: &str,
    acl_path: Option<&Path>,
    auth_path: Option<&Path>,
    token: Option<&str>,
) -> Result<()> {
    let reg = Registry::load_dir(schema_dir).map_err(|e| e.to_string())?;
    let role = PlanRole::parse(role)?;
    let principal = authenticate(auth_path, token, principal)?;
    let mut docs: HashMap<String, Arc<Doc>> = HashMap::new();
    let mut plan_store = PlanStore::load(
        store_dir.map(Path::to_path_buf),
        role,
        &principal,
        acl_path,
    )?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or_default();
        // Notifications carry no id and must not be answered.
        let Some(id) = id else { continue };
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        match method {
            "initialize" => {
                let result = json!({
                    "protocolVersion": params
                        .get("protocolVersion")
                        .and_then(|v| v.as_str())
                        .unwrap_or("2024-11-05"),
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "palpa", "version": env!("CARGO_PKG_VERSION") }
                });
                respond(&mut stdout, id, Ok(result)).map_err(|e| e.to_string())?;
            }
            "ping" => respond(&mut stdout, id, Ok(json!({}))).map_err(|e| e.to_string())?,
            "tools/list" => {
                respond(&mut stdout, id, Ok(json!({ "tools": tools() })))
                    .map_err(|e| e.to_string())?;
            }
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let outcome = call(name, &args, &mut docs, &reg, &mut plan_store);
                let is_plan_tool = name.starts_with("plan_");
                let result = match outcome {
                    Ok(v) => {
                        let text = serde_json::to_string_pretty(&v).unwrap_or_default();
                        let mut result = json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": false
                        });
                        // Text content stays for existing callers; plan tools
                        // additionally return schema-described structuredContent.
                        if is_plan_tool || name == "cad_scene" {
                            result["structuredContent"] = v;
                        }
                        result
                    }
                    Err(e) => json!({
                        "content": [{ "type": "text", "text": e }],
                        "isError": true
                    }),
                };
                respond(&mut stdout, id, Ok(result)).map_err(|e| e.to_string())?;
            }
            other => {
                let msg = json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32601, "message": format!("unknown method {other}") }
                });
                writeln!(stdout, "{msg}").map_err(|e| e.to_string())?;
                stdout.flush().map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(handle: &str, verified: bool) -> Object {
        Object {
            handle: handle.into(),
            class: "TCH_WALL".into(),
            layer: Some("WALL".into()),
            variant: Some("v10".into()),
            verified,
            fields: BTreeMap::new(),
            wall: Some(palpa_dwg::wallgeom::WallGeom {
                start: [0.0, 0.0, 0.0],
                end: [600.0, 0.0, 0.0],
                height: 3000.0,
                faces: [50.0, 50.0],
                flags: 0,
            }),
        }
    }

    fn opening(handle: &str, verified: bool, fields: BTreeMap<String, Value>) -> Object {
        Object {
            handle: handle.into(),
            class: "TCH_OPENING".into(),
            layer: Some("WINDOW".into()),
            variant: Some("v5".into()),
            verified,
            fields,
            wall: None,
        }
    }

    fn fields(kind: f64) -> BTreeMap<String, Value> {
        let mut m = BTreeMap::new();
        m.insert("insert_x".into(), json!(1000.0));
        m.insert("insert_y".into(), json!(500.0));
        m.insert("width".into(), json!(900.0));
        m.insert(
            "rotation".into(),
            json!(if kind == 1.0 {
                std::f64::consts::FRAC_PI_2
            } else {
                0.0
            }),
        );
        m.insert("kind".into(), json!(kind));
        m
    }

    #[test]
    fn unverified_wall_never_enters_the_space_graph() {
        let input = select_space_objects(&[wall("0xA1", false), wall("0xA2", true)]);
        assert_eq!(input.walls.len(), 1);
        assert_eq!(input.walls[0].handle, "0xA2");
        assert_eq!(input.skipped.len(), 1);
        assert_eq!(input.skipped[0].handle, "0xA1");
        assert_eq!(input.skipped[0].reason, "UNVERIFIED");
        assert!(input.skipped[0].impact.contains("墙体"));
    }

    #[test]
    fn verified_wall_without_an_axis_is_reported() {
        let mut broken = wall("0xA3", true);
        broken.wall = None;
        let input = select_space_objects(&[broken]);
        assert!(input.walls.is_empty());
        assert_eq!(input.skipped[0].reason, "MISSING_GEOMETRY");
    }

    #[test]
    fn opening_kind_is_never_defaulted_to_door() {
        let mut no_kind = fields(0.0);
        no_kind.remove("kind");
        let mut unknown = fields(0.0);
        unknown.insert("kind".into(), json!(2.0));
        let input = select_space_objects(&[
            opening("0xB1", true, no_kind),
            opening("0xB2", true, unknown),
        ]);
        assert!(input.openings.is_empty());
        assert_eq!(input.skipped.len(), 2);
        assert_eq!(input.skipped[0].handle, "0xB1");
        assert_eq!(input.skipped[0].reason, "MISSING_KIND");
        assert_eq!(input.skipped[1].handle, "0xB2");
        assert_eq!(input.skipped[1].reason, "UNKNOWN_KIND");
        assert_eq!(input.skipped[1].detail, "kind=2");
    }

    #[test]
    fn opening_without_rotation_or_width_is_not_guessed() {
        let mut no_rotation = fields(0.0);
        no_rotation.remove("rotation");
        let mut no_width = fields(1.0);
        no_width.remove("width");
        let input = select_space_objects(&[
            opening("0xB3", true, no_rotation),
            opening("0xB4", true, no_width),
        ]);
        assert!(input.openings.is_empty());
        assert_eq!(input.skipped[0].reason, "MISSING_ROTATION");
        assert_eq!(input.skipped[1].reason, "MISSING_WIDTH");
    }

    #[test]
    fn unverified_opening_is_skipped() {
        let input = select_space_objects(&[opening("0xB5", false, fields(0.0))]);
        assert!(input.openings.is_empty());
        assert_eq!(input.skipped[0].reason, "UNVERIFIED");
    }

    #[test]
    fn normal_door_and_window_are_kept() {
        let input = select_space_objects(&[
            wall("0xA1", true),
            opening("0xC1", true, fields(0.0)),
            opening("0xC2", true, fields(1.0)),
        ]);
        assert!(input.skipped.is_empty());
        assert_eq!(input.openings.len(), 2);
        assert_eq!(input.openings[0].kind, 0);
        assert_eq!(input.openings[0].width, 900.0);
        assert_eq!(input.openings[0].center, (1000.0, 500.0));
        assert_eq!(input.openings[1].kind, 1);
        assert_eq!(input.openings[1].rotation, std::f64::consts::FRAC_PI_2);
    }

    const BASELINE: &str = include_str!("../../../docs/fixtures/plan-review/baseline.json");

    #[test]
    fn plan_tools_import_inspect_validate_and_analyze() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        assert_eq!(imported["kind"], "plan_import");
        assert_eq!(imported["status"], "imported");
        assert!(imported["pending"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["field"] == "band.clearance_mm"));
        let revision = imported["revision"].as_str().unwrap().to_string();

        let again = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        assert_eq!(again["status"], "unchanged", "same content is one revision");
        assert_eq!(again["revision"], revision);

        let inspect =
            call_plan("inspect", &json!({ "revision": revision }), &mut store).unwrap();
        assert_eq!(inspect["kind"], "plan_inspect");
        assert_eq!(inspect["task"]["band"]["x0"], 0.0);
        assert_eq!(inspect["task"]["program"]["rooms"].as_array().unwrap().len(), 2);

        let validate =
            call_plan("validate", &json!({ "revision": revision }), &mut store).unwrap();
        assert_eq!(validate["status"], "valid");
        assert_eq!(validate["lower_bound"]["required_mm"], 2500.0);
        assert_eq!(validate["lower_bound"]["slack_mm"], 600.0);

        let analyze =
            call_plan("analyze", &json!({ "revision": revision }), &mut store).unwrap();
        assert_eq!(analyze["status"], "feasible");
        assert_eq!(analyze["candidates"].as_array().unwrap().len(), 3);
        assert_eq!(analyze["candidates"][0]["net_area_m2"], 5.7);
    }

    #[test]
    fn plan_import_rejects_a_stale_revision() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let revision = imported["revision"].as_str().unwrap();
        let error = call_plan(
            "import",
            &json!({ "site": BASELINE, "revision": "deadbeef" }),
            &mut store,
        )
        .unwrap_err();
        assert!(error.starts_with("REVISION_CONFLICT"), "{error}");
        assert_ne!(revision, "deadbeef");
    }

    #[test]
    fn plan_validate_and_analyze_agree_on_a_short_band() {
        let tight = BASELINE.replace("\"min_width_mm\": 1200", "\"min_width_mm\": 2000");
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": tight }), &mut store).unwrap();
        let revision = imported["revision"].as_str().unwrap().to_string();

        let validate =
            call_plan("validate", &json!({ "revision": revision }), &mut store).unwrap();
        assert_eq!(validate["status"], "infeasible");
        assert_eq!(validate["issues"][0]["code"], "BAND_TOO_SHORT");
        assert_eq!(validate["issues"][0]["deficit_mm"], 1000.0);

        let analyze =
            call_plan("analyze", &json!({ "revision": revision }), &mut store).unwrap();
        assert_eq!(analyze["status"], "infeasible");
        assert_eq!(analyze["issues"][0]["code"], "BAND_TOO_SHORT");
    }

    #[test]
    fn plan_tools_name_unknown_revisions() {
        let mut store = PlanStore::default();
        let error =
            call_plan("inspect", &json!({ "revision": "nope" }), &mut store).unwrap_err();
        assert!(error.starts_with("REVISION_NOT_FOUND"), "{error}");
    }

    #[test]
    fn tools_list_keeps_cad_tools_and_adds_plan_tools() {
        let tools = tools();
        let names: Vec<&str> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.iter().filter(|name| name.starts_with("cad_")).count(), 9);
        for name in [
            "plan_import",
            "plan_inspect",
            "plan_validate",
            "plan_analyze",
            "plan_patch",
            "plan_solve",
            "plan_job",
            "plan_compare",
            "plan_export",
        ] {
            assert!(names.contains(&name), "{name} missing from tools/list");
        }
    }

    #[test]
    fn plan_patch_dry_run_derives_a_stored_revision() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let base = imported["revision"].as_str().unwrap().to_string();
        let operations = json!([{
            "op": "set",
            "path": "program.rooms",
            "value": [
                {"id": "A", "kind": "P", "min_width_mm": 1400},
                {"id": "B", "kind": "D", "min_width_mm": 1400}
            ]
        }]);

        let dry = call_plan(
            "patch",
            &json!({
                "base_revision": base,
                "operations": operations,
                "dry_run": true
            }),
            &mut store,
        )
        .unwrap();
        assert_eq!(dry["status"], "dry_run");
        assert_eq!(dry["stored"], false);
        let derived = dry["revision"].as_str().unwrap().to_string();
        assert_ne!(derived, base, "an actual change has a new revision");
        assert!(
            call_plan("inspect", &json!({ "revision": derived }), &mut store).is_err(),
            "dry_run must not store the revision"
        );

        let real = call_plan(
            "patch",
            &json!({ "base_revision": base, "operations": operations }),
            &mut store,
        )
        .unwrap();
        assert_eq!(real["status"], "patched");
        assert_eq!(real["stored"], true);
        assert_eq!(real["revision"], derived);
        let inspect =
            call_plan("inspect", &json!({ "revision": derived }), &mut store).unwrap();
        assert_eq!(
            inspect["task"]["program"]["rooms"].as_array().unwrap().len(),
            2
        );
        assert_eq!(inspect["task"]["program"]["rooms"][0]["min_width_mm"], 1400.0);
    }

    #[test]
    fn plan_patch_request_id_is_idempotent_and_rejects_different_content() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let base = imported["revision"].as_str().unwrap().to_string();
        let request = json!({
            "base_revision": base,
            "request_id": "r1",
            "operations": [{
                "op": "set",
                "path": "program.rooms",
                "value": [
                    {"id": "A", "kind": "P", "min_width_mm": 1400},
                    {"id": "B", "kind": "D", "min_width_mm": 1400}
                ]
            }]
        });
        let first = call_plan("patch", &request, &mut store).unwrap();
        let second = call_plan("patch", &request, &mut store).unwrap();
        assert_eq!(first, second, "same key + same content returns the original");

        let conflict = call_plan(
            "patch",
            &json!({
                "base_revision": base,
                "request_id": "r1",
                "operations": [{
                    "op": "set",
                    "path": "program.rooms",
                    "value": [
                        {"id": "A", "kind": "P", "min_width_mm": 1500},
                        {"id": "B", "kind": "D", "min_width_mm": 1500}
                    ]
                }]
            }),
            &mut store,
        )
        .unwrap_err();
        assert!(conflict.starts_with("REQUEST_CONFLICT"), "{conflict}");
    }

    #[test]
    fn plan_patch_rejects_an_unknown_path() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let base = imported["revision"].as_str().unwrap().to_string();
        let error = call_plan(
            "patch",
            &json!({
                "base_revision": base,
                "operations": [{"op": "set", "path": "program.unknown", "value": 1}]
            }),
            &mut store,
        )
        .unwrap_err();
        assert!(error.contains("PATCH_PATH_UNSUPPORTED"), "{error}");
    }

    fn wait_job(store: &mut PlanStore, job: &str, project: &str) -> Value {
        for _ in 0..400 {
            let value = call_plan(
                "job",
                &json!({ "job_id": job, "project": project }),
                store,
            )
            .unwrap();
            if value["terminal"].as_bool() == Some(true) {
                return value;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("job {job} did not finish");
    }

    #[test]
    fn plan_solve_job_cancel_compare_and_export() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let base = imported["revision"].as_str().unwrap().to_string();

        let solved = call_plan(
            "solve",
            &json!({ "revision": base, "k": 2 }),
            &mut store,
        )
        .unwrap();
        assert_eq!(solved["kind"], "plan_solve");
        let job_id = solved["job_id"].as_str().unwrap().to_string();

        let job = wait_job(&mut store, &job_id, "default");
        assert_eq!(job["status"], "feasible");
        assert_eq!(job["candidates"].as_array().unwrap().len(), 2);
        assert_eq!(job["terminal"], true);

        let cancelled = call_plan(
            "job",
            &json!({ "job_id": job_id, "cancel": true }),
            &mut store,
        )
        .unwrap();
        assert_eq!(cancelled["status"], "cancelled");
        assert_eq!(cancelled["candidates"].as_array().unwrap().len(), 2);
        assert_eq!(cancelled["cancelled"], true);

        let patched = call_plan(
            "patch",
            &json!({
                "base_revision": base,
                "operations": [{
                    "op": "set",
                    "path": "program.rooms",
                    "value": [
                        {"id": "A", "kind": "P", "min_width_mm": 1400},
                        {"id": "B", "kind": "D", "min_width_mm": 1400}
                    ]
                }]
            }),
            &mut store,
        )
        .unwrap();
        let derived = patched["revision"].as_str().unwrap().to_string();
        let solved2 = call_plan(
            "solve",
            &json!({ "revision": derived, "k": 3 }),
            &mut store,
        )
        .unwrap();
        let job2 = solved2["job_id"].as_str().unwrap().to_string();
        let _ = wait_job(&mut store, &job2, "default");

        let compared = call_plan(
            "compare",
            &json!({ "baseline": job_id, "candidates": [job2] }),
            &mut store,
        )
        .unwrap();
        assert_eq!(compared["status"], "compared");
        assert_eq!(compared["diffs"].as_array().unwrap().len(), 1);
        assert!(!compared["diffs"][0]["rooms"].as_array().unwrap().is_empty());

        let dir = std::env::temp_dir().join("palpa-mcp-export-test");
        let _ = std::fs::remove_dir_all(&dir);
        let exported = call_plan(
            "export",
            &json!({ "job_id": job_id, "dir": dir.display().to_string() }),
            &mut store,
        )
        .unwrap();
        assert_eq!(exported["kind"], "plan_export");
        assert_eq!(exported["files"].as_array().unwrap().len(), 4);
        assert_eq!(exported["verification"].as_array().unwrap().len(), 1);
        for file in exported["files"].as_array().unwrap() {
            assert_eq!(file["sha256"].as_str().unwrap().len(), 64);
            let relative = file["path"].as_str().unwrap();
            assert!(
                !std::path::Path::new(relative).is_absolute(),
                "delivery package must not embed absolute paths: {relative}"
            );
            assert!(dir.join(relative).exists(), "{} missing under export dir", relative);
        }
        let dxf_file = exported["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| file["role"] == "dxf")
            .expect("dxf exported");
        let bytes = std::fs::read(dir.join(dxf_file["path"].as_str().unwrap())).unwrap();
        // The written manifest carries no absolute path either.
        let manifest_text = std::fs::read_to_string(dir.join("manifest.json")).unwrap();
        let manifest: Value = serde_json::from_str(&manifest_text).unwrap();
        assert!(
            !manifest_text.contains(dir.to_str().unwrap()),
            "manifest embeds the export dir path:\n{manifest_text}"
        );
        for file in manifest["files"].as_array().unwrap() {
            assert!(!std::path::Path::new(file["path"].as_str().unwrap()).is_absolute());
        }
        assert_eq!(manifest["path_scope"]["files"], "relative_to_export_dir");
        assert_eq!(manifest["path_scope"]["source"], "basename");
        assert!(!manifest["source"]["path"].as_str().unwrap().contains('/'));
        let back = palpa_cad::dxf::read(&bytes, "export.dxf").unwrap();
        assert_eq!(
            back.model.iter().count(),
            exported["verification"][0]["written_entities"]
                .as_u64()
                .unwrap() as usize
        );
        let manifest = std::fs::read_to_string(exported["manifest"].as_str().unwrap()).unwrap();
        assert!(manifest.contains("\"status\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_solve_rejects_zero_k_and_unknown_jobs() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let base = imported["revision"].as_str().unwrap().to_string();
        let error = call_plan("solve", &json!({ "revision": base, "k": 0 }), &mut store)
            .unwrap_err();
        assert!(error.contains("positive"), "{error}");
        let error = call_plan("job", &json!({ "job_id": "nope" }), &mut store).unwrap_err();
        assert!(error.starts_with("JOB_NOT_FOUND"), "{error}");
        let error = call_plan(
            "export",
            &json!({ "job_id": "nope", "dir": "/tmp/nope" }),
            &mut store,
        )
        .unwrap_err();
        assert!(error.starts_with("JOB_NOT_FOUND"), "{error}");
    }

    #[test]
    fn plan_sessions_and_jobs_are_project_scoped() {
        let mut store = PlanStore::default();
        let alpha = call_plan(
            "import",
            &json!({ "site": BASELINE, "project": "alpha" }),
            &mut store,
        )
        .unwrap();
        let beta = call_plan(
            "import",
            &json!({ "site": BASELINE, "project": "beta" }),
            &mut store,
        )
        .unwrap();
        assert_eq!(alpha["revision"], beta["revision"], "content revision is shared");
        assert_eq!(alpha["status"], "imported");
        assert_eq!(beta["status"], "imported");
        let revision = alpha["revision"].as_str().unwrap().to_string();

        assert!(
            call_plan("inspect", &json!({ "revision": revision }), &mut store).is_err(),
            "the default project cannot see alpha's session"
        );
        assert!(call_plan(
            "inspect",
            &json!({ "revision": revision, "project": "alpha" }),
            &mut store
        )
        .is_ok());

        let job = call_plan(
            "solve",
            &json!({ "revision": revision, "project": "alpha" }),
            &mut store,
        )
        .unwrap()["job_id"]
            .as_str()
            .unwrap()
            .to_string();
        let mismatch = call_plan(
            "job",
            &json!({ "job_id": job, "project": "beta" }),
            &mut store,
        )
        .unwrap_err();
        assert!(mismatch.starts_with("PROJECT_MISMATCH"), "{mismatch}");
        assert!(call_plan(
            "job",
            &json!({ "job_id": job, "project": "alpha" }),
            &mut store
        )
        .is_ok());
    }

    #[test]
    fn plan_roles_gate_mutations() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let revision = imported["revision"].as_str().unwrap().to_string();
        let job = call_plan(
            "solve",
            &json!({ "revision": revision, "k": 2 }),
            &mut store,
        )
        .unwrap()["job_id"]
            .as_str()
            .unwrap()
            .to_string();
        let _ = wait_job(&mut store, &job, "default");

        store.role = PlanRole::Viewer;
        assert!(call_plan(
            "inspect",
            &json!({ "revision": revision }),
            &mut store
        )
        .is_ok());
        assert!(call_plan(
            "validate",
            &json!({ "revision": revision }),
            &mut store
        )
        .is_ok());
        assert!(call_plan(
            "analyze",
            &json!({ "revision": revision }),
            &mut store
        )
        .is_ok());

        let patch = call_plan(
            "patch",
            &json!({ "base_revision": revision, "operations": [] }),
            &mut store,
        )
        .unwrap_err();
        assert!(patch.starts_with("PERMISSION_DENIED"), "{patch}");
        let solve = call_plan("solve", &json!({ "revision": revision }), &mut store)
            .unwrap_err();
        assert!(solve.starts_with("PERMISSION_DENIED"), "{solve}");
        let export = call_plan(
            "export",
            &json!({ "job_id": job, "dir": "/tmp/denied" }),
            &mut store,
        )
        .unwrap_err();
        assert!(export.starts_with("PERMISSION_DENIED"), "{export}");
        let cancel = call_plan(
            "job",
            &json!({ "job_id": job, "cancel": true }),
            &mut store,
        )
        .unwrap_err();
        assert!(cancel.starts_with("PERMISSION_DENIED"), "{cancel}");
        assert!(call_plan("job", &json!({ "job_id": job }), &mut store).is_ok());
    }

    #[test]
    fn plan_auth_token_resolves_the_principal() {
        let dir = std::env::temp_dir().join("palpa-mcp-auth-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let auth = dir.join("auth.json");
        std::fs::write(&auth, r#"{"tokens": {"secret": "alice"}}"#).unwrap();

        assert_eq!(
            authenticate(Some(&auth), Some("secret"), "local").unwrap(),
            "alice"
        );
        assert_eq!(authenticate(None, None, "local").unwrap(), "local");
        assert!(authenticate(Some(&auth), None, "local")
            .unwrap_err()
            .starts_with("AUTH_REQUIRED"));
        assert!(authenticate(Some(&auth), Some("wrong"), "local")
            .unwrap_err()
            .starts_with("AUTH_INVALID"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_acl_authorizes_per_project_roles() {
        let dir = std::env::temp_dir().join("palpa-mcp-acl-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let acl_path = dir.join("acl.json");
        std::fs::write(
            &acl_path,
            r#"{
                "alice": {"alpha": "planner", "beta": "viewer"},
                "bob": {"alpha": "viewer"}
            }"#,
        )
        .unwrap();

        let mut alice = PlanStore::load(
            None,
            PlanRole::Admin,
            "alice",
            Some(&acl_path),
        )
        .unwrap();
        let alpha = call_plan(
            "import",
            &json!({ "site": BASELINE, "project": "alpha" }),
            &mut alice,
        )
        .unwrap();
        let alpha_rev = alpha["revision"].as_str().unwrap().to_string();
        assert!(
            call_plan(
                "solve",
                &json!({ "revision": alpha_rev, "project": "alpha" }),
                &mut alice
            )
            .is_ok(),
            "alpha grants planner"
        );

        let beta = call_plan(
            "import",
            &json!({ "site": BASELINE, "project": "beta" }),
            &mut alice,
        )
        .unwrap();
        let beta_rev = beta["revision"].as_str().unwrap().to_string();
        assert!(
            call_plan(
                "solve",
                &json!({ "revision": beta_rev, "project": "beta" }),
                &mut alice
            )
            .unwrap_err()
            .starts_with("PERMISSION_DENIED"),
            "beta only grants viewer"
        );
        assert!(call_plan(
            "inspect",
            &json!({ "revision": beta_rev, "project": "beta" }),
            &mut alice
        )
        .is_ok());

        let gamma = call_plan(
            "import",
            &json!({ "site": BASELINE, "project": "gamma" }),
            &mut alice,
        )
        .unwrap();
        let gamma_rev = gamma["revision"].as_str().unwrap().to_string();
        assert!(
            call_plan(
                "solve",
                &json!({ "revision": gamma_rev, "project": "gamma" }),
                &mut alice
            )
            .unwrap_err()
            .starts_with("PERMISSION_DENIED"),
            "a project absent from the ACL falls back to viewer"
        );

        let mut bob = PlanStore::load(
            None,
            PlanRole::Admin,
            "bob",
            Some(&acl_path),
        )
        .unwrap();
        let bob_alpha = call_plan(
            "import",
            &json!({ "site": BASELINE, "project": "alpha" }),
            &mut bob,
        )
        .unwrap();
        let bob_rev = bob_alpha["revision"].as_str().unwrap().to_string();
        assert!(
            call_plan(
                "solve",
                &json!({ "revision": bob_rev, "project": "alpha" }),
                &mut bob
            )
            .unwrap_err()
            .starts_with("PERMISSION_DENIED"),
            "bob is only a viewer in alpha"
        );

        std::fs::write(&acl_path, r#"{"alice": {"alpha": "boss"}}"#).unwrap();
        let invalid = PlanStore::load(None, PlanRole::Admin, "alice", Some(&acl_path))
            .err()
            .expect("invalid ACL role is refused");
        assert!(invalid.starts_with("ROLE_INVALID"), "{invalid}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_store_survives_a_new_process() {
        let dir = std::env::temp_dir().join("palpa-mcp-store-test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = PlanStore::load(
            Some(dir.clone()),
            PlanRole::Planner,
            "local",
            None,
        )
        .unwrap();
        let imported = call_plan(
            "import",
            &json!({ "site": BASELINE, "project": "alpha" }),
            &mut store,
        )
        .unwrap();
        let revision = imported["revision"].as_str().unwrap().to_string();
        let job = call_plan(
            "solve",
            &json!({ "revision": revision, "project": "alpha", "k": 2 }),
            &mut store,
        )
        .unwrap()["job_id"]
            .as_str()
            .unwrap()
            .to_string();
        let _ = wait_job(&mut store, &job, "alpha");
        let _ = call_plan(
            "job",
            &json!({ "job_id": job, "project": "alpha", "cancel": true }),
            &mut store,
        )
        .unwrap();
        drop(store);

        let mut restored = PlanStore::load(
            Some(dir.clone()),
            PlanRole::Planner,
            "local",
            None,
        )
        .unwrap();
        let job_value = call_plan(
            "job",
            &json!({ "job_id": job, "project": "alpha" }),
            &mut restored,
        )
        .unwrap();
        assert_eq!(job_value["status"], "cancelled", "cancel survives the restart");
        assert_eq!(job_value["candidates"].as_array().unwrap().len(), 2);
        let export = call_plan(
            "export",
            &json!({
                "job_id": job,
                "project": "alpha",
                "dir": dir.join("out").display().to_string(),
                "formats": ["json"]
            }),
            &mut restored,
        )
        .unwrap();
        assert_eq!(export["files"].as_array().unwrap().len(), 1);
        let relative = export["files"][0]["path"].as_str().unwrap();
        assert!(!std::path::Path::new(relative).is_absolute());
        assert!(dir.join("out").join(relative).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }


    // ── 第三批 T4：Schema、持久化、显式重跑与交付追溯 ──────────────────────

    fn schema_check(schema: &Value, value: &Value, path: &str) -> Result<()> {
        if let Some(constant) = schema.get("const") {
            if value != constant {
                return Err(format!("{path}: const mismatch {value} != {constant}"));
            }
        }
        if let Some(kind) = schema.get("type").and_then(|v| v.as_str()) {
            match kind {
                "object" => {
                    let Some(obj) = value.as_object() else {
                        return Err(format!("{path}: expected object, got {value}"));
                    };
                    if let Some(required) = schema.get("required").and_then(|v| v.as_array()) {
                        for key in required {
                            let key = key.as_str().unwrap_or_default();
                            if !obj.contains_key(key) {
                                return Err(format!("{path}: missing required key `{key}`"));
                            }
                        }
                    }
                    if let Some(props) = schema.get("properties").and_then(|v| v.as_object()) {
                        for (key, sub) in props {
                            if let Some(v) = obj.get(key) {
                                schema_check(sub, v, &format!("{path}.{key}"))?;
                            }
                        }
                    }
                }
                "array" => {
                    let Some(items) = value.as_array() else {
                        return Err(format!("{path}: expected array, got {value}"));
                    };
                    if let Some(item_schema) = schema.get("items") {
                        for (i, item) in items.iter().enumerate() {
                            schema_check(item_schema, item, &format!("{path}[{i}]"))?;
                        }
                    }
                }
                "string" => {
                    if !value.is_string() {
                        return Err(format!("{path}: expected string, got {value}"));
                    }
                }
                "boolean" => {
                    if !value.is_boolean() {
                        return Err(format!("{path}: expected boolean, got {value}"));
                    }
                }
                "number" | "integer" => {
                    if !value.is_number() {
                        return Err(format!("{path}: expected number, got {value}"));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn plan_schema(store: &PlanStore, tool: &str) -> Value {
        let _ = store;
        tools()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == tool)
            .unwrap_or_else(|| panic!("tool {tool} missing"))
            .get("outputSchema")
            .unwrap_or_else(|| panic!("tool {tool} has no outputSchema"))
            .clone()
    }

    #[test]
    fn every_plan_tool_declares_an_output_schema() {
        let list = tools();
        let tools = list.as_array().unwrap();
        let mut plan_count = 0;
        for tool in tools {
            let name = tool["name"].as_str().unwrap();
            if name.starts_with("plan_") {
                plan_count += 1;
                let schema = &tool["outputSchema"];
                assert_eq!(schema["type"], "object", "{name}");
                assert_eq!(schema["properties"]["kind"]["const"], name, "{name}");
                let required: Vec<&str> = schema["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|v| v.as_str())
                    .collect();
                assert!(required.contains(&"kind"), "{name}: kind must be required");
            } else if name == "cad_scene" {
                assert_eq!(tool["outputSchema"]["required"], json!(["revision"]));
            } else {
                assert!(tool.get("outputSchema").is_none(), "cad tool {name} keeps legacy shape");
            }
        }
        assert_eq!(plan_count, 9, "nine plan tools");
    }

    #[test]
    fn structured_results_match_their_declared_output_schemas() {
        let mut store = PlanStore::default();
        let dir = std::env::temp_dir().join(format!("palpa-mcp-schema-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        schema_check(&plan_schema(&store, "plan_import"), &imported, "plan_import").unwrap();
        let revision = imported["revision"].as_str().unwrap().to_string();

        let inspected = call_plan("inspect", &json!({ "revision": revision }), &mut store).unwrap();
        schema_check(&plan_schema(&store, "plan_inspect"), &inspected, "plan_inspect").unwrap();

        let validated = call_plan("validate", &json!({ "revision": revision }), &mut store).unwrap();
        schema_check(&plan_schema(&store, "plan_validate"), &validated, "plan_validate").unwrap();

        let analyzed = call_plan("analyze", &json!({ "revision": revision }), &mut store).unwrap();
        schema_check(&plan_schema(&store, "plan_analyze"), &analyzed, "plan_analyze").unwrap();

        let patched = call_plan(
            "patch",
            &json!({
                "base_revision": revision,
                "operations": [{"op": "set", "path": "program.rooms", "value": [
                    {"id": "A", "kind": "P", "min_width_mm": 1300},
                    {"id": "B", "kind": "D", "min_width_mm": 1300}
                ]}]
            }),
            &mut store,
        )
        .unwrap();
        schema_check(&plan_schema(&store, "plan_patch"), &patched, "plan_patch").unwrap();
        let derived = patched["revision"].as_str().unwrap().to_string();

        let solved = call_plan(
            "solve",
            &json!({ "revision": derived, "k": 2 }),
            &mut store,
        )
        .unwrap();
        schema_check(&plan_schema(&store, "plan_solve"), &solved, "plan_solve").unwrap();
        let job = solved["job_id"].as_str().unwrap().to_string();
        let job_value = wait_job(&mut store, &job, "default");
        schema_check(&plan_schema(&store, "plan_job"), &job_value, "plan_job").unwrap();

        let compared = call_plan(
            "compare",
            &json!({ "baseline": job, "candidates": [job] }),
            &mut store,
        )
        .unwrap();
        schema_check(&plan_schema(&store, "plan_compare"), &compared, "plan_compare").unwrap();

        let exported = call_plan(
            "export",
            &json!({ "job_id": job, "dir": dir.display().to_string(), "formats": ["json"] }),
            &mut store,
        )
        .unwrap();
        schema_check(&plan_schema(&store, "plan_export"), &exported, "plan_export").unwrap();

        // Async statuses share one vocabulary on solve and job responses.
        assert!(solved["status_guide"]["needs_rerun"].is_string());
        assert_eq!(solved["status_guide"], job_value["status_guide"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_store(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("palpa-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn dxf_points(bytes: &[u8]) -> (usize, String) {
        let back = palpa_cad::dxf::read(bytes, "plan.dxf").unwrap();
        (
            back.model.iter().count(),
            crate::sha256_hex(bytes),
        )
    }

    #[test]
    fn persisted_job_restores_selection_and_traces_original_ranking() {
        let dir = temp_store("t4-persist");
        let out_a = dir.join("out-a");
        let out_b = dir.join("out-b");
        let mut store = PlanStore::load(Some(dir.clone()), PlanRole::Planner, "local", None).unwrap();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let revision = imported["revision"].as_str().unwrap().to_string();
        // Timed (bounded) job on the baseline: three ranked candidates.
        let solved = call_plan(
            "solve",
            &json!({ "revision": revision, "k": 3, "time_limit_ms": 5000 }),
            &mut store,
        )
        .unwrap();
        let job_id = solved["job_id"].as_str().unwrap().to_string();
        let job = wait_job(&mut store, &job_id, "default");
        assert_eq!(job["status"], "feasible");
        assert_eq!(job["terminal"], true);
        let record = &job["result_record"];
        assert_eq!(record["schema"], "palpa-job-result-v1");
        let ranking = record["original_ranking"].as_array().unwrap();
        assert_eq!(ranking.len(), 3, "baseline offers three ranked candidates");
        assert_eq!(ranking[0]["rank"], 1);
        assert_eq!(ranking[1]["rank"], 2);
        assert!(ranking[1]["candidate_id"].as_str().unwrap().len() == 64);
        assert_eq!(record["verification"]["status"], "passed");
        assert_eq!(record["rules"]["door"]["basis"], "effective_clear_opening");
        let digest_before = record["geometry_digest"].as_str().unwrap().to_string();
        let candidate2_id = ranking[1]["candidate_id"].as_str().unwrap().to_string();
        let candidate2_order = ranking[1]["order"].clone();

        // The store file itself carries the terminal result, not only a request.
        let job_file = dir.join("jobs").join("default").join(format!("{job_id}.json"));
        let stored_text = std::fs::read_to_string(&job_file).unwrap();
        let stored: Value = serde_json::from_str(&stored_text).unwrap();
        assert!(stored.get("result").is_some(), "terminal result is persisted");
        assert_eq!(
            stored["result"]["record"]["geometry_digest"].as_str().unwrap(),
            digest_before
        );

        // Pick candidate #2 for delivery.
        let exported_a = call_plan(
            "export",
            &json!({ "job_id": job_id, "dir": out_a.display().to_string(), "candidate": 2 }),
            &mut store,
        )
        .unwrap();
        assert_eq!(exported_a["selection"]["candidate"], 2);
        assert_eq!(exported_a["selection"]["original_rank"], 2);
        assert_eq!(exported_a["selection"]["candidate_id"], candidate2_id);
        assert_eq!(exported_a["selection"]["original_ranking"].as_array().unwrap().len(), 3);
        assert_eq!(exported_a["selection"]["original_order"], candidate2_order);
        let plan_a: Value = serde_json::from_str(
            &std::fs::read_to_string(out_a.join("plan.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(plan_a["selection"]["original_rank"], 2);
        assert_eq!(plan_a["selection"]["candidate_id"], candidate2_id);
        assert_eq!(
            plan_a["selection"]["original_ranking"].as_array().unwrap().len(),
            3
        );
        assert_eq!(plan_a["result_record"]["geometry_digest"], digest_before);
        let manifest_a: Value = serde_json::from_str(
            &std::fs::read_to_string(out_a.join("manifest.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest_a["selection"]["original_rank"], 2);
        assert_eq!(manifest_a["selection"]["candidate_id"], candidate2_id);
        assert_eq!(
            manifest_a["original_ranking"].as_array().unwrap().len(),
            3,
            "single-candidate bundle still traces the original ranking"
        );
        let dxf_a = std::fs::read(out_a.join("plan.dxf")).unwrap();
        let (entities_a, dxf_sha_a) = dxf_points(&dxf_a);
        assert!(entities_a > 0);
        drop(store);

        // "Restart": a fresh store process loads the persisted record.
        let mut restored = PlanStore::load(Some(dir.clone()), PlanRole::Planner, "local", None).unwrap();
        let job_restored = {
            let mut j = call_plan(
                "job",
                &json!({ "job_id": job_id }),
                &mut restored,
            )
            .unwrap();
            // Poll only if the record somehow had no result yet (it must have).
            if j["terminal"].as_bool() != Some(true) {
                j = wait_job(&mut restored, &job_id, "default");
            }
            j
        };
        assert_eq!(job_restored["status"], "feasible");
        assert_eq!(job_restored["revision"], revision);
        assert_eq!(job_restored["job_id"], job_id);
        assert_eq!(
            job_restored["result_record"]["geometry_digest"],
            digest_before,
            "restored job keeps the recorded geometry digest (no silent re-solve)"
        );
        assert_eq!(
            job_restored["result_record"]["original_ranking"],
            record["original_ranking"]
        );
        // Cross-project isolation also applies to persisted jobs.
        let foreign = call_plan(
            "job",
            &json!({ "job_id": job_id, "project": "other" }),
            &mut restored,
        )
        .unwrap_err();
        assert!(foreign.contains("PROJECT_MISMATCH"), "{foreign}");
        let foreign_export = call_plan(
            "export",
            &json!({ "job_id": job_id, "project": "other", "dir": out_b.display().to_string() }),
            &mut restored,
        )
        .unwrap_err();
        assert!(foreign_export.contains("PROJECT_MISMATCH"), "{foreign_export}");

        // Export candidate #2 again from the restored record.
        let exported_b = call_plan(
            "export",
            &json!({ "job_id": job_id, "dir": out_b.display().to_string(), "candidate": 2 }),
            &mut restored,
        )
        .unwrap();
        assert_eq!(exported_b["selection"]["candidate_id"], candidate2_id);
        assert_eq!(exported_b["selection"]["original_rank"], 2);
        assert_eq!(
            exported_b["selection"]["original_ranking"],
            exported_a["selection"]["original_ranking"]
        );
        assert_eq!(
            exported_b["result_record"]["geometry_digest"],
            exported_a["result_record"]["geometry_digest"]
        );
        let plan_b: Value = serde_json::from_str(
            &std::fs::read_to_string(out_b.join("plan.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(plan_b["candidates"], plan_a["candidates"]);
        assert_eq!(plan_b["selection"], plan_a["selection"]);
        let dxf_b = std::fs::read(out_b.join("plan.dxf")).unwrap();
        let (entities_b, dxf_sha_b) = dxf_points(&dxf_b);
        assert_eq!(entities_b, entities_a);
        assert_eq!(dxf_sha_b, dxf_sha_a, "DXF key points identical after restart");

        // Permissions: a viewer can poll but cannot export or rerun.
        let mut viewer = PlanStore::load(Some(dir.clone()), PlanRole::Viewer, "local", None).unwrap();
        let viewer_job = call_plan("job", &json!({ "job_id": job_id }), &mut viewer).unwrap();
        assert_eq!(viewer_job["status"], "feasible");
        let denied = call_plan(
            "export",
            &json!({ "job_id": job_id, "dir": out_b.display().to_string() }),
            &mut viewer,
        )
        .unwrap_err();
        assert!(denied.contains("PERMISSION_DENIED"), "{denied}");
        let denied_rerun = call_plan(
            "solve",
            &json!({ "revision": revision, "rerun": true }),
            &mut viewer,
        )
        .unwrap_err();
        assert!(denied_rerun.contains("PERMISSION_DENIED"), "{denied_rerun}");

        // Old archive: strip the result; recovery must NOT silently re-solve.
        let mut stripped = stored.clone();
        stripped.as_object_mut().unwrap().remove("result");
        std::fs::write(
            &job_file,
            serde_json::to_string_pretty(&stripped).unwrap(),
        )
        .unwrap();
        drop(restored);
        let mut reloaded = PlanStore::load(Some(dir.clone()), PlanRole::Planner, "local", None).unwrap();
        let legacy = call_plan("job", &json!({ "job_id": job_id }), &mut reloaded).unwrap();
        assert_eq!(legacy["status"], "needs_rerun");
        assert_eq!(legacy["terminal"], false);
        assert!(legacy["notice"]
            .as_str()
            .unwrap()
            .contains("JOB_RESULT_MISSING"));
        assert_eq!(legacy["rerun"]["tool"], "plan_solve");
        assert_eq!(legacy["rerun"]["arguments"]["rerun"], true);
        assert_eq!(legacy["rerun"]["arguments"]["revision"], revision);
        let out_c = dir.join("out-c");
        let legacy_export = call_plan(
            "export",
            &json!({ "job_id": job_id, "dir": out_c.display().to_string() }),
            &mut reloaded,
        )
        .unwrap_err();
        assert!(legacy_export.contains("JOB_RESULT_MISSING"), "{legacy_export}");
        assert!(!out_a.join("plan.json").join("..").join("out-c").exists());
        // Calling solve without rerun returns the needs_rerun notice, no solve.
        let no_rerun = call_plan("solve", &json!({ "revision": revision, "k": 3, "time_limit_ms": 5000 }), &mut reloaded).unwrap();
        assert_eq!(no_rerun["status"], "needs_rerun");

        // Explicit rerun creates an independent run record.
        let rerun = call_plan(
            "solve",
            &json!({ "revision": revision, "k": 3, "time_limit_ms": 5000, "rerun": true }),
            &mut reloaded,
        )
        .unwrap();
        let new_job_id = rerun["job_id"].as_str().unwrap().to_string();
        assert_ne!(new_job_id, job_id, "rerun gets its own run record");
        assert_eq!(rerun["parent_job_id"], job_id);
        assert_eq!(rerun["run_index"], 1);
        let new_job = wait_job(&mut reloaded, &new_job_id, "default");
        assert_eq!(new_job["status"], "feasible");
        assert_eq!(
            new_job["result_record"]["geometry_digest"], digest_before,
            "re-solve is deterministic for the same input"
        );
        // The old archive record stays needs_rerun (not rewritten).
        let old_again = call_plan("job", &json!({ "job_id": job_id }), &mut reloaded).unwrap();
        assert_eq!(old_again["status"], "needs_rerun");

        let _ = std::fs::remove_dir_all(&dir);
    }


    // ── Antara 联调回复处理：过时 base 冲突、项目 head 持久化 ────────────────

    fn width_ops(width: u64) -> Value {
        json!([{
            "op": "set",
            "path": "program.rooms",
            "value": [
                {"id": "A", "kind": "P", "min_width_mm": width},
                {"id": "B", "kind": "D", "min_width_mm": width}
            ]
        }])
    }

    #[test]
    fn plan_patch_from_a_stale_base_is_a_revision_conflict_with_the_current_head() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let a = imported["revision"].as_str().unwrap().to_string();

        let first = call_plan(
            "patch",
            &json!({ "base_revision": a, "operations": width_ops(1400) }),
            &mut store,
        )
        .unwrap();
        assert_eq!(first["status"], "patched");
        let b = first["revision"].as_str().unwrap().to_string();
        assert_ne!(a, b);

        // Same base, different content: refused with the current head.
        let err = call_plan(
            "patch",
            &json!({ "base_revision": a, "operations": width_ops(1500) }),
            &mut store,
        )
        .unwrap_err();
        assert!(err.starts_with("REVISION_CONFLICT"), "{err}");
        assert!(err.contains(&b), "conflict must name the current head: {err}");
        assert!(err.contains(&a), "conflict must name the stale base: {err}");
        let sessions = store
            .sessions
            .keys()
            .filter(|key| key.starts_with("default\u{1f}"))
            .count();
        assert_eq!(sessions, 2, "a refused stale patch stores no branch revision");

        // dry_run from a stale base is refused the same way.
        let dry = call_plan(
            "patch",
            &json!({
                "base_revision": a,
                "operations": width_ops(1500),
                "dry_run": true
            }),
            &mut store,
        )
        .unwrap_err();
        assert!(dry.starts_with("REVISION_CONFLICT"), "{dry}");

        // The head keeps chaining normally.
        let second = call_plan(
            "patch",
            &json!({ "base_revision": b, "operations": width_ops(1500) }),
            &mut store,
        )
        .unwrap();
        assert_eq!(second["status"], "patched");
        assert_ne!(second["revision"], b);
    }

    #[test]
    fn stale_request_retry_still_returns_its_original_result() {
        let mut store = PlanStore::default();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let a = imported["revision"].as_str().unwrap().to_string();
        let request = json!({
            "base_revision": a,
            "request_id": "retry-1",
            "operations": width_ops(1400)
        });
        let first = call_plan("patch", &request, &mut store).unwrap();
        let b = first["revision"].as_str().unwrap().to_string();
        // The head moved to `b`; retrying the SAME request key/content returns
        // the original stored result instead of a stale-base conflict.
        let retry = call_plan("patch", &request, &mut store).unwrap();
        assert_eq!(retry, first);
        assert_ne!(retry["revision"], a);
        assert_eq!(retry["revision"], b);
    }

    #[test]
    fn project_head_survives_a_store_reload_and_still_rejects_stale_bases() {
        let dir = temp_store("head-persist");
        let mut store = PlanStore::load(Some(dir.clone()), PlanRole::Planner, "local", None).unwrap();
        let imported = call_plan("import", &json!({ "site": BASELINE }), &mut store).unwrap();
        let a = imported["revision"].as_str().unwrap().to_string();
        let first = call_plan(
            "patch",
            &json!({ "base_revision": a, "operations": width_ops(1400) }),
            &mut store,
        )
        .unwrap();
        let b = first["revision"].as_str().unwrap().to_string();
        drop(store);

        let mut reloaded =
            PlanStore::load(Some(dir.clone()), PlanRole::Planner, "local", None).unwrap();
        assert_eq!(reloaded.heads.get("default"), Some(&b));
        let err = call_plan(
            "patch",
            &json!({ "base_revision": a, "operations": width_ops(1500) }),
            &mut reloaded,
        )
        .unwrap_err();
        assert!(err.starts_with("REVISION_CONFLICT"), "{err}");
        assert!(err.contains(&b), "{err}");
        let next = call_plan(
            "patch",
            &json!({ "base_revision": b, "operations": width_ops(1500) }),
            &mut reloaded,
        )
        .unwrap();
        assert_eq!(next["status"], "patched");
        // Read-only access to the historical revision still works.
        let inspected = call_plan("inspect", &json!({ "revision": a }), &mut reloaded).unwrap();
        assert_eq!(inspected["revision"], a);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
