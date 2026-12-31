# Palpa — Parametric Agent for Layout Planning & Analysis

<img src="docs/assets/palpa-logo.svg" alt="Palpa" width="200">

Antara 平面规划与分析基础设施。当前实现以 CAD / 天正 DWG 读取、量测与出图为主。参数化排布与分析见[产品需求](docs/PRD.md)和[调研依据](docs/PLANNING-RESEARCH.md)。

Product name: **Palpa**（**P**arametric **A**gent for **L**ayout **P**lanning & **A**nalysis）· crates, binary, MCP server and env vars are all `palpa`（仓库目录名仍是历史路径 `tianz/`）。

Pure-Rust tooling to read Tianzheng/TArch custom objects out of DWG files
without Windows, AutoCAD or a Tianzheng installation. Built on
[acadrust](https://github.com/CADcoLabs/acadrust) (MPL-2.0) and modeled after
the REA (evidence-first) workflow.

Docs: [使用说明](docs/USAGE.md) · [REA 逆向报告](docs/REA-REPORT.md) · [ARX 反编译报告](docs/ARX-REPORT.md) · [PRD](docs/PRD.md) · [产品方向：Agent 原生 CAD](docs/PRODUCT-agent-cad.md)

## Status (honest table)

| Piece | State | Evidence |
|---|---|---|
| `palpa-dwg` scan: find `TCH_*` (C++ `TDb*`) classes & unknown-class records with raw DWG payload | **verified on a real AC1018 sample** | 43 palpa classes, 222 unknown entities incl. 132 `TCH_WALL`, 40 `TCH_OPENING`, 35 `TCH_TEXT`, 8 `TCH_DIMENSION2`, 4 `TCH_MTEXT`, 2 `TCH_LINESTAIR`, 1 `TCH_CURTAIN_WALL`, 1 `TCH_DBCONFIG` |
| `palpa-dwg` filer: typed value stream per class body | implemented; R2010+ only (6 of the 20 samples, all AC1027) | 4,328 records over 18 classes, 0 failures (`out/filer/*.json`) |
| `palpa-dwg` native: geometry dump of the `_t3` export (oracle) | implemented | `palpa native *.dwg --json`; sample 01: 3,336 entities (2,099 LINE, 498 ARC, 388 LWPOLYLINE, 57 TEXT, 29 MTEXT) |
| `palpa-dwg` body: split a class body into main/text/handle streams | implemented | 259/259 bodies in sample 01 (`out/s01/body`; a wall body starts at bit 157 and runs 909 bits) |
| `palpa verify`: roundtrip a body directory against the registry | **verified with real `palpa.exe` 0.1.0** (built on Windows: rustup gnu + rust-lld + dlltool shim, see ARX-REPORT §6.9) | 1027: `out/s01/body` **259/259** differ=0 (`TCH_COLUMN` 23, `TCH_CURTAIN_WALL` 12, `TCH_DBCONFIG` 1, `TCH_DIMENSION2` 9, `TCH_OPENING` 40, `TCH_TEXT` 30, `TCH_WALL` 134, `TCH_BLOCK_INSERT` 10), `out/body_f1..f6` openings 826/826, `out/f3_mtext_body` `TCH_MTEXT` 4/4, `out/misc_1027_body` **93/93** (`TCH_SLAB` 3, `TCH_HANDRAIL` 9, `TCH_DRAWINGNAME` 4, `TCH_ERRORMSG` 2, `TCH_RECTSTAIR` 4, `TCH_SPACE` 20, `TCH_ARROW` 27, `TCH_ELEVATION` 18, `TCH_DBCONFIG` 6); 1018: `sample09_1018_body` 220/220, `body_ac1018` 85/85, `body_ac1018_big` 2,600/2,600 |
| `palpa export`: decode a body directory to JSON | implemented | only the variant that roundtrips is exported; unverified records are marked |
| version gate | implemented | a schema whose `versions` lacks the DXF version is refused; both AC1027 and AC1018 now have schemas (`TCH_*.toml` vs `TCH_*.1018*.toml`) |
| `palpa oracle`: check decoded placement points against the `_t3` drawing | implemented | sample 01 (real run): `TCH_OPENING` 40 verified / 40 insert / 40 hit; `TCH_TEXT` 30/30/30; `TCH_COLUMN` 23/23/7 (the 7 circular columns match the `_YZH` block insert) |
| `palpa diff`: bit-level diff of two drawings' class bodies, paired by handle | implemented | self-diff 40/40 identical; used for the Windows single-variable experiments (E01–E14) |
| `palpa mcp`: MCP server (stdio) so an agent can drive the IR and planning tasks | implemented | 19 tools: 10 `cad_*` tools — 9 read-only (`cad_open` / `cad_list` / `cad_get` / `cad_query` / `cad_stats` / `cad_distance` / `cad_measure` / [`cad_scene`](docs/SCENE-HANDOFF.md) — views summary/walls/rooms/openings/issues/skipped/full plus object-by-id refs and within-bbox/near range queries, see [SCENE-EDIT-ROUND2](docs/SCENE-EDIT-ROUND2.md) / `cad_bbox`) plus the write transaction [`cad_edit`](docs/SCENE-EDIT-ROUND1.md) (op=`wall_resize`: centred wall width to a NEW DWG, requires base revision + confirmed preview revision + operation id; journaled idempotent replay, reopen-verified native faces/face lines/hosts/full scene, planner/admin only, viewer denied) — plus 9 `plan_*` task tools (`plan_import` / `plan_inspect` / `plan_validate` / `plan_analyze` / `plan_patch` / `plan_solve` / `plan_job` / `plan_compare` / `plan_export`); Site revisions are content digests, patches support `dry_run` + `request_id`, solve runs as an async job with poll/cancel, export writes JSON/SVG/CSV/DXF + sha256 manifest; `project` scopes sessions/jobs, `palpa mcp --store <dir>` restores them in a new process, and `--auth/--token`, `--role viewer|planner|admin` with `--principal/--acl` gate patch/solve/export per project. cad sample 01: 259 objects over 8 classes, 146 walls (incl. 12 `TCH_CURTAIN_WALL`, which embeds the same `TDbWall` blob) totalling 241,538 mm, 40 openings 98.8 m², `cad_distance` 0xFF9CD↔0xFF9DC = 6000.0 mm |
| `palpa-cad` bridge: acadrust entity stream → substrate `Drawing` | **verified** (sample 01 `_t3`) | 4,142 entities → 3,765 mapped (1,100 model / 2,665 in 106 blocks), 377 skipped by type; the 3,336 entities `palpa native` reports all land, plus 429 ELLIPSE/POINT it did not list; handles preserved (0x2A round-trips), block membership from `BlockRecord::entity_handles`, block names matched case-insensitively (`*MODEL_SPACE`) |
| `palpa dxf`: DWG → DXF through the substrate (`cadcraft-io` 1.4.7) | **verified on two drawings, three readers, and rendered** | `t1-src.dwg`: model 315 → 315, blocks 4,659 → 4,659, 149 blocks, 97 layers; independent acadrust reread = 4,974 entities = mapped total with identical per-type counts; **ezdxf 1.4.5 strict read: 0 audit errors, 0 fixes**; the DXF carries all 4,603 entities `palpa native` reports + 371 ELLIPSE it does not list; source coordinates (x≈13.5 M, survey grid) reproduced exactly. sample 01 `_t3`: model 1,100 → 1,100, `AC1018` header kept. Known loss: 29 `*D*` dimension-definition blocks are pruned at write time because only the unmapped DIMENSION entities reference them |
| `palpa preview`: render a DWG to PNG / SVG / PDF | **verified** (no GUI, no CAD install) | `palpa preview x.dwg --out x.png`; white-background PNG 2400×1600, frames the geometry extents (or `--window x0,y0,x1,y1`); `t1-src.dwg`: 315 model entities, 45.7 × 26.5 m, room labels legible |
| `palpa plan`: PRD §6 explicit-geometry slice | **delivered** (cases A–F, exhaustive cross-check, 61 tests) | `crates/palpa-plan` packs full-depth rooms in a band: A = 4000/3900/3900 → 70.80 m² net, 1.20 m² partitions, 98.33 % efficiency, P on the window 3900 mm; B keeps the totals but P loses the window; C = three 4000 mm rooms need 12200 in 12000 → `BAND_TOO_SHORT` deficit 200 mm with formula and suggestion. **D** lock: `lock:P` on A leaves exactly 1 candidate (D1/D2 numbering swap moves no wall); P→4400 returns `LOCK_CONFLICT` naming `lock:P` (4000 vs 4400) and A is reproduced bit-for-bit. **E** obstacle: a 100 mm blocker across the full corridor depth cuts D1/D2 doors (`CORRIDOR_BLOCKED`, all 3 layouts proven) while straight-line distances stay finite (6132 / 10100 mm). **F** budget: 1 layout → `unknown` 1/3, no infeasibility proof, program intact. Small instance agrees with brute force (3 orders × 1770 step-grid allocations). **F6 delivery**: `--svg` writes a review sheet per case (baseline + ≤3 candidates at one scale, window/corridor/entry, door arcs, blocked-door marks, dashed lock outlines), `--csv` writes room rows, and `--dxf` writes the scheme on independent `PALPA-*` layers (band / room / door / window / text / issue). The DXF reads back through acadrust with identical entity counts, and ezdxf 1.4.5 strict read reports 0 errors / 0 fixes with `$INSUNITS=4` (mm). **G2 real-base reproduction**: `plan --site site.json` runs one explicit site in the drawing's own coordinates (band + `south_y`, fixed corridor, window, program, locks, obstacles, budget; the site records the space revision it came from) and rejects submission errors such as a corridor north of the band, a window outside the band, duplicate room ids or a lock on an undeclared room. On `t1-src.dwg`: band = the exact rectangular room#10 (3100 × 1900 mm, 5.89 m², area equals its bbox), a 2-room program, 1200 mm corridor south → 3 candidates, net 5.70 m², partitions 0.19 m², efficiency 96.77 %, with SVG/CSV/DXF all in source coordinates (DXF audit 0/0, `$INSUNITS=4`). The band is real; corridor, program and entry are declared, and no window segment was identified — a template loop, not an architectural verdict. **Export manifest**: `--manifest` (single case/site) writes the delivery package manifest — source (site/space/revision/room or case), transform, demand digest, locks, run config, software version, candidate geometry digests, per-file size + sha256, DXF read-back verification, and the losses this slice still carries (declared inputs, unidentified window, DXF not written back to the source, no door swing/furniture/MEP checks, no column/shaft subtraction). **Differences**: `--diff` writes per-room before/after with width/area/window/door deltas, moved flags and preference change; the SVG sheet adds difference panels overlaying the preferred scheme (solid) with each alternative (dashed) |
| `palpa space`: walls → faces → rooms → doors (PRD F2) | **works on synthetic; door graph + corrections on a real drawing** | planar-subdivision walk over synthesised wall faces (snap + split + minimal cycles) with corner mitring: Tianzheng trims wall axes at joints, so each dangling face end is run forward onto the next face (2 × max half-width). Synthetic: closed rectangle → 1 room 12.00 m², partition → 2 × 16.00 m², missing wall → 0 rooms + `NO_ROOM`, trimmed axes → 1 room 9.36 m², door → host wall + two rooms + 1 group, unhosted opening / exterior door covered. `t1-src.dwg` with `TCH_CURTAIN_WALL` included (it embeds the same `TDbWall` 85-byte blob): 146 walls / 40 openings → **33 rooms, 146.85 m², 88 dangling ends**; **40/40 openings hosted**, 13 door pairs, 15 room↔outside doors, 5 windows, 22 door-connectivity groups, 9 rooms open to outside; issues carry `refs` + `bbox` (`OPEN_END` 88, `ROOM_NO_DOOR` 12, `ENTRY_UNKNOWN` — no entrance reference in the drawing, so reachability is not guessed). **Corrections** (PRD F2): `--patch` applies `add_face` (补线, joins the same planar subdivision with its own id in every issue), `assign_host` (指定宿主, wins over distance matching and is marked `host_assigned`; a bad/unreachable assignment reports `HOST_INVALID` instead of falling back), `exclude` (划禁区, marks overlapping rooms `excluded` and reports `ROOM_EXCLUDED` with bbox — the polygon is never clipped), `name_room` / `confirm_room` (重命名 / 确认边界, addressed by a point inside the room, so they survive list reordering; a stray point reports `ROOM_NOT_FOUND`, an empty zone `ZONE_NO_ROOM`), and `set_entry` (入口基准点, one per revision: the entry room's door group is `reachable_rooms`, every other room is `unreachable_rooms`; a point outside all rooms reports `ENTRY_NOT_IN_ROOM`). The patch carries `base_sha256`: a mismatch is refused as `REVISION_CONFLICT`, and `revision = sha256(source + patch)`. Real run with 5 operations: 33 → 34 rooms, 88 → 85 dangling ends, one room named, one confirmed, one excluded, and an entry inside room#8 reaching its 5-room door group (#2 #5 #7 #8 #9, 29 unreachable) — `ENTRY_UNKNOWN` is replaced by the declared entry. **Snapshots**: `--snapshot` stores the source digest + revision + effective patch; `--restore` re-applies it and `--undo` drops its last operation, each yielding a new revision with `origin` / `origin_snapshot_revision`; the snapshot's drawing digest must match or it is refused as `REVISION_CONFLICT`. Real run: undo removes the entry operation (`ENTRY_UNKNOWN` returns), restore brings it back. **Scene projection & review** ([SCENE-HANDOFF](docs/SCENE-HANDOFF.md), [SCENE-EDIT-ROUND1](docs/SCENE-EDIT-ROUND1.md), [SCENE-GEOMETRY-REVIEW](docs/SCENE-GEOMETRY-REVIEW.md)): `palpa space --scene-out DIR` writes a read-only scene bundle (`palpa.scene/1` JSON + linked SVG + `palpa.scene.bundle/1` manifest, verified by `node tools/check-scene.mjs`); `palpa scene-review DWG --wall W --thickness T --out DIR` classifies old/new room boundaries (`boundary_change` / `split` / `merge` / `vanished` / `new_unmatched`, ambiguous cases `pending_confirmation`, distant changes as anomalies) and writes `overlay.svg` + `review.json` + `review.md`; `palpa edit wall DWG --out NEW.dwg --wall W --thickness T --base-revision R --confirm-preview P --operation-id ID` applies the confirmed centred resize as a journaled transaction (source untouched, idempotent replay, reopen-verified); mitre reach is bounded by the two walls' own half-widths so a distant thick wall cannot close a local gap (`0xFF9E5` 200→300 mm: 28 rooms unchanged, 5 1:1 boundary changes, 1 bidirectional seam step flagged pending, 0 anomalies). **Stable ids** ([SCENE-EDIT-ROUND2](docs/SCENE-EDIT-ROUND2.md)): `palpa lineage init/map` keeps a JSON ledger (`palpa.lineage/1`) with `wall#<handle>` / `opening#<handle>` / `room#<n>` ids across save-as and reorder; an unambiguous 1:1 reshape (IoU ≥ 0.8) keeps the id and name but drops the boundary confirmation, while split/merge/low-IoU/bidirectional-seam-step/many-to-many get new ids with `parents` + `needs_review` and inherit nothing; object/range queries and timing regression: `tools/check-scene-query.py` against `docs/scene-query-regression.json` (8 queries, 345,939 response bytes on t1-src) |
| `palpa bench`: blind-test scoring (PRD §7) | **delivered** (framework + self-labelled real run) | `palpa bench labels.json [--json r.json]` reconstructs the drawing and scores it against human labels: one-to-one matching by outline IoU (raster `--cell`, exact shoelace areas), room precision/recall/F1, mean/min IoU, share of pairs ≥0.95, net-area P95 relative error, door-connection F1 (centres within `--door-tol`, then the two-side room sets compared after mapping detected rooms to label ids), and a `gates` block carrying the five PRD thresholds. `t1-src.dwg` labelled from its own reconstruction (33 rooms / 35 doors) gives precision/recall/F1 1.000, mean IoU 1.0000, door F1 1.000, area P95 0.48 % — a pipeline check, not a blind test. **F6 stamp**: every `plan --svg` sheet is a watermarked draft (diagonal 草案 · DRAFT, header badge, reason line) unless `--select N --selection record.json` proves a reviewed candidate (`candidate` matches, `reviewed:true`, `verification:"passed"`); then the badge reads 已复核 · 选案 {id} and the record is printed on the sheet, while wrong/unreviewed/ambiguous records are refused. **GUI trace-back**: the planning tab seeds its band from a selected `TCH_SPACE` and 「回到源房间」switches to the source tab, selects that object and frames it |
| ARX symbols: `tools/arx/*.py` on the local TArch T20V8 install | **verified** (2026-12-27 续) | `tch_kernal.arx` (sys24x64) keeps 18,971 named exports + 642 vtables; 106 TDb classes mapped to `dwgInFields/dwgOutFields` (`out/arx/classes.tsv`), filer slot table + three data-map wire formats decoded, see [ARX-REPORT](docs/ARX-REPORT.md) |
| Tianzheng GUI: `tools/arx/winres.py` (PE resources) + Windows capture | **verified** (static 215 dialogs + live screenshots) | 215 dialogs / 2,075 controls from `tch_*.arx`; 428 中文命令 ↔ `T*` command (`out/arx/gui/commands.json`); the wall dialog's 左宽/右宽 + 墙高 3000 are `TDbWall.faces`/`height`, the opening dialog's 门宽 900/门高 2100/门槛高 0 are `TDbOpening.width/height/sill`, and the wall 特性 panel names them 左侧宽/右侧宽; see [palpa-GUI](docs/palpa-GUI.md); the desktop `palpa-gui` now uses these findings for its interaction layer (21-category panel / 428 commands, 绘制墙体/门窗/标准柱/双跑楼梯 parameter windows, 特性 面板 左侧宽/右侧宽/门宽/门高, Tianzheng command line, canvas click-pick, logo blue-purple gradient theme `#7E83E7`/`#A27EE7`, CADCraft native chrome preserved); parameter dialogs edit in-memory models, **redraw canvas geometry (`PALPA_TCH` layer, undoable) and patch native `TCH` `raw_dwg_data` bitstreams** (R2010+ three-stream splice, main `bd` + v9 `sv` text-stream `TU` re-encoding with field-level self-verification, proven by byte-identical unchanged rebuild and save→reopen roundtrip tests); save via non-clobbering「另存 DWG」copy (+ `.changes.json` audit log) or「导出 DXF」 — original file is never overwritten (Ctrl+S disabled via `path=None`); placing new walls/openings **clones real native `TCH_*` instances into model space** (`writeback::clone_custom_entity` — new `own_handle` in main prefix, handle-stream delta re-encoding with `write_handle`, layer & owner remapping to model space, same-class template overrides with pre-commit field self-check, full native field backfill so newly created native objects can be re-patched later; columns with mismatched outline slot counts honestly fall back to geometry rather than a misplaced native instance); wall left/right width goes through the shared `palpa-edit` operation (`palpa_edit::wall::apply_wall_width`, the same code MCP `cad_edit` runs): native `TDbWall.faces` (`0x45/0x4d`) + height written into the blob with self-verification, and the base face lines moved in place in both `Drawing` and `cad_doc` (standalone LINE only when both endpoints lie inside the wall span; a closed LwPolyline room outline moves its whole collinear run, so rings never skew; zero duplicate overlays when matched); native/param wired commands (incl. `TSaveAs` → non-clobber DXF export; 39 by Round 7) + **68 catalog entries (66 unique aliases) forwarded to CADCraft's real interactive command engine** (`forward.rs` audited table, loop-tested against command registry), two-way command-line bridging and Esc cancel; column `angle` rotation, opening `distance`/`count`/`number` batch placement, `TCH_RECTSTAIR` confirmed-field editing on existing stairs plus two-click double-flight stair plan geometry placement (`STAIR` layer); `规划排房` tab runs `palpa-plan` and exports comparison DXF; Round 7 adds native text/room-name/block-transform/dimension-value in-place bitstream rewriting (`TCH_TEXT.textstr` and `TCH_SPACE.v9` schemas both verified main+text bit-exact on all 30 texts and all 14 rooms, right-panel native field editor, non-clobber saves), 5 native `TCH_SPACE` room tools (area table with Shoelace net area from boundary polygon, room outline, cumulative area mode, room search), 23 new wired tools (axis grids with skip-I/O/Z labels, single axis, renumber/show/hide/delete labels, drawing name/elevation/north arrow/symmetry/rupture/section/index/insight standard CAD symbols on `AXIS`/`AXIS_LABEL`/`PALPA_SYM` layers mirrored into DWG, elevation value edit, symbol/elevation align, non-destructive canvas monochrome preview & color restore) — **142 wired entries + 78 forwarded entries = 220 executable catalog entries**; the audit's 10 forwardable candidates are wired (`hideobjects`/`isolateobjects`/`unisolateobjects`/`flatten`/`offset Through`/`view`/`mview`/`table.break`/`compare`/`-xref Bind`); `ops2d.rs` + `tools2d.rs` add same-handle canvas+CadDocument edits (align/distribute 8, text 12, lineweight/connect/fillet 5, intersect-break, selection outline hull) and **51 click-placed tools with parameter dialogs** (section details, site layout, straight/staggered/configurable stair flights, elevator/step/ramp/balcony/escalator, index symbols, partitions/shelves, line pattern, handrail); native `TSortSpace` (`TCH_SPACE.s150`), `TAlignColu` (column outline aligned to nearest wall face, self-verified native patch), `TWall2Curve`, `TFillOpening`, dialog routes for 8 wall/column aliases, plus layer freeze/lock-others and 6 UI/info commands; the remaining 208 catalog entries are triaged entry-by-entry in [CATALOG-321-INVENTORY](docs/CATALOG-321-INVENTORY.md) (F 0, N1 28, N2 29, G 49, K 61, L 40, U 0) and each shows its bucket and concrete reason in the GUI (`triage.rs`, audited by a partition test) rather than being faked; GUI UX round 1 ([GUI-UX-ROUND1](docs/GUI-UX-ROUND1.md)): per-tab document state keyed by `DocState.uid` (tab switch/close never edits or saves the wrong drawing), native open/save dialogs (`filedlg.rs` FileBridge) routed through Palpa's verified save instead of the engine's canvas-only writer, missing explicit startup path errors out while sample mode is flagged in title/status, stale plan results are view-only with export blocked, geometry/polygon picking with opening-over-wall preference and blank-click deselect; GUI UX round 2 ([GUI-UX-ROUND2](docs/GUI-UX-ROUND2.md)): undo/redo now restores native write-back too — every canvas transaction (`palpa_tx!` over 30 call sites) journals a `NativeSnap` (objects + acadrust `CadDocument` + change log + symbol instances) aligned with CADCraft's undo/redo stacks, native-only edits journal through a same-drawing undo entry, dialog applies snapshot before touching the object, and `PALPA_GUI_DEMO=undo_check` proves undo-then-save re-reads the original wall faces from disk and redo restores the new ones; GUI UX round 3 ([GUI-UX-ROUND3](docs/GUI-UX-ROUND3.md)): close prompt taken over from CADCraft with our own blocking modal (保存 = new DWG/DXF copy chosen by coverage, then engine's close queue continues; `close_check` PASS), canvas-only entities counted and disclosed in save results, undo journal capped at 32 snapshots with explicit Evicted warnings, command-bar mode chip / full-status hover / prefix command suggestions, and a compact layout that hid CADCraft's duplicated docks and raised canvas width from 22.1% to 61.3% at 1280×800 in round 3. **Compact layout is now the default**. The right properties panel starts collapsed, leaving 1060 px (82.8%) for the canvas at 1280×800. Click 「特性」 at the upper left to expand the panel. Click 「完整布局」 to restore the full layout or launch with `PALPA_GUI_COMPACT=0`. Click 「精简布局」 to switch back to compact mode; **场景复核 tab (P1)**: pick a wall (selected or handle) + target thickness → `预演墙厚` overlays old/new room boundaries (red/blue, orange pending) and the thickened wall footprint on the canvas (`PALPA_PREVIEW*` layers, canvas-only, cleared before any save/export/edit), lists changed rooms and scene issues with 定位 buttons (`scene_check` pending=2、`close_cancel_check`/`close_discard_check` PASS; in-place handle-preserving canvas edits are also disclosed before save); see [palpa-GUI](docs/palpa-GUI.md) 五版–十六版 for exact field and boundary notes |
| `TCH_TEXT` via ARX: `tools/arx/sim_text.py` | **verified** (30/30 bodies, 312/312 bits) | `TEntityBase{v=7,d1=100/150,d2=0,flag=0}` + `TDbText{v=2, label, insert Point3d, d1=2.7/1.839…/10.0, d2=0, 10, 0}`; old `f04=192`/`f06=8.0964/2070` were tokenizer segmentation artifacts |
| `TCH_OPENING` via ARX: `tools/arx/sim_opening.py` | **verified** (826/826 bodies, 6 AC1027 drawings) | `TDbOpening` v=5 single layout: insert(x,y,sill) / width / thickness / height / rotation / type(0=door,1=window) + `门窗用途`,`门口线偏移距离` from TEntityFields; T3 oracle: insert 40/40, width 40/40, rotation 40/40 (sample 01); old layout A/B + object_version were segmentation artifacts |
| `TCH_WALL` via ARX: `tools/arx/sim_wall.py` + Rust `wallgeom` | **verified** (134/134 bodies, sample 01) | `TDbWall` v=10: 85-byte `readBytes` blob (rol4/xor) → start/end (x,y,z), half-thickness offsets ±, height 3000.0, flags; T3 oracle: 54/134 start & 55/134 end on `WALL` LINE endpoints; face lines at baseline ± `d190` |
| `TCH_COLUMN` via ARX: `tools/arx/sim_column.py` | **verified** (23/23 bodies, T3 oracle 23/23) | `TDbColumn` v=6: base Point3d, outline (flag + n×[Point2d(2×RD), angle]), height 3000.0, kind 0=polygon/2=round; poly vertices on `COLUMN` LINE endpoints 16/16, round insert == `_YZH` block insert 7/7 |
| `TCH_CURTAIN_WALL` via ARX: `tools/arx/sim_curtain.py` | **verified** (12/12 bodies, sample 01) | `TDbCurtainWall` = `TDbWall` + v=2 extension: +0x450=1, 6 doubles (100,100,100,100,0,0), two u8 list lengths (loops skipped when `w180` has 0x100/0x10000), 3 HardPointerIds |
| `TCH_DIMENSION2` via ARX: `tools/arx/sim_dim.py` | **verified** (9/9 AC1027 + 8/8 AC1018 bodies) | `TDbDimension2` v=1: def Point3d, angle (0/π/2/π/3π/2), f150 (±6.6667/±13.3333), +0x170 measured values, flags → assoc [tag, Point2d] + extra list; T3 `PUB_DIM` oracle: values == MTEXT labels, assoc points == MTEXT inserts 4/4 |
| `TCH_MTEXT` via ARX: `tools/arx/sim_ac1018.py` | **verified** (4/4 bodies, sample 09 AC1018) | `TDbMText` = `TDbText` (v=2: style, text `强电/弱电/风井/水井`, Point3d, 3.5, 0.0, 10, 0) + v=1 + 2 doubles (200.0, 0.0); no AC1027 `TCH_MTEXT` sample yet |
| AC1018 (R2004) two-stream probe: `tools/arx/ac1018.py` | **verified** (12/12 payloads, sample 09) | port of acadrust R2004 record header → `body_start=196`, handle stream at `main_size_bits`; inline TV strings (GBK + NUL stripped), handles from handle stream; main bits fully consumed |
| `palpa-schema` schema model + loader + validation | implemented, tested | unit tests |
| `palpa-codec` DWG bit primitives (B/BB/BS/BL/BD/DD/RD/RC/RS/RL/TV/TU/handle), `group` nested fields, condition language, decode/encode/roundtrip | implemented, tested on synthetic schemas | unit tests in `palpa-codec` (incl. `dd_and_group_roundtrip`) |
| `palpa-core` IR (Wall, Opening) | implemented, gated on `status = confirmed` | unit tests |
| `schema/classes/TCH_*.toml` | **confirmed** ARX-derived 1027 schemas: `TCH_TEXT`, `TCH_OPENING`, `TCH_WALL`, `TCH_COLUMN`, `TCH_CURTAIN_WALL`, `TCH_DIMENSION2`, `TCH_MTEXT`, `TCH_LINESTAIR`, `TCH_BLOCK_INSERT`, `TCH_SLAB`, `TCH_HANDRAIL`, `TCH_DRAWINGNAME`, `TCH_ERRORMSG`, `TCH_RECTSTAIR`, `TCH_SPACE`, `TCH_ARROW`, `TCH_ELEVATION`, `TCH_DBCONFIG` + AC1018 variants (`TCH_TEXT/MTEXT/DIMENSION2/WALL/CURTAIN_WALL/LINESTAIR.1018.toml`, `TCH_OPENING.1018a/b.toml`); all roundtrip full main bits; `palpa verify` all green (see rows above) | real `palpa verify` + `tools/arx/schema_check.py` (Python mirror) |
| `TCH_BLOCK_INSERT` via ARX: `tools/arx/sim_blockinsert.py` | **verified** (10/10 bodies, sample 01) | `TDbBlockInsert::dwgInFields 0x465be0` = AcDbBlockReference fields (3BD insert, BB flags, DD scales, BD rot, 3BD normal, attribs) + v=4 + u8 + handle + TEntityBase; 383/447/451 bits; `TCH_BLOCK_INSERT.toml` (uses `dd`), real `palpa verify` 10/10 |
| `TCH_LINESTAIR` via ARX: `tools/arx/sim_linestair.py` | **verified** (AC1027 18/18 filer-reconstructed + AC1018 2/2) | `TDbLineStair::dwgInFields 0x3cb920` = `TDbStair::dwgInFields 0x3cba90` + v2 block; `TCH_LINESTAIR.toml` + `TCH_LINESTAIR.1018.toml`, real `palpa verify` 18/18 and 2/2 |
| misc TCH_* via ARX: `tools/arx/sim_misc.py` (+ `recon_all_misc.py`) | **verified** (93/93 filer-reconstructed AC1027 bodies) | `TCH_SLAB` 3, `TCH_HANDRAIL` 9 (base `0x29ee10`), `TCH_DRAWINGNAME` 4, `TCH_ERRORMSG` 2, `TCH_RECTSTAIR` 4 (base `0x29ee10`), `TCH_SPACE` 20, `TCH_ARROW` 27 (base `0x30c8f0`), `TCH_ELEVATION` 18 (base `0x30c8f0`), `TCH_DBCONFIG` 6 (non-entity); TOMLs use `group` (nested fields) for TGGePoly2D / TEntityFields tag dispatch; real `palpa verify` 93/93 |
| AC1018 (R2004) six classes: `tools/arx/split_sample09.py` + `sim_sample09_1018.py` + `sim_ac1018_open.py` | **verified** (sample 09: 220/220; body_ac1018*: 2,685/2,685 openings) | two-stream filer, inline TV strings (GBK + NUL); real `palpa verify --version 1018` |
| rea-rust 6.7.0 + Ghidra Rust worker (`tools/bin/`) | **built & verified** on a PE x86 DLL (`inspect` + `decompile` → pseudocode) | needs the TArch `.arx` DLL to analyze Tianzheng itself |

A hypothesis schema never enters the IR (`palpa ir` refuses it). Decoded
payloads from hypothesis schemas are probes, not data.

### Checking an exported DXF without trusting us

```bash
palpa dxf drawing.dwg --out out.dxf --json report.json   # bridge + read-back report
python -m pip install ezdxf
python -c "import ezdxf;d=ezdxf.readfile('out.dxf');a=d.audit();\
print(len(d.modelspace()),len(a.errors),len(a.fixes))"
```

Three independent readers disagree only where we say they do: `cadcraft-io`
(writer), acadrust (`DxfReader`) and ezdxf. The last one is the strictest — a
file it can read with `0 errors / 0 fixes` is structurally sound, and its
`UNDEFINED_LINETYPE` / `UNDEFINED_TEXT_STYLE` counts are how we found that the
bridge had to carry those tables.

## First-sample findings (AC1018, 2026-12-27)

Sample: `Downloads/03-第四代住宅 CAD 户型-20套/…/第四代住宅CAD户型 09-T2…/【大平层，高层豪宅】T2，205+205平，29.8X14.6米.dwg`
(186,939 B, AC1018 = AutoCAD 2004).

- Tianzheng does NOT use the C++ names in DWG: CLASSES entries carry
  `TCH_*` as DXF name, `TDb*` as C++ name, app name
  `TCH_KERNAL|缺乏解释器天正图形看不见, 请下载天正插件|网址: www.tangent.com.cn`
  (that string is the proxy text AutoCAD shows without Tianzheng).
  Examples: `TCH_WALL` ↔ `TDbWall` (class# 506, 132 records),
  `TCH_OPENING` ↔ `TDbGroupOpening` (538, 40 records),
  `TCH_TEXT` ↔ `TDbText`, `TCH_DIMENSION2` ↔ `TDbDimension2`,
  `TCH_LINESTAIR` ↔ `TDbLineStair`, `TCH_COLUMN` ↔ `TDbColumn`,
  `TCH_RECTSTAIR` ↔ `TDbRectStair`, `TCH_CURTAIN_WALL` ↔ `TDbCurtainWall`.
- acadrust surfaces them as `EntityType::Unknown` with `raw_dwg_data`
  (207–263 B per wall/opening record) — this is the probe payload.
- **Payload origin caveat**: `raw_dwg_data` is the record's main-data buffer
  from bit 0, which includes the AcDbEntity common header (handle, layer,
  colour, …). TDb fields start after that header at a bit offset acadrust
  does not currently expose. Before real fields can be decoded we need either
  a small acadrust patch (record `body_start_bit` on `UnknownEntity`) or a
  `common_entity` prelude in the schema. This is the next code task.
- `_t3` files in the same folder still contain TDb/TCH byte fragments, but
  `palpa scan` is the authority on which records are actually present.

## Value stream (filer, AC1027 sample 01, 2026-12-27)

`palpa filer <dwg>` splits each class body **after** the AcDbEntity common
header into the values `dwgOutFields` wrote (bit-coded longs/doubles/bits,
the string stream, the handle stream) via `acadrust::io::dwg::filer_record`.
A record is only returned when re-encoding reproduces the source bytes exactly,
so the split is a value stream the writer can be held to. It is still not the
field cut `dwgOutFields` used (`BS 256` is `11`, the same two bits the cheap
tokenizer reads as one bit), so nothing here is a schema yet.

Sample `01-T1，315平` (AC1027): 259/259 palpa records decode, 0 failures —
TCH_WALL 134, TCH_OPENING 40, TCH_TEXT 30, TCH_COLUMN 23, TCH_CURTAIN_WALL 12,
TCH_BLOCK_INSERT 10, TCH_DIMENSION2 9, TCH_DBCONFIG 1. Evidence:
`out/s01/filer.json`. Sweeping the 6 AC1027 drawings that still carry entities:
4,328 records over 18 classes, 0 failures (`out/filer/*.json`).

- **The text stream is semantic.** TCH_OPENING carries Tianzheng property
  names and values (`门口线偏移距离`, `门窗用途` → `普通门`); TCH_TEXT carries
  the drawn label (`卧室`, `露台`, `设备平台`, `上`/`下`). Over the 6-file
  sweep: 826 openings, 396 carry `门窗用途` with values `普通门` 319,
  `普通窗` 46, `电梯门` 19, `墙洞` 12, and 91 carry `门口线偏移距离`;
  TCH_DBCONFIG carries the drawing's config keys (`钢筋混凝土`, `普通砖`,
  `单行文字样式`, `幕墙样式`, `轴号字高系数`, …). TCH_WALL / TCH_COLUMN carry
  only the two data-map markers, so their content is bits and handles only.
- **Coordinates are real, but only text is pinned.** Large doubles in the
  stream sit in the drawing's own range (x ≈ 1.356e7, y ≈ -3.3e5 mm). For
  TCH_TEXT they are proven to be the insertion point (below). For
  TCH_OPENING the same-looking pairs are **not** on the T3 wall faces: 0 of
  40 opening points coincide with a T3 vertex, and the nearest wall face is
  500–900 mm away — so an opening stores something other than a world-space
  wall point (a local/group coordinate, or a value that only looks like a
  point).
- **Oracle confirmation (first field).** `palpa native` dumps the `_t3`
  sibling's plain geometry. For 29 of 30 TCH_TEXT records, value-stream
  tokens #11 and #12 are exactly the `insert` point of the T3 `TEXT` with the
  same string (`卧室`, `露台`, `上`, …) — identical doubles, not approximate.
  The one miss (`户型面积：315㎡`) is a text T3 carries as block content. The
  insertion point is therefore a decoded field, and the token cut around it is
  the right one. Token #6 (`8.096435546875` for room labels, `2070.0` for
  `上`/`下`) does **not** match the T3 text height (`207.2` / `205.1`) and is
  still unexplained.
