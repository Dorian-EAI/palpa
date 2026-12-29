//! Explicit-geometry planning — the first development slice of the Antara PRD
//! (`docs/PRD.md` §6, §7).
//!
//! Scope, deliberately narrow: one rectangular band, full-depth rectangular
//! rooms, straight partitions, doors onto a fixed corridor. Input is explicit
//! geometry, so this module never touches DWG decoding — the solver must not
//! depend on TCH field layouts.
//!
//! Covered: packing along the band, net areas, partition area, efficiency,
//! window adjacency, door placement, corridor access as a graph fact rather
//! than a tape measure, geometric locks (§6 D), a search budget that returns
//! `unknown` instead of inventing a proof (§6 F), and an explainable
//! infeasible result. Not covered yet: L-shaped rooms, corridor generation,
//! routing through rooms, locks on relations rather than outlines.

use corridor::{CorridorField, DoorAccess};
use serde_json::{json, Value};

pub mod bench;
pub mod corridor;
pub mod diff;
pub mod lineage;
pub mod sheet;
pub mod site;
pub mod space;
pub mod scene;
pub mod storage;

pub use storage::{outcome_from_storage, outcome_to_storage};

/// Everything here is millimetres; areas are reported in m².
pub const MM2_PER_M2: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// 项目室 — the room the brief usually wants on the window.
    Program,
    /// 讨论室.
    Discussion,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Program => "P",
            Kind::Discussion => "D",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RoomReq {
    pub id: String,
    pub kind: Kind,
    /// Net width the room must keep, in mm.
    pub min_width_mm: f64,
    /// Soft: prefer this room on the window.
    pub prefer_window: bool,
}

/// A blocker with a real footprint. Only obstacles overlapping the corridor
/// cut door access in this slice; band obstacles are carried as evidence for
/// the next step (columns, shafts).
#[derive(Clone, Debug)]
pub struct Obstacle {
    pub id: String,
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

#[derive(Clone, Debug)]
pub struct Band {
    /// Band extent along the run, mm.
    pub x0: f64,
    pub x1: f64,
    /// Y of the band's south edge in the site's own coordinates. Plan cases
    /// use 0; a real drawing keeps its own northing/easting.
    pub south_y: f64,
    /// Band depth; rooms are full depth.
    pub depth_mm: f64,
    /// Clear passage width used by corridor and door checks. A regression
    /// parameter, not a code value: sites may set it, legacy inputs report the
    /// default in their output.
    pub clearance_mm: f64,
    /// North window segments as disjoint, sorted x ranges (mm). Overlapping
    /// segments are merged on parse, so each window length is counted once.
    pub window: Vec<(f64, f64)>,
    /// South corridor y range (outside the band), for door reachability.
    pub corridor_y: (f64, f64),
    /// Entry reference point on the corridor centreline.
    pub entry_x: f64,
    /// Obstacles. Those overlapping the corridor break its continuous 1-D run.
    pub obstacles: Vec<Obstacle>,
}

impl Band {
    /// Effective window length: the union of the segments, overlapping parts
    /// counted once.
    pub fn window_total_mm(&self) -> f64 {
        self.window.iter().map(|(a, b)| (b - a).max(0.0)).sum()
    }

