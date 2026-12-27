//! Candidate differences (PRD F6): what actually changes between two schemes.
//!
//! Rooms are matched by program id, so a reordered scheme compares as movement
//! rather than as a new room. Widths, areas, window contact, door position and
//! preference counts each carry their own delta; the caller decides how to
//! present them.

use serde_json::{json, Value};

use crate::Candidate;

#[derive(Clone, Debug)]
pub struct RoomChange {
    pub id: String,
    /// `(x0, x1)` before/after; `None` when the room is absent from that side.
    pub before: Option<(f64, f64)>,
    pub after: Option<(f64, f64)>,
    pub width_delta_mm: f64,
    pub area_delta_m2: f64,
    pub window_delta_mm: f64,
    pub door_delta_mm: f64,
    /// The room's west edge moved.
    pub moved: bool,
}

#[derive(Clone, Debug)]
pub struct CandidateDiff {
    /// 1-based ranks, matching the sheet's #1/#2.
    pub from: usize,
    pub to: usize,
    pub from_order: Vec<String>,
    pub to_order: Vec<String>,
    pub rooms: Vec<RoomChange>,
    pub net_area_delta_m2: f64,
    pub partition_area_delta_m2: f64,
    pub efficiency_delta: f64,
    pub preference_delta: i64,
}

/// Compare two candidates room by room (matched by id).
pub fn between(from: usize, a: &Candidate, to: usize, b: &Candidate) -> CandidateDiff {
    let mut ids: Vec<&str> = a
        .rooms
        .iter()
        .map(|room| room.id.as_str())
        .chain(b.rooms.iter().map(|room| room.id.as_str()))
        .collect();
    ids.sort_unstable();
    ids.dedup();

    let mut rooms = Vec::with_capacity(ids.len());
    for id in ids {
        let left = a.rooms.iter().find(|room| room.id == id);
        let right = b.rooms.iter().find(|room| room.id == id);
        let before = left.map(|room| (room.x0, room.x1));
        let after = right.map(|room| (room.x0, room.x1));
        let width_delta_mm = right.map_or(0.0, |room| room.net_width_mm)
            - left.map_or(0.0, |room| room.net_width_mm);
        let area_delta_m2 =
            right.map_or(0.0, |room| room.net_area_m2) - left.map_or(0.0, |room| room.net_area_m2);
        let window_delta_mm =
            right.map_or(0.0, |room| room.window_mm) - left.map_or(0.0, |room| room.window_mm);
        let door_delta_mm =
            right.map_or(0.0, |room| room.door_x) - left.map_or(0.0, |room| room.door_x);
        let moved = match (before, after) {
            (Some((a0, _)), Some((b0, _))) => (a0 - b0).abs() > 0.5,
            _ => true,
        };
        rooms.push(RoomChange {
            id: id.to_string(),
            before,
            after,
            width_delta_mm,
            area_delta_m2,
            window_delta_mm,
            door_delta_mm,
            moved,
        });
    }

    CandidateDiff {
        from,
        to,
        from_order: a.order.clone(),
        to_order: b.order.clone(),
        rooms,
        net_area_delta_m2: b.net_area_m2 - a.net_area_m2,
        partition_area_delta_m2: b.partition_area_m2 - a.partition_area_m2,
        efficiency_delta: b.efficiency - a.efficiency,
        preference_delta: b.preferences_met as i64 - a.preferences_met as i64,
    }
}

/// Every ordered pair `i < j`, so a report can list each alternative's cost.
pub fn pairwise(candidates: &[Candidate]) -> Vec<CandidateDiff> {
    let mut out = Vec::new();
    for i in 0..candidates.len() {
        for j in (i + 1)..candidates.len() {
            out.push(between(i + 1, &candidates[i], j + 1, &candidates[j]));
        }
    }
    out
}

impl CandidateDiff {
    pub fn to_json(&self) -> Value {
        json!({
            "from": self.from,
            "to": self.to,
            "from_order": self.from_order,
            "to_order": self.to_order,
            "net_area_delta_m2": round2(self.net_area_delta_m2),
            "partition_area_delta_m2": round2(self.partition_area_delta_m2),
            "efficiency_delta": round4(self.efficiency_delta),
            "preference_delta": self.preference_delta,
            "rooms": self.rooms.iter().map(|room| json!({
                "id": room.id,
                "before": room.before.map(|(a, b)| [a, b]),
                "after": room.after.map(|(a, b)| [a, b]),
                "width_delta_mm": room.width_delta_mm,
                "area_delta_m2": round2(room.area_delta_m2),
                "window_delta_mm": room.window_delta_mm,
                "door_delta_mm": room.door_delta_mm,
                "moved": room.moved,
            })).collect::<Vec<_>>(),
        })
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{prd_case, solve, Outcome};

    #[test]
    fn a_and_b_differ_by_which_room_moved() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!("A/B are feasible");
        };
        let diffs = pairwise(&candidates);
        assert_eq!(diffs.len(), 3, "three ordered pairs for three candidates");
        let a = candidates
            .iter()
            .find(|candidate| candidate.order == ["P", "D1", "D2"])
            .unwrap();
        let b = candidates
            .iter()
            .find(|candidate| candidate.order == ["D1", "P", "D2"])
            .unwrap();
        let ab = between(1, a, 3, b);
        assert_eq!(ab.net_area_delta_m2, 0.0);
        let p = ab.rooms.iter().find(|room| room.id == "P").unwrap();
        assert_eq!(p.before, Some((0.0, 4000.0)));
        assert_eq!(p.after, Some((4000.0, 8000.0)));
        assert!(p.moved);
        assert_eq!(p.width_delta_mm, 0.0);
        assert_eq!(ab.preference_delta, -1, "B loses P on the window");

        let json = ab.to_json();
        assert_eq!(json["from"], 1);
        assert_eq!(json["rooms"][0]["id"], "D1");
    }

    #[test]
    fn identical_candidates_have_no_movement() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!();
        };
        let diff = between(1, &candidates[0], 1, &candidates[0]);
        assert!(diff.rooms.iter().all(|room| !room.moved));
        assert_eq!(diff.preference_delta, 0);
        assert_eq!(diff.net_area_delta_m2, 0.0);
    }
}
