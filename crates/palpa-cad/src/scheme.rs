//! F6 scheme layers: a plan scheme as a standalone DXF, on its own layers.
//!
//! This module only knows rectangles, axes and labels — it takes no dependency
//! on the planner, so the solver stays free of CAD code. The caller maps its
//! result into [`Panel`]s and gets one drawing back; writing the file is the
//! `dxf` module's job.
//!
//! Layers are prefixed `PALPA-`, so the scheme can be overlaid on a source
//! drawing without touching its layers. Coordinates are the scheme's own
//! millimetres (origin at the band's south-west corner).

use crate::add_model_entity;
use crate::doc::color::Color;
use crate::doc::{Drawing, EntityKind, HAlign, Line, Text, VAlign};
use crate::geom::Vec3;

/// A rectangle to draw on a layer.
#[derive(Clone, Debug)]
pub struct RectMark {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct RoomMark {
    pub id: String,
    pub x0: f64,
    pub x1: f64,
    pub area_m2: f64,
    pub window_mm: f64,
    pub door_x: f64,
    pub door_mm: f64,
    pub door_reachable: bool,
    pub blocked_by: Option<String>,
}

#[derive(Clone, Debug)]
pub struct BlockedDoor {
    pub x: f64,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct LockMark {
    pub id: String,
    pub x0: f64,
    pub x1: f64,
}

/// One panel: the baseline band or one candidate scheme, already offset in x.
#[derive(Clone, Debug)]
pub struct Panel {
    pub label: String,
    /// Band extent along x (absolute, includes the panel offset).
    pub band: (f64, f64),
    /// Y of the band's south edge in the site's coordinates.
    pub south_y: f64,
    pub depth_mm: f64,
    /// North window segments (disjoint, union of all windows).
    pub windows: Vec<(f64, f64)>,
    pub corridor: Option<(f64, f64)>,
    pub entry_x: Option<f64>,
    pub obstacles: Vec<RectMark>,
    pub locks: Vec<LockMark>,
    pub rooms: Vec<RoomMark>,
    pub blocked_doors: Vec<BlockedDoor>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SchemeReport {
    pub panels: usize,
    pub rooms: usize,
    pub entities: usize,
}

const LAYER_BAND: &str = "PALPA-BAND";
const LAYER_ROOM: &str = "PALPA-ROOM";
const LAYER_DOOR: &str = "PALPA-DOOR";
const LAYER_WINDOW: &str = "PALPA-WINDOW";
const LAYER_TEXT: &str = "PALPA-TEXT";
const LAYER_ISSUE: &str = "PALPA-ISSUE";

/// Build one drawing holding every panel. Layers are fixed and prefixed so an
/// overlay never collides with the source drawing.
pub fn build(panels: &[Panel]) -> Result<(Drawing, SchemeReport), String> {
    let mut drawing = crate::new_drawing();
    for (name, aci) in [
        (LAYER_BAND, 7),
        (LAYER_ROOM, 3),
        (LAYER_DOOR, 5),
        (LAYER_WINDOW, 4),
        (LAYER_TEXT, 2),
        (LAYER_ISSUE, 1),
    ] {
        drawing.ensure_layer(name);
        if let Some(layer) = drawing.layer_mut(name) {
            layer.color = Color::Index(aci);
        }
    }

    let mut report = SchemeReport {
        panels: panels.len(),
        ..Default::default()
    };
    for panel in panels {
        draw_panel(&mut drawing, panel, &mut report)?;
    }
    report.entities = drawing.model.iter().count();
    Ok((drawing, report))
}

fn draw_panel(
    drawing: &mut Drawing,
    panel: &Panel,
    report: &mut SchemeReport,
) -> Result<(), String> {
    let (x0, x1) = panel.band;
    let depth = panel.depth_mm;
    let south = panel.south_y;
    let north = south + depth;

    rect(drawing, LAYER_BAND, x0, south, x1, north)?;
    if let Some((cy0, cy1)) = panel.corridor {
        rect(drawing, LAYER_BAND, x0, cy0.min(cy1), x1, cy0.max(cy1))?;
        if let Some(ex) = panel.entry_x {
            let ey = (cy0 + cy1) / 2.0;
            line(drawing, LAYER_TEXT, ex - 80.0, ey, ex + 80.0, ey)?;
            text(drawing, LAYER_TEXT, ex + 120.0, ey - 100.0, 220.0, "入口")?;
        }
    }
    for (wx0, wx1) in &panel.windows {
        let (wx0, wx1) = (*wx0, *wx1);
        line(drawing, LAYER_WINDOW, wx0, north - 60.0, wx1, north - 60.0)?;
        line(drawing, LAYER_WINDOW, wx0, north - 60.0, wx0, north)?;
        line(drawing, LAYER_WINDOW, wx1, north - 60.0, wx1, north)?;
        text(
            drawing,
            LAYER_TEXT,
            (wx0 + wx1) / 2.0 - 200.0,
            north - 420.0,
            220.0,
            "窗",
        )?;
    }
    for obstacle in &panel.obstacles {
        rect(
            drawing,
            LAYER_ISSUE,
            obstacle.x0,
            obstacle.y0,
            obstacle.x1,
            obstacle.y1,
        )?;
        text(
            drawing,
            LAYER_ISSUE,
            obstacle.x0,
            obstacle.y1 + 120.0,
            200.0,
            &obstacle.label,
        )?;
    }
    for lock in &panel.locks {
        rect(drawing, LAYER_ISSUE, lock.x0, south, lock.x1, north)?;
        text(
            drawing,
            LAYER_ISSUE,
            (lock.x0 + lock.x1) / 2.0 - 350.0,
            south + depth / 2.0,
            240.0,
            &format!("锁 lock:{}", lock.id),
        )?;
    }

    for room in &panel.rooms {
        rect(drawing, LAYER_ROOM, room.x0, south, room.x1, north)?;
        let cx = (room.x0 + room.x1) / 2.0;
        text(
            drawing,
            LAYER_TEXT,
            cx - 120.0,
            south + depth / 2.0 + 300.0,
            320.0,
            &room.id,
        )?;
        text(
            drawing,
            LAYER_TEXT,
            cx - 420.0,
            south + depth / 2.0 - 100.0,
            230.0,
            &format!("{:.2} m²", room.area_m2),
        )?;
        if room.window_mm > 0.0 {
            text(
                drawing,
                LAYER_TEXT,
                cx - 520.0,
                south + depth / 2.0 - 520.0,
                210.0,
                &format!("临窗 {:.0}", room.window_mm),
            )?;
        }
        draw_door(drawing, room, south)?;
        report.rooms += 1;
    }
    for blocked in &panel.blocked_doors {
        cross(drawing, LAYER_ISSUE, blocked.x, south, 150.0)?;
        text(
            drawing,
            LAYER_ISSUE,
            blocked.x - 380.0,
            south - 420.0,
            210.0,
            &blocked.label,
        )?;
    }

    text(
        drawing,
        LAYER_TEXT,
        x0,
        north + 700.0,
        360.0,
        &panel.label,
    )?;
    let mut y = panel.corridor.map(|(cy0, _)| cy0).unwrap_or(south) - 600.0;
    for note in &panel.notes {
        text(drawing, LAYER_TEXT, x0, y, 220.0, note)?;
        y -= 320.0;
    }
    Ok(())
}

fn draw_door(drawing: &mut Drawing, room: &RoomMark, south: f64) -> Result<(), String> {
    let half = room.door_mm / 2.0;
    let hinge = room.door_x - half;
    let jamb = room.door_x + half;
    let layer = if room.door_reachable {
        LAYER_DOOR
    } else {
        LAYER_ISSUE
    };
    // Leaf into the room plus the chord back to the far jamb.
    line(drawing, layer, hinge, south, hinge, south + room.door_mm)?;
    line(
        drawing,
        layer,
        hinge,
        south + room.door_mm,
        jamb,
        south,
    )?;
    if !room.door_reachable {
        cross(drawing, LAYER_ISSUE, room.door_x, south, 150.0)?;
        let label = match &room.blocked_by {
            Some(blocker) => format!("{} 不可达（{}）", room.id, blocker),
            None => format!("{} 不可达", room.id),
        };
        text(
            drawing,
            LAYER_ISSUE,
            room.door_x - 380.0,
            south - 420.0,
            210.0,
            &label,
        )?;
    }
    Ok(())
}

fn rect(
    drawing: &mut Drawing,
    layer: &str,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
) -> Result<(), String> {
    line(drawing, layer, x0, y0, x1, y0)?;
    line(drawing, layer, x1, y0, x1, y1)?;
    line(drawing, layer, x1, y1, x0, y1)?;
    line(drawing, layer, x0, y1, x0, y0)
}

fn line(
    drawing: &mut Drawing,
    layer: &str,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
) -> Result<(), String> {
    add_model_entity(
        drawing,
        layer,
        EntityKind::Line(Line {
            a: Vec3::new(x0, y0, 0.0),
            b: Vec3::new(x1, y1, 0.0),
        }),
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// A pair of diagonal strokes; the file-format equivalent of the sheet's X.
fn cross(
    drawing: &mut Drawing,
    layer: &str,
    x: f64,
    y: f64,
    arm: f64,
) -> Result<(), String> {
    line(drawing, layer, x - arm, y - arm, x + arm, y + arm)?;
    line(drawing, layer, x - arm, y + arm, x + arm, y - arm)
}

fn text(
    drawing: &mut Drawing,
    layer: &str,
    x: f64,
    y: f64,
    height: f64,
    value: &str,
) -> Result<(), String> {
    add_model_entity(
        drawing,
        layer,
        EntityKind::Text(Text {
            insert: Vec3::new(x, y, 0.0),
            align_pt: None,
            height,
            value: value.to_string(),
            rotation: 0.0,
            width_factor: 1.0,
            oblique: 0.0,
            style: "Standard".into(),
            halign: HAlign::Left,
            valign: VAlign::Baseline,
        }),
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(id: &str, x0: f64, x1: f64) -> RoomMark {
        RoomMark {
            id: id.into(),
            x0,
            x1,
            area_m2: (x1 - x0) * 6000.0 / 1_000_000.0,
            window_mm: 0.0,
            door_x: (x0 + x1) / 2.0,
            door_mm: 1000.0,
            door_reachable: true,
            blocked_by: None,
        }
    }

    #[test]
    fn scheme_layers_carry_band_rooms_and_doors() {
        let panel = Panel {
            label: "#1 P D1".into(),
            band: (0.0, 8000.0),
            south_y: 0.0,
            depth_mm: 6000.0,
            windows: vec![(0.0, 3900.0)],
            corridor: Some((-2000.0, 0.0)),
            entry_x: Some(0.0),
            obstacles: Vec::new(),
            locks: Vec::new(),
            rooms: vec![room("P", 0.0, 4000.0), room("D1", 4100.0, 8000.0)],
            blocked_doors: Vec::new(),
            notes: vec!["净 47.70 m²".into()],
        };
        let (drawing, report) = build(&[panel]).expect("scheme builds");
        assert_eq!(report.panels, 1);
        assert_eq!(report.rooms, 2);
        for layer in [
            LAYER_BAND,
            LAYER_ROOM,
            LAYER_DOOR,
            LAYER_WINDOW,
            LAYER_TEXT,
            LAYER_ISSUE,
        ] {
            assert!(drawing.layer(layer).is_some(), "{layer} exists");
        }
        // Band + corridor + window ticks + 2 room rectangles + 2 doors + labels.
        let entities: Vec<_> = drawing.model.iter().collect();
        assert!(entities.len() > 30, "{} entities", entities.len());
        assert_eq!(
            entities
                .iter()
                .filter(|e| e.common.layer == LAYER_ROOM)
                .count(),
            8,
            "two room rectangles"
        );
    }
}
