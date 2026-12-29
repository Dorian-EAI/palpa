//! Space reconstruction: wall axes + left/right widths → wall faces → rooms,
//! then doors matched to their host walls and the room graph those doors make.
//!
//! This is the PRD's F2. Tianzheng's `TDbWall` blob stores the axis and the two
//! face offsets, not the drawn face lines, so the faces we synthesise are
//! continuous through openings: a room is already closed, and a door is an
//! edge in the adjacency graph rather than a gap to seal.
//!
//! The polygonisation is a planar-subdivision walk: split segments at
//! intersections, snap nodes on a tolerance grid, then walk each directed edge
//! always taking the clockwise-most turn, which yields the minimal cycles. The
//! outer boundary comes out with negative signed area and is dropped.
//!
//! Doors: an opening is hosted by the wall whose thickened footprint contains
//! its insertion point. Sampling just beyond each face at the door gives the
//! room on either side (or none = outside). Rooms joined by a door form one
//! group. The drawing carries no entrance reference, so entrance reachability
//! is reported as not evaluated instead of guessed.
//!
//! Corrections (PRD F2 补线 / 指定宿主) enter as a [`SpacePatch`]: manual faces
//! join the subdivision with their own provenance, and a host override wins
//! over distance matching. Both are validated and either applied or reported —
//! never silently dropped.

use std::collections::{BTreeMap, HashMap};

/// A manually drawn face segment (PRD F2 补线). `id` is carried into every
/// issue that mentions the segment.
#[derive(Clone, Debug)]
pub struct ManualFace {
    pub id: String,
    pub a: (f64, f64),
    pub b: (f64, f64),
}

/// Assign an opening to a specific wall (PRD F2 指定宿主).
#[derive(Clone, Debug)]
pub struct HostOverride {
    pub opening: String,
    pub wall: String,
}

/// An area the user forbids (PRD F2 划禁区). Rooms overlapping it are marked,
/// never clipped: the polygon stays as evidence.
#[derive(Clone, Debug)]
pub struct ExcludeZone {
    pub id: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// Name a room by a point inside it (PRD F2 重命名). Points survive geometry
/// changes that reorder the room list.
#[derive(Clone, Debug)]
pub struct RoomName {
    pub at: (f64, f64),
    pub name: String,
}

/// Confirm a room's boundary by a point inside it (PRD F2 确认边界).
#[derive(Clone, Debug)]
pub struct RoomConfirm {
    pub at: (f64, f64),
    pub name: Option<String>,
}

/// A declared entrance reference (PRD F2 入口). Reachability is a door-graph
/// fact: the entry room's group is reachable, every other room is listed.
#[derive(Clone, Debug)]
pub struct Entry {
    pub at: (f64, f64),
    pub room: Option<usize>,
    pub reachable_rooms: Vec<usize>,
    pub unreachable_rooms: Vec<usize>,
}

/// Validated corrections. Parsing is separate from application so a bad patch
/// is rejected before any geometry is rebuilt.
#[derive(Clone, Debug, Default)]
pub struct SpacePatch {
    /// Digest of the drawing this patch was written against.
    pub base_sha256: Option<String>,
    pub manual_faces: Vec<ManualFace>,
    pub host_overrides: Vec<HostOverride>,
    pub exclude_zones: Vec<ExcludeZone>,
    pub names: Vec<RoomName>,
    pub confirms: Vec<RoomConfirm>,
    /// Entrance reference point; one per revision.
    pub entry: Option<(f64, f64)>,
}

/// How far a manually assigned host may sit from the wall footprint; beyond
/// this the assignment is reported instead of applied.
pub const HOST_OVERRIDE_TOL_MM: f64 = 300.0;

impl SpacePatch {
    /// Parse the patch JSON. Unknown operations and malformed points are
    /// errors, not skips — a typo must not silently change nothing.
    pub fn from_json(text: &str) -> Result<SpacePatch, String> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("patch: {e}"))?;
        let base_sha256 = value
            .get("base_sha256")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let operations = value
            .get("operations")
            .and_then(|v| v.as_array())
            .ok_or("patch: `operations` must be an array")?;

        let mut patch = SpacePatch {
            base_sha256,
            ..Default::default()
        };
        for (index, op) in operations.iter().enumerate() {
            let kind = op
                .get("op")
                .and_then(|v| v.as_str())
                .ok_or_else(|| format!("patch: operation #{index} has no `op`"))?;
            match kind {
                "add_face" => {
                    let a = point(op.get("a"), &format!("operation #{index} `a`"))?;
                    let b = point(op.get("b"), &format!("operation #{index} `b`"))?;
                    if dist(a, b) < 1e-6 {
                        return Err(format!(
                            "patch: operation #{index} `add_face` has zero length"
                        ));
                    }
                    let id = op
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("manual-{}", index + 1));
                    patch.manual_faces.push(ManualFace { id, a, b });
                }
                "assign_host" => {
                    let opening = op
                        .get("opening")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| {
                            format!("patch: operation #{index} `assign_host` needs `opening`")
                        })?;
                    let wall = op.get("wall").and_then(|v| v.as_str()).ok_or_else(|| {
                        format!("patch: operation #{index} `assign_host` needs `wall`")
                    })?;
                    patch.host_overrides.push(HostOverride {
                        opening: opening.to_string(),
                        wall: wall.to_string(),
                    });
                }
                "exclude" => {
                    let rect = op
                        .get("rect")
                        .and_then(|v| v.as_array())
                        .ok_or_else(|| {
                            format!("patch: operation #{index} `exclude` needs `rect` [x0,y0,x1,y1]")
                        })?;
                    let number = |at: usize| {
                        rect.get(at).and_then(|v| v.as_f64()).ok_or_else(|| {
                            format!("patch: operation #{index} `exclude` rect#{at} must be a number")
                        })
                    };
                    let (x0, y0, x1, y1) = (number(0)?, number(1)?, number(2)?, number(3)?);
                    if x1 <= x0 || y1 <= y0 {
                        return Err(format!(
                            "patch: operation #{index} `exclude` rect is empty ({x0},{y0})..({x1},{y1})"
                        ));
                    }
                    let id = op
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("zone-{}", index + 1));
                    patch.exclude_zones.push(ExcludeZone { id, x0, y0, x1, y1 });
                }
                "name_room" => {
                    let at = point(op.get("at"), &format!("operation #{index} `at`"))?;
                    let name = op
                        .get("name")
                        .and_then(|v| v.as_str())
                        .filter(|name| !name.trim().is_empty())
                        .ok_or_else(|| {
                            format!("patch: operation #{index} `name_room` needs a non-empty `name`")
                        })?;
                    patch.names.push(RoomName {
                        at,
                        name: name.to_string(),
                    });
                }
                "confirm_room" => {
                    let at = point(op.get("at"), &format!("operation #{index} `at`"))?;
                    let name = op
                        .get("name")
                        .and_then(|v| v.as_str())
                        .filter(|name| !name.trim().is_empty())
                        .map(str::to_string);
                    patch.confirms.push(RoomConfirm { at, name });
                }
                "set_entry" => {
                    if patch.entry.is_some() {
                        return Err(format!(
                            "patch: operation #{index} sets a second entry; one entrance per revision"
                        ));
                    }
                    let at = point(op.get("at"), &format!("operation #{index} `at`"))?;
                    patch.entry = Some(at);
                }
                other => {
                    return Err(format!(
                        "patch: operation #{index} uses unknown op `{other}` \
                         (add_face | assign_host | exclude | name_room | confirm_room | set_entry)"
                    ));
                }
            }
        }
        Ok(patch)
    }
}

fn point(value: Option<&serde_json::Value>, what: &str) -> Result<(f64, f64), String> {
    let array = value
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("patch: {what} must be [x, y]"))?;
    let x = array
        .first()
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("patch: {what}[0] must be a number"))?;
    let y = array
        .get(1)
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("patch: {what}[1] must be a number"))?;
    Ok((x, y))
}

/// A wall as Tianzheng stores it: an axis plus two face offsets.
#[derive(Clone, Debug)]
pub struct Wall {
    pub a: (f64, f64),
    pub b: (f64, f64),
    /// 左侧宽 — distance from the axis to the face on the left of `a→b`.
    pub left: f64,
    /// 右侧宽 — distance to the face on the right.
    pub right: f64,
    pub handle: String,
}

/// An opening as decoded from `TDbOpening`.
#[derive(Clone, Debug)]
pub struct Opening {
    pub center: (f64, f64),
    pub width: f64,
    pub rotation: f64,
    pub handle: String,
    /// 0 = door, 1 = window (from `TDbOpening`).
    pub kind: i64,
}

#[derive(Clone, Debug)]
pub struct Room {
    /// Closed polygon, counter-clockwise.
    pub polygon: Vec<(f64, f64)>,
    pub area_m2: f64,
    pub perimeter_mm: f64,
    /// Human label from a patch (untrusted text, display only).
    pub name: Option<String>,
    /// Boundary confirmed by a human patch.
    pub confirmed: bool,
    /// Overlaps an exclusion zone; kept for evidence, not for planning.
    pub excluded: bool,
}

impl Room {
    pub fn bbox(&self) -> (f64, f64, f64, f64) {
        polygon_bbox(&self.polygon)
    }
}

/// A door matched to its host wall and the rooms on either side of it.
#[derive(Clone, Debug)]
pub struct DoorLink {
    pub handle: String,
    pub center: (f64, f64),
    pub width: f64,
    /// 0 = door, 1 = window.
    pub kind: i64,
    /// Host wall handle, when the opening lies on a wall.
    pub wall: Option<String>,
    /// Distance from the host wall's start along its axis.
    pub offset_mm: Option<f64>,
    /// True when the host came from a patch rather than distance matching.
    pub host_assigned: bool,
    /// Rooms on the host wall's left / right side at the door.
    pub rooms: (Option<usize>, Option<usize>),
}

#[derive(Clone, Debug)]
pub struct Issue {
    pub code: &'static str,
    pub detail: String,
    /// Handles or synthetic ids this issue is about.
    pub refs: Vec<String>,
    /// Where to look: x0, y0, x1, y1 (mm).
    pub bbox: Option<(f64, f64, f64, f64)>,
}

#[derive(Clone, Debug, Default)]
pub struct Reconstruction {
    pub rooms: Vec<Room>,
    pub walls: usize,
    pub openings: usize,
    /// Wires that do not close a room (dangling face ends, open boundaries).
    pub open_ends: usize,
    /// Manually added faces applied from the patch.
    pub manual_faces: usize,
    /// Every opening, matched or not.
    pub doors: Vec<DoorLink>,
    /// Room indices grouped by door connectivity ("门直通" groups).
    pub components: Vec<Vec<usize>>,
    /// Rooms with a door whose other side is outside.
    pub rooms_open_to_outside: Vec<usize>,
    /// Declared entrance and the rooms its door group reaches.
    pub entry: Option<Entry>,
    pub issues: Vec<Issue>,
}

