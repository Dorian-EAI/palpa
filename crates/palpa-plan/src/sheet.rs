//! F6 delivery for the explicit-geometry slice: an SVG sheet and a room CSV,
//! so a plan can be reviewed without a GUI (PRD §4 F6).
//!
//! The sheet always shows the baseline band first (corridor, window, entry,
//! obstacles), then the candidate schemes at the same scale and orientation.
//! Blocked doors from an `infeasible` report are marked on the baseline, so
//! the picture and the JSON point at the same evidence.

use crate::{Band, Candidate, Demand, Issue, Lock, Outcome, PlacedRoom};

const PANEL_W: f64 = 540.0;
const PAD: f64 = 24.0;
const GAP: f64 = 18.0;
const TITLE_H: f64 = 80.0;
const LINE_H: f64 = 15.0;

struct Scene {
    scale: f64,
    band_x0: f64,
    south_y: f64,
    depth_mm: f64,
    corridor_y0: f64,
}

impl Scene {
    fn x(&self, v: f64) -> f64 {
        (v - self.band_x0) * self.scale
    }

    fn y(&self, v: f64) -> f64 {
        (self.south_y + self.depth_mm - v) * self.scale
    }

    fn content_h(&self) -> f64 {
        (self.south_y + self.depth_mm - self.corridor_y0) * self.scale
    }

    /// Screen y of the band's south edge (the door line).
    fn south_y_px(&self) -> f64 {
        self.depth_mm * self.scale
    }
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Wrap on estimated width: a CJK character counts 2, ASCII 1. ASCII breaks
/// at the last space, so words like `deficit` are not split mid-word.
fn wrap(text: &str, max_units: usize) -> Vec<String> {
    let width = |ch: char| if ch.is_ascii() { 1 } else { 2 };
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut units = 0usize;
    for ch in text.chars() {
        let w = width(ch);
        if units + w > max_units && !cur.is_empty() {
            if let Some(pos) = cur.rfind(' ') {
                let rest = cur.split_off(pos + 1);
                lines.push(cur.trim_end().to_string());
                cur = rest;
                units = cur.chars().map(width).sum();
            } else {
                lines.push(std::mem::take(&mut cur));
                units = 0;
            }
        }
        cur.push(ch);
        units += w;
    }
    if !cur.trim().is_empty() {
        lines.push(cur.trim_end().to_string());
    }
    lines
}

struct Panel<'a> {
    title: String,
    candidate: Option<&'a Candidate>,
    /// Blocked doors to mark on the baseline: (x, label).
    blocked: Vec<(f64, String)>,
    caption: Vec<String>,
}

/// Delivery status of a sheet (PRD F6): a draft carries a watermark, and only a
/// formal selection — reviewed, with a selection record — may drop it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetStamp {
    Draft { reason: String },
    Confirmed { selection: String },
}

impl SheetStamp {
    pub fn draft(reason: impl Into<String>) -> SheetStamp {
        SheetStamp::Draft {
            reason: reason.into(),
        }
    }

    pub fn confirmed(selection: impl Into<String>) -> SheetStamp {
        SheetStamp::Confirmed {
            selection: selection.into(),
        }
    }

    pub fn is_confirmed(&self) -> bool {
        matches!(self, SheetStamp::Confirmed { .. })
    }
}

impl Default for SheetStamp {
    fn default() -> SheetStamp {
        SheetStamp::Draft {
            reason: "未选案".into(),
        }
    }
}

