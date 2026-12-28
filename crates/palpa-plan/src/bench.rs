//! Blind-test scoring (PRD §7 发布门槛): compare the reconstructed space graph
//! against human labels and report the numbers the release gates ask for —
//! one-to-one outline IoU, room precision/recall, door-connection F1 and the
//! P95 of the relative net-area error.
//!
//! IoU is rasterised on a square grid because room outlines are arbitrary
//! polygons; the cell size is a parameter and is echoed in the report, and the
//! polygon areas used in the IoU denominator are exact (shoelace), so the grid
//! only affects the intersection term.

use serde_json::{Map, Value};

#[derive(Clone, Debug)]
pub struct LabelRoom {
    pub id: String,
    pub polygon: Vec<(f64, f64)>,
    /// Declared net area; falls back to the polygon area when absent.
    pub area_m2: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct LabelDoor {
    pub center: (f64, f64),
    /// Room ids on the two sides; "outside" when one side is open air.
    pub rooms: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Labels {
    pub drawing: Option<String>,
    pub rooms: Vec<LabelRoom>,
    pub doors: Vec<LabelDoor>,
}

impl Labels {
    pub fn from_json(text: &str) -> Result<Labels, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| format!("labels: {e}"))?;
        let root = value
            .as_object()
            .ok_or("labels: the document must be a JSON object")?;
        let mut labels = Labels {
            drawing: root
                .get("drawing")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            ..Labels::default()
        };
        for item in array(root, "rooms")? {
            let room = item.as_object().ok_or("labels.rooms[] must be objects")?;
            let id = room
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or("labels.rooms[].id is required")?
                .to_string();
            let polygon = polygon(room)?;
            if polygon.len() < 3 {
                return Err(format!("labels.room {id}: polygon needs at least 3 points"));
            }
            labels.rooms.push(LabelRoom {
                id,
                polygon,
                area_m2: room.get("area_m2").and_then(|v| v.as_f64()),
            });
        }
        for item in array(root, "doors")? {
            let door = item.as_object().ok_or("labels.doors[] must be objects")?;
            let center = point_of(door, "center")?;
            let rooms = door
                .get("rooms")
                .and_then(|v| v.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            labels.doors.push(LabelDoor { center, rooms });
        }
        Ok(labels)
    }
}

fn array<'a>(root: &'a Map<String, Value>, key: &str) -> Result<&'a [Value], String> {
    match root.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(format!("labels.{key} must be an array")),
    }
}

fn polygon(object: &Map<String, Value>) -> Result<Vec<(f64, f64)>, String> {
    let list = object
        .get("polygon")
        .and_then(|v| v.as_array())
        .ok_or("labels.rooms[].polygon is required")?;
    list.iter()
        .map(|pair| {
            let pair = pair.as_array().ok_or("polygon points must be [x, y]")?;
            match (pair.first().and_then(|v| v.as_f64()), pair.get(1).and_then(|v| v.as_f64())) {
                (Some(x), Some(y)) => Ok((x, y)),
                _ => Err("polygon points must be finite [x, y]".to_string()),
            }
        })
        .collect()
}

fn point_of(object: &Map<String, Value>, key: &str) -> Result<(f64, f64), String> {
    let pair = object
        .get(key)
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("labels.doors[].{key} is required"))?;
    match (pair.first().and_then(|v| v.as_f64()), pair.get(1).and_then(|v| v.as_f64())) {
        (Some(x), Some(y)) => Ok((x, y)),
        _ => Err(format!("labels.doors[].{key} must be [x, y]")),
    }
}

/// Raster resolution and the release-gate thresholds.
#[derive(Clone, Debug)]
pub struct BenchConfig {
    pub cell_mm: f64,
    /// Minimum IoU for two outlines to be considered the same room.
    pub iou_match: f64,
    /// PRD target for an accepted one-to-one match.
    pub iou_target: f64,
    pub door_tol_mm: f64,
}

impl Default for BenchConfig {
    fn default() -> BenchConfig {
        BenchConfig {
            cell_mm: 50.0,
            iou_match: 0.5,
            iou_target: 0.95,
            door_tol_mm: 300.0,
        }
    }
}

/// One detected room: id (as the CLI prints it), outline, net area.
#[derive(Clone, Debug)]
pub struct DetectedRoom {
    pub id: String,
    pub polygon: Vec<(f64, f64)>,
    pub area_m2: f64,
}

