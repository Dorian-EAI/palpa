//! Stdio MCP transport check: plan tools declare an outputSchema, keep the
//! legacy text content, and also return the matching structuredContent.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

const BASELINE: &str = include_str!("../../../docs/fixtures/plan-review/baseline.json");

fn call(stdin: &mut impl Write, id: u64, name: &str, args: Value) {
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": name, "arguments": args}})
    )
    .expect("write tools/call");
    stdin.flush().expect("flush");
}

#[test]
fn plan_tools_return_text_and_schema_matching_structured_content() {
    let bin = env!("CARGO_BIN_EXE_palpa");
    let schema_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/classes");
    let mut child = Command::new(bin)
        .arg("mcp")
        .arg("--schema-dir")
        .arg(&schema_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn palpa mcp");
    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut read_line = || -> Value {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read response line");
        assert!(!line.trim().is_empty(), "server closed stdout early");
        serde_json::from_str(&line).expect("response is JSON")
    };

    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"protocolVersion": "2024-11-05"}})
    )
    .unwrap();
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
    call(&mut stdin, 3, "plan_import", json!({"site": BASELINE}));
    stdin.flush().unwrap();

    let init = read_line();
    assert!(init["result"]["serverInfo"]["name"].is_string(), "{init}");
    let listed = read_line();
    let tools = listed["result"]["tools"]
        .as_array()
        .expect("tools/list result")
        .clone();
    let mut plan_seen = 0;
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        if name.starts_with("plan_") {
            plan_seen += 1;
            let schema = &tool["outputSchema"];
            assert_eq!(schema["type"], "object", "{name}");
            assert_eq!(schema["properties"]["kind"]["const"], name, "{name}");
            let required: Vec<&str> = schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|v| v.as_str())
                .collect();
            assert!(required.contains(&"kind"), "{name}");
        } else if name == "cad_scene" {
            assert_eq!(tool["outputSchema"]["required"], json!(["revision"]));
        } else if name == "cad_edit" {
            assert_eq!(
                tool["outputSchema"]["required"],
                json!(["applied", "replayed", "out", "verified"])
            );
        } else {
            assert!(tool.get("outputSchema").is_none(), "{name}");
        }
    }
    assert_eq!(plan_seen, 9, "nine plan tools with outputSchema");

    // tools/call plan_import: legacy text content plus structuredContent that
    // parses back to exactly the same object.
    let imported = read_line();
    assert_eq!(imported["id"], 3, "{imported}");
    assert_eq!(imported["result"]["isError"], false, "{imported}");
    let text = imported["result"]["content"][0]["text"].as_str().unwrap();
    let text_json: Value = serde_json::from_str(text).unwrap();
    let structured = imported["result"]["structuredContent"].clone();
    assert!(structured.is_object(), "structuredContent missing");
    assert_eq!(text_json, structured, "text and structuredContent agree");
    assert_eq!(structured["kind"], "plan_import");
    assert_eq!(structured["status"], "imported");
    let revision = structured["revision"].as_str().expect("revision").to_string();

    call(&mut stdin, 4, "plan_inspect", json!({"revision": revision}));
    let inspected = read_line();
    assert_eq!(inspected["id"], 4, "{inspected}");
    assert_eq!(inspected["result"]["isError"], false, "{inspected}");
    let text = inspected["result"]["content"][0]["text"].as_str().unwrap();
    let text_json: Value = serde_json::from_str(text).unwrap();
    assert_eq!(text_json, inspected["result"]["structuredContent"]);
    assert_eq!(inspected["result"]["structuredContent"]["kind"], "plan_inspect");
    assert_eq!(inspected["result"]["structuredContent"]["revision"], revision);
    assert!(inspected["result"]["structuredContent"]["task"].is_object());

    drop(stdin);
    let output = child.wait_with_output().expect("wait palpa mcp");
    assert!(
        output.status.success(),
        "server failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}


/// From a genuinely generated draft: complete it by supplying only the
/// missing fields, then the same task file is read by the CLI (`palpa plan
/// --site`) and by MCP `plan_import` / `plan_analyze`.
#[test]
fn completed_draft_is_one_task_for_cli_and_plan_import() {
    use palpa_plan::space::{draft_site, reconstruct, SpacePatch, Wall};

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
    assert_eq!(rec.rooms.len(), 1);
    let draft = draft_site(
        &rec,
        &SpacePatch::default(),
        "synthetic.dwg",
        "rev-flow-1",
        "room#1",
        None,
    )
    .unwrap();
    let draft_text = serde_json::to_string_pretty(&draft).unwrap();
    // A stale revision must be refused before anything is written.
    let fill = json!({
        "band": {"clearance_mm": 800, "corridor": [-1200, 0], "entry_x": 0},
        "program": {
            "rooms": [
                {"id": "A", "kind": "P", "min_width_mm": 1200},
                {"id": "B", "kind": "D", "min_width_mm": 1200},
                {"id": "C", "kind": "P", "min_width_mm": 1200}
            ],
            "partition_mm": 100, "door_mm": 800, "step_mm": 50
        },
        "locks": [{"room": "A", "x0": 0, "x1": 1200}],
        "search": {"max_layouts": 2000}
    });
    let stale = palpa_plan::site::complete_draft(&draft_text, &fill, Some("rev-flow-0"))
        .expect_err("stale revision must be refused");
    assert!(stale.starts_with("REVISION_CONFLICT"), "{stale}");
    let site_text = palpa_plan::site::complete_draft(&draft_text, &fill, Some("rev-flow-1"))
        .expect("complete draft");
    assert!(!site_text.contains("palpa-site-draft"));
    assert!(!site_text.contains("\"missing\""));

    let dir = std::env::temp_dir().join(format!("palpa-draft-flow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let site_path = dir.join("site.json");
    std::fs::write(&site_path, &site_text).unwrap();

    // 1) CLI reads the completed task.
    let plan_path = dir.join("plan.json");
    let cli = Command::new(env!("CARGO_BIN_EXE_palpa"))
        .arg("plan")
        .arg("--site")
        .arg(&site_path)
        .arg("--json")
        .arg(&plan_path)
        .output()
        .expect("run palpa plan --site");
    assert!(
        cli.status.success(),
        "CLI rejected completed task: {}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let plan: Value = serde_json::from_slice(&std::fs::read(&plan_path).unwrap()).unwrap();
    let result = &plan["cases"][0]["result"];
    assert_eq!(result["status"], "feasible", "{result}");
    assert_eq!(result["candidates"].as_array().unwrap().len(), 3);
    assert_eq!(result["band"]["x0"], 0.0);
    assert_eq!(result["band"]["x1"], 4200.0);
    assert_eq!(result["demand"]["door_basis"], "effective_clear_opening");

    // 2) MCP plan_import reads the very same file and analyses the same task.
    let bin = env!("CARGO_BIN_EXE_palpa");
    let schema_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/classes");
    let mut child = Command::new(bin)
        .arg("mcp")
        .arg("--schema-dir")
        .arg(&schema_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut read_line = || -> Value {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).expect("response JSON")
    };
    call(
        &mut stdin,
        1,
        "plan_import",
        json!({"path": site_path.display().to_string()}),
    );
    let imported = read_line();
    assert_eq!(imported["result"]["isError"], false, "{imported}");
    let structured = &imported["result"]["structuredContent"];
    assert_eq!(structured["kind"], "plan_import");
    assert_eq!(structured["summary"]["band"]["x1"], 4200.0);
    assert_eq!(structured["summary"]["program"]["rooms"].as_array().unwrap().len(), 3);
    let revision = structured["revision"].as_str().unwrap().to_string();

    call(&mut stdin, 2, "plan_analyze", json!({"revision": revision}));
    let analyzed = read_line();
    assert_eq!(analyzed["result"]["isError"], false, "{analyzed}");
    let task = &analyzed["result"]["structuredContent"];
    assert_eq!(task["kind"], "plan_analyze");
    assert_eq!(task["status"], "feasible", "{task}");
    assert_eq!(task["candidates"].as_array().unwrap().len(), 3);
    assert_eq!(task["band"]["x0"], result["band"]["x0"]);
    assert_eq!(task["band"]["x1"], result["band"]["x1"]);
    assert_eq!(
        task["candidates"][0]["order"],
        result["candidates"][0]["order"],
        "CLI and MCP agree on the first candidate order"
    );
    drop(stdin);
    let _ = child.wait_with_output();
    let _ = std::fs::remove_dir_all(&dir);
}

fn width_ops(width: u64) -> Value {
    json!([{
        "op": "set",
        "path": "program.rooms",
        "value": [
            {"id": "A", "kind": "P", "min_width_mm": width},
            {"id": "B", "kind": "D", "min_width_mm": width}
        ]
    }])
}

/// Antara 联调回复的实测项：`--principal` 与 `--auth` 可以并存（`--auth`
/// 解析出的主体生效），且对过期 `base_revision` 的 `plan_patch` 返回
/// `REVISION_CONFLICT` 并给出当前版本。
#[test]
fn auth_principal_coexists_with_principal_flag_and_stale_patch_conflicts() {
    let dir = std::env::temp_dir().join(format!("palpa-mcp-auth-flow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("acl.json"),
        r#"{"antara.local.agent": {"antara-demo": "planner"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("auth.json"),
        r#"{"tokens": {"secret-token": "antara.local.agent"}}"#,
    )
    .unwrap();
    let schema_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/classes");
    let mut child = Command::new(env!("CARGO_BIN_EXE_palpa"))
        .arg("mcp")
        .arg("--schema-dir")
        .arg(&schema_dir)
        .arg("--store")
        .arg(dir.join("store"))
        .arg("--role")
        .arg("planner")
        .arg("--principal")
        .arg("ignored-principal")
        .arg("--acl")
        .arg(dir.join("acl.json"))
        .arg("--auth")
        .arg(dir.join("auth.json"))
        .env("PALPA_MCP_TOKEN", "secret-token")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn palpa mcp with --principal and --auth");
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut read_line = || -> Value {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read line");
        assert!(!line.trim().is_empty(), "server closed stdout early");
        serde_json::from_str(&line).expect("json response")
    };

    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"protocolVersion": "2024-11-05"}})
    )
    .unwrap();
    call(
        &mut stdin,
        2,
        "plan_import",
        json!({"site": BASELINE, "project": "antara-demo"}),
    );
    stdin.flush().unwrap();
    let init = read_line();
    assert!(init["result"]["serverInfo"]["name"].is_string(), "{init}");
    let imported = read_line();
    assert_eq!(imported["result"]["isError"], false, "{imported}");
    // The token principal (not `ignored-principal`) passed the per-project ACL.
    let structured = &imported["result"]["structuredContent"];
    let base = structured["revision"].as_str().unwrap().to_string();
    assert_eq!(structured["project"], "antara-demo");

    // A project the token principal has no ACL entry for falls back to
    // viewer, so a mutating call there is denied.
    call(
        &mut stdin,
        3,
        "plan_patch",
        json!({
            "project": "other-project",
            "base_revision": base,
            "operations": width_ops(1400)
        }),
    );
    call(
        &mut stdin,
        4,
        "plan_patch",
        json!({
            "project": "antara-demo",
            "base_revision": base,
            "operations": width_ops(1400)
        }),
    );
    stdin.flush().unwrap();
    let denied = read_line();
    assert_eq!(denied["id"], 3, "{denied}");
    assert_eq!(denied["result"]["isError"], true, "{denied}");
    assert!(
        denied["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("PERMISSION_DENIED"),
        "{denied}"
    );

    let patched = read_line();
    assert_eq!(patched["id"], 4, "{patched}");
    assert_eq!(patched["result"]["isError"], false, "{patched}");
    let derived = patched["result"]["structuredContent"]["revision"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(base, derived);

    // Stale base: base was A, the project head is now `derived`.
    call(
        &mut stdin,
        5,
        "plan_patch",
        json!({
            "project": "antara-demo",
            "base_revision": base,
            "operations": width_ops(1500)
        }),
    );
    stdin.flush().unwrap();
    let conflict = read_line();
    assert_eq!(conflict["id"], 5, "{conflict}");
    assert_eq!(conflict["result"]["isError"], true, "{conflict}");
    let text = conflict["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("REVISION_CONFLICT"), "{text}");
    assert!(text.contains(&derived), "conflict names the current head: {text}");
    assert!(text.contains(&base), "conflict names the stale base: {text}");

    drop(stdin);
    let output = child.wait_with_output().expect("wait palpa mcp");
    assert!(
        output.status.success(),
        "server failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