/// Render the sheet for one case. `title` names the case (A, B, …); locked
/// outlines are drawn on the baseline so the lock state travels with the sheet.
/// `stamp` decides whether the sheet is a watermarked draft or a reviewed
/// selection (PRD F6).
pub fn sheet_svg(
    outcome: &Outcome,
    demand: &Demand,
    band: &Band,
    locks: &[Lock],
    title: &str,
    stamp: &SheetStamp,
) -> String {
    let scale = PANEL_W / (band.x1 - band.x0);
    let scene = Scene {
        scale,
        band_x0: band.x0,
        south_y: band.south_y,
        depth_mm: band.depth_mm,
        corridor_y0: band.corridor_y.0,
    };
    let content_h = scene.content_h();

    let mut baseline_caption = vec![
        format!(
            "走廊 y {:.0}..{:.0} mm · 入口 x={:.0}",
            band.corridor_y.0, band.corridor_y.1, band.entry_x
        ),
        if band.window.is_empty() {
            "无北窗".to_string()
        } else {
            format!(
                "北窗 {}",
                band
                    .window
                    .iter()
                    .map(|(a, b)| format!("x {a:.0}..{b:.0}"))
                    .collect::<Vec<_>>()
                    .join(" / ")
            )
        },
    ];
    for lock in locks {
        baseline_caption.push(format!(
            "锁 lock:{} x {:.0}..{:.0} mm（冻结）",
            lock.room_id, lock.x0, lock.x1
        ));
    }
    let mut panels = vec![Panel {
        title: "现状".to_string(),
        candidate: None,
        blocked: Vec::new(),
        caption: baseline_caption,
    }];

    // Difference panels: the preferred scheme against each alternative.
    let mut diff_panels: Vec<(&Candidate, &Candidate, crate::diff::CandidateDiff)> = Vec::new();
    if let Outcome::Feasible(candidates) = outcome {
        if candidates.len() > 1 {
            let reference = &candidates[0];
            for (i, candidate) in candidates.iter().enumerate().skip(1) {
                diff_panels.push((
                    reference,
                    candidate,
                    crate::diff::between(1, reference, i + 1, candidate),
                ));
            }
        }
    }

    match outcome {
        Outcome::Feasible(candidates) => {
            for (i, candidate) in candidates.iter().enumerate() {
                panels.push(Panel {
                    title: format!("#{} {}", i + 1, candidate.order.join(" ")),
                    candidate: Some(candidate),
                    blocked: Vec::new(),
                    caption: vec![
                        format!(
                            "净 {:.2} m² · 隔墙 {:.2} m² · 效率 {:.2} %",
                            candidate.net_area_m2,
                            candidate.partition_area_m2,
                            candidate.efficiency * 100.0
                        ),
                        format!(
                            "偏好 {}/{} · 门宽 {:.0} mm · 步长 {:.0} mm",
                            candidate.preferences_met,
                            candidate.preferences_total,
                            demand.door_mm,
                            demand.step_mm
                        ),
                    ],
                });
            }
        }
        Outcome::Infeasible(issues)
        | Outcome::Unsupported(issues)
        | Outcome::ValidationFailed(issues) => {
            panels[0].blocked = blocked_doors(issues);
            let mut caption = vec![format!("状态 {}", outcome.status())];
            for issue in issues {
                caption.push(issue.code.to_string());
                if let (Some(required), Some(available), Some(deficit)) =
                    (issue.required_mm, issue.available_mm, issue.deficit_mm)
                {
                    caption.push(format!(
                        "required {required:.0} mm · available {available:.0} mm · deficit {deficit:.0} mm"
                    ));
                }
                caption.push(issue.formula.clone());
                caption.push(issue.suggestion.clone());
            }
            panels[0].caption = caption;
        }
        Outcome::Unknown {
            explored,
            total,
            reason,
            ..
        } => {
            panels[0].caption = vec![
                "状态 unknown".to_string(),
                format!("{explored} / {total} 布局已评估（{reason}）"),
                "无无解证明；需求保持完整".to_string(),
            ];
        }
    }

    let caption_lines = panels
        .iter()
        .map(|p| {
            p.caption
                .iter()
                .map(|line| wrap(line, 96).len())
                .sum::<usize>()
        })
        .max()
        .unwrap_or(2)
        .max(2)
        .max(if diff_panels.is_empty() { 0 } else { 2 });

    let total_panels = panels.len() + diff_panels.len();
    let sheet_w = PAD * 2.0 + total_panels as f64 * PANEL_W + (total_panels - 1) as f64 * GAP;
    let sheet_h = TITLE_H + content_h + 10.0 + caption_lines as f64 * LINE_H + PAD;

    let mut svg = String::new();
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{sheet_w:.0}\" height=\"{sheet_h:.0}\" viewBox=\"0 0 {sheet_w:.0} {sheet_h:.0}\" font-family=\"-apple-system, 'PingFang SC', 'Noto Sans CJK SC', sans-serif\">\n"
    ));
    svg.push_str("<defs><pattern id=\"hatch\" width=\"6\" height=\"6\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\"><line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"6\" stroke=\"#f87171\" stroke-width=\"2\"/></pattern></defs>\n");
    svg.push_str(&format!(
        "<text x=\"{PAD}\" y=\"26\" font-size=\"16\" fill=\"#0f172a\">Palpa · {}</text>\n",
        esc(title)
    ));

    // Status line: a draft says so in the header as well as in the watermark.
    let (badge, badge_fill, subtitle) = match stamp {
        SheetStamp::Draft { reason } => (
            "草案 · DRAFT",
            "#b45309",
            format!("{reason} · 此图仅供审阅，不得作为正式成果"),
        ),
        SheetStamp::Confirmed { selection } => (
            "已复核 · 选案",
            "#15803d",
            format!("独立复核通过 · 选择记录 {selection}"),
        ),
    };
    svg.push_str(&format!(
        "<text x=\"{:.0}\" y=\"26\" font-size=\"12\" font-weight=\"600\" fill=\"{badge_fill}\" text-anchor=\"end\">{}</text>\n",
        sheet_w - PAD,
        esc(badge)
    ));
    svg.push_str(&format!(
        "<text x=\"{PAD}\" y=\"46\" font-size=\"11\" fill=\"#475569\">{}</text>\n",
        esc(&subtitle)
    ));

    for (i, panel) in panels.iter().enumerate() {
        let tx = PAD + i as f64 * (PANEL_W + GAP);
        let ty = TITLE_H;
        svg.push_str(&panel_svg(
            &scene, band, demand, locks, panel, tx, ty, content_h,
        ));
    }
    for (i, (from, to, diff)) in diff_panels.iter().enumerate() {
        let tx = PAD + (panels.len() + i) as f64 * (PANEL_W + GAP);
        svg.push_str(&diff_panel_svg(
            &scene,
            band,
            from,
            to,
            diff,
            tx,
            TITLE_H,
            content_h,
        ));
    }
    // Draft watermark last, so it covers the panels: a screenshot of a draft is
    // still a draft (PRD F6). Low opacity keeps room labels readable.
    if !stamp.is_confirmed() {
        let cx = sheet_w / 2.0;
        let cy = TITLE_H + content_h / 2.0;
        let size = (sheet_w / 16.0).clamp(44.0, 88.0);
        svg.push_str(&format!(
            "<text x=\"{cx:.0}\" y=\"{cy:.0}\" transform=\"rotate(-18 {cx:.0} {cy:.0})\" text-anchor=\"middle\" font-size=\"{size:.0}\" font-weight=\"700\" letter-spacing=\"8\" fill=\"#0f172a\" opacity=\"0.10\">草案 · DRAFT</text>\n"
        ));
    }
    svg.push_str("</svg>\n");
    svg
}

