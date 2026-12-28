//! Explicit site input for reproducing the first template on a real drawing
//! (PRD §2, §7 G2).
//!
//! A site is the planner's whole input: a band in the drawing's own
//! coordinates, the fixed corridor south of it, the program, locks, obstacles
//! and the search budget. Nothing is inferred — the band may come from a
//! reconstructed room, but the site file states it, and `source` records which
//! space revision it was taken from.
//!
//! The parser validates the submission before the solver runs (PRD F3): finite
//! numbers, a corridor south of the band, a window inside the band, unique room
//! ids, locks that name declared rooms and sit inside the band.

use serde_json::{Map, Value};

use crate::{normalize_windows, Band, Demand, Kind, Lock, Obstacle, RoomReq, Search};

/// Where the site came from, for the delivery package.
#[derive(Clone, Debug, Default)]
pub struct SiteSource {
    pub space: Option<String>,
    pub revision: Option<String>,
    pub room: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Site {
    pub title: String,
    pub source: SiteSource,
    pub band: Band,
    pub demand: Demand,
    pub locks: Vec<Lock>,
    pub search: Search,
    /// True when the site did not declare `clearance_mm` and the default was
    /// used; the caller must report that fallback.
    pub clearance_defaulted: bool,
    /// True when `program.door_margin_mm` was not declared and 0 mm (per side)
    /// was used; the caller must report that fallback.
    pub door_margin_defaulted: bool,
}

impl Site {
    pub fn from_json(text: &str) -> Result<Site, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| format!("site: {e}"))?;
        let root = value
            .as_object()
            .ok_or("site: the document must be a JSON object")?;
        if root.get("kind").and_then(|v| v.as_str()) == Some("palpa-site-draft") {
            let fields = root
                .get("missing")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter(|m| m.get("required").and_then(|v| v.as_bool()) == Some(true))
                        .filter_map(|m| m.get("field").and_then(|v| v.as_str()))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "band / program".into());
            return Err(format!(
                "site: 这是未完成的 Site 草案，缺少 {fields}；请按 `missing` 清单补齐后重试"
            ));
        }

        let title = root
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("site")
            .to_string();
        let source = parse_source(root.get("source"))?;
        let (band, clearance_defaulted) = parse_band(required_object(root, "band")?)?;
        let (demand, door_margin_defaulted) = parse_program(required_object(root, "program")?)?;
        let locks = parse_locks(root.get("locks"), &demand, &band)?;
        let search = parse_search(root.get("search"))?;

        Ok(Site {
            title,
            source,
            band,
            demand,
            locks,
            search,
            clearance_defaulted,
            door_margin_defaulted,
        })
    }
}

fn parse_source(value: Option<&Value>) -> Result<SiteSource, String> {
    let Some(value) = value else {
        return Ok(SiteSource::default());
    };
    let object = value
        .as_object()
        .ok_or("site: `source` must be an object")?;
    let text = |key: &str| {
        object
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    Ok(SiteSource {
        space: text("space"),
        revision: text("revision"),
        room: text("room"),
    })
}

fn parse_band(object: &Map<String, Value>) -> Result<(Band, bool), String> {
    let x0 = number(object, "x0")?;
    let x1 = number(object, "x1")?;
    if x1 <= x0 {
        return Err(format!("site: band.x1 ({x1}) must be greater than band.x0 ({x0})"));
    }
    let south_y = optional_number(object, "south_y")?.unwrap_or(0.0);
    let depth_mm = number(object, "depth_mm")?;
    if depth_mm <= 0.0 {
        return Err("site: band.depth_mm must be positive".into());
    }
    let (clearance_mm, clearance_defaulted) = match optional_number(object, "clearance_mm")? {
        Some(value) if value > 0.0 => (value, false),
        Some(_) => return Err("site: band.clearance_mm must be positive".into()),
        None => (800.0, true),
    };
    let window = match object.get("window") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) if items.first().is_some_and(|v| v.is_array()) => {
            // Multi-segment form: [[a, b], [c, d], ...]
            let mut segments = Vec::with_capacity(items.len());
            for item in items {
                let (a, b) = pair(item, "band.window")?;
                if a < x0 || b > x1 || b <= a {
                    return Err(format!(
                        "site: band.window [{a}, {b}] must sit inside the band [{x0}, {x1}]"
                    ));
                }
                segments.push((a, b));
            }
            normalize_windows(segments)
        }
        Some(value) => {
            let (a, b) = pair(value, "band.window")?;
            if a < x0 || b > x1 || b <= a {
                return Err(format!(
                    "site: band.window [{a}, {b}] must sit inside the band [{x0}, {x1}]"
                ));
            }
            vec![(a, b)]
        }
    };
    // `band.corridor` is the standard field. The legacy `corridor_y` is
    // refused alone and refused when both are present with different ranges.
    let corridor_value = match (object.get("corridor"), object.get("corridor_y")) {
        (Some(std_field), Some(legacy)) => {
            let a = pair(std_field, "band.corridor")?;
            let b = pair(legacy, "band.corridor_y")?;
            if (a.0 - b.0).abs() > 1e-9 || (a.1 - b.1).abs() > 1e-9 {
                return Err(format!(
                    "site: band.corridor [{}, {}] 与旧字段 band.corridor_y [{}, {}] 冲突；只保留 band.corridor",
                    a.0, a.1, b.0, b.1
                ));
            }
            std_field
        }
        (Some(std_field), None) => std_field,
        (None, Some(_)) => {
            return Err(
                "site: band.corridor_y 是旧字段；请改用 band.corridor（旧草案用 `palpa draft convert` 转换）".into(),
            )
        }
        (None, None) => return Err("site: band.corridor [y0, y1] is required".into()),
    };
    let corridor_y = pair(corridor_value, "band.corridor")?;
    if corridor_y.1 <= corridor_y.0 {
        return Err(format!(
            "site: band.corridor y1 ({}) must be greater than y0 ({})",
            corridor_y.1, corridor_y.0
        ));
    }
    if corridor_y.1 > south_y + 1e-6 {
        return Err(format!(
            "site: the corridor must lie south of the band (corridor y1 {:.0} > band south_y {:.0})",
            corridor_y.1, south_y
        ));
    }
    let entry_x = number(object, "entry_x")?;
    if entry_x < x0 || entry_x > x1 {
        return Err(format!(
            "site: band.entry_x ({entry_x}) must lie within the band [{x0}, {x1}]"
        ));
    }
    let obstacles = match object.get("obstacles") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => {
            let list = value
                .as_array()
                .ok_or("site: band.obstacles must be an array")?;
            list.iter()
                .map(|item| {
                    let item = item
                        .as_object()
                        .ok_or("site: each obstacle must be an object")?;
                    let id = item
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("obstacle")
                        .to_string();
                    let x0 = number(item, "x0")?;
                    let y0 = number(item, "y0")?;
                    let x1 = number(item, "x1")?;
                    let y1 = number(item, "y1")?;
                    if x1 <= x0 || y1 <= y0 {
                        return Err(format!("site: obstacle {id} is empty"));
                    }
                    Ok(Obstacle {
                        id,
                        x0,
                        y0,
                        x1,
                        y1,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?
        }
    };

    Ok((
        Band {
            x0,
            x1,
            south_y,
            depth_mm,
            clearance_mm,
            window,
            corridor_y,
            entry_x,
            obstacles,
        },
        clearance_defaulted,
    ))
}

fn parse_program(object: &Map<String, Value>) -> Result<(Demand, bool), String> {
    let list = object
        .get("rooms")
        .and_then(|v| v.as_array())
        .ok_or("site: program.rooms must be a non-empty array")?;
    if list.is_empty() {
        return Err("site: program.rooms must not be empty".into());
    }
    let mut rooms = Vec::with_capacity(list.len());
    for item in list {
        let item = item
            .as_object()
            .ok_or("site: each room must be an object")?;
        let id = item
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|id| !id.trim().is_empty())
            .ok_or("site: each room needs a non-empty `id`")?;
        if rooms.iter().any(|room: &RoomReq| room.id == id) {
            return Err(format!("site: duplicate room id `{id}`"));
        }
        let kind = match item
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("D")
        {
            "P" | "p" | "program" | "项目室" => Kind::Program,
            "D" | "d" | "discussion" | "讨论室" => Kind::Discussion,
            other => {
                return Err(format!(
                    "site: room `{id}` has unknown kind `{other}` (P | D)"
                ));
            }
        };
        let min_width_mm = number(item, "min_width_mm")?;
        if min_width_mm <= 0.0 {
            return Err(format!("site: room `{id}` min_width_mm must be positive"));
        }
        let prefer_window = item
            .get("prefer_window")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        rooms.push(RoomReq {
            id: id.to_string(),
            kind,
            min_width_mm,
            prefer_window,
        });
    }
    let partition_mm = number(object, "partition_mm")?;
    if partition_mm < 0.0 {
        return Err("site: program.partition_mm must not be negative".into());
    }
    let door_mm = number(object, "door_mm")?;
    if door_mm <= 0.0 {
        return Err("site: program.door_mm must be positive".into());
    }
    let step_mm = number(object, "step_mm")?;
    if step_mm <= 0.0 {
        return Err("site: program.step_mm must be positive".into());
    }
    let (door_margin_mm, door_margin_defaulted) = match optional_number(object, "door_margin_mm")? {
        Some(value) if value >= 0.0 => (value, false),
        Some(_) => return Err("site: program.door_margin_mm must not be negative".into()),
        None => (0.0, true),
    };
    Ok((
        Demand {
            rooms,
            partition_mm,
            door_mm,
            door_margin_mm,
            step_mm,
        },
        door_margin_defaulted,
    ))
}

fn parse_locks(
    value: Option<&Value>,
    demand: &Demand,
    band: &Band,
) -> Result<Vec<Lock>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let list = value.as_array().ok_or("site: `locks` must be an array")?;
    let mut locks = Vec::with_capacity(list.len());
    for item in list {
        let item = item.as_object().ok_or("site: each lock must be an object")?;
        let room = item
            .get("room")
            .and_then(|v| v.as_str())
            .ok_or("site: each lock needs `room`")?;
        if !demand.rooms.iter().any(|req| req.id == room) {
            return Err(format!("site: lock targets undeclared room `{room}`"));
        }
        let x0 = number(item, "x0")?;
        let x1 = number(item, "x1")?;
        if x1 <= x0 {
            return Err(format!("site: lock `{room}` has an empty x range"));
        }
        if x0 < band.x0 - 1e-6 || x1 > band.x1 + 1e-6 {
            return Err(format!(
                "site: lock `{room}` [{x0}, {x1}] falls outside the band [{}, {}]",
                band.x0, band.x1
            ));
        }
        locks.push(Lock {
            room_id: room.to_string(),
            x0,
            x1,
        });
    }
    Ok(locks)
}