const MM2_PER_M2: f64 = 1_000_000.0;

/// The two face segments of a wall, offset from the axis.
pub fn faces(wall: &Wall) -> [((f64, f64), (f64, f64)); 2] {
    let (dx, dy) = (wall.b.0 - wall.a.0, wall.b.1 - wall.a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 {
        let p = wall.a;
        return [(p, p), (p, p)];
    }
    let n = (-dy / len, dx / len);
    let off = |p: (f64, f64), k: f64| (p.0 + n.0 * k, p.1 + n.1 * k);
    [
        (off(wall.a, wall.left), off(wall.b, wall.left)),
        (off(wall.a, -wall.right), off(wall.b, -wall.right)),
    ]
}

/// Where a face segment came from, so an open end can name its object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Wall(usize),
    Manual(usize),
}

/// A segment plus its source.
#[derive(Clone, Copy)]
struct Seg {
    a: (f64, f64),
    b: (f64, f64),
    source: Source,
}

pub fn reconstruct(walls: &[Wall], openings: &[Opening], tol: f64) -> Reconstruction {
    reconstruct_with(walls, openings, &SpacePatch::default(), tol)
}

/// Rebuild with validated corrections (PRD F2). Manual faces join the same
/// planar subdivision as wall faces; host overrides replace distance matching.
pub fn reconstruct_with(
    walls: &[Wall],
    openings: &[Opening],
    patch: &SpacePatch,
    tol: f64,
) -> Reconstruction {
    let tol = tol.max(0.5);
    let mut segments: Vec<Seg> = Vec::new();
    for (i, wall) in walls.iter().enumerate() {
        for (a, b) in faces(wall) {
            if dist(a, b) > tol {
                segments.push(Seg {
                    a,
                    b,
                    source: Source::Wall(i),
                });
            }
        }
    }
    for (i, face) in patch.manual_faces.iter().enumerate() {
        if dist(face.a, face.b) > tol {
            segments.push(Seg {
                a: face.a,
                b: face.b,
                source: Source::Manual(i),
            });
        }
    }

    // Tianzheng trims a wall's axis where it meets another wall, so the faces
    // we synthesise stop short of the joint. Close those corners by running
    // each dangling end forward until it meets another face — a mitre, not a
    // bigger snap tolerance (which merges distinct corners instead).
    extend_ends(&mut segments, walls, tol);

    let segments = split_all(&segments, tol);
    let (nodes, edges, node_sources) = build_graph(&segments, tol);
    let cycles = faces_of(&nodes, &edges, tol);

    let mut rooms: Vec<Room> = Vec::new();
    for cycle in cycles {
        let signed = signed_area(&cycle);
        if signed <= 0.0 {
            // Outer boundary (or a hole traversed the other way).
            continue;
        }
        let area = signed.abs();
        if area / MM2_PER_M2 < 0.5 {
            continue; // slivers from near-duplicate faces
        }
        rooms.push(Room {
            area_m2: area / MM2_PER_M2,
            perimeter_mm: perimeter(&cycle),
            polygon: cycle,
            name: None,
            confirmed: false,
            excluded: false,
        });
    }
    rooms.sort_by(|a, b| b.area_m2.partial_cmp(&a.area_m2).unwrap_or(std::cmp::Ordering::Equal));

    // Corrections that attach to rooms: exclusions, names, confirmations.
    // An exclusion marks a room, it never clips the polygon.
    let mut correction_issues: Vec<Issue> = Vec::new();
    for zone in &patch.exclude_zones {
        let mut hit = false;
        for (i, room) in rooms.iter_mut().enumerate() {
            if rect_intersects_polygon(zone, &room.polygon) {
                room.excluded = true;
                hit = true;
                correction_issues.push(Issue {
                    code: "ROOM_EXCLUDED",
                    detail: format!(
                        "房间 #{:<2} {:.2} m² 与禁区 {} 重叠，已标记禁排（轮廓保留）",
                        i + 1,
                        room.area_m2,
                        zone.id
                    ),
                    refs: vec![zone.id.clone(), format!("room#{}", i + 1)],
                    bbox: Some(room.bbox()),
                });
            }
        }
        if !hit {
            correction_issues.push(Issue {
                code: "ZONE_NO_ROOM",
                detail: format!("禁区 {} 未与任何房间重叠", zone.id),
                refs: vec![zone.id.clone()],
                bbox: Some((zone.x0, zone.y0, zone.x1, zone.y1)),
            });
        }
    }
    for named in &patch.names {
        match room_at(&rooms, named.at) {
            Some(i) => rooms[i].name = Some(named.name.clone()),
            None => correction_issues.push(Issue {
                code: "ROOM_NOT_FOUND",
                detail: format!(
                    "重命名目标 ({:.0}, {:.0}) 不在任何房间内",
                    named.at.0, named.at.1
                ),
                refs: Vec::new(),
                bbox: Some((
                    named.at.0 - 50.0,
                    named.at.1 - 50.0,
                    named.at.0 + 50.0,
                    named.at.1 + 50.0,
                )),
            }),
        }
    }
    for confirm in &patch.confirms {
        match room_at(&rooms, confirm.at) {
            Some(i) => {
                rooms[i].confirmed = true;
                if let Some(name) = &confirm.name {
                    rooms[i].name = Some(name.clone());
                }
            }
            None => correction_issues.push(Issue {
                code: "ROOM_NOT_FOUND",
                detail: format!(
                    "确认边界目标 ({:.0}, {:.0}) 不在任何房间内",
                    confirm.at.0, confirm.at.1
                ),
                refs: Vec::new(),
                bbox: Some((
                    confirm.at.0 - 50.0,
                    confirm.at.1 - 50.0,
                    confirm.at.0 + 50.0,
                    confirm.at.1 + 50.0,
                )),
            }),
        }
    }

    // Structural issues: dangling face ends, each with the walls it belongs to.
    let mut structural = Vec::new();
    let mut open = 0usize;
    for (i, neighbours) in edges.iter().enumerate() {
        if neighbours.len() != 1 {
            continue;
        }
        open += 1;
        let p = nodes[i];
        structural.push(Issue {
            code: "OPEN_END",
            detail: format!(
                "墙面端点 ({:.0}, {:.0}) 悬空，未与其他墙面相接",
                p.0, p.1
            ),
            refs: node_sources[i]
                .iter()
                .map(|source| match source {
                    Source::Wall(w) => walls[*w].handle.clone(),
                    Source::Manual(m) => patch.manual_faces[*m].id.clone(),
                })
                .collect(),
            bbox: Some((p.0 - 50.0, p.1 - 50.0, p.0 + 50.0, p.1 + 50.0)),
        });
    }
    if rooms.is_empty() && !segments.is_empty() {
        structural.push(Issue {
            code: "NO_ROOM",
            detail: "墙面没有围合出任何闭合区域".into(),
            refs: Vec::new(),
            bbox: None,
        });
    }

    // Doors: host wall, then the rooms on either side of that wall.
    let mut doors: Vec<DoorLink> = Vec::new();
    let mut opening_issues: Vec<Issue> = Vec::new();
    for opening in openings {
        let host = match_host(opening, walls, patch, tol);
        let (wall_ref, offset, assigned, rooms_pair) = match host {
            HostMatch::Matched {
                wall: index,
                offset,
                assigned,
            } => {
                let wall = &walls[index];
                let (dx, dy) = (wall.b.0 - wall.a.0, wall.b.1 - wall.a.1);
                let len = (dx * dx + dy * dy).sqrt();
                let n = (-dy / len, dx / len);
                let beyond_left = wall.left.abs() + 50.0;
                let beyond_right = wall.right.abs() + 50.0;
                let left = room_at(
                    &rooms,
                    (
                        opening.center.0 + n.0 * beyond_left,
                        opening.center.1 + n.1 * beyond_left,
                    ),
                );
                let right = room_at(
                    &rooms,
                    (
                        opening.center.0 - n.0 * beyond_right,
                        opening.center.1 - n.1 * beyond_right,
                    ),
                );
                (
                    Some(wall.handle.clone()),
                    Some(offset),
                    assigned,
                    (left, right),
                )
            }
            HostMatch::NoHost => {
                let half = opening.width / 2.0;
                opening_issues.push(Issue {
                    code: "DOOR_NO_HOST",
                    detail: format!(
                        "洞口 ({:.0}, {:.0}) 未落在任何墙的厚度范围内",
                        opening.center.0, opening.center.1
                    ),
                    refs: vec![opening.handle.clone()],
                    bbox: Some((
                        opening.center.0 - half,
                        opening.center.1 - half,
                        opening.center.0 + half,
                        opening.center.1 + half,
                    )),
                });
                (None, None, false, (None, None))
            }
            HostMatch::Invalid { wall, reason } => {
                let half = opening.width / 2.0;
                opening_issues.push(Issue {
                    code: "HOST_INVALID",
                    detail: format!("指定宿主 {} 无效：{}", wall, reason),
                    refs: vec![opening.handle.clone(), wall],
                    bbox: Some((
                        opening.center.0 - half,
                        opening.center.1 - half,
                        opening.center.0 + half,
                        opening.center.1 + half,
                    )),
                });
                (None, None, false, (None, None))
            }
        };
        doors.push(DoorLink {
            handle: opening.handle.clone(),
            center: opening.center,
            width: opening.width,
            kind: opening.kind,
            wall: wall_ref,
            offset_mm: offset,
            host_assigned: assigned,
            rooms: rooms_pair,
        });
    }

    // Connectivity: only doors (kind 0) join spaces; windows do not.
    let mut parent: Vec<usize> = (0..rooms.len()).collect();
    for door in &doors {
        if door.kind != 0 {
            continue;
        }
        if let (Some(a), Some(b)) = door.rooms {
            if a != b {
                union(&mut parent, a, b);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..rooms.len() {
        let root = find(&mut parent, i);
        groups.entry(root).or_default().push(i);
    }
    let mut components: Vec<Vec<usize>> = groups.into_values().collect();
    components.sort_by(|a, b| {
        b.len()
            .cmp(&a.len())
            .then_with(|| a.first().cmp(&b.first()))
    });

    let mut rooms_open_to_outside: Vec<usize> = Vec::new();
    let mut has_door = vec![false; rooms.len()];
    for door in &doors {
        if door.kind != 0 {
            continue;
        }
        match door.rooms {
            (Some(a), Some(b)) => {
                has_door[a] = true;
                has_door[b] = true;
            }
            (Some(a), None) | (None, Some(a)) => {
                has_door[a] = true;
                if !rooms_open_to_outside.contains(&a) {
                    rooms_open_to_outside.push(a);
                }
            }
            (None, None) => {}
        }
    }
    rooms_open_to_outside.sort_unstable();

    // Entrance reference: reachability is the door group of the entry room.
    let mut entry = None;
    let mut entry_issue = None;
    if let Some(at) = patch.entry {
        match room_at(&rooms, at) {
            Some(i) => {
                let reachable: Vec<usize> = components
                    .iter()
                    .find(|group| group.contains(&i))
                    .cloned()
                    .unwrap_or_else(|| vec![i]);
                let unreachable: Vec<usize> = (0..rooms.len())
                    .filter(|room| !reachable.contains(room))
                    .collect();
                entry = Some(Entry {
                    at,
                    room: Some(i),
                    reachable_rooms: reachable,
                    unreachable_rooms: unreachable,
                });
            }
            None => {
                entry = Some(Entry {
                    at,
                    room: None,
                    reachable_rooms: Vec::new(),
                    unreachable_rooms: (0..rooms.len()).collect(),
                });
                entry_issue = Some(Issue {
                    code: "ENTRY_NOT_IN_ROOM",
                    detail: format!("入口基准点 ({:.0}, {:.0}) 不在任何房间内", at.0, at.1),
                    refs: Vec::new(),
                    bbox: Some((at.0 - 50.0, at.1 - 50.0, at.0 + 50.0, at.1 + 50.0)),
                });
            }
        }
    }

    let mut room_issues: Vec<Issue> = Vec::new();
    for (i, room) in rooms.iter().enumerate() {
        if !has_door[i] {
            room_issues.push(Issue {
                code: "ROOM_NO_DOOR",
                detail: format!("房间 #{:<2} {:.2} m² 没有通向其他空间的门", i + 1, room.area_m2),
                refs: vec![format!("room#{}", i + 1)],
                bbox: Some(room.bbox()),
            });
        }
    }

    let mut issues = structural;
    issues.extend(opening_issues);
    issues.extend(room_issues);
    issues.extend(correction_issues);
    match entry_issue {
        Some(issue) => issues.push(issue),
        None if entry.is_none() => issues.push(Issue {
            code: "ENTRY_UNKNOWN",
            detail: "图中没有入口基准点：入口可达性未评估（需人工指定）".into(),
            refs: Vec::new(),
            bbox: None,
        }),
        None => {}
    }

    Reconstruction {
        rooms,
        walls: walls.len(),
        openings: openings.len(),
        open_ends: open,
        manual_faces: patch.manual_faces.len(),
        doors,
        components,
        rooms_open_to_outside,
        entry,
        issues,
    }
}

/// One object the space reconstruction refused (unverified wall/opening,
/// missing geometry, unknown kind). `draft_site_with_refusals` uses `at` to
/// tell whether it can affect the selected room.
#[derive(Clone, Debug)]
pub struct RefusedObject {
    pub handle: String,
    pub class: String,
    pub reason: String,
    pub detail: String,
    pub impact: String,
    /// Known model-space location (opening insertion point, wall midpoint), if
    /// the object could be placed at all. `None` = cannot rule it out.
    pub at: Option<(f64, f64)>,
}

fn push_missing(
    missing: &mut Vec<serde_json::Value>,
    field: &str,
    required: bool,
    reason: String,
) {
    missing.push(serde_json::json!({
        "field": field,
        "required": required,
        "reason": reason,
    }));
}

/// Draft a Site JSON from one reconstructed room.
///
/// The band comes from the room's actual polygon only when that polygon is a
/// true axis-aligned rectangle; otherwise the bbox is explicitly refused and
/// `band` stays `null`. Corridor, entry, program and partition rules are never
/// inferred — they are listed in `missing` with the reason.
pub fn draft_site(
    rec: &Reconstruction,
    patch: &SpacePatch,
    space_path: &str,
    revision: &str,
    room_id: &str,
    expected_revision: Option<&str>,
) -> Result<serde_json::Value, String> {
    draft_site_with_refusals(
        rec,
        patch,
        space_path,
        revision,
        room_id,
        expected_revision,
        &[],
    )
}

/// How far around the selected room's bounding box a refused object is still
/// considered next to / inside the selection (mm). Half a typical wall plus a
/// margin; unrelated objects far away are reported but do not block.
pub const SELECTION_MARGIN_MM: f64 = 600.0;

/// Same as [`draft_site`], plus the objects the space reconstruction refused.
/// Objects that can affect the selected region (located inside the expanded
/// room box) or that cannot be located at all are linked into `missing` as
/// blocking entries and set `status: "blocked"`; unrelated ones are listed in
/// `skipped_ignored` for transparency only.
pub fn draft_site_with_refusals(
    rec: &Reconstruction,
    patch: &SpacePatch,
    space_path: &str,
    revision: &str,
    room_id: &str,
    expected_revision: Option<&str>,
    refused: &[RefusedObject],
) -> Result<serde_json::Value, String> {
    if let Some(expected) = expected_revision {
        if !expected.eq_ignore_ascii_case(revision) {
            return Err(format!(
                "REVISION_CONFLICT: 草案要求 revision {expected}，当前为 {revision}"
            ));
        }
    }
    let index = room_id
        .strip_prefix("room#")
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| n.checked_sub(1))
        .filter(|i| *i < rec.rooms.len())
        .ok_or_else(|| {
            format!(
                "ROOM_NOT_FOUND: {room_id} 不在当前重建的 {} 个房间中",
                rec.rooms.len()
            )
        })?;
    let room = &rec.rooms[index];
    let (x0, y0, x1, y1) = room.bbox();
    let width = x1 - x0;
    let depth = y1 - y0;
    let bbox_area_mm2 = width * depth;
    let polygon_area_mm2 = normalized_area_mm2(&room.polygon, x0, y0);
    let on_edge = |p: (f64, f64)| {
        (p.0 - x0).abs() <= 1e-6
            || (p.0 - x1).abs() <= 1e-6
            || (p.1 - y0).abs() <= 1e-6
            || (p.1 - y1).abs() <= 1e-6
    };
    let rectangular = room.polygon.len() >= 4
        && width > 0.0
        && depth > 0.0
        && (polygon_area_mm2 - bbox_area_mm2).abs() <= (bbox_area_mm2 * 1e-9).max(10.0)
        && room.polygon.iter().all(|p| on_edge(*p));

    let mut missing: Vec<serde_json::Value> = Vec::new();

    let mut notes: Vec<String> = vec![
        "坐标与图纸一致（identity，单位 mm）".into(),
        "search.max_layouts 为默认预算 10000，不是从图纸推断的值".into(),
    ];

    // Classify refused objects against the selection box (expanded by
    // SELECTION_MARGIN_MM). Unlocatable objects always block: we cannot rule
    // out that they touch the selection.
    let selection = (
        x0 - SELECTION_MARGIN_MM,
        y0 - SELECTION_MARGIN_MM,
        x1 + SELECTION_MARGIN_MM,
        y1 + SELECTION_MARGIN_MM,
    );
    let mut linked: Vec<&RefusedObject> = Vec::new();
    let mut unlocatable: Vec<&RefusedObject> = Vec::new();
    let mut ignored: Vec<&RefusedObject> = Vec::new();
    for item in refused {
        match item.at {
            Some((x, y)) => {
                if x >= selection.0 && x <= selection.2 && y >= selection.1 && y <= selection.3 {
                    linked.push(item);
                } else {
                    ignored.push(item);
                }
            }
            None => unlocatable.push(item),
        }
    }
    let handles = |list: &[&RefusedObject]| -> Vec<String> {
        list.iter().map(|o| o.handle.clone()).collect()
    };
    if !linked.is_empty() {
        missing.push(serde_json::json!({
            "field": "band",
            "required": true,
            "blocking": true,
            "kind": "skipped_region",
            "refs": handles(&linked),
            "reason": format!(
                "选区内存在 {} 个未进入重建的对象（{}）；边界、面积与门关系不可信，需先用 patch 修正或确认后再正式求解",
                linked.len(),
                linked
                    .iter()
                    .map(|o| format!("{} {} @({:.0},{:.0}) {}", o.handle, o.class, o.at.unwrap().0, o.at.unwrap().1, o.reason))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }));
    }
    if !unlocatable.is_empty() {
        missing.push(serde_json::json!({
            "field": "band",
            "required": true,
            "blocking": true,
            "kind": "skipped_unlocatable",
            "refs": handles(&unlocatable),
            "reason": format!(
                "存在 {} 个无法定位的未验证对象（{}）；无法判断它们是否落在选区内，阻断正式求解",
                unlocatable.len(),
                unlocatable
                    .iter()
                    .map(|o| format!("{} {} ({})", o.handle, o.class, o.detail))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }));
    }
    if !ignored.is_empty() {
        notes.push(format!(
            "选区外 {} 个未验证对象不影响本房间：{}",
            ignored.len(),
            ignored
                .iter()
                .map(|o| format!("{} {} @({:.0},{:.0})", o.handle, o.class, o.at.unwrap().0, o.at.unwrap().1))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let skipped_evidence = serde_json::json!({
        "selection_margin_mm": SELECTION_MARGIN_MM,
        "linked": linked.iter().map(|o| serde_json::json!({
            "handle": o.handle, "class": o.class, "reason": o.reason, "detail": o.detail, "impact": o.impact, "at": o.at.map(|p| [p.0, p.1]),
        })).collect::<Vec<_>>(),
        "unlocatable": unlocatable.iter().map(|o| serde_json::json!({
            "handle": o.handle, "class": o.class, "reason": o.reason, "detail": o.detail, "impact": o.impact,
        })).collect::<Vec<_>>(),
        "ignored": ignored.iter().map(|o| serde_json::json!({
            "handle": o.handle, "class": o.class, "reason": o.reason, "at": o.at.map(|p| [p.0, p.1]),
        })).collect::<Vec<_>>(),
    });
    let skipped_blocked = !linked.is_empty() || !unlocatable.is_empty();

    let mut window_evidence: Option<serde_json::Value> = None;
    let band = if rectangular {
        notes.push(format!(
            "band 来自 room 的实际多边形（{width:.0} × {depth:.0} mm，面积与包围盒一致）"
        ));
        // Every north window is kept as a segment; overlaps are merged so they
        // are counted once, and disjoint segments are kept as a list + evidence
        // instead of being collapsed into one enclosing span.
        let mut segments: Vec<(f64, f64)> = Vec::new();
        let mut north_windows = 0usize;
        let mut off_edge_windows = 0usize;
        for door in rec.doors.iter().filter(|d| d.kind == 1) {
            if door.rooms.0 != Some(index) && door.rooms.1 != Some(index) {
                continue;
            }
            let on_north = (door.center.1 - y1).abs() <= 200.0
                && door.center.0 > x0 + 1.0
                && door.center.0 < x1 - 1.0;
            if !on_north {
                off_edge_windows += 1;
                continue;
            }
            let a = (door.center.0 - door.width / 2.0).max(x0);
            let b = (door.center.0 + door.width / 2.0).min(x1);
            if b > a {
                north_windows += 1;
                segments.push((a, b));
            }
        }
        let merged = crate::normalize_windows(segments.clone());
        let effective_total: f64 = merged.iter().map(|(a, b)| b - a).sum();
        if !merged.is_empty() {
            window_evidence = Some(serde_json::json!({
                "windows": north_windows,
                "segments": merged.iter().map(|(a, b)| serde_json::json!([a, b])).collect::<Vec<_>>(),
                "effective_total_mm": effective_total,
                "note": "有效总长为分段并集长度，重叠只计一次；不是首尾跨度",
            }));
            if merged.len() > 1 {
                notes.push(format!(
                    "band.window 保留 {} 段不连续北窗（并集有效总长 {:.0} mm，非首尾跨度）；单窗格式无法表达，需在补齐时确认",
                    merged.len(),
                    effective_total
                ));
                missing.push(serde_json::json!({
                    "field": "band.window",
                    "required": true,
                    "confirm": true,
                    "reason": format!(
                        "检测到 {} 段不连续北窗，单窗格式无法表达；分段证据已保留在 band.window / window_evidence（有效总长 {:.0} mm），请确认分段",
                        merged.len(),
                        effective_total
                    ),
                }));
            } else {
                notes.push(format!(
                    "band.window = [{:.0}, {:.0}] 从 {} 樘北边窗推导（重叠只计一次，有效总长 {:.0} mm），需人工确认",
                    merged[0].0, merged[0].1, north_windows, effective_total
                ));
            }
        } else if off_edge_windows > 0 {
            push_missing(&mut missing,                 "band.window",
                false,
                format!(
                    "检测到 {off_edge_windows} 樘窗，但不在房间北边；Site 只支持北侧窗段，请人工声明"
                ),
            );
        } else {
            push_missing(&mut missing,                 "band.window",
                false,
                "未检测到北边窗；Site 只支持北侧窗段，如需要请人工声明".into(),
            );
        }

        // Standard field is `band.corridor`; the old drafts used
        // `band.corridor_y` and are converted by `site::convert_legacy_draft`.
        push_missing(&mut missing,             "band.corridor",
            true,
            "走廊在房间多边形之外，无法从房间轮廓推断；请声明南侧走廊的 y 范围（band.corridor）".into(),
        );
        push_missing(&mut missing,             "band.entry_x",
            true,
            match &rec.entry {
                Some(entry) if entry.room == Some(index) => format!(
                    "补丁入口在房间内 ({:.0}, {:.0})，但房间内点不能推出走廊连接点；请显式填写 entry_x",
                    entry.at.0, entry.at.1
                ),
                _ => "未声明入口；请在走廊上指定 entry_x".into(),
            },
        );
        push_missing(&mut missing,             "band.clearance_mm",
            false,
            "可省略并使用默认 800 mm，求解时会显式回报默认值；如需其他净宽请填写".into(),
        );
        push_missing(&mut missing, "program.rooms", true, "房间需求不能从一条房间轮廓推断".into());
        push_missing(&mut missing, "program.partition_mm", true, "隔墙厚需按项目规则声明".into());
        push_missing(&mut missing, "program.door_mm", true, "门宽需按项目规则声明".into());
        push_missing(&mut missing,             "program.door_margin_mm",
            false,
            "可省略并按 0 mm 兼容（door_mm 即有效净开口）；引入门框时声明每侧预留".into(),
        );
        push_missing(&mut missing, "program.step_mm", true, "排布步长需声明".into());

        serde_json::json!({
            "x0": x0,
            "x1": x1,
            "south_y": y0,
            "depth_mm": depth,
            "clearance_mm": null,
            "window": if merged.is_empty() {
                serde_json::Value::Null
            } else if merged.len() == 1 {
                serde_json::json!([merged[0].0, merged[0].1])
            } else {
                serde_json::json!(merged.iter().map(|(a, b)| serde_json::json!([a, b])).collect::<Vec<_>>())
            },
            "corridor": null,
            "entry_x": null,
            "obstacles": [],
        })
    } else {
        push_missing(&mut missing,             "band",
            true,
            format!(
                "room 不是轴对齐矩形：{} 个顶点，多边形 {:.2} m²，包围盒 {:.2} m²；不以外包矩形代替真实可排区域",
                room.polygon.len(),
                polygon_area_mm2 / MM2_PER_M2,
                bbox_area_mm2 / MM2_PER_M2
            ),
        );
        notes.push("band 保持 null；请人工绘制可排带或修正房间边界后重新生成".into());
        serde_json::Value::Null
    };

    if room.excluded {
        push_missing(&mut missing,             "room.excluded",
            true,
            "该房间与禁区相交；请换一个房间或调整 patch 的 exclude 操作".into(),
        );
    }

    let exclusion_zones: Vec<serde_json::Value> = patch
        .exclude_zones
        .iter()
        .map(|zone| {
            serde_json::json!({
                "id": zone.id,
                "rect": [zone.x0, zone.y0, zone.x1, zone.y1],
            })
        })
        .collect();

    let mut draft = serde_json::json!({
        "schema_version": "1.0",
        "kind": "palpa-site-draft",
        "status": if room.excluded || skipped_blocked {
            "blocked"
        } else {
            "incomplete"
        },
        "title": format!("Site draft · {room_id}"),
        "source": {
            "space": space_path,
            "revision": revision,
            "room": room_id,
            "room_area_m2": round_to(room.area_m2, 100.0),
            "room_perimeter_mm": round_to(room.perimeter_mm, 10.0),
            "room_name": room.name,
            "room_confirmed": room.confirmed,
            "room_excluded": room.excluded,
            "transform": "identity",
            "units": "mm",
        },
        "band": band,
        "program": null,
        "locks": [],
        "search": { "max_layouts": 10_000 },
        "exclusion_zones": exclusion_zones,
        "missing": missing,
        "notes": notes,
        "skipped": skipped_evidence,
    });
    if let Some(evidence) = window_evidence {
        draft["window_evidence"] = evidence;
    }
    Ok(draft)
}

fn normalized_area_mm2(poly: &[(f64, f64)], ox: f64, oy: f64) -> f64 {
    let mut sum = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        sum += (a.0 - ox) * (b.1 - oy) - (b.0 - ox) * (a.1 - oy);
    }
    (sum / 2.0).abs()
}

fn round_to(value: f64, scale: f64) -> f64 {
    (value * scale).round() / scale
}

enum HostMatch {
    Matched {
        wall: usize,
        offset: f64,
        assigned: bool,
    },
    NoHost,
    Invalid {
        wall: String,
        reason: String,
    },
}

/// The wall whose thickened footprint contains the opening's insertion point,
/// unless a patch assigns one. `offset` is measured from `wall.a` along the
/// axis; a manual assignment is validated before it is honoured.
fn match_host(opening: &Opening, walls: &[Wall], patch: &SpacePatch, tol: f64) -> HostMatch {
    if let Some(over) = patch
        .host_overrides
        .iter()
        .find(|over| over.opening.eq_ignore_ascii_case(&opening.handle))
    {
        let Some(index) = walls
            .iter()
            .position(|wall| wall.handle.eq_ignore_ascii_case(&over.wall))
        else {
            return HostMatch::Invalid {
                wall: over.wall.clone(),
                reason: "该墙不在已解码的墙体中".into(),
            };
        };
        let wall = &walls[index];
        let (dx, dy) = (wall.b.0 - wall.a.0, wall.b.1 - wall.a.1);
        let len2 = dx * dx + dy * dy;
        if len2 < 1e-9 {
            return HostMatch::Invalid {
                wall: over.wall.clone(),
                reason: "墙轴长度为 0".into(),
            };
        }
        let len = len2.sqrt();
        let along = ((opening.center.0 - wall.a.0) * dx + (opening.center.1 - wall.a.1) * dy) / len;
        let across = (-dy * (opening.center.0 - wall.a.0) + dx * (opening.center.1 - wall.a.1)) / len;
        let limit = wall.left.abs().max(wall.right.abs()) + HOST_OVERRIDE_TOL_MM;
        if along < -HOST_OVERRIDE_TOL_MM
            || along > len + HOST_OVERRIDE_TOL_MM
            || across.abs() > limit
        {
            return HostMatch::Invalid {
                wall: over.wall.clone(),
                reason: format!(
                    "洞口距墙轴 {:.0} mm，沿轴投影 {:.0} mm（墙长 {:.0} mm），超出容差 {:.0} mm",
                    across.abs(), along, len, HOST_OVERRIDE_TOL_MM
                ),
            };
        }
        return HostMatch::Matched {
            wall: index,
            offset: along,
            assigned: true,
        };
    }

    let mut best: Option<(usize, f64, f64)> = None; // (wall, offset, |distance|)
    for (i, wall) in walls.iter().enumerate() {
        let (ax, ay) = wall.a;
        let (dx, dy) = (wall.b.0 - ax, wall.b.1 - ay);
        let len2 = dx * dx + dy * dy;
        if len2 < 1e-9 {
            continue;
        }
        let len = len2.sqrt();
        let along = ((opening.center.0 - ax) * dx + (opening.center.1 - ay) * dy) / len;
        if along < -tol || along > len + tol {
            continue;
        }
        let across = (-dy * (opening.center.0 - ax) + dx * (opening.center.1 - ay)) / len;
        let limit = wall.left.abs().max(wall.right.abs()) + tol;
        if across.abs() > limit {
            continue;
        }
        if best.is_none_or(|(_, _, d)| across.abs() < d - 1e-9) {
            best = Some((i, along, across.abs()));
        }
    }
    match best {
        Some((wall, offset, _)) => HostMatch::Matched {
            wall,
            offset,
            assigned: false,
        },
        None => HostMatch::NoHost,
    }
}

fn room_at(rooms: &[Room], p: (f64, f64)) -> Option<usize> {
    rooms.iter().position(|r| point_in_polygon(p, &r.polygon))
}

fn point_in_polygon(p: (f64, f64), poly: &[(f64, f64)]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > p.1) != (yj > p.1) {
            let x = xi + (p.1 - yi) * (xj - xi) / (yj - yi);
            if p.0 < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Whether any part of a room lies inside the zone (vertex in zone, zone
/// corner in room, or an edge crossing).
fn rect_intersects_polygon(zone: &ExcludeZone, poly: &[(f64, f64)]) -> bool {
    let (x0, y0, x1, y1) = (zone.x0, zone.y0, zone.x1, zone.y1);
    if poly
        .iter()
        .any(|p| p.0 >= x0 && p.0 <= x1 && p.1 >= y0 && p.1 <= y1)
    {
        return true;
    }
    for corner in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
        if point_in_polygon(corner, poly) {
            return true;
        }
    }
    let edges = [
        ((x0, y0), (x1, y0)),
        ((x1, y0), (x1, y1)),
        ((x1, y1), (x0, y1)),
        ((x0, y1), (x0, y0)),
    ];
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        for (c, d) in edges {
            if segments_cross(a, b, c, d) {
                return true;
            }
        }
    }
    false
}

fn segments_cross(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let orient = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        cross((q.0 - p.0, q.1 - p.1), (r.0 - p.0, r.1 - p.1))
    };
    let (d1, d2) = (orient(a, b, c), orient(a, b, d));
    let (d3, d4) = (orient(c, d, a), orient(c, d, b));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (find(parent, a), find(parent, b));
    if ra != rb {
        parent[ra] = rb;
    }
}

pub fn polygon_bbox(poly: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for &(x, y) in poly {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    (x0, y0, x1, y1)
}

type Node = (i64, i64);

/// Snap a point onto the tolerance grid.
fn node_key(p: (f64, f64), tol: f64) -> Node {
    ((p.0 / tol).round() as i64, (p.1 / tol).round() as i64)
}

fn node_point(n: Node, tol: f64) -> (f64, f64) {
    (n.0 as f64 * tol, n.1 as f64 * tol)
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Split every segment at its intersections with the others (proper crossings
/// and T-junctions alike).
fn split_all(segments: &[Seg], tol: f64) -> Vec<Seg> {
    let mut out = Vec::new();
    for (i, seg) in segments.iter().enumerate() {
        let mut splits: Vec<f64> = vec![0.0, 1.0];
        for (j, other) in segments.iter().enumerate() {
            if i == j {
                continue;
            }
            for t in intersections((seg.a, seg.b), (other.a, other.b), tol) {
                splits.push(t);
            }
        }
        splits.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        splits.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        for pair in splits.windows(2) {
            let (t0, t1) = (pair[0], pair[1]);
            if t1 - t0 < 1e-9 {
                continue;
            }
            let p0 = lerp((seg.a, seg.b), t0);
            let p1 = lerp((seg.a, seg.b), t1);
            if dist(p0, p1) > tol {
                out.push(Seg {
                    a: p0,
                    b: p1,
                    source: seg.source,
                });
            }
        }
    }
    out
}

/// Run each dangling face end forward along its own direction until it meets
/// another face — the mitre Tianzheng already applied when it drew the lines.
/// Every target comes from the original set, so extensions do not cascade.
fn extend_ends(faces: &mut [Seg], walls: &[Wall], tol: f64) {
    // A thick wall elsewhere in the drawing must not bridge unrelated gaps.
    let reach = |source| match source {
        Source::Wall(i) => walls[i].left.abs().max(walls[i].right.abs()),
        Source::Manual(_) => 0.0,
    };
    let original = faces.to_vec();
    for (i, face) in original.iter().enumerate() {
        for end in 0..2 {
            let (p, other) = if end == 0 {
                (face.a, face.b)
            } else {
                (face.b, face.a)
            };
            let (mut dx, mut dy) = (p.0 - other.0, p.1 - other.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-9 {
                continue;
            }
            dx /= len;
            dy /= len;
            let mut best: Option<f64> = None;
            for (j, seg) in original.iter().enumerate() {
                if i == j {
                    continue;
                }
                if let Some(t) = ray_segment(p, (dx, dy), (seg.a, seg.b)) {
                    let max_extend = (2.0 * reach(face.source).max(reach(seg.source)) + tol).max(100.0);
                    if t > 1e-6 && t <= max_extend && best.is_none_or(|b| t < b) {
                        best = Some(t);
                    }
                }
            }
            if let Some(t) = best {
                let np = (p.0 + dx * t, p.1 + dy * t);
                if end == 0 {
                    faces[i].a = np;
                } else {
                    faces[i].b = np;
                }
            }
        }
    }
}

/// Distance along a ray to a segment crossing, if any.
fn ray_segment(origin: (f64, f64), dir: (f64, f64), seg: ((f64, f64), (f64, f64))) -> Option<f64> {
    let s = (seg.1 .0 - seg.0 .0, seg.1 .1 - seg.0 .1);
    let denom = cross(dir, s);
    if denom.abs() < 1e-12 {
        return None;
    }
    let qp = (seg.0 .0 - origin.0, seg.0 .1 - origin.1);
    let t = cross(qp, s) / denom;
    let u = cross(qp, dir) / denom;
    if t >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&u) {
        Some(t)
    } else {
        None
    }
}

fn lerp(seg: ((f64, f64), (f64, f64)), t: f64) -> (f64, f64) {
    (
        seg.0 .0 + (seg.1 .0 - seg.0 .0) * t,
        seg.0 .1 + (seg.1 .1 - seg.0 .1) * t,
    )
}

/// Parameters on `a` where it meets `b`.
fn intersections(
    a: ((f64, f64), (f64, f64)),
    b: ((f64, f64), (f64, f64)),
    tol: f64,
) -> Vec<f64> {
    let mut out = Vec::new();
    // Endpoint of b lying on a.
    for p in [b.0, b.1] {
        if let Some(t) = project(a, p) {
            if t > 1e-9 && t < 1.0 - 1e-9 && dist(lerp(a, t), p) <= tol {
                out.push(t);
            }
        }
    }
    for p in [a.0, a.1] {
        if let Some(t) = project(b, p) {
            if t > 1e-9 && t < 1.0 - 1e-9 && dist(lerp(b, t), p) <= tol {
                // Endpoint of a on b: parameter on a is 0 or 1, already there.
            }
        }
    }
    // Proper crossing.
    let (p, r) = (a.0, (a.1 .0 - a.0 .0, a.1 .1 - a.0 .1));
    let (q, s) = (b.0, (b.1 .0 - b.0 .0, b.1 .1 - b.0 .1));
    let denom = cross(r, s);
    if denom.abs() > 1e-12 {
        let qp = (q.0 - p.0, q.1 - p.1);
        let t = cross(qp, s) / denom;
        let u = cross(qp, r) / denom;
        if t > 1e-9 && t < 1.0 - 1e-9 && u > 1e-9 && u < 1.0 - 1e-9 {
            out.push(t);
        }
    }
    out
}

fn project(seg: ((f64, f64), (f64, f64)), p: (f64, f64)) -> Option<f64> {
    let d = (seg.1 .0 - seg.0 .0, seg.1 .1 - seg.0 .1);
    let len2 = d.0 * d.0 + d.1 * d.1;
    if len2 < 1e-12 {
        return None;
    }
    Some(((p.0 - seg.0 .0) * d.0 + (p.1 - seg.0 .1) * d.1) / len2)
}

fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

/// Node coordinates plus, per node, its neighbours and the sources that meet it.
#[allow(clippy::type_complexity)]
fn build_graph(
    segments: &[Seg],
    tol: f64,
) -> (Vec<(f64, f64)>, Vec<Vec<usize>>, Vec<Vec<Source>>) {
    let mut index: BTreeMap<Node, usize> = BTreeMap::new();
    let mut points: Vec<(f64, f64)> = Vec::new();
    let mut key_of = |p: (f64, f64), points: &mut Vec<(f64, f64)>| {
        let k = node_key(p, tol);
        *index.entry(k).or_insert_with(|| {
            points.push(node_point(k, tol));
            points.len() - 1
        })
    };

    // Keep only segments whose endpoints snap onto distinct nodes.
    let mut kept: Vec<(usize, usize, Source)> = Vec::new();
    for seg in segments {
        let u = key_of(seg.a, &mut points);
        let v = key_of(seg.b, &mut points);
        if u != v {
            kept.push((u, v, seg.source));
        }
    }
    let mut adjacency = vec![Vec::new(); points.len()];
    let mut node_sources: Vec<Vec<Source>> = vec![Vec::new(); points.len()];
    for (u, v, source) in kept {
        adjacency[u].push(v);
        adjacency[v].push(u);
        node_sources[u].push(source);
        node_sources[v].push(source);
    }
    for list in &mut adjacency {
        list.sort_unstable();
        list.dedup();
    }
    for list in &mut node_sources {
        list.sort_unstable();
        list.dedup();
    }
    (points, adjacency, node_sources)
}

fn angle(from: (f64, f64), to: (f64, f64)) -> f64 {
    (to.1 - from.1).atan2(to.0 - from.0)
}

/// Minimal cycles of the planar subdivision, as coordinate rings.
fn faces_of(nodes: &[(f64, f64)], adjacency: &[Vec<usize>], _tol: f64) -> Vec<Vec<(f64, f64)>> {
    // Directed edges, with the neighbour list sorted by angle at each node.
    let mut sorted: Vec<Vec<usize>> = Vec::with_capacity(adjacency.len());
    for (i, list) in adjacency.iter().enumerate() {
        let mut l = list.clone();
        l.sort_by(|a, b| {
            angle(nodes[i], nodes[*a])
                .partial_cmp(&angle(nodes[i], nodes[*b]))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        sorted.push(l);
    }

    let mut visited: HashMap<(usize, usize), bool> = HashMap::new();
    let mut cycles = Vec::new();

    for u in 0..adjacency.len() {
        for &v in &adjacency[u] {
            if visited.get(&(u, v)).copied().unwrap_or(false) {
                continue;
            }
            let mut ring: Vec<usize> = Vec::new();
            let (mut a, mut b) = (u, v);
            // Guard against pathological graphs.
            for _ in 0..10_000 {
                visited.insert((a, b), true);
                ring.push(a);
                let next = next_edge(nodes, &sorted, b, a);
                let Some(next) = next else { break };
                a = b;
                b = next;
                if (a, b) == (u, v) {
                    break;
                }
            }
            if ring.len() >= 3 {
                cycles.push(ring.iter().map(|i| nodes[*i]).collect::<Vec<_>>());
            }
        }
    }
    cycles
}

/// At `v` coming from `u`, take the clockwise-most turn: the neighbour with the
/// largest angle smaller than the reverse direction.
fn next_edge(nodes: &[(f64, f64)], sorted: &[Vec<usize>], v: usize, u: usize) -> Option<usize> {
    let back = angle(nodes[v], nodes[u]);
    let list = &sorted[v];
    if list.is_empty() {
        return None;
    }
    let mut best: Option<usize> = None;
    let mut best_delta = f64::INFINITY;
    for &w in list {
        if w == u && list.len() > 1 {
            continue;
        }
        let a = angle(nodes[v], nodes[w]);
        // Clockwise delta from `back` in (−2π, 0].
        let mut delta = a - back;
        while delta > 1e-12 {
            delta -= std::f64::consts::TAU;
        }
        while delta <= -std::f64::consts::TAU {
            delta += std::f64::consts::TAU;
        }
        let delta = delta.abs();
        if delta < best_delta {
            best_delta = delta;
            best = Some(w);
        }
    }
    best
}

fn signed_area(ring: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        sum += a.0 * b.1 - b.0 * a.1;
    }
    sum / 2.0
}

fn perimeter(ring: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..ring.len() {
        sum += dist(ring[i], ring[(i + 1) % ring.len()]);
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_wall_thickness_does_not_close_local_gap() {
        let mut walls = rect_walls(0., 0., 4000., 3000.);
        walls[0].b.0 -= 250.;
        let baseline = reconstruct(&walls, &[], 2.);
        assert!(baseline.rooms.is_empty());
        walls.push(Wall {
            a: (20000., 0.), b: (21000., 0.), left: 150., right: 150.,
            handle: "remote".into(),
        });
        assert!(reconstruct(&walls, &[], 2.).rooms.is_empty());
    }

    fn thin_rect(x0: f64, y0: f64, x1: f64, y1: f64, t: f64) -> Vec<Wall> {
        let mk = |a, b| Wall { a, b, left: t, right: t, handle: "t".into() };
        vec![
            mk((x0, y0), (x1, y0)),
            mk((x1, y0), (x1, y1)),
            mk((x1, y1), (x0, y1)),
            mk((x0, y1), (x0, y0)),
        ]
    }

    #[test]
    fn thin_walls_close_only_within_their_own_reach() {
        // 100 mm faces → reach 2 * 100 + tol = 202 mm. A 100 mm gap closes
        // (same room count as no gap); a 250 mm gap stays open, and a distant
        // 400 mm wall must not lend its thickness (old global max: 802 mm).
        let gap0 = thin_rect(0., 0., 4000., 3000., 100.);
        let mut gap100 = gap0.clone();
        gap100[0].b.0 -= 100.0;
        let mut gap250 = gap0.clone();
        gap250[0].b.0 -= 250.0;
        let base = reconstruct(&gap0, &[], 2.);
        let closed = reconstruct(&gap100, &[], 2.);
        let open = reconstruct(&gap250, &[], 2.);
        assert_eq!(closed.rooms.len(), base.rooms.len(), "100 mm gap closes");
        assert_ne!(open.rooms.len(), base.rooms.len(), "250 mm gap stays open");
        let mut with_remote = gap250.clone();
        with_remote.push(Wall {
            a: (20000., 0.), b: (21000., 0.), left: 400., right: 400.,
            handle: "remote".into(),
        });
        let far = reconstruct(&with_remote, &[], 2.);
        assert_eq!(far.rooms.len(), open.rooms.len(), "distant thick wall must not close the gap");
    }

    #[test]
    fn manual_face_reach_is_not_borrowed_from_a_distant_thick_wall() {
        let mut walls = rect_walls(0., 0., 4000., 3000.);
        walls.pop(); // west edge missing
        // A manual face 150 mm short of the south wall: its own reach is 0, so
        // only the 100 mm floor applies and the gap stays open.
        let short = SpacePatch {
            manual_faces: vec![ManualFace { id: "m1".into(), a: (0., 3000.), b: (0., 150.) }],
            ..Default::default()
        };
        let local = reconstruct_with(&walls, &[], &short, 2.);
        assert_eq!(local.rooms.len(), 0, "150 mm gap beyond the 100 mm floor");
        walls.push(Wall {
            a: (20000., 0.), b: (21000., 0.), left: 400., right: 400.,
            handle: "remote".into(),
        });
        let far = reconstruct_with(&walls, &[], &short, 2.);
        assert_eq!(far.rooms.len(), 0, "distant thick wall must not extend the manual face");
        let _ = local;
    }

    fn rect_walls(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Wall> {
        let mk = |a, b| Wall {
            a,
            b,
            left: 0.0,
            right: 0.0,
            handle: "0".into(),
        };
        vec![
            mk((x0, y0), (x1, y0)),
            mk((x1, y0), (x1, y1)),
            mk((x1, y1), (x0, y1)),
            mk((x0, y1), (x0, y0)),
        ]
    }

    fn door(center: (f64, f64), width: f64, handle: &str) -> Opening {
        Opening {
            center,
            width,
            rotation: 0.0,
            handle: handle.into(),
            kind: 0,
        }
    }

    #[test]
    fn faces_sit_on_both_sides_of_the_axis() {
        let wall = Wall {
            a: (0.0, 0.0),
            b: (1000.0, 0.0),
            left: 50.0,
            right: 50.0,
            handle: "0x1".into(),
        };
        let [f1, f2] = faces(&wall);
        assert_eq!(f1, ((0.0, 50.0), (1000.0, 50.0)));
        assert_eq!(f2, ((0.0, -50.0), (1000.0, -50.0)));
    }

    #[test]
    fn a_closed_rectangle_is_one_room() {
        let walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        let r = reconstruct(&walls, &[], 2.0);
        assert_eq!(r.rooms.len(), 1, "one room, {:?}", r.issues);
        assert!((r.rooms[0].area_m2 - 12.0).abs() < 1e-6);
        assert!((r.rooms[0].perimeter_mm - 14_000.0).abs() < 1e-6);
    }

    #[test]
    fn a_rectangular_room_drafts_a_site_without_guessing() {
        let r = reconstruct(&rect_walls(0.0, 0.0, 4000.0, 3000.0), &[], 2.0);
        let draft = draft_site(
            &r,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
        )
        .expect("a rectangular room drafts");
        assert_eq!(draft["kind"], "palpa-site-draft");
        assert_eq!(draft["status"], "incomplete");
        assert_eq!(draft["band"]["x0"], 0.0);
        assert_eq!(draft["band"]["x1"], 4000.0);
        assert_eq!(draft["band"]["south_y"], 0.0);
        assert_eq!(draft["band"]["depth_mm"], 3000.0);
        assert_eq!(draft["band"]["corridor"], serde_json::Value::Null);
        assert!(draft["band"].get("corridor_y").is_none(), "standard field is band.corridor");
        assert_eq!(draft["program"], serde_json::Value::Null);
        assert_eq!(draft["source"]["revision"], "rev-1");
        let missing: Vec<&str> = draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["field"].as_str().unwrap())
            .collect();
        assert!(missing.contains(&"band.corridor"));
        assert!(missing.contains(&"band.entry_x"));
        assert!(missing.contains(&"band.window"));
        assert!(missing.contains(&"program.rooms"));
    }

    #[test]
    fn a_non_rectangular_room_never_falls_back_to_its_bbox() {
        let room = Room {
            polygon: vec![
                (0.0, 0.0),
                (4000.0, 0.0),
                (4000.0, 2000.0),
                (2500.0, 2000.0),
                (2500.0, 3000.0),
                (0.0, 3000.0),
            ],
            area_m2: 10.5,
            perimeter_mm: 14_000.0,
            name: None,
            confirmed: false,
            excluded: false,
        };
        let rec = Reconstruction {
            rooms: vec![room],
            ..Default::default()
        };
        let draft = draft_site(
            &rec,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
        )
        .unwrap();
        assert_eq!(draft["band"], serde_json::Value::Null);
        let band = draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["field"] == "band")
            .expect("band is refused, not derived from the bbox");
        assert!(band["reason"].as_str().unwrap().contains("轴对齐矩形"));
    }

    #[test]
    fn a_site_draft_refuses_a_stale_revision() {
        let r = reconstruct(&rect_walls(0.0, 0.0, 4000.0, 3000.0), &[], 2.0);
        let err = draft_site(
            &r,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-new",
            "room#1",
            Some("rev-old"),
        )
        .unwrap_err();
        assert!(err.starts_with("REVISION_CONFLICT"), "{err}");
    }

    #[test]
    fn a_north_window_is_carried_as_a_site_window_segment() {
        let room = Room {
            polygon: vec![(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)],
            area_m2: 12.0,
            perimeter_mm: 14_000.0,
            name: Some("办公".into()),
            confirmed: true,
            excluded: false,
        };
        let window = DoorLink {
            handle: "0xWIN".into(),
            center: (2000.0, 3000.0),
            width: 1200.0,
            kind: 1,
            wall: Some("0xW".into()),
            offset_mm: Some(2000.0),
            host_assigned: false,
            rooms: (Some(0), None),
        };
        let rec = Reconstruction {
            rooms: vec![room],
            doors: vec![window],
            ..Default::default()
        };
        let draft = draft_site(
            &rec,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
        )
        .unwrap();
        assert_eq!(draft["band"]["window"], serde_json::json!([1400.0, 2600.0]));
        assert_eq!(draft["source"]["room_confirmed"], true);
    }

    #[test]
    fn an_excluded_room_drafts_a_blocked_site() {
        let mut r = reconstruct(&rect_walls(0.0, 0.0, 4000.0, 3000.0), &[], 2.0);
        r.rooms[0].excluded = true;
        let draft = draft_site(
            &r,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
        )
        .unwrap();
        assert_eq!(draft["status"], "blocked");
        assert!(draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["field"] == "room.excluded"));
    }

    #[test]
    fn a_missing_room_is_reported_by_id() {
        let r = reconstruct(&rect_walls(0.0, 0.0, 4000.0, 3000.0), &[], 2.0);
        let err = draft_site(
            &r,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#9",
            None,
        )
        .unwrap_err();
        assert!(err.starts_with("ROOM_NOT_FOUND"), "{err}");
    }

    #[test]
    fn a_missing_wall_closes_nothing() {
        let mut walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        walls.pop();
        let r = reconstruct(&walls, &[], 2.0);
        assert_eq!(r.rooms.len(), 0);
        assert!(r.issues.iter().any(|i| i.code == "NO_ROOM"));
        assert!(
            r.issues.iter().any(|i| i.code == "OPEN_END" && !i.refs.is_empty()),
            "an open end must name its wall"
        );
    }

    /// Two rooms sharing a partition give two cycles.
    #[test]
    fn a_partition_makes_two_rooms() {
        let mut walls = rect_walls(0.0, 0.0, 8000.0, 4000.0);
        walls.push(Wall {
            a: (4000.0, 0.0),
            b: (4000.0, 4000.0),
            left: 0.0,
            right: 0.0,
            handle: "0x9".into(),
        });
        let r = reconstruct(&walls, &[], 2.0);
        assert_eq!(r.rooms.len(), 2);
        assert!((r.rooms[0].area_m2 - 16.0).abs() < 1e-6);
        assert!((r.rooms[1].area_m2 - 16.0).abs() < 1e-6);
    }

    /// Tianzheng trims axes at joints: a 100 mm wall whose axis stops 50 mm
    /// short of each corner must still close after mitring.
    #[test]
    fn trimmed_axes_close_after_mitring() {
        let mk = |a, b| Wall {
            a,
            b,
            left: 50.0,
            right: 50.0,
            handle: "0".into(),
        };
        // Axis rectangle 4000x3000, each side pulled in 50 mm at both ends.
        let walls = vec![
            mk((150.0, 150.0), (3850.0, 150.0)),
            mk((3850.0, 150.0), (3850.0, 2850.0)),
            mk((3850.0, 2850.0), (150.0, 2850.0)),
            mk((150.0, 2850.0), (150.0, 150.0)),
        ];
        let r = reconstruct(&walls, &[], 2.0);
        assert_eq!(r.rooms.len(), 1, "mitred corner should close, {:?}", r.issues);
        // Inner faces: (3850-150-100) x (2850-150-100) = 3600 x 2600.
        assert!((r.rooms[0].area_m2 - 9.36).abs() < 0.05, "{}", r.rooms[0].area_m2);
    }

    /// A door between two rooms joins them into one group and names its host.
    #[test]
    fn a_door_joins_the_rooms_on_its_two_sides() {
        let mut walls = rect_walls(0.0, 0.0, 8000.0, 4000.0);
        walls.push(Wall {
            a: (4000.0, 0.0),
            b: (4000.0, 4000.0),
            left: 50.0,
            right: 50.0,
            handle: "0x9".into(),
        });
        let openings = vec![door((4000.0, 2000.0), 900.0, "0x10")];
        let r = reconstruct(&walls, &openings, 2.0);
        assert_eq!(r.rooms.len(), 2);
        assert_eq!(r.doors.len(), 1);
        let link = &r.doors[0];
        assert_eq!(link.wall.as_deref(), Some("0x9"), "host wall is found");
        assert!(link.offset_mm.is_some());
        let (left, right) = link.rooms;
        assert!(left.is_some() && right.is_some(), "door joins two rooms");
        assert_ne!(left, right);
        assert_eq!(r.components.len(), 1, "the door makes one group");
        assert_eq!(r.components[0].len(), 2);
    }

    /// An opening away from every wall is reported, not dropped.
    #[test]
    fn an_opening_without_a_host_is_an_issue() {
        let walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        let openings = vec![door((2000.0, 1500.0), 900.0, "0x77")];
        let r = reconstruct(&walls, &openings, 2.0);
        assert!(r.doors[0].wall.is_none());
        let issue = r
            .issues
            .iter()
            .find(|i| i.code == "DOOR_NO_HOST")
            .expect("unhosted opening reported");
        assert_eq!(issue.refs, vec!["0x77".to_string()]);
        assert!(issue.bbox.is_some());
    }

    /// A door on an exterior wall opens to the outside and is not a room pair.
    #[test]
    fn an_exterior_door_opens_to_outside() {
        let walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        let openings = vec![door((2000.0, 0.0), 900.0, "0x20")];
        let r = reconstruct(&walls, &openings, 2.0);
        let link = &r.doors[0];
        assert_eq!(link.wall.as_deref(), Some("0"), "south wall hosts it");
        assert!(
            (link.offset_mm.unwrap() - 2000.0).abs() < 1e-6,
            "offset along the south wall"
        );
        let (left, right) = link.rooms;
        assert_ne!(left.is_some(), right.is_some(), "one side is outside");
        assert_eq!(r.rooms_open_to_outside.len(), 1);
    }

    /// PRD F2 补线: a manual face closes the missing wall and is named in the
    /// result, without pretending it came from the drawing.
    #[test]
    fn a_manual_face_closes_the_missing_wall() {
        let mut walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        walls.pop(); // west edge is missing
        let base = reconstruct(&walls, &[], 2.0);
        assert_eq!(base.rooms.len(), 0, "the gap leaves nothing closed");

        let patch = SpacePatch {
            manual_faces: vec![ManualFace {
                id: "m1".into(),
                a: (0.0, 3000.0),
                b: (0.0, 0.0),
            }],
            ..Default::default()
        };
        let patched = reconstruct_with(&walls, &[], &patch, 2.0);
        assert_eq!(patched.rooms.len(), 1);
        assert!((patched.rooms[0].area_m2 - 12.0).abs() < 1e-6);
        assert_eq!(patched.manual_faces, 1);
        assert!(
            patched.issues.iter().all(|i| i.code != "NO_ROOM"),
            "the room is closed now"
        );
    }

    /// PRD F2 指定宿主: the assignment wins over distance matching and says so.
    #[test]
    fn an_assigned_host_wins_over_the_nearest_wall() {
        let wall_a = Wall {
            a: (0.0, 0.0),
            b: (4000.0, 0.0),
            left: 50.0,
            right: 50.0,
            handle: "A".into(),
        };
        let wall_b = Wall {
            a: (0.0, 200.0),
            b: (4000.0, 200.0),
            left: 50.0,
            right: 50.0,
            handle: "B".into(),
        };
        let walls = vec![wall_a, wall_b];
        let openings = vec![door((2000.0, 50.0), 900.0, "0x10")];

        let nearest = reconstruct(&walls, &openings, 2.0);
        assert_eq!(nearest.doors[0].wall.as_deref(), Some("A"));
        assert!(!nearest.doors[0].host_assigned);

        let patch = SpacePatch {
            host_overrides: vec![HostOverride {
                opening: "0x10".into(),
                wall: "B".into(),
            }],
            ..Default::default()
        };
        let assigned = reconstruct_with(&walls, &openings, &patch, 2.0);
        assert_eq!(assigned.doors[0].wall.as_deref(), Some("B"));
        assert!(assigned.doors[0].host_assigned);
        assert!((assigned.doors[0].offset_mm.unwrap() - 2000.0).abs() < 1e-6);
    }

    /// An override that names no wall, or one too far away, is reported.
    #[test]
    fn an_invalid_host_override_is_reported() {
        let walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        let openings = vec![door((2000.0, 1500.0), 900.0, "0x30")];
        let far = Wall {
            a: (0.0, 5000.0),
            b: (4000.0, 5000.0),
            left: 0.0,
            right: 0.0,
            handle: "FAR".into(),
        };

        let mut walls_with_far = walls.clone();
        walls_with_far.push(far);
        for (wall, needle) in [("NOPE", "不在已解码"), ("FAR", "超出容差")] {
            let patch = SpacePatch {
                host_overrides: vec![HostOverride {
                    opening: "0x30".into(),
                    wall: wall.into(),
                }],
                ..Default::default()
            };
            let r = reconstruct_with(&walls_with_far, &openings, &patch, 2.0);
            assert!(r.doors[0].wall.is_none(), "no silent fallback");
            let issue = r
                .issues
                .iter()
                .find(|i| i.code == "HOST_INVALID")
                .expect("invalid override reported");
            assert_eq!(issue.refs[0], "0x30");
            assert!(issue.detail.contains(needle), "{}", issue.detail);
        }
    }

    /// Patch JSON is validated up front: unknown ops and malformed points fail.
    #[test]
    fn patch_json_parses_and_rejects_bad_input() {
        let text = r#"{
            "base_sha256": "abc",
            "operations": [
                {"op": "add_face", "a": [0, 0], "b": [4000, 0]},
                {"op": "assign_host", "opening": "0x10", "wall": "0xB"},
                {"op": "exclude", "id": "shaft", "rect": [0, 0, 100, 100]},
                {"op": "name_room", "at": [50, 50], "name": "客厅"},
                {"op": "confirm_room", "at": [60, 60]},
                {"op": "set_entry", "at": [70, 70]}
            ]
        }"#;
        let patch = SpacePatch::from_json(text).expect("valid patch");
        assert_eq!(patch.base_sha256.as_deref(), Some("abc"));
        assert_eq!(patch.manual_faces.len(), 1);
        assert_eq!(patch.manual_faces[0].id, "manual-1");
        assert_eq!(patch.host_overrides.len(), 1);
        assert_eq!(patch.exclude_zones.len(), 1);
        assert_eq!(patch.exclude_zones[0].id, "shaft");
        assert_eq!(patch.names.len(), 1);
        assert_eq!(patch.confirms.len(), 1);
        assert_eq!(patch.entry, Some((70.0, 70.0)));

        assert!(SpacePatch::from_json(r#"{"operations":[{"op":"move_room"}]}"#).is_err());
        assert!(SpacePatch::from_json(r#"{"operations":[{"op":"add_face","a":[0,0]}]}"#).is_err());
        assert!(
            SpacePatch::from_json(r#"{"operations":[{"op":"add_face","a":[0,0],"b":[0,0]}]}"#)
                .is_err()
        );
        assert!(
            SpacePatch::from_json(r#"{"operations":[{"op":"exclude","rect":[0,0,0,10]}]}"#)
                .is_err(),
            "an empty exclusion rect is a typo, not a request"
        );
        assert!(
            SpacePatch::from_json(
                r#"{"operations":[{"op":"name_room","at":[0,0],"name":""}]}"#
            )
            .is_err()
        );
        assert!(
            SpacePatch::from_json(r#"{"operations":[{"op":"confirm_room"}]}"#).is_err()
        );
        assert!(
            SpacePatch::from_json(
                r#"{"operations":[{"op":"set_entry","at":[0,0]},{"op":"set_entry","at":[1,1]}]}"#
            )
            .is_err(),
            "two entries in one revision are ambiguous"
        );
    }

    /// PRD F2 划禁区 / 重命名 / 确认边界: rooms keep their geometry and gain
    /// explicit human marks; empty zones and stray points are reported.
    #[test]
    fn corrections_mark_rooms_without_clipping_them() {
        let mut walls = rect_walls(0.0, 0.0, 8000.0, 3000.0);
        walls.push(Wall {
            a: (4000.0, 0.0),
            b: (4000.0, 3000.0),
            left: 0.0,
            right: 0.0,
            handle: "0x9".into(),
        });
        let patch = SpacePatch {
            names: vec![RoomName {
                at: (2000.0, 1500.0),
                name: "会议室".into(),
            }],
            confirms: vec![RoomConfirm {
                at: (6000.0, 1500.0),
                name: Some("机房".into()),
            }],
            exclude_zones: vec![
                ExcludeZone {
                    id: "shaft".into(),
                    x0: 1000.0,
                    y0: 2000.0,
                    x1: 1500.0,
                    y1: 2500.0,
                },
                ExcludeZone {
                    id: "ghost".into(),
                    x0: 9000.0,
                    y0: 0.0,
                    x1: 9500.0,
                    y1: 500.0,
                },
            ],
            ..Default::default()
        };
        let r = reconstruct_with(&walls, &[], &patch, 2.0);
        assert_eq!(r.rooms.len(), 2, "no room is clipped away");
        assert!(
            r.rooms.iter().all(|room| (room.area_m2 - 12.0).abs() < 1e-6),
            "areas are untouched"
        );
        let meeting = r
            .rooms
            .iter()
            .find(|room| room.name.as_deref() == Some("会议室"))
            .expect("named room");
        assert!(meeting.excluded, "the shaft marks this room");
        let machine = r
            .rooms
            .iter()
            .find(|room| room.name.as_deref() == Some("机房"))
            .expect("confirmed room");
        assert!(machine.confirmed);
        assert!(!machine.excluded);

        let excluded: Vec<&Issue> = r
            .issues
            .iter()
            .filter(|issue| issue.code == "ROOM_EXCLUDED")
            .collect();
        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].refs[0], "shaft");
        assert!(excluded[0].bbox.is_some());
        assert!(
            r.issues
                .iter()
                .any(|issue| issue.code == "ZONE_NO_ROOM" && issue.refs[0] == "ghost"),
            "an empty zone is reported"
        );
    }

    /// Corrections that point outside every room are reported, not silently
    /// attached to the nearest room.
    #[test]
    fn a_correction_point_outside_every_room_is_reported() {
        let walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        let patch = SpacePatch {
            names: vec![RoomName {
                at: (9000.0, 9000.0),
                name: "x".into(),
            }],
            confirms: vec![RoomConfirm {
                at: (-100.0, -100.0),
                name: None,
            }],
            ..Default::default()
        };
        let r = reconstruct_with(&walls, &[], &patch, 2.0);
        assert_eq!(
            r.issues
                .iter()
                .filter(|issue| issue.code == "ROOM_NOT_FOUND")
                .count(),
            2
        );
        assert!(
            r.rooms
                .iter()
                .all(|room| room.name.is_none() && !room.confirmed)
        );
    }

    /// PRD F2 入口: the entry's door group is the reachable set, and the
    /// `ENTRY_UNKNOWN` caveat disappears once a point is declared.
    #[test]
    fn an_entry_reaches_its_door_group() {
        let mut walls = rect_walls(0.0, 0.0, 8000.0, 4000.0);
        walls.push(Wall {
            a: (4000.0, 0.0),
            b: (4000.0, 4000.0),
            left: 50.0,
            right: 50.0,
            handle: "0x9".into(),
        });
        let openings = vec![door((4000.0, 2000.0), 900.0, "0x10")];
        let patch = SpacePatch {
            entry: Some((2000.0, 2000.0)),
            ..Default::default()
        };
        let r = reconstruct_with(&walls, &openings, &patch, 2.0);
        assert_eq!(r.rooms.len(), 2);
        let entry = r.entry.expect("entry is declared");
        assert_eq!(entry.room, Some(0), "point is inside the west room");
        assert_eq!(entry.reachable_rooms.len(), 2, "both rooms are one group");
        assert!(entry.unreachable_rooms.is_empty());
        assert!(
            r.issues.iter().all(|i| i.code != "ENTRY_UNKNOWN"),
            "a declared entry replaces the caveat"
        );
    }

    /// Without a door between the rooms the entry reaches only its own room,
    /// and the other room is listed as unreachable.
    #[test]
    fn an_entry_without_doors_reaches_only_its_room() {
        let mut walls = rect_walls(0.0, 0.0, 8000.0, 4000.0);
        walls.push(Wall {
            a: (4000.0, 0.0),
            b: (4000.0, 4000.0),
            left: 0.0,
            right: 0.0,
            handle: "0x9".into(),
        });
        let patch = SpacePatch {
            entry: Some((2000.0, 2000.0)),
            ..Default::default()
        };
        let r = reconstruct_with(&walls, &[], &patch, 2.0);
        let entry = r.entry.expect("entry is declared");
        assert_eq!(entry.reachable_rooms.len(), 1);
        assert_eq!(entry.unreachable_rooms.len(), 1);
    }

    /// An entry outside every room is reported instead of being snapped in.
    #[test]
    fn an_entry_outside_every_room_is_reported() {
        let walls = rect_walls(0.0, 0.0, 4000.0, 3000.0);
        let patch = SpacePatch {
            entry: Some((9000.0, 9000.0)),
            ..Default::default()
        };
        let r = reconstruct_with(&walls, &[], &patch, 2.0);
        let entry = r.entry.expect("entry is recorded");
        assert_eq!(entry.room, None);
        assert!(entry.reachable_rooms.is_empty());
        assert_eq!(entry.unreachable_rooms.len(), r.rooms.len());
        assert!(r.issues.iter().any(|i| i.code == "ENTRY_NOT_IN_ROOM"));
        assert!(r.issues.iter().all(|i| i.code != "ENTRY_UNKNOWN"));
    }


    fn window_at(center_x: f64, width: f64, north_y: f64) -> DoorLink {
        DoorLink {
            handle: format!("0xW{center_x}"),
            center: (center_x, north_y),
            width,
            kind: 1,
            wall: Some("0xW".into()),
            offset_mm: Some(center_x),
            host_assigned: false,
            rooms: (Some(0), None),
        }
    }

    fn square_room() -> Room {
        Room {
            polygon: vec![(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)],
            area_m2: 12.0,
            perimeter_mm: 14_000.0,
            name: None,
            confirmed: false,
            excluded: false,
        }
    }

    fn draft_of(doors: Vec<DoorLink>) -> serde_json::Value {
        let rec = Reconstruction {
            rooms: vec![square_room()],
            doors,
            ..Default::default()
        };
        draft_site(
            &rec,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
        )
        .unwrap()
    }

    #[test]
    fn two_disjoint_north_windows_keep_segments_and_sum_the_union_not_the_span() {
        // [0,600] and [1000,1600]: effective 1200 mm, NOT span 1600 mm.
        let draft = draft_of(vec![
            window_at(300.0, 600.0, 3000.0),
            window_at(1300.0, 600.0, 3000.0),
        ]);
        assert_eq!(
            draft["band"]["window"],
            serde_json::json!([[0.0, 600.0], [1000.0, 1600.0]])
        );
        assert_eq!(draft["window_evidence"]["effective_total_mm"], 1200.0);
        assert_eq!(draft["window_evidence"]["segments"].as_array().unwrap().len(), 2);
        let confirm = draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["field"] == "band.window" && m["confirm"] == true)
            .expect("disjoint segments cannot be a single window: confirmation required");
        assert_eq!(confirm["required"], true);
        assert!(confirm["reason"].as_str().unwrap().contains("1200"));
        // Standard corridor field, not the legacy one.
        assert_eq!(draft["band"]["corridor"], serde_json::Value::Null);
        assert!(draft["band"].get("corridor_y").is_none());
        let missing: Vec<&str> = draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|m| m["field"].as_str())
            .collect();
        assert!(missing.contains(&"band.corridor"));
        assert!(!missing.contains(&"band.corridor_y"));
    }

    #[test]
    fn overlapping_north_windows_are_counted_once() {
        // [0,600] ∪ [400,1000] → [0,1000]: 1000 mm, not 1200.
        let draft = draft_of(vec![
            window_at(300.0, 600.0, 3000.0),
            window_at(700.0, 600.0, 3000.0),
        ]);
        assert_eq!(draft["band"]["window"], serde_json::json!([0.0, 1000.0]));
        assert_eq!(draft["window_evidence"]["effective_total_mm"], 1000.0);
        assert_eq!(draft["window_evidence"]["windows"], 2);
        // Single merged segment is representable: no confirmation blocker.
        assert!(draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["field"] != "band.window"));
        assert!(draft["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("1000")));
    }

    fn refused(handle: &str, at: Option<(f64, f64)>) -> RefusedObject {
        RefusedObject {
            handle: handle.into(),
            class: "TCH_WALL".into(),
            reason: "UNVERIFIED".into(),
            detail: "decode roundtrip mismatch".into(),
            impact: "墙体未进入平面图".into(),
            at,
        }
    }

    #[test]
    fn unrelated_skipped_objects_do_not_block_the_draft() {
        let rec = reconstruct(&rect_walls(0.0, 0.0, 4000.0, 3000.0), &[], 2.0);
        let far = refused("0xFAR", Some((50_000.0, 50_000.0)));
        let draft = draft_site_with_refusals(
            &rec,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
            &[far],
        )
        .unwrap();
        assert_eq!(draft["status"], "incomplete", "far skipped object is irrelevant");
        assert_eq!(draft["skipped"]["ignored"].as_array().unwrap().len(), 1);
        assert!(draft["skipped"]["linked"].as_array().unwrap().is_empty());
        assert!(draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["blocking"] != true));
    }

    #[test]
    fn a_missing_wall_in_the_selection_is_linked_to_missing_and_blocks_solving() {
        let rec = reconstruct(&rect_walls(0.0, 0.0, 4000.0, 3000.0), &[], 2.0);
        let inside = refused("0xAB", Some((3900.0, 1500.0))); // within margin of the room bbox
        let draft = draft_site_with_refusals(
            &rec,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
            &[inside],
        )
        .unwrap();
        assert_eq!(draft["status"], "blocked");
        let entry = draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["kind"] == "skipped_region")
            .expect("skipped wall in the selection is linked to missing");
        assert_eq!(entry["required"], true);
        assert_eq!(entry["blocking"], true);
        assert_eq!(entry["refs"], serde_json::json!(["0xAB"]));
        assert_eq!(draft["skipped"]["linked"][0]["handle"], "0xAB");

        // The draft cannot be completed into a task while the blocker stands.
        let fill = serde_json::json!({
            "band": {"corridor": [-1200, 0], "entry_x": 0},
            "program": {
                "rooms": [{"id": "A", "kind": "D", "min_width_mm": 1200}],
                "partition_mm": 100, "door_mm": 800, "step_mm": 50
            }
        });
        let text = serde_json::to_string(&draft).unwrap();
        let err = crate::site::complete_draft(&text, &fill, Some("rev-1")).unwrap_err();
        assert!(err.starts_with("DRAFT_BLOCKED") && err.contains("0xAB"), "{err}");
    }

    #[test]
    fn an_unlocatable_refused_object_blocks_the_draft() {
        let rec = reconstruct(&rect_walls(0.0, 0.0, 4000.0, 3000.0), &[], 2.0);
        let lost = refused("0xLOST", None);
        let draft = draft_site_with_refusals(
            &rec,
            &SpacePatch::default(),
            "t1.dwg",
            "rev-1",
            "room#1",
            None,
            &[lost],
        )
        .unwrap();
        assert_eq!(draft["status"], "blocked");
        let entry = draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["kind"] == "skipped_unlocatable")
            .expect("unlocatable object blocks because it cannot be ruled out");
        assert_eq!(entry["refs"], serde_json::json!(["0xLOST"]));
    }
}