/// One detected door: centre and the rooms on its two sides ("outside" when
/// the other side is open air).
#[derive(Clone, Debug)]
pub struct DetectedDoor {
    pub center: (f64, f64),
    pub rooms: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct RoomPair {
    pub label: String,
    pub detected: String,
    pub iou: f64,
    pub area_error: f64,
}

#[derive(Clone, Debug, Default)]
pub struct DoorScore {
    pub labels: usize,
    pub detected: usize,
    pub matched: usize,
    pub correct: usize,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
}

#[derive(Clone, Debug)]
pub struct BenchReport {
    pub label_rooms: usize,
    pub detected_rooms: usize,
    pub pairs: Vec<RoomPair>,
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
    pub mean_iou: f64,
    pub min_iou: f64,
    /// Share of matched pairs whose IoU reaches `iou_target`.
    pub share_at_target: f64,
    pub p95_area_error: f64,
    pub doors: DoorScore,
    pub config: BenchConfig,
}

impl BenchReport {
    /// PRD §7 release gates. Any `false` blocks the blind-test claim.
    pub fn gates(&self) -> Value {
        serde_json::json!({
            "rooms_precision_at_95": self.precision >= 0.95,
            "rooms_recall_at_95": self.recall >= 0.95,
            "outline_iou_at_target": self.share_at_target >= 0.95,
            "door_f1_at_95": self.doors.f1 >= 0.95,
            "area_p95_at_1_percent": self.p95_area_error <= 0.01,
        })
    }

    pub fn to_json(&self) -> Value {
        let pairs = self
            .pairs
            .iter()
            .map(|p| {
                serde_json::json!({
                    "label": p.label,
                    "detected": p.detected,
                    "iou": (p.iou * 1e4).round() / 1e4,
                    "area_error": (p.area_error * 1e6).round() / 1e6,
                })
            })
            .collect::<Vec<_>>();
        serde_json::json!({
            "schema_version": "1.0",
            "config": {
                "cell_mm": self.config.cell_mm,
                "iou_match": self.config.iou_match,
                "iou_target": self.config.iou_target,
                "door_tol_mm": self.config.door_tol_mm,
            },
            "rooms": {
                "labels": self.label_rooms,
                "detected": self.detected_rooms,
                "matched": self.pairs.len(),
                "precision": round4(self.precision),
                "recall": round4(self.recall),
                "f1": round4(self.f1),
                "mean_iou": round4(self.mean_iou),
                "min_iou": round4(self.min_iou),
                "share_iou_at_target": round4(self.share_at_target),
                "p95_area_error": round4(self.p95_area_error),
                "missing": self.missing,
                "extra": self.extra,
                "pairs": pairs,
            },
            "doors": {
                "labels": self.doors.labels,
                "detected": self.doors.detected,
                "matched": self.doors.matched,
                "correct": self.doors.correct,
                "precision": round4(self.doors.precision),
                "recall": round4(self.doors.recall),
                "f1": round4(self.doors.f1),
            },
            "gates": self.gates(),
            "note": "IoU 在 cell_mm 栅格上求交，面积用鞋带公式；门连接按房间配对映射后比对两侧集合",
        })
    }
}

fn round4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

pub fn score(
    labels: &Labels,
    rooms: &[DetectedRoom],
    doors: &[DetectedDoor],
    config: &BenchConfig,
) -> BenchReport {
    let mut scored: Vec<(usize, usize, f64)> = Vec::new();
    for (li, label) in labels.rooms.iter().enumerate() {
        for (di, room) in rooms.iter().enumerate() {
            let iou = iou(&label.polygon, &room.polygon, config.cell_mm);
            if iou > 0.0 {
                scored.push((li, di, iou));
            }
        }
    }
    // Greedy one-to-one matching, best overlap first: the same rule the PRD
    // uses for "一对一匹配", so an extra detected room cannot steal a label's
    // best partner.
    scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut used_label = vec![false; labels.rooms.len()];
    let mut used_room = vec![false; rooms.len()];
    let mut pairs = Vec::new();
    for (li, di, iou) in scored {
        if used_label[li] || used_room[di] || iou < config.iou_match {
            continue;
        }
        used_label[li] = true;
        used_room[di] = true;
        let label_area = labels.rooms[li]
            .area_m2
            .unwrap_or_else(|| polygon_area(&labels.rooms[li].polygon) / 1e6);
        let area_error = if label_area > 0.0 {
            (rooms[di].area_m2 - label_area).abs() / label_area
        } else {
            0.0
        };
        pairs.push(RoomPair {
            label: labels.rooms[li].id.clone(),
            detected: rooms[di].id.clone(),
            iou,
            area_error,
        });
    }

    let matched = pairs.len() as f64;
    let precision = if rooms.is_empty() {
        0.0
    } else {
        matched / rooms.len() as f64
    };
    let recall = if labels.rooms.is_empty() {
        0.0
    } else {
        matched / labels.rooms.len() as f64
    };
    let f1 = if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    };
    let mean_iou = if pairs.is_empty() {
        0.0
    } else {
        pairs.iter().map(|p| p.iou).sum::<f64>() / pairs.len() as f64
    };
    let min_iou = pairs
        .iter()
        .map(|p| p.iou)
        .fold(f64::INFINITY, f64::min);
    let min_iou = if min_iou.is_finite() { min_iou } else { 0.0 };
    let share_at_target = if pairs.is_empty() {
        0.0
    } else {
        pairs.iter().filter(|p| p.iou >= config.iou_target).count() as f64 / pairs.len() as f64
    };
    let mut errors: Vec<f64> = pairs.iter().map(|p| p.area_error).collect();
    errors.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p95_area_error = if errors.is_empty() {
        0.0
    } else {
        let index = ((errors.len() as f64 * 0.95).ceil() as usize).saturating_sub(1);
        errors[index.min(errors.len() - 1)]
    };