- **The body is now addressable.** `palpa body` measures where the common
  entity header ends (bit 157 on a wall record in this sample) and writes the
  class body's three streams — main, text, handle — from bit 0, so a schema
  no longer has to model `AcDbEntity`. 259/259 bodies in sample 01.
- **A first schema exists, and it is honest about its edge.** All 30
  `TCH_TEXT` bodies are 312 bits, but their token cuts diverge at token 15:
  10 records carry 23 tokens, 20 carry 25, and the `TDBXDATAMAP` tail
  (`l169 l0 l153 l0 l153 l0 l153 l655893` vs `l229 l0 b b d9022.986 b b b`)
  is not modeled. `schema/classes/TCH_TEXT.toml` therefore covers the first
  226 bits — `insert_x`/`insert_y` named and verified, everything else held
  as `f00`…`f14` — and `palpa roundtrip` is `equal=true` on 30/30 bodies.
  The data map is the next thing to crack, and it is what stands between us
  and openings/walls.
- **Walls share a preamble.** All 134 walls start with the same seven tokens
  (`bit 0 ×4`, `long 192`, `bit 0`, `double 2070.0`) and only then diverge;
  openings carry `2100.0` where walls carry `2070.0`.
- **Openings: the insertion point is the second verified field.** In all 40
  openings of sample 01, the first large `(x, y)` double pair in the body is
  exactly the `insert` of a `WINDOW`-layer block reference in the T3 export
  (`$DorLib2D$…` / `$WINLIB2D$…`). Two tokens after it sits the width: it
  equals the T3 block's X scale in 36/40 records, and the 4 misses are
  windows, which carry one extra value before it (sill height, e.g. `900` for
  a `900 1200 100 1500` sequence). Doors then read `width, 100, 2100`,
  windows `sill, width, thickness, 1500` — height and thickness still need
  their own oracle.
