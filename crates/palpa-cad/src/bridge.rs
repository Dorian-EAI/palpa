//! Bridge: acadrust's entity stream → cadcraft's `Drawing`.
//!
//! acadrust owns the DWG file format; `cadcraft-doc` owns the editing model
//! (layers, blocks, transforms, copy-on-write stores). Palpa needs both: read
//! with acadrust, then reason and edit on a drawing database. This module is
//! the single conversion between them.
//!
//! Rules:
//! - Handles are preserved, so an IR handle and a `Drawing` handle are the same
//!   number and a diff can pair them.
//! - Block membership comes from `BlockRecord::entity_handles` — the same list
//!   acadrust's own `model_space_entities` uses — not from owner guesses.
//! - Anything without a mapping is counted in [`BridgeReport::skipped`], never
//!   silently turned into a placeholder: an empty DXF record is worse than an
//!   honest gap.

use acadrust::{
    CadDocument, Color as SourceColor, EntityType, LineWeight as SourceLineWeight,
};
use acadrust::entities::EntityCommon;
use cadcraft_doc::{
    color::{Color, Rgb},
    geom::{Vec3, Vec2, PolyVertex},
    Arc, Block, Circle, Common, Drawing, Ellipse, Entity, EntityKind, Handle, HAlign, Insert, Line,
    Linetype, Lineweight, LwPolyline, MText, Point, Polyline3d, Text, TextStyle, VAlign, DashElement,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc as Shared;

/// What the conversion did, so the caller can report coverage honestly.
#[derive(Debug, Default, Clone)]
pub struct BridgeReport {
    /// Entities read from the source document, all spaces.
    pub source_entities: usize,
    /// Entities written to model space.
    pub model_entities: usize,
    /// Entities written into block definitions.
    pub block_entities: usize,
    /// Block definitions created.
    pub blocks: usize,
    /// Layers carried over.
    pub layers: usize,
    /// Linetypes carried over.
    pub linetypes: usize,
    /// Text styles carried over.
    pub text_styles: usize,
    /// Mapped entity count by DXF type name (LINE, TEXT, …).
    pub mapped: BTreeMap<String, usize>,
    /// Entity count by type that has no mapping in the substrate yet.
    pub skipped: BTreeMap<String, usize>,
}

impl BridgeReport {
    /// Total mapped entities.
    pub fn mapped_total(&self) -> usize {
        self.mapped.values().sum()
    }

    /// Total skipped entities.
    pub fn skipped_total(&self) -> usize {
        self.skipped.values().sum()
    }
}

/// A converted drawing plus its coverage report.
pub struct Bridge {
    pub drawing: Drawing,
    pub report: BridgeReport,
}

/// Convert an acadrust document into the CAD substrate.
pub fn from_acadrust(src: &CadDocument) -> Bridge {
    let mut drawing = Drawing::new_metric();
    let mut report = BridgeReport::default();

    for layer in src.layers.iter() {
        drawing.ensure_layer(&layer.name);
        if let Some(dst) = drawing.layer_mut(&layer.name) {
            dst.color = map_color(&layer.color);
            dst.on = !layer.flags.off;
            dst.frozen = layer.flags.frozen;
            dst.locked = layer.flags.locked;
        }
        report.layers += 1;
    }

    // Linetypes and text styles are references, not decoration: an entity whose
    // linetype or style is missing from the tables is repaired away by every
    // DXF reader (ezdxf reports `UNDEFINED_LINETYPE` per entity).
    for lt in src.line_types.iter() {
        let mapped = Linetype {
            name: lt.name.clone(),
            description: lt.description.clone(),
            pattern: lt
                .elements
                .iter()
                .map(|e| DashElement::dash(e.length))
                .collect(),
        };
        match drawing
            .linetypes
            .iter_mut()
            .find(|x| x.name.eq_ignore_ascii_case(&mapped.name))
        {
            Some(slot) => *slot = mapped,
            None => drawing.linetypes.push(mapped),
        }
        report.linetypes += 1;
    }

    for ts in src.text_styles.iter() {
        let mapped = TextStyle {
            name: ts.name.clone(),
            font: if ts.true_type_font.is_empty() {
                ts.font_file.clone()
            } else {
                ts.true_type_font.clone()
            },
            big_font: ts.big_font_file.clone(),
            height: ts.height,
            width_factor: ts.width_factor,
            oblique: ts.oblique_angle,
            ..Default::default()
        };
        match drawing
            .text_styles
            .iter_mut()
            .find(|x| x.name.eq_ignore_ascii_case(&mapped.name))
        {
            Some(slot) => *slot = mapped,
            None => drawing.text_styles.push(mapped),
        }
        report.text_styles += 1;
    }

    // Entity handle → owning block, for every block that is not a layout.
    let mut block_of: HashMap<u64, String> = HashMap::new();
    for rec in src.block_records.iter() {
        if is_layout(&rec.name) {
            continue;
        }
        for h in &rec.entity_handles {
            block_of.insert(h.value(), rec.name.clone());
        }
    }

    // Blocks first, so inserts resolve even when a definition is empty.
    for rec in src.block_records.iter() {
        if is_layout(&rec.name) {
            continue;
        }
        let mut b = Block::new(&rec.name);
        b.base = Vec3::new(rec.base_point.x, rec.base_point.y, rec.base_point.z);
        drawing.blocks.insert(rec.name.clone(), Shared::new(b));
        report.blocks += 1;
    }

    let mut handseed = drawing.handseed;
    for ent in src.entities() {
        report.source_entities += 1;
        let src_common = ent.common();
        handseed = handseed.max(src_common.handle.value());

        let Some(kind) = map_kind(ent) else {
            *report
                .skipped
                .entry(type_name(ent).to_string())
                .or_insert(0) += 1;
            continue;
        };

        let common = map_common(src_common, thickness(ent));
        // A layer the table omits still has to exist, or the DXF writer emits a
        // dangling reference.
        drawing.ensure_layer(&common.layer);
        let entity = Entity {
            handle: Handle(src_common.handle.value()),
            common,
            kind,
        };
        match block_of.get(&src_common.handle.value()) {
            Some(name) if drawing.blocks.contains_key(name) => {
                let block = Shared::make_mut(drawing.blocks.get_mut(name).expect("checked above"));
                block.entities.push(entity);
                report.block_entities += 1;
            }
            _ => {
                drawing.model.push(entity);
                report.model_entities += 1;
            }
        }
        *report.mapped.entry(type_name(ent).to_string()).or_insert(0) += 1;
    }
    drawing.bump_handseed(Handle(handseed));

    Bridge { drawing, report }
}

/// `*Model_Space`, `*Paper_Space`, `*Paper_Space0` … are layout containers, not
/// user blocks. The DWG reader keeps the file's own casing (`*MODEL_SPACE`), so
/// the test is case-insensitive.
fn is_layout(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("*MODEL_SPACE") || upper.starts_with("*PAPER_SPACE")
}

fn v3(v: acadrust::types::Vector3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn map_color(c: &SourceColor) -> Color {
    match c {
        SourceColor::ByBlock => Color::ByBlock,
        SourceColor::Index(i) => Color::Index(*i),
        SourceColor::Rgb { r, g, b } => Color::True(Rgb(*r, *g, *b)),
        // `ByLayer` and `None` both mean "take the layer's colour" here.
        SourceColor::ByLayer | SourceColor::None => Color::ByLayer,
    }
}

fn map_lineweight(w: SourceLineWeight) -> Lineweight {
    match w {
        SourceLineWeight::ByLayer => Lineweight::ByLayer,
        SourceLineWeight::ByBlock => Lineweight::ByBlock,
        SourceLineWeight::Default => Lineweight::Default,
        SourceLineWeight::Value(v) => Lineweight::Mm100(v.clamp(0, 211) as u16),
    }
}

fn map_common(src: &EntityCommon, thickness: f64) -> Common {
    Common {
        layer: if src.layer.is_empty() {
            "0".to_string()
        } else {
            src.layer.clone()
        },
        color: map_color(&src.color),
        linetype: if src.linetype.is_empty() {
            "ByLayer".to_string()
        } else {
            src.linetype.clone()
        },
        lineweight: map_lineweight(src.line_weight),
        ltscale: if src.linetype_scale > 0.0 {
            src.linetype_scale
        } else {
            1.0
        },
        visible: !src.invisible,
        thickness,
        ..Default::default()
    }
}

/// Extrusion depth, carried on the entity kind in acadrust and on `Common` in
/// the substrate.
fn thickness(ent: &EntityType) -> f64 {
    match ent {
        EntityType::Line(e) => e.thickness,
        EntityType::Circle(e) => e.thickness,
        EntityType::Arc(e) => e.thickness,
        EntityType::Point(e) => e.thickness,
        EntityType::LwPolyline(e) => e.thickness,
        _ => 0.0,
    }
}

fn halign(h: acadrust::entities::text::TextHorizontalAlignment) -> HAlign {
    use acadrust::entities::text::TextHorizontalAlignment as H;
    match h {
        H::Left => HAlign::Left,
        H::Center => HAlign::Center,
        H::Right => HAlign::Right,
        H::Aligned => HAlign::Aligned,
        H::Middle => HAlign::Middle,
        H::Fit => HAlign::Fit,
    }
}

fn valign(v: acadrust::entities::text::TextVerticalAlignment) -> VAlign {
    use acadrust::entities::text::TextVerticalAlignment as V;
    match v {
        V::Baseline => VAlign::Baseline,
        V::Bottom => VAlign::Bottom,
        V::Middle => VAlign::Middle,
        V::Top => VAlign::Top,
    }
}

fn map_kind(ent: &EntityType) -> Option<EntityKind> {
    Some(match ent {
        EntityType::Line(e) => EntityKind::Line(Line {
            a: v3(e.start),
            b: v3(e.end),
        }),
        EntityType::Point(e) => EntityKind::Point(Point {
            p: v3(e.location),
            angle: e.x_axis_angle,
        }),
        EntityType::Circle(e) => EntityKind::Circle(Circle {
            center: v3(e.center),
            radius: e.radius,
        }),
        EntityType::Arc(e) => EntityKind::Arc(Arc {
            center: v3(e.center),
            radius: e.radius,
            start: e.start_angle,
            end: e.end_angle,
        }),
        EntityType::Ellipse(e) => EntityKind::Ellipse(Ellipse {
            center: v3(e.center),
            major: v3(e.major_axis),
            ratio: e.minor_axis_ratio,
            start: e.start_parameter,
            end: e.end_parameter,
        }),
        EntityType::LwPolyline(e) => EntityKind::LwPolyline(LwPolyline {
            vertices: e
                .vertices
                .iter()
                .map(|v| PolyVertex {
                    p: Vec2::new(v.location.x, v.location.y),
                    bulge: v.bulge,
                    start_width: v.start_width,
                    end_width: v.end_width,
                })
                .collect(),
            closed: e.is_closed,
            const_width: e.constant_width,
            elevation: e.elevation,
            plinegen: e.plinegen,
        }),
        // Heavy 2D/3D polylines have no 2D counterpart in the substrate; they
        // keep their vertices in a 3D polyline so the geometry is not lost.
        EntityType::Polyline(e) => EntityKind::Polyline3d(Polyline3d {
            points: e.vertices.iter().map(|v| v3(v.location)).collect(),
            closed: e.flags.is_closed(),
        }),
        EntityType::Text(e) => EntityKind::Text(Text {
            insert: v3(e.insertion_point),
            align_pt: e.alignment_point.map(v3),
            height: e.height,
            value: e.value.clone(),
            rotation: e.rotation,
            width_factor: if e.width_factor > 0.0 {
                e.width_factor
            } else {
                1.0
            },
            oblique: e.oblique_angle,
            style: e.style.clone(),
            halign: halign(e.horizontal_alignment),
            valign: valign(e.vertical_alignment),
        }),
        EntityType::MText(e) => EntityKind::MText(MText {
            insert: v3(e.insertion_point),
            height: e.height,
            width: e.rectangle_width,
            attach: e.attachment_point as u8,
            rotation: e.rotation,
            style: e.style.clone(),
            contents: e.value.clone(),
            line_spacing: if e.line_spacing_factor > 0.0 {
                e.line_spacing_factor
            } else {
                1.0
            },
            line_spacing_exact: false,
            columns: None,
        }),
        EntityType::Insert(e) => EntityKind::Insert(Insert {
            block: e.block_name.clone(),
            insert: v3(e.insert_point),
            scale: Vec3::new(e.x_scale(), e.y_scale(), e.z_scale()),
            rotation: e.rotation,
            attribs: Vec::new(),
            cols: u32::from(e.column_count.max(1)),
            rows: u32::from(e.row_count.max(1)),
            col_spacing: e.column_spacing,
            row_spacing: e.row_spacing,
        }),
        _ => return None,
    })
}

/// DXF type name, for reports. Tianzheng proxy objects land on
/// `ACAD_PROXY_ENTITY` / their class name.
pub fn type_name(ent: &EntityType) -> &str {
    match ent {
        EntityType::Line(_) => "LINE",
        EntityType::Point(_) => "POINT",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Arc(_) => "ARC",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::LwPolyline(_) => "LWPOLYLINE",
        EntityType::Polyline(_) => "POLYLINE",
        EntityType::Polyline2D(_) => "POLYLINE2D",
        EntityType::Polyline3D(_) => "POLYLINE3D",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::Insert(_) => "INSERT",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Hatch(_) => "HATCH",
        EntityType::Dimension(_) => "DIMENSION",
        EntityType::Leader(_) => "LEADER",
        EntityType::MultiLeader(_) => "MULTILEADER",
        EntityType::Solid(_) => "SOLID",
        EntityType::Face3D(_) => "3DFACE",
        EntityType::Ray(_) => "RAY",
        EntityType::XLine(_) => "XLINE",
        EntityType::Viewport(_) => "VIEWPORT",
        EntityType::AttributeDefinition(_) => "ATTDEF",
        EntityType::AttributeEntity(_) => "ATTRIB",
        EntityType::Block(_) => "BLOCK",
        EntityType::BlockEnd(_) => "ENDBLK",
        EntityType::Seqend(_) => "SEQEND",
        EntityType::Extended(_) => "ACAD_PROXY_ENTITY",
        EntityType::Unknown(_) => "UNKNOWN",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acadrust::{BlockRecord, EntityType, Layer, Line as SrcLine};

    fn doc() -> CadDocument {
        let mut d = CadDocument::new();
        let mut layer = Layer::new("WALL");
        layer.color = SourceColor::Index(1);
        d.layers.add(layer).unwrap();

        let mut line = SrcLine::from_coords(0.0, 0.0, 0.0, 3000.0, 0.0, 0.0);
        line.common.layer = "WALL".into();
        line.common.handle = acadrust::Handle::new(0x2A);
        d.add_entity(EntityType::Line(line)).unwrap();
        d
    }

    /// An entity's linetype and text style are references: if the tables are
    /// not carried over, every DXF reader repairs the entities and the line
    /// pattern / font is lost.
    #[test]
    fn carries_linetypes_and_text_styles() {
        let mut d = CadDocument::new();
        let mut lt = acadrust::LineType::new("DASHED");
        lt.description = "Dashed __ __".into();
        lt.add_element(acadrust::tables::LineTypeElement::dash(600.0));
        lt.add_element(acadrust::tables::LineTypeElement::space(600.0));
        d.line_types.add(lt).unwrap();

        let mut ts = acadrust::TextStyle::new("-黑体");
        ts.true_type_font = "SimHei".into();
        d.text_styles.add(ts).unwrap();

        let b = from_acadrust(&d);
        let lt = b
            .drawing
            .linetypes
            .iter()
            .find(|l| l.name == "DASHED")
            .expect("linetype carried");
        assert_eq!(lt.pattern.len(), 2);
        assert_eq!(lt.pattern[0].length, 600.0);
        assert_eq!(lt.pattern[1].length, -600.0, "space keeps its sign");

        let ts = b
            .drawing
            .text_styles
            .iter()
            .find(|s| s.name == "-黑体")
            .expect("text style carried");
        assert_eq!(ts.font, "SimHei");
    }

    #[test]
    fn keeps_handle_layer_and_geometry() {
        let b = from_acadrust(&doc());
        assert_eq!(b.report.source_entities, 1);
        assert_eq!(b.report.model_entities, 1);
        assert!(b.drawing.layer("WALL").is_some());

        let e = b.drawing.model.get(Handle(0x2A)).expect("handle preserved");
        assert_eq!(e.common.layer, "WALL");
        match &e.kind {
            EntityKind::Line(l) => {
                assert_eq!(l.b.x, 3000.0);
            }
            other => panic!("expected a line, got {:?}", other.type_name()),
        }
    }

    #[test]
    fn handseed_moves_past_source_handles() {
        let b = from_acadrust(&doc());
        assert!(b.drawing.handseed > 0x2A, "new handles must not collide");
    }

    #[test]
    fn unsupported_entities_are_counted_not_invented() {
        let mut d = doc();
        let mut spline = acadrust::Spline::new();
        spline.common.handle = acadrust::Handle::new(0x99);
        d.add_entity(EntityType::Spline(spline)).unwrap();

        let b = from_acadrust(&d);
        assert_eq!(b.report.skipped.get("SPLINE"), Some(&1));
        assert_eq!(b.report.mapped_total(), 1);
        assert_eq!(b.drawing.model.iter().count(), 1);
    }

    /// A block's geometry must land in the block, not in model space, or an
    /// INSERT would draw twice.
    #[test]
    fn block_geometry_stays_in_its_block() {
        let mut d = CadDocument::new();
        let mut br = BlockRecord::new("$WINLIB2D$");
        br.handle = acadrust::Handle::new(0x40);
        br.base_point = acadrust::types::Vector3::new(0.0, 0.0, 0.0);
        br.entity_handles.push(acadrust::Handle::new(0x41));
        d.block_records.add(br).unwrap();

        let mut line = SrcLine::from_coords(0.0, 0.0, 0.0, 900.0, 0.0, 0.0);
        line.common.handle = acadrust::Handle::new(0x41);
        d.add_entity(EntityType::Line(line)).unwrap();

        let b = from_acadrust(&d);
        assert_eq!(b.report.block_entities, 1);
        assert_eq!(b.report.model_entities, 0);
        let block = b.drawing.block("$WINLIB2D$").expect("block defined");
        assert_eq!(block.entities.iter().count(), 1);
    }
}
