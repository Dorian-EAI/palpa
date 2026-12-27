//! Corridor passage proof (PRD F4/F5).
//!
//! The free space is the corridor shrunk by half the required passage width on
//! its north and south edges, minus every corridor obstacle inflated by the
//! same half width. Boundaries count as free (clearance `>= c/2`), obstacle
//! interiors do not. Because everything is axis-aligned, connectivity is
//! decided exactly by a vertical slab decomposition — no grid sampling, so
//! results do not depend on the corridor origin or the grid step, and an
//! equal-width corridor keeps its zero-margin centreline.

use crate::{Band, Obstacle};

const EPS: f64 = 1e-6;
/// Above this many corridor obstacles the proof refuses to guess (returns
/// `Unknown` instead of an infeasibility claim).
const MAX_OBSTACLES: usize = 512;
const MAX_SLABS: usize = 2048;

#[derive(Clone, Debug, PartialEq)]
pub enum DoorAccess {
    Reachable {
        path: Vec<(f64, f64)>,
        length_mm: f64,
    },
    Blocked {
        blocker: Option<String>,
        /// `corridor-width` when the corridor itself is narrower than the
        /// clearance; `blocked` when the passage is cut.
        reason: &'static str,
    },
    /// No reliable proof (complexity cap, non-finite input, or a path that did
    /// not survive independent verification).
    Unknown {
        reason: &'static str,
        precision_mm: f64,
        obstacle_ids: Vec<String>,
    },
}

/// Axis-aligned inflated obstacle: open rectangle `(x0, x1) × (y0, y1)`.
#[derive(Clone, Debug)]
struct Inflated {
    id: String,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

#[derive(Clone, Debug)]
struct Slab {
    x0: f64,
    x1: f64,
    /// Closed free y-intervals in this slab (sorted, disjoint).
    free: Vec<(f64, f64)>,
}

/// Exact corridor connectivity oracle for one band.
#[derive(Clone, Debug)]
pub struct CorridorField {
    x0: f64,
    x1: f64,
    cy0: f64,
    cy1: f64,
    ylo: f64,
    yhi: f64,
    /// Corridor obstacles, inflated by `m`.
    obstacles: Vec<Inflated>,
    /// Obstacles that actually touch the corridor (for evidence).
    corridor_obstacles: Vec<Obstacle>,
    /// Numeric/structural reason the proof cannot run at all, if any.
    unavailable: Option<(&'static str, Vec<String>)>,
}

impl CorridorField {
    pub fn new(band: &Band) -> CorridorField {
        let (cy0, cy1) = band.corridor_y;
        let m = band.clearance_mm.max(1.0) / 2.0;
        let corridor_obstacles: Vec<Obstacle> = band
            .obstacles
            .iter()
            .filter(|o| {
                o.x1 > band.x0 && o.x0 < band.x1 && o.y1 > cy0 && o.y0 < cy1
            })
            .cloned()
            .collect();
        let obstacles: Vec<Inflated> = corridor_obstacles
            .iter()
            .map(|o| Inflated {
                id: o.id.clone(),
                x0: o.x0 - m,
                y0: o.y0 - m,
                x1: o.x1 + m,
                y1: o.y1 + m,
            })
            .collect();
        let finite = band.x0.is_finite()
            && band.x1.is_finite()
            && cy0.is_finite()
            && cy1.is_finite()
            && band.clearance_mm.is_finite()
            && band.entry_x.is_finite();
        let mut unavailable = None;
        if !finite {
            unavailable = Some(("numeric", Vec::new()));
        } else if obstacles.len() > MAX_OBSTACLES {
            unavailable = Some((
                "complexity",
                corridor_obstacles.iter().map(|o| o.id.clone()).collect(),
            ));
        }
        CorridorField {
            x0: band.x0,
            x1: band.x1,
            cy0,
            cy1,
            ylo: cy0 + m,
            yhi: cy1 - m,
            obstacles,
            corridor_obstacles,
            unavailable,
        }
    }

    /// Door connection point on the corridor side: directly below the door at
    /// the top of the free strip (`cy1 - m`, which equals the centreline when
    /// the corridor is exactly clearance-wide).
    pub fn door_point(&self, door_x: f64) -> (f64, f64) {
        (door_x, self.yhi)
    }

    fn obstacle_ids(&self) -> Vec<String> {
        self.corridor_obstacles.iter().map(|o| o.id.clone()).collect()
    }

    fn unknown(&self, reason: &'static str) -> DoorAccess {
        DoorAccess::Unknown {
            reason,
            precision_mm: 1e-6,
            obstacle_ids: self.obstacle_ids(),
        }
    }