- **Version limit is now only about schemas.** The filer tokenizer is R2010+,
  but `palpa body` extracts class bodies from R2004 records too (2,600 openings
  from one AC1018 drawing in 2.9 s). What does not transfer is the schema: the
  AC1018 bodies roundtrip 2,600/2,600 under the AC1027 schema yet decode the
  insertion point as a constant `1.0`. Roundtrip proves reproducibility, not
  meaning — hence the version gate that refuses a schema outside its
  `versions`.
- `TDBXDATAMAP_BLOCK_BEGIN_` / `..._END_` are always the first two strings of
  an entity's data map; a third string is the entity's own text.

## rea toolchain (installed 2026-12-27)

`tools/bin/rea` (6.7.0) and `tools/bin/rea-ghidra-rust-worker` sit beside each
other, so the `ghidra-rust` provider works without a JVM:

```bash
tools/bin/rea inspect <file.dll> --format json
tools/bin/rea decompile <file.dll> <exported-name> --provider ghidra-rust --format json
tools/bin/rea mcp        # stdio MCP server for agents
```

Verified on PE x86 `winterop.dll`: `inspect` returns segments/evidence envelope;
`decompile … CreateCabAddFile --provider ghidra-rust` returns real C-like
pseudocode (`func_0x100012d0(…)`) plus an explicit limitations list. The TArch
`.arx` DLL is not on this machine (Windows-only install), so `TDb*::dwgInFields`
extraction is blocked on getting that file (and a legal licence for it).

