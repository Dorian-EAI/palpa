//! Immutable scene export. Readers discover complete bundles by manifest.json.
use serde_json::{json, Value};
use std::{collections::HashSet, fs, io::Write, path::Path};

pub fn write(dir: &Path, scene: &Value) -> Result<(), String> {
    let svg = floor_svg(scene)?;
    let data = serde_json::to_vec_pretty(scene).map_err(|e| e.to_string())?;
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // Reserve this exact destination exclusively, even for simultaneous exports.
    fs::create_dir(dir).map_err(|e| format!("create bundle {}: {e}", dir.display()))?;
    let mut created = Vec::new();
    let mut save = |file: &'static str, bytes: &[u8]| -> std::io::Result<()> {
        let mut f = fs::File::create_new(dir.join(file))?;
        created.push(file);
        f.write_all(bytes)?;
        f.sync_all()
    };
    let result = (|| -> std::io::Result<()> {
        let mut files = Vec::new();
        for (path, role, bytes) in [
            ("scene.json", "scene", data.as_slice()),
            ("floor.svg", "preview", svg.as_bytes()),
        ] {
            save(path, bytes)?;
            files.push(json!({
                "path": path, "role": role, "bytes": bytes.len(),
                "sha256": crate::sha256_hex(bytes)
            }));
        }
        let manifest = json!({
            "schema": "palpa.scene.bundle/1",
            "scene_schema": scene["schema"],
            "revision": scene["revision"],
            "source_sha256": scene["source_sha256"],
            "path_scope": {"files":"relative_to_export_dir"},
            "svg_from_scene_mm": [1,0,0,-1,0,0],
            "files": files
        });
        save(".manifest.tmp", &serde_json::to_vec_pretty(&manifest)?)?;
        fs::rename(dir.join(".manifest.tmp"), dir.join("manifest.json"))
    })();
    result.map_err(|e| {
        for name in created {
            let _ = fs::remove_file(dir.join(name));
        }
        let _ = fs::remove_dir(dir);
        format!("write scene bundle: {e}")
    })
}

fn number(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "invalid scene coordinate".into())
}

fn point(p: &Value) -> Result<(f64, f64), String> {
    Ok((number(&p[0])?, number(&p[1])?))
}

fn floor_svg(scene: &Value) -> Result<String, String> {
    let mut ids = HashSet::new();
    let mut body = String::new();
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for layer in ["rooms", "walls", "openings"] {
        for obj in scene[layer]
            .as_array()
            .ok_or_else(|| format!("missing {layer}"))?
        {
            let id = obj["id"].as_str().ok_or("missing scene id")?;
            // Only machine ids reach markup. Room names and other free text stay in JSON.
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_:.-#".contains(&c))
                || !ids.insert(id)
            {
                return Err("invalid or duplicate scene id".into());
            }
            let (tag, style, points) = match layer {
                "rooms" => {
                    let poly = obj["polygon"].as_array().ok_or("missing polygon")?;
                    if poly.len() < 3 {
                        return Err("invalid room polygon".into());
                    }
                    (
                        "polygon",
                        r##"fill="#e5f4f1" stroke="#64968f" stroke-width="10""##,
                        poly.iter().map(point).collect::<Result<Vec<_>, _>>()?,
                    )
                }
                "walls" => {
                    let (x, y) = point(&obj["axis"][0])?;
                    let (u, v) = point(&obj["axis"][1])?;
                    let len = (u - x).hypot(v - y);
                    if len == 0.0 {
                        return Err("invalid wall axis".into());
                    }
                    let (nx, ny) = ((y - v) / len, (u - x) / len);
                    let l = number(&obj["left_mm"])?;
                    let r = number(&obj["right_mm"])?;
                    (
                        "polygon",
                        r##"fill="#334155" stroke="#334155" stroke-width="8""##,
                        vec![
                            (x + nx * l, y + ny * l),
                            (u + nx * l, v + ny * l),
                            (u - nx * r, v - ny * r),
                            (x - nx * r, y - ny * r),
                        ],
                    )
                }
                _ => {
                    let (x, y) = point(&obj["center"])?;
                    let (s, c) = number(&obj["rotation_rad"])?.sin_cos();
                    let w = number(&obj["width_mm"])? / 2.0;
                    (
                        "polyline",
                        r##"stroke="#e59731" stroke-width="70""##,
                        vec![(x - c * w, y - s * w), (x + c * w, y + s * w)],
                    )
                }
            };
            body.push_str(&format!(
                r#"<{tag} id="{id}" data-layer="{layer}" {style} points=""#
            ));
            for (x, y) in points {
                if !x.is_finite() || !y.is_finite() {
                    return Err("invalid SVG geometry".into());
                }
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(-y);
                y1 = y1.max(-y);
                body.push_str(&format!("{x},{y} "));
            }
            body.push_str("\"/>\n");
        }
    }
    if ids.is_empty() {
        return Err("empty scene".into());
    }
    let (width, height) = (x1 - x0 + 200.0, y1 - y0 + 200.0);
    if !width.is_finite() || !height.is_finite() {
        return Err("invalid SVG bounds".into());
    }
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {width} {height}"><g transform="scale(1,-1)">{body}</g></svg>"#,
        x0 - 100.0,
        y0 - 100.0
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scene_ids_coordinates_and_manifest_match_disk() {
        let mut scene = json!({
            "schema":"test","revision":"rev","source_sha256":"source",
            "rooms":[{"id":"room:1","name":"<script/>","polygon":[[0,0],[100,0],[0,200]]}],
            "walls":[{"id":"wall:1","axis":[[0,0],[100,0]],"left_mm":10,"right_mm":20}],
            "openings":[{"id":"door:1","center":[50,0],"width_mm":30,"rotation_rad":0}]
        });
        let dir = std::env::temp_dir().join(format!(
            "palpa-scene-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        write(&dir, &scene).unwrap();
        assert!(write(&dir, &scene).is_err());
        let svg = fs::read_to_string(dir.join("floor.svg")).unwrap();
        assert!(svg.contains("scale(1,-1)") && svg.contains("-100 -300 300 420"));
        assert!(svg.contains("wall:1") && svg.contains("door:1") && svg.contains("room:1"));
        assert!(!svg.contains("script"));
        let manifest: Value =
            serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["files"].as_array().unwrap().len(), 2);
        for f in manifest["files"].as_array().unwrap() {
            let path = f["path"].as_str().unwrap();
            assert!(matches!(path, "scene.json" | "floor.svg"));
            let data = fs::read(dir.join(path)).unwrap();
            assert_eq!(f["sha256"], crate::sha256_hex(&data));
            assert_eq!(f["bytes"], data.len());
        }
        fs::remove_dir_all(dir).unwrap();
        scene["rooms"][0]["id"] = json!("x\" onclick=\"bad");
        assert!(floor_svg(&scene).is_err());
    }
}
