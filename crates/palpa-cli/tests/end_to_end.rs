//! End-to-end export check: a locked Site is solved by the real CLI, the DXF
//! is read back by a small independent parser (not `palpa-cad`), and every
//! room/door key point must match the solver's JSON within 1 mm.

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

const TOL_MM: f64 = 0.5;

/// A synthetic rectangular room is reconstructed by the space module and
/// drafted into a Site. The draft is completed through the explicit completion
/// step by supplying ONLY the missing fields (`band`/`program`/`locks`/`search`)
/// — no key renaming, no manual `kind` deletion.
fn synthetic_draft_and_fill() -> (Value, Value) {
    use palpa_plan::space::{reconstruct, SpacePatch, Wall};

    let wall = |a: (f64, f64), b: (f64, f64)| Wall {
        a,
        b,
        left: 0.0,
        right: 0.0,
        handle: "0".into(),
    };
    let walls = vec![
        wall((0.0, 0.0), (4200.0, 0.0)),
        wall((4200.0, 0.0), (4200.0, 1900.0)),
        wall((4200.0, 1900.0), (0.0, 1900.0)),
        wall((0.0, 1900.0), (0.0, 0.0)),
    ];
    let rec = reconstruct(&walls, &[], 2.0);
    assert_eq!(rec.rooms.len(), 1, "{:?}", rec.issues);

    let draft = palpa_plan::space::draft_site(
        &rec,
        &SpacePatch::default(),
        "synthetic.dwg",
        "rev-e2e",
        "room#1",
        None,
    )
    .expect("synthetic room drafts");
    assert_eq!(draft["kind"], "palpa-site-draft");
    assert_eq!(draft["band"]["x0"], 0.0);
    assert_eq!(draft["band"]["x1"], 4200.0);
    assert_eq!(draft["band"]["depth_mm"], 1900.0);
    assert_eq!(draft["band"]["corridor"], Value::Null);
    assert!(
        draft["missing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["field"] == "program.rooms"),
        "the draft must list the program it cannot infer"
    );
    let fill = json!({
        "band": {"clearance_mm": 800, "corridor": [-1200, 0], "entry_x": 0},
        "program": {
            "rooms": [
                {"id": "A", "kind": "P", "min_width_mm": 1200},
                {"id": "B", "kind": "D", "min_width_mm": 1200},
                {"id": "C", "kind": "P", "min_width_mm": 1200}
            ],
            "partition_mm": 100,
            "door_mm": 800,
            "step_mm": 50
        },
        "locks": [{"room": "A", "x0": 0, "x1": 1200}],
        "search": {"max_layouts": 2000, "time_limit_ms": 5000}
    });
    (draft, fill)
}

#[derive(Clone, Debug)]
struct Line {
    layer: String,
    a: (f64, f64),
    b: (f64, f64),
}

fn same(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() <= TOL_MM && (a.1 - b.1).abs() <= TOL_MM
}

fn has_line(lines: &[Line], layer: &str, a: (f64, f64), b: (f64, f64)) -> bool {
    lines.iter().any(|line| {
        line.layer == layer
            && ((same(line.a, a) && same(line.b, b))
                || (same(line.a, b) && same(line.b, a)))
    })
}

/// A deliberately small ASCII-DXF reader: group-code/value pairs, LINEs only.
fn dxf_lines(text: &str) -> Vec<Line> {
    let mut pairs = Vec::new();
    let mut rows = text.lines();
    while let (Some(code), Some(value)) = (rows.next(), rows.next()) {
        let code = code.trim();
        let value = value.trim();
        if !code.is_empty() {
            pairs.push((code.to_string(), value.to_string()));
        }
    }

    let mut out = Vec::new();
    let mut current: Option<Line> = None;
    for (code, value) in pairs {
        if code == "0" {
            if let Some(line) = current.take() {
                out.push(line);
            }
            if value == "LINE" {
                current = Some(Line {
                    layer: String::new(),
                    a: (0.0, 0.0),
                    b: (0.0, 0.0),
                });
            }
            continue;
        }
        let Some(line) = current.as_mut() else {
            continue;
        };
        let number = value.parse::<f64>().ok();
        match code.as_str() {
            "8" => line.layer = value,
            "10" => line.a.0 = number.unwrap_or(0.0),
            "20" => line.a.1 = number.unwrap_or(0.0),
            "11" => line.b.0 = number.unwrap_or(0.0),
            "21" => line.b.1 = number.unwrap_or(0.0),
            _ => {}
        }
    }
    if let Some(line) = current {
        out.push(line);
    }
    out
}

#[test]
fn locked_site_to_dxf_keeps_key_points_within_one_mm() {
    let dir = std::env::temp_dir().join(format!("palpa-e2e-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    let (draft, fill) = synthetic_draft_and_fill();
    let draft_path = dir.join("draft.json");
    let fill_path = dir.join("fill.json");
    let site_path = dir.join("site.json");
    fs::write(&draft_path, serde_json::to_string_pretty(&draft).unwrap()).unwrap();
    fs::write(&fill_path, serde_json::to_string_pretty(&fill).unwrap()).unwrap();
    // Explicit completion step: draft + fill (missing fields only) → Site.
    let completed = Command::new(env!("CARGO_BIN_EXE_palpa"))
        .arg("draft")
        .arg("complete")
        .arg("--draft")
        .arg(&draft_path)
        .arg("--fill")
        .arg(&fill_path)
        .arg("--out")
        .arg(&site_path)
        .arg("--expect-revision")
        .arg("rev-e2e")
        .output()
        .expect("run palpa draft complete");
    assert!(
        completed.status.success(),
        "draft complete failed: {}",
        String::from_utf8_lossy(&completed.stderr)
    );
    let site: Value =
        serde_json::from_slice(&fs::read(&site_path).expect("site json")).expect("site parse");
    assert!(site.get("kind").is_none() || site["kind"] == "palpa-site");
    assert_eq!(site["band"]["x0"], 0.0);
    assert_eq!(site["band"]["x1"], 4200.0);
    assert!(site.get("missing").is_none(), "completed task has no missing block");

    let plan_path = dir.join("plan.json");
    let dxf_path = dir.join("plan.dxf");
    let diff_path = dir.join("diff.json");
    let manifest_path = dir.join("manifest.json");
    let output = Command::new(env!("CARGO_BIN_EXE_palpa"))
        .arg("plan")
        .arg("--site")
        .arg(&site_path)
        .arg("--json")
        .arg(&plan_path)
        .arg("--dxf")
        .arg(&dxf_path)
        .arg("--diff")
        .arg(&diff_path)
        .arg("--manifest")
        .arg(&manifest_path)
        .output()
        .expect("run palpa");
    assert!(
        output.status.success(),
        "palpa failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let plan: Value =
        serde_json::from_slice(&fs::read(&plan_path).expect("plan json")).expect("parse plan");
    let result = &plan["cases"][0]["result"];
    assert_eq!(result["status"], "feasible", "{result}");
    let candidates = result["candidates"].as_array().expect("candidates");
    assert_eq!(candidates.len(), 3, "one locked room still leaves 3 schemes");
    for candidate in candidates {
        let first = &candidate["rooms"][0];
        assert_eq!(first["id"], "A");
        assert_eq!(first["x0"], 0.0, "lock A stays at the west edge");
        assert_eq!(first["x1"], 1200.0, "lock A keeps its width");
    }

    let diff: Value = serde_json::from_slice(&fs::read(&diff_path).expect("diff json"))
        .expect("parse diff");
    assert_eq!(
        diff["pairs"].as_array().expect("pairs").len(),
        3,
        "three candidates produce three comparisons"
    );

    let dxf = fs::read_to_string(&dxf_path).expect("dxf");
    let lines = dxf_lines(&dxf);
    assert!(!lines.is_empty(), "the independent reader found no LINEs");

    let south = site["band"]["south_y"].as_f64().unwrap();
    let depth = site["band"]["depth_mm"].as_f64().unwrap();
    let width = site["band"]["x1"].as_f64().unwrap() - site["band"]["x0"].as_f64().unwrap();

    // Each panel's band and corridor share the y=south edge, so de-duplicate
    // the x0 values. The first is the baseline, the rest are candidates.
    let mut panel_x0: BTreeSet<i64> = BTreeSet::new();
    for line in &lines {
        if line.layer == "PALPA-BAND"
            && (line.a.1 - south).abs() <= TOL_MM
            && (line.b.1 - south).abs() <= TOL_MM
            && ((line.b.0 - line.a.0).abs() - width).abs() <= TOL_MM
        {
            let x0 = line.a.0.min(line.b.0);
            panel_x0.insert((x0 * 2.0).round() as i64);
        }
    }
    let panels: Vec<f64> = panel_x0.into_iter().map(|v| v as f64 / 2.0).collect();
    assert_eq!(panels.len(), 4, "baseline + three candidate panels: {panels:?}");

    let door_mm = site["program"]["door_mm"].as_f64().unwrap();
    for (index, candidate) in candidates.iter().enumerate() {
        let dx = panels[index + 1] - panels[0];
        for room in candidate["rooms"].as_array().expect("rooms") {
            let x0 = room["x0"].as_f64().unwrap() + dx;
            let x1 = room["x1"].as_f64().unwrap() + dx;
            for (a, b) in [
                ((x0, south), (x1, south)),
                ((x1, south), (x1, south + depth)),
                ((x1, south + depth), (x0, south + depth)),
                ((x0, south + depth), (x0, south)),
            ] {
                assert!(
                    has_line(&lines, "PALPA-ROOM", a, b),
                    "candidate {} room {} edge {:?}->{:?} missing within {TOL_MM} mm",
                    index + 1,
                    room["id"],
                    a,
                    b
                );
            }
            let door_x = room["door"]["center_x"].as_f64().unwrap() + dx;
            let hinge = door_x - door_mm / 2.0;
            assert!(
                has_line(
                    &lines,
                    "PALPA-DOOR",
                    (hinge, south),
                    (hinge, south + door_mm)
                ),
                "candidate {} room {} door hinge at {hinge} missing",
                index + 1,
                room["id"]
            );
        }
    }

    let manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).expect("manifest"))
        .expect("parse manifest");
    assert_eq!(manifest["status"], "feasible");
    assert!(manifest["files"].as_array().unwrap().len() >= 3);
    assert_eq!(manifest["source"]["type"], "site");
    for file in manifest["files"].as_array().unwrap() {
        assert_eq!(
            file["sha256"].as_str().unwrap().len(),
            64,
            "every artifact carries a digest"
        );
        let relative = file["path"].as_str().unwrap();
        assert!(
            !std::path::Path::new(relative).is_absolute(),
            "manifest must not embed absolute host paths: {relative}"
        );
        assert!(
            dir.join(relative).exists(),
            "manifest path {relative} resolves under the manifest directory"
        );
    }
    let manifest_text = fs::read_to_string(&manifest_path).unwrap();
    assert!(
        !manifest_text.contains(dir.to_str().unwrap()),
        "manifest leaks the temp directory path"
    );
    assert_eq!(manifest["path_scope"]["files"], "relative_to_manifest_dir");
    assert_eq!(manifest["path_scope"]["source"], "basename");
    assert_eq!(manifest["source"]["site"], "site.json");

    let _ = fs::remove_dir_all(&dir);
}