/// A baseline band with two schemes overlaid: solid = reference, dashed =
/// alternative. The difference is visible where walls move.
fn diff_panel_svg(
    scene: &Scene,
    band: &Band,
    from: &Candidate,
    to: &Candidate,
    diff: &crate::diff::CandidateDiff,
    tx: f64,
    ty: f64,
    content_h: f64,
) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "<g transform=\"translate({tx:.1},{ty:.1})\">\n"
    ));
    let north = band.south_y + band.depth_mm;
    s.push_str(&format!(
        "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#f8fafc\" stroke=\"#334155\" stroke-width=\"1\"/>\n",
        scene.x(band.x0),
        scene.y(north),
        (band.x1 - band.x0) * scene.scale,
        band.depth_mm * scene.scale
    ));
    if band.corridor_y.1 <= band.south_y {
        let (cy0, cy1) = band.corridor_y;
        s.push_str(&format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#e2e8f0\" stroke=\"#94a3b8\" stroke-width=\"0.5\"/>\n",
            scene.x(band.x0),
            scene.y(cy1),
            (band.x1 - band.x0) * scene.scale,
            (cy1 - cy0) * scene.scale
        ));
    }
    for (wx0, wx1) in &band.window {
        s.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#0284c7\" stroke-width=\"6\" stroke-linecap=\"round\"/>\n",
            scene.x(*wx0),
            scene.y(north),
            scene.x(*wx1),
            scene.y(north)
        ));
    }
    for obstacle in &band.obstacles {
        s.push_str(&format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"url(#hatch)\" stroke=\"#dc2626\" stroke-width=\"1\"/>\n",
            scene.x(obstacle.x0),
            scene.y(obstacle.y1),
            (obstacle.x1 - obstacle.x0) * scene.scale,
            (obstacle.y1 - obstacle.y0) * scene.scale
        ));
    }

    let rect = |rooms: &Candidate, stroke: &str, dash: &str, out: &mut String| {
        for room in &rooms.rooms {
            out.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"2\"{dash}/>\n",
                scene.x(room.x0),
                scene.y(north),
                (room.x1 - room.x0) * scene.scale,
                band.depth_mm * scene.scale
            ));
        }
    };
    rect(from, "#1d4ed8", "", &mut s);
    rect(to, "#dc2626", " stroke-dasharray=\"6 4\"", &mut s);

    for change in &diff.rooms {
        let (Some((x0, x1)), Some((y0, y1))) = (change.before, change.after) else {
            continue;
        };
        let cx = scene.x(((x0 + x1) / 2.0 + (y0 + y1) / 2.0) / 2.0);
        let cy = scene.y(band.south_y + band.depth_mm / 2.0);
        s.push_str(&format!(
            "<text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"12\" font-weight=\"600\" fill=\"#0f172a\" text-anchor=\"middle\">{}</text>\n",
            cy - 8.0,
            esc(&change.id)
        ));
        if change.width_delta_mm.abs() > 0.5 {
            s.push_str(&format!(
                "<text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"#7c3aed\" text-anchor=\"middle\">{:+.0} mm</text>\n",
                cy + 8.0,
                change.width_delta_mm
            ));
        }
    }

    s.push_str(&format!(
        "<text x=\"0\" y=\"-12\" font-size=\"12.5\" font-weight=\"600\" fill=\"#0f172a\">差异 #{}→#{}</text>\n",
        diff.from, diff.to
    ));
    let moved: Vec<&str> = diff
        .rooms
        .iter()
        .filter(|room| room.moved)
        .map(|room| room.id.as_str())
        .collect();
    let caption = [
        format!(
            "净 {:+.2} m² · 隔墙 {:+.2} m² · 效率 {:+.2} % · 偏好 {:+.0}",
            diff.net_area_delta_m2,
            diff.partition_area_delta_m2,
            diff.efficiency_delta * 100.0,
            diff.preference_delta
        ),
        if moved.is_empty() {
            "墙位不变".to_string()
        } else {
            format!("移动：{}", moved.join(" "))
        },
    ];
    let mut cy = content_h + 22.0;
    for line in &caption {
        for piece in wrap(line, 40) {
            s.push_str(&format!(
                "<text x=\"0\" y=\"{cy:.1}\" font-size=\"10.5\" fill=\"#334155\">{}</text>\n",
                esc(&piece)
            ));
            cy += LINE_H;
        }
    }
    s.push_str("</g>\n");
    s
}