## Layout

```
crates/palpa-schema   declarative schema (TOML): fields, readers, conditions, status
crates/palpa-codec    DWG-compatible bit reader/writer + schema-driven decode/encode/roundtrip
crates/palpa-dwg      acadrust-based scanner/extractor for custom-class records in DWG
crates/palpa-core     IR: Wall / Opening, only from confirmed schemas
crates/palpa-cad      CAD substrate: `cadcraft-doc` 1.4.7 (layers, blocks, transforms, entities, CoW undo) + `bridge` from acadrust + `io` feature (cadcraft-io / cadcraft-render)
crates/palpa-plan     explicit-geometry planning (PRD §6): band packing, net areas, window adjacency, explainable infeasibility
crates/palpa-cli      `palpa` command line
crates/palpa-gui      eframe host: CADCraft chrome + Palpa outer panels (21-category 428-command panel / 15 wired commands, REA parameter windows with apply + placement, 特性 panel with delete confirm, 规划排房 tab); `live.rs` syncs canvas/native geometry and non-clobbering saves, `tianz.rs` decodes standard `1027` and v9 `1027v9` bodies; `palpa-dwg::writeback` owns native TCH bitstream re-encoding and three-stream splicing; `assets/tch_commands.tsv` = command catalog, `assets/palpa-icon.png` = logo icon
schema/classes/       per-class schemas: 18 confirmed AC1027 TOMLs + AC1018 variants (TCH_*.1018*.toml) + 8 v9 TOMLs = 34 files
docs/                 REA report + ARX report + PRD + product direction + Windows handoff
tools/rea-rust/       vendored REA Rust port (git clone, gitignored) for ARX decompilation
tools/bin/            built `rea` + `rea-ghidra-rust-worker`
tools/arx/            Python ARX tooling (pefile + capstone): exports/vtables/filer slots, six sim_*.py exact-fit sims, AC1018 probe, schema_check mirror
```