fn parse_search(value: Option<&Value>) -> Result<Search, String> {
    let Some(value) = value else {
        return Ok(Search::default());
    };
    let object = value
        .as_object()
        .ok_or("site: `search` must be an object")?;
    let max_layouts = optional_number(object, "max_layouts")?
        .map(|n| n as usize)
        .unwrap_or_else(|| Search::default().max_layouts);
    if max_layouts == 0 {
        return Err("site: search.max_layouts must be positive".into());
    }
    let time_limit_ms = optional_number(object, "time_limit_ms")?.map(|n| n as u64);
    if time_limit_ms == Some(0) {
        return Err("site: search.time_limit_ms must be positive".into());
    }
    Ok(Search {
        max_layouts,
        time_limit_ms,
    })
}

fn required_object<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a Map<String, Value>, String> {
    object
        .get(key)
        .and_then(|v| v.as_object())
        .ok_or_else(|| format!("site: `{key}` must be an object"))
}

fn number(object: &Map<String, Value>, key: &str) -> Result<f64, String> {
    optional_number(object, key)?.ok_or_else(|| format!("site: `{key}` is required"))
}

fn optional_number(object: &Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("site: `{key}` must be a number")),
    }
}

fn pair(value: &Value, what: &str) -> Result<(f64, f64), String> {
    let list = value
        .as_array()
        .ok_or_else(|| format!("site: {what} must be [a, b]"))?;
    let a = list
        .first()
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("site: {what}[0] must be a number"))?;
    let b = list
        .get(1)
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("site: {what}[1] must be a number"))?;
    Ok((a, b))
}


/// Convert a legacy Site draft (`band.corridor_y`) to the standard
/// `band.corridor` field. A draft that carries both fields with different
/// values is refused explicitly; so is a draft whose corridor is missing
/// twice under different names.
pub fn convert_legacy_draft(text: &str) -> Result<String, String> {
    let mut value: Value = serde_json::from_str(text).map_err(|e| format!("draft: {e}"))?;
    convert_legacy_draft_value(&mut value)?;
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

fn is_null(value: &Value) -> bool {
    matches!(value, Value::Null)
}

fn convert_legacy_draft_value(value: &mut Value) -> Result<(), String> {
    let Some(root) = value.as_object_mut() else {
        return Err("draft: document must be a JSON object".into());
    };
    if root.get("kind").and_then(|v| v.as_str()) != Some("palpa-site-draft") {
        return Ok(());
    }
    if let Some(band) = root.get_mut("band").and_then(|b| b.as_object_mut()) {
        let std_v = band.get("corridor").cloned();
        let legacy_v = band.get("corridor_y").cloned();
        match (std_v, legacy_v) {
            (Some(a), Some(b)) if !is_null(&a) && !is_null(&b) => {
                if a != b {
                    return Err(format!(
                        "DRAFT_CORRIDOR_CONFLICT: band.corridor ({a}) 与旧字段 band.corridor_y ({b}) 冲突；拒绝猜测哪一个是准的"
                    ));
                }
                band.remove("corridor_y");
            }
            (Some(a), Some(b)) => {
                if is_null(&a) && !is_null(&b) {
                    band.insert("corridor".into(), b);
                }
                band.remove("corridor_y");
            }
            (None, Some(b)) => {
                band.insert("corridor".into(), b);
                band.remove("corridor_y");
            }
            _ => {}
        }
    }
    if let Some(missing) = root.get_mut("missing").and_then(|m| m.as_array_mut()) {
        for entry in missing {
            if entry.get("field").and_then(|f| f.as_str()) == Some("band.corridor_y") {
                entry["field"] = serde_json::json!("band.corridor");
            }
        }
    }
    Ok(())
}

fn json_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = root;
    for part in path.split('.') {
        cur = cur.get(part)?;
    }
    Some(cur)
}

