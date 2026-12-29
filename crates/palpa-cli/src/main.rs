mod mcp;
mod scene_bundle;
mod scene_review;

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use palpa_codec::{decode, roundtrip, roundtrip_with_text, DecodeOptions};
use palpa_schema::{Registry, SchemaFile};

#[derive(Parser)]
#[command(name = "palpa", version, about = "Tianzheng (TArch) DWG custom-object toolbox")]
struct Cli {
    /// Directory containing schema TOML files
    #[arg(long, global = true, default_value_os_t = default_schema_dir())]
    schema_dir: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Scan a DWG: list custom classes and unknown-class records
    Scan {
        dwg: PathBuf,
        /// Write the full report (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
        /// Dump palpa payload blobs into this directory (+ manifest.json)
        #[arg(long)]
        extract_dir: Option<PathBuf>,
        /// Only extract this class (with --extract-dir)
        #[arg(long)]
        class: Option<String>,
        /// Include record list in stdout/JSON (default: counts only)
        #[arg(long)]
        records: bool,
        /// Include first payload bytes as hex in the JSON record entries
        #[arg(long)]
        prefix: bool,
    },
    /// Dump the typed value stream (acadrust filer tokenization) of TCH_* class bodies
    Filer {
        dwg: PathBuf,
        /// Only this class (default: every TCH_* class)
        #[arg(long)]
        class: Option<String>,
        /// Print one line per record: token stream, texts, references
        #[arg(long)]
        records: bool,
        /// Write the full dump (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
    },
    /// Dump native entity geometry (LINE/TEXT/ARC/…) — oracle for schema work
    Native {
        dwg: PathBuf,
        /// Write every entity (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
    },
    /// Convert a DWG to DXF through the CAD substrate (acadrust → palpa-cad → cadcraft-io)
    Dxf {
        dwg: PathBuf,
        /// Output DXF path
        #[arg(long, short)]
        out: PathBuf,
        /// Write the bridge + read-back report (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
    },
    /// Render the drawing to PNG / SVG / PDF, so it can be looked at without a CAD install
    Preview {
        dwg: PathBuf,
        /// Output image (extension picks the format: png, svg, pdf)
        #[arg(long, short)]
        out: PathBuf,
        /// Model-space window to frame, as `x0,y0,x1,y1` (default: extents)
        #[arg(long)]
        window: Option<String>,
        /// Write the render report (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
    },
    /// Split each TCH_* class body into main/text/handle streams (schema input)
    Body {
        dwg: PathBuf,
        /// Only this class (default: every TCH_* class)
        #[arg(long)]
        class: Option<String>,
        /// Directory for <class>/<handle>.{main,text,handles}.bin + manifest.json
        #[arg(long)]
        out: PathBuf,
    },
    /// Roundtrip every body in a `palpa body` output dir against the registry
    Verify {
        /// Directory written by `palpa body`
        dir: PathBuf,
        #[arg(long, default_value = "1027")]
        version: String,
    },
    /// Decode every body in a `palpa body` output dir to JSON (verified variants only)
    Export {
        /// Directory written by `palpa body`
        dir: PathBuf,
        /// Output JSON file
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value = "1027")]
        version: String,
    },
    /// Check decoded `insert_x`/`insert_y` against the `_t3` export's block inserts
    Oracle {
        /// Directory written by `palpa body`
        dir: PathBuf,
        /// The `_t3` drawing of the same sheet
        #[arg(long)]
        t3: PathBuf,
        #[arg(long, default_value = "1027")]
        version: String,
    },
    /// Bit-level diff of two drawings' class bodies, paired by handle
    Diff {
        /// Baseline drawing
        a: PathBuf,
        /// Drawing with one parameter changed
        b: PathBuf,
        /// Only this class (default: every TCH_* class)
        #[arg(long)]
        class: Option<String>,
        /// Write the full diff (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
    },
    /// Run the PRD §6 explicit-geometry cases: pack rooms in a band, report
    /// areas and window adjacency, lock a room, cut the corridor, or run out
    /// of budget — each with an explainable status
    Plan {
        /// a | b | c | d | e | f | all (default: all)
        #[arg(default_value = "all")]
        case: String,
        /// Write the full result (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
        /// Write a review sheet (SVG); with `all`, <stem>-<case>.svg per case
        #[arg(long)]
        svg: Option<PathBuf>,
        /// Write room rows (CSV) for every candidate
        #[arg(long)]
        csv: Option<PathBuf>,
        /// Write scheme DXF layers; with `all`, <stem>-<case>.dxf per case
        #[arg(long)]
        dxf: Option<PathBuf>,
        /// Run one explicit site (JSON, drawing coordinates) instead of cases
        #[arg(long)]
        site: Option<PathBuf>,
        /// Write an export manifest (single case/site only)
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Write candidate differences (JSON; single case/site only)
        #[arg(long)]
        diff: Option<PathBuf>,
        /// Formal selection: 1-based candidate index. Needs `--selection`.
        /// Without it every sheet is stamped as a draft (PRD F6).
        #[arg(long, value_name = "N", requires = "selection")]
        select: Option<usize>,
        /// Selection record (JSON) proving the candidate was reviewed:
        /// `{"candidate": N, "reviewed": true, "verification": "passed", "id": …}`
        #[arg(long, value_name = "PATH")]
        selection: Option<PathBuf>,
    },
    /// Blind-test scoring (PRD §7): reconstruct the space graph and compare it
    /// with human labels — room IoU, precision/recall, door-connection F1
    Bench {
        /// Labels JSON: { drawing, rooms: [{id, polygon, area_m2}], doors: [{center, rooms}] }
        labels: PathBuf,
        /// Write the report (JSON)
        #[arg(long)]
        json: Option<PathBuf>,
        /// IoU raster cell, mm
        #[arg(long, default_value_t = 50.0)]
        cell: f64,
        /// Minimum IoU for a one-to-one room match
        #[arg(long, default_value_t = 0.5)]
        iou: f64,
        /// Door-centre match tolerance, mm
        #[arg(long, default_value_t = 300.0)]
        door_tol: f64,
        /// Endpoint snap tolerance for the reconstruction, mm
        #[arg(long, default_value_t = 2.0)]
        tol: f64,
    },
    /// Reconstruct rooms from the drawing's Tianzheng walls (axis + left/right widths)
    Space {
        dwg: PathBuf,
        /// Endpoint snap tolerance, mm
        #[arg(long, default_value_t = 2.0)]
        tol: f64,
        /// Apply a correction patch (JSON): add_face / assign_host. Its
        /// `base_sha256` must match the drawing, or the patch is refused.
        #[arg(long)]
        patch: Option<PathBuf>,
        /// Write a snapshot (source digest + revision + patch) for restore/undo
        #[arg(long)]
        snapshot: Option<PathBuf>,
        /// Restore a snapshot; the drawing digest must match, and the result
        /// is a new revision
        #[arg(long, conflicts_with_all = ["patch", "undo"])]
        restore: Option<PathBuf>,
        /// Undo the last operation of a snapshot's patch, as a new revision
        #[arg(long, conflicts_with_all = ["patch", "restore"])]
        undo: Option<PathBuf>,
        /// Write the reconstruction (JSON) to this file
        #[arg(long)]
        json: Option<PathBuf>,
        /// Export a new read-only scene directory (JSON, linked SVG, manifest)
        #[arg(long)]
        scene_out: Option<PathBuf>,
        /// Draft a Site JSON from one reconstructed room (e.g. room#10)
        #[arg(long, value_name = "ROOM", requires = "draft_out")]
        draft_site: Option<String>,
        /// Output path for --draft-site
        #[arg(long, value_name = "PATH", requires = "draft_site")]
        draft_out: Option<PathBuf>,
        /// Expected space revision for --draft-site; a mismatch is refused
        #[arg(long, value_name = "SHA", requires = "draft_site")]
        expect_revision: Option<String>,
    },
    /// Geometry review of one wall resize: room-change classification, old/new
    /// boundary overlay SVG and report skeleton (read-only; nothing is written to the DWG)
    SceneReview {
        dwg: PathBuf,
        /// Scene wall id (`wall-<source>-<handle>`) or raw handle (e.g. 0xFF9E5)
        #[arg(long)]
        wall: String,
        /// Target total thickness in mm (centred: left = right = thickness / 2)
        #[arg(long)]
        thickness: f64,
        /// New output directory (must not exist)
        #[arg(long)]
        out: PathBuf,
    },
    /// Draft conversion/completion: legacy draft → standard, draft + fill → Site task
    Draft {
        #[command(subcommand)]
        cmd: DraftCmd,
    },
    /// Stable identities across scene versions: ledger init / map (JSON only,
    /// no SQLite or .palpa container yet)
    Lineage {
        #[command(subcommand)]
        cmd: LineageCmd,
    },
    /// Apply one confirmed edit to a NEW DWG (source untouched): journaled,
    /// idempotent by operation id, reopened and verified before commit
    Edit {
        #[command(subcommand)]
        cmd: EditCmd,
    },
    /// Serve the read/query tools over MCP (stdio), so an agent can drive the IR
    Mcp {
        /// Persist plan sessions/jobs under this directory for a new process
        #[arg(long)]
        store: Option<PathBuf>,
        /// Local role: viewer (read-only), planner (default), admin
        #[arg(long, default_value = "planner", value_parser = ["viewer", "planner", "admin"])]
        role: String,
        /// Local principal for per-project ACLs (asserted, not authenticated).
        /// Ignored when --auth resolves the principal from the token map.
        #[arg(long, default_value = "local")]
        principal: String,
        /// JSON ACL: {"alice": {"alpha": "planner", "beta": "viewer"}}
        #[arg(long)]
        acl: Option<PathBuf>,
        /// JSON token map: {"tokens": {"<token>": "<principal>"}}
        #[arg(long)]
        auth: Option<PathBuf>,
        /// Bearer token for --auth (prefer PALPA_MCP_TOKEN over argv)
        #[arg(long, requires = "auth")]
        token: Option<String>,
    },
    /// Inspect the schema registry
    Schema {
        #[command(subcommand)]
        cmd: SchemaCmd,
    },
    /// Decode a payload (hex string or @file) with a schema
    Decode {
        class: String,
        /// Hex payload (0x… allowed) or @path to a binary blob
        #[arg(long)]
        hex: String,
        /// DXF version code: 1018 | AC1018 (1015/1018/1021/1024/1027/1032)
        #[arg(long, default_value = "1018")]
        version: String,
        #[arg(long)]
        json: Option<PathBuf>,
        /// Only this layout variant (default: the one that verifies)
        #[arg(long)]
        variant: Option<String>,
    },
    /// Decode → encode and compare bit-for-bit with the payload
    Roundtrip {
        class: String,
        #[arg(long)]
        hex: String,
        #[arg(long, default_value = "1018")]
        version: String,
        /// Only this layout variant (default: try every variant)
        #[arg(long)]
        variant: Option<String>,
    },
    /// Build IR from a confirmed schema (rejects hypothesis/partial)
    Ir {
        class: String,
        #[arg(long)]
        hex: String,
        #[arg(long, default_value = "1018")]
        version: String,
        #[arg(long, default_value_t = 0)]
        handle: u64,
        #[arg(long, default_value = "0")]
        layer: String,
        /// Only this layout variant (default: the one that verifies)
        #[arg(long)]
        variant: Option<String>,
    },
}

