//! Real-sample lineage check: ledger ids survive save-as (new source digest)
//! and a wall resize (reshape), with no split/merge/ambiguous churn.
use palpa_edit::scene_input::*;
use palpa_plan::lineage;
use palpa_schema::Registry;

#[test]
fn t1_ledger_survives_save_as_and_wall_resize() {
    let root = palpa_dwg::writeback::workspace_root();
    let src = root.join("out/exp_space/t1-src.dwg");
    if !src.is_file() {
        eprintln!("sample DWG absent; skipping");
        return;
    }
    let reg = Registry::load_dir(&root.join("schema/classes")).unwrap();
    let snap = scene_from_path(&src, &reg).unwrap();
    let l1 = lineage::init(&snap.scene).unwrap();
    assert_eq!(l1["rooms"].as_array().unwrap().len(), 33);
    assert_eq!(l1["walls"].as_array().unwrap().len(), 146);
    assert_eq!(l1["openings"].as_array().unwrap().len(), 40);

    // Save-as: identical content under a new source digest.
    let mut s2 = snap.scene.clone();
    s2["source_sha256"] = serde_json::json!("another-digest");
    let (l2, rep) = lineage::map(&l1, &s2).unwrap();
    assert_eq!(rep["counts"]["rooms_unchanged"], 33);
    assert_eq!(rep["counts"]["walls_unchanged"], 146);
    assert_eq!(rep["counts"]["openings_unchanged"], 40);
    assert_eq!(rep["counts"]["rooms_added"], 0);
    let ids2: Vec<&str> = l2["rooms"].as_array().unwrap().iter().filter_map(|r| r["id"].as_str()).collect();
    assert_eq!(ids2.first(), Some(&"room#1"));

    // Wall resize 0xFF9E5 200 -> 300 mm on the same source digest.
    let idx = snap.input.walls.iter().position(|w| w.handle == "0xFF9E5").unwrap();
    let mut edited = snap.input.walls.clone();
    edited[idx].left = 150.0;
    edited[idx].right = 150.0;
    let after = scene_from_input(
        &snap.source_sha256,
        &snap.space_revision,
        &SpaceInput {
            walls: edited,
            openings: snap.input.openings.clone(),
            skipped: snap.input.skipped.clone(),
        },
    )
    .unwrap();
    let (l3, rep3) = lineage::map(&l2, &after).unwrap();
    assert_eq!(rep3["counts"]["walls_changed"], 1);
    assert_eq!(rep3["walls"]["changed"][0]["id"], "wall#0xFF9E5");
    assert_eq!(rep3["counts"]["rooms_unchanged"], 28);
    // 0xFF9E5 room#7 has a bidirectional 200x200 mm seam step: ambiguous,
    // flagged needs_review, no id carry; the other 4 rooms are clean reshapes.
    assert_eq!(rep3["counts"]["rooms_reshaped"], 4);
    assert_eq!(rep3["counts"]["rooms_ambiguous"], 1);
    assert_eq!(rep3["counts"]["needs_review"], 1);
    assert_eq!(rep3["counts"]["rooms_split"], 0);
    assert_eq!(rep3["counts"]["rooms_merged"], 0);
    assert_eq!(rep3["counts"]["rooms_added"], 0);
    assert_eq!(rep3["counts"]["rooms_retired"], 0);
    assert_eq!(rep3["counts"]["openings_unchanged"], 40);
    // Every active room still holds one of the original stable ids.
    let active: Vec<&str> = l3["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["active"] == true)
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert_eq!(active.len(), 33);
    for id in &active {
        assert!(id.starts_with("room#"), "{id}");
    }
    let mut sorted: Vec<&str> = active.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 33, "stable ids are unique");
}