    fn inside_open(&self, x: f64, y: f64) -> Option<&str> {
        self.obstacles
            .iter()
            .find(|o| x > o.x0 + EPS && x < o.x1 - EPS && y > o.y0 + EPS && y < o.y1 - EPS)
            .map(|o| o.id.as_str())
    }

    fn blocked_by_near(&self, point: (f64, f64)) -> String {
        let mut best: Option<(f64, &str)> = None;
        for o in &self.obstacles {
            let dx = (o.x0 - point.0).max(0.0).max(point.0 - o.x1);
            let dy = (o.y0 - point.1).max(0.0).max(point.1 - o.y1);
            let d = (dx * dx + dy * dy).sqrt();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, o.id.as_str()));
            }
        }
        best.map(|(_, id)| id.to_string())
            .unwrap_or_else(|| "corridor-width".to_string())
    }

    /// Exact accessibility of the door connection point from the entry.
    pub fn door_access(&self, band: &Band, door_x: f64) -> DoorAccess {
        if let Some((reason, ids)) = &self.unavailable {
            return DoorAccess::Unknown {
                reason,
                precision_mm: 1e-6,
                obstacle_ids: ids.clone(),
            };
        }
        if self.cy1 > band.south_y + EPS {
            return DoorAccess::Blocked {
                blocker: None,
                reason: "corridor-not-south",
            };
        }
        if self.cy1 - self.cy0 + EPS < band.clearance_mm {
            return DoorAccess::Blocked {
                blocker: Some("corridor-width".into()),
                reason: "corridor-width",
            };
        }
        let entry_x = band.entry_x.clamp(self.x0, self.x1);
        let mid_y = (self.cy0 + self.cy1) / 2.0;
        let entry = (entry_x, mid_y);
        let door = self.door_point(door_x);
        if let Some(id) = self.inside_open(entry.0, entry.1) {
            return DoorAccess::Blocked {
                blocker: Some(id.to_string()),
                reason: "entry-blocked",
            };
        }
        if let Some(id) = self.inside_open(door.0, door.1) {
            return DoorAccess::Blocked {
                blocker: Some(id.to_string()),
                reason: "door-blocked",
            };
        }
        if door_x < self.x0 - EPS || door_x > self.x1 + EPS {
            return DoorAccess::Blocked {
                blocker: None,
                reason: "door-outside-corridor",
            };
        }

        // Degenerate strip (corridor exactly clearance-wide): everything lives
        // on the centreline y = mid_y; reduce to 1-D intervals.
        let slabs = match self.build_slabs() {
            Ok(slabs) => slabs,
            Err(reason) => return self.unknown(reason),
        };

        let start_nodes = self.nodes_at(&slabs, entry.0, entry.1);
        let end_nodes = self.nodes_at(&slabs, door.0, door.1);
        if start_nodes.is_empty() || end_nodes.is_empty() {
            // Entry or door sits exactly on a blocked boundary: no passage.
            let blocker = self.blocked_by_near(if start_nodes.is_empty() { entry } else { door });
            return DoorAccess::Blocked {
                blocker: Some(blocker),
                reason: "blocked",
            };
        }

        // BFS over slab-interval nodes.
        let flats: Vec<(usize, usize)> = slabs
            .iter()
            .enumerate()
            .flat_map(|(si, s)| (0..s.free.len()).map(move |ii| (si, ii)))
            .collect();
        let index_of = |si: usize, ii: usize| -> usize {
            let mut base = 0usize;
            for s in &slabs[..si] {
                base += s.free.len();
            }
            base + ii
        };
        let mut prev: Vec<Option<usize>> = vec![None; flats.len()];
        let mut queue = std::collections::VecDeque::new();
        let mut seen = vec![false; flats.len()];
        for &(si, ii) in &start_nodes {
            let idx = index_of(si, ii);
            if !seen[idx] {
                seen[idx] = true;
                queue.push_back(idx);
            }
        }
        let end_indices: Vec<usize> = end_nodes.iter().map(|&(si, ii)| index_of(si, ii)).collect();
        let mut reached: Option<usize> = end_indices.iter().copied().find(|i| seen[*i]);
        while reached.is_none() {
            let Some(cur) = queue.pop_front() else {
                break;
            };
            let (si, ii) = flats[cur];
            for ns in [si.wrapping_sub(1), si + 1] {
                if ns >= slabs.len() || (si == 0 && ns == si.wrapping_sub(1)) {
                    continue;
                }
                if ns.abs_diff(si) != 1 {
                    continue;
                }
                let a = slabs[si].free[ii];
                for (j, b) in slabs[ns].free.iter().enumerate() {
                    let lo = a.0.max(b.0);
                    let hi = a.1.min(b.1);
                    if hi + EPS < lo {
                        continue;
                    }
                    let nxt = index_of(ns, j);
                    if !seen[nxt] {
                        seen[nxt] = true;
                        prev[nxt] = Some(cur);
                        queue.push_back(nxt);
                    }
                    if end_indices.contains(&nxt) {
                        reached = Some(nxt);
                        break;
                    }
                }
                if reached.is_some() {
                    break;
                }
            }
            if reached.is_some() {
                break;
            }
        }

        let Some(end) = reached.or_else(|| end_indices.iter().copied().find(|i| seen[*i])) else {
            let blocker = self.blocked_by_near(door);
            return DoorAccess::Blocked {
                blocker: Some(blocker),
                reason: "blocked",
            };
        };

        // Reconstruct the node chain.
        let mut chain = vec![end];
        while let Some(p) = prev[*chain.last().unwrap()] {
            chain.push(p);
        }
        chain.reverse();
        // Find which start node begins this chain (first seen node without prev).
        let chain_slabs: Vec<(usize, usize)> = chain.iter().map(|&i| flats[i]).collect();

        let path = self.polyline(&slabs, &chain_slabs, entry, door);
        let length: f64 = path
            .windows(2)
            .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
            .sum();
        if verify_path(band, &path, door_x, band.entry_x).is_err() {
            return self.unknown("path-verification-failed");
        }
        DoorAccess::Reachable {
            path,
            length_mm: length,
        }
    }

    /// Slabs between x breakpoints; each slab carries sorted closed free
    /// y-intervals inside `[ylo, yhi]`.
    fn build_slabs(&self) -> Result<Vec<Slab>, &'static str> {
        if self.yhi + EPS < self.ylo {
            return Ok(Vec::new());
        }
        let mut xs: Vec<f64> = vec![self.x0, self.x1];
        let active_obstacles: Vec<&Inflated> = self
            .obstacles
            .iter()
            .filter(|o| {
                o.x1 > self.x0 + EPS
                    && o.x0 < self.x1 - EPS
                    && o.y1 > self.ylo + EPS
                    && o.y0 < self.yhi - EPS
            })
            .collect();
        for o in &active_obstacles {
            xs.push(o.x0.clamp(self.x0, self.x1));
            xs.push(o.x1.clamp(self.x0, self.x1));
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        xs.dedup_by(|a, b| (*a - *b).abs() <= EPS);
        if xs.len() > MAX_SLABS {
            return Err("complexity");
        }
        let mut slabs = Vec::new();
        for pair in xs.windows(2) {
            let (xa, xb) = (pair[0], pair[1]);
            if xb - xa <= EPS {
                continue;
            }
            let mid = (xa + xb) / 2.0;
            let mut cuts: Vec<f64> = vec![self.ylo, self.yhi];
            let mut blocks: Vec<(f64, f64)> = Vec::new();
            for o in &active_obstacles {
                if mid > o.x0 + EPS && mid < o.x1 - EPS {
                    cuts.push(o.y0.clamp(self.ylo, self.yhi));
                    cuts.push(o.y1.clamp(self.ylo, self.yhi));
                    blocks.push((o.y0, o.y1));
                }
            }
            // Blocking uses the unclamped obstacle y-range: an obstacle that
            // extends past the strip edge still blocks the strip's boundary.
            let covered = |y: f64| -> bool {
                blocks
                    .iter()
                    .any(|(a, b)| y > *a + EPS && y < *b - EPS)
            };
            cuts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            cuts.dedup_by(|a, b| (*a - *b).abs() <= EPS);
            let mut free: Vec<(f64, f64)> = Vec::new();
            // Middle spans whose midpoint is free.
            for w in cuts.windows(2) {
                let (a, b) = (w[0], w[1]);
                if b - a <= EPS {
                    continue;
                }
                let midy = (a + b) / 2.0;
                if !covered(midy) {
                    push_interval(&mut free, (a, b));
                }
            }
            // Boundary points that are not inside any obstacle: include free
            // singletons at the strip ends (and obstacle edges) so zero-margin
            // corridors keep their centreline.
            for &y in &cuts {
                if !covered(y) {
                    // Only keep singletons at the corridor edges or where they
                    // are isolated free points between two blocks.
                    if (y - self.ylo).abs() <= EPS
                        || (y - self.yhi).abs() <= EPS
                        || !free.iter().any(|(a, b)| y >= *a - EPS && y <= *b + EPS)
                    {
                        push_interval(&mut free, (y, y));
                    }
                }
            }
            free.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            slabs.push(Slab {
                x0: xa,
                x1: xb,
                free,
            });
        }
        Ok(slabs)
    }

    fn nodes_at(&self, slabs: &[Slab], x: f64, y: f64) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (si, slab) in slabs.iter().enumerate() {
            if x < slab.x0 - EPS || x > slab.x1 + EPS {
                continue;
            }
            for (ii, (a, b)) in slab.free.iter().enumerate() {
                if y >= *a - EPS && y <= *b + EPS {
                    out.push((si, ii));
                }
            }
        }
        out
    }

    /// Build a polyline through the chosen slab chain: at every slab boundary
    /// connect the two intervals by a vertical segment inside their overlap.
    fn polyline(
        &self,
        slabs: &[Slab],
        chain: &[(usize, usize)],
        entry: (f64, f64),
        door: (f64, f64),
    ) -> Vec<(f64, f64)> {
        let mut pts: Vec<(f64, f64)> = vec![entry];
        let mut cur_y = entry.1;
        for w in chain.windows(2) {
            let (si, ii) = w[0];
            let (ni, nj) = w[1];
            let a = slabs[si].free[ii];
            let b = slabs[ni].free[nj];
            let xb = if ni > si {
                slabs[si].x1
            } else {
                slabs[si].x0
            };
            let lo = a.0.max(b.0);
            let hi = a.1.min(b.1);
            let next_y = cur_y.clamp(lo, hi);
            push_point(&mut pts, (xb, cur_y));
            if (next_y - cur_y).abs() > EPS {
                push_point(&mut pts, (xb, next_y));
            }
            cur_y = next_y;
        }
        // Vertical move to the door point at the door's x, inside the last
        // interval (which contains both cur_y and door.1).
        push_point(&mut pts, (door.0, cur_y));
        push_point(&mut pts, door);
        simplify(&mut pts);
        pts
    }

    /// Independent clearance/endpoint verification of a proposed path.
    pub fn verify_path_on_band(&self, band: &Band, path: &[(f64, f64)], door_x: f64, entry_x: f64) -> Result<(), String> {
        verify_path(band, path, door_x, entry_x)
    }
}