## Usage

Run from the workspace root (or pass `--schema-dir`):

```bash
# 1. Scan a DWG: which Tianzheng classes/records exist, how many, how big
cargo run -q -p palpa-cli -- scan "path/to/drawing.dwg" --records

# 2. Dump payload blobs for schema work (writes <out>/<class>/<handle>.bin + manifest.json)
cargo run -q -p palpa-cli -- scan "path/to/drawing.dwg" --extract-dir out/sample01 --json out/sample01/scan.json

# 2b. Typed value stream per class body (R2010+ only) — evidence for a schema, not a schema
cargo run -q -p palpa-cli -- filer "path/to/drawing.dwg" --class TCH_WALL --records
cargo run -q -p palpa-cli -- filer "path/to/drawing.dwg" --json out/s01/filer.json

# 2c. Native geometry of the _t3 export — the oracle a field is checked against
cargo run -q -p palpa-cli -- native "path/to/drawing_t3.dwg" --json out/s01/t3_native.json

# 2d. Split each class body into main/text/handle streams — the schema's input
cargo run -q -p palpa-cli -- body "path/to/drawing.dwg" --out out/s01/body
cargo run -q -p palpa-cli -- roundtrip TCH_TEXT --hex @out/s01/body/TCH_TEXT/FF9C7.main.bin --version 1027

# 2e. Roundtrip every body in a directory against the registry — the quality table
cargo run -q -p palpa-cli -- verify out/s01/body

# 2f. Export the bodies that verify, as JSON
cargo run -q -p palpa-cli -- export out/s01/body --out out/s01/bodies.json --version 1027

# 2g. Check the decoded insertion points against the _t3 export (semantic gate)
cargo run -q -p palpa-cli -- oracle out/s01/body --t3 "path/to/drawing_t3.dwg" --version 1027

# 2h. Diff two drawings after a single-parameter edit (class bodies, paired by handle)
cargo run -q -p palpa-cli -- diff before.dwg after.dwg --class TCH_OPENING --json out/diff.json

# 3. Schemas
cargo run -q -p palpa-cli -- schema list
cargo run -q -p palpa-cli -- schema show TCH_WALL

# 4. Decode / verify a payload once a schema has fields
cargo run -q -p palpa-cli -- decode TCH_WALL --hex @out/sample01/payloads/TCH_WALL/2A.bin --version 1018
cargo run -q -p palpa-cli -- roundtrip TCH_WALL --hex @out/sample01/payloads/TCH_WALL/2A.bin --version 1018

# 5. IR (only after status = confirmed)
cargo run -q -p palpa-cli -- ir TCH_WALL --hex @blob.bin --version 1018 --handle 42 --layer A-WALL

# 6. Planning cases (PRD §6): A–F with status, locks, obstacles and budget
cargo run -q -p palpa-cli -- plan all --json out/plan/prd-cases.json \
  --svg out/plan/plan.svg --csv out/plan/rooms.csv --dxf out/plan/plan.dxf

# 6b. Reproduce the template on a real band (site JSON, source coordinates)
cargo run -q -p palpa-cli -- plan --site out/plan/t1-site.json \
  --svg out/plan/t1-site.svg --csv out/plan/t1-site-rooms.csv \
  --dxf out/plan/t1-site.dxf --json out/plan/t1-site-result.json \
  --manifest out/plan/t1-site-manifest.json --diff out/plan/t1-site-diff.json

# 7. Space reconstruction: walls → rooms → door host + room graph (PRD F2)
cargo run -q -p palpa-cli -- space "path/to/drawing.dwg" --json out/space/t1.json

# 7a. Blind-test scoring against human labels (PRD §7): room IoU, P/R/F1,
#     net-area P95, door-connection F1, release gates
cargo run -q -p palpa-cli -- bench out/bench/t1-labels.json --json out/bench/t1.json

# 7b. Derived revision: apply validated corrections (add_face / assign_host)
cargo run -q -p palpa-cli -- space "path/to/drawing.dwg" \
  --patch out/plan/t1-patch.json --json out/plan/t1-space-patched.json

# 7c. Snapshot → undo → restore (each run yields a new revision)
cargo run -q -p palpa-cli -- space "path/to/drawing.dwg" \
  --patch out/plan/t1-patch.json --snapshot out/plan/t1-snapshot.json
cargo run -q -p palpa-cli -- space "path/to/drawing.dwg" --undo out/plan/t1-snapshot.json
cargo run -q -p palpa-cli -- space "path/to/drawing.dwg" --restore out/plan/t1-snapshot.json
```