#[allow(clippy::too_many_arguments)]
fn panel_svg(
    scene: &Scene,
    band: &Band,
    demand: &Demand,
    locks: &[Lock],
    panel: &Panel,
    tx: f64,
    ty: f64,
    content_h: f64,
) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "<g transform=\"translate({tx:.1},{ty:.1})\">\n"
    ));

    // Band outline (rooms span y = 0..depth).
    s.push_str(&format!(
        "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#f8fafc\" stroke=\"#334155\" stroke-width=\"1\"/>\n",
        scene.x(band.x0),
        scene.y(band.south_y + band.depth_mm),
        (band.x1 - band.x0) * scene.scale,
        band.depth_mm * scene.scale
    ));

    // Corridor below the band.
    if band.corridor_y.1 <= 0.0 {
        let cy0 = band.corridor_y.0;
        let cy1 = band.corridor_y.1;
        s.push_str(&format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#e2e8f0\" stroke=\"#94a3b8\" stroke-width=\"0.5\"/>\n",
            scene.x(band.x0),
            scene.y(cy1),
            (band.x1 - band.x0) * scene.scale,
            (cy1 - cy0) * scene.scale
        ));
        s.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"#475569\" text-anchor=\"middle\">走廊</text>\n",
            scene.x((band.x0 + band.x1) / 2.0),
            scene.y((cy0 + cy1) / 2.0) + 4.0
        ));
        // Entry marker: a filled dot on the corridor centreline.
        let entry_y = (cy0 + cy1) / 2.0;
        s.push_str(&format!(
            "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"4\" fill=\"#16a34a\"/>\n<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"#166534\">入口</text>\n",
            scene.x(band.entry_x),
            scene.y(entry_y),
            scene.x(band.entry_x) + 8.0,
            scene.y(entry_y) + 4.0
        ));
    }

    // North window segment.
    for (wx0, wx1) in &band.window {
        s.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#0284c7\" stroke-width=\"6\" stroke-linecap=\"round\"/>\n",
            scene.x(*wx0),
            scene.y(band.south_y + band.depth_mm),
            scene.x(*wx1),
            scene.y(band.south_y + band.depth_mm)
        ));
        s.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"#075985\" text-anchor=\"middle\">窗</text>\n",
            scene.x((*wx0 + *wx1) / 2.0),
            scene.y(band.south_y + band.depth_mm) + 15.0
        ));
    }

    // Obstacles.
    for obstacle in &band.obstacles {
        s.push_str(&format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"url(#hatch)\" stroke=\"#dc2626\" stroke-width=\"1\"/>\n",
            scene.x(obstacle.x0),
            scene.y(obstacle.y1),
            (obstacle.x1 - obstacle.x0) * scene.scale,
            (obstacle.y1 - obstacle.y0) * scene.scale
        ));
        s.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"#991b1b\" text-anchor=\"middle\">{}</text>\n",
            scene.x((obstacle.x0 + obstacle.x1) / 2.0),
            scene.y(obstacle.y1) + 10.0,
            esc(&obstacle.id)
        ));
    }

    // Locked outlines on the baseline: dashed, with the lock id.
    if panel.candidate.is_none() {
        for lock in locks {
            s.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"none\" stroke=\"#7c3aed\" stroke-width=\"2\" stroke-dasharray=\"6 4\"/>\n",
                scene.x(lock.x0),
                scene.y(band.south_y + band.depth_mm),
                (lock.x1 - lock.x0) * scene.scale,
                band.depth_mm * scene.scale
            ));
            s.push_str(&format!(
                "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"#5b21b6\" text-anchor=\"middle\">锁 lock:{}</text>\n",
                scene.x((lock.x0 + lock.x1) / 2.0),
                scene.y(band.south_y + band.depth_mm) + 15.0,
                esc(&lock.room_id)
            ));
        }
    }

    // Rooms of a candidate.
    let palette = ["#dbeafe", "#fef3c7", "#dcfce7"];
    if let Some(candidate) = panel.candidate {
        for (i, room) in candidate.rooms.iter().enumerate() {
            let fill = palette[i % palette.len()];
            s.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{fill}\" stroke=\"#64748b\" stroke-width=\"0.8\"/>\n",
                scene.x(room.x0),
                scene.y(band.south_y + band.depth_mm),
                (room.x1 - room.x0) * scene.scale,
                band.depth_mm * scene.scale
            ));
            let cx = scene.x((room.x0 + room.x1) / 2.0);
            let cy = scene.y(band.south_y + band.depth_mm / 2.0);
            s.push_str(&format!(
                "<text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"13\" font-weight=\"600\" fill=\"#0f172a\" text-anchor=\"middle\">{}</text>\n",
                cy - 8.0,
                esc(&room.id)
            ));
            s.push_str(&format!(
                "<text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"10.5\" fill=\"#334155\" text-anchor=\"middle\">{:.2} m²</text>\n",
                cy + 8.0,
                room.net_area_m2
            ));
            s.push_str(&format!(
                "<text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"#475569\" text-anchor=\"middle\">净宽 {:.0}</text>\n",
                cy + 22.0,
                room.net_width_mm
            ));
            if room.window_mm > 0.0 {
                s.push_str(&format!(
                    "<text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"#0369a1\" text-anchor=\"middle\">临窗 {:.0}</text>\n",
                    cy + 35.0,
                    room.window_mm
                ));
            }
            door_glyph(&mut s, scene, room, demand.door_mm);
        }
    }

    // Blocked doors from an infeasible report.
    for (x, label) in &panel.blocked {
        let px = scene.x(*x);
        let py = scene.south_y_px();
        s.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#dc2626\" stroke-width=\"2\"/>\n<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#dc2626\" stroke-width=\"2\"/>\n",
            px - 5.0, py - 5.0, px + 5.0, py + 5.0,
            px - 5.0, py + 5.0, px + 5.0, py - 5.0
        ));
        s.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"#b91c1c\" text-anchor=\"middle\">{} 不可达</text>\n",
            px,
            py + 26.0,
            esc(label)
        ));
    }

    // Panel title above the drawing, caption below it.
    s.push_str(&format!(
        "<text x=\"0\" y=\"-12\" font-size=\"12.5\" font-weight=\"600\" fill=\"#0f172a\">{}</text>\n",
        esc(&panel.title)
    ));
    let mut cy = content_h + 22.0;
    for line in &panel.caption {
        for piece in wrap(line, 96) {
            s.push_str(&format!(
                "<text x=\"0\" y=\"{cy:.1}\" font-size=\"10.5\" fill=\"#334155\">{}</text>\n",
                esc(&piece)
            ));
            cy += LINE_H;
        }
    }

    s.push_str("</g>\n");
    s
}