fn push_interval(list: &mut Vec<(f64, f64)>, iv: (f64, f64)) {
    if let Some(last) = list.last_mut() {
        if iv.0 <= last.1 + EPS {
            last.1 = last.1.max(iv.1);
            return;
        }
    }
    list.push(iv);
}

fn push_point(pts: &mut Vec<(f64, f64)>, p: (f64, f64)) {
    if pts
        .last()
        .is_none_or(|q| (q.0 - p.0).abs() > EPS || (q.1 - p.1).abs() > EPS)
    {
        pts.push(p);
    }
}

fn simplify(pts: &mut Vec<(f64, f64)>) {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for p in pts.drain(..) {
        while out.len() >= 2 {
            let n = out.len();
            let a = out[n - 2];
            let b = out[n - 1];
            let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
            if cross.abs() <= EPS * (1.0 + (p.0 - a.0).abs() + (p.1 - a.1).abs()) {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    *pts = out;
}

/// Independent checker for a corridor path: endpoints must be the entry point
/// and the door connection point, and every point of every segment must stay
/// inside the corridor's clearance-shrunk strip and at least `clearance/2` from
/// every corridor obstacle (boundary allowed, interior not).
pub fn verify_path(
    band: &Band,
    path: &[(f64, f64)],
    door_x: f64,
    entry_x: f64,
) -> Result<(), String> {
    if path.is_empty() {
        return Err("empty path".into());
    }
    let (cy0, cy1) = band.corridor_y;
    let m = band.clearance_mm.max(0.0) / 2.0;
    let ylo = cy0 + m;
    let yhi = cy1 - m;
    if yhi + EPS < ylo {
        return Err("corridor narrower than clearance".into());
    }
    let expected_start = (entry_x.clamp(band.x0, band.x1), (cy0 + cy1) / 2.0);
    let expected_end = (door_x, yhi);
    let start = path[0];
    let end = path[path.len() - 1];
    if (start.0 - expected_start.0).abs() > 1e-3 || (start.1 - expected_start.1).abs() > 1e-3 {
        return Err(format!(
            "path start {:?} != entry {:?}",
            start, expected_start
        ));
    }
    if (end.0 - expected_end.0).abs() > 1e-3 || (end.1 - expected_end.1).abs() > 1e-3 {
        return Err(format!("path end {:?} != door point {:?}", end, expected_end));
    }
    let inflated: Vec<(String, f64, f64, f64, f64)> = band
        .obstacles
        .iter()
        .filter(|o| o.x1 > band.x0 && o.x0 < band.x1 && o.y1 > cy0 && o.y0 < cy1)
        .map(|o| {
            (
                o.id.clone(),
                o.x0 - m - EPS,
                o.y0 - m - EPS,
                o.x1 + m + EPS,
                o.y1 + m + EPS,
            )
        })
        .collect();
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        // Sample-free segment analysis: axis-aligned or diagonal segments are
        // both checked by clipping each axis-aligned forbidden box.
        for (id, x0, y0, x1, y1) in &inflated {
            if segment_enters_open_rect(a, b, *x0, *y0, *x1, *y1) {
                return Err(format!("segment {:?}->{:?} enters obstacle {id}", a, b));
            }
        }
        // Strip bounds: both endpoints inside the closed strip, and segments
        // are straight so the whole segment stays inside the convex strip.
        for p in [a, b] {
            if p.0 < band.x0 - EPS || p.0 > band.x1 + EPS || p.1 < ylo - EPS || p.1 > yhi + EPS {
                return Err(format!("point {:?} leaves the free corridor strip [{}, {}]", p, ylo, yhi));
            }
        }
    }
    for p in path {
        if p.0 < band.x0 - EPS || p.0 > band.x1 + EPS || p.1 < ylo - EPS || p.1 > yhi + EPS {
            return Err(format!("point {:?} leaves the free corridor strip", p));
        }
    }
    Ok(())
}

/// Liang–Barsky style test: does segment `a→b` intersect the open rectangle?
fn segment_enters_open_rect(a: (f64, f64), b: (f64, f64), x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    if (b.0 - a.0).abs() <= EPS && (b.1 - a.1).abs() <= EPS {
        return a.0 > x0 && a.0 < x1 && a.1 > y0 && a.1 < y1;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    // Open bounds: clamp with strictness; we test whether there is t in (0,1)
    // with x strictly inside and y strictly inside. Use a small shrink of the
    // rectangle so boundary contact stays allowed.
    let (ix0, ix1) = (x0 + EPS, x1 - EPS);
    let (iy0, iy1) = (y0 + EPS, y1 - EPS);
    if ix1 <= ix0 || iy1 <= iy0 {
        return false;
    }
    for (p, q) in [(-dx, a.0 - ix0), (dx, ix1 - a.0), (-dy, a.1 - iy0), (dy, iy1 - a.1)] {
        if p.abs() <= 1e-18 {
            if q <= 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    // Touch at a single boundary point (t0 == t1) is clearance exactly equal
    // to the requirement, which counts as free; only a real interior stretch
    // is a violation.
    t0 < t1 - 1e-12
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Band, Obstacle};

    fn band(corridor: (f64, f64), clearance: f64, obstacles: Vec<Obstacle>) -> Band {
        Band {
            x0: 0.0,
            x1: 3100.0,
            south_y: 0.0,
            depth_mm: 1900.0,
            clearance_mm: clearance,
            window: vec![],
            corridor_y: corridor,
            entry_x: 0.0,
            obstacles,
        }
    }

    #[test]
    fn equal_width_corridor_allows_zero_margin_centreline() {
        let b = band((-800.0, 0.0), 800.0, vec![]);
        let field = CorridorField::new(&b);
        for door_x in [600.0, 2200.0] {
            let DoorAccess::Reachable { path, .. } = field.door_access(&b, door_x) else {
                panic!("door {door_x} must be reachable in an 800 mm corridor of width 800");
            };
            assert_eq!(path.first().copied(), Some((0.0, -400.0)));
            assert_eq!(path.last().copied(), Some((door_x, -400.0)));
            assert!(verify_path(&b, &path, door_x, 0.0).is_ok());
        }
    }

    #[test]
    fn grid_origin_does_not_matter() {
        for dx in [0.0, 0.37, 13.0, 1_355_2300.0] {
            for dy in [0.0, -0.41, 7.9, -338726.0] {
                let mut shifted = band((-805.0, 0.0), 800.0, vec![]);
                shifted.x0 += dx;
                shifted.x1 += dx;
                shifted.south_y += dy;
                shifted.corridor_y = (shifted.corridor_y.0 + dy, shifted.corridor_y.1 + dy);
                shifted.entry_x += dx;
                let field = CorridorField::new(&shifted);
                let door_x = shifted.x0 + 800.0;
                assert!(
                    matches!(field.door_access(&shifted, door_x), DoorAccess::Reachable { .. }),
                    "translation ({dx}, {dy}) changed the verdict"
                );
            }
        }
    }
}
