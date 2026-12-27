//! Lossless JSON storage for [`Outcome`], used by the MCP job store so a
//! finished job is restored from its recorded result instead of being
//! re-solved. Unlike `outcome_json` (a rounded review report) this keeps the
//! exact numbers, paths and issue evidence.

use crate::{Candidate, Issue, Kind, Outcome, PlacedRoom};
use serde_json::{json, Value};

fn parse_opt_f64(v: &Value) -> Result<Option<f64>, String> {
    match v {
        Value::Null => Ok(None),
        other => other
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("expected number or null, got {other}")),
    }
}

fn parse_f64(v: &Value, what: &str) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| format!("{what}: expected number, got {v}"))
}

fn parse_str(v: &Value, what: &str) -> Result<String, String> {
    v.as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{what}: expected string, got {v}"))
}

fn candidate_to_json(c: &Candidate) -> Value {
    json!({
        "order": c.order,
        "rooms": c.rooms.iter().map(|r| json!({
            "id": r.id,
            "kind": r.kind.label(),
            "x0": r.x0,
            "x1": r.x1,
            "net_width_mm": r.net_width_mm,
            "net_area_m2": r.net_area_m2,
            "window_mm": r.window_mm,
            "door_x": r.door_x,
            "door_reachable": r.door_reachable,
            "straight_distance_mm": r.straight_distance_mm,
            "blocked_by": r.blocked_by,
            "door_path": r.door_path,
            "door_path_mm": r.door_path_mm,
        })).collect::<Vec<_>>(),
        "net_area_m2": c.net_area_m2,
        "partition_area_m2": c.partition_area_m2,
        "efficiency": c.efficiency,
        "preferences_met": c.preferences_met,
        "preferences_total": c.preferences_total,
    })
}

fn candidate_from_json(v: &Value) -> Result<Candidate, String> {
    let order = v["order"]
        .as_array()
        .ok_or("candidate.order must be an array")?
        .iter()
        .map(|x| parse_str(x, "candidate.order[]"))
        .collect::<Result<Vec<_>, _>>()?;
    let mut rooms = Vec::new();
    for r in v["rooms"]
        .as_array()
        .ok_or("candidate.rooms must be an array")?
    {
        let kind = match r["kind"].as_str() {
            Some("P") => Kind::Program,
            Some("D") => Kind::Discussion,
            other => return Err(format!("candidate room kind {other:?} invalid")),
        };
        let blocked_by = match &r["blocked_by"] {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            other => return Err(format!("blocked_by must be string or null, got {other}")),
        };
        let door_path = match &r["door_path"] {
            Value::Null => None,
            Value::Array(points) => {
                let mut pts = Vec::with_capacity(points.len());
                for p in points {
                    let pair = p.as_array().ok_or("door_path point must be [x, y]")?;
                    if pair.len() != 2 {
                        return Err("door_path point must have two numbers".into());
                    }
                    pts.push((
                        parse_f64(&pair[0], "door_path x")?,
                        parse_f64(&pair[1], "door_path y")?,
                    ));
                }
                Some(pts)
            }
            other => return Err(format!("door_path must be null or array, got {other}")),
        };
        rooms.push(PlacedRoom {
            id: parse_str(&r["id"], "room.id")?,
            kind,
            x0: parse_f64(&r["x0"], "room.x0")?,
            x1: parse_f64(&r["x1"], "room.x1")?,
            net_width_mm: parse_f64(&r["net_width_mm"], "room.net_width_mm")?,
            net_area_m2: parse_f64(&r["net_area_m2"], "room.net_area_m2")?,
            window_mm: parse_f64(&r["window_mm"], "room.window_mm")?,
            door_x: parse_f64(&r["door_x"], "room.door_x")?,
            door_reachable: r["door_reachable"]
                .as_bool()
                .ok_or("room.door_reachable must be bool")?,
            straight_distance_mm: parse_f64(&r["straight_distance_mm"], "room.straight_distance_mm")?,
            blocked_by,
            door_path,
            door_path_mm: parse_opt_f64(&r["door_path_mm"])?,
        });
    }
    Ok(Candidate {
        order,
        rooms,
        net_area_m2: parse_f64(&v["net_area_m2"], "candidate.net_area_m2")?,
        partition_area_m2: parse_f64(&v["partition_area_m2"], "candidate.partition_area_m2")?,
        efficiency: parse_f64(&v["efficiency"], "candidate.efficiency")?,
        preferences_met: v["preferences_met"]
            .as_u64()
            .ok_or("candidate.preferences_met must be integer")? as usize,
        preferences_total: v["preferences_total"]
            .as_u64()
            .ok_or("candidate.preferences_total must be integer")? as usize,
    })
}