## Evidence workflow (REA-style)

1. **Observe** — `palpa scan` records class table entries, record counts and
   raw payloads. Output goes to `out/` as evidence JSON.
2. **Explain** — `tools/rea-rust`: `rea inspect <arx.dll>` and
   `rea decompile <arx.dll> <dwgInFields> --provider ghidra-rust` to recover the
   field sequence per TDb class. Each schema field should cite where it came from
   in `doc`.
3. **Rebuild / verify** — fill schema fields, then `palpa roundtrip` must report
   `equal=true` on payloads across versions before status flips to `confirmed`.
   Differential check: vary one parameter in Tianzheng, diff payload bits.
4. **IR** — only confirmed schemas convert to `Wall` / `Opening`.

## Scope / boundaries

Drawing-format interoperability only (read/inspect/convert of files you are
licensed to use). No license/dongle/encrypted-drawing circumvention.

## License

MIT — see [LICENSE](LICENSE).

## Brand

设计与迭代过程（几何、对齐点、配色、踩过的坑、验证脚本）见 [docs/LOGO.md](docs/LOGO.md)。

唯一源文件是 [`docs/assets/palpa-logo.svg`](docs/assets/palpa-logo.svg)：250 单位方形黄底，
小写斜体 `palpa`（x-height 40、单线 9、`skewX(-12)` 后再 `rotate(-12)`，使 `l` 竖直），
字标从浅蓝到浅紫连续渐变。画布中心取在 `l` 与 x-height 中线的交点上——从 `l` 底端
（基线）往上量 `a` 那条竖直直线段长度的一半，20 单位，字母空间 y=40、画布
(134.92, 67.46)；不是 `l` 自己的中点，否则上伸会把握重心带高。