fn path_filled(root: &Value, path: &str) -> bool {
    match json_path(root, path) {
        None | Some(Value::Null) => false,
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(_) => true,
    }
}

fn blocking_missing(root: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(list) = root.get("missing").and_then(|v| v.as_array()) else {
        return out;
    };
    for entry in list {
        let blocking = entry.get("blocking").and_then(|v| v.as_bool()) == Some(true)
            || entry
                .get("kind")
                .and_then(|v| v.as_str())
                .is_some_and(|k| k.starts_with("skipped"));
        if blocking {
            let field = entry.get("field").and_then(|v| v.as_str()).unwrap_or("?");
            let refs: Vec<&str> = entry
                .get("refs")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
                .unwrap_or_default();
            let reason = entry.get("reason").and_then(|v| v.as_str()).unwrap_or("");
            out.push(format!("{field} [{}]: {reason}", refs.join(", ")));
        }
    }
    out
}

/// Band fields that the draft derived from the source room. A completion step
/// may not rewrite them (PRD v1.3 第五批 P0).
const BOUNDARY_FIELDS: [&str; 5] = ["x0", "x1", "south_y", "depth_mm", "window"];

/// Structural equality that treats `1900` and `1900.0` as the same value, so a
/// fill that only re-sends the draft's own numbers stays idempotent.
fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(p), Some(q)) => (p - q).abs() <= 1e-9,
            _ => false,
        },
        (Value::Array(xs), Value::Array(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| same_json(x, y))
        }
        (Value::Object(xs), Value::Object(ys)) => {
            xs.len() == ys.len()
                && xs
                    .iter()
                    .all(|(k, x)| ys.get(k).is_some_and(|y| same_json(x, y)))
        }
        _ => a == b,
    }
}