fn issue_to_json(i: &Issue) -> Value {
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
}

fn issue_from_json(v: &Value) -> Result<Issue, String> {
    // Issue.code and Outcome::Unknown.reason are &'static str in the solver
    // API; restoring a persisted record interns the stored code once.
    let code: &'static str = Box::leak(parse_str(&v["code"], "issue.code")?.into_boxed_str());
    let refs = v["refs"]
        .as_array()
        .ok_or("issue.refs must be an array")?
        .iter()
        .map(|x| parse_str(x, "issue.refs[]"))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Issue {
        code,
        refs,
        required_mm: parse_opt_f64(&v["required_mm"])?,
        available_mm: parse_opt_f64(&v["available_mm"])?,
        deficit_mm: parse_opt_f64(&v["deficit_mm"])?,
        formula: parse_str(&v["formula"], "issue.formula")?,
        suggestion: parse_str(&v["suggestion"], "issue.suggestion")?,
        evidence: v["evidence"].clone(),
    })
}

/// Lossless storage form of an outcome.
pub fn outcome_to_storage(outcome: &Outcome) -> Value {
    match outcome {
        Outcome::Feasible(candidates) => json!({
            "kind": "feasible",
            "candidates": candidates.iter().map(candidate_to_json).collect::<Vec<_>>(),
        }),
        Outcome::Infeasible(issues) => json!({
            "kind": "infeasible",
            "issues": issues.iter().map(issue_to_json).collect::<Vec<_>>(),
        }),
        Outcome::Unsupported(issues) => json!({
            "kind": "unsupported",
            "issues": issues.iter().map(issue_to_json).collect::<Vec<_>>(),
        }),
        Outcome::ValidationFailed(issues) => json!({
            "kind": "validation_failed",
            "issues": issues.iter().map(issue_to_json).collect::<Vec<_>>(),
        }),
        Outcome::Unknown {
            explored,
            total,
            reason,
            detail,
        } => json!({
            "kind": "unknown",
            "explored": explored.to_string(),
            "total": total.to_string(),
            "reason": reason,
            "detail": detail,
        }),
    }
}

/// Rebuild an outcome written by [`outcome_to_storage`].
pub fn outcome_from_storage(v: &Value) -> Result<Outcome, String> {
    let kind = v["kind"].as_str().ok_or("stored outcome needs `kind`")?;
    let issues = || -> Result<Vec<Issue>, String> {
        v["issues"]
            .as_array()
            .ok_or("stored outcome needs `issues`")?
            .iter()
            .map(issue_from_json)
            .collect()
    };
    match kind {
        "feasible" => {
            let candidates = v["candidates"]
                .as_array()
                .ok_or("stored feasible outcome needs `candidates`")?
                .iter()
                .map(candidate_from_json)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Outcome::Feasible(candidates))
        }
        "infeasible" => Ok(Outcome::Infeasible(issues()?)),
        "unsupported" => Ok(Outcome::Unsupported(issues()?)),
        "validation_failed" => Ok(Outcome::ValidationFailed(issues()?)),
        "unknown" => {
            let explored: u128 = parse_str(&v["explored"], "unknown.explored")?
                .parse()
                .map_err(|_| "unknown.explored: bad u128")?;
            let total: u128 = parse_str(&v["total"], "unknown.total")?
                .parse()
                .map_err(|_| "unknown.total: bad u128")?;
            let reason: &'static str =
                Box::leak(parse_str(&v["reason"], "unknown.reason")?.into_boxed_str());
            let detail = match &v["detail"] {
                Value::Null => None,
                other => Some(other.clone()),
            };
            Ok(Outcome::Unknown {
                explored,
                total,
                reason,
                detail,
            })
        }
        other => Err(format!("unknown stored outcome kind {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{prd_case, solve};

    #[test]
    fn feasible_outcome_roundtrips_losslessly() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let outcome = solve(&demand, &band);
        let stored = outcome_to_storage(&outcome);
        let back = outcome_from_storage(&stored).unwrap();
        assert_eq!(back, outcome);
        assert_eq!(outcome_to_storage(&back), stored);
    }

    #[test]
    fn infeasible_and_unknown_roundtrip_losslessly() {
        let (demand, band) = prd_case((4000.0, 4000.0, 4000.0));
        let infeasible = solve(&demand, &band);
        assert_eq!(
            outcome_from_storage(&outcome_to_storage(&infeasible)).unwrap(),
            infeasible
        );
        let unknown = Outcome::Unknown {
            explored: 1,
            total: 6,
            reason: "budget",
            detail: Some(json!({"precision_mm": 1e-6})),
        };
        assert_eq!(
            outcome_from_storage(&outcome_to_storage(&unknown)).unwrap(),
            unknown
        );
    }
}