#[derive(Subcommand)]
enum LineageCmd {
    /// Create a first-generation ledger from a scene JSON (`scene.json` or `cad_scene view=full`)
    Init {
        scene: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Map a new scene onto an existing ledger; writes the new ledger and prints the report
    Map {
        ledger: PathBuf,
        scene: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Also write the mapping report to this file
        #[arg(long)]
        report: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum EditCmd {
    /// Centred wall-width resize — the same operation `cad_edit` runs over MCP
    Wall {
        /// Source DWG (never modified)
        dwg: PathBuf,
        /// New output DWG; must not exist and must not be the source
        #[arg(long)]
        out: PathBuf,
        /// Scene wall id (`wall-<source>-<handle>`) or raw handle (e.g. 0xFF9E5)
        #[arg(long)]
        wall: String,
        /// Target total thickness in mm (left = right = thickness / 2)
        #[arg(long)]
        thickness: f64,
        /// Scene revision from `palpa space --scene-out` / `cad_scene`
        #[arg(long)]
        base_revision: String,
        /// after.revision of the confirmed `cad_scene` preview
        #[arg(long)]
        confirm_preview: String,
        /// Idempotency key: same id + same request replays, never rewrites
        #[arg(long)]
        operation_id: String,
    },
}

#[derive(Subcommand)]
enum DraftCmd {
    /// Convert a legacy draft (band.corridor_y) to the standard band.corridor
    Convert {
        #[arg(long)]
        draft: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Complete a draft: fill only the missing fields and emit a Site task
    Complete {
        #[arg(long)]
        draft: PathBuf,
        #[arg(long)]
        fill: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Expected draft source revision; a mismatch is refused
        #[arg(long)]
        expect_revision: Option<String>,
    },
}

#[derive(Subcommand)]
enum SchemaCmd {
    /// List schemas with status and field count
    List,
    /// Print one schema as JSON
    Show { class: String },
}

fn default_schema_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PALPA_SCHEMA_DIR") {
        if !d.is_empty() && std::path::Path::new(&d).exists() {
            return PathBuf::from(d);
        }
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
    {
        for candidate in [
            exe_dir.join("schema/classes"),
            exe_dir.join("../schema/classes"),
            exe_dir.join("../Resources/schema/classes"),
        ] {
            if candidate.exists() {
                return candidate;
            }
        }
    }
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/classes");
    if workspace.exists() {
        workspace
    } else {
        PathBuf::from("schema/classes")
    }
}

fn parse_hex(input: &str) -> Result<Vec<u8>, String> {
    if let Some(path) = input.strip_prefix('@') {
        return std::fs::read(path).map_err(|e| format!("read {path}: {e}"));
    }
    let clean: String = input
        .trim()
        .trim_start_matches("0x")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != ':')
        .collect();
    if clean.len() % 2 != 0 {
        return Err("hex payload has odd number of digits".into());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let bytes = clean.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char)
            .to_digit(16)
            .ok_or_else(|| format!("bad hex digit {:?}", bytes[i] as char))?;
        let lo = (bytes[i + 1] as char)
            .to_digit(16)
            .ok_or_else(|| format!("bad hex digit {:?}", bytes[i + 1] as char))?;
        out.push((hi * 16 + lo) as u8);
    }
    Ok(out)
}

fn load_schemas(
    reg: &Registry,
    class: &str,
    variant: Option<&str>,
    version: Option<&str>,
) -> Result<Vec<SchemaFile>, String> {
    let mut out: Vec<SchemaFile> = reg.candidates(class).to_vec();
    if let Some(want) = variant {
        out.retain(|s| s.variant.as_deref() == Some(want));
    }
    if let Some(code) = version {
        // A schema is only valid for the DXF versions it was verified against;
        // an empty list means "no claim yet" and is allowed for probes.
        out.retain(|s| s.versions.is_empty() || s.versions.iter().any(|v| v == code));
    }
    if out.is_empty() {
        return Err(format!(
            "no schema for `{class}`{} → version {} in registry ({} schemas: {})",
            variant.map(|v| format!(" variant {v}")).unwrap_or_default(),
            version.unwrap_or("-"),
            reg.len(),
            reg.iter()
                .map(|s| format!(
                    "{}[{}]",
                    s.class,
                    s.variant.as_deref().unwrap_or("-")
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(out)
}

fn version_code(input: &str) -> String {
    DecodeOptions::parse_version(input)
        .map(|c| c.to_string())
        .unwrap_or_else(|_| input.trim().trim_start_matches("AC").to_string())
}

/// Decode options for a `--version` value. Accepts the classic codes (`1027`,
/// `AC1027`) plus the T20V8 string-value format suffix (`1027v9`): the numeric
/// part selects the DXF version, the `v9` suffix only selects schema variants.
fn version_opts(input: &str) -> Result<DecodeOptions, String> {
    let base = input.trim().trim_start_matches("AC").trim_start_matches("ac");
    let base = base.strip_suffix("v9").unwrap_or(base);
    DecodeOptions::parse_version(base).map(DecodeOptions::new)
}

/// Sibling `.text.bin` of a `.main.bin` body file (v9 bodies carry both streams).
fn text_path_for(main: &Path) -> PathBuf {
    let s = main.to_string_lossy();
    PathBuf::from(format!(
        "{}.text.bin",
        s.strip_suffix(".main.bin").unwrap_or(&s)
    ))
}

/// True when the schema reads the text stream (`stu` / `sv` readers). Classic
/// schemas ignore the text stream (their text reads are not modelled), so they
/// keep using the main-stream-only roundtrip even when a `.text.bin` exists.
fn schema_uses_text(schema: &SchemaFile) -> bool {
    fn any(fields: &[palpa_schema::Field]) -> bool {
        fields.iter().any(|f| {
            matches!(
                f.reader,
                palpa_schema::Reader::Stu | palpa_schema::Reader::Sv
            ) || any(&f.fields)
        })
    }
    any(&schema.fields)
}

/// 1e-6 key for matching drawing coordinates across drawings.
fn quantize(v: f64) -> u64 {
    (v * 1e6).round() as i64 as u64
}

/// First differing bit and how many bits differ, over `bits` positions.
fn bit_diff(a: &[u8], b: &[u8], bits: usize) -> (Option<usize>, usize) {
    let at = |d: &[u8], i: usize| -> bool {
        d.get(i / 8).is_some_and(|byte| byte & (0x80 >> (i % 8)) != 0)
    };
    let mut first = None;
    let mut count = 0;
    for i in 0..bits {
        if at(a, i) != at(b, i) {
            first.get_or_insert(i);
            count += 1;
        }
    }
    (first, count)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();
    let registry = || Registry::load_dir(&cli.schema_dir).map_err(|e| e.to_string());
    match cli.cmd {
        Cmd::Scan {
            dwg,
            json,
            extract_dir,
            class,
            records,
            prefix,
        } => {
            let scan = palpa_dwg::scan(&dwg).map_err(|e| e.to_string())?;
            let mut extracted = None;
            if let Some(dir) = &extract_dir {
                let m = palpa_dwg::extract(&scan, dir, class.as_deref())
                    .map_err(|e| e.to_string())?;
                extracted = Some(m);
            }
            println!(
                "{}: {} | classes {} | entities {} (unknown {}) | objects {} (unknown {})",
                scan.path,
                scan.file_version,
                scan.class_total,
                scan.entity_total,
                scan.unknown_entities,
                scan.object_total,
                scan.unknown_objects
            );
            let tz_classes: Vec<_> = scan.classes.iter().filter(|c| c.is_tch).collect();
            if tz_classes.is_empty() {
                println!("TCH_* classes: none in CLASSES section");
            } else {
                println!("TCH_* classes ({}):", tz_classes.len());
                for c in &tz_classes {
                    println!(
                        "  [{}] dxf={} cpp={} app={} entity={} flags=0x{:x} count={}",
                        c.class_number,
                        c.dxf_name,
                        c.cpp_name,
                        c.app_name,
                        c.is_entity,
                        c.proxy_flags,
                        c.instance_count
                    );
                }
            }
            if scan.tch_counts.is_empty() {
                println!("palpa records (unknown-class): 0");
            } else {
                println!("palpa records (unknown-class):");
                for (k, v) in &scan.tch_counts {
                    println!("  {k}: {v}");
                }
            }
            let recs: Vec<_> = scan.tch_records().collect();
            if records || prefix {
                for r in &recs {
                    let pre: String = r.payload[..r.payload.len().min(16)]
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect();
                    println!(
                        "  {} {} handle={} len={} prefix={}{}",
                        r.kind,
                        r.name,
                        r.handle,
                        r.payload_len,
                        pre,
                        r.layer.as_ref().map(|l| format!(" layer={l}")).unwrap_or_default()
                    );
                }
            }
            if let Some(m) = &extracted {
                println!(
                    "extracted {} payloads to {} (manifest: {})",
                    m.files.len(),
                    m.out_dir,
                    Path::new(&m.out_dir).join("manifest.json").display()
                );
            }
            if let Some(out) = &json {
                let mut v = scan.to_json(records, prefix);
                if let Some(m) = &extracted {
                    v["extract"] = serde_json::to_value(m).map_err(|e| e.to_string())?;
                }
                let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                if let Some(parent) = out.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(out, text).map_err(|e| format!("write {}: {e}", out.display()))?;
                println!("report written to {}", out.display());
            }
        }
        Cmd::Filer {
            dwg,
            class,
            records,
            json,
        } => {
            let dumped = palpa_dwg::filer::dump(&dwg, class.as_deref())
                .map_err(|e| e.to_string())?;
            let stats = palpa_dwg::filer::summarize(&dumped);
            println!("{}: {} palpa records", dwg.display(), dumped.len());
            for (class, s) in &stats {
                print!(
                    "  {class}: {}/{} decoded, fields {}..{}",
                    s.decoded,
                    s.records,
                    if s.decoded == 0 { 0 } else { s.field_min },
                    s.field_max
                );
                if s.texts > 0 {
                    print!(", texts {}", s.texts);
                }
                if s.refs > 0 {
                    print!(", refs {}", s.refs);
                }
                for (reason, n) in &s.reasons {
                    print!(", {n} failed ({reason})");
                }
                println!();
            }
            if records {
                for r in &dumped {
                    match r.record() {
                        Some(rec) => println!(
                            "  {} {} handle={} len={} fields={} texts={:?} refs={} tokens=[{}]",
                            r.kind,
                            r.class,
                            r.handle,
                            r.payload_len,
                            rec.fields.len(),
                            rec.texts,
                            rec.references.len(),
                            palpa_dwg::filer::tokens(rec)
                        ),
                        None => println!(
                            "  {} {} handle={} len={} decode failed",
                            r.kind, r.class, r.handle, r.payload_len
                        ),
                    }
                }
            }
            if let Some(out) = &json {
                let v = serde_json::json!({
                    "path": dwg.display().to_string(),
                    "records": dumped.iter().map(|r| r.to_json()).collect::<Vec<_>>(),
                });
                let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                if let Some(parent) = out.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(out, text).map_err(|e| format!("write {}: {e}", out.display()))?;
                println!("dump written to {}", out.display());
            }
        }
        Cmd::Native { dwg, json: out } => {
            let entities = palpa_dwg::native::dump(&dwg).map_err(|e| e.to_string())?;
            println!("{}: {} entities", dwg.display(), entities.len());
            for (ty, n) in palpa_dwg::native::counts(&entities) {
                println!("  {ty}: {n}");
            }
            if let Some(out) = &out {
                let v = serde_json::json!({
                    "path": dwg.display().to_string(),
                    "entities": entities,
                });
                let text = serde_json::to_string(&v).map_err(|e| e.to_string())?;
                if let Some(parent) = out.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(out, text).map_err(|e| format!("write {}: {e}", out.display()))?;
                println!("dump written to {}", out.display());
            }
        }
        Cmd::Dxf { dwg, out, json } => {
            let mut reader =
                acadrust::DwgReader::from_file(&dwg).map_err(|e| e.to_string())?;
            let src: acadrust::CadDocument = reader.read().map_err(|e| e.to_string())?;
            let mut bridge = palpa_cad::bridge::from_acadrust(&src);
            // Keep the source's DXF version: a T20V8 reader then takes the
            // same code path as it does for the original file.
            bridge
                .drawing
                .header
                .set_str("ACADVER", src.version.as_str());
            let bytes = palpa_cad::dxf::write(&bridge.drawing, &out)?;

            // Read the file back: a DXF nobody can parse is not an export.
            let back = palpa_cad::dxf::read(&bytes, "roundtrip.dxf")?;
            let read_back = back.model.iter().count();
            let read_back_block_entities: usize =
                back.blocks.values().map(|b| b.entities.iter().count()).sum();
            let missing_blocks: Vec<&str> = bridge
                .drawing
                .blocks
                .keys()
                .filter(|name| back.block(name).is_none())
                .map(|name| name.as_str())
                .collect();

            // Second, independent reader: the DXF must also parse in acadrust,
            // which shares no code with the writer.
            let independent =
                acadrust::DxfReader::from_file(&out).map_err(|e| e.to_string())?;
            let reread: acadrust::CadDocument =
                independent.read().map_err(|e| e.to_string())?;
            let mut reread_types: std::collections::BTreeMap<String, usize> =
                std::collections::BTreeMap::new();
            for e in reread.entities() {
                *reread_types
                    .entry(palpa_cad::bridge::type_name(e).to_string())
                    .or_insert(0) += 1;
            }
            let reread_total: usize = reread_types.values().sum();

            let r = &bridge.report;
            println!(
                "{}: {} entities → {} mapped ({} model / {} in {} blocks), {} skipped",
                dwg.display(),
                r.source_entities,
                r.mapped_total(),
                r.model_entities,
                r.block_entities,
                r.blocks,
                r.skipped_total()
            );
            for (ty, n) in &r.mapped {
                println!("  {ty}: {n}");
            }
            for (ty, n) in &r.skipped {
                println!("  {ty}: {n} (no substrate mapping, not written)");
            }
            println!(
                "wrote {} ({} bytes, {} layers); read back {} model entities, {} block entities in {} blocks",
                out.display(),
                bytes.len(),
                r.layers,
                read_back,
                read_back_block_entities,
                back.blocks.len()
            );
            if !missing_blocks.is_empty() {
                println!(
                    "  {} blocks did not survive: {}",
                    missing_blocks.len(),
                    missing_blocks.join(", ")
                );
            }
            println!(
                "  independent reread (acadrust): {} entities {}",
                reread_total,
                reread_types
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );

            if let Some(jpath) = &json {
                let v = serde_json::json!({
                    "path": dwg.display().to_string(),
                    "out": out.display().to_string(),
                    "bytes": bytes.len(),
                    "source_entities": r.source_entities,
                    "mapped": r.mapped,
                    "mapped_total": r.mapped_total(),
                    "skipped": r.skipped,
                    "skipped_total": r.skipped_total(),
                    "model_entities": r.model_entities,
                    "block_entities": r.block_entities,
                    "blocks": r.blocks,
                    "layers": r.layers,
                    "read_back_model_entities": read_back,
                    "read_back_block_entities": read_back_block_entities,
                    "read_back_blocks": back.blocks.len(),
                    "missing_blocks": missing_blocks,
                    "acadrust_dxf_entities": reread_total,
                    "acadrust_dxf_types": reread_types,
                });
                let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                if let Some(parent) = jpath.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(jpath, text)
                    .map_err(|e| format!("write {}: {e}", jpath.display()))?;
            }
        }
        Cmd::Preview {
            dwg,
            out,
            window,
            json,
        } => {
            let mut reader =
                acadrust::DwgReader::from_file(&dwg).map_err(|e| e.to_string())?;
            let src: acadrust::CadDocument = reader.read().map_err(|e| e.to_string())?;
            let bridge = palpa_cad::bridge::from_acadrust(&src);
            let extents = palpa_cad::preview::model_extents(&bridge.drawing);

            let frame = match &window {
                Some(spec) => {
                    let v: Vec<f64> = spec
                        .split(',')
                        .map(|t| t.trim().parse::<f64>())
                        .collect::<Result<_, _>>()
                        .map_err(|_| format!("bad --window `{spec}`: expected x0,y0,x1,y1"))?;
                    if v.len() != 4 {
                        return Err(format!("bad --window `{spec}`: expected 4 numbers"));
                    }
                    Some(palpa_cad::geom::Bounds2::new(
                        palpa_cad::geom::Vec2::new(v[0], v[1]),
                        palpa_cad::geom::Vec2::new(v[2], v[3]),
                    ))
                }
                // Frame the geometry we actually have, not the renderer's own
                // bounds: an empty block parked far away would shrink the plan
                // to a speck.
                None if !extents.is_empty() => Some(extents),
                None => None,
            };

            let bytes = palpa_cad::preview::write(&bridge.drawing, &out, frame)?;
            let shown = frame.as_ref().unwrap_or(&extents);
            println!(
                "{}: {} model entities → {} ({} bytes)",
                dwg.display(),
                bridge.report.model_entities,
                out.display(),
                bytes.len()
            );
            println!(
                "  drawing extents x {:.1}..{:.1}  y {:.1}..{:.1}  ({:.1} × {:.1})",
                extents.min.x,
                extents.max.x,
                extents.min.y,
                extents.max.y,
                extents.width(),
                extents.height()
            );
            if frame.is_some() {
                println!(
                    "  framed x {:.1}..{:.1}  y {:.1}..{:.1}",
                    shown.min.x, shown.max.x, shown.min.y, shown.max.y
                );
            } else {
                println!("  framed the extents (pass --window x0,y0,x1,y1 to zoom)");
            }

            if let Some(jpath) = &json {
                let v = serde_json::json!({
                    "path": dwg.display().to_string(),
                    "out": out.display().to_string(),
                    "bytes": bytes.len(),
                    "model_entities": bridge.report.model_entities,
                    "block_entities": bridge.report.block_entities,
                    "extents": [extents.min.x, extents.min.y, extents.max.x, extents.max.y],
                    "frame": [shown.min.x, shown.min.y, shown.max.x, shown.max.y],
                    "windowed": frame.is_some(),
                });
                let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                if let Some(parent) = jpath.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(jpath, text)
                    .map_err(|e| format!("write {}: {e}", jpath.display()))?;
            }
        }
        Cmd::Body { dwg, class, out } => {
            let bodies = palpa_dwg::filer::bodies(&dwg, class.as_deref())
                .map_err(|e| e.to_string())?;
            let mut per_class: std::collections::BTreeMap<&str, (usize, usize, usize)> =
                std::collections::BTreeMap::new();
            for b in &bodies {
                let e = per_class.entry(b.class.as_str()).or_insert((0, usize::MAX, 0));
                e.0 += 1;
                e.1 = e.1.min(b.at.main_bits);
                e.2 = e.2.max(b.at.main_bits);
            }
            for (class, (n, min, max)) in &per_class {
                println!("  {class}: {n} bodies, main bits {min}..{max}");
            }
            let n = palpa_dwg::filer::write_bodies(&bodies, &out).map_err(|e| e.to_string())?;
            println!("{n} bodies written to {}", out.display());
        }
        Cmd::Verify { dir, version } => {
            let reg = registry()?;
            let vcode = version_code(&version);
            let opts = version_opts(&version)?;
            let mut entries: Vec<_> = std::fs::read_dir(&dir)
                .map_err(|e| format!("read {}: {e}", dir.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect();
            entries.sort();
            println!(
                "{:<18} {:<8} {:<10} {:>7} {:>6} {:>6} {:>12}",
                "class", "variant", "schema", "bodies", "equal", "differ", "bits covered"
            );
            for class_dir in entries {
                let class = class_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string();
                let candidates: Vec<_> = reg
                    .candidates(&class)
                    .iter()
                    .filter(|s| {
                        !s.fields.is_empty()
                            && (s.versions.is_empty() || s.versions.iter().any(|v| v == &vcode))
                    })
                    .cloned()
                    .collect();
                if candidates.is_empty() {
                    println!("{class:<18} {:>8} {:>10} {:>7}", "-", "-", "-");
                    continue;
                }
                let files: Vec<_> = std::fs::read_dir(&class_dir)
                    .map_err(|e| e.to_string())?
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.to_string_lossy().ends_with(".main.bin"))
                    .collect();
                let mut won = vec![0usize; candidates.len()];
                let mut unmatched = 0usize;
                let mut consumed = vec![0usize; candidates.len()];
                let mut bits = vec![0usize; candidates.len()];
                let mut text_consumed = vec![0usize; candidates.len()];
                let mut text_bits = vec![0usize; candidates.len()];
                for file in &files {
                    let data = std::fs::read(file).map_err(|e| e.to_string())?;
                    let text_data = std::fs::read(text_path_for(file)).ok();
                    let mut matched = false;
                    for (i, schema) in candidates.iter().enumerate() {
                        let result = match (&text_data, schema_uses_text(schema)) {
                            (Some(tb), true) => roundtrip_with_text(schema, &data, Some(tb), &opts),
                            _ => roundtrip(schema, &data, &opts),
                        };
                        if let Ok((_, report)) = result {
                            if report.equal {
                                won[i] += 1;
                                consumed[i] += report.bits_consumed;
                                bits[i] += report.bits_in;
                                text_consumed[i] += report.text_bits_consumed;
                                text_bits[i] += report.text_bits_in;
                                matched = true;
                                break;
                            }
                        }
                    }
                    if !matched {
                        unmatched += 1;
                    }
                }
                for (i, schema) in candidates.iter().enumerate() {
                    println!(
                        "{class:<18} {:<8} {:<10} {:>7} {:>6} {:>6} {:>12}",
                        schema.variant.as_deref().unwrap_or("-"),
                        schema.status.as_str(),
                        files.len(),
                        won[i],
                        files.len() - won[i],
                        if won[i] > 0 {
                            let main = format!("{}/{}", consumed[i] / won[i], bits[i] / won[i]);
                            if text_bits[i] > 0 {
                                format!("{main}+t{}", text_consumed[i] / won[i])
                            } else {
                                main
                            }
                        } else {
                            "-".to_string()
                        }
                    );
                }
                if unmatched > 0 {
                    println!(
                        "{class:<18} {:<8} {:<10} {:>7} {:>6} {:>6} {:>12}",
                        "-", "-", files.len(), 0, unmatched, "-"
                    );
                }
            }
        }
        Cmd::Export { dir, out, version } => {
            let reg = registry()?;
            let vcode = version_code(&version);
            let opts = version_opts(&version)?;
            let mut entries: Vec<_> = std::fs::read_dir(&dir)
                .map_err(|e| format!("read {}: {e}", dir.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect();
            entries.sort();
            let mut records = Vec::new();
            let (mut ok, mut failed) = (0usize, 0usize);
            for class_dir in entries {
                let class = class_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string();
                let candidates: Vec<_> = reg
                    .candidates(&class)
                    .iter()
                    .filter(|s| {
                        !s.fields.is_empty()
                            && (s.versions.is_empty() || s.versions.iter().any(|v| v == &vcode))
                    })
                    .cloned()
                    .collect();
                let mut files: Vec<_> = std::fs::read_dir(&class_dir)
                    .map_err(|e| e.to_string())?
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.to_string_lossy().ends_with(".main.bin"))
                    .collect();
                files.sort();
                for file in files {
                    let data = std::fs::read(&file).map_err(|e| e.to_string())?;
                    let text_data = std::fs::read(text_path_for(&file)).ok();
                    let handle = file
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default()
                        .trim_end_matches(".main.bin")
                        .to_string();
                    let mut hit = None;
                    for schema in &candidates {
                        let result = match (&text_data, schema_uses_text(schema)) {
                            (Some(tb), true) => roundtrip_with_text(schema, &data, Some(tb), &opts),
                            _ => roundtrip(schema, &data, &opts),
                        };
                        if let Ok((decoded, report)) = result {
                            if report.equal {
                                hit = Some((schema, decoded));
                                break;
                            }
                        }
                    }
                    match hit {
                        Some((schema, decoded)) => {
                            ok += 1;
                            records.push(serde_json::json!({
                                "class": class,
                                "variant": schema.variant,
                                "handle": handle,
                                "verified": true,
                                "fields": decoded.to_json()["fields"].clone(),
                            }));
                        }
                        None => {
                            failed += 1;
                            records.push(serde_json::json!({
                                "class": class,
                                "handle": handle,
                                "verified": false,
                            }));
                        }
                    }
                }
            }
            let text = serde_json::to_string_pretty(&serde_json::json!({
                "dir": dir.display().to_string(),
                "verified": ok,
                "unverified": failed,
                "records": records,
            }))
            .map_err(|e| e.to_string())?;
            std::fs::write(&out, text).map_err(|e| format!("write {}: {e}", out.display()))?;
            println!("{ok} verified, {failed} unverified → {}", out.display());
        }
        Cmd::Oracle { dir, t3, version } => {
            let reg = registry()?;
            let vcode = version_code(&version);
            let opts = DecodeOptions::new(DecodeOptions::parse_version(&version)?);
            let entities = palpa_dwg::native::dump(&t3).map_err(|e| e.to_string())?;
            let mut inserts: std::collections::BTreeSet<(u64, u64)> = std::collections::BTreeSet::new();
            for e in &entities {
                // Placement points only: block inserts and text insertions.
                match e.get("type").and_then(|t| t.as_str()) {
                    Some("INSERT") | Some("TEXT") | Some("MTEXT") => {}
                    _ => continue,
                }
                let Some(p) = e.get("insert").and_then(|p| p.as_array()) else {
                    continue;
                };
                let (Some(x), Some(y)) = (p.first().and_then(|v| v.as_f64()), p.get(1).and_then(|v| v.as_f64())) else {
                    continue;
                };
                inserts.insert((quantize(x), quantize(y)));
            }
            println!("{}: {} block inserts", t3.display(), inserts.len());
            println!(
                "{:<18} {:<8} {:>7} {:>9} {:>9} {:>9}",
                "class", "variant", "bodies", "verified", "insert", "oracle hit"
            );
            let mut entries: Vec<_> = std::fs::read_dir(&dir)
                .map_err(|e| format!("read {}: {e}", dir.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect();
            entries.sort();
            for class_dir in entries {
                let class = class_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string();
                let candidates: Vec<_> = reg
                    .candidates(&class)
                    .iter()
                    .filter(|s| {
                        !s.fields.is_empty()
                            && (s.versions.is_empty() || s.versions.iter().any(|v| v == &vcode))
                    })
                    .cloned()
                    .collect();
                let mut files: Vec<_> = std::fs::read_dir(&class_dir)
                    .map_err(|e| e.to_string())?
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.to_string_lossy().ends_with(".main.bin"))
                    .collect();
                files.sort();
                let mut stats = vec![[0usize; 3]; candidates.len()]; // verified, with_insert, hit
                for file in &files {
                    let data = std::fs::read(file).map_err(|e| e.to_string())?;
                    for (i, schema) in candidates.iter().enumerate() {
                        let Ok((decoded, report)) = roundtrip(schema, &data, &opts) else {
                            continue;
                        };
                        if !report.equal {
                            continue;
                        }
                        stats[i][0] += 1;
                        let (Some(x), Some(y)) = (
                            decoded.field("insert_x").and_then(|v| v.as_f64()),
                            decoded.field("insert_y").and_then(|v| v.as_f64()),
                        ) else {
                            break;
                        };
                        stats[i][1] += 1;
                        if inserts.contains(&(quantize(x), quantize(y))) {
                            stats[i][2] += 1;
                        }
                        break;
                    }
                }
                for (i, schema) in candidates.iter().enumerate() {
                    let [verified, with_insert, hit] = stats[i];
                    println!(
                        "{class:<18} {:<8} {:>7} {verified:>9} {with_insert:>9} {hit:>9}",
                        schema.variant.as_deref().unwrap_or("-"),
                        files.len()
                    );
                }
            }
        }
        Cmd::Diff { a, b, class, json } => {
            let first = palpa_dwg::filer::bodies(&a, class.as_deref()).map_err(|e| e.to_string())?;
            let second = palpa_dwg::filer::bodies(&b, class.as_deref()).map_err(|e| e.to_string())?;
            let index: std::collections::BTreeMap<(String, String), &palpa_dwg::filer::Body> = first
                .iter()
                .map(|x| ((x.class.clone(), x.handle.clone()), x))
                .collect();
            let mut per_class: std::collections::BTreeMap<String, [usize; 3]> =
                std::collections::BTreeMap::new(); // pairs, identical, differing
            let mut unmatched = 0usize;
            let mut records = Vec::new();
            for y in &second {
                let key = (y.class.clone(), y.handle.clone());
                let Some(x) = index.get(&key) else {
                    unmatched += 1;
                    continue;
                };
                let bits = x.at.main_bits.max(y.at.main_bits);
                let (first_diff, differing) = bit_diff(&x.main, &y.main, bits);
                let text_same = x.text == y.text;
                let handles_same = x.handles == y.handles;
                let entry = per_class.entry(y.class.clone()).or_insert([0, 0, 0]);
                entry[0] += 1;
                if first_diff.is_none() && text_same && handles_same {
                    entry[1] += 1;
                    continue;
                }
                entry[2] += 1;
                records.push(serde_json::json!({
                    "class": y.class,
                    "handle": y.handle,
                    "main_bits_a": x.at.main_bits,
                    "main_bits_b": y.at.main_bits,
                    "first_diff_bit": first_diff,
                    "differing_bits": differing,
                    "text_differs": !text_same,
                    "handles_differ": !handles_same,
                }));
            }
            println!(
                "{:<18} {:>7} {:>10} {:>10}",
                "class", "pairs", "identical", "differing"
            );
            for (class, [pairs, same, diff]) in &per_class {
                println!("{class:<18} {pairs:>7} {same:>10} {diff:>10}");
            }
            if unmatched > 0 {
                println!("unmatched records in b (no handle in a): {unmatched}");
            }
            for r in records.iter().take(20) {
                println!(
                    "  {} {} first_diff_bit={} diff_bits={}{}{}",
                    r["class"].as_str().unwrap_or("-"),
                    r["handle"].as_str().unwrap_or("-"),
                    r["first_diff_bit"]
                        .as_u64()
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".into()),
                    r["differing_bits"],
                    if r["text_differs"].as_bool().unwrap_or(false) { " text" } else { "" },
                    if r["handles_differ"].as_bool().unwrap_or(false) { " handles" } else { "" },
                );
            }
            if let Some(out) = &json {
                let text = serde_json::to_string_pretty(&serde_json::json!({
                    "a": a.display().to_string(),
                    "b": b.display().to_string(),
                    "records": records,
                }))
                .map_err(|e| e.to_string())?;
                std::fs::write(out, text).map_err(|e| format!("write {}: {e}", out.display()))?;
                println!("diff written to {}", out.display());
            }
        }
        Cmd::Plan {
            case,
            json,
            svg,
            csv,
            dxf,
            site,
            manifest,
            diff,
            select,
            selection,
        } => {
            use palpa_plan::{
                outcome_json, prd_case, solve, solve_locked, Lock, Obstacle, Outcome, Search,
            };

            let all = ["A", "B", "C", "D", "E", "F"];
            let mut report = Vec::new();
            let mut written: Vec<(&'static str, PathBuf)> = Vec::new();
            let mut dxf_checks: Vec<serde_json::Value> = Vec::new();
            let mut case_source = serde_json::json!({"type": "prd_case"});
            let mut clearance_defaulted = false;
            let mut door_margin_defaulted = false;
            let mut transform = serde_json::json!({
                "type": "local_band", "units": "mm",
                "note": "band origin is the scheme's own (0, 0)",
            });
            let mut sheets: Vec<(
                String,
                palpa_plan::Demand,
                palpa_plan::Band,
                Vec<Lock>,
                Search,
                Outcome,
            )> = Vec::new();

            if let Some(site_path) = &site {
                let text = std::fs::read_to_string(site_path)
                    .map_err(|e| format!("read {}: {e}", site_path.display()))?;
                let parsed = palpa_plan::site::Site::from_json(&text)?;
                clearance_defaulted = parsed.clearance_defaulted;
                door_margin_defaulted = parsed.door_margin_defaulted;
                let mut site_checks = Vec::new();
                if parsed.clearance_defaulted {
                    site_checks.push(serde_json::json!({
                        "check": "clearance_default",
                        "status": "reported",
                        "detail": "site 未声明 clearance_mm，使用默认 800 mm",
                    }));
                }
                if parsed.door_margin_defaulted {
                    site_checks.push(serde_json::json!({
                        "check": "door_margin_default",
                        "status": "reported",
                        "detail": "site 未声明 program.door_margin_mm，按 0 mm 兼容（door_mm 即有效净开口，两侧无预留）；如需门框余量请显式声明",
                    }));
                }
                case_source = serde_json::json!({
                    "type": "site",
                    "site": site_path.display().to_string(),
                    "space": parsed.source.space,
                    "revision": parsed.source.revision,
                    "room": parsed.source.room,
                });
                transform = serde_json::json!({
                    "type": "identity", "units": "mm",
                    "note": "site coordinates are the drawing's own (survey grid)",
                });
                let outcome = solve_locked(
                    &parsed.demand,
                    &parsed.band,
                    &parsed.locks,
                    &parsed.search,
                );
                print_plan_case(
                    &parsed.title,
                    &parsed.band,
                    &parsed.locks,
                    &parsed.search,
                    &outcome,
                    &site_checks,
                );
                report.push(serde_json::json!({
                    "case": parsed.title,
                    "checks": site_checks,
                    "source": {
                        "site": site_path.display().to_string(),
                        "space": parsed.source.space,
                        "revision": parsed.source.revision,
                        "room": parsed.source.room,
                        "clearance_defaulted": parsed.clearance_defaulted,
                        "door_margin_defaulted": parsed.door_margin_defaulted,
                    },
                    "result": outcome_json(
                        &outcome,
                        &parsed.demand,
                        &parsed.band,
                        &parsed.locks,
                        &parsed.search,
                    ),
                }));
                sheets.push((
                    parsed.title.clone(),
                    parsed.demand,
                    parsed.band,
                    parsed.locks,
                    parsed.search,
                    outcome,
                ));
            } else {
                let wanted: Vec<&str> = if case.eq_ignore_ascii_case("all") {
                    all.to_vec()
                } else {
                    all.iter()
                        .copied()
                        .filter(|name| name.eq_ignore_ascii_case(&case))
                        .collect()
                };
                if wanted.is_empty() {
                    return Err(format!("unknown case `{case}`: use a, b, c, d, e, f or all"));
                }
                for name in wanted {
                    case_source = serde_json::json!({"type": "prd_case", "case": name});
                    let mut locks: Vec<Lock> = Vec::new();
                let mut search = Search::default();
                let mut checks: Vec<serde_json::Value> = Vec::new();

                let (demand, band, outcome) = match name {
                    "A" | "B" => {
                        let (d, b) = prd_case((4000.0, 3900.0, 3900.0));
                        let outcome = solve(&d, &b);
                        (d, b, outcome)
                    }
                    "C" => {
                        let (d, b) = prd_case((4000.0, 4000.0, 4000.0));
                        let outcome = solve(&d, &b);
                        (d, b, outcome)
                    }
                    "D" => {
                        let (d, b) = prd_case((4000.0, 3900.0, 3900.0));
                        let Outcome::Feasible(candidates) = solve(&d, &b) else {
                            return Err("case D expects A to be feasible first".into());
                        };
                        let a = candidates
                            .into_iter()
                            .find(|c| c.order == ["P", "D1", "D2"])
                            .ok_or("case D: candidate A is missing")?;
                        let lock =
                            Lock::from_candidate(&a, "P").ok_or("case D: P is missing in A")?;

                        let locked = solve_locked(
                            &d,
                            &b,
                            std::slice::from_ref(&lock),
                            &Search::default(),
                        );
                        let locked_ok = matches!(&locked, Outcome::Feasible(cs) if cs.len() == 1 && cs[0] == a);
                        checks.push(serde_json::json!({
                            "check": "lock_keeps_a",
                            "status": if locked_ok { "pass" } else { "fail" },
                            "detail": format!(
                                "lock:P on A → {}; D1/D2 numbering swap moves no wall",
                                match &locked {
                                    Outcome::Feasible(cs) => format!("{} candidate(s), identical to A: {}", cs.len(), matches!(cs.first(), Some(c) if *c == a)),
                                    other => format!("unexpected {}", other.status()),
                                }
                            ),
                        }));

                        let mut raised = d.clone();
                        raised.rooms[0].min_width_mm = 4400.0;
                        let conflict = solve_locked(
                            &raised,
                            &b,
                            std::slice::from_ref(&lock),
                            &Search::default(),
                        );
                        let conflict_ok = matches!(&conflict, Outcome::Infeasible(issues) if issues.first().is_some_and(|i| i.code == "LOCK_CONFLICT"));
                        checks.push(serde_json::json!({
                            "check": "lock_conflict",
                            "status": if conflict_ok { "expected" } else { "fail" },
                            "detail": "P raised to 4400 mm while lock:P keeps 4000 mm",
                        }));

                        let restored = solve(&d, &b);
                        let restore_ok = matches!(
                            &restored,
                            Outcome::Feasible(cs) if cs.iter().find(|c| c.order == a.order).is_some_and(|c| *c == a)
                        );
                        checks.push(serde_json::json!({
                            "check": "a_restored",
                            "status": if restore_ok { "pass" } else { "fail" },
                            "detail": "the refused request leaves A bit-for-bit reproducible",
                        }));

                        locks = vec![lock];
                        (raised, b, conflict)
                    }
                    "E" | "F" => {
                        let (d, mut b) = prd_case((4000.0, 3900.0, 3900.0));
                        b.obstacles = vec![Obstacle {
                            id: "obs-corridor".into(),
                            x0: 5000.0,
                            x1: 5100.0,
                            y0: -2000.0,
                            y1: 0.0,
                        }];
                        if name == "F" {
                            search = Search {
                                max_layouts: 1,
                                time_limit_ms: None,
                            };
                        }
                        let outcome = solve_locked(&d, &b, &[], &search);
                        (d, b, outcome)
                    }
                    _ => unreachable!(),
                };

                print_plan_case(name, &band, &locks, &search, &outcome, &checks);

                sheets.push((
                    name.to_string(),
                    demand.clone(),
                    band.clone(),
                    locks.clone(),
                    search.clone(),
                    outcome.clone(),
                ));
                report.push(serde_json::json!({
                    "case": name,
                    "checks": checks,
                    "result": outcome_json(&outcome, &demand, &band, &locks, &search),
                }));
                }
            }

            // PRD F6: a sheet is a draft unless the caller proves a reviewed
            // selection. Validated once, before anything is written.
            let stamp = plan_stamp(select, selection.as_deref(), &sheets)?;

            if let Some(path) = &json {
                let v = serde_json::json!({ "cases": report });
                let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                written.push(("json", path.clone()));
                println!("report written to {}", path.display());
            }

            if let Some(path) = &svg {
                for (name, demand, band, locks, _search, outcome) in &sheets {
                    let target = if sheets.len() == 1 {
                        path.clone()
                    } else {
                        with_case_suffix(path, name)
                    };
                    let sheet_title = if site.is_some() {
                        format!("site · {name}")
                    } else {
                        format!("PRD §6 case {name}")
                    };
                    let sheet = palpa_plan::sheet::sheet_svg(
                        outcome,
                        demand,
                        band,
                        locks,
                        &sheet_title,
                        &stamp,
                    );
                    if let Some(parent) = target.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    std::fs::write(&target, sheet)
                        .map_err(|e| format!("write {}: {e}", target.display()))?;
                    written.push(("svg", target.clone()));
                    println!("sheet written to {}", target.display());
                }
            }

            if let Some(path) = &csv {
                let rows: Vec<(&str, &Outcome)> = sheets
                    .iter()
                    .map(|(name, _, _, _, _, outcome)| (name.as_str(), outcome))
                    .collect();
                let text = palpa_plan::sheet::rooms_csv(&rows);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                written.push(("csv", path.clone()));
                println!("room csv written to {}", path.display());
            }

            if let Some(path) = &dxf {
                for (name, demand, band, locks, _search, outcome) in &sheets {
                    let panels = scheme_panels(demand, band, locks, outcome);
                    let (drawing, report) = palpa_cad::scheme::build(&panels)?;
                    let target = if sheets.len() == 1 {
                        path.clone()
                    } else {
                        with_case_suffix(path, name)
                    };
                    if let Some(parent) = target.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let bytes = palpa_cad::dxf::write(&drawing, &target)?;
                    // Read it back: scheme geometry is only delivered when an
                    // independent reader sees the same entity count.
                    let back = palpa_cad::dxf::read(&bytes, "scheme.dxf")?;
                    let read_back = back.model.iter().count();
                    if read_back != report.entities {
                        return Err(format!(
                            "DXF read-back {read_back} != written {} for {}",
                            report.entities,
                            target.display()
                        ));
                    }
                    println!(
                        "scheme dxf written to {} ({} panels, {} rooms, {} entities, read-back {})",
                        target.display(),
                        report.panels,
                        report.rooms,
                        report.entities,
                        read_back
                    );
                    written.push(("dxf", target.clone()));
                    dxf_checks.push(serde_json::json!({
                        "path": target.display().to_string(),
                        "written_entities": report.entities,
                        "read_back_entities": read_back,
                    }));
                }
            }

            if let Some(path) = &diff {
                if sheets.len() != 1 {
                    return Err(
                        "--diff requires exactly one case or a site; run a single case".into(),
                    );
                }
                let (_, _, _, _, _, outcome) = &sheets[0];
                let pairs = match outcome {
                    Outcome::Feasible(candidates) => palpa_plan::diff::pairwise(candidates),
                    _ => Vec::new(),
                };
                for pair in &pairs {
                    let moved: Vec<&str> = pair
                        .rooms
                        .iter()
                        .filter(|room| room.moved)
                        .map(|room| room.id.as_str())
                        .collect();
                    println!(
                        "  diff #{}→#{}: net {:+.2} m², efficiency {:+.2} %, preference {:+.0}, moved {}",
                        pair.from,
                        pair.to,
                        pair.net_area_delta_m2,
                        pair.efficiency_delta * 100.0,
                        pair.preference_delta,
                        if moved.is_empty() {
                            "—".to_string()
                        } else {
                            moved.join(" ")
                        }
                    );
                }
                let value = serde_json::json!({
                    "status": outcome.status(),
                    "pairs": pairs.iter().map(|pair| pair.to_json()).collect::<Vec<_>>(),
                });
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                written.push(("diff", path.clone()));
                println!(
                    "diff written to {} ({} pair(s))",
                    path.display(),
                    value["pairs"].as_array().map_or(0, Vec::len)
                );
            }            if let Some(path) = &manifest {
                if sheets.len() != 1 {
                    return Err(
                        "--manifest requires exactly one case or a site; run a single case".into(),
                    );
                }
                let (title, demand, band, locks, search, outcome) = &sheets[0];
                let manifest_base = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."));
                let mut files = Vec::new();
                for (role, artifact) in &written {
                    let bytes = std::fs::read(artifact)
                        .map_err(|e| format!("read {}: {e}", artifact.display()))?;
                    files.push(serde_json::json!({
                        "role": role,
                        // Relative to the manifest directory: the package never
                        // embeds absolute host paths.
                        "path": manifest_relative(manifest_base, artifact),
                        "bytes": bytes.len(),
                        "sha256": sha256_hex(&bytes),
                    }));
                }
                let manifest_checks: Vec<serde_json::Value> = dxf_checks
                    .iter()
                    .map(|check| {
                        let mut check = check.clone();
                        if let Some(raw) = check.get("path").and_then(|v| v.as_str()) {
                            check["path"] = serde_json::json!(manifest_relative(
                                manifest_base,
                                Path::new(raw)
                            ));
                        }
                        check
                    })
                    .collect();
                let demand_json = serde_json::json!({
                    "rooms": demand.rooms.iter().map(|room| serde_json::json!({
                        "id": room.id,
                        "kind": room.kind.label(),
                        "min_width_mm": room.min_width_mm,
                        "prefer_window": room.prefer_window,
                    })).collect::<Vec<_>>(),
                    "partition_mm": demand.partition_mm,
                    "door_mm": demand.door_mm,
                    "door_margin_mm": demand.door_margin_mm,
                    "door_required_wall_mm": demand.door_required_wall_mm(),
                    "door_basis": "effective_clear_opening",
                    "step_mm": demand.step_mm,
                });
                let demand_sha = sha256_hex(demand_json.to_string().as_bytes());
                let mut manifest_value = manifest_json(ManifestInput {
                    title,
                    source: sanitize_manifest_source(&case_source),
                    transform: transform.clone(),
                    demand: &demand_json,
                    demand_sha256: &demand_sha,
                    band,
                    locks,
                    search,
                    outcome,
                    files: &files,
                    verification: &manifest_checks,
                    declared_site: site.is_some(),
                    clearance_defaulted,
                    door_margin_defaulted,
                });
                manifest_value["path_scope"] = serde_json::json!({
                    "files": "relative_to_manifest_dir",
                    "source": "basename",
                });
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let text = serde_json::to_string_pretty(&manifest_value)
                    .map_err(|e| e.to_string())?;
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                println!(
                    "manifest written to {} ({} file(s), {} candidate(s))",
                    path.display(),
                    manifest_value["files"].as_array().map_or(0, Vec::len),
                    manifest_value["candidates"].as_array().map_or(0, Vec::len),
                );
            }


        }
        Cmd::SceneReview { dwg, wall, thickness, out } => {
            let registry = Registry::load_dir(&cli.schema_dir).map_err(|e| e.to_string())?;
            let snap = palpa_edit::scene_input::scene_from_path(&dwg, &registry)?;
            let base = snap.scene["revision"].as_str().unwrap_or_default().to_string();
            let walls_json = snap.scene["walls"].as_array().ok_or("BROKEN_SCENE")?;
            let resolved = walls_json.iter().find_map(|w| {
                let id = w["id"].as_str()?;
                let handle = w["handle"].as_str()?;
                (id == wall.as_str() || handle.eq_ignore_ascii_case(wall.as_str())).then(|| (id.to_string(), handle.to_string()))
            });
            let (wall_id, handle) = resolved.ok_or_else(|| format!("UNKNOWN_WALL: {wall}"))?;
            let preview = palpa_plan::scene::preview(
                &snap.source_sha256,
                &snap.space_revision,
                &snap.input.walls,
                &snap.input.openings,
                &snap.input.scene_skips(),
                &serde_json::json!({"resize": {
                    "base_revision": base,
                    "wall_id": wall_id,
                    "thickness_mm": thickness,
                }}),
            )?;
            let idx = snap.input.walls.iter().position(|w| w.handle.eq_ignore_ascii_case(&handle)).ok_or("UNKNOWN_WALL")?;
            let mut edited = snap.input.walls.clone();
            edited[idx].left = thickness / 2.0;
            edited[idx].right = thickness / 2.0;
            let after = palpa_edit::scene_input::scene_from_input(
                &snap.source_sha256,
                &snap.space_revision,
                &palpa_edit::scene_input::SpaceInput {
                    walls: edited,
                    openings: snap.input.openings.clone(),
                    skipped: snap.input.skipped.clone(),
                },
            )?;
            let classification = palpa_plan::scene::classify_rooms(&snap.scene, &after, &wall_id)?;
            let wall_before = preview["wall_before"].clone();
            let wall_after = preview["wall_after"].clone();
            let review = serde_json::json!({
                "schema": "palpa.scene.review/1",
                "wall_id": wall_id,
                "handle": handle,
                "thickness_mm": thickness,
                "base_revision": base,
                "preview_after_revision": preview["after"]["revision"],
                "wall_before": wall_before,
                "wall_after": wall_after,
                "preview": {
                    "before": preview["before"],
                    "after": preview["after"],
                    "changed_openings": preview["changed_openings"].as_array().map(|a| a.len()).unwrap_or(0),
                    "issues_added": preview["issues_added"].as_array().map(|a| a.len()).unwrap_or(0),
                    "issues_removed": preview["issues_removed"].as_array().map(|a| a.len()).unwrap_or(0),
                },
                "classification": classification,
                "requires_review": true,
                "note": "classification is estimated from polygon overlap; ambiguous cases stay pending_confirmation and need a human overlay check",
            });
            scene_review::write(&out, &snap.scene, &after, &wall_id, thickness, &review)?;
            let s = &classification["summary"];
            println!(
                "scene-review {} wall {} ({}) {:.0}->{:.0} mm: unchanged {} removed {} added {} boundary_change {} split {} merge {} pending {} anomalies {}",
                out.display(),
                handle,
                wall_id,
                wall_before["left_mm"].as_f64().unwrap_or(0.0) + wall_before["right_mm"].as_f64().unwrap_or(0.0),
                thickness,
                s["unchanged_rooms"], s["removed_rooms"], s["added_rooms"],
                s["boundary_change"], s["split"], s["merge"],
                s["pending_confirmation"], s["anomalies"]
            );
            return Ok(());
        }
        Cmd::Lineage { cmd } => match cmd {
            LineageCmd::Init { scene, out } => {
                let text = std::fs::read_to_string(&scene).map_err(|e| format!("{}: {e}", scene.display()))?;
                let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                let ledger = palpa_plan::lineage::init(&v)?;
                if let Some(parent) = out.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                }
                std::fs::write(&out, serde_json::to_vec_pretty(&ledger).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                println!(
                    "lineage init {}: {} walls, {} openings, {} rooms -> {}",
                    scene.display(),
                    ledger["walls"].as_array().map(|a| a.len()).unwrap_or(0),
                    ledger["openings"].as_array().map(|a| a.len()).unwrap_or(0),
                    ledger["rooms"].as_array().map(|a| a.len()).unwrap_or(0),
                    out.display()
                );
                return Ok(());
            }
            LineageCmd::Map { ledger, scene, out, report } => {
                let ltext = std::fs::read_to_string(&ledger).map_err(|e| format!("{}: {e}", ledger.display()))?;
                let lv: serde_json::Value = serde_json::from_str(&ltext).map_err(|e| e.to_string())?;
                let stext = std::fs::read_to_string(&scene).map_err(|e| format!("{}: {e}", scene.display()))?;
                let sv: serde_json::Value = serde_json::from_str(&stext).map_err(|e| e.to_string())?;
                let (new_ledger, rep) = palpa_plan::lineage::map(&lv, &sv)?;
                if let Some(parent) = out.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                }
                std::fs::write(&out, serde_json::to_vec_pretty(&new_ledger).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                let rep_text = serde_json::to_string_pretty(&rep).map_err(|e| e.to_string())?;
                if let Some(path) = report {
                    std::fs::write(&path, &rep_text).map_err(|e| e.to_string())?;
                    let c = &rep["counts"];
                    println!(
                        "lineage map generation {} -> {} (report {})\n  walls unchanged {} changed {} added {} retired {}\n  rooms unchanged {} reshaped {} split {} merged {} ambiguous {} added {} retired {}\n  confirmations carried {} dropped {} · needs_review {}",
                        rep["generation"], out.display(), path.display(),
                        c["walls_unchanged"], c["walls_changed"], c["walls_added"], c["walls_retired"],
                        c["rooms_unchanged"], c["rooms_reshaped"], c["rooms_split"], c["rooms_merged"],
                        c["rooms_ambiguous"], c["rooms_added"], c["rooms_retired"],
                        c["confirmations_carried"], c["confirmations_dropped"], c["needs_review"]
                    );
                } else {
                    println!("{rep_text}");
                }
                return Ok(());
            }
        },
        Cmd::Edit { cmd } => match cmd {
            EditCmd::Wall {
                dwg,
                out,
                wall,
                thickness,
                base_revision,
                confirm_preview,
                operation_id,
            } => {
                let req = palpa_edit::tx::WallResizeRequest {
                    source: dwg.clone(),
                    out: out.clone(),
                    wall: wall.clone(),
                    thickness_mm: thickness.clone(),
                    base_revision: base_revision.clone(),
                    confirm_preview: confirm_preview.clone(),
                    operation_id: operation_id.clone(),
                    schema_dir: cli.schema_dir.clone(),
                };
                let result = palpa_edit::tx::apply_wall_resize(&req)?;
                println!("{}", serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?);
                return Ok(());
            }
        },
        Cmd::Space {
            dwg,
            tol,
            patch,
            snapshot,
            restore,
            undo,
            json,
            scene_out,
            draft_site,
            draft_out,
            expect_revision,
        } => {
            let registry = Registry::load_dir(&cli.schema_dir).map_err(|e| e.to_string())?;
            let source = std::fs::read(&dwg).map_err(|e| format!("read {}: {e}", dwg.display()))?;
            let source_sha = sha256_hex(&source);
            let mut patch_text = match &patch {
                Some(path) => Some(
                    std::fs::read_to_string(path)
                        .map_err(|e| format!("read {}: {e}", path.display()))?,
                ),
                None => None,
            };

            // Snapshot restore/undo: the snapshot's drawing digest must match,
            // and the result is a new revision with its lineage recorded.
            let mut restored_from: Option<String> = None;
            let mut provenance = String::new();
            if let Some(path) = restore.as_ref().or(undo.as_ref()) {
                let (snapshot_revision, snapshot_source, snapshot_patch) = read_snapshot(path)?;
                if !snapshot_source.eq_ignore_ascii_case(&source_sha) {
                    return Err(format!(
                        "REVISION_CONFLICT: 快照基于 {snapshot_source}，当前图纸摘要为 {source_sha}（{}）",
                        dwg.display()
                    ));
                }
                let effective = if undo.is_some() {
                    undo_patch(snapshot_patch.as_ref())?
                } else {
                    snapshot_patch
                };
                patch_text = match &effective {
                    Some(value) => Some(
                        serde_json::to_string(value)
                            .map_err(|e| format!("snapshot patch: {e}"))?,
                    ),
                    None => None,
                };
                provenance = format!(
                    "{}:{}",
                    if undo.is_some() { "undo" } else { "restore" },
                    snapshot_revision
                );
                restored_from = Some(snapshot_revision);
            }

            let space_patch = match &patch_text {
                Some(text) => palpa_plan::space::SpacePatch::from_json(text)?,
                None => palpa_plan::space::SpacePatch::default(),
            };
            if let Some(path) = &patch {
                match space_patch.base_sha256.as_deref() {
                    Some(base) if base.eq_ignore_ascii_case(&source_sha) => {}
                    Some(base) => {
                        return Err(format!(
                            "REVISION_CONFLICT: 补丁基于 {base}，当前图纸摘要为 {source_sha}（{}）",
                            dwg.display()
                        ));
                    }
                    None => {
                        return Err(format!(
                            "REVISION_CONFLICT: 补丁 {} 缺少 base_sha256，无法确认基准版本",
                            path.display()
                        ));
                    }
                }
            }
            let revision = space_revision(&source_sha, patch_text.as_deref().unwrap_or(""), &provenance);

            let input = mcp::space_input(&dwg, &registry)?;
            let base_rec = palpa_plan::space::reconstruct(&input.walls, &input.openings, tol);
            let rec = palpa_plan::space::reconstruct_with(
                &input.walls,
                &input.openings,
                &space_patch,
                tol,
            );

            if let Some(dir) = scene_out {
                let current = std::fs::read(&dwg).map_err(|e| e.to_string())?;
                if sha256_hex(&current) != source_sha {
                    return Err("REVISION_CONFLICT: drawing changed during read".into());
                }
                let scene = palpa_plan::scene::build(
                    &source_sha, &revision, tol, &input.walls, &input.openings,
                    &rec, &input.scene_skips(),
                )?;
                scene_bundle::write(&dir, &scene)?;
                println!("scene revision {}", scene["revision"]);
            }
            println!("revision {revision} · source {source_sha}");
            if let Some(room_id) = &draft_site {
                let refused: Vec<palpa_plan::space::RefusedObject> = input
                    .skipped
                    .iter()
                    .map(|s| palpa_plan::space::RefusedObject {
                        handle: s.handle.clone(),
                        class: s.class.clone(),
                        reason: s.reason.to_string(),
                        detail: s.detail.clone(),
                        impact: s.impact.to_string(),
                        at: s.at,
                    })
                    .collect();
                let draft = palpa_plan::space::draft_site_with_refusals(
                    &rec,
                    &space_patch,
                    &dwg.display().to_string(),
                    &revision,
                    room_id,
                    expect_revision.as_deref(),
                    &refused,
                )?;
                let path = draft_out
                    .as_ref()
                    .ok_or("--draft-site requires --draft-out")?;
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let text = serde_json::to_string_pretty(&draft)
                    .map_err(|e| format!("site draft: {e}"))?;
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                println!(
                    "site draft written to {} (status {}, {} missing field(s))",
                    path.display(),
                    draft["status"].as_str().unwrap_or("unknown"),
                    draft["missing"].as_array().map_or(0, Vec::len),
                );
            }
            if let Some(from) = &restored_from {
                println!(
                    "{} snapshot revision {from}",
                    if undo.is_some() {
                        "undo of"
                    } else {
                        "restored from"
                    }
                );
            }
            if let Some(path) = &snapshot {
                let patch_value = match &patch_text {
                    Some(text) => Some(
                        serde_json::from_str::<serde_json::Value>(text)
                            .map_err(|e| format!("snapshot patch: {e}"))?,
                    ),
                    None => None,
                };
                let value = snapshot_value(&source_sha, &revision, patch_value.as_ref());
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                println!("snapshot written to {}", path.display());
            }
            if patch_text.is_some() {
                println!(
                    "patch: {} face(s), {} host override(s), {} zone(s), {} name(s), {} confirm(s); base {} rooms / {} open ends / {} hosted",
                    space_patch.manual_faces.len(),
                    space_patch.host_overrides.len(),
                    space_patch.exclude_zones.len(),
                    space_patch.names.len(),
                    space_patch.confirms.len(),
                    base_rec.rooms.len(),
                    base_rec.open_ends,
                    base_rec.doors.iter().filter(|d| d.wall.is_some()).count()
                );
            }
            println!(
                "{}: {} walls, {} openings → {} rooms (tol {:.1} mm, {} open face ends)",
                dwg.display(),
                rec.walls,
                rec.openings,
                rec.rooms.len(),
                tol,
                rec.open_ends
            );
            if !input.skipped.is_empty() {
                println!("  skipped {} object(s):", input.skipped.len());
                for s in &input.skipped {
                    println!(
                        "    {} {} {} — {}; {}",
                        s.handle, s.class, s.reason, s.detail, s.impact
                    );
                }
                println!(
                    "  上述对象未进入重建：未知墙/洞边界需先确认（--patch manual_faces / confirms），不得据此推断通行"
                );
            }
            let mut total = 0.0;
            for (i, room) in rec.rooms.iter().enumerate().take(20) {
                total += room.area_m2;
                let (x0, x1, y0, y1) = bbox(&room.polygon);
                let mut marks = String::new();
                if let Some(name) = &room.name {
                    marks.push_str(&format!(" name={name}"));
                }
                if room.confirmed {
                    marks.push_str(" confirmed");
                }
                if room.excluded {
                    marks.push_str(" excluded");
                }
                println!(
                    "  #{:<2} {:>7.2} m²  perimeter {:>7.0} mm  bbox x {:.0}..{:.0}  y {:.0}..{:.0}  {} pts{}",
                    i + 1,
                    room.area_m2,
                    room.perimeter_mm,
                    x0,
                    x1,
                    y0,
                    y1,
                    room.polygon.len(),
                    marks
                );
            }
            if rec.rooms.len() > 20 {
                println!("  … {} more", rec.rooms.len() - 20);
            }
            for room in rec.rooms.iter().skip(20) {
                total += room.area_m2;
            }
            println!(
                "  {} rooms, {:.2} m² total{}",
                rec.rooms.len(),
                total,
                if total > 0.0 {
                    format!(", largest {:.2} m²", rec.rooms[0].area_m2)
                } else {
                    String::new()
                }
            );
            let door_count = rec.doors.iter().filter(|d| d.kind == 0).count();
            let window_count = rec.doors.len() - door_count;
            let hosted = rec.doors.iter().filter(|d| d.wall.is_some()).count();
            println!(
                "  openings: {} ({} doors, {} windows), {} hosted by a wall",
                rec.doors.len(),
                door_count,
                window_count,
                hosted
            );
            for d in rec.doors.iter().take(10) {
                let sides = match d.rooms {
                    (Some(a), Some(b)) => format!("room#{} ↔ room#{}", a + 1, b + 1),
                    (Some(a), None) | (None, Some(a)) => format!("room#{} ↔ outside", a + 1),
                    (None, None) => "outside ↔ outside".into(),
                };
                println!(
                    "    {} {} {:.0} mm @ ({:.0}, {:.0}) on {} — {}",
                    d.handle,
                    if d.kind == 0 { "door" } else { "window" },
                    d.width,
                    d.center.0,
                    d.center.1,
                    d.wall.as_deref().unwrap_or("—"),
                    sides
                );
            }
            if rec.doors.len() > 10 {
                println!("    … {} more openings", rec.doors.len() - 10);
            }
            println!(
                "  door groups: {} — {}",
                rec.components.len(),
                rec.components
                    .iter()
                    .take(6)
                    .map(|g| format!(
                        "[{}]",
                        g.iter()
                            .map(|i| format!("#{}", i + 1))
                            .collect::<Vec<_>>()
                            .join(" ")
                    ))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            if rec.rooms_open_to_outside.is_empty() {
                println!("  open to outside: none");
            } else {
                println!(
                    "  open to outside: {}",
                    rec.rooms_open_to_outside
                        .iter()
                        .map(|i| format!("#{}", i + 1))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
            }
            match &rec.entry {
                Some(entry) => {
                    let room = entry
                        .room
                        .map(|i| format!("room#{}", i + 1))
                        .unwrap_or_else(|| "—".into());
                    println!(
                        "  entry @ ({:.0}, {:.0}) → {} · reachable {} · unreachable {}",
                        entry.at.0,
                        entry.at.1,
                        room,
                        entry
                            .reachable_rooms
                            .iter()
                            .map(|i| format!("#{}", i + 1))
                            .collect::<Vec<_>>()
                            .join(" "),
                        entry
                            .unreachable_rooms
                            .iter()
                            .map(|i| format!("#{}", i + 1))
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                }
                None => println!("  entry: not declared (ENTRY_UNKNOWN)"),
            }
            for issue in rec.issues.iter().take(10) {
                let loc = issue
                    .bbox
                    .map(|(x0, y0, x1, y1)| {
                        format!(" @ x {x0:.0}..{x1:.0}, y {y0:.0}..{y1:.0}")
                    })
                    .unwrap_or_default();
                let refs = if issue.refs.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", issue.refs.join(", "))
                };
                println!("  {}{}{}: {}", issue.code, loc, refs, issue.detail);
            }
            if rec.issues.len() > 10 {
                println!("  … {} more issues", rec.issues.len() - 10);
            }

            if let Some(path) = &json {
                let rooms: Vec<serde_json::Value> = rec
                    .rooms
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        serde_json::json!({
                            "id": format!("room#{}", i + 1),
                            "area_m2": (r.area_m2 * 100.0).round() / 100.0,
                            "perimeter_mm": (r.perimeter_mm * 10.0).round() / 10.0,
                            "name": r.name,
                            "confirmed": r.confirmed,
                            "excluded": r.excluded,
                            "polygon": r.polygon,
                        })
                    })
                    .collect();
                let doors: Vec<serde_json::Value> = rec
                    .doors
                    .iter()
                    .map(|d| {
                        serde_json::json!({
                            "handle": d.handle,
                            "kind": if d.kind == 0 { "door" } else { "window" },
                            "center": [d.center.0, d.center.1],
                            "width_mm": d.width,
                            "host_wall": d.wall,
                            "host_assigned": d.host_assigned,
                            "offset_mm": d.offset_mm,
                            "rooms": [
                                d.rooms.0.map(|i| format!("room#{}", i + 1)),
                                d.rooms.1.map(|i| format!("room#{}", i + 1)),
                            ],
                        })
                    })
                    .collect();
                let origin = if undo.is_some() {
                    "undo"
                } else if restore.is_some() {
                    "restore"
                } else if patch.is_some() {
                    "patch"
                } else {
                    "base"
                };
                let mut skipped_by_reason = serde_json::Map::new();
                for skipped in &input.skipped {
                    let count = skipped_by_reason
                        .get(skipped.reason)
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0)
                        + 1;
                    skipped_by_reason.insert(
                        skipped.reason.to_string(),
                        serde_json::json!(count),
                    );
                }
                let v = serde_json::json!({
                    "path": dwg.display().to_string(),
                    "source_sha256": source_sha,
                    "revision": revision,
                    "origin": origin,
                    "origin_snapshot_revision": restored_from,
                    "base_sha256": space_patch.base_sha256,
                    "patch": if patch_text.is_some() { Some(serde_json::json!({
                        "path": patch.as_ref().map(|p| p.display().to_string()),
                        "from_snapshot": restore.is_some() || undo.is_some(),
                        "manual_faces": space_patch.manual_faces.iter().map(|f| serde_json::json!({
                            "id": f.id, "a": [f.a.0, f.a.1], "b": [f.b.0, f.b.1],
                        })).collect::<Vec<_>>(),
                        "host_overrides": space_patch.host_overrides.iter().map(|o| serde_json::json!({
                            "opening": o.opening, "wall": o.wall,
                        })).collect::<Vec<_>>(),
                        "exclude_zones": space_patch.exclude_zones.iter().map(|z| serde_json::json!({
                            "id": z.id, "rect": [z.x0, z.y0, z.x1, z.y1],
                        })).collect::<Vec<_>>(),
                        "names": space_patch.names.iter().map(|n| serde_json::json!({
                            "at": [n.at.0, n.at.1], "name": n.name,
                        })).collect::<Vec<_>>(),
                        "confirms": space_patch.confirms.iter().map(|c| serde_json::json!({
                            "at": [c.at.0, c.at.1], "name": c.name,
                        })).collect::<Vec<_>>(),
                        "entry": space_patch.entry.map(|at| serde_json::json!({
                            "at": [at.0, at.1],
                        })),
                    })) } else { None },
                    "base": {
                        "rooms": base_rec.rooms.len(),
                        "open_ends": base_rec.open_ends,
                        "hosted": base_rec.doors.iter().filter(|d| d.wall.is_some()).count(),
                    },
                    "tolerance_mm": tol,
                    "walls": rec.walls,
                    "manual_faces": rec.manual_faces,
                    "openings": rec.openings,
                    "skipped": input.skipped.iter().map(|s| serde_json::json!({
                        "handle": s.handle,
                        "class": s.class,
                        "reason": s.reason,
                        "detail": s.detail,
                        "impact": s.impact,
                        "at": s.at.map(|p| serde_json::json!([p.0, p.1])),
                    })).collect::<Vec<_>>(),
                    "audit": {
                        "walls_accepted": input.walls.len(),
                        "openings_accepted": input.openings.len(),
                        "skipped": input.skipped.len(),
                        "skipped_by_reason": skipped_by_reason,
                        "rooms": rec.rooms.len(),
                        "open_ends": rec.open_ends,
                    },
                    "open_ends": rec.open_ends,
                    "rooms": rooms,
                    "doors": doors,
                    "door_groups": rec.components.iter().map(|g| {
                        g.iter().map(|i| format!("room#{}", i + 1)).collect::<Vec<_>>()
                    }).collect::<Vec<_>>(),
                    "rooms_open_to_outside": rec.rooms_open_to_outside.iter()
                        .map(|i| format!("room#{}", i + 1)).collect::<Vec<_>>(),
                    "entry": rec.entry.as_ref().map(|entry| serde_json::json!({
                        "at": [entry.at.0, entry.at.1],
                        "room": entry.room.map(|i| format!("room#{}", i + 1)),
                        "reachable_rooms": entry.reachable_rooms.iter()
                            .map(|i| format!("room#{}", i + 1)).collect::<Vec<_>>(),
                        "unreachable_rooms": entry.unreachable_rooms.iter()
                            .map(|i| format!("room#{}", i + 1)).collect::<Vec<_>>(),
                    })),
                    "issues": rec.issues.iter().map(|i| serde_json::json!({
                        "code": i.code,
                        "detail": i.detail,
                        "refs": i.refs,
                        "bbox": i.bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1]),
                    })).collect::<Vec<_>>(),
                });
                let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                println!("reconstruction written to {}", path.display());
            }
        }
        Cmd::Draft { cmd } => match cmd {
            DraftCmd::Convert { draft, out } => {
                let text = std::fs::read_to_string(&draft)
                    .map_err(|e| format!("read {}: {e}", draft.display()))?;
                let converted = palpa_plan::site::convert_legacy_draft(&text)?;
                if let Some(parent) = out.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&out, converted)
                    .map_err(|e| format!("write {}: {e}", out.display()))?;
                println!("draft converted → {} (band.corridor)", out.display());
            }
            DraftCmd::Complete {
                draft,
                fill,
                out,
                expect_revision,
            } => {
                let draft_text = std::fs::read_to_string(&draft)
                    .map_err(|e| format!("read {}: {e}", draft.display()))?;
                let fill_text = std::fs::read_to_string(&fill)
                    .map_err(|e| format!("read {}: {e}", fill.display()))?;
                let fill_value: serde_json::Value =
                    serde_json::from_str(&fill_text).map_err(|e| format!("fill: {e}"))?;
                let site_text = palpa_plan::site::complete_draft(
                    &draft_text,
                    &fill_value,
                    expect_revision.as_deref(),
                )?;
                if let Some(parent) = out.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&out, &site_text)
                    .map_err(|e| format!("write {}: {e}", out.display()))?;
                let site = palpa_plan::site::Site::from_json(&site_text)?;
                println!(
                    "site task written to {} (revision {}, {} room(s), door {:.0} mm, margin {:.0} mm{})",
                    out.display(),
                    site.source.revision.as_deref().unwrap_or("?"),
                    site.demand.rooms.len(),
                    site.demand.door_mm,
                    site.demand.door_margin_mm,
                    if site.door_margin_defaulted {
                        ", door_margin defaulted to 0"
                    } else {
                        ""
                    }
                );
            }
        },
        Cmd::Bench {
            labels,
            json,
            cell,
            iou,
            door_tol,
            tol,
        } => {
            use palpa_plan::bench::{BenchConfig, DetectedDoor, DetectedRoom, Labels};
            let text = std::fs::read_to_string(&labels)
                .map_err(|e| format!("read {}: {e}", labels.display()))?;
            let label_set = Labels::from_json(&text)?;
            let drawing = label_set
                .drawing
                .clone()
                .ok_or("labels.drawing 必填：图纸路径（相对 labels 文件所在目录）")?;
            let drawing_path = {
                let candidate = std::path::PathBuf::from(&drawing);
                if candidate.is_absolute() {
                    candidate
                } else {
                    labels
                        .parent()
                        .unwrap_or_else(|| std::path::Path::new("."))
                        .join(candidate)
                }
            };
            let registry = Registry::load_dir(&cli.schema_dir).map_err(|e| e.to_string())?;
            let input = mcp::space_input(&drawing_path, &registry)?;
            let rec = palpa_plan::space::reconstruct(&input.walls, &input.openings, tol);

            let rooms: Vec<DetectedRoom> = rec
                .rooms
                .iter()
                .enumerate()
                .map(|(i, room)| DetectedRoom {
                    id: format!("room#{}", i + 1),
                    polygon: room.polygon.clone(),
                    area_m2: room.area_m2,
                })
                .collect();
            let doors: Vec<DetectedDoor> = rec
                .doors
                .iter()
                .filter(|door| door.kind == 0)
                .map(|door| DetectedDoor {
                    center: door.center,
                    rooms: [door.rooms.0, door.rooms.1]
                        .into_iter()
                        .flatten()
                        .map(|i| format!("room#{}", i + 1))
                        .collect(),
                })
                .collect();

            let config = BenchConfig {
                cell_mm: cell,
                iou_match: iou,
                iou_target: 0.95,
                door_tol_mm: door_tol,
            };
            let report = palpa_plan::bench::score(&label_set, &rooms, &doors, &config);

            println!(
                "rooms   {}/{} matched · precision {:.3} · recall {:.3} · F1 {:.3}",
                report.pairs.len(),
                report.label_rooms,
                report.precision,
                report.recall,
                report.f1
            );
            println!(
                "outline mean IoU {:.4} · min {:.4} · ≥0.95 {:.1}%",
                report.mean_iou,
                report.min_iou,
                report.share_at_target * 100.0
            );
            println!(
                "area    P95 relative error {:.2}% (matched {} pair(s))",
                report.p95_area_error * 100.0,
                report.pairs.len()
            );
            println!(
                "doors   {}/{} matched · {} correct · F1 {:.3}",
                report.doors.matched, report.doors.detected, report.doors.correct, report.doors.f1
            );
            if !report.missing.is_empty() {
                println!("missing {}", report.missing.join(", "));
            }
            if !report.extra.is_empty() {
                println!("extra   {}", report.extra.join(", "));
            }
            let gates = report.gates();
            let failed: Vec<String> = gates
                .as_object()
                .map(|obj| {
                    obj.iter()
                        .filter(|(_, v)| v.as_bool() != Some(true))
                        .map(|(k, _)| k.clone())
                        .collect()
                })
                .unwrap_or_default();
            println!(
                "gates   {}",
                if failed.is_empty() {
                    "全部通过".to_string()
                } else {
                    format!("未通过：{}", failed.join(", "))
                }
            );

            if let Some(path) = &json {
                let text = serde_json::to_string_pretty(&report.to_json())
                    .map_err(|e| e.to_string())?;
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(path, text)
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                println!("report written to {}", path.display());
            }
        }
        Cmd::Mcp {
            store,
            role,
            principal,
            acl,
            auth,
            token,
        } => {
            let token = token.or_else(|| std::env::var("PALPA_MCP_TOKEN").ok());
            mcp::serve(
                &cli.schema_dir,
                store.as_deref(),
                &role,
                &principal,
                acl.as_deref(),
                auth.as_deref(),
                token.as_deref(),
            )?
        }
        Cmd::Schema { cmd } => {
            let reg = registry()?;
            match cmd {
                SchemaCmd::List => {
                    if reg.is_empty() {
                        println!("(empty schema registry at {})", cli.schema_dir.display());
                    }
                    for s in reg.iter() {
                        println!(
                            "{:<16} variant={:<6} status={:<10} fields={} versions={}",
                            s.class,
                            s.variant.as_deref().unwrap_or("-"),
                            s.status.as_str(),
                            s.fields.len(),
                            if s.versions.is_empty() {
                                "-".to_string()
                            } else {
                                s.versions.join(",")
                            }
                        );
                    }
                }
                SchemaCmd::Show { class } => {
                    for s in load_schemas(&reg, &class, None, None)? {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
                        );
                    }
                }
            }
        }
        Cmd::Decode {
            class,
            hex,
            version,
            json,
            variant,
        } => {
            let reg = registry()?;
            let vcode = version_code(&version);
            let schemas = load_schemas(&reg, &class, variant.as_deref(), Some(&vcode))?;
            let opts = DecodeOptions::new(DecodeOptions::parse_version(&version)?);
            let data = parse_hex(&hex)?;
            let mut chosen = None;
            for s in &schemas {
                if let Ok((d, report)) = roundtrip(s, &data, &opts) {
                    if report.equal {
                        chosen = Some((s, d));
                        break;
                    }
                }
            }
            let (schema, decoded, verified) = match chosen {
                Some((s, d)) => (s, d, true),
                None => {
                    let s = &schemas[0];
                    let d = decode(s, &data, &opts).map_err(|e| e.to_string())?;
                    eprintln!(
                        "warning: no variant verified bit-exact; showing {}[{}] (status={})",
                        s.class,
                        s.variant.as_deref().unwrap_or("-"),
                        s.status.as_str()
                    );
                    (s, d, false)
                }
            };
            let mut v = decoded.to_json();
            v["variant"] = serde_json::json!(schema.variant);
            v["verified"] = serde_json::json!(verified);
            let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
            println!("{text}");
            if let Some(out) = &json {
                std::fs::write(out, text).map_err(|e| format!("write {}: {e}", out.display()))?;
            }
        }
        Cmd::Roundtrip {
            class,
            hex,
            version,
            variant,
        } => {
            let reg = registry()?;
            let vcode = version_code(&version);
            let schemas = load_schemas(&reg, &class, variant.as_deref(), Some(&vcode))?;
            let opts = DecodeOptions::new(DecodeOptions::parse_version(&version)?);
            let data = parse_hex(&hex)?;
            let mut failure = None;
            for schema in &schemas {
                match roundtrip(schema, &data, &opts) {
                    Ok((decoded, report)) => {
                        println!(
                            "{}[{}]: status={} consumed={}/{} encoded_bits={} equal={}{}",
                            decoded.class,
                            schema.variant.as_deref().unwrap_or("-"),
                            decoded.status.as_str(),
                            report.bits_consumed,
                            report.bits_in,
                            report.encoded_bits,
                            report.equal,
                            report
                                .first_diff_bit
                                .map(|b| format!(" first_diff_bit={b}"))
                                .unwrap_or_default()
                        );
                        if report.equal {
                            return Ok(());
                        }
                        failure = Some(String::new());
                    }
                    Err(e) => failure = Some(e.to_string()),
                }
            }
            if let Some(e) = failure {
                if !e.is_empty() {
                    eprintln!("error: {e}");
                }
            }
            std::process::exit(2);
        }
        Cmd::Ir {
            class,
            hex,
            version,
            handle,
            layer,
            variant,
        } => {
            let reg = registry()?;
            let vcode = version_code(&version);
            let schemas = load_schemas(&reg, &class, variant.as_deref(), Some(&vcode))?;
            let opts = DecodeOptions::new(DecodeOptions::parse_version(&version)?);
            let data = parse_hex(&hex)?;
            let mut chosen = None;
            for s in &schemas {
                if let Ok((d, report)) = roundtrip(s, &data, &opts) {
                    if report.equal {
                        chosen = Some((s, d));
                        break;
                    }
                }
            }
            let (schema, decoded) = chosen.ok_or_else(|| {
                format!(
                    "no layout of `{class}` verifies this payload bit-exactly; refusing IR"
                )
            })?;
            let out = match schema.class.as_str() {
                "TCH_WALL" | "TDbWall" => {
                    let w = palpa_core::wall_from_decoded(handle, &layer, &decoded)
                        .map_err(|e| e.to_string())?;
                    serde_json::to_value(w).map_err(|e| e.to_string())?
                }
                "TCH_OPENING" | "TDbOpening" | "TDbGroupOpening" => {
                    let o = palpa_core::opening_from_decoded(handle, &layer, &decoded)
                        .map_err(|e| e.to_string())?;
                    serde_json::to_value(o).map_err(|e| e.to_string())?
                }
                other => return Err(format!("no IR mapping for `{other}`")),
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
            );
        }
    }
    Ok(())
}

struct ManifestInput<'a> {
    title: &'a str,
    source: serde_json::Value,
    transform: serde_json::Value,
    demand: &'a serde_json::Value,
    demand_sha256: &'a str,
    band: &'a palpa_plan::Band,
    locks: &'a [palpa_plan::Lock],
    search: &'a palpa_plan::Search,
    outcome: &'a palpa_plan::Outcome,
    files: &'a [serde_json::Value],
    verification: &'a [serde_json::Value],
    declared_site: bool,
    clearance_defaulted: bool,
    door_margin_defaulted: bool,
}

/// PRD F6 export manifest: source, transform, demand digest, locks, candidates,
/// file digests and the losses this slice cannot avoid.
/// Basename only: delivery artifacts never carry absolute host paths.
fn basename_only(value: &str) -> String {
    Path::new(value)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| value.to_string())
}

/// Target path relative to the manifest directory when it lives under it;
/// otherwise just the basename. Never returns an absolute path.
fn manifest_relative(base_dir: &Path, target: &Path) -> String {
    let absolute = |p: &Path| -> Option<PathBuf> {
        std::fs::canonicalize(p)
            .ok()
            .or_else(|| {
                if p.is_absolute() {
                    Some(p.to_path_buf())
                } else {
                    std::env::current_dir().ok().map(|cwd| cwd.join(p))
                }
            })
    };
    if let (Some(base), Some(target_abs)) = (absolute(base_dir), absolute(target)) {
        if let Ok(rest) = target_abs.strip_prefix(&base) {
            let text = rest.to_string_lossy().replace('\\', "/");
            if !text.is_empty() {
                return text;
            }
        }
    }
    basename_only(&target.to_string_lossy())
}

/// Strip host paths from manifest `source` fields (`site`/`path`/`space`).
fn sanitize_manifest_source(source: &serde_json::Value) -> serde_json::Value {
    let mut source = source.clone();
    if let Some(object) = source.as_object_mut() {
        for key in ["site", "path", "space", "source"] {
            if let Some(serde_json::Value::String(value)) = object.get(key).cloned() {
                object.insert(key.to_string(), serde_json::Value::String(basename_only(&value)));
            }
        }
    }
    source
}

fn manifest_json(input: ManifestInput) -> serde_json::Value {
    use palpa_plan::Outcome;

    let candidates: Vec<serde_json::Value> = match input.outcome {
        Outcome::Feasible(list) => list
            .iter()
            .enumerate()
            .map(|(i, candidate)| {
                let geometry = candidate_geometry_json(candidate);
                serde_json::json!({
                    "rank": i + 1,
                    "order": candidate.order,
                    "net_area_m2": round2(candidate.net_area_m2),
                    "partition_area_m2": round2(candidate.partition_area_m2),
                    "efficiency": round4(candidate.efficiency),
                    "preferences": {
                        "met": candidate.preferences_met,
                        "total": candidate.preferences_total,
                    },
                    "geometry_sha256": sha256_hex(geometry.to_string().as_bytes()),
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    let issues: Vec<serde_json::Value> = match input.outcome {
        Outcome::Infeasible(list)
        | Outcome::Unsupported(list)
        | Outcome::ValidationFailed(list) => list
            .iter()
            .map(|issue| serde_json::json!({"code": issue.code, "refs": issue.refs}))
            .collect(),
        _ => Vec::new(),
    };

    let mut losses: Vec<String> = Vec::new();
    if input.declared_site {
        losses.push("走廊、程序与入口为 site 人工声明，不是从图纸推断".into());
        if input.band.window.is_empty() {
            losses.push("窗段未识别：临窗偏好无法核验".into());
        }
        if input.clearance_defaulted {
            losses.push("site 未声明 clearance_mm，通行净宽使用默认 800 mm".into());
        }
        if input.door_margin_defaulted {
            losses.push("site 未声明 program.door_margin_mm，按 0 mm 兼容（door_mm 即有效净开口）".into());
        }
    } else {
        losses.push("合成用例：坐标是方案本地坐标，不是真实底图".into());
    }
    if input.files.iter().any(|file| file["role"] == "dxf") {
        losses.push("DXF 仅含方案图层（PALPA-*），未写回或替换源图实体".into());
    }
    losses.push("未建模门扇开启方向、家具与机电；相关检查未执行".into());
    losses.push("净面积按矩形房间计算，未扣除柱、井、孔洞".into());
    match input.outcome {
        Outcome::Infeasible(_) => losses.push("没有交付候选：见 issues".into()),
        Outcome::Unsupported(_) => losses.push("模板无法表达该输入：见 issues（含障碍 ID）".into()),
        Outcome::ValidationFailed(_) => {
            losses.push("求解与独立复核冲突：未交付候选，见 issues".into())
        }
        Outcome::Unknown { .. } => losses.push("搜索预算用尽，未证明无解".into()),
        _ => {}
    }

    let generated = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    serde_json::json!({
        "schema_version": "1.0",
        "software": {
            "name": "palpa",
            "version": env!("CARGO_PKG_VERSION"),
            "engine": "palpa-plan",
        },
        "generated_unix_s": generated,
        "title": input.title,
        "source": input.source,
        "transform": input.transform,
        "band": {
            "x0": input.band.x0,
            "x1": input.band.x1,
            "south_y": input.band.south_y,
            "depth_mm": input.band.depth_mm,
            "clearance_mm": input.band.clearance_mm,
            "window": palpa_plan::window_json(&input.band.window),
            "corridor_y": [input.band.corridor_y.0, input.band.corridor_y.1],
            "entry_x": input.band.entry_x,
            "obstacles": input.band.obstacles.iter().map(|o| serde_json::json!({
                "id": o.id, "x0": o.x0, "y0": o.y0, "x1": o.x1, "y1": o.y1,
            })).collect::<Vec<_>>(),
        },
        "demand": {"sha256": input.demand_sha256, "content": input.demand},
        "locks": input.locks.iter().map(|lock| serde_json::json!({
            "lock_id": format!("lock:{}", lock.room_id),
            "room": lock.room_id,
            "x0": lock.x0,
            "x1": lock.x1,
        })).collect::<Vec<_>>(),
        "run": {
            "max_layouts": input.search.max_layouts,
            "step_mm": input.demand["step_mm"],
            "engine": "palpa-plan",
        },
        "status": input.outcome.status(),
        "candidates": candidates,
        "issues": issues,
        "files": input.files,
        "losses": losses,
        "verification": input.verification,
    })
}

fn candidate_geometry_json(candidate: &palpa_plan::Candidate) -> serde_json::Value {
    serde_json::json!({
        "order": candidate.order,
        "rooms": candidate.rooms.iter().map(|room| serde_json::json!({
            "id": room.id,
            "x0": room.x0,
            "x1": room.x1,
            "door_x": room.door_x,
        })).collect::<Vec<_>>(),
    })
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// One human-readable case block, shared by the built-in cases and a site.
#[allow(clippy::too_many_arguments)]
fn print_plan_case(
    name: &str,
    band: &palpa_plan::Band,
    locks: &[palpa_plan::Lock],
    search: &palpa_plan::Search,
    outcome: &palpa_plan::Outcome,
    checks: &[serde_json::Value],
) {
    use palpa_plan::Outcome;

    println!("case {name}:");
    println!(
        "  band x {:.0}..{:.0} mm, south y {:.0}, depth {:.0} mm, window {}, corridor y {:.0}..{:.0}, entry x {:.0}",
        band.x0,
        band.x1,
        band.south_y,
        band.depth_mm,
        if band.window.is_empty() {
            "—".to_string()
        } else {
            band.window
                .iter()
                .map(|(a, b)| format!("{a:.0}..{b:.0}"))
                .collect::<Vec<_>>()
                .join(" / ")
        },
        band.corridor_y.0,
        band.corridor_y.1,
        band.entry_x
    );
    for obstacle in &band.obstacles {
        println!(
            "  obstacle {}: x {:.0}..{:.0}, y {:.0}..{:.0}",
            obstacle.id, obstacle.x0, obstacle.x1, obstacle.y0, obstacle.y1
        );
    }
    for lock in locks {
        println!(
            "  lock:{} keeps x {:.0}..{:.0} mm",
            lock.room_id, lock.x0, lock.x1
        );
    }
    println!("  budget {} layouts", search.max_layouts);

    match outcome {
        Outcome::Feasible(candidates) => {
            println!("  feasible: {} candidate(s)", candidates.len());
            for (i, c) in candidates.iter().enumerate() {
                let ws: Vec<String> = c
                    .rooms
                    .iter()
                    .map(|r| format!("{:.0}", r.net_width_mm))
                    .collect();
                let win: Vec<String> = c
                    .rooms
                    .iter()
                    .filter(|r| r.window_mm > 0.0)
                    .map(|r| format!("{}={:.0}", r.id, r.window_mm))
                    .collect();
                println!(
                    "    #{} {}  {}  net {:.2} m²  partitions {:.2} m²  efficiency {:.2}%  window {}",
                    i + 1,
                    c.order.join(" "),
                    ws.join("/"),
                    c.net_area_m2,
                    c.partition_area_m2,
                    c.efficiency * 100.0,
                    if win.is_empty() {
                        "—".to_string()
                    } else {
                        win.join(", ")
                    }
                );
                let doors: Vec<String> = c
                    .rooms
                    .iter()
                    .map(|r| {
                        if r.door_reachable {
                            format!("{}@{:.0}", r.id, r.door_x)
                        } else {
                            format!(
                                "{}@{:.0} unreachable{}",
                                r.id,
                                r.door_x,
                                r.blocked_by
                                    .as_deref()
                                    .map(|id| format!(" ({id})"))
                                    .unwrap_or_default()
                            )
                        }
                    })
                    .collect();
                println!("       doors: {}", doors.join(", "));
            }
        }
        Outcome::Infeasible(issues)
        | Outcome::Unsupported(issues)
        | Outcome::ValidationFailed(issues) => {
            println!("  {}: {} issue(s)", outcome.status(), issues.len());
            for issue in issues {
                if let (Some(required), Some(available), Some(deficit)) = (
                    issue.required_mm,
                    issue.available_mm,
                    issue.deficit_mm,
                ) {
                    println!(
                        "    {} required {:.0} mm, available {:.0} mm, deficit {:.0} mm",
                        issue.code, required, available, deficit
                    );
                } else {
                    println!("    {}", issue.code);
                }
                println!("    refs: {}", issue.refs.join(", "));
                println!("    formula: {}", issue.formula);
                println!("    {}", issue.suggestion);
                if let Some(doors) = issue.evidence["blocked_doors"].as_array() {
                    for door in doors {
                        println!(
                            "    {} door x={:.0} cut by {} (straight {:.0} mm)",
                            door["room"].as_str().unwrap_or("?"),
                            door["door_center_x"].as_f64().unwrap_or(0.0),
                            door["blocked_by"].as_str().unwrap_or("?"),
                            door["straight_distance_mm"].as_f64().unwrap_or(0.0),
                        );
                    }
                }
            }
        }
        Outcome::Unknown {
            explored,
            total,
            reason,
            detail,
        } => {
            println!(
                "  unknown: {explored}/{total} layouts evaluated ({reason}); requirements left intact, no infeasibility proof"
            );
            if let Some(detail) = detail {
                println!("  detail: {detail}");
            }
        }
    }
    for check in checks {
        println!(
            "  check {}: {} — {}",
            check["check"].as_str().unwrap_or("?"),
            check["status"].as_str().unwrap_or("?"),
            check["detail"].as_str().unwrap_or("")
        );
    }
}

/// Map a plan case onto standalone DXF panels: baseline first, then candidates
/// offset along +X at the same scale (PRD F6: scheme layers, own coordinates).
fn scheme_panels(
    demand: &palpa_plan::Demand,
    band: &palpa_plan::Band,
    locks: &[palpa_plan::Lock],
    outcome: &palpa_plan::Outcome,
) -> Vec<palpa_cad::scheme::Panel> {
    use palpa_cad::scheme::{BlockedDoor, LockMark, Panel, RectMark, RoomMark};

    let gap = (band.x1 - band.x0) + 3_000.0;
    let lock_marks: Vec<LockMark> = locks
        .iter()
        .map(|l| LockMark {
            id: l.room_id.clone(),
            x0: l.x0,
            x1: l.x1,
        })
        .collect();

    let mut baseline_notes = Vec::new();
    let mut blocked = Vec::new();
    match outcome {
        palpa_plan::Outcome::Feasible(_) => baseline_notes.push("现状：空排布带".to_string()),
        palpa_plan::Outcome::Infeasible(issues)
        | palpa_plan::Outcome::Unsupported(issues)
        | palpa_plan::Outcome::ValidationFailed(issues) => {
            for issue in issues {
                baseline_notes.push(issue.code.to_string());
                if let (Some(required), Some(available), Some(deficit)) =
                    (issue.required_mm, issue.available_mm, issue.deficit_mm)
                {
                    baseline_notes.push(format!(
                        "required {required:.0} · available {available:.0} · deficit {deficit:.0} mm"
                    ));
                }
                baseline_notes.push(issue.formula.clone());
                baseline_notes.push(issue.suggestion.clone());
                if let Some(list) = issue.evidence["blocked_doors"].as_array() {
                    for door in list {
                        if let Some(x) = door["door_center_x"].as_f64() {
                            blocked.push(BlockedDoor {
                                x,
                                label: format!(
                                    "{} 不可达",
                                    door["room"].as_str().unwrap_or("?")
                                ),
                            });
                        }
                    }
                }
            }
        }
        palpa_plan::Outcome::Unknown {
            explored,
            total,
            reason,
            ..
        } => {
            baseline_notes.push("unknown".into());
            baseline_notes.push(format!("{explored} / {total} 布局已评估（{reason}）"));
        }
    }

    let mut panels = vec![Panel {
        label: "现状".into(),
        band: (band.x0, band.x1),
        south_y: band.south_y,
        depth_mm: band.depth_mm,
        windows: band.window.clone(),
        corridor: Some(band.corridor_y),
        entry_x: Some(band.entry_x),
        obstacles: band
            .obstacles
            .iter()
            .map(|o| RectMark {
                x0: o.x0,
                y0: o.y0,
                x1: o.x1,
                y1: o.y1,
                label: o.id.clone(),
            })
            .collect(),
        locks: lock_marks,
        rooms: Vec::new(),
        blocked_doors: blocked,
        notes: baseline_notes,
    }];

    if let palpa_plan::Outcome::Feasible(candidates) = outcome {
        for (i, candidate) in candidates.iter().enumerate() {
            let dx = (i as f64 + 1.0) * gap;
            panels.push(Panel {
                label: format!("#{} {}", i + 1, candidate.order.join(" ")),
                band: (band.x0 + dx, band.x1 + dx),
                south_y: band.south_y,
                depth_mm: band.depth_mm,
                windows: band.window.iter().map(|(a, b)| (a + dx, b + dx)).collect(),
                corridor: Some(band.corridor_y),
                entry_x: Some(band.entry_x + dx),
                obstacles: band
                    .obstacles
                    .iter()
                    .map(|o| RectMark {
                        x0: o.x0 + dx,
                        y0: o.y0,
                        x1: o.x1 + dx,
                        y1: o.y1,
                        label: o.id.clone(),
                    })
                    .collect(),
                locks: Vec::new(),
                rooms: candidate
                    .rooms
                    .iter()
                    .map(|room| RoomMark {
                        id: room.id.clone(),
                        x0: room.x0 + dx,
                        x1: room.x1 + dx,
                        area_m2: room.net_area_m2,
                        window_mm: room.window_mm,
                        door_x: room.door_x + dx,
                        door_mm: demand.door_mm,
                        door_reachable: room.door_reachable,
                        blocked_by: room.blocked_by.clone(),
                    })
                    .collect(),
                blocked_doors: Vec::new(),
                notes: vec![
                    format!(
                        "净 {:.2} m² · 隔墙 {:.2} m² · 效率 {:.2} %",
                        candidate.net_area_m2,
                        candidate.partition_area_m2,
                        candidate.efficiency * 100.0
                    ),
                    format!(
                        "偏好 {}/{} · 门宽 {:.0} mm",
                        candidate.preferences_met,
                        candidate.preferences_total,
                        demand.door_mm
                    ),
                ],
            });
        }
    }
    panels
}

/// SHA-256 in lowercase hex; the revision and patch base digests.
fn space_revision(source: &str, patch: &str, provenance: &str) -> String {
    sha256_hex(format!("palpa-space-v1\n{source}\n{patch}\n{provenance}").as_bytes())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// A space snapshot: enough to restore or undo this revision later, and
/// nothing that cannot be verified against the source drawing.
fn snapshot_value(
    source_sha256: &str,
    revision: &str,
    patch: Option<&serde_json::Value>,
) -> serde_json::Value {
    let created = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    serde_json::json!({
        "schema_version": "1.0",
        "kind": "palpa-space-snapshot",
        "source_sha256": source_sha256,
        "revision": revision,
        "patch": patch,
        "created_unix_s": created,
    })
}

/// `(revision, source_sha256, patch)` from a snapshot file.
fn read_snapshot(
    path: &std::path::Path,
) -> Result<(String, String, Option<serde_json::Value>), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("snapshot {}: {e}", path.display()))?;
    if value["kind"] != "palpa-space-snapshot" {
        return Err(format!(
            "snapshot {}: `kind` must be palpa-space-snapshot",
            path.display()
        ));
    }
    let revision = value["revision"]
        .as_str()
        .ok_or_else(|| format!("snapshot {}: missing `revision`", path.display()))?
        .to_string();
    let source = value["source_sha256"]
        .as_str()
        .ok_or_else(|| format!("snapshot {}: missing `source_sha256`", path.display()))?
        .to_string();
    let patch = value
        .get("patch")
        .filter(|patch| !patch.is_null())
        .cloned();
    Ok((revision, source, patch))
}

/// Drop the last operation; an empty patch means "back to the base drawing".
fn undo_patch(patch: Option<&serde_json::Value>) -> Result<Option<serde_json::Value>, String> {
    let Some(value) = patch else {
        return Err("snapshot has no patch; nothing to undo".into());
    };
    let mut object = value
        .as_object()
        .cloned()
        .ok_or("snapshot patch is not an object")?;
    let operations = object
        .get_mut("operations")
        .and_then(|value| value.as_array_mut())
        .ok_or("snapshot patch has no operations")?;
    if operations.is_empty() {
        return Err("snapshot patch has no operations; nothing to undo".into());
    }
    operations.pop();
    if operations.is_empty() {
        Ok(None)
    } else {
        Ok(Some(serde_json::Value::Object(object)))
    }
}

/// `out/plan.svg` + case "A" → `out/plan-a.svg`; no extension → `dir-a`.
/// PRD F6 delivery gate. Without `--select` the sheet is a watermarked draft; a
/// formal selection must name a candidate that exists, prove it was reviewed and
/// carry the selection record that gets printed on the sheet.
fn plan_stamp(
    select: Option<usize>,
    selection: Option<&std::path::Path>,
    sheets: &[(
        String,
        palpa_plan::Demand,
        palpa_plan::Band,
        Vec<palpa_plan::Lock>,
        palpa_plan::Search,
        palpa_plan::Outcome,
    )],
) -> Result<palpa_plan::sheet::SheetStamp, String> {
    use palpa_plan::sheet::SheetStamp;
    let Some(index) = select else {
        return Ok(SheetStamp::draft("未选案"));
    };
    if sheets.len() != 1 {
        return Err("SELECTION_AMBIGUOUS: --select 只能用于单个 case/site".into());
    }
    let path = selection
        .ok_or("SELECTION_RECORD_REQUIRED: --select 需要 --selection <record.json>")?;
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let record: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("SELECTION_RECORD_INVALID: {}: {e}", path.display()))?;
    let candidate = record
        .get("candidate")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| format!("SELECTION_RECORD_INVALID: {} 缺少 candidate", path.display()))?
        as usize;
    if candidate != index {
        return Err(format!(
            "SELECTION_MISMATCH: 记录选的是 #{candidate}，--select 是 #{index}"
        ));
    }
    if record.get("reviewed").and_then(|v| v.as_bool()) != Some(true) {
        return Err("SELECTION_NOT_REVIEWED: reviewed 不为 true，禁止正式交付".into());
    }
    let verification = record
        .get("verification")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !matches!(verification, "passed" | "pass" | "ok") {
        return Err(format!(
            "SELECTION_NOT_REVIEWED: verification = {verification:?}，需为 passed"
        ));
    }
    let feasible = matches!(
        &sheets[0].5,
        palpa_plan::Outcome::Feasible(candidates) if index >= 1 && index <= candidates.len()
    );
    if !feasible {
        return Err(format!("CANDIDATE_NOT_FOUND: #{index}（该 case 没有这个可行候选）"));
    }
    let id = record
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| {
            record
                .get("job_id")
                .and_then(|v| v.as_str())
                .map(|job| format!("{job}#{index}"))
        })
        .unwrap_or_else(|| format!("candidate#{index}"));
    Ok(SheetStamp::confirmed(id))
}

fn with_case_suffix(path: &std::path::Path, case: &str) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("plan");
    let name = format!("{}-{}", stem, case.to_lowercase());
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => path.with_file_name(format!("{name}.{ext}")),
        None => path.with_file_name(name),
    }
}

/// Axis-aligned bounds of a polygon, for the human-readable listing.
fn bbox(polygon: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    let mut x0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y0 = f64::INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for (x, y) in polygon {
        x0 = x0.min(*x);
        x1 = x1.max(*x);
        y0 = y0.min(*y);
        y1 = y1.max(*y);
    }
    (x0, x1, y0, y1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F6: the scheme DXF must survive an independent read-back with the same
    /// entity count and its own layers intact.
    #[test]
    fn scheme_dxf_roundtrips_through_an_independent_reader() {
        let (demand, band) = palpa_plan::prd_case((4000.0, 3900.0, 3900.0));
        let outcome = palpa_plan::solve(&demand, &band);
        let panels = scheme_panels(&demand, &band, &[], &outcome);
        let (drawing, report) =
            palpa_cad::scheme::build(&panels).expect("scheme builds");
        let bytes = palpa_cad::dxf::encode(&drawing).expect("scheme encodes");
        let back = palpa_cad::dxf::read(&bytes, "scheme.dxf").expect("scheme reads back");
        assert_eq!(back.model.iter().count(), report.entities);
        assert_eq!(report.rooms, 9, "three candidates × three rooms");
        for layer in [
            "PALPA-BAND",
            "PALPA-ROOM",
            "PALPA-DOOR",
            "PALPA-TEXT",
        ] {
            assert!(back.layer(layer).is_some(), "{layer} survives the DXF");
        }
    }

    /// PRD F6: the manifest records the source, demand digest, candidates,
    /// file digests and the losses this slice still carries.
    #[test]
    fn manifest_records_source_files_and_losses() {
        let (demand, band) = palpa_plan::prd_case((4000.0, 3900.0, 3900.0));
        let outcome = palpa_plan::solve(&demand, &band);
        let demand_json = serde_json::json!({
            "step_mm": demand.step_mm,
            "partition_mm": demand.partition_mm,
            "door_mm": demand.door_mm,
        });
        let files = vec![serde_json::json!({
            "role": "svg", "path": "x.svg", "bytes": 10, "sha256": "abc",
        })];
        let manifest = manifest_json(ManifestInput {
            title: "A",
            source: serde_json::json!({"type": "prd_case", "case": "A"}),
            transform: serde_json::json!({"type": "local_band", "units": "mm"}),
            demand: &demand_json,
            demand_sha256: "demand-digest",
            band: &band,
            locks: &[],
            search: &palpa_plan::Search::default(),
            outcome: &outcome,
            files: &files,
            verification: &[],
            declared_site: false,
            clearance_defaulted: false,
            door_margin_defaulted: false,
        });
        assert_eq!(manifest["schema_version"], "1.0");
        assert_eq!(manifest["software"]["name"], "palpa");
        assert_eq!(manifest["status"], "feasible");
        assert_eq!(manifest["source"]["case"], "A");
        assert_eq!(manifest["demand"]["sha256"], "demand-digest");
        assert_eq!(manifest["candidates"].as_array().unwrap().len(), 3);
        assert_eq!(
            manifest["candidates"][0]["geometry_sha256"]
                .as_str()
                .unwrap()
                .len(),
            64,
            "candidate geometry is digested"
        );
        assert_eq!(manifest["files"][0]["bytes"], 10);
        let losses = manifest["losses"].as_array().unwrap();
        assert!(losses
            .iter()
            .any(|loss| loss.as_str().unwrap().contains("本地坐标")));
        assert!(losses
            .iter()
            .any(|loss| loss.as_str().unwrap().contains("开启方向")));
    }

    /// Snapshot restore/undo: each undo drops one operation and a snapshot
    /// round-trips through JSON with its source digest.
    #[test]
    fn snapshots_undo_one_operation_and_round_trip() {
        let patch = serde_json::json!({
            "base_sha256": "abc",
            "operations": [
                {"op": "add_face", "a": [0, 0], "b": [1, 0]},
                {"op": "set_entry", "at": [0, 0]},
            ],
        });
        let once = undo_patch(Some(&patch)).unwrap().unwrap();
        assert_eq!(once["operations"].as_array().unwrap().len(), 1);
        assert_eq!(once["operations"][0]["op"], "add_face");
        assert!(
            undo_patch(Some(&once)).unwrap().is_none(),
            "undoing the last operation returns to the base drawing"
        );
        assert!(undo_patch(None).is_err(), "nothing to undo");
        assert!(
            undo_patch(Some(&serde_json::json!({"operations": []}))).is_err(),
            "an empty patch has nothing to undo"
        );

        let snapshot = snapshot_value("source", "rev-1", Some(&patch));
        assert_eq!(snapshot["kind"], "palpa-space-snapshot");
        assert_eq!(snapshot["source_sha256"], "source");
        assert_eq!(snapshot["patch"]["operations"].as_array().unwrap().len(), 2);
        assert!(snapshot_value("source", "rev-0", None)["patch"].is_null());

        let path = std::env::temp_dir().join(format!(
            "palpa-snapshot-test-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, serde_json::to_string(&snapshot).unwrap()).unwrap();
        let (revision, source, patch) = read_snapshot(&path).expect("snapshot reads back");
        assert_eq!(revision, "rev-1");
        assert_eq!(source, "source");
        assert_eq!(patch.unwrap()["operations"].as_array().unwrap().len(), 2);
        let _ = std::fs::remove_file(&path);
    }
}
