//! Preview: the drawing as a PNG / SVG / PDF, without a GUI or a CAD install.
//!
//! Palpa is not a viewer — it has no viewport. But "export a file some other
//! program can open" is untestable for anyone who has none of those programs,
//! and an agent cannot look at a DXF either. This renders the same `Drawing`
//! the DXF writer sees, through `cadcraft-io`'s plotter.

use cadcraft_doc::{entity_bounds, Drawing, Space, MAX_BLOCK_DEPTH};
use cadcraft_geom::Bounds2;
use cadcraft_render::raster::{render_png, RasterOptions, View};
use std::path::Path;

/// Image formats `preview` writes.
pub const FORMATS: [&str; 3] = ["png", "svg", "pdf"];

/// PNG size. 3:2, big enough to read a room label without zooming.
pub const PNG_SIZE: (u32, u32) = (2400, 1600);

/// Model-space extents with block content expanded — what a CAD app shows for
/// "Zoom Extents". A drawing pinned to a survey grid gets the full spread,
/// including anything parked far from the plan.
pub fn model_extents(d: &Drawing) -> Bounds2 {
    let mut b = Bounds2::EMPTY;
    for e in d.model.iter() {
        b = b.union(&entity_bounds(d, e, MAX_BLOCK_DEPTH));
    }
    b
}

/// Render `d` to `path`; the format comes from the extension. `window` is an
/// optional model-space rectangle to frame instead of the extents.
pub fn write(d: &Drawing, path: &Path, window: Option<Bounds2>) -> Result<Vec<u8>, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !FORMATS.contains(&ext.as_str()) {
        return Err(format!(
            "unsupported preview format `{ext}`: use one of {}",
            FORMATS.join(" / ")
        ));
    }
    let bytes = if ext == "png" {
        png(d, window)?
    } else {
        let name = path.to_string_lossy();
        cadcraft_io::write_framed(d, &name, window).map_err(|e| e.to_string())?
    };
    std::fs::write(path, &bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(bytes)
}

/// PNG on white, framed on `window` (else on the rendered bounds). We render it
/// ourselves instead of calling `cadcraft_io::png_framed` because that fixes the
/// background to the dark canvas colour.
fn png(d: &Drawing, window: Option<Bounds2>) -> Result<Vec<u8>, String> {
    let list = cadcraft_render::build(d, &Space::Model, &cadcraft_render::Options::default());
    let (w, h) = PNG_SIZE;
    let view = match window {
        Some(frame) => View::fit(&frame, w, h, 0.0),
        None => View::fit(&list.bounds, w, h, 0.05),
    };
    render_png(
        &list,
        &view,
        &RasterOptions {
            background: cadcraft_doc::color::Rgb(255, 255, 255),
            ..Default::default()
        },
    )
    .ok_or_else(|| "PNG render failed".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::{EntityKind, Line};
    use cadcraft_geom::Vec3;

    #[test]
    fn renders_each_format_to_bytes() {
        let mut d = crate::new_drawing();
        crate::add_model_entity(
            &mut d,
            "WALL",
            EntityKind::Line(Line {
                a: Vec3::new(0.0, 0.0, 0.0),
                b: Vec3::new(4000.0, 0.0, 0.0),
            }),
        )
        .unwrap();

        let ext = model_extents(&d);
        assert_eq!((ext.width(), ext.height()), (4000.0, 0.0));

        for (name, magic) in [("t.png", b"\x89PNG"), ("t.svg", b"<svg"), ("t.pdf", b"%PDF")] {
            let path = std::env::temp_dir().join(name);
            let bytes = write(&d, &path, None).expect(name);
            assert!(
                bytes.starts_with(magic),
                "{name}: got {:?}",
                &bytes[..bytes.len().min(8)]
            );
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn rejects_unknown_extension() {
        let d = crate::new_drawing();
        let err = write(&d, Path::new("t.docx"), None).unwrap_err();
        assert!(err.contains("unsupported preview format"), "{err}");
    }
}