fn door_glyph(s: &mut String, scene: &Scene, room: &PlacedRoom, door_mm: f64) {
    let half = door_mm / 2.0;
    let y = scene.south_y_px();
    let x0 = scene.x(room.door_x - half);
    let x1 = scene.x(room.door_x + half);
    let width = (x1 - x0).max(8.0);
    if room.door_reachable {
        // Opening in the south wall plus a quarter-circle leaf.
        s.push_str(&format!(
            "<line x1=\"{x0:.1}\" y1=\"{y:.1}\" x2=\"{x1:.1}\" y2=\"{y:.1}\" stroke=\"#ffffff\" stroke-width=\"4\"/>\n"
        ));
        s.push_str(&format!(
            "<path d=\"M {x0:.1} {:.1} A {width:.1} {width:.1} 0 0 1 {x1:.1} {y:.1}\" fill=\"none\" stroke=\"#334155\" stroke-width=\"1\"/>\n",
            y - width
        ));
        s.push_str(&format!(
            "<line x1=\"{x0:.1}\" y1=\"{y:.1}\" x2=\"{x0:.1}\" y2=\"{:.1}\" stroke=\"#334155\" stroke-width=\"1.2\"/>\n",
            y - width
        ));
    } else {
        s.push_str(&format!(
            "<line x1=\"{x0:.1}\" y1=\"{y:.1}\" x2=\"{x1:.1}\" y2=\"{y:.1}\" stroke=\"#dc2626\" stroke-width=\"3\"/>\n"
        ));
        let cx = scene.x(room.door_x);
        s.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#dc2626\" stroke-width=\"2\"/>\n<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#dc2626\" stroke-width=\"2\"/>\n",
            cx - 5.0, y - 5.0, cx + 5.0, y + 5.0,
            cx - 5.0, y + 5.0, cx + 5.0, y - 5.0
        ));
        if let Some(blocker) = &room.blocked_by {
            s.push_str(&format!(
                "<text x=\"{cx:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"#b91c1c\" text-anchor=\"middle\">{}</text>\n",
                y + 26.0,
                esc(blocker)
            ));
        }
    }
}

