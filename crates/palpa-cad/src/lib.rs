//! CAD substrate for Palpa.
//!
//! Tianzheng objects are a semantic layer over ordinary AutoCAD entities: an
//! opening is placed by a block reference (`$WINLIB2D$` / `$DorLib2D$`), a
//! wall's faces are plain LINEs on the `WALL` layer, text and dimensions are
//! standard TEXT / MTEXT / DIMENSION, and drawing-wide settings live outside
//! any entity. Reading TDb fields alone therefore never yields what the drawing
//! actually shows.
//!
//! This crate is the L1 layer: a drawing database with layers, blocks,
//! layouts, handles and copy-on-write entity stores. It is a thin re-export of
//! `cadcraft-doc` (MIT OR Apache-2.0) so the rest of Palpa depends on one
//! name, and so a future replacement cannot ripple through the workspace.
//!
//! Scope: 2D model space and paper space, entities, symbol tables, blocks,
//! transforms, unknown-entity preservation. No rendering, no UI, no drawing
//! commands — those belong to a canvas application, not to a data kernel.

pub use cadcraft_doc as doc;
pub use cadcraft_geom as geom;

pub mod bridge;
pub mod scheme;
#[cfg(feature = "io")]
pub mod dxf;
#[cfg(feature = "io")]
pub mod preview;

use doc::{Common, Drawing, EntityKind, Space};

/// New empty metric drawing with a `0` layer.
pub fn new_drawing() -> Drawing {
    Drawing::new_metric()
}

/// Append an entity to model space on `layer`, creating the layer if needed.
pub fn add_model_entity(
    drawing: &mut Drawing,
    layer: &str,
    kind: EntityKind,
) -> doc::Result<doc::Handle> {
    drawing.ensure_layer(layer);
    let common = Common {
        layer: layer.to_string(),
        ..Default::default()
    };
    drawing.add(&Space::Model, common, kind)
}

/// Iterate model-space entities with their handles.
pub fn model_entities(drawing: &Drawing) -> Vec<(doc::Handle, doc::EntityKind)> {
    let Some(store) = drawing.space(&Space::Model) else {
        return Vec::new();
    };
    store
        .iter()
        .map(|e| (e.handle, e.kind.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc::Line;
    use geom::Vec3;

    /// The substrate has to carry the three things Tianzheng leans on:
    /// a layer table, plain geometry on that layer, and a block insert with
    /// non-uniform scale (opening width = X scale).
    #[test]
    fn carries_layer_line_and_scaled_insert() {
        let mut d = new_drawing();
        let line = Line {
            a: Vec3::new(0.0, 0.0, 0.0),
            b: Vec3::new(600.0, 0.0, 0.0),
        };
        add_model_entity(&mut d, "WALL", EntityKind::Line(line)).unwrap();

        let insert = doc::Insert {
            block: "$WINLIB2D$".into(),
            insert: Vec3::new(1000.0, 2000.0, 0.0),
            scale: Vec3::new(1200.0, 100.0, 1.0),
            rotation: std::f64::consts::FRAC_PI_2,
            attribs: Vec::new(),
            cols: 1,
            rows: 1,
            col_spacing: 0.0,
            row_spacing: 0.0,
        };
        add_model_entity(&mut d, "WINDOW", EntityKind::Insert(insert)).unwrap();

        assert!(d.layer("WALL").is_some());
        assert!(d.layer("WINDOW").is_some());

        let entities = model_entities(&d);
        assert_eq!(entities.len(), 2, "both entities are in model space");

        let widths: Vec<f64> = entities
            .iter()
            .filter_map(|(_, k)| match k {
                EntityKind::Insert(i) => Some(i.scale.x),
                _ => None,
            })
            .collect();
        assert_eq!(widths, vec![1200.0], "opening width survives as X scale");
    }

    /// A whole-drawing clone is the undo snapshot: editing the clone must not
    /// touch the original.
    #[test]
    fn clone_is_an_undo_snapshot() {
        let mut d = new_drawing();
        add_model_entity(
            &mut d,
            "WALL",
            EntityKind::Line(Line {
                a: Vec3::new(0.0, 0.0, 0.0),
                b: Vec3::new(100.0, 0.0, 0.0),
            }),
        )
        .unwrap();
        let snapshot = d.clone();
        add_model_entity(
            &mut d,
            "WALL",
            EntityKind::Line(Line {
                a: Vec3::new(0.0, 100.0, 0.0),
                b: Vec3::new(100.0, 100.0, 0.0),
            }),
        )
        .unwrap();
        assert_eq!(model_entities(&snapshot).len(), 1);
        assert_eq!(model_entities(&d).len(), 2);
    }
}