    /// Length of `[x0, x1]` that falls on any window segment (union, no double
    /// counting).
    pub fn window_overlap_mm(&self, x0: f64, x1: f64) -> f64 {
        self.window
            .iter()
            .map(|(a, b)| (b.min(x1) - a.max(x0)).max(0.0))
            .sum()
    }
}

/// Normalise window segments: sorted, disjoint, each part counted once.
/// Segments touching at an endpoint are merged because their union is one
/// continuous window.
pub fn normalize_windows(mut segments: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    segments.retain(|(a, b)| b > a);
    segments.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in segments {
        if let Some(last) = out.last_mut() {
            if a <= last.1 + 1e-9 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        out.push((a, b));
    }
    out
}

#[derive(Clone, Debug)]
pub struct Demand {
    pub rooms: Vec<RoomReq>,
    /// Partition thickness, mm.
    pub partition_mm: f64,
    /// Effective door opening (clear width), mm. The template treats
    /// `door_mm` as the net clear opening, not a nominal/frame size.
    pub door_mm: f64,
    /// Reserve kept beside the door opening on both sides for the frame/jamb
    /// (mm, per side). Legacy inputs that do not declare it use 0 and report
    /// the default.
    pub door_margin_mm: f64,
    /// Widths are reported on this grid.
    pub step_mm: f64,
}

impl Demand {
    /// Total width the door opening plus both side reserves needs on the
    /// room's south wall.
    pub fn door_required_wall_mm(&self) -> f64 {
        self.door_mm + 2.0 * self.door_margin_mm.max(0.0)
    }

    /// Minimum net room width: the room's own requirement or the wall length
    /// the door plus both side reserves need, whichever is larger.
    pub fn required_room_width(&self, req: &RoomReq) -> f64 {
        req.min_width_mm.max(self.door_required_wall_mm())
    }

    pub fn band_min_width(&self) -> f64 {
        let mins: f64 = self.rooms.iter().map(|r| self.required_room_width(r)).sum();
        let partitions = self.partition_mm * (self.rooms.len().saturating_sub(1)) as f64;
        mins + partitions
    }
}

/// A geometric lock (PRD F3): the room keeps its base outline, and therefore
/// its door, whatever the new program asks.
#[derive(Clone, Debug, PartialEq)]
pub struct Lock {
    pub room_id: String,
    pub x0: f64,
    pub x1: f64,
}

impl Lock {
    pub fn from_candidate(candidate: &Candidate, room_id: &str) -> Option<Lock> {
        candidate
            .rooms
            .iter()
            .find(|r| r.id == room_id)
            .map(|r| Lock {
                room_id: r.id.clone(),
                x0: r.x0,
                x1: r.x1,
            })
    }
}

/// Search budget (PRD F4/F6): layouts evaluated before the solver must stop.
/// A wall-clock limit, when set, also stops the search and returns `unknown`
/// with progress instead of a proof.
#[derive(Clone, Debug)]
pub struct Search {
    pub max_layouts: usize,
    pub time_limit_ms: Option<u64>,
}

impl Default for Search {
    fn default() -> Self {
        Search {
            max_layouts: 10_000,
            time_limit_ms: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedRoom {
    pub id: String,
    pub kind: Kind,
    pub x0: f64,
    pub x1: f64,
    pub net_width_mm: f64,
    pub net_area_m2: f64,
    /// Length of this room's north edge that falls on the window segment.
    pub window_mm: f64,
    /// Door centre on the south edge (x).
    pub door_x: f64,
    /// Whether the corridor keeps a continuous run from the entry to this door.
    pub door_reachable: bool,
    /// Straight-line entry → door distance. Finite even when the corridor is
    /// cut, which is exactly why it cannot stand in for access.
    pub straight_distance_mm: f64,
    /// The obstacle that severs the corridor between entry and door, if any.
    pub blocked_by: Option<String>,
    /// Corridor path to the door, when one exists (evidence, not decoration).
    pub door_path: Option<Vec<(f64, f64)>>,
    pub door_path_mm: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Room ids in west→east order.
    pub order: Vec<String>,
    pub rooms: Vec<PlacedRoom>,
    pub net_area_m2: f64,
    pub partition_area_m2: f64,
    pub efficiency: f64,
    /// Soft preferences satisfied (rooms on the window).
    pub preferences_met: usize,
    pub preferences_total: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub code: &'static str,
    pub refs: Vec<String>,
    pub required_mm: Option<f64>,
    pub available_mm: Option<f64>,
    pub deficit_mm: Option<f64>,
    pub formula: String,
    pub suggestion: String,
    pub evidence: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Feasible(Vec<Candidate>),
    Infeasible(Vec<Issue>),
    /// The template cannot express the input (e.g. a column inside the band).
    /// Never a silent pass (PRD F4 unsupported).
    Unsupported(Vec<Issue>),
    /// The independent verifier rejected every candidate. This is not a proof
    /// of infeasibility — the solver and the checker disagree.
    ValidationFailed(Vec<Issue>),
    /// The budget ran out before a solution was found and before infeasibility
    /// was proved. Never carries an issue: an issue would be a claim.
    Unknown {
        explored: u128,
        total: u128,
        reason: &'static str,
        /// Optional machine-readable detail (precision, obstacle ids, why the
        /// proof could not conclude). `None` for plain budget/timeout/cancel.
        detail: Option<Value>,
    },
}

impl Outcome {
    pub fn status(&self) -> &'static str {
        match self {
            Outcome::Feasible(_) => "feasible",
            Outcome::Infeasible(_) => "infeasible",
            Outcome::Unsupported(_) => "unsupported",
            Outcome::ValidationFailed(_) => "validation_failed",
            Outcome::Unknown { .. } => "unknown",
        }
    }
}

/// Every instance order. Same-kind rooms are interchangeable only when their
/// requirements are identical; that is decided after packing, on geometry and
/// per-slot requirements, so a locked or differently-sized instance is never
/// merged away. The walk stops as soon as `f` returns false, so a small search
/// budget never materialises all `n!` orders first.
fn permute_indices<F: FnMut(&[usize]) -> bool>(order: &mut [usize], k: usize, f: &mut F) -> bool {
    if k == order.len() {
        return f(order);
    }
    for i in k..order.len() {
        order.swap(k, i);
        if !permute_indices(order, k + 1, f) {
            order.swap(k, i);
            return false;
        }
        order.swap(k, i);
    }
    true
}

fn factorial(n: usize) -> u128 {
    (2..=n).fold(1u128, |acc, value| acc.saturating_mul(value as u128))
}

/// Obstacles intersecting the template door opening zones: the room-side leaf
/// zone (door segment × door width from the south wall) and the corridor-side
/// approach zone (door segment × clearance below the wall). Each hit is
/// `(obstacle id, zone name, zone rect, obstacle rect, intersection)`.
pub fn opening_zone_hits(
    band: &Band,
    demand: &Demand,
    door_x: f64,
) -> Vec<(String, &'static str, [f64; 4], [f64; 4], [f64; 4])> {
    let door_mm = demand.door_mm;
    let (seg0, seg1) = (door_x - door_mm / 2.0, door_x + door_mm / 2.0);
    let (cy0, cy1) = band.corridor_y;
    let mut zones: Vec<(&'static str, f64, f64, f64, f64)> = vec![(
        "room_leaf",
        seg0,
        band.south_y,
        seg1,
        band.south_y + door_mm,
    )];
    if cy1 <= band.south_y + 1e-6 {
        let z0 = (cy1 - band.clearance_mm).max(cy0);
        zones.push(("corridor_approach", seg0, z0, seg1, cy1));
    }
    let mut out = Vec::new();
    for (zone_name, zx0, zy0, zx1, zy1) in zones {
        for ob in &band.obstacles {
            let ox0 = ob.x0.max(zx0);
            let ox1 = ob.x1.min(zx1);
            let oy0 = ob.y0.max(zy0);
            let oy1 = ob.y1.min(zy1);
            if ox1 > ox0 + 1e-6 && oy1 > oy0 + 1e-6 {
                out.push((
                    ob.id.clone(),
                    zone_name,
                    [zx0, zy0, zx1, zy1],
                    [ob.x0, ob.y0, ob.x1, ob.y1],
                    [ox0, oy0, ox1, oy1],
                ));
            }
        }
    }
    out
}

/// What the corridor proof says about one door's connection point.
fn door_stats(
    door_x: f64,
    band: &Band,
    field: &CorridorField,
    demand: &Demand,
) -> (
    bool,
    f64,
    Option<Vec<(f64, f64)>>,
    Option<f64>,
    Option<String>,
    Option<Value>,
) {
    let (cy0, cy1) = band.corridor_y;
    let centre = (cy0 + cy1) / 2.0;
    let straight = ((door_x - band.entry_x).powi(2) + (cy1 - centre).powi(2)).sqrt();
    if cy1 > band.south_y + 1e-6 {
        return (false, straight, None, None, Some("corridor-not-south".into()), None);
    }
    // The door opening itself may not intrude on a fixed obstacle: if any
    // template opening zone is hit, the door is blocked regardless of the
    // centre path (the generator and the verifier share this rule).
    if let Some((id, _, _, _, _)) = opening_zone_hits(band, demand, door_x).first() {
        return (false, straight, None, None, Some(id.clone()), None);
    }
    match field.door_access(band, door_x) {
        DoorAccess::Reachable { path, length_mm } => {
            (true, straight, Some(path), Some(length_mm), None, None)
        }
        DoorAccess::Blocked { blocker, reason } => (
            false,
            straight,
            None,
            None,
            Some(blocker.unwrap_or_else(|| {
                if reason == "corridor-width" {
                    "corridor-width".to_string()
                } else {
                    "corridor".to_string()
                }
            })),
            None,
        ),
        DoorAccess::Unknown {
            reason,
            precision_mm,
            obstacle_ids,
        } => (
            false,
            straight,
            None,
            None,
            None,
            Some(json!({
                "reason": reason,
                "precision_mm": precision_mm,
                "obstacle_ids": obstacle_ids,
            })),
        ),
    }
}

/// How one kind order can be laid out: which slots are free, how much slack
/// there is on the step grid, and what the grid cannot absorb.
#[derive(Clone, Debug)]
struct LayoutSpace {
    /// Slots whose width is not pinned by a lock, west→east.
    free_slots: Vec<usize>,
    /// Whole slack steps to distribute across `free_slots`.
    shares: usize,
    /// Slack left after the whole steps; given to the last free slot.
    remainder: f64,
}

fn layout_space(
    order: &[usize],
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
) -> Option<LayoutSpace> {
    let n = order.len();
    let band_len = band.x1 - band.x0;
    let partitions = demand.partition_mm * (n.saturating_sub(1)) as f64;
    let mut fixed = 0.0;
    let mut mins = 0.0;
    let mut free_slots = Vec::new();
    for (slot, &index) in order.iter().enumerate() {
        let req = &demand.rooms[index];
        if let Some(lock) = locks.iter().find(|l| l.room_id == req.id) {
            fixed += lock.x1 - lock.x0;
        } else {
            mins += demand.required_room_width(req);
            free_slots.push(slot);
        }
    }
    let slack = band_len - partitions - fixed - mins;
    if slack < -1e-6 {
        return None;
    }
    let step = if demand.step_mm > 0.0 {
        demand.step_mm
    } else {
        1.0
    };
    let shares = (slack / step).floor().max(0.0) as usize;
    let remainder = (slack - shares as f64 * step).max(0.0);
    Some(LayoutSpace {
        free_slots,
        shares,
        remainder,
    })
}

fn binomial(n: usize, k: usize) -> u128 {
    let k = k.min(n - k);
    let mut res: u128 = 1;
    for i in 0..k {
        res = res.saturating_mul((n - k + 1 + i) as u128) / (i as u128 + 1);
    }
    res
}

/// Number of step-grid allocations of `shares` whole steps over `k` rooms.
fn allocation_count(k: usize, shares: usize) -> u128 {
    if k == 0 {
        return 1;
    }
    binomial(shares + k - 1, k - 1)
}

fn for_each_allocation<F: FnMut(&[usize]) -> bool>(k: usize, shares: usize, f: &mut F) {
    if k == 0 {
        f(&[]);
        return;
    }
    let mut alloc = vec![0usize; k];
    gen_shares(0, shares, &mut alloc, f);
}

/// `f` returns false to stop the walk (budget reached).
fn gen_shares<F: FnMut(&[usize]) -> bool>(
    i: usize,
    left: usize,
    alloc: &mut [usize],
    f: &mut F,
) -> bool {
    if i + 1 == alloc.len() {
        alloc[i] = left;
        return f(alloc);
    }
    for v in 0..=left {
        alloc[i] = v;
        if !gen_shares(i + 1, left - v, alloc, f) {
            return false;
        }
    }
    true
}

/// Lay one kind order out with one step-grid allocation. Returns `None` when
/// a locked outline cannot sit in this slot.
fn pack(
    order: &[usize],
    allocation: &[usize],
    space: &LayoutSpace,
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
    corridor: &CorridorField,
) -> Option<Candidate> {
    if allocation.len() != space.free_slots.len() {
        return None;
    }
    let n = order.len();
    let step = if demand.step_mm > 0.0 {
        demand.step_mm
    } else {
        1.0
    };
    let mut widths = vec![0.0f64; n];
    let last_free = space.free_slots.last().copied();
    for (pos, &slot) in space.free_slots.iter().enumerate() {
        let req = &demand.rooms[order[slot]];
        widths[slot] = demand.required_room_width(req) + allocation[pos] as f64 * step;
        if Some(slot) == last_free {
            // The step grid leaves a remainder: give it to the last free room
            // so the run closes exactly on band.x1.
            widths[slot] += space.remainder;
        }
    }
    for (slot, &index) in order.iter().enumerate() {
        let req = &demand.rooms[index];
        if let Some(lock) = locks.iter().find(|l| l.room_id == req.id) {
            widths[slot] = lock.x1 - lock.x0;
        }
    }

    let mut x = band.x0;
    let mut rooms = Vec::with_capacity(n);
    for (slot, &index) in order.iter().enumerate() {
        let req = &demand.rooms[index];
        let w = widths[slot];
        if let Some(lock) = locks.iter().find(|l| l.room_id == req.id) {
            if (x - lock.x0).abs() > 1e-6 {
                return None; // the locked outline does not fit this slot
            }
        }
        let door_x = x + w / 2.0;
        let (door_reachable, straight_distance_mm, door_path, door_path_mm, blocked_by, _) =
            door_stats(door_x, band, corridor, demand);
        rooms.push(PlacedRoom {
            id: req.id.clone(),
            kind: req.kind,
            x0: x,
            x1: x + w,
            net_width_mm: w,
            net_area_m2: w * band.depth_mm / MM2_PER_M2,
            window_mm: band.window_overlap_mm(x, x + w),
            door_x,
            door_reachable,
            straight_distance_mm,
            blocked_by,
            door_path,
            door_path_mm,
        });
        x += w;
        if slot + 1 < n {
            x += demand.partition_mm;
        }
    }
    if (x - band.x1).abs() > 1e-6 {
        return None; // the allocation does not close the band
    }

    let net_area_m2: f64 = rooms.iter().map(|r| r.net_area_m2).sum();
    let partitions = demand.partition_mm * n.saturating_sub(1) as f64;
    let partition_area_m2 = partitions * band.depth_mm / MM2_PER_M2;
    let band_area_m2 = (band.x1 - band.x0) * band.depth_mm / MM2_PER_M2;

    Some(Candidate {
        order: order.iter().map(|i| demand.rooms[*i].id.clone()).collect(),
        preferences_met: order
            .iter()
            .zip(&rooms)
            .filter(|(i, r)| demand.rooms[**i].prefer_window && r.window_mm > 0.0)
            .count(),
        preferences_total: demand.rooms.iter().filter(|r| r.prefer_window).count(),
        rooms,
        net_area_m2,
        partition_area_m2,
        efficiency: if band_area_m2 > 0.0 {
            net_area_m2 / band_area_m2
        } else {
            0.0
        },
    })
}

pub fn solve(demand: &Demand, band: &Band) -> Outcome {
    solve_locked(demand, band, &[], &Search::default())
}

/// Solve with geometric locks and a layout budget (PRD §6 D–F).
///
/// Pre-checks are submission checks (F3), not geometry: a lock on an undeclared
/// room, or a lock narrower than the new program, is reported before any
/// layout is attempted and leaves the base solution untouched.
/// Structural submission checks (PRD F3/F4), shared by the solver and
/// `plan_validate`: lock validity, fixed occupancy in the band, and whether the
/// minimum program can fit. Returns the first blocking outcome, or `None` when
/// the program is worth searching.
pub fn precheck(demand: &Demand, band: &Band, locks: &[Lock]) -> Option<Outcome> {
    for (index, lock) in locks.iter().enumerate() {
        let conflict = locks[..index].iter().find(|prior| {
            prior.room_id == lock.room_id
                && ((prior.x0 - lock.x0).abs() > 1e-6
                    || (prior.x1 - lock.x1).abs() > 1e-6)
        });
        if let Some(prior) = conflict {
            return Some(Outcome::Infeasible(vec![Issue {
                code: "LOCK_CONFLICT",
                refs: vec![format!("lock:{}", lock.room_id), lock.room_id.clone()],
                required_mm: None,
                available_mm: None,
                deficit_mm: None,
                formula: format!(
                    "`{}` is locked twice: x {:.0}..{:.0} and x {:.0}..{:.0}",
                    lock.room_id, prior.x0, prior.x1, lock.x0, lock.x1
                ),
                suggestion: "同一房间只保留一个锁，或先统一两个锁的区间后重试".to_string(),
                evidence: json!({
                    "room": lock.room_id,
                    "first": [prior.x0, prior.x1],
                    "second": [lock.x0, lock.x1],
                }),
            }]));
        }
    }

    for lock in locks {
        let Some(req) = demand.rooms.iter().find(|r| r.id == lock.room_id) else {
            return Some(Outcome::Infeasible(vec![Issue {
                code: "LOCK_UNKNOWN_ROOM",
                refs: vec![format!("lock:{}", lock.room_id), lock.room_id.clone()],
                required_mm: None,
                available_mm: None,
                deficit_mm: None,
                formula: format!(
                    "lock targets `{}`, which the program does not declare",
                    lock.room_id
                ),
                suggestion: "去掉该锁，或先把对应房间加进程序表".to_string(),
                evidence: json!({}),
            }]));
        };
        let width = lock.x1 - lock.x0;
        let required_w = demand.required_room_width(req);
        if width + 1e-6 < required_w {
            return Some(Outcome::Infeasible(vec![Issue {
                code: "LOCK_CONFLICT",
                refs: vec![format!("lock:{}", lock.room_id), lock.room_id.clone()],
                required_mm: Some(required_w),
                available_mm: Some(width),
                deficit_mm: Some(required_w - width),
                formula: format!(
                    "lock:{} freezes {} at {:.0} mm (x {:.0}..{:.0}); the new program asks for {:.0} mm (room min {:.0}, door {:.0}+2×{:.0} mm margin)",
                    lock.room_id, lock.room_id, width, lock.x0, lock.x1, required_w, req.min_width_mm, demand.door_mm, demand.door_margin_mm
                ),
                suggestion: format!(
                    "解除 lock:{} 再重试，或把 {} 的最小净宽降到 {:.0} mm 以内；解锁前的基准方案保持可复现",
                    lock.room_id, lock.room_id, width
                ),
                evidence: json!({
                    "lock_id": format!("lock:{}", lock.room_id),
                    "locked_x0": lock.x0,
                    "locked_x1": lock.x1,
                }),
            }]));
        }
    }

    // Door rule (PRD v1.2 F3–F5): `door_mm` is the effective clear opening;
    // it must not be narrower than the required passage width.
    if demand.door_mm + 1e-6 < band.clearance_mm {
        let ids: Vec<String> = demand.rooms.iter().map(|r| r.id.clone()).collect();
        let deficit = band.clearance_mm - demand.door_mm;
        return Some(Outcome::Infeasible(vec![Issue {
            code: "DOOR_TOO_NARROW",
            refs: ids.clone(),
            required_mm: Some(band.clearance_mm),
            available_mm: Some(demand.door_mm),
            deficit_mm: Some(deficit),
            formula: format!(
                "rule DOOR_TOO_NARROW: door clear opening {:.0} mm < required passage width {:.0} mm (deficit {:.0} mm; rooms {})",
                demand.door_mm,
                band.clearance_mm,
                deficit,
                ids.join(", ")
            ),
            suggestion:
                "门净开口不得小于通行净宽：把 program.door_mm 提到净宽以上或降低 band.clearance_mm；门框/边距单独用 program.door_margin_mm 声明"
                    .to_string(),
            evidence: json!({
                "rule": "DOOR_TOO_NARROW",
                "room_ids": ids,
                "threshold_mm": band.clearance_mm,
                "actual_mm": demand.door_mm,
                "deficit_mm": deficit,
                "door_margin_mm": demand.door_margin_mm,
                "basis": "effective_clear_opening",
            }),
        }]));
    }

    // Corridor net width is a hard bound (inclusive): corridor-799 vs -800.
    let corridor_height = band.corridor_y.1 - band.corridor_y.0;
    if corridor_height + 1e-6 < band.clearance_mm {
        let deficit = band.clearance_mm - corridor_height;
        return Some(Outcome::Infeasible(vec![Issue {
            code: "CORRIDOR_TOO_NARROW",
            refs: vec!["corridor".to_string()],
            required_mm: Some(band.clearance_mm),
            available_mm: Some(corridor_height),
            deficit_mm: Some(deficit),
            formula: format!(
                "rule CORRIDOR_TOO_NARROW: corridor y {:.0}..{:.0} is {:.0} mm high < required passage width {:.0} mm (deficit {:.0} mm)",
                band.corridor_y.0, band.corridor_y.1, corridor_height, band.clearance_mm, deficit
            ),
            suggestion:
                "走廊净宽不得小于通行宽度（含等号）：加宽走廊，或把 band.clearance_mm 降到走廊高度以内"
                    .to_string(),
            evidence: json!({
                "rule": "CORRIDOR_TOO_NARROW",
                "threshold_mm": band.clearance_mm,
                "actual_mm": corridor_height,
                "deficit_mm": deficit,
            }),
        }]));
    }

    // PRD v1.3 / 第五批 P0: the corridor must touch the band's south edge. A
    // positive gap means this template has no connecting geometry, so the honest
    // answer is `unsupported` (with both edges and the gap) rather than a claim
    // that no layout fits; a corridor that cuts into the band is a submission
    // error. Only floating-point noise is tolerated — 1 mm is a real gap.
    let connect_gap = band.south_y - band.corridor_y.1;
    const CONNECT_EPS: f64 = 1e-6;
    if connect_gap > CONNECT_EPS {
        return Some(Outcome::Unsupported(vec![Issue {
            code: "CORRIDOR_NOT_CONNECTED",
            refs: vec!["corridor".to_string(), "band".to_string()],
            required_mm: Some(band.south_y),
            available_mm: Some(band.corridor_y.1),
            deficit_mm: Some(connect_gap),
            formula: format!(
                "走廊北边 y {:.0} 与房间南边 y {:.0} 之间有 {:.0} mm 间隙，单带模板没有连接几何",
                band.corridor_y.1, band.south_y, connect_gap
            ),
            suggestion:
                "把走廊移到与房间南边相接（corridor[1] = south_y），或提供连接段后再求解；间隙下无法判定门的可达性"
                    .to_string(),
            evidence: json!({
                "rule": "CORRIDOR_NOT_CONNECTED",
                "corridor_edge_y": band.corridor_y.1,
                "band_edge_y": band.south_y,
                "gap_mm": connect_gap,
            }),
        }]));
    }
    if connect_gap < -CONNECT_EPS {
        return Some(Outcome::Infeasible(vec![Issue {
            code: "CORRIDOR_OVERLAPS_BAND",
            refs: vec!["corridor".to_string(), "band".to_string()],
            required_mm: Some(band.south_y),
            available_mm: Some(band.corridor_y.1),
            deficit_mm: Some(-connect_gap),
            formula: format!(
                "走廊北边 y {:.0} 已越过房间南边 y {:.0} 达 {:.0} mm：走廊侵入房间",
                band.corridor_y.1, band.south_y, -connect_gap
            ),
            suggestion: "走廊不得侵入排布带：把 corridor[1] 降到 south_y 或更低后重试".to_string(),
            evidence: json!({
                "rule": "CORRIDOR_OVERLAPS_BAND",
                "corridor_edge_y": band.corridor_y.1,
                "band_edge_y": band.south_y,
                "overlap_mm": -connect_gap,
            }),
        }]));
    }

    // A fixed element inside the band is real occupancy. This template has no
    // room holes, so it refuses rather than passing the column through.
    let band_obstacles: Vec<&Obstacle> = band
        .obstacles
        .iter()
        .filter(|o| {
            o.x1 > band.x0
                && o.x0 < band.x1
                && o.y1 > band.south_y
                && o.y0 < band.south_y + band.depth_mm
        })
        .collect();
    if !band_obstacles.is_empty() {
        let issues = band_obstacles
            .iter()
            .map(|obstacle| {
                let overlap_x =
                    (obstacle.x1.min(band.x1) - obstacle.x0.max(band.x0)).max(0.0);
                let overlap_y = (obstacle
                    .y1
                    .min(band.south_y + band.depth_mm)
                    - obstacle.y0.max(band.south_y))
                .max(0.0);
                let area_m2 = overlap_x * overlap_y / MM2_PER_M2;
                Issue {
                    code: "UNSUPPORTED_BAND_OBSTACLE",
                    refs: vec![obstacle.id.clone()],
                    required_mm: None,
                    available_mm: None,
                    deficit_mm: None,
                    formula: format!(
                        "固定占用 {} 落在排布带内，与带重叠 {:.2} m²",
                        obstacle.id, area_m2
                    ),
                    suggestion:
                        "模板不能表达房内柱洞：换用支持障碍的模板，或把该占用移出排布带后重试"
                            .to_string(),
                    evidence: json!({
                        "obstacle": obstacle.id,
                        "overlap_area_m2": round2(area_m2),
                        "band": [band.x0, band.x1, band.south_y, band.south_y + band.depth_mm],
                    }),
                }
            })
            .collect();
        return Some(Outcome::Unsupported(issues));
    }

    let band_len = band.x1 - band.x0;
    let partitions = demand.partition_mm * demand.rooms.len().saturating_sub(1) as f64;
    let width_of = |r: &RoomReq| -> f64 {
        locks
            .iter()
            .find(|l| l.room_id == r.id)
            .map(|l| l.x1 - l.x0)
            .unwrap_or_else(|| demand.required_room_width(r))
    };
    let required: f64 = demand.rooms.iter().map(width_of).sum::<f64>() + partitions;
    if required > band_len + 1e-6 {
        let parts: Vec<String> = demand
            .rooms
            .iter()
            .map(|r| {
                let w = width_of(r);
                if locks.iter().any(|l| l.room_id == r.id) {
                    format!("{:.0} (locked)", w)
                } else {
                    format!("{:.0}", w)
                }
            })
            .collect();
        return Some(Outcome::Infeasible(vec![Issue {
            code: "BAND_TOO_SHORT",
            refs: std::iter::once("band".to_string())
                .chain(demand.rooms.iter().map(|r| r.id.clone()))
                .collect(),
            required_mm: Some(required),
            available_mm: Some(band_len),
            deficit_mm: Some(required - band_len),
            formula: format!(
                "{} + {} * {:.0} = {:.0}",
                parts.join(" + "),
                demand.rooms.len().saturating_sub(1),
                demand.partition_mm,
                required
            ),
            suggestion: format!(
                "若可用带允许扩展，增加至少 {:.0} mm 后重新校验全部规则",
                required - band_len
            ),
            evidence: json!({
                "rule": "BAND_TOO_SHORT",
                "threshold_mm": required,
                "actual_mm": band_len,
                "deficit_mm": required - band_len,
                "room_required_mm": demand.rooms.iter().map(|r| json!({
                    "id": r.id,
                    "min_width_mm": r.min_width_mm,
                    "door_mm": demand.door_mm,
                    "door_margin_mm": demand.door_margin_mm,
                    "required_mm": demand.required_room_width(r),
                    "locked": locks.iter().any(|l| l.room_id == r.id),
                })).collect::<Vec<_>>(),
                "locked_rooms": locks.iter().map(|l| l.room_id.clone()).collect::<Vec<_>>(),
            }),
        }]));
    }

    // PRD v1.3 / 第五批 P0: the template door leaf zone is `door_mm` deep from
    // the south wall, so the room depth must be able to contain it. Inclusive at
    // the boundary: depth == door_mm leaves the leaf touching the far wall.
    // Placed after the width checks so the older codes keep their precedence.
    if band.depth_mm + 1e-6 < demand.door_mm {
        let deficit = demand.door_mm - band.depth_mm;
        let ids: Vec<String> = demand.rooms.iter().map(|r| r.id.clone()).collect();
        let refs: Vec<String> = ids
            .iter()
            .cloned()
            .chain(std::iter::once("door".to_string()))
            .collect();
        return Some(Outcome::Infeasible(vec![Issue {
            code: "DOOR_OPENING_OUT_OF_ROOM",
            refs,
            required_mm: Some(demand.door_mm),
            available_mm: Some(band.depth_mm),
            deficit_mm: Some(deficit),
            formula: format!(
                "门扇开启区进深 {:.0} mm（门净宽）> 房间进深 {:.0} mm，越界 {:.0} mm（房间 {}）",
                demand.door_mm,
                band.depth_mm,
                deficit,
                ids.join(", ")
            ),
            suggestion:
                "开启区不得越出房间：加深 band.depth_mm、减小 program.door_mm，或改用非满深房间模板后重试"
                    .to_string(),
            evidence: json!({
                "rule": "DOOR_OPENING_OUT_OF_ROOM",
                "side": "north",
                "leaf_depth_mm": demand.door_mm,
                "room_depth_mm": band.depth_mm,
                "deficit_mm": deficit,
                "rooms": ids,
            }),
        }]));
    }

    None
}

/// Solve with geometric locks and a layout budget (PRD §6 D–F).
pub fn solve_locked(demand: &Demand, band: &Band, locks: &[Lock], search: &Search) -> Outcome {
    solve_locked_with_cancel(demand, band, locks, search, None)
}

/// Same solver, optionally watching a cancellation flag. A cancelled search
/// returns `unknown` with `reason: "cancelled"` and the work already done —
/// never a proof and never a half-verified candidate.
pub fn solve_locked_with_cancel(
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
    search: &Search,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Outcome {
    let cancelled = || {
        cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
    };
    if let Some(outcome) = precheck(demand, band, locks) {
        return outcome;
    }

    let corridor = CorridorField::new(band);
    let n = demand.rooms.len();
    let identity: Vec<usize> = (0..n).collect();
    let Some(identity_space) = layout_space(&identity, demand, band, locks) else {
        return Outcome::Unknown {
            explored: 0,
            total: 0,
            reason: "no_layout",
            detail: None,
        };
    };
    // Every order has the same free-slot count and slack, so the full search
    // size is n! × allocations per order. The orders themselves are generated
    // below, after each budget check, never materialised up front.
    let total = factorial(n).saturating_mul(allocation_count(
        identity_space.free_slots.len(),
        identity_space.shares,
    ));

    let budget = search.max_layouts.max(1) as u128;
    let started = std::time::Instant::now();
    let time_limit = search
        .time_limit_ms
        .map(std::time::Duration::from_millis);
    let mut timed_out = false;
    let mut explored: u128 = 0;
    let mut feasible: Vec<Candidate> = Vec::new();
    let mut first_failed: Option<Candidate> = None;
    let mut cancelled_search = false;
    // A door whose access proof was inconclusive (not blocked, not reachable).
    // It forbids turning `no feasible candidate` into an infeasibility claim.
    let mut corridor_unknown: Option<Value> = None;

    let mut order: Vec<usize> = (0..n).collect();
    permute_indices(&mut order, 0, &mut |order| {
        if cancelled() {
            cancelled_search = true;
            return false;
        }
        if let Some(limit) = time_limit {
            if started.elapsed() >= limit {
                timed_out = true;
                return false;
            }
        }
        if explored >= budget {
            return false;
        }
        let Some(space) = layout_space(order, demand, band, locks) else {
            return true;
        };
        let mut stop = false;
        for_each_allocation(
            space.free_slots.len(),
            space.shares,
            &mut |allocation| {
                if cancelled() {
                    cancelled_search = true;
                    stop = true;
                    return false;
                }
                if explored >= budget {
                    stop = true;
                    return false;
                }
                if time_limit.is_some_and(|limit| started.elapsed() >= limit) {
                    timed_out = true;
                    stop = true;
                    return false;
                }
                explored += 1;
                if let Some(candidate) =
                    pack(order, allocation, &space, demand, band, locks, &corridor)
                {
                    if candidate.rooms.iter().all(|r| r.door_reachable) {
                        feasible.push(candidate);
                    } else {
                        // Distinguish "proven blocked" from "no reliable
                        // proof": only the former may support infeasibility.
                        let mut unproven: Option<Value> = None;
                        for room in candidate.rooms.iter().filter(|r| !r.door_reachable) {
                            let (_, _, _, _, _, unknown) =
                                door_stats(room.door_x, band, &corridor, demand);
                            if let Some(detail) = unknown {
                                unproven = Some(json!({
                                    "room": room.id,
                                    "door_center_x": room.door_x,
                                    "detail": detail,
                                }));
                                break;
                            }
                        }
                        if let Some(detail) = unproven {
                            if corridor_unknown.is_none() {
                                corridor_unknown = Some(detail);
                            }
                        } else if first_failed.is_none() {
                            first_failed = Some(candidate);
                        }
                    }
                }
                true
            },
        );
        !stop
    });

    if !feasible.is_empty() {
        // Independent recheck: a candidate is only delivered when the geometry
        // recomputes to the same areas, doors, opening zones and paths. If the
        // verifier and the generator disagree, delivery is blocked with
        // `validation_failed` — never silently downgraded to "infeasible".
        if let Err(failures) = verify_for_delivery(demand, band, locks, &feasible) {
            return Outcome::ValidationFailed(failures);
        }

        // Better first: more preferences met, then keeps the brief's own order.
        feasible.sort_by(|a, b| {
            b.preferences_met
                .cmp(&a.preferences_met)
                .then_with(|| a.order.cmp(&b.order))
        });
        // PRD F4: same topology with a symmetric difference below 5 % of the
        // net area is the same scheme; deliver at most three distinct ones.
        let mut kept: Vec<Candidate> = Vec::new();
        for candidate in feasible {
            if kept.len() == 3 {
                break;
            }
            // Same instance requirements on the same geometry are the same
            // candidate (a same-kind label swap); otherwise the 5 % rule applies.
            if kept.iter().any(|k| {
                equivalent(k, &candidate, demand, locks)
                    || (k.order == candidate.order
                        && same_scheme(k, &candidate, band.depth_mm))
            }) {
                continue;
            }
            kept.push(candidate);
        }
        return Outcome::Feasible(kept);
    }

    if cancelled_search {
        return Outcome::Unknown {
            explored,
            total,
            reason: "cancelled",
            detail: None,
        };
    }

    if timed_out {
        return Outcome::Unknown {
            explored,
            total,
            reason: "timeout",
            detail: None,
        };
    }

    if explored < total {
        return Outcome::Unknown {
            explored,
            total,
            reason: "budget",
            detail: None,
        };
    }

    // No proven-feasible candidate and at least one door access proof was
    // inconclusive: return unknown with precision / obstacle ids instead of
    // claiming infeasibility.
    if let Some(detail) = corridor_unknown {
        return Outcome::Unknown {
            explored,
            total,
            reason: "corridor_unproven",
            detail: Some(detail),
        };
    }

    match first_failed {
        Some(failed) => Outcome::Infeasible(vec![corridor_issue(&failed, explored, total, band)]),
        // Every allocation was rejected before it could be placed, so nothing
        // is disproved — say so instead of claiming infeasibility.
        None => Outcome::Unknown {
            explored,
            total,
            reason: "no_layout",
            detail: None,
        },
    }
}

/// What a slot must satisfy, independent of the room's label.
fn requirement_key(
    demand: &Demand,
    locks: &[Lock],
    id: &str,
) -> (Kind, f64, bool, Option<(f64, f64)>) {
    let req = demand
        .rooms
        .iter()
        .find(|room| room.id == id)
        .expect("candidate rooms come from the program");
    let lock = locks
        .iter()
        .find(|lock| lock.room_id == id)
        .map(|lock| (lock.x0, lock.x1));
    (req.kind, req.min_width_mm, req.prefer_window, lock)
}

/// Same geometry and the same requirement at every slot. A same-kind label
/// swap is equivalent only when both instances carry identical requirements.
fn equivalent(a: &Candidate, b: &Candidate, demand: &Demand, locks: &[Lock]) -> bool {
    if a.rooms.len() != b.rooms.len() {
        return false;
    }
    a.rooms.iter().zip(&b.rooms).all(|(left, right)| {
        (left.x0 - right.x0).abs() < 1e-6
            && (left.x1 - right.x1).abs() < 1e-6
            && requirement_key(demand, locks, &left.id)
                == requirement_key(demand, locks, &right.id)
    })
}

/// Independent recheck from the site's geometry. It never trusts a candidate's
/// own area, reachability or preference count: every number is recomputed and
/// compared, and a disagreement blocks delivery (PRD F4 validation_failed).
fn verify_candidate(
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
    candidate: &Candidate,
    corridor: &CorridorField,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    let depth = band.depth_mm;
    let n = demand.rooms.len();
    let push = |issues: &mut Vec<Issue>,
                code: &'static str,
                id: &str,
                detail: String,
                x0: f64,
                x1: f64| {
        issues.push(Issue {
            code,
            refs: vec![id.to_string()],
            required_mm: None,
            available_mm: None,
            deficit_mm: None,
            formula: detail.clone(),
            suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
            evidence: json!({"room": id, "x0": x0, "x1": x1}),
        });
    };

    if candidate.rooms.len() != n {
        issues.push(Issue {
            code: "ROOM_COUNT_MISMATCH",
            refs: Vec::new(),
            required_mm: None,
            available_mm: None,
            deficit_mm: None,
            formula: format!(
                "候选 {} 间，程序 {} 间",
                candidate.rooms.len(),
                n
            ),
            suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
            evidence: json!({}),
        });
        return issues;
    }

    let mut x = band.x0;
    let mut net = 0.0;
    for (i, room) in candidate.rooms.iter().enumerate() {
        let Some(req) = demand.rooms.iter().find(|req| req.id == room.id) else {
            issues.push(Issue {
                code: "ROOM_UNKNOWN",
                refs: vec![room.id.clone()],
                required_mm: None,
                available_mm: None,
                deficit_mm: None,
                formula: format!("候选房间 {} 不在程序内", room.id),
                suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
                evidence: json!({}),
            });
            continue;
        };
        if (room.x0 - x).abs() > 0.5 {
            push(
                &mut issues,
                "ROOM_GAP_OR_OVERLAP",
                &room.id,
                format!("期望西边 {x:.0} mm，实际 {:.0} mm", room.x0),
                room.x0,
                room.x1,
            );
        }
        if (room.net_width_mm - (room.x1 - room.x0)).abs() > 0.5 {
            push(
                &mut issues,
                "ROOM_WIDTH_MISMATCH",
                &room.id,
                format!(
                    "净宽自报 {:.0} mm，几何 {:.0} mm",
                    room.net_width_mm,
                    room.x1 - room.x0
                ),
                room.x0,
                room.x1,
            );
        }
        let required_width = demand.required_room_width(req);
        if room.net_width_mm + 0.5 < required_width {
            issues.push(Issue {
                code: "ROOM_TOO_NARROW",
                refs: vec![room.id.clone()],
                required_mm: Some(required_width),
                available_mm: Some(room.net_width_mm),
                deficit_mm: Some((required_width - room.net_width_mm).max(0.0)),
                formula: format!(
                    "净宽 {:.0} mm < 最小 {:.0} mm（需求净宽 {:.0}，门 {:.0}+2×{:.0} 边距 = {:.0}）",
                    room.net_width_mm,
                    required_width,
                    req.min_width_mm,
                    demand.door_mm,
                    demand.door_margin_mm,
                    demand.door_required_wall_mm()
                ),
                suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
                evidence: json!({
                    "room": room.id,
                    "rule": "ROOM_TOO_NARROW",
                    "threshold_mm": required_width,
                    "actual_mm": room.net_width_mm,
                }),
            });
        }
        if let Some(lock) = locks.iter().find(|lock| lock.room_id == room.id) {
            if (room.x0 - lock.x0).abs() > 0.5 || (room.x1 - lock.x1).abs() > 0.5 {
                push(
                    &mut issues,
                    "LOCK_MOVED",
                    &room.id,
                    format!(
                        "锁 [{:.0}, {:.0}]，候选 [{:.0}, {:.0}]",
                        lock.x0, lock.x1, room.x0, room.x1
                    ),
                    room.x0,
                    room.x1,
                );
            }
        }
        let expected_area = (room.x1 - room.x0) * depth / MM2_PER_M2;
        if (expected_area - room.net_area_m2).abs() > 0.01 {
            push(
                &mut issues,
                "AREA_MISMATCH",
                &room.id,
                format!(
                    "自报 {:.2} m²，几何 {:.2} m²",
                    room.net_area_m2, expected_area
                ),
                room.x0,
                room.x1,
            );
        }
        let door = room.x0 + (room.x1 - room.x0) / 2.0;
        if (door - room.door_x).abs() > 0.5 {
            push(
                &mut issues,
                "DOOR_MOVED",
                &room.id,
                format!("门位自报 {:.0} mm，几何中位 {door:.0} mm", room.door_x),
                room.x0,
                room.x1,
            );
        }
        // Door segment + side reserves must sit on the room's south wall, and
        // the clear opening must be at least the required passage width.
        let door_mm = demand.door_mm;
        let margin = demand.door_margin_mm.max(0.0);
        let seg0 = room.door_x - door_mm / 2.0;
        let seg1 = room.door_x + door_mm / 2.0;
        let wall0 = room.x0 + margin;
        let wall1 = room.x1 - margin;
        if seg0 < wall0 - 0.5 || seg1 > wall1 + 0.5 {
            let available = (wall1 - wall0).max(0.0);
            let required = demand.door_required_wall_mm();
            issues.push(Issue {
                code: "DOOR_SEGMENT_OUTSIDE_ROOM",
                refs: vec![room.id.clone()],
                required_mm: Some(required),
                available_mm: Some(available),
                deficit_mm: Some((required - available).max(0.0)),
                formula: format!(
                    "门段 [{:.0}, {:.0}] + 两侧预留 {:.0} 需落在可用墙段 [{:.0}, {:.0}] 内",
                    seg0, seg1, margin, wall0, wall1
                ),
                suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
                evidence: json!({
                    "room": room.id,
                    "door_segment": [seg0, seg1],
                    "wall_segment": [wall0, wall1],
                    "door_mm": door_mm,
                    "door_margin_mm": margin,
                }),
            });
        }
        if door_mm + 0.5 < band.clearance_mm {
            issues.push(Issue {
                code: "DOOR_TOO_NARROW",
                refs: vec![room.id.clone(), "door".to_string()],
                required_mm: Some(band.clearance_mm),
                available_mm: Some(door_mm),
                deficit_mm: Some(band.clearance_mm - door_mm),
                formula: format!(
                    "门净开口 {:.0} mm < 通行净宽 {:.0} mm",
                    door_mm, band.clearance_mm
                ),
                suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
                evidence: json!({
                    "room": room.id,
                    "rule": "DOOR_TOO_NARROW",
                    "threshold_mm": band.clearance_mm,
                    "actual_mm": door_mm,
                }),
            });
        }
        // Actual containment (PRD v1.3 / 第五批 P0): the leaf zone is `door_mm`
        // deep from the south wall, so it must stay inside the room. This runs on
        // the candidate geometry itself, so a tampered candidate that skipped
        // `precheck` is still refused here.
        let leaf_top = band.south_y + door_mm;
        let room_top = band.south_y + depth;
        if leaf_top > room_top + 0.5 {
            let overrun = leaf_top - room_top;
            issues.push(Issue {
                code: "DOOR_OPENING_OUT_OF_ROOM",
                refs: vec![room.id.clone(), "door".to_string()],
                required_mm: Some(door_mm),
                available_mm: Some(depth),
                deficit_mm: Some(overrun),
                formula: format!(
                    "门扇开启区 y {:.0}..{:.0} 超出房间 y {:.0}..{:.0}，越界 {:.0} mm",
                    band.south_y, leaf_top, band.south_y, room_top, overrun
                ),
                suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
                evidence: json!({
                    "room": room.id,
                    "side": "north",
                    "leaf_zone": [seg0, band.south_y, seg1, leaf_top],
                    "room_rect": [room.x0, band.south_y, room.x1, room_top],
                    "deficit_mm": overrun,
                }),
            });
        }
        // Fixed obstacles must not intersect the template opening zones.
        for (obstacle, zone_name, zone_rect, obstacle_rect, intersection) in
            opening_zone_hits(band, demand, room.door_x)
        {
            issues.push(Issue {
                code: "DOOR_OPENING_BLOCKED",
                refs: vec![room.id.clone(), obstacle.clone()],
                required_mm: None,
                available_mm: None,
                deficit_mm: None,
                formula: format!(
                    "门 {} 的模板开启区（{zone_name}）与固定障碍 {obstacle} 相交",
                    room.id
                ),
                suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
                evidence: json!({
                    "room": room.id,
                    "obstacle": obstacle,
                    "zone": zone_name,
                    "zone_rect": zone_rect,
                    "obstacle_rect": obstacle_rect,
                    "intersection": intersection,
                }),
            });
        }
        let (reachable, _, _, _, _, _unknown) =
            door_stats(room.door_x, band, corridor, demand);
        if reachable != room.door_reachable {
            push(
                &mut issues,
                "REACHABILITY_MISMATCH",
                &room.id,
                format!(
                    "自报可达 {}, 复核 {}",
                    room.door_reachable, reachable
                ),
                room.x0,
                room.x1,
            );
        }
        if reachable {
            match &room.door_path {
                None => issues.push(Issue {
                    code: "DOOR_PATH_MISSING",
                    refs: vec![room.id.clone()],
                    required_mm: None,
                    available_mm: None,
                    deficit_mm: None,
                    formula: format!("门 {} 复核可达，但候选没有附带通行路径折线", room.id),
                    suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
                    evidence: json!({ "room": room.id }),
                }),
                Some(path) => {
                    if let Err(error) =
                        crate::corridor::verify_path(band, path, room.door_x, band.entry_x)
                    {
                        issues.push(Issue {
                            code: "DOOR_PATH_INVALID",
                            refs: vec![room.id.clone()],
                            required_mm: None,
                            available_mm: None,
                            deficit_mm: None,
                            formula: format!(
                                "门 {} 的路径未通过独立净空/端点核验：{error}",
                                room.id
                            ),
                            suggestion: "保留诊断并按几何重新求解；不得作为可行案交付"
                                .to_string(),
                            evidence: json!({ "room": room.id, "error": error }),
                        });
                    }
                    if let Some(reported) = room.door_path_mm {
                        let computed: f64 = path
                            .windows(2)
                            .map(|w| {
                                ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()
                            })
                            .sum();
                        if (reported - computed).abs() > 1.0 {
                            push(
                                &mut issues,
                                "DOOR_PATH_LENGTH_MISMATCH",
                                &room.id,
                                format!(
                                    "路径长度自报 {:.1} mm，几何 {:.1} mm",
                                    reported, computed
                                ),
                                room.x0,
                                room.x1,
                            );
                        }
                    }
                }
            }
        }
        net += expected_area;
        x = room.x1;
        if i + 1 < n {
            x += demand.partition_mm;
        }
    }
    if (x - band.x1).abs() > 0.5 {
        issues.push(Issue {
            code: "BAND_NOT_CLOSED",
            refs: Vec::new(),
            required_mm: None,
            available_mm: None,
            deficit_mm: None,
            formula: format!("房间链止于 {x:.0} mm，带东边 {:.0} mm", band.x1),
            suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
            evidence: json!({}),
        });
    }
    if (candidate.net_area_m2 - net).abs() > 0.01 {
        issues.push(Issue {
            code: "NET_AREA_MISMATCH",
            refs: Vec::new(),
            required_mm: None,
            available_mm: None,
            deficit_mm: None,
            formula: format!(
                "候选合计 {:.2} m²，几何合计 {:.2} m²",
                candidate.net_area_m2, net
            ),
            suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
            evidence: json!({}),
        });
    }
    let band_area = (band.x1 - band.x0) * depth / MM2_PER_M2;
    let partitions_area = demand.partition_mm * n.saturating_sub(1) as f64 * depth / MM2_PER_M2;
    if (band_area - (net + partitions_area)).abs() > 0.02 {
        issues.push(Issue {
            code: "AREA_BALANCE",
            refs: Vec::new(),
            required_mm: None,
            available_mm: None,
            deficit_mm: None,
            formula: format!(
                "带 {:.2} m² ≠ 净 {:.2} + 墙 {:.2} m²",
                band_area, net, partitions_area
            ),
            suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
            evidence: json!({}),
        });
    }
    let efficiency = if band_area > 0.0 { net / band_area } else { 0.0 };
    if (candidate.efficiency - efficiency).abs() > 1e-3 {
        issues.push(Issue {
            code: "EFFICIENCY_MISMATCH",
            refs: Vec::new(),
            required_mm: None,
            available_mm: None,
            deficit_mm: None,
            formula: format!(
                "候选效率 {:.4}，几何效率 {:.4}",
                candidate.efficiency, efficiency
            ),
            suggestion: "保留诊断并按几何重新求解；不得作为可行案交付".to_string(),
            evidence: json!({}),
        });
    }
    issues
}

/// Re-verify a candidate list exactly as the solver does before delivery.
/// Exporters and tests call this so a candidate that fails the independent
/// geometry check can never be marked as passed through JSON, SVG, DXF or MCP.
pub fn verify_for_delivery(
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
    candidates: &[Candidate],
) -> Result<(), Vec<Issue>> {
    let corridor = CorridorField::new(band);
    let mut failures = Vec::new();
    for candidate in candidates {
        failures.extend(verify_candidate(demand, band, locks, candidate, &corridor));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

/// Independent recheck of one candidate, callable from exporters and tests.
/// Builds a fresh corridor proof from the site geometry; never trusts values
/// carried by the candidate for reachability, areas or doors.
pub fn verify_plan_candidate(
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
    candidate: &Candidate,
) -> Vec<Issue> {
    let corridor = CorridorField::new(band);
    verify_candidate(demand, band, locks, candidate, &corridor)
}

/// PRD F4's "same scheme" rule for this rectangular slice: identical topology
/// (west→east order) and a per-room symmetric difference below 5 % of the net
/// area. Rooms share the band's full depth, so the difference reduces to
/// interval symmetric differences.
fn same_scheme(a: &Candidate, b: &Candidate, depth_mm: f64) -> bool {
    if a.order != b.order || a.rooms.len() != b.rooms.len() {
        return false;
    }
    let mut diff_mm2 = 0.0;
    for (x, y) in a.rooms.iter().zip(&b.rooms) {
        let overlap = (x.x1.min(y.x1) - x.x0.max(y.x0)).max(0.0);
        let sym_mm = (x.x1 - x.x0) + (y.x1 - y.x0) - 2.0 * overlap;
        diff_mm2 += sym_mm * depth_mm;
    }
    diff_mm2 < 0.05 * a.net_area_m2 * MM2_PER_M2
}

fn corridor_issue(failed: &Candidate, explored: u128, total: u128, band: &Band) -> Issue {
    let blocked: Vec<&PlacedRoom> = failed.rooms.iter().filter(|r| !r.door_reachable).collect();
    let doors: Vec<Value> = blocked
        .iter()
        .map(|r| {
            json!({
                "room": r.id,
                "door_center_x": r.door_x,
                "blocked_by": r.blocked_by,
                "straight_distance_mm": round1(r.straight_distance_mm),
                "blocker": r.blocked_by,
            })
        })
        .collect();
    let obstacles: Vec<String> = blocked
        .iter()
        .filter_map(|r| r.blocked_by.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let width_blocked = !blocked.is_empty()
        && blocked
            .iter()
            .all(|r| r.blocked_by.as_deref() == Some("corridor-width"));
    let (required_mm, available_mm, deficit_mm) = if width_blocked {
        let height = band.corridor_y.1 - band.corridor_y.0;
        (
            Some(band.clearance_mm),
            Some(height),
            Some((band.clearance_mm - height).max(0.0)),
        )
    } else {
        (None, None, None)
    };
    Issue {
        code: "CORRIDOR_BLOCKED",
        refs: blocked.iter().map(|r| r.id.clone()).collect(),
        required_mm,
        available_mm,
        deficit_mm,
        formula: format!(
            "corridor y {:.0}..{:.0} with entry x={:.0}; {} of {} doors lose the only access run ({})",
            band.corridor_y.0,
            band.corridor_y.1,
            band.entry_x,
            blocked.len(),
            failed.rooms.len(),
            obstacles.join(", ")
        ),
        suggestion: "在障碍另一侧增加入口，或将障碍移出走廊；不允许借道房间".to_string(),
        evidence: json!({
            "layouts_evaluated": u64::try_from(explored).unwrap_or(u64::MAX),
            "layouts_total": u64::try_from(total).unwrap_or(u64::MAX),
            "exhaustive": true,
            "candidate_order": failed.order,
            "blocked_doors": doors,
        }),
    }
}

/// The PRD §6 case: 12000 × 6000 band, north window x 0…3900, south corridor,
/// three full-depth rooms and two 100 mm partitions.
pub fn prd_case(min_widths: (f64, f64, f64)) -> (Demand, Band) {
    let demand = Demand {
        rooms: vec![
            RoomReq {
                id: "P".into(),
                kind: Kind::Program,
                min_width_mm: min_widths.0,
                prefer_window: true,
            },
            RoomReq {
                id: "D1".into(),
                kind: Kind::Discussion,
                min_width_mm: min_widths.1,
                prefer_window: false,
            },
            RoomReq {
                id: "D2".into(),
                kind: Kind::Discussion,
                min_width_mm: min_widths.2,
                prefer_window: false,
            },
        ],
        partition_mm: 100.0,
        door_mm: 1000.0,
        door_margin_mm: 0.0,
        step_mm: 100.0,
    };
    let band = Band {
        x0: 0.0,
        x1: 12_000.0,
        south_y: 0.0,
        depth_mm: 6_000.0,
        clearance_mm: 800.0,
        window: vec![(0.0, 3_900.0)],
        corridor_y: (-2_000.0, 0.0),
        entry_x: 0.0,
        obstacles: Vec::new(),
    };
    (demand, band)
}

/// JSON in the shape the PRD's tool contract expects (§5 example).
pub fn outcome_json(
    outcome: &Outcome,
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
    search: &Search,
) -> Value {
    let mut v = json!({
        "schema_version": "1.0",
        "scope": "single_band_full_depth",
        "band": {
            "x0": band.x0, "x1": band.x1, "south_y": band.south_y,
            "depth_mm": band.depth_mm, "clearance_mm": band.clearance_mm,
            "window": window_json(&band.window),
            "corridor_y": [band.corridor_y.0, band.corridor_y.1],
            "entry_x": band.entry_x,
            "obstacles": band.obstacles.iter().map(|o| json!({
                "id": o.id, "x0": o.x0, "x1": o.x1, "y0": o.y0, "y1": o.y1,
            })).collect::<Vec<_>>(),
        },
        "demand": {
            "rooms": demand.rooms.iter().map(|r| json!({
                "id": r.id,
                "kind": r.kind.label(),
                "min_width_mm": r.min_width_mm,
                "prefer_window": r.prefer_window,
            })).collect::<Vec<_>>(),
            "partition_mm": demand.partition_mm,
            "door_mm": demand.door_mm,
            "door_margin_mm": demand.door_margin_mm,
            "door_required_wall_mm": demand.door_required_wall_mm(),
            "door_basis": "effective_clear_opening",
            "step_mm": demand.step_mm,
            "min_band_width_mm": demand.band_min_width(),
        },
        "locks": locks.iter().map(|l| json!({
            "lock_id": format!("lock:{}", l.room_id),
            "room": l.room_id,
            "x0": l.x0, "x1": l.x1,
            "width_mm": l.x1 - l.x0,
        })).collect::<Vec<_>>(),
        "search": {
            "max_layouts": search.max_layouts,
            "time_limit_ms": search.time_limit_ms,
        },
    });

    match outcome {
        Outcome::Feasible(candidates) => {
            let list: Vec<Value> = candidates.iter().map(candidate_json).collect();
            v["status"] = json!("feasible");
            v["candidates"] = json!(list);
            v["issues"] = json!([]);
        }
        Outcome::Infeasible(issues)
        | Outcome::Unsupported(issues)
        | Outcome::ValidationFailed(issues) => {
            let list: Vec<Value> = issues
                .iter()
                .map(|i| {
                    json!({
                        "code": i.code,
                        "refs": i.refs,
                        "required_mm": i.required_mm,
                        "available_mm": i.available_mm,
                        "deficit_mm": i.deficit_mm,
                        "formula": i.formula,
                        "suggestion": i.suggestion,
                        "evidence": i.evidence,
                    })
                })
                .collect();
            v["status"] = json!(outcome.status());
            v["candidates"] = json!([]);
            v["issues"] = json!(list);
        }
        Outcome::Unknown {
            explored,
            total,
            reason,
            detail,
        } => {
            v["status"] = json!("unknown");
            v["candidates"] = json!([]);
            v["issues"] = json!([]);
            let mut progress = json!({
                "layouts_evaluated": u64::try_from(*explored).unwrap_or(u64::MAX),
                "layouts_total": u64::try_from(*total).unwrap_or(u64::MAX),
                "reason": reason,
            });
            if let Some(detail) = detail {
                progress["detail"] = detail.clone();
            }
            v["progress"] = progress;
        }
    }
    v
}

fn candidate_json(c: &Candidate) -> Value {
    let rooms: Vec<Value> = c
        .rooms
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "kind": r.kind.label(),
                "x0": r.x0, "x1": r.x1,
                "net_width_mm": r.net_width_mm,
                "net_area_m2": round2(r.net_area_m2),
                "window_mm": r.window_mm,
                "door": {
                    "center_x": r.door_x,
                    "reachable": r.door_reachable,
                    "blocked_by": r.blocked_by,
                    "straight_distance_mm": round1(r.straight_distance_mm),
                    "path_mm": r.door_path_mm.map(round1),
                    "path": r.door_path,
                },
            })
        })
        .collect();
    json!({
        "order": c.order,
        "rooms": rooms,
        "net_area_m2": round2(c.net_area_m2),
        "partition_area_m2": round2(c.partition_area_m2),
        "efficiency": round4(c.efficiency),
        "preferences": { "met": c.preferences_met, "total": c.preferences_total },
    })
}

/// Serialise window segments: null when empty, `[a, b]` for one segment, a
/// list of `[a, b]` pairs for several (union, already merged).
pub fn window_json(segments: &[(f64, f64)]) -> Value {
    match segments.len() {
        0 => Value::Null,
        1 => json!([segments[0].0, segments[0].1]),
        _ => json!(segments
            .iter()
            .map(|(a, b)| json!([a, b]))
            .collect::<Vec<_>>()),
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths(c: &Candidate) -> Vec<f64> {
        c.rooms.iter().map(|r| r.net_width_mm).collect()
    }

    fn case_a() -> Candidate {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!("A must be feasible");
        };
        candidates
            .into_iter()
            .find(|c| c.order == vec!["P", "D1", "D2"])
            .expect("A is the PDD candidate")
    }

    fn corridor_obstacle() -> Obstacle {
        Obstacle {
            id: "obs-corridor".into(),
            x0: 5000.0,
            x1: 5100.0,
            y0: -2000.0,
            y1: 0.0,
        }
    }

    /// PRD §6 case A: P, D1, D2 west→east, 4000 / 3900 / 3900.
    #[test]
    fn case_a_matches_the_prd_numbers() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!("A must be feasible");
        };
        let a = &candidates[0];
        assert_eq!(a.order, vec!["P", "D1", "D2"], "best candidate is A");
        assert_eq!(widths(a), vec![4000.0, 3900.0, 3900.0]);
        assert_eq!(a.net_area_m2, 70.8);
        assert_eq!(a.partition_area_m2, 1.2);
        assert!((a.efficiency - 0.9833).abs() < 0.0001, "{}", a.efficiency);
        assert_eq!(a.rooms[0].window_mm, 3900.0, "P sits on the window");
        assert_eq!(a.rooms[0].net_area_m2, 24.0);
        assert_eq!(a.rooms[1].net_area_m2, 23.4);
        assert_eq!(a.rooms[2].net_area_m2, 23.4);
        assert!(a.rooms.iter().all(|r| r.door_reachable));
    }

    /// Case B: D1, P, D2 — same totals, P loses the window.
    #[test]
    fn case_b_keeps_totals_and_loses_the_window() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!("B must be feasible");
        };
        let b = candidates
            .iter()
            .find(|c| c.order == vec!["D1", "P", "D2"])
            .expect("B is a candidate");
        assert_eq!(b.net_area_m2, 70.8);
        let p = b.rooms.iter().find(|r| r.id == "P").unwrap();
        assert_eq!(p.window_mm, 0.0, "P no longer touches the window");
        assert_eq!(candidates[0].order, vec!["P", "D1", "D2"], "A ranks first");
    }

    /// Only three kind orders exist; swapping D1/D2 is not a new candidate.
    #[test]
    fn same_kind_swaps_are_not_new_candidates() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!()
        };
        assert_eq!(candidates.len(), 3, "PDD, DPD, DDP");
    }

    /// Same kind, different minimum width: the two instances are not
    /// interchangeable, so both orders stay.
    #[test]
    fn same_kind_rooms_with_different_widths_are_not_merged() {
        let (mut demand, band) = prd_case((4000.0, 3500.0, 4300.0));
        assert_eq!(demand.rooms[1].kind, demand.rooms[2].kind);
        demand.rooms[1].min_width_mm = 3500.0;
        demand.rooms[2].min_width_mm = 4300.0;
        // Freeze P west so only the two P-first orders can pass; the exact fit
        // leaves no allocation variants to crowd them out.
        let a = case_a();
        let lock = Lock::from_candidate(&a, "P").unwrap();
        let Outcome::Feasible(candidates) =
            solve_locked(&demand, &band, std::slice::from_ref(&lock), &Search::default())
        else {
            panic!("the instance fits");
        };
        let orders: Vec<&Vec<String>> = candidates.iter().map(|c| &c.order).collect();
        assert!(
            orders.iter().any(|o| o.as_slice() == ["P", "D1", "D2"]),
            "{orders:?}"
        );
        assert!(
            orders.iter().any(|o| o.as_slice() == ["P", "D2", "D1"]),
            "{orders:?}"
        );
    }

    /// Same kind and width but a different window preference: still distinct
    /// instances, so the label swap is not collapsed.
    #[test]
    fn same_kind_rooms_with_different_window_preferences_are_not_merged() {
        let (mut demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        demand.rooms[1].prefer_window = true;
        demand.rooms[2].prefer_window = false;
        let a = case_a();
        let lock = Lock::from_candidate(&a, "P").unwrap();
        let Outcome::Feasible(candidates) =
            solve_locked(&demand, &band, std::slice::from_ref(&lock), &Search::default())
        else {
            panic!("the instance fits");
        };
        assert!(
            candidates
                .iter()
                .any(|c| c.order.as_slice() == ["P", "D1", "D2"]),
            "{:?}",
            candidates.iter().map(|c| &c.order).collect::<Vec<_>>()
        );
        assert!(
            candidates
                .iter()
                .any(|c| c.order.as_slice() == ["P", "D2", "D1"]),
            "{:?}",
            candidates.iter().map(|c| &c.order).collect::<Vec<_>>()
        );
    }

    /// Two locks for the same room with different spans are refused by name,
    /// not resolved by silently taking the first one.
    #[test]
    fn duplicate_conflicting_locks_are_refused() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let a = case_a();
        let first = Lock::from_candidate(&a, "P").unwrap();
        let second = Lock {
            room_id: "P".into(),
            x0: first.x0 + 100.0,
            x1: first.x1 + 100.0,
        };
        let Outcome::Infeasible(issues) = solve_locked(
            &demand,
            &band,
            &[first, second],
            &Search::default(),
        ) else {
            panic!("conflicting duplicate locks must be refused");
        };
        assert_eq!(issues[0].code, "LOCK_CONFLICT");
        assert_eq!(issues[0].refs[0], "lock:P");
        assert!(issues[0].formula.contains("locked twice"));
    }

    /// Case C: three 4000 mm rooms need 12200 in a 12000 band.
    #[test]
    fn case_c_explains_the_shortfall() {
        let (demand, band) = prd_case((4000.0, 4000.0, 4000.0));
        let Outcome::Infeasible(issues) = solve(&demand, &band) else {
            panic!("C must be infeasible");
        };
        let issue = &issues[0];
        assert_eq!(issue.code, "BAND_TOO_SHORT");
        assert_eq!(issue.required_mm, Some(12_200.0));
        assert_eq!(issue.available_mm, Some(12_000.0));
        assert_eq!(issue.deficit_mm, Some(200.0));
        assert!(issue.formula.contains("12200"));
    }

    /// Case D: locking A's P leaves exactly one candidate — the numbering swap
    /// of D1/D2 moves no wall.
    #[test]
    fn case_d_lock_keeps_a_and_collapses_the_numbering_swap() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let a = case_a();
        let lock = Lock::from_candidate(&a, "P").expect("P is in A");

        let locked = solve_locked(
            &demand,
            &band,
            std::slice::from_ref(&lock),
            &Search::default(),
        );
        let Outcome::Feasible(candidates) = locked else {
            panic!("locking P must keep A feasible");
        };
        assert_eq!(candidates.len(), 1, "D1/D2 swap is not a new candidate");
        assert_eq!(candidates[0], a, "locked walls and doors are identical to A");
    }

    /// Case D, second half: enlarging locked P is a lock conflict, names the
    /// lock, and leaves A exactly reproducible.
    #[test]
    fn case_d_lock_conflict_names_the_lock_and_restores_a() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let a = case_a();
        let lock = Lock::from_candidate(&a, "P").unwrap();

        let mut raised = demand.clone();
        raised.rooms[0].min_width_mm = 4400.0;
        let outcome = solve_locked(
            &raised,
            &band,
            std::slice::from_ref(&lock),
            &Search::default(),
        );
        let Outcome::Infeasible(issues) = outcome else {
            panic!("enlarging a locked room must conflict");
        };
        let issue = &issues[0];
        assert_eq!(issue.code, "LOCK_CONFLICT");
        assert!(issue.refs.iter().any(|r| r == "lock:P"), "{:?}", issue.refs);
        assert_eq!(issue.required_mm, Some(4400.0));
        assert_eq!(issue.available_mm, Some(4000.0));
        assert_eq!(issue.deficit_mm, Some(400.0));
        assert_eq!(issue.evidence["lock_id"], "lock:P");

        // The refused request changed nothing: A comes back bit-for-bit.
        let Outcome::Feasible(again) = solve(&demand, &band) else {
            panic!("A must still be feasible");
        };
        assert_eq!(
            again.iter().find(|c| c.order == a.order).unwrap(),
            &a,
            "A is fully restored"
        );
    }

    /// Case E: an obstacle across the corridor makes D1 and D2 unreachable,
    /// while their straight-line distances stay finite.
    #[test]
    fn case_e_obstacle_cuts_access_not_the_tape_measure() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![corridor_obstacle()];

        let Outcome::Infeasible(issues) = solve(&demand, &band) else {
            panic!("entry access is a hard rule; A must not be delivered");
        };
        let issue = &issues[0];
        assert_eq!(issue.code, "CORRIDOR_BLOCKED");
        assert!(issue.refs.contains(&"D1".to_string()));
        assert!(issue.refs.contains(&"D2".to_string()));

        let doors = issue.evidence["blocked_doors"].as_array().unwrap();
        assert_eq!(doors.len(), 2);
        for door in doors {
            assert_eq!(door["blocked_by"], "obs-corridor");
            assert!(
                door["straight_distance_mm"].as_f64().unwrap() > 0.0,
                "straight-line distance is still finite"
            );
        }
        assert_eq!(issue.evidence["exhaustive"], true);
        assert_eq!(issue.evidence["layouts_evaluated"], 6);
    }

    /// Case F: the same drawing with a one-layout budget is `unknown`, not an
    /// infeasibility proof, and the program is left intact.
    #[test]
    fn case_f_budget_returns_unknown_without_a_proof() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![corridor_obstacle()];

        let outcome = solve_locked(
            &demand,
            &band,
            &[],
            &Search {
                max_layouts: 1,
                time_limit_ms: None,
            },
        );
        let Outcome::Unknown {
            explored,
            total,
            reason,
            ..
        } = outcome
        else {
            panic!("a one-layout budget cannot finish this search");
        };
        assert_eq!(explored, 1);
        assert_eq!(total, 6, "3 rooms have 6 instance orders");
        assert_eq!(reason, "budget");
        assert_eq!(demand.rooms.len(), 3, "requirements are not trimmed");
    }

    /// The verifier recomputes everything; tampered numbers and moved walls
    /// are caught instead of being trusted.
    #[test]
    fn verifier_rejects_tampered_candidates() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!();
        };
        let field = CorridorField::new(&band);
        assert!(verify_candidate(&demand, &band, &[], &candidates[0], &field).is_empty());

        let mut tampered = candidates[0].clone();
        tampered.net_area_m2 += 1.0;
        assert!(verify_candidate(&demand, &band, &[], &tampered, &field)
            .iter()
            .any(|issue| issue.code == "NET_AREA_MISMATCH"));

        let mut tampered = candidates[0].clone();
        tampered.rooms[0].door_reachable = !tampered.rooms[0].door_reachable;
        assert!(verify_candidate(&demand, &band, &[], &tampered, &field)
            .iter()
            .any(|issue| issue.code == "REACHABILITY_MISMATCH"));

        let mut tampered = candidates[0].clone();
        tampered.rooms[1].x0 += 50.0;
        tampered.rooms[1].x1 += 50.0;
        assert!(verify_candidate(&demand, &band, &[], &tampered, &field)
            .iter()
            .any(|issue| issue.code == "ROOM_GAP_OR_OVERLAP"));

        let lock = Lock {
            room_id: candidates[0].rooms[0].id.clone(),
            x0: candidates[0].rooms[0].x0,
            x1: candidates[0].rooms[0].x1,
        };
        let mut tampered = candidates[0].clone();
        tampered.rooms[0].x0 += 100.0;
        tampered.rooms[0].x1 += 100.0;
        assert!(verify_candidate(&demand, &band, &[lock], &tampered, &field)
            .iter()
            .any(|issue| issue.code == "LOCK_MOVED"));
    }

    /// A band obstacle is unsupported, not ignored.
    #[test]
    fn a_band_obstacle_is_unsupported_not_ignored() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![Obstacle {
            id: "column".into(),
            x0: 5000.0,
            x1: 5300.0,
            y0: 1000.0,
            y1: 4000.0,
        }];
        let Outcome::Unsupported(issues) = solve(&demand, &band) else {
            panic!("a band column cannot pass this template");
        };
        assert_eq!(issues[0].refs, vec!["column".to_string()]);
        assert!(issues[0].evidence["overlap_area_m2"].as_f64().unwrap() > 0.0);
    }

    /// Overlapping fixed occupancy is clipped to the band, and every obstacle
    /// keeps its own id so a repair can name the right one.
    #[test]
    fn overlapping_band_obstacles_are_clipped_and_all_reported() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![
            Obstacle {
                id: "c1".into(),
                x0: -500.0,
                x1: 800.0,
                y0: 1000.0,
                y1: 2000.0,
            },
            Obstacle {
                id: "c2".into(),
                x0: 400.0,
                x1: 1200.0,
                y0: 1500.0,
                y1: 2500.0,
            },
        ];
        let Outcome::Unsupported(issues) = solve(&demand, &band) else {
            panic!("fixed occupancy inside the band cannot pass this template");
        };
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].refs, vec!["c1".to_string()]);
        assert_eq!(issues[1].refs, vec!["c2".to_string()]);
        // Both are clipped at the west band edge, not measured in full.
        assert!((issues[0].evidence["overlap_area_m2"].as_f64().unwrap() - 0.80).abs() < 1e-9);
        assert!((issues[1].evidence["overlap_area_m2"].as_f64().unwrap() - 0.80).abs() < 1e-9);
    }

    /// An obstacle flush with the band edge is still occupancy; the strict
    /// overlap comparisons must not let it slip through.
    #[test]
    fn a_band_obstacle_flush_with_the_edge_is_occupied() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![Obstacle {
            id: "edge".into(),
            x0: band.x0,
            x1: band.x0 + 100.0,
            y0: band.south_y,
            y1: band.south_y + 100.0,
        }];
        let Outcome::Unsupported(issues) = solve(&demand, &band) else {
            panic!("an edge-flush obstacle is still inside the band");
        };
        assert_eq!(issues[0].refs, vec!["edge".to_string()]);
    }

    /// A column in front of one door blocks that door, not the whole corridor.
    #[test]
    fn a_column_in_front_of_a_door_blocks_that_door_only() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![Obstacle {
            id: "door-column".into(),
            x0: 1950.0,
            x1: 2050.0,
            y0: -700.0,
            y1: -300.0,
        }];
        let Outcome::Infeasible(issues) = solve(&demand, &band) else {
            panic!("the door in front of the column cannot be reached");
        };
        let issue = issues
            .iter()
            .find(|i| i.code == "CORRIDOR_BLOCKED")
            .expect("access failure names the corridor");
        let blocked = issue.evidence["blocked_doors"].as_array().unwrap();
        assert!(!blocked.is_empty());
        for door in blocked {
            assert_eq!(door["blocked_by"], "door-column");
        }
        assert!(issue.formula.contains("door-column"));
    }

    /// A gap narrower than the passage width is not a passage; widening the
    /// same gap past 800 mm reopens it.
    #[test]
    fn a_narrow_gap_is_not_a_passage_until_it_is_wide_enough() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let north = Obstacle {
            id: "gap-north".into(),
            x0: 7000.0,
            x1: 8000.0,
            y0: -800.0,
            y1: 0.0,
        };
        let mut narrow = band.clone();
        narrow.obstacles = vec![
            north.clone(),
            Obstacle {
                id: "gap-south".into(),
                x0: 7000.0,
                x1: 8000.0,
                y0: -2000.0,
                y1: -1500.0,
            },
        ];
        assert!(
            matches!(
                solve_locked(&demand, &narrow, &[], &Search::default()),
                Outcome::Infeasible(_)
            ),
            "a 700 mm gap cannot carry an 800 mm passage"
        );

        let mut wide = band.clone();
        wide.obstacles = vec![
            north,
            Obstacle {
                id: "gap-south".into(),
                x0: 7000.0,
                x1: 8000.0,
                y0: -2000.0,
                y1: -1800.0,
            },
        ];
        let outcome = solve_locked(&demand, &wide, &[], &Search::default());
        assert!(
            matches!(outcome, Outcome::Feasible(_)),
            "a 1000 mm gap leaves a 200 mm free band after clearance: {outcome:?}"
        );
    }

    /// An obstacle over the entry point leaves the field unvisited; every door
    /// must report it instead of claiming access.
    #[test]
    fn an_obstacle_over_the_entry_leaves_no_passage() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![Obstacle {
            id: "entry-column".into(),
            x0: -100.0,
            x1: 900.0,
            y0: -1400.0,
            y1: -600.0,
        }];
        let Outcome::Infeasible(issues) = solve_locked(&demand, &band, &[], &Search::default())
        else {
            panic!("an occupied entry cannot reach any door");
        };
        let issue = issues
            .iter()
            .find(|i| i.code == "CORRIDOR_BLOCKED")
            .expect("access failure names the corridor");
        let blocked = issue.evidence["blocked_doors"].as_array().unwrap();
        assert!(!blocked.is_empty());
        for door in blocked {
            assert_eq!(door["blocked_by"], "entry-column");
        }
    }

    /// Two staggered obstacles are each bypassable alone, but their union
    /// leaves no 800 mm path.
    #[test]
    fn staggered_obstacles_can_block_together() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let east = Obstacle {
            id: "stagger-a".into(),
            x0: 4000.0,
            x1: 4600.0,
            y0: -700.0,
            y1: 0.0,
        };
        let south = Obstacle {
            id: "stagger-b".into(),
            x0: 4400.0,
            x1: 5000.0,
            y0: -2000.0,
            y1: -1300.0,
        };

        let mut only_a = band.clone();
        only_a.obstacles = vec![east.clone()];
        assert!(matches!(
            solve_locked(&demand, &only_a, &[], &Search::default()),
            Outcome::Feasible(_)
        ));

        let mut only_b = band.clone();
        only_b.obstacles = vec![south.clone()];
        assert!(matches!(
            solve_locked(&demand, &only_b, &[], &Search::default()),
            Outcome::Feasible(_)
        ));

        let mut both = band.clone();
        both.obstacles = vec![east, south];
        let Outcome::Infeasible(issues) = solve_locked(&demand, &both, &[], &Search::default())
        else {
            panic!("staggered obstacles overlap into a full-height barrier");
        };
        let issue = issues.iter().find(|i| i.code == "CORRIDOR_BLOCKED").unwrap();
        let blocked = issue.evidence["blocked_doors"].as_array().unwrap();
        assert!(!blocked.is_empty());
        for door in blocked {
            let id = door["blocked_by"].as_str().unwrap();
            assert!(
                id == "stagger-a" || id == "stagger-b",
                "unexpected blocker {id}"
            );
        }
    }

    /// A wall-clock limit returns `unknown` with progress, never a proof.
    #[test]
    fn a_wall_clock_limit_returns_unknown_not_a_proof() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let outcome = solve_locked(
            &demand,
            &band,
            &[],
            &Search {
                max_layouts: 10_000,
                time_limit_ms: Some(0),
            },
        );
        let Outcome::Unknown {
            explored,
            total,
            reason,
            ..
        } = outcome
        else {
            panic!("a zero-time search cannot finish");
        };
        assert_eq!(explored, 0);
        assert_eq!(reason, "timeout");
        assert!(total > 0);
    }

    #[test]
    fn a_cancelled_search_returns_unknown_without_a_proof() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let outcome = solve_locked_with_cancel(
            &demand,
            &band,
            &[],
            &Search::default(),
            Some(&cancel),
        );
        let Outcome::Unknown {
            explored,
            total,
            reason,
            ..
        } = outcome
        else {
            panic!("a cancelled search cannot claim a result");
        };
        assert_eq!(explored, 0);
        assert_eq!(reason, "cancelled");
        assert!(total > 0);
    }

    fn permute_indices<F: FnMut(&[usize])>(perm: &mut [usize], k: usize, f: &mut F) {
        if k == perm.len() {
            f(perm);
            return;
        }
        for i in k..perm.len() {
            perm.swap(k, i);
            permute_indices(perm, k + 1, f);
            perm.swap(k, i);
        }
    }

    /// The entry's continuous corridor run, computed here independently of the
    /// solver's interval merging.
    fn entry_run(band: &Band) -> (f64, f64) {
        let mut west = band.x0;
        let mut east = band.x1;
        for o in &band.obstacles {
            if o.y1 <= band.corridor_y.0 || o.y0 >= band.corridor_y.1 || o.x1 <= o.x0 {
                continue;
            }
            if o.x1 <= band.entry_x && o.x1 > west {
                west = o.x1;
            } else if o.x0 >= band.entry_x && o.x0 < east {
                east = o.x0;
            }
        }
        (west, east)
    }

    /// Independent exhaustive enumeration: every room permutation × every
    /// step-grid allocation, checked against the hard access rule.
    fn brute_force_feasible(demand: &Demand, band: &Band) -> Vec<Vec<(f64, f64)>> {
        let n = demand.rooms.len();
        if n == 0 {
            return Vec::new();
        }
        let partitions = demand.partition_mm * n.saturating_sub(1) as f64;
        let mins: f64 = demand.rooms.iter().map(|r| r.min_width_mm).sum();
        let slack = (band.x1 - band.x0) - partitions - mins;
        if slack < -1e-6 {
            return Vec::new();
        }
        let step = demand.step_mm.max(1.0);
        let shares = (slack / step).floor() as usize;
        let remainder = slack - shares as f64 * step;
        let (west, east) = entry_run(band);
        let half = demand.door_mm / 2.0;
        let corridor_south = band.corridor_y.1 <= 0.0;

        let mut out = Vec::new();
        let mut perm: Vec<usize> = (0..n).collect();
        permute_indices(&mut perm, 0, &mut |perm| {
            for_each_allocation(n, shares, &mut |alloc| {
                let mut x = band.x0;
                let mut rooms: Vec<(f64, f64)> = Vec::with_capacity(n);
                for (slot, &index) in perm.iter().enumerate() {
                    let req = &demand.rooms[index];
                    let mut w = req.min_width_mm + alloc[slot] as f64 * step;
                    if slot + 1 == n {
                        w += remainder;
                    }
                    let door = x + w / 2.0;
                    if !(corridor_south
                        && door - half >= west - 1e-6
                        && door + half <= east + 1e-6)
                    {
                        return true; // hard rule fails
                    }
                    rooms.push((x, x + w));
                    x += w;
                    if slot + 1 < n {
                        x += demand.partition_mm;
                    }
                }
                if (x - band.x1).abs() <= 1e-6 {
                    out.push(rooms);
                }
                true
            });
        });
        out
    }

    /// PRD G2 exit: a small instance's answer agrees with exhaustive search.
    #[test]
    fn solver_matches_exhaustive_search_on_small_instances() {
        // Three rooms with slack; an obstacle near the east end cuts some
        // allocations, so feasibility is a search result, not a bound.
        let (demand, mut band) = prd_case((2000.0, 2000.0, 2000.0));
        band.obstacles = vec![Obstacle {
            id: "obs-east".into(),
            x0: 10_000.0,
            x1: 10_100.0,
            y0: -2000.0,
            y1: 0.0,
        }];
        let brute = brute_force_feasible(&demand, &band);
        assert!(!brute.is_empty(), "the instance has feasible layouts");

        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!("solver must agree with the exhaustive search");
        };
        for candidate in &candidates {
            let found = brute.iter().any(|rooms| {
                candidate
                    .rooms
                    .iter()
                    .zip(rooms)
                    .all(|(placed, (x0, x1))| placed.x0 == *x0 && placed.x1 == *x1)
            });
            assert!(
                found,
                "solver candidate {} is not in the exhaustive set",
                candidate.order.join(" ")
            );
        }

        // With the comfort obstacle across the corridor no layout keeps entry
        // access, and the solver says so.
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![corridor_obstacle()];
        assert!(brute_force_feasible(&demand, &band).is_empty());
        assert!(matches!(solve(&demand, &band), Outcome::Infeasible(_)));
    }


    // ── 第三批 T1/T2 回归 ─────────────────────────────────────────────────

    fn fixture_demand() -> (Demand, Band) {
        prd_case((4000.0, 3900.0, 3900.0))
    }

    #[test]
    fn door_clear_opening_must_cover_the_passage_width() {
        let (mut demand, band) = fixture_demand();
        demand.door_mm = 600.0;
        let Outcome::Infeasible(issues) = solve(&demand, &band) else {
            panic!("door-600 must be infeasible: 600 mm clear opening < 800 mm passage");
        };
        let issue = &issues[0];
        assert_eq!(issue.code, "DOOR_TOO_NARROW");
        assert_eq!(issue.required_mm, Some(800.0));
        assert_eq!(issue.available_mm, Some(600.0));
        assert_eq!(issue.deficit_mm, Some(200.0));
        assert_eq!(issue.evidence["rule"], "DOOR_TOO_NARROW");
        assert_eq!(issue.evidence["threshold_mm"], 800.0);
        assert_eq!(issue.evidence["actual_mm"], 600.0);
        assert_eq!(issue.evidence["deficit_mm"], 200.0);
        let rooms: Vec<&str> = issue
            .evidence["room_ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(rooms, vec!["P", "D1", "D2"]);
    }

    #[test]
    fn door_2000_needs_door_plus_partition_and_reports_deficit() {
        let (mut demand, band) = fixture_demand();
        // 3100 band, two rooms, 100 partition: each door needs 2000 → 4100.
        let band = Band {
            x0: 0.0,
            x1: 3100.0,
            ..band
        };
        demand.rooms.truncate(2);
        for room in &mut demand.rooms {
            room.min_width_mm = 1200.0;
        }
        demand.door_mm = 2000.0;
        let Outcome::Infeasible(issues) = solve(&demand, &band) else {
            panic!("two 2000 mm doors + 100 wall need 4100 mm, band is 3100");
        };
        let issue = &issues[0];
        assert_eq!(issue.code, "BAND_TOO_SHORT");
        assert_eq!(issue.required_mm, Some(4100.0));
        assert_eq!(issue.available_mm, Some(3100.0));
        assert_eq!(issue.deficit_mm, Some(1000.0));
        let reqs = issue.evidence["room_required_mm"].as_array().unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0]["required_mm"], 2000.0);
        assert_eq!(reqs[1]["required_mm"], 2000.0);
    }

    #[test]
    fn door_margin_is_separate_from_clear_opening_and_adds_to_room_width() {
        let demand = Demand {
            rooms: vec![
                RoomReq {
                    id: "A".into(),
                    kind: Kind::Discussion,
                    min_width_mm: 1000.0,
                    prefer_window: false,
                },
                RoomReq {
                    id: "B".into(),
                    kind: Kind::Discussion,
                    min_width_mm: 1000.0,
                    prefer_window: false,
                },
            ],
            partition_mm: 100.0,
            door_mm: 1200.0,
            door_margin_mm: 50.0,
            step_mm: 50.0,
        };
        // Per room: max(1000, 1200 + 2×50) = 1300 → 2700 total.
        assert_eq!(demand.door_required_wall_mm(), 1300.0);
        assert_eq!(demand.band_min_width(), 2700.0);

        let base = Band {
            x0: 0.0,
            x1: 2700.0,
            south_y: 0.0,
            depth_mm: 1900.0,
            clearance_mm: 800.0,
            window: vec![],
            corridor_y: (-1200.0, 0.0),
            entry_x: 0.0,
            obstacles: vec![],
        };
        let Outcome::Feasible(candidates) = solve(&demand, &base) else {
            panic!("exact fit 1300+100+1300 must solve");
        };
        let first = &candidates[0];
        assert_eq!(widths(first), vec![1300.0, 1300.0]);
        // Door segment + reserve [margin, width-margin] exactly equals the wall.
        assert_eq!(first.rooms[0].door_x - 600.0, first.rooms[0].x0 + 50.0);
        assert_eq!(first.rooms[0].door_x + 600.0, first.rooms[0].x1 - 50.0);
        assert!(verify_plan_candidate(&demand, &base, &[], first).is_empty());

        // One millimetre short: the door plus margins is the binding lower bound.
        let short = Band {
            x1: 2699.0,
            ..base.clone()
        };
        let Outcome::Infeasible(issues) = solve(&demand, &short) else {
            panic!("2699 cannot hold two 1300 rooms + 100 wall");
        };
        assert_eq!(issues[0].code, "BAND_TOO_SHORT");
        assert_eq!(issues[0].required_mm, Some(2700.0));
        assert_eq!(issues[0].deficit_mm, Some(1.0));
    }

    #[test]
    fn verifier_catches_tampered_door_center_segment_and_path() {
        let (demand, band) = fixture_demand();
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!();
        };
        let good = &candidates[0];
        assert!(verify_plan_candidate(&demand, &band, &[], good).is_empty());

        let mut tampered = good.clone();
        tampered.rooms[0].door_x += 300.0;
        let issues = verify_plan_candidate(&demand, &band, &[], &tampered);
        assert!(issues.iter().any(|i| i.code == "DOOR_MOVED"), "{issues:?}");

        // Door center pushed near the west wall: the clear opening leaves the wall.
        let mut tampered = good.clone();
        tampered.rooms[0].door_x = tampered.rooms[0].x0 + 100.0;
        let issues = verify_plan_candidate(&demand, &band, &[], &tampered);
        assert!(
            issues
                .iter()
                .any(|i| i.code == "DOOR_SEGMENT_OUTSIDE_ROOM"),
            "{issues:?}"
        );

        // Path removed.
        let mut tampered = good.clone();
        tampered.rooms[0].door_path = None;
        tampered.rooms[0].door_path_mm = None;
        let issues = verify_plan_candidate(&demand, &band, &[], &tampered);
        assert!(
            issues.iter().any(|i| i.code == "DOOR_PATH_MISSING"),
            "{issues:?}"
        );

        // Path leaks outside the clearance-shrunk strip.
        let mut tampered = good.clone();
        let door_x = tampered.rooms[0].door_x;
        tampered.rooms[0].door_path = Some(vec![(0.0, -1000.0), (door_x, -1000.0)]);
        let issues = verify_plan_candidate(&demand, &band, &[], &tampered);
        assert!(
            issues.iter().any(|i| i.code == "DOOR_PATH_INVALID"),
            "{issues:?}"
        );
        assert!(
            issues
                .iter()
                .any(|i| i.code == "DOOR_PATH_LENGTH_MISMATCH"),
            "{issues:?}"
        );
    }

    #[test]
    fn verifier_rejects_obstacle_in_swing_zone_and_never_marks_it_passed() {
        let (demand, band) = fixture_demand();
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!();
        };
        let good = &candidates[0];
        // Leaf zone of P's door: [2000-500, 2000+500] × [0, 1000].
        let mut blocked = band.clone();
        blocked.obstacles = vec![Obstacle {
            id: "swing-column".into(),
            x0: 1500.0,
            x1: 1700.0,
            y0: 100.0,
            y1: 400.0,
        }];
        let issues = verify_plan_candidate(&demand, &blocked, &[], good);
        assert!(
            issues.iter().any(|i| i.code == "DOOR_OPENING_BLOCKED"),
            "{issues:?}"
        );

        // A corridor obstacle in front of the door blocks that opening first
        // and breaks the claimed reachability.
        let mut front = band.clone();
        front.obstacles = vec![Obstacle {
            id: "front-column".into(),
            x0: 1950.0,
            x1: 2050.0,
            y0: -700.0,
            y1: -300.0,
        }];
        let issues = verify_plan_candidate(&demand, &front, &[], good);
        assert!(
            issues.iter().any(|i| i.code == "DOOR_OPENING_BLOCKED"),
            "{issues:?}"
        );
        assert!(
            issues.iter().any(|i| i.code == "REACHABILITY_MISMATCH"),
            "{issues:?}"
        );
        assert!(verify_for_delivery(&demand, &front, &[], std::slice::from_ref(good)).is_err());
    }

    #[test]
    fn verifier_and_generator_disagreement_is_validation_failed() {
        let (demand, band) = fixture_demand();
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!();
        };
        let mut tampered = candidates[0].clone();
        tampered.net_area_m2 += 1.0;
        let issues = verify_for_delivery(&demand, &band, &[], std::slice::from_ref(&tampered))
            .expect_err("tampered geometry must not pass delivery verification");
        assert!(issues.iter().any(|i| i.code == "NET_AREA_MISMATCH"));
        let outcome = Outcome::ValidationFailed(issues);
        assert_eq!(outcome.status(), "validation_failed");
        let value = outcome_json(&outcome, &demand, &band, &[], &Search::default());
        assert_eq!(value["status"], "validation_failed");
        assert_eq!(value["candidates"], json!([]));
    }

    #[test]
    fn only_the_failing_allocations_are_eliminated_not_the_whole_search() {
        // 3100 band, two 1000 rooms + 100 partition → 1000 slack in 50 steps.
        // first door = w1/2 ∈ [500, 1000]; second door = 1600 + w1/2 ∈ [2100, 2600].
        let demand = Demand {
            rooms: vec![
                RoomReq {
                    id: "A".into(),
                    kind: Kind::Discussion,
                    min_width_mm: 1000.0,
                    prefer_window: false,
                },
                RoomReq {
                    id: "B".into(),
                    kind: Kind::Discussion,
                    min_width_mm: 1000.0,
                    prefer_window: false,
                },
            ],
            partition_mm: 100.0,
            door_mm: 800.0,
            door_margin_mm: 0.0,
            step_mm: 50.0,
        };
        let mut band = Band {
            x0: 0.0,
            x1: 3100.0,
            south_y: 0.0,
            depth_mm: 1900.0,
            clearance_mm: 800.0,
            window: vec![],
            corridor_y: (-1200.0, 0.0),
            entry_x: 0.0,
            obstacles: vec![],
        };
        // Barrier from x=2500 inflates to x≥2100: only the narrowest first room
        // (w1=1000, second door exactly 2100) stays reachable; every wider w1
        // pushes the second door past 2100 and is eliminated one by one.
        band.obstacles = vec![Obstacle {
            id: "barrier".into(),
            x0: 2500.0,
            x1: 2600.0,
            y0: -1200.0,
            y1: 0.0,
        }];
        let Outcome::Feasible(candidates) =
            solve_locked(&demand, &band, &[], &Search::default())
        else {
            panic!("one allocation survives the barrier; this must not become a global infeasibility");
        };
        assert!(!candidates.is_empty());
        let mut survivor = false;
        for candidate in &candidates {
            let first = candidate.rooms.first().unwrap();
            let last = candidate.rooms.last().unwrap();
            assert!(
                last.door_x <= 2100.0 + 1e-6,
                "only layouts with second door ≤ 2100 can pass, got {}",
                last.door_x
            );
            assert!(candidate.rooms.iter().all(|r| r.door_reachable));
            assert!(verify_plan_candidate(&demand, &band, &[], candidate).is_empty());
            if (first.net_width_mm - 1000.0).abs() < 1e-6 {
                survivor = true;
            }
        }
        assert!(survivor, "the 1000/2000 allocation (door2=2100) must survive");

        // Move the barrier west so every possible second door is blocked.
        band.obstacles = vec![Obstacle {
            id: "barrier-wide".into(),
            x0: 2400.0,
            x1: 2600.0,
            y0: -1200.0,
            y1: 0.0,
        }];
        let blocked = solve_locked(&demand, &band, &[], &Search::default());
        assert!(
            matches!(blocked, Outcome::Infeasible(_) | Outcome::Unknown { .. }),
            "when every layout loses its second door the solver must not deliver a candidate: {}",
            blocked.status()
        );
    }

    #[test]
    fn clearance_lower_bound_is_inclusive_exactly_eight_hundred() {
        let (demand, mut band) = fixture_demand();
        let north = Obstacle {
            id: "gap-north".into(),
            x0: 4000.0,
            x1: 4600.0,
            y0: -800.0,
            y1: 0.0,
        };
        let south = |top: f64| Obstacle {
            id: "gap-south".into(),
            x0: 4000.0,
            x1: 4600.0,
            y0: -2000.0,
            y1: top,
        };
        band.obstacles = vec![north.clone(), south(-1600.0)]; // gap exactly 800
        let outcome = solve_locked(&demand, &band, &[], &Search::default());
        assert!(
            matches!(outcome, Outcome::Feasible(_)),
            "a gap of exactly the clearance width must pass (inclusive lower bound): {outcome:?}"
        );

        band.obstacles = vec![north, south(-1599.0)]; // gap 799
        assert!(matches!(
            solve_locked(&demand, &band, &[], &Search::default()),
            Outcome::Infeasible(_)
        ));
    }

    #[test]
    fn corridor_proof_unknown_keeps_precision_and_obstacle_ids() {
        let (demand, mut band) = fixture_demand();
        band.obstacles = (0..520)
            .map(|i| Obstacle {
                id: format!("sliver-{i}"),
                x0: 100.0 + i as f64 * 4.0,
                x1: 101.0 + i as f64 * 4.0,
                y0: -1000.0,
                y1: -900.0,
            })
            .collect();
        let outcome = solve(&demand, &band);
        let Outcome::Unknown {
            reason, detail, ..
        } = &outcome
        else {
            panic!("proof must decline beyond its complexity cap, got {}", outcome.status());
        };
        assert_eq!(*reason, "corridor_unproven");
        let detail = detail.as_ref().expect("unknown carries detail");
        let inner = &detail["detail"];
        assert!(inner["precision_mm"].as_f64().is_some());
        assert!(!inner["obstacle_ids"].as_array().unwrap().is_empty());
        let value = outcome_json(&outcome, &demand, &band, &[], &Search::default());
        assert_eq!(value["progress"]["reason"], "corridor_unproven");
        assert!(value["progress"]["detail"]["detail"]["precision_mm"].is_number());
    }
}
