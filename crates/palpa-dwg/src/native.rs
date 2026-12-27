//! Native (non-Tianzheng) entities with their geometry, as an oracle for
//! schema work: a `_t3` export decomposes Tianzheng objects into plain
//! LINE / ARC / LWPOLYLINE / TEXT entities, so a field inferred from a
//! TCH_* value stream can be checked against real geometry.

use acadrust::{CadDocument, DwgReader, EntityType};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::path::Path;

use crate::Result;

fn point(v: acadrust::types::Vector3) -> Json {
    json!([v.x, v.y, v.z])
}

/// Every entity of the drawing, as `{type, handle, layer, …geometry}`.
pub fn dump(path: &Path) -> Result<Vec<Json>> {
    let mut reader = DwgReader::from_file(path)?;
    let doc: CadDocument = reader.read()?;

    let mut out = Vec::new();
    for ent in doc.entities() {
        let (type_name, geometry): (&str, Json) = match ent {
            EntityType::Line(l) => ("LINE", json!({ "start": point(l.start), "end": point(l.end) })),
            EntityType::Arc(a) => (
                "ARC",
                json!({
                    "center": point(a.center),
                    "radius": a.radius,
                    "start_angle": a.start_angle,
                    "end_angle": a.end_angle,
                }),
            ),
            EntityType::Circle(c) => (
                "CIRCLE",
                json!({ "center": point(c.center), "radius": c.radius }),
            ),
            EntityType::Text(t) => (
                "TEXT",
                json!({
                    "text": t.value,
                    "insert": point(t.insertion_point),
                    "height": t.height,
                    "rotation": t.rotation,
                }),
            ),
            EntityType::MText(m) => (
                "MTEXT",
                json!({
                    "text": m.value,
                    "insert": point(m.insertion_point),
                    "height": m.height,
                    "rotation": m.rotation,
                }),
            ),
            EntityType::LwPolyline(p) => (
                "LWPOLYLINE",
                json!({
                    "closed": p.is_closed,
                    "vertices": p.vertices.iter()
                        .map(|v| json!([v.location.x, v.location.y, v.bulge]))
                        .collect::<Vec<_>>(),
                }),
            ),
            EntityType::Polyline(p) => (
                "POLYLINE",
                json!({
                    "vertices": p.vertices.iter()
                        .map(|v| point(v.location))
                        .collect::<Vec<_>>(),
                }),
            ),
            EntityType::Insert(i) => (
                "INSERT",
                json!({
                    "block": i.block_name,
                    "insert": point(i.insert_point),
                    "rotation": i.rotation,
                    "scale": [i.x_scale(), i.y_scale(), i.z_scale()],
                }),
            ),
            _ => continue,
        };
        let mut v = json!({
            "type": type_name,
            "handle": format!("0x{:X}", ent.common().handle.value()),
            "layer": ent.common().layer,
        });
        if let (Some(obj), Some(geo)) = (v.as_object_mut(), geometry.as_object()) {
            for (k, val) in geo {
                obj.insert(k.clone(), val.clone());
            }
        }
        out.push(v);
    }
    Ok(out)
}

pub fn counts(entities: &[Json]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for e in entities {
        if let Some(t) = e.get("type").and_then(|t| t.as_str()) {
            *out.entry(t.to_string()).or_insert(0) += 1;
        }
    }
    out
}