| 用途 | 色值 |
|---|---|
| 背景（场） | `#F2C14E` |
| 字标渐变 | `#5290DF` → `#8352DF`（同 S 69% / L 60%，只走色相 214° → 261°） |
| 横带（`l` 放平，置底） | `#F89427` = 场与下色的中点 |
| 节点（置顶圆点） | `#FF6600` |

派生文件与变体，都是从它生成的，不要单独改：

- 圆版 [`docs/assets/palpa-logo-round.svg`](docs/assets/palpa-logo-round.svg)——同一个字标，
  场换成 `r=140` 的圆，圆心取墨迹最小包围圆的心 (135, 74.8)（墨迹半径 127.6，故四周留白 12.4，
  字标不会被切），圆外透明，可直接当图标或压在深色底上；
- 应用图标 [`docs/assets/palpa-icon.svg`](docs/assets/palpa-icon.svg)——同一个字标，场换成
  `r=56` 的圆角方形（22.4 % 边长，Apple 图标网格的比例），画布放大到 310.7 使图形只占
  80 %（824/1024），四周透明；这是为了在 Dock 里与原生图标同尺寸，不然整块黄砖会比邻居大一圈；
- GUI 窗口 / 程序坞图标 `crates/palpa-gui/assets/palpa-icon.png`——
  `cairosvg docs/assets/palpa-icon.svg -o crates/palpa-gui/assets/palpa-icon.png -W 512 -H 512`，
  运行时 `include_bytes!` + `image` 解码成 `egui::IconData`；
- README 顶部那张 200px 的图，直接引用 SVG 本身。