    // Map detected rooms to label ids so a door's two sides can be compared as
    // sets: an unmatched side becomes `unmatched:<id>` and never silently
    // passes as the labelled neighbour.
    let mapping: std::collections::BTreeMap<&str, &str> = pairs
        .iter()
        .map(|p| (p.detected.as_str(), p.label.as_str()))
        .collect();
    let door_sets = |rooms: &[String]| -> Vec<String> {
        let mut out: Vec<String> = rooms
            .iter()
            .map(|id| {
                mapping
                    .get(id.as_str())
                    .map(|label| label.to_string())
                    .unwrap_or_else(|| format!("unmatched:{id}"))
            })
            .collect();
        if out.is_empty() {
            out.push("outside".to_string());
        }
        out.sort();
        out.dedup();
        out
    };

    let mut used_detected_door = vec![false; doors.len()];
    let mut matched_doors = 0usize;
    let mut correct_doors = 0usize;
    for door in &labels.doors {
        let mut best: Option<(usize, f64)> = None;
        for (di, detected) in doors.iter().enumerate() {
            if used_detected_door[di] {
                continue;
            }
            let dx = detected.center.0 - door.center.0;
            let dy = detected.center.1 - door.center.1;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance <= config.door_tol_mm && best.is_none_or(|(_, d)| distance < d) {
                best = Some((di, distance));
            }
        }
        if let Some((di, _)) = best {
            used_detected_door[di] = true;
            matched_doors += 1;
            let mut want = door.rooms.clone();
            want.sort();
            want.dedup();
            if want.is_empty() {
                want.push("outside".to_string());
            }
            if door_sets(&doors[di].rooms) == want {
                correct_doors += 1;
            }
        }
    }
    let door_precision = if doors.is_empty() {
        0.0
    } else {
        correct_doors as f64 / doors.len() as f64
    };
    let door_recall = if labels.doors.is_empty() {
        0.0
    } else {
        correct_doors as f64 / labels.doors.len() as f64
    };
    let door_f1 = if door_precision + door_recall > 0.0 {
        2.0 * door_precision * door_recall / (door_precision + door_recall)
    } else {
        0.0
    };

    BenchReport {
        label_rooms: labels.rooms.len(),
        detected_rooms: rooms.len(),
        missing: labels
            .rooms
            .iter()
            .enumerate()
            .filter(|(i, _)| !used_label[*i])
            .map(|(_, r)| r.id.clone())
            .collect(),
        extra: rooms
            .iter()
            .enumerate()
            .filter(|(i, _)| !used_room[*i])
            .map(|(_, r)| r.id.clone())
            .collect(),
        pairs,
        precision,
        recall,
        f1,
        mean_iou,
        min_iou,
        share_at_target,
        p95_area_error,
        doors: DoorScore {
            labels: labels.doors.len(),
            detected: doors.len(),
            matched: matched_doors,
            correct: correct_doors,
            precision: door_precision,
            recall: door_recall,
            f1: door_f1,
        },
        config: config.clone(),
    }
}

/// Intersection over union on a square grid. The two areas are exact polygon
/// areas, so only the overlap is approximated.
pub fn iou(a: &[(f64, f64)], b: &[(f64, f64)], cell_mm: f64) -> f64 {
    let cell = cell_mm.max(1.0);
    let area_a = polygon_area(a);
    let area_b = polygon_area(b);
    if area_a <= 0.0 || area_b <= 0.0 {
        return 0.0;
    }
    let (ax0, ay0, ax1, ay1) = bbox(a);
    let (bx0, by0, bx1, by1) = bbox(b);
    let x0 = ax0.max(bx0);
    let y0 = ay0.max(by0);
    let x1 = ax1.min(bx1);
    let y1 = ay1.min(by1);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let mut overlap = 0.0;
    let mut y = y0 + cell / 2.0;
    while y < y1 {
        let mut x = x0 + cell / 2.0;
        while x < x1 {
            if inside((x, y), a) && inside((x, y), b) {
                overlap += cell * cell;
            }
            x += cell;
        }
        y += cell;
    }
    let union = area_a + area_b - overlap;
    if union <= 0.0 {
        0.0
    } else {
        (overlap / union).clamp(0.0, 1.0)
    }
}