fn blocked_doors(issues: &[Issue]) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    for issue in issues {
        let Some(list) = issue.evidence["blocked_doors"].as_array() else {
            continue;
        };
        for door in list {
            if let Some(x) = door["door_center_x"].as_f64() {
                out.push((x, door["room"].as_str().unwrap_or("?").to_string()));
            }
        }
    }
    out
}

/// Room rows for the delivery package: one row per room of every candidate.
pub fn rooms_csv(cases: &[(&str, &Outcome)]) -> String {
    let header = "case,status,candidate,order,room,kind,x0_mm,x1_mm,net_width_mm,net_area_m2,window_mm,door_center_x_mm,door_reachable,blocked_by";
    let mut out = format!("{header}\n");
    for (case, outcome) in cases {
        match outcome {
            Outcome::Feasible(candidates) => {
                for (i, candidate) in candidates.iter().enumerate() {
                    for room in &candidate.rooms {
                        let row = vec![
                            case.to_string(),
                            "feasible".to_string(),
                            (i + 1).to_string(),
                            candidate.order.join(" "),
                            room.id.clone(),
                            room.kind.label().to_string(),
                            format!("{:.0}", room.x0),
                            format!("{:.0}", room.x1),
                            format!("{:.0}", room.net_width_mm),
                            format!("{:.2}", room.net_area_m2),
                            format!("{:.0}", room.window_mm),
                            format!("{:.0}", room.door_x),
                            if room.door_reachable { "true" } else { "false" }.to_string(),
                            room.blocked_by.clone().unwrap_or_default(),
                        ];
                        out.push_str(&join_row(&row));
                    }
                }
            }
            Outcome::Infeasible(issues)
            | Outcome::Unsupported(issues)
            | Outcome::ValidationFailed(issues) => {
                let mut row = vec![case.to_string(), outcome.status().to_string()];
                row.resize(13, String::new());
                row.push(issues.first().map(|i| i.code).unwrap_or("").to_string());
                out.push_str(&join_row(&row));
            }
            Outcome::Unknown { .. } => {
                let mut row = vec![case.to_string(), "unknown".to_string()];
                row.resize(14, String::new());
                out.push_str(&join_row(&row));
            }
        }
    }
    out
}

