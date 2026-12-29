//! Decoded-document view shared by MCP, the CLI and the edit transaction.
//! Every field the scene reconstruction reads comes from the same decode path
//! here, so `cad_scene`, `palpa space` and `cad_edit` can never disagree.
use palpa_codec::{roundtrip, DecodeOptions};
use palpa_schema::Registry;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub struct Object {
    pub handle: String,
    pub class: String,
    pub layer: Option<String>,
    pub variant: Option<String>,
    pub verified: bool,
    pub fields: BTreeMap<String, Value>,
    /// TDbWall axis geometry, decoded from the ARX-confirmed 85-byte blob.
    pub wall: Option<palpa_dwg::wallgeom::WallGeom>,
}

impl Object {
    /// Placement anchor: the decoded insertion point, else a wall's midpoint.
    pub fn anchor(&self) -> Option<(f64, f64)> {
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
    /// faces, so the thickness is `|左侧宽| + |右侧宽|` regardless of signs.
    pub fn wall_thickness(&self) -> Option<f64> {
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

pub struct Doc {
    pub path: std::path::PathBuf,
    pub version: String,
    pub objects: Vec<Object>,
}

pub fn load_doc(path: &Path, reg: &Registry) -> Result<Doc, String> {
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
        let layer = layers.get(&(b.class.clone(), b.handle.clone())).cloned().flatten();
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

pub fn num(o: &Object, key: &str) -> Option<f64> {
    o.fields.get(key).and_then(|v| v.as_f64())
}

fn finite_num(o: &Object, key: &str) -> Option<f64> {
    num(o, key).filter(|v| v.is_finite())
}

/// Wall/opening geometry for the space module, in model-space millimetres.
pub struct SpaceInput {
    pub walls: Vec<palpa_plan::space::Wall>,
    pub openings: Vec<palpa_plan::space::Opening>,
    /// Objects the reconstruction refused, with the reason and what it costs.
    pub skipped: Vec<Skipped>,
}

impl SpaceInput {
    pub fn scene_skips(&self) -> Vec<Value> {
        self.skipped
            .iter()
            .map(|s| {
                json!({
                    "handle":s.handle,"class":s.class,"reason":s.reason,
                    "impact":s.impact,"at":s.at
                })
            })
            .collect()
    }
}

/// One object kept out of the space graph. Raw objects stay queryable through
/// `cad_list` / `cad_get`; only the reconstruction is filtered.
#[derive(Clone, Debug, PartialEq)]
pub struct Skipped {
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

/// Only verified objects with complete geometry enter reconstruction. A door
/// with an unknown kind or a missing rotation is not guessed: guessing would
/// invent both its host wall and whether it is a passage.
pub fn select_space_objects(objects: &[Object]) -> SpaceInput {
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
pub fn space_input(path: &Path, reg: &Registry) -> Result<SpaceInput, String> {
    let doc = load_doc(path, reg)?;
    Ok(select_space_objects(&doc.objects))
}

/// Scene tolerance shared by `cad_scene` and the edit transaction.
pub const SCENE_TOL_MM: f64 = 2.0;

/// Read-only scene of a drawing on disk (unpatched source, 2 mm tolerance).
pub struct SceneSnapshot {
    pub source_sha256: String,
    pub space_revision: String,
    pub scene: Value,
    pub input: SpaceInput,
}

pub fn scene_from_path(path: &Path, reg: &Registry) -> Result<SceneSnapshot, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let source = crate::sha256_hex(&bytes);
    let input = space_input(path, reg)?;
    let revision = crate::space_revision(&source, "", "");
    let scene = scene_from_input(&source, &revision, &input)?;
    Ok(SceneSnapshot {
        source_sha256: source,
        space_revision: revision,
        scene,
        input,
    })
}

pub fn scene_from_input(source: &str, revision: &str, input: &SpaceInput) -> Result<Value, String> {
    let rec = palpa_plan::space::reconstruct(&input.walls, &input.openings, SCENE_TOL_MM);
    palpa_plan::scene::build(
        source,
        revision,
        SCENE_TOL_MM,
        &input.walls,
        &input.openings,
        &rec,
        &input.scene_skips(),
    )
}