fn bbox(polygon: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for (x, y) in polygon {
        x0 = x0.min(*x);
        y0 = y0.min(*y);
        x1 = x1.max(*x);
        y1 = y1.max(*y);
    }
    (x0, y0, x1, y1)
}

fn polygon_area(polygon: &[(f64, f64)]) -> f64 {
    let n = polygon.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let (x1, y1) = polygon[i];
        let (x2, y2) = polygon[(i + 1) % n];
        sum += x1 * y2 - x2 * y1;
    }
    (sum / 2.0).abs()
}

fn inside(point: (f64, f64), polygon: &[(f64, f64)]) -> bool {
    let (px, py) = point;
    let n = polygon.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        let crosses = (yi > py) != (yj > py)
            && px < (xj - xi) * (py - yi) / (yj - yi) + xi;
        if crosses {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, w: f64, h: f64) -> Vec<(f64, f64)> {
        vec![(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)]
    }

    fn labels() -> Labels {
        Labels {
            drawing: None,
            rooms: vec![
                LabelRoom { id: "r1".into(), polygon: square(0.0, 0.0, 4000.0, 3000.0), area_m2: Some(12.0) },
                LabelRoom { id: "r2".into(), polygon: square(4100.0, 0.0, 4000.0, 3000.0), area_m2: Some(12.0) },
            ],
            doors: vec![LabelDoor { center: (4050.0, 1500.0), rooms: vec!["r1".into(), "r2".into()] }],
        }
    }

    fn detected() -> (Vec<DetectedRoom>, Vec<DetectedDoor>) {
        let rooms = vec![
            DetectedRoom { id: "room#1".into(), polygon: square(0.0, 0.0, 4000.0, 3000.0), area_m2: 12.0 },
            DetectedRoom { id: "room#2".into(), polygon: square(4100.0, 0.0, 4000.0, 3000.0), area_m2: 12.0 },
        ];
        let doors = vec![DetectedDoor {
            center: (4050.0, 1500.0),
            rooms: vec!["room#1".into(), "room#2".into()],
        }];
        (rooms, doors)
    }

    #[test]
    fn identical_geometry_scores_one() {
        let (rooms, doors) = detected();
        let report = score(&labels(), &rooms, &doors, &BenchConfig::default());
        assert_eq!(report.pairs.len(), 2);
        assert!((report.precision - 1.0).abs() < 1e-9);
        assert!((report.recall - 1.0).abs() < 1e-9);
        assert!(report.mean_iou > 0.99, "mean iou {}", report.mean_iou);
        assert_eq!(report.p95_area_error, 0.0);
        assert!((report.doors.f1 - 1.0).abs() < 1e-9);
        let gates = report.gates();
        assert_eq!(gates["rooms_precision_at_95"], serde_json::json!(true));
    }

    #[test]
    fn a_shifted_outline_still_matches_but_loses_iou_and_area_agrees() {
        let (_, doors) = detected();
        let shifted = vec![DetectedRoom {
            id: "room#1".into(),
            polygon: square(200.0, 0.0, 4000.0, 3000.0),
            area_m2: 12.0,
        }];
        let report = score(&labels(), &shifted, &doors, &BenchConfig::default());
        assert_eq!(report.pairs.len(), 1, "200 mm shift stays inside the match threshold");
        assert!(report.pairs[0].iou < 0.99 && report.pairs[0].iou > 0.8, "iou {}", report.pairs[0].iou);
        assert_eq!(report.pairs[0].area_error, 0.0);
        assert!((report.recall - 0.5).abs() < 1e-9, "one of two rooms found");
        assert!(report.missing.contains(&"r2".to_string()));
    }

    #[test]
    fn an_extra_room_lowers_precision_without_stealing_a_pair() {
        let (mut rooms, doors) = detected();
        rooms.push(DetectedRoom {
            id: "room#9".into(),
            polygon: square(9000.0, 0.0, 1000.0, 1000.0),
            area_m2: 1.0,
        });
        let report = score(&labels(), &rooms, &doors, &BenchConfig::default());
        assert_eq!(report.pairs.len(), 2);
        assert!((report.precision - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(report.extra, vec!["room#9".to_string()]);
    }

    #[test]
    fn a_door_that_links_the_wrong_rooms_is_not_correct() {
        let (rooms, _) = detected();
        let wrong = vec![DetectedDoor {
            center: (4050.0, 1500.0),
            rooms: vec!["room#1".into(), "outside".into()],
        }];
        let report = score(&labels(), &rooms, &wrong, &BenchConfig::default());
        assert_eq!(report.doors.matched, 1, "door centre is found");
        assert_eq!(report.doors.correct, 0, "but the connection differs");
        assert!((report.doors.f1).abs() < 1e-9);
    }
}