fn join_row(fields: &[String]) -> String {
    let mut out = fields
        .iter()
        .map(|f| {
            if f.contains(',') || f.contains('"') {
                format!("\"{}\"", f.replace('"', "\"\""))
            } else {
                f.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{prd_case, solve, solve_locked, Lock, Obstacle, Search};

    #[test]
    fn a_locked_scheme_draws_the_lock_on_the_baseline() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let Outcome::Feasible(candidates) = solve(&demand, &band) else {
            panic!("A must be feasible");
        };
        let a = candidates
            .into_iter()
            .find(|c| c.order == ["P", "D1", "D2"])
            .unwrap();
        let lock = Lock::from_candidate(&a, "P").unwrap();
        let mut raised = demand.clone();
        raised.rooms[0].min_width_mm = 4400.0;
        let outcome = solve_locked(
            &raised,
            &band,
            std::slice::from_ref(&lock),
            &Search::default(),
        );
        let svg = sheet_svg(
            &outcome,
            &raised,
            &band,
            std::slice::from_ref(&lock),
            "D",
            &SheetStamp::default(),
        );
        assert!(svg.contains("锁 lock:P"), "lock outline labelled");
        assert!(svg.contains("LOCK_CONFLICT"), "conflict stated");
    }

    #[test]
    fn a_feasible_sheet_draws_baseline_and_candidates() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let outcome = solve(&demand, &band);
        let svg = sheet_svg(&outcome, &demand, &band, &[], "A", &SheetStamp::default());
        assert!(svg.starts_with("<svg"), "valid SVG root");
        assert!(svg.contains("Palpa"), "title");
        assert!(svg.contains("现状"), "baseline panel");
        assert!(svg.contains(">P<"), "room label");
        assert!(svg.contains(">D1<"));
        assert!(svg.contains("70.80 m²"), "candidate total");
        assert!(svg.contains("98.33 %"), "efficiency");
        assert!(svg.contains("窗"), "window segment");
        assert!(svg.contains("走廊"), "corridor");
        assert!(svg.contains("差异 #1→#2"), "difference panel");
        assert!(svg.contains("移动："), "moved rooms are named");
        // Baseline + three candidates + two reference-vs-alternative diffs.
        assert_eq!(svg.matches("<g transform=").count(), 6);
    }

    #[test]
    fn an_infeasible_sheet_marks_blocked_doors() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![Obstacle {
            id: "obs-corridor".into(),
            x0: 5000.0,
            x1: 5100.0,
            y0: -2000.0,
            y1: 0.0,
        }];
        let outcome = solve(&demand, &band);
        let svg = sheet_svg(&outcome, &demand, &band, &[], "E", &SheetStamp::default());
        assert!(svg.contains("CORRIDOR_BLOCKED"));
        assert!(svg.contains("D1 不可达"), "blocked door marked");
        assert!(svg.contains("D2 不可达"));
    }

    #[test]
    fn an_unknown_sheet_states_progress() {
        let (demand, mut band) = prd_case((4000.0, 3900.0, 3900.0));
        band.obstacles = vec![Obstacle {
            id: "obs-corridor".into(),
            x0: 5000.0,
            x1: 5100.0,
            y0: -2000.0,
            y1: 0.0,
        }];
        let outcome = solve_locked(
            &demand,
            &band,
            &[],
            &Search {
                max_layouts: 1,
                time_limit_ms: None,
            },
        );
        let svg = sheet_svg(&outcome, &demand, &band, &[], "F", &SheetStamp::default());
        assert!(svg.contains("unknown"));
        assert!(svg.contains("1 / 6"));
        assert!(svg.contains("无无解证明"));
    }

    #[test]
    fn a_draft_sheet_is_watermarked_and_a_selection_is_not() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let outcome = solve(&demand, &band);
        let draft = sheet_svg(&outcome, &demand, &band, &[], "A", &SheetStamp::draft("未选案"));
        assert!(draft.contains("草案 · DRAFT"), "watermark drawn");
        assert!(draft.contains("不得作为正式成果"), "draft is stated in words");
        assert!(draft.contains("opacity=\"0.10\""), "watermark is a translucent overlay");

        let confirmed = sheet_svg(
            &outcome,
            &demand,
            &band,
            &[],
            "A",
            &SheetStamp::confirmed("job-7#2"),
        );
        assert!(confirmed.contains("已复核 · 选案"), "selection badge");
        assert!(confirmed.contains("job-7#2"), "selection record named");
        assert!(!confirmed.contains("草案 · DRAFT"), "no watermark on a selection");
        assert!(!confirmed.contains("opacity=\"0.10\""), "no overlay on a selection");
    }

    #[test]
    fn csv_has_one_row_per_room_and_a_case_row_otherwise() {
        let (demand, band) = prd_case((4000.0, 3900.0, 3900.0));
        let a = solve(&demand, &band);
        let (demand_c, band_c) = prd_case((4000.0, 4000.0, 4000.0));
        let c = solve(&demand_c, &band_c);
        let csv = rooms_csv(&[("A", &a), ("C", &c)]);
        let lines: Vec<&str> = csv.lines().collect();
        // Header + 3 candidates × 3 rooms + one infeasible case row.
        assert_eq!(lines.len(), 1 + 9 + 1);
        assert!(lines[0].starts_with("case,status,candidate"));
        assert!(lines[1].starts_with("A,feasible,1,P D1 D2,P,"));
        assert!(lines[10].starts_with("C,infeasible"));
    }
}