/// Explicit completion step: take a generated draft, merge only the filled
/// fields (`band`, `program`, `locks`, `search`, `title`, plus `confirm` for
/// pending confirmations), validate revision / exclusion / confirmations /
/// required values, and return the finished Site JSON.
///
/// The fill object only needs the missing parts; the caller does not remove
/// `kind`, rename keys or hand-edit the draft.
pub fn complete_draft(
    draft_text: &str,
    fill: &Value,
    expected_revision: Option<&str>,
) -> Result<String, String> {
    let mut draft: Value = serde_json::from_str(draft_text).map_err(|e| format!("draft: {e}"))?;
    let Some(root) = draft.as_object() else {
        return Err("draft: document must be a JSON object".into());
    };
    if root.get("kind").and_then(|v| v.as_str()) != Some("palpa-site-draft") {
        return Err("NOT_A_DRAFT: 输入不是 palpa-site-draft 草案".into());
    }
    convert_legacy_draft_value(&mut draft)?;
    let root = draft.as_object().expect("draft is an object");
    let revision = root
        .get("source")
        .and_then(|s| s.get("revision"))
        .and_then(|v| v.as_str())
        .ok_or("DRAFT_INVALID: 草案缺少 source.revision，无法追溯来源版本")?;
    if let Some(expected) = expected_revision {
        if !expected.eq_ignore_ascii_case(revision) {
            return Err(format!(
                "REVISION_CONFLICT: 草案基于 revision {revision}，期望 {expected}；旧草案请从当前重建重新生成"
            ));
        }
    }
    if root.get("status").and_then(|v| v.as_str()) == Some("blocked") {
        let blockers = blocking_missing(root);
        let detail = if blockers.is_empty() {
            "草案 status=blocked（禁区或待处理缺失项）".to_string()
        } else {
            format!("草案 status=blocked：{}", blockers.join("; "))
        };
        return Err(format!("DRAFT_BLOCKED: {detail}"));
    }
    let blockers = blocking_missing(root);
    if !blockers.is_empty() {
        return Err(format!(
            "DRAFT_BLOCKED: 选区内或无法定位的未验证对象阻断了正式求解：{}",
            blockers.join("; ")
        ));
    }

    let Some(fill) = fill.as_object() else {
        return Err("FILL_INVALID: 补齐内容必须是 JSON 对象".into());
    };
    let confirms: Vec<&str> = fill
        .get("confirm")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    let need_confirms: Vec<String> = root
        .get("missing")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter(|m| m.get("confirm").and_then(|v| v.as_bool()) == Some(true))
                .filter_map(|m| m.get("field").and_then(|v| v.as_str()).map(str::to_string))
                .filter(|field| !confirms.contains(&field.as_str()))
                .collect()
        })
        .unwrap_or_default();
    if !need_confirms.is_empty() {
        return Err(format!(
            "CONFIRM_REQUIRED: 以下待确认项须在 fill.confirm 中显式确认后才能完成：{}",
            need_confirms.join(", ")
        ));
    }

    // Merge only the whitelisted Site parts; `confirm` is consumed above.
    let mut merged = draft.clone();
    let mroot = merged.as_object_mut().expect("draft is an object");
    for (key, value) in fill {
        if key == "confirm" {
            continue;
        }
        if !["title", "band", "program", "locks", "search"].contains(&key.as_str()) {
            return Err(format!(
                "FILL_UNSUPPORTED_FIELD: {key}（补齐只接受 title/band/program/locks/search/confirm）"
            ));
        }
        match (mroot.get_mut(key), value) {
            (Some(Value::Object(dst)), Value::Object(src)) => {
                for (k, v) in src {
                    // PRD v1.3 / 第五批 P0: the band's boundary comes from the
                    // source room. A completion step may fill what the draft
                    // lacks, not move a wall: a different value is refused, and
                    // the same value keeps the completion idempotent. Anything
                    // else needs a fresh draft from the current revision, which
                    // invalidates the old confirmation.
                    if key == "band" && BOUNDARY_FIELDS.contains(&k.as_str()) {
                        if let Some(known) = dst.get(k) {
                            if !known.is_null() && !same_json(known, v) {
                                return Err(format!(
                                    "DRAFT_BOUNDARY_CHANGED: 补齐不能改 band.{k}（草案 {known}，补齐 {v}）；该边界来自原图房间，改动请从当前重建重新生成草案，旧确认随之失效"
                                ));
                            }
                        }
                    }
                    dst.insert(k.clone(), v.clone());
                }
            }
            _ => {
                mroot.insert(key.clone(), value.clone());
            }
        }
    }

    // Every required missing field must now hold a value.
    let mut still_missing: Vec<String> = Vec::new();
    if let Some(list) = root.get("missing").and_then(|v| v.as_array()) {
        for entry in list {
            let required = entry.get("required").and_then(|v| v.as_bool()) == Some(true);
            let confirm_only = entry.get("confirm").and_then(|v| v.as_bool()) == Some(true);
            if !required || confirm_only {
                continue;
            }
            let field = entry.get("field").and_then(|v| v.as_str()).unwrap_or("");
            if field == "room.excluded" {
                continue; // exclusion is blocked above; never fillable
            }
            if field == "band.window" {
                // optional declaration; only a confirmed segment list blocks
                continue;
            }
            if !path_filled(&merged, field) {
                still_missing.push(field.to_string());
            }
        }
    }
    if !still_missing.is_empty() {
        still_missing.sort();
        still_missing.dedup();
        return Err(format!(
            "DRAFT_INCOMPLETE: 仍缺少必填字段：{}",
            still_missing.join(", ")
        ));
    }

    // Canonical finished task: drop draft-only keys, keep the standard Site
    // shape; the parser below is the final authority.
    let mut out = Map::new();
    for key in [
        "title",
        "source",
        "band",
        "program",
        "locks",
        "search",
        "exclusion_zones",
    ] {
        if let Some(value) = merged.get(key) {
            out.insert(key.to_string(), value.clone());
        }
    }
    let text = serde_json::to_string_pretty(&Value::Object(out))
        .map_err(|e| format!("complete draft: {e}"))?;
    Site::from_json(&text).map_err(|e| format!("DRAFT_INVALID: {e}"))?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{solve_locked, Outcome};

    fn valid_site() -> String {
        r#"{
            "title": "T1 复现",
            "source": {"space": "t1-space.json", "revision": "abc", "room": "room#1"},
            "band": {
                "x0": 13552300, "x1": 13558300, "south_y": -338726,
                "depth_mm": 6000, "window": [13552300, 13556200],
                "corridor": [-340726, -338726], "entry_x": 13552300
            },
            "program": {
                "rooms": [
                    {"id": "P", "kind": "P", "min_width_mm": 2000, "prefer_window": true},
                    {"id": "D1", "kind": "D", "min_width_mm": 1500},
                    {"id": "D2", "kind": "D", "min_width_mm": 1500}
                ],
                "partition_mm": 100, "door_mm": 1000, "step_mm": 100
            },
            "locks": [{"room": "P", "x0": 13552300, "x1": 13554300}],
            "search": {"max_layouts": 500}
        }"#
        .to_string()
    }

    #[test]
    fn a_site_in_real_coordinates_solves() {
        let site = Site::from_json(&valid_site()).expect("valid site");
        assert_eq!(site.title, "T1 复现");
        assert_eq!(site.source.room.as_deref(), Some("room#1"));
        assert_eq!(site.band.south_y, -338_726.0);
        assert_eq!(site.locks.len(), 1);
        assert_eq!(site.search.max_layouts, 500);

        let outcome = solve_locked(&site.demand, &site.band, &site.locks, &site.search);
        let Outcome::Feasible(candidates) = outcome else {
            panic!("the locked site must be feasible");
        };
        assert_eq!(candidates[0].order[0], "P", "the lock keeps P west");
        assert_eq!(candidates[0].rooms[0].x0, 13_552_300.0);
        assert_eq!(candidates[0].rooms[0].x1, 13_554_300.0);
        assert!(candidates[0].rooms.iter().all(|room| room.door_reachable));
    }

    #[test]
    fn a_site_draft_is_refused_until_completed() {
        let text = r#"{
            "kind": "palpa-site-draft",
            "missing": [
                {"field": "band.corridor_y", "required": true},
                {"field": "band.window", "required": false}
            ]
        }"#;
        let error = Site::from_json(text).unwrap_err();
        assert!(error.contains("草案"), "{error}");
        assert!(error.contains("band.corridor_y"), "{error}");
        assert!(!error.contains("band.window"), "{error}");
    }

    #[test]
    fn a_site_can_set_a_wall_clock_limit() {
        let text = valid_site().replace(
            "\"max_layouts\": 500",
            "\"max_layouts\": 500, \"time_limit_ms\": 250",
        );
        let site = Site::from_json(&text).expect("optional time limit");
        assert_eq!(site.search.time_limit_ms, Some(250));

        let zero = valid_site().replace(
            "\"max_layouts\": 500",
            "\"max_layouts\": 500, \"time_limit_ms\": 0",
        );
        assert!(Site::from_json(&zero)
            .unwrap_err()
            .contains("time_limit_ms must be positive"));
    }

    #[test]
    fn a_corridor_north_of_the_band_is_refused() {
        let text = valid_site().replace("[-340726, -338726]", "[-338726, -337726]");
        let error = Site::from_json(&text).unwrap_err();
        assert!(error.contains("south of the band"), "{error}");
    }

    #[test]
    fn a_window_outside_the_band_is_refused() {
        let text = valid_site().replace("[13552300, 13556200]", "[13552300, 13560000]");
        let error = Site::from_json(&text).unwrap_err();
        assert!(error.contains("band.window"), "{error}");
    }

    #[test]
    fn duplicate_ids_and_unknown_locks_are_refused() {
        let text = valid_site().replace(
            r#"{"id": "D2", "kind": "D", "min_width_mm": 1500}"#,
            r#"{"id": "D1", "kind": "D", "min_width_mm": 1500}"#,
        );
        assert!(Site::from_json(&text).unwrap_err().contains("duplicate"));

        let text = valid_site().replace(r#"{"room": "P""#, r#"{"room": "X""#);
        let error = Site::from_json(&text).unwrap_err();
        assert!(error.contains("undeclared room"), "{error}");
    }

    fn fixture(name: &str) -> Site {
        let text = match name {
            "baseline" => include_str!("../../../docs/fixtures/plan-review/baseline.json"),
            "column" => include_str!("../../../docs/fixtures/plan-review/column.json"),
            "tiny" => include_str!("../../../docs/fixtures/plan-review/tiny.json"),
            "lock-ab" => include_str!("../../../docs/fixtures/plan-review/lock-ab.json"),
            "lock-ba" => include_str!("../../../docs/fixtures/plan-review/lock-ba.json"),
            other => panic!("unknown fixture {other}"),
        };
        Site::from_json(text).expect("fixture parses")
    }

    fn solve(site: &Site) -> Outcome {
        solve_locked(&site.demand, &site.band, &site.locks, &site.search)
    }

    #[test]
    fn fixtures_baseline_stays_feasible() {
        let site = fixture("baseline");
        assert!(site.clearance_defaulted, "fixtures predate clearance_mm");
        assert_eq!(site.band.clearance_mm, 800.0);
        let Outcome::Feasible(candidates) = solve(&site) else {
            panic!("baseline must be feasible");
        };
        let first = &candidates[0];
        assert_eq!(first.rooms[0].x0, 0.0);
        assert_eq!(first.rooms[0].x1, 1200.0);
        assert_eq!(first.rooms[1].x0, 1300.0);
        assert_eq!(first.rooms[1].x1, 3100.0);
        assert!((first.net_area_m2 - 5.70).abs() < 1e-6);
        assert!((first.partition_area_m2 - 0.19).abs() < 1e-6);
        assert!(first.rooms.iter().all(|room| room.door_reachable));
        assert!(first
            .rooms
            .iter()
            .all(|room| room.door_path_mm.unwrap_or(0.0) > 0.0));
    }

    #[test]
    fn fixtures_column_is_unsupported_with_its_id() {
        let site = fixture("column");
        let Outcome::Unsupported(issues) = solve(&site) else {
            panic!("a band column cannot pass this template");
        };
        assert_eq!(issues[0].refs, vec!["column".to_string()]);
        assert_eq!(issues[0].code, "UNSUPPORTED_BAND_OBSTACLE");
        assert!((issues[0].evidence["overlap_area_m2"].as_f64().unwrap() - 0.60).abs() < 1e-6);
    }

    #[test]
    fn fixtures_tiny_obstacle_is_passable() {
        let site = fixture("tiny");
        let Outcome::Feasible(candidates) = solve(&site) else {
            panic!("a 10 mm edge blocking must not cut a 1200 mm corridor");
        };
        assert!(candidates
            .iter()
            .all(|candidate| candidate.rooms.iter().all(|room| room.door_reachable)));
        assert!(candidates[0].rooms.iter().all(|room| {
            room.door_path_mm.unwrap_or(0.0) > 0.0
                && room.door_path.as_ref().map_or(0, Vec::len) >= 2
        }));
    }

    #[test]
    fn fixtures_lock_order_does_not_change_the_result() {
        let ab = fixture("lock-ab");
        let ba = fixture("lock-ba");
        let (Outcome::Feasible(a), Outcome::Feasible(b)) = (solve(&ab), solve(&ba)) else {
            panic!("both array orders must be feasible");
        };
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        let b_room = a[0]
            .rooms
            .iter()
            .find(|room| room.id == "B")
            .expect("B is placed");
        assert_eq!((b_room.x0, b_room.x1), (0.0, 1200.0));
        let a_room = a[0]
            .rooms
            .iter()
            .find(|room| room.id == "A")
            .expect("A is placed");
        assert_eq!((a_room.x0, a_room.x1), (1300.0, 3100.0));
        // Compared by id, the two files describe the same geometry.
        for id in ["A", "B"] {
            let left = a[0].rooms.iter().find(|room| room.id == id).unwrap();
            let right = b[0].rooms.iter().find(|room| room.id == id).unwrap();
            assert_eq!((left.x0, left.x1), (right.x0, right.x1));
        }
    }


    #[test]
    fn a_completion_cannot_move_the_band_it_was_derived_from() {
        let draft = r#"{
            "kind": "palpa-site-draft",
            "status": "incomplete",
            "title": "t",
            "source": {"space": "x.dwg", "revision": "rev-1", "room": "room#1"},
            "band": {"x0": 0, "x1": 3100, "south_y": 0, "depth_mm": 1900,
                     "window": null, "corridor": null, "entry_x": null, "obstacles": []},
            "program": null,
            "locks": [],
            "search": {"max_layouts": 10000},
            "missing": [
                {"field": "band.corridor", "required": true, "reason": "missing"},
                {"field": "band.entry_x", "required": true, "reason": "missing"},
                {"field": "program.rooms", "required": true, "reason": "missing"},
                {"field": "program.partition_mm", "required": true, "reason": "missing"},
                {"field": "program.door_mm", "required": true, "reason": "missing"},
                {"field": "program.step_mm", "required": true, "reason": "missing"}
            ]
        }"#;
        let program = serde_json::json!({
            "rooms": [
                {"id": "A", "kind": "D", "min_width_mm": 1200},
                {"id": "B", "kind": "D", "min_width_mm": 1200}
            ],
            "partition_mm": 100, "door_mm": 800, "step_mm": 50
        });
        let fill = |band: serde_json::Value| {
            serde_json::json!({
                "band": band,
                "program": program.clone(),
            })
        };

        // The boundary comes from the room: x1 and depth_mm cannot be rewritten.
        for (field, value) in [("x1", 4000.0), ("depth_mm", 2400.0)] {
            let mut band = serde_json::json!({"corridor": [-1200, 0], "entry_x": 0});
            band[field] = serde_json::json!(value);
            let error = complete_draft(draft, &fill(band), None)
                .expect_err("a moved boundary must be refused");
            assert!(error.starts_with("DRAFT_BOUNDARY_CHANGED"), "{error}");
            assert!(error.contains(&format!("band.{field}")), "{error}");
        }

        // Re-sending the draft's own numbers is idempotent (int vs float too).
        let band = serde_json::json!({
            "x0": 0, "x1": 3100.0, "south_y": 0.0, "depth_mm": 1900,
            "corridor": [-1200, 0], "entry_x": 0
        });
        let text = complete_draft(draft, &fill(band), None).expect("same values complete");
        let site = Site::from_json(&text).unwrap();
        assert_eq!(site.band.x1, 3100.0);
        assert_eq!(site.band.depth_mm, 1900.0);

        // Filling only what the draft lacks still works.
        let text = complete_draft(
            draft,
            &fill(serde_json::json!({"corridor": [-1200, 0], "entry_x": 0})),
            None,
        )
        .expect("missing-only fill completes");
        assert!(Site::from_json(&text).is_ok());
    }

    // ── 第五批 P0：开启区包含关系与走廊连接 ───────────────────────────────

    const V13: [(&str, &str); 5] = [
        ("depth-500", include_str!("../../../docs/fixtures/plan-v13/depth-500.json")),
        ("depth-799", include_str!("../../../docs/fixtures/plan-v13/depth-799.json")),
        ("depth-800", include_str!("../../../docs/fixtures/plan-v13/depth-800.json")),
        ("gap-1", include_str!("../../../docs/fixtures/plan-v13/gap-1.json")),
        ("gap-5000", include_str!("../../../docs/fixtures/plan-v13/gap-5000.json")),
    ];

    fn v13(name: &str) -> String {
        V13.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| t.to_string())
            .unwrap_or_else(|| panic!("unknown v13 fixture {name}"))
    }

    #[test]
    fn v13_leaf_zone_and_corridor_gap_matrix() {
        // The leaf zone is door_mm (800) deep from the south wall.
        for (name, depth, deficit) in [("depth-500", 500.0, 300.0), ("depth-799", 799.0, 1.0)] {
            let site = Site::from_json(&v13(name)).unwrap();
            let Outcome::Infeasible(issues) = solve(&site) else {
                panic!("{name} must be infeasible, not feasible");
            };
            assert_eq!(issues[0].code, "DOOR_OPENING_OUT_OF_ROOM", "{name}");
            assert_eq!(issues[0].required_mm, Some(800.0), "{name}");
            assert_eq!(issues[0].available_mm, Some(depth), "{name}");
            assert_eq!(issues[0].deficit_mm, Some(deficit), "{name}");
            assert!(issues[0].refs.iter().any(|r| r == "door"), "{name} names the door");
            assert_eq!(issues[0].evidence["leaf_depth_mm"], 800.0);
            assert_eq!(issues[0].evidence["room_depth_mm"], depth);
        }

        // Exactly door_mm deep is allowed (leaf touches the far wall).
        let site = Site::from_json(&v13("depth-800")).unwrap();
        let Outcome::Feasible(candidates) = solve(&site) else {
            panic!("depth-800 must stay feasible");
        };
        assert_eq!(candidates.len(), 3, "three layouts survive");

        // A gap between the corridor and the band is `unsupported`, with both
        // edges and the gap; 1 mm is a real gap, not float noise.
        for (name, gap) in [("gap-1", 1.0), ("gap-5000", 5000.0)] {
            let site = Site::from_json(&v13(name)).unwrap();
            let outcome = solve(&site);
            let Outcome::Unsupported(issues) = outcome else {
                panic!("{name} must be unsupported, got {outcome:?}");
            };
            assert_eq!(issues[0].code, "CORRIDOR_NOT_CONNECTED", "{name}");
            assert_eq!(issues[0].deficit_mm, Some(gap), "{name}");
            assert_eq!(issues[0].available_mm, Some(-gap), "{name} corridor edge");
            assert_eq!(issues[0].required_mm, Some(0.0), "{name} band edge");
            assert_eq!(issues[0].evidence["gap_mm"], gap);
        }
    }

    #[test]
    fn a_corridor_cutting_into_the_band_is_refused() {
        // The parser refuses it first ("earliest stage"): corridor y1 200 > south_y 0.
        let text = v13("depth-800")
            .replace("\"corridor\": [\n      -1200,\n      0\n    ]", "\"corridor\": [-1200, 200]");
        let error = Site::from_json(&text).expect_err("the parser must refuse an intruding corridor");
        assert!(error.contains("corridor must lie south"), "{error}");

        // A Band built directly (no parser) is still refused by precheck.
        let site = Site::from_json(&v13("depth-800")).unwrap();
        let mut band = site.band.clone();
        band.corridor_y = (-1200.0, 200.0);
        let outcome =
            crate::solve_locked(&site.demand, &band, &site.locks, &crate::Search::default());
        let Outcome::Infeasible(issues) = outcome else {
            panic!("an intruding corridor must be infeasible, got {outcome:?}");
        };
        assert_eq!(issues[0].code, "CORRIDOR_OVERLAPS_BAND");
        assert_eq!(issues[0].deficit_mm, Some(200.0));
    }

    #[test]
    fn a_tampered_candidate_is_refused_by_the_delivery_check() {
        // Solve at 800 mm, then hand the same candidate to the delivery verifier
        // with a 500 mm band: `precheck` never runs, so containment itself must
        // catch the 300 mm overrun.
        let ok = Site::from_json(&v13("depth-800")).unwrap();
        let Outcome::Feasible(candidates) = solve(&ok) else {
            panic!("depth-800 solves");
        };
        let mut tampered = ok.band.clone();
        tampered.depth_mm = 500.0;
        let result = crate::verify_for_delivery(&ok.demand, &tampered, &ok.locks, &candidates);
        let Err(issues) = result else {
            panic!("a tampered candidate must not pass the delivery check");
        };
        let issue = issues
            .iter()
            .find(|i| i.code == "DOOR_OPENING_OUT_OF_ROOM")
            .expect("containment issue");
        assert_eq!(issue.deficit_mm, Some(300.0));
    }

    // ── 第三批 T1/T2/T3 回归 ─────────────────────────────────────────────

    const V12: [(&str, &str); 6] = [
        ("door-2000", include_str!("../../../docs/fixtures/plan-v12/door-2000.json")),
        ("door-600", include_str!("../../../docs/fixtures/plan-v12/door-600.json")),
        ("corridor-799", include_str!("../../../docs/fixtures/plan-v12/corridor-799.json")),
        ("corridor-800", include_str!("../../../docs/fixtures/plan-v12/corridor-800.json")),
        ("corridor-805", include_str!("../../../docs/fixtures/plan-v12/corridor-805.json")),
        ("corridor-815", include_str!("../../../docs/fixtures/plan-v12/corridor-815.json")),
    ];

    fn v12(name: &str) -> String {
        V12.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| t.to_string())
            .unwrap_or_else(|| panic!("unknown v12 fixture {name}"))
    }

    #[test]
    fn v12_door_and_corridor_fixtures_match_the_acceptance_table() {
        // door-2000: two 2000 mm doors + 100 partition = 4100 > 3100 band.
        let site = Site::from_json(&v12("door-2000")).unwrap();
        let Outcome::Infeasible(issues) = solve(&site) else {
            panic!("door-2000 must be infeasible");
        };
        assert_eq!(issues[0].code, "BAND_TOO_SHORT");
        assert_eq!(issues[0].required_mm, Some(4100.0));
        assert_eq!(issues[0].available_mm, Some(3100.0));
        assert_eq!(issues[0].deficit_mm, Some(1000.0));
        assert_eq!(issues[0].evidence["room_required_mm"][0]["required_mm"], 2000.0);

        // door-600: clear opening 600 < required passage 800 → 200 mm short.
        let site = Site::from_json(&v12("door-600")).unwrap();
        let Outcome::Infeasible(issues) = solve(&site) else {
            panic!("door-600 must be infeasible");
        };
        assert_eq!(issues[0].code, "DOOR_TOO_NARROW");
        assert_eq!(issues[0].required_mm, Some(800.0));
        assert_eq!(issues[0].available_mm, Some(600.0));
        assert_eq!(issues[0].deficit_mm, Some(200.0));
        assert_eq!(issues[0].refs, vec!["A".to_string(), "B".to_string()]);

        // corridor-799: stays infeasible with a 1 mm gap.
        let site = Site::from_json(&v12("corridor-799")).unwrap();
        let Outcome::Infeasible(issues) = solve(&site) else {
            panic!("corridor-799 must be infeasible");
        };
        assert_eq!(issues[0].code, "CORRIDOR_TOO_NARROW");
        assert_eq!(issues[0].required_mm, Some(800.0));
        assert_eq!(issues[0].available_mm, Some(799.0));
        assert_eq!(issues[0].deficit_mm, Some(1.0));

        // corridor-800: zero-margin centreline passes; both doors reachable.
        for name in ["corridor-800", "corridor-805", "corridor-815"] {
            let site = Site::from_json(&v12(name)).unwrap();
            let Outcome::Feasible(candidates) = solve(&site) else {
                panic!("{name} must be feasible");
            };
            assert_eq!(candidates.len(), 3, "{name}");
            for candidate in &candidates {
                for room in &candidate.rooms {
                    assert!(room.door_reachable, "{name}: door {} unreachable", room.id);
                    let path = room.door_path.as_ref().expect("path evidence");
                    assert!(path.len() >= 2);
                    assert!(
                        crate::corridor::verify_path(
                            &site.band,
                            path,
                            room.door_x,
                            site.band.entry_x
                        )
                        .is_ok(),
                        "{name}: path of {} fails independent verification",
                        room.id
                    );
                }
                assert!(crate::verify_plan_candidate(
                    &site.demand,
                    &site.band,
                    &site.locks,
                    candidate
                )
                .is_empty());
            }
            // Same widths as the baseline family: 1200/1800, 1300/1700, 1400/1600.
            let first = &candidates[0];
            assert_eq!(first.rooms[0].net_width_mm, 1200.0);
            assert_eq!(first.rooms[1].net_width_mm, 1800.0);
            assert_eq!(first.rooms[0].door_x, 600.0);
            assert_eq!(first.rooms[1].door_x, 2200.0);
        }
    }

    #[test]
    fn old_inputs_default_door_margin_to_zero_and_report_it() {
        let base = Site::from_json(&v12("corridor-800")).unwrap();
        assert!(base.door_margin_defaulted);
        assert_eq!(base.demand.door_margin_mm, 0.0);
        assert_eq!(base.demand.band_min_width(), 2500.0);
        let json = crate::outcome_json(
            &solve(&base),
            &base.demand,
            &base.band,
            &base.locks,
            &base.search,
        );
        assert_eq!(json["demand"]["door_margin_mm"], 0.0);
        assert_eq!(json["demand"]["door_required_wall_mm"], 800.0);
        assert_eq!(json["demand"]["door_basis"], "effective_clear_opening");

        let declared = v12("corridor-800").replace(
            "\"door_mm\": 800,",
            "\"door_mm\": 800, \"door_margin_mm\": 25,",
        );
        let site = Site::from_json(&declared).unwrap();
        assert!(!site.door_margin_defaulted);
        assert_eq!(site.demand.door_margin_mm, 25.0);
        assert_eq!(site.demand.door_required_wall_mm(), 850.0);
        // 850 still fits the 1200 mm minimum rooms.
        assert!(matches!(solve(&site), Outcome::Feasible(_)));
    }

    #[test]
    fn window_segments_are_counted_as_their_union() {
        let with = |window: &str| {
            v12("corridor-800").replace("\"window\": null", &format!("\"window\": {window}"))
        };
        // Two disjoint north windows: effective 600 + 600 = 1200, not span 1600.
        let site = Site::from_json(&with("[[0, 600], [1000, 1600]]")).unwrap();
        assert_eq!(site.band.window, vec![(0.0, 600.0), (1000.0, 1600.0)]);
        assert_eq!(site.band.window_total_mm(), 1200.0);

        // Overlapping windows count once: [0,600] ∪ [400,1000] → [0,1000].
        let site = Site::from_json(&with("[[0, 600], [400, 1000]]")).unwrap();
        assert_eq!(site.band.window, vec![(0.0, 1000.0)]);
        assert_eq!(site.band.window_total_mm(), 1000.0);

        // A room's window length is its overlap with the union.
        let site = Site::from_json(&with("[[0, 600], [1000, 1600]]")).unwrap();
        let Outcome::Feasible(candidates) = solve(&site) else {
            panic!();
        };
        let first = &candidates[0];
        assert_eq!(first.rooms[0].window_mm, 800.0, "A x 0..1200 covers [0,600] + [1000,1200]");
        assert_eq!(first.rooms[1].window_mm, 300.0, "B x 1300..3100 covers [1300,1600]");

        // Out-of-band / reversed segments are still refused.
        assert!(Site::from_json(&with("[[0, 600], [1000, 3200]]")).is_err());
        assert!(Site::from_json(&with("[[0, 600], [500, 400]]")).is_err());
    }

    #[test]
    fn corridor_field_is_standard_and_legacy_conflicts_are_refused() {
        let legacy_only = v12("corridor-800").replace("\"corridor\"", "\"corridor_y\"");
        let err = Site::from_json(&legacy_only).unwrap_err();
        assert!(err.contains("band.corridor_y") && err.contains("band.corridor"), "{err}");

        // Both fields equal: accepted, conflict-free.
        let both_same = v12("corridor-800").replace(
            "\"corridor\": [",
            "\"corridor_y\": [-800, 0], \"corridor\": [",
        );
        assert!(Site::from_json(&both_same).is_ok());

        // Both fields different: explicitly refused.
        let conflict = v12("corridor-800").replace(
            "\"corridor\": [",
            "\"corridor_y\": [-900, 0], \"corridor\": [",
        );
        let err = Site::from_json(&conflict).unwrap_err();
        assert!(err.contains("冲突"), "{err}");
    }

    #[test]
    fn legacy_draft_is_converted_and_completion_needs_only_missing_fields() {
        let legacy = r#"{
            "kind": "palpa-site-draft",
            "status": "incomplete",
            "title": "Site draft · room#1",
            "source": {"space": "x.dwg", "revision": "rev-1", "room": "room#1"},
            "band": {"x0": 0, "x1": 3100, "south_y": 0, "depth_mm": 1900,
                     "window": null, "corridor_y": null, "entry_x": null, "obstacles": []},
            "program": null,
            "locks": [],
            "search": {"max_layouts": 10000},
            "exclusion_zones": [],
            "missing": [
                {"field": "band.corridor_y", "required": true, "reason": "old field"},
                {"field": "band.entry_x", "required": true, "reason": "missing"},
                {"field": "program.rooms", "required": true, "reason": "missing"},
                {"field": "program.partition_mm", "required": true, "reason": "missing"},
                {"field": "program.door_mm", "required": true, "reason": "missing"},
                {"field": "program.step_mm", "required": true, "reason": "missing"}
            ],
            "notes": []
        }"#;
        let converted = convert_legacy_draft(legacy).unwrap();
        assert!(converted.contains("\"corridor\": null"));
        assert!(!converted.contains("corridor_y"));

        // Still refused as a task until completed.
        assert!(Site::from_json(legacy).unwrap_err().contains("草案"));

        let fill = serde_json::json!({
            "band": {"corridor": [-1200, 0], "entry_x": 0},
            "program": {
                "rooms": [
                    {"id": "A", "kind": "D", "min_width_mm": 1200},
                    {"id": "B", "kind": "D", "min_width_mm": 1200}
                ],
                "partition_mm": 100, "door_mm": 800, "step_mm": 50
            }
        });
        // Stale revision is refused.
        let err = complete_draft(legacy, &fill, Some("rev-2")).unwrap_err();
        assert!(err.starts_with("REVISION_CONFLICT"), "{err}");
        // Missing a required field is named.
        let partial = serde_json::json!({
            "band": {"corridor": [-1200, 0]},
            "program": {
                "rooms": [{"id": "A", "kind": "D", "min_width_mm": 1200}],
                "partition_mm": 100, "door_mm": 800, "step_mm": 50
            }
        });
        let err = complete_draft(legacy, &partial, Some("rev-1")).unwrap_err();
        assert!(err.contains("DRAFT_INCOMPLETE") && err.contains("band.entry_x"), "{err}");

        // Complete: old draft + fill only → valid Site, same task for CLI & plan_import.
        let text = complete_draft(legacy, &fill, Some("rev-1")).unwrap();
        assert!(!text.contains("palpa-site-draft"));
        assert!(!text.contains("missing"));
        let site = Site::from_json(&text).unwrap();
        assert_eq!(site.source.revision.as_deref(), Some("rev-1"));
        assert_eq!(site.band.corridor_y, (-1200.0, 0.0));
        assert!(site.door_margin_defaulted);
        assert!(matches!(solve(&site), Outcome::Feasible(_)));
    }

    #[test]
    fn completion_requires_confirmations_and_refuses_blocked_drafts() {
        let draft = r#"{
            "kind": "palpa-site-draft",
            "status": "incomplete",
            "title": "t",
            "source": {"space": "x.dwg", "revision": "rev-1", "room": "room#1"},
            "band": {"x0": 0, "x1": 3100, "south_y": 0, "depth_mm": 1900,
                     "window": [[0, 600], [1000, 1600]],
                     "corridor": null, "entry_x": null, "obstacles": []},
            "program": null,
            "locks": [],
            "search": {"max_layouts": 10000},
            "missing": [
                {"field": "band.corridor", "required": true, "reason": "missing"},
                {"field": "band.entry_x", "required": true, "reason": "missing"},
                {"field": "band.window", "required": true, "confirm": true,
                 "reason": "两段北窗不连续，单窗格式无法表达；保留分段证据并要求确认"},
                {"field": "program.rooms", "required": true, "reason": "missing"},
                {"field": "program.partition_mm", "required": true, "reason": "missing"},
                {"field": "program.door_mm", "required": true, "reason": "missing"},
                {"field": "program.step_mm", "required": true, "reason": "missing"}
            ]
        }"#;
        let fill = serde_json::json!({
            "band": {"corridor": [-1200, 0], "entry_x": 0},
            "program": {
                "rooms": [
                    {"id": "A", "kind": "D", "min_width_mm": 1200},
                    {"id": "B", "kind": "D", "min_width_mm": 1200}
                ],
                "partition_mm": 100, "door_mm": 800, "step_mm": 50
            }
        });
        let err = complete_draft(draft, &fill, None).unwrap_err();
        assert!(err.contains("CONFIRM_REQUIRED") && err.contains("band.window"), "{err}");

        let mut confirmed = fill.clone();
        confirmed["confirm"] = serde_json::json!(["band.window"]);
        let text = complete_draft(draft, &confirmed, None).unwrap();
        let site = Site::from_json(&text).unwrap();
        assert_eq!(site.band.window, vec![(0.0, 600.0), (1000.0, 1600.0)]);
        assert_eq!(site.band.window_total_mm(), 1200.0);

        // Blocked (excluded room) drafts never complete.
        let blocked = draft
            .replace("\"status\": \"incomplete\"", "\"status\": \"blocked\"");
        let err = complete_draft(&blocked, &confirmed, None).unwrap_err();
        assert!(err.starts_with("DRAFT_BLOCKED"), "{err}");

        // Skipped-object blockers are carried in `missing` and stop completion.
        let with_skipped = draft.replace(
            "\"missing\": [",
            "\"missing\": [{\"field\": \"band\", \"required\": true, \"blocking\": true, \"kind\": \"skipped_region\", \"refs\": [\"0xAB\"], \"reason\": \"选区内存在未验证墙体\"},",
        );
        let err = complete_draft(&with_skipped, &confirmed, None).unwrap_err();
        assert!(err.contains("DRAFT_BLOCKED") && err.contains("0xAB"), "{err}");
    }

    fn shift_site(text: &str, dx: f64, dy: f64) -> String {
        let mut v: Value = serde_json::from_str(text).unwrap();
        let band = v["band"].as_object_mut().unwrap();
        for key in ["x0", "x1", "entry_x"] {
            band[key] = serde_json::json!(band[key].as_f64().unwrap() + dx);
        }
        band["south_y"] = serde_json::json!(band["south_y"].as_f64().unwrap() + dy);
        if let Some(c) = band["corridor"].as_array_mut() {
            for y in c.iter_mut() {
                *y = serde_json::json!(y.as_f64().unwrap() + dy);
            }
        }
        if let Some(w) = band.get_mut("window").and_then(|v| v.as_array_mut()) {
            if !w.is_empty() {
                if w[0].is_array() {
                    for seg in w.iter_mut() {
                        for x in seg.as_array_mut().unwrap() {
                            *x = serde_json::json!(x.as_f64().unwrap() + dx);
                        }
                    }
                } else {
                    for x in w.iter_mut() {
                        *x = serde_json::json!(x.as_f64().unwrap() + dx);
                    }
                }
            }
        }
        if let Some(obs) = band.get_mut("obstacles").and_then(|v| v.as_array_mut()) {
            for o in obs {
                for key in ["x0", "x1"] {
                    o[key] = serde_json::json!(o[key].as_f64().unwrap() + dx);
                }
                for key in ["y0", "y1"] {
                    o[key] = serde_json::json!(o[key].as_f64().unwrap() + dy);
                }
            }
        }
        if let Some(locks) = v.get_mut("locks").and_then(|v| v.as_array_mut()) {
            for l in locks {
                for key in ["x0", "x1"] {
                    l[key] = serde_json::json!(l[key].as_f64().unwrap() + dx);
                }
            }
        }
        serde_json::to_string(&v).unwrap()
    }

    #[test]
    fn translation_does_not_change_status_widths_or_locked_geometry() {
        let mut samples: Vec<(&str, String)> =
            V12.iter().map(|(n, t)| (*n, t.to_string())).collect();
        samples.push(("baseline", include_str!("../../../docs/fixtures/plan-review/baseline.json").to_string()));
        samples.push(("lock-ab", include_str!("../../../docs/fixtures/plan-review/lock-ab.json").to_string()));
        let offsets = [(0.0, 0.0), (0.37, -0.41), (13.5, 7.25), (1.3e7, -3.3e5)];
        for (name, text) in &samples {
            let base = Site::from_json(text).unwrap();
            let base_outcome = solve(&base);
            for (dx, dy) in offsets {
                let shifted_text = shift_site(text, dx, dy);
                let shifted = Site::from_json(&shifted_text)
                    .unwrap_or_else(|e| panic!("{name} ({dx},{dy}): {e}"));
                let outcome = solve(&shifted);
                assert_eq!(
                    outcome.status(),
                    base_outcome.status(),
                    "{name} shifted by ({dx}, {dy}) changed status"
                );
                match (&base_outcome, &outcome) {
                    (Outcome::Feasible(a), Outcome::Feasible(b)) => {
                        assert_eq!(a.len(), b.len(), "{name} ({dx},{dy})");
                        for (ca, cb) in a.iter().zip(b) {
                            assert_eq!(ca.order, cb.order, "{name} ({dx},{dy})");
                            for (ra, rb) in ca.rooms.iter().zip(&cb.rooms) {
                                assert!((ra.net_width_mm - rb.net_width_mm).abs() < 1e-6);
                                assert!(
                                    ((ra.x0 - base.band.x0) - (rb.x0 - shifted.band.x0)).abs()
                                        < 1e-6,
                                    "{name} ({dx},{dy}): room {} moved",
                                    ra.id
                                );
                                assert!(
                                    ((ra.door_x - base.band.x0) - (rb.door_x - shifted.band.x0))
                                        .abs()
                                        < 1e-6
                                );
                                assert!(rb.door_reachable);
                            }
                        }
                    }
                    (Outcome::Infeasible(a), Outcome::Infeasible(b)) => {
                        assert_eq!(a[0].code, b[0].code, "{name} ({dx},{dy})");
                        if let (Some(x), Some(y)) = (a[0].deficit_mm, b[0].deficit_mm) {
                            assert!((x - y).abs() < 1e-6, "{name} ({dx},{dy}) deficit drift");
                        }
                    }
                    (Outcome::Unsupported(a), Outcome::Unsupported(b)) => {
                        assert_eq!(a[0].code, b[0].code);
                        assert_eq!(a[0].refs, b[0].refs);
                    }
                    other => panic!("{name} ({dx},{dy}) outcome shape changed: {:?}", other.0.status()),
                }
            }
        }
    }
}
