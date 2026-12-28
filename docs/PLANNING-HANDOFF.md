# Palpa 开发交接单 · 规划可靠性与 Antara 接入

**当前任务**　[第五批](#第五批) P0 已完成并留档（见[第五批验收记录](#第五批验收记录2026-12-28)），P1 两项待做。对应 [PRD v1.3](PRD.md) 第 7 节。第四批评分、选案与 GUI 回溯记录保留在 PRD。工作区 190 项测试通过，其中规划模块 96 项。

## 第五批

**目标**　消除单带模板中两类错误可行结论，守住图纸来源边界，并明确作业中断后的恢复语义。先做 P0。保留原 Site、CLI、17 个 MCP 工具及原始样例。无需客户图纸或外部宿主即可开展本批回归。

### 复现与验收

五份[输入](fixtures/plan-v13/)继承 [baseline](fixtures/plan-review/baseline.json)，各自只改进深或平移走廊。门净宽 800 mm，走廊宽 1200 mm，房间南边 y=0。以下为当前本地 CLI 实测，目标列为开发验收要求。

| 输入 | 当前 | 修复目标 |
|---|---|---|
| depth-500.json | 3 案 | infeasible，开启区越界 300 mm |
| depth-799.json | 3 案 | infeasible，越界 1 mm |
| depth-800.json | 3 案 | feasible，保留 3 案，允许贴边 |
| gap-1.json | 3 案 | 单带模板无连接，拒绝排布，间隙 1 mm |
| gap-5000.json | 3 案 | 同上，间隙 5000 mm |

从仓库根目录运行，先把矩阵写成自动化断言，再修代码。

```sh
cargo build --locked -p palpa-cli
results=$(mktemp -d)
for site in docs/fixtures/plan-review/*.json docs/fixtures/plan-v12/*.json docs/fixtures/plan-v13/*.json; do
  echo "$site"
  target/debug/palpa plan --site "$site" --json "$results/$(basename "$site")"
done
target/debug/palpa plan all
cargo test --locked --workspace
```

### P0 · 开启区与通行连续性

1. 在 [lib.rs](../crates/palpa-plan/src/lib.rs) 的 precheck、opening_zone_hits、verify_candidate 分别检查必要条件、碰撞与实际包含。当前 room_leaf 自门槛向内延伸 door_mm，必须逐门核对四边。报告房间 ID、门段、要求、实测及缺口。篡改可行候选后绕过预检直接调用复核器，必须拒绝正式导出。
2. 在 [site.rs](../crates/palpa-plan/src/site.rs) 与 [corridor.rs](../crates/palpa-plan/src/corridor.rs) 核对 corridor[1] 与 south_y。正间隙缺连接几何时建议返回 unsupported 并标明两条边及间隙，避免宣称所有模板均无解。走廊侵入房间仍应拒绝。数值容差只处理浮点误差，不能吞掉 1 mm 反例。
3. 路径复核覆盖入口、走廊、门前接近区和实际门槛。加入接近段被挡、整体平移、零间隙及走廊重叠对照。直接构造 Band 也须阻断错误可行。CLI 与 MCP 导入、预检、求解和导出中，允许在最早阶段拒绝，后续阶段不得绕过。GUI 复用同一判定。

### P0 · 来源几何，先复现

静态审阅发现 [complete_draft](../crates/palpa-plan/src/site.rs) 合并 fill 时可能覆盖 band 已知字段。用合成矩形生成草案，在合法补齐参数外分别更改 x1、depth_mm。若仍能沿用原确认记录出案，限制补齐为缺失字段，同值重试保持幂等。显式改边界须产生新版本，保留原图引用并使旧确认失效。覆盖 GUI 从异形房间包围盒生成带的情况，禁止直接按已确认矩形交付。若已有保护，提交对应测试证据。

### P1 · 跨区对象和中断恢复

- [space.rs](../crates/palpa-plan/src/space.rs) 用一根中点在外但穿过选区的长墙作反例，与完全在外的墙对照。已知轮廓按几何相交判断，无法定位的重要对象保留 handle 与待确认原因。该风险尚待运行验证。
- [mcp.rs](../crates/palpa-cli/src/mcp.rs) 已复现提交后立即退出，再启动导出得到 JOB_RESULT_MISSING。用可控慢任务确保中断时仍在运行。重启后返回明确状态及重跑入口，显式重跑关联原 job，禁止静默替换。保留已完成第 2 案的原排名、摘要和复核证据，已取消任务不得复活。

### 交付标准

提交实现、回归断言、五例前后结果及 CLI/MCP 证据。复跑旧 11 例与 A–F，报告工作区统计和未覆盖范围。更新此处与 PRD 第 7 节。真实 Antara 宿主联调和人工标注盲测分别记录，不能从本地结果推断通过。

### 第五批验收记录（2026-12-28）

**结论**　P0 三项全部落地并有回归断言；P1 两项（跨区长墙判定、MCP 中断恢复语义）未做，留待下一批。工作区 190 项测试通过（规划 96），`cargo build --workspace` 0 warning。

**五例前后对照**（`palpa plan --site <fixture>`，原文件未改动）

| 输入 | 修复前 | 修复后 |
|---|---|---|
| depth-500 | feasible（3 案） | **infeasible** `DOOR_OPENING_OUT_OF_ROOM`，缺口 300 mm（required 800 / available 500） |
| depth-799 | feasible（3 案） | **infeasible** 同码，缺口 1 mm（799） |
| depth-800 | feasible（3 案） | **feasible，保留 3 案**（含等号，开启区贴远端墙） |
| gap-1 | feasible（3 案） | **unsupported** `CORRIDOR_NOT_CONNECTED`，间隙 1 mm（走廊边 -1 / 带边 0） |
| gap-5000 | feasible（3 案） | **unsupported** 同码，间隙 5000 mm |

**实现**

- **必要条件**（[lib.rs](../crates/palpa-plan/src/lib.rs) `precheck`）：`DOOR_OPENING_OUT_OF_ROOM` 在带宽/带长检查之后判定，门扇开启区进深 `door_mm` 不得超过房间进深，含等号；报告全部房间 ID、`door`、required/available/deficit 与 `leaf_depth_mm`/`room_depth_mm` 证据。`CORRIDOR_NOT_CONNECTED` 用 `1e-6` 只吸收浮点噪声，1 mm 间隙照报；走廊越过 `south_y` 时 `CORRIDOR_OVERLAPS_BAND`（解析器更早已拒，直构 `Band` 由 precheck 兜底）。
- **实际包含**（同文件 `verify_candidate`）：按候选几何逐门核对开启区是否落在房间矩形内（0.5 mm 容差），因此**绕过 precheck 的改动候选仍被拒**；测试 `a_tampered_candidate_is_refused_by_the_delivery_check` 用 800 深的可行候选 + 500 深的带直接调 `verify_for_delivery`，得到同码缺口 300 mm。
- **来源几何**（[site.rs](../crates/palpa-plan/src/site.rs) `complete_draft`）：`BOUNDARY_FIELDS = {x0, x1, south_y, depth_mm, window}` 在草案里已有非空值时不得被 `fill` 改写，返回 `DRAFT_BOUNDARY_CHANGED` 并提示从当前重建重新生成草案（旧确认随之失效）；同值重试（含 `1900` 与 `1900.0`）保持幂等，只补缺失字段的补齐照常通过。
- **GUI**（[main.rs](../crates/palpa-gui/src/main.rs) `plan_seed_from`）：只有轴对齐矩形（面积与包围盒误差 ≤0.1 %）能作为带；L 形房间直接拒绝并在页签提示「包围盒不等于真实边界」。测试 `a_non_rectangular_room_cannot_seed_a_band`。

**回归**　16 个 fixture 矩阵全对（review 5 / v12 6 / v13 5）；A–F 六例照旧；旧断言未改（含 door-2000 仍先报 `BAND_TOO_SHORT`，故新检查排在其后）。

**未覆盖**　P1：`space.rs` 以「中点在外、穿过选区的长墙」对照「完全在外的墙」仍未做（`RefusedObject` 目前只有一个代表点，需要补几何范围）；`mcp.rs` 提交后立即退出再导出得到 `JOB_RESULT_MISSING`，重启后的显式重跑关联语义未验证。真实 Antara 宿主与人工标注盲测仍各自待验收，不能由本地结果推断通过。

---

## 第三批

**交付目标**　修复不合格门被接受、临界走廊被拒绝两类误判。随后让 Agent 从空间草案生成合法任务，并跨会话取回同一份选案。保持既有 Site、CLI、8 个 CAD 工具和 9 个规划工具可用。无需客户图纸即可完成 T1–T3 的合成测试。不在本批扩展多层、异形排布或原生 DWG 写回。

### 先复现，再固定回归

从仓库根目录执行。先把六个 [Site 输入](fixtures/plan-v12/) 加到自动化测试，记录修复前失败的断言。旧五例与 PRD A–F 必须继续通过。

```sh
cargo build --locked -p palpa-cli
results=$(mktemp -d)
for site in docs/fixtures/plan-v12/*.json docs/fixtures/plan-review/*.json; do
  echo "$site"
  target/debug/palpa plan --site "$site" --json "$results/$(basename "$site")"
done
target/debug/palpa plan all
cargo test --locked --workspace
```

基准为 3100 × 1900 mm、两间房、100 mm 隔墙。六例均显式要求通行净宽 800 mm，单位与阈值仅用于项目测试。门案例走廊宽 1200 mm，走廊案例门宽 800 mm。

| 文件 | 本轮 CLI 实测 | 修复后必须满足 |
|---|---|---|
| door-2000.json | feasible，3 案 | infeasible。两扇门加隔墙至少 4100 mm，超过带长 1000 mm。 |
| door-600.json | feasible，3 案 | infeasible。净开口比要求少 200 mm。 |
| corridor-799.json | infeasible | 保持无解，给出 1 mm 缺口。 |
| corridor-800.json | infeasible | feasible。等宽直通，两门均可达。 |
| corridor-805.json | infeasible | feasible。5 mm 余量，两门均可达。 |
| corridor-815.json | feasible，3 案 | 保持可行，两门均可达。 |

### T1 · P0 门与复核

入口为 [site.rs](../crates/palpa-plan/src/site.rs) 的 parse_band、需求解析和 [lib.rs](../crates/palpa-plan/src/lib.rs) 的 precheck、pack、verify_candidate。单带模板按有效净开口处理 door_mm，旧输入未声明门边距时按 0 mm 兼容并注明来源。若引入门框或名义尺寸，必须区分净宽和安装宽。

- 预检用每间最大值 max(需求净宽, 门宽 + 两侧预留) 加隔墙求下界。锁定时逐间核对。尺寸为正但要求矛盾属于业务无解，返回规则、房间 ID、阈值、实测与差额。
- 逐案检查实际门段、墙端、固定障碍和模板开启区。独立检查器从几何重新计算。篡改门中心或门段、破坏净宽时必须拦截，禁止通过 JSON、SVG、DXF 或 MCP 将其标作已通过方案。
- 增加只淘汰部分排列的正反例，避免误把某个候选失败升级为全局无解。复核器与生成器矛盾时返回 validation_failed。

### T2 · P0 通行证明

检查 [CorridorField](../crates/palpa-plan/src/lib.rs)。800 mm 净宽对应 25 mm 网格，窄可行带可能没有格心。降低采样步长仍可能漏解。

- 对空直走廊用连续尺寸和入口、门连接段判定。等宽时允许零余量中心线。路径折线须能独立核验净空和端点。
- 对复杂障碍，网格找不到路径时用几何方法复核。无可靠证明时返回 unknown，保留精度、障碍 ID 和原因。贯穿障碍仍须证明阻断。
- 对六例重复平移坐标，覆盖非整格偏移和远坐标。保证状态、净宽及锁定几何不随网格原点变化。CLI、plan_validate 的可证明下界与 plan_solve 的最终结果不得互相矛盾。

### T3 · P1 草案到任务

[space.rs](../crates/palpa-plan/src/space.rs) 输出 corridor_y，Site 读取 corridor。指定 band.corridor 为标准字段，提供旧草案转换，双字段冲突明确拒绝。保留未完成草案禁排机制，提供显式完成步骤并验证 revision、禁区、待确认项及必填值。验收从真实生成的草案出发，只补缺项，无需手删 kind 或改键名，即可由 CLI 和 plan_import 读取同一任务。

两段北窗 [0,600]、[1000,1600] 的有效总长为 1200 mm，不能计成 1600 mm。重叠窗只计一次。单窗格式无法表达时保留分段证据并要求确认。将影响选区的 skipped 对象关联到 missing，无法定位的重要未知对象阻断正式求解。分别测试无关跳过项、选区内缺失墙和旧版本冲突。

### T4 · P1 Agent 交付

在 [mcp.rs](../crates/palpa-cli/src/mcp.rs) 为 9 个规划工具声明 outputSchema，并返回匹配的 structuredContent，兼容现有文本调用者。统一异步作业状态说明。持久化终态结果、几何摘要、原排名、规则与复核记录。跨进程恢复不得默默重算。旧存档缺结果时明确提示并提供显式重跑方式。

用限时求解任务选择第 2 案，重启后直接查询、导出。对比原 job、revision、候选身份、几何摘要及 DXF 关键点。导出包即使仅含一案也须能追溯原排名。补测权限、取消和跨项目隔离。Antara 宿主不可用时单列未验收项。

### 第三批交付要求

T1、T2 为发布阻断项。按任务提交实现、自动化测试、六例前后状态和证据、全工作区结果及遗留限制。更新 PRD 第 7 节和本交接单。历史通过记录不替代本轮复验，禁止改动原输入来消除失败。

### 第三批验收记录（2026-12-27）

**结论**　T1、T2 发布阻断项已修复并有前后对照；T3 草案→任务链路、T4 Agent 交付已实现。Antara 宿主仍不可用，联调列未验收。原输入未改动，证据在 `out/batch3/fixtures/`（每例 `.json` + `.log`）。

**六例前后状态**（`palpa plan --site … --json out/batch3/fixtures/<name>.json`）

| 文件 | 修复前 | 修复后实测 | 关键证据 |
|---|---|---|---|
| door-2000.json | feasible，3 案 | **infeasible** | `BAND_TOO_SHORT` required 4100 / available 3100 / deficit 1000 mm；每间 `required_mm=2000`（2000+2000+100 隔墙） |
| door-600.json | feasible，3 案 | **infeasible** | `DOOR_TOO_NARROW` required 800 / available 600 / deficit 200 mm；refs A,B；`rule=DOOR_TOO_NARROW` |
| corridor-799.json | infeasible | **infeasible**（1 mm 缺口） | `CORRIDOR_TOO_NARROW` required 800 / available 799 / deficit 1 mm；refs corridor |
| corridor-800.json | infeasible | **feasible** 3 案 | 等宽零余量中心线 y=-400；两门路径折线经独立 `verify_path` 核验 |
| corridor-805.json | infeasible | **feasible** 3 案 | 5 mm 余量；路径独立核验通过 |
| corridor-815.json | feasible 3 案 | **feasible** 3 案 | 3 案宽度 1200/1800、1300/1700、1400/1600，门 600/2200 等，与基线一致 |

旧五例（`plan-review/`）状态不变：baseline/lock-ab/lock-ba/tiny feasible（3/1/1/3 案），column unsupported（0.60 m²，refs column）。`palpa plan all` 仍 A/B 3 案、C `BAND_TOO_SHORT`、D 锁冲突 + 恢复、E `CORRIDOR_BLOCKED`、F `unknown`（1/6，budget）。六例与旧例均写入 `docs/plan-v12`（新增回归测试 `v12_door_and_corridor_fixtures_match_the_acceptance_table`）与 `plan-review` 现有测试。

**T1 门与复核**
- `Demand.door_mm` 明确为有效净开口；新增 `program.door_margin_mm`（每侧预留，缺省 0，`Site.door_margin_defaulted` + CLI `check door_margin_default`/manifest loss/`outcome_json.demand.door_basis=effective_clear_opening` 显式回报）。每间下界 `max(min_width, door_mm + 2×margin)`，`precheck` 用于 `plan_validate` 下界与 `solve`，并逐间核对锁宽（`LOCK_CONFLICT` 阈值同步为有效宽度）。
- `precheck` 返回业务无解：`DOOR_TOO_NARROW`（门净开口 < clearance_mm）、`CORRIDOR_TOO_NARROW`（走廊高度 < clearance_mm，含等号边界）、`BAND_TOO_SHORT`（证据含每间 `required_mm`、阈值/实测/缺口）；均带规则名、房间/对象 ID、阈值、实测、差额。
- 独立复核 `verify_candidate`（公开 `verify_plan_candidate` / `verify_for_delivery`）：重算净宽、门段 + 两侧预留是否落在可用墙段（`DOOR_SEGMENT_OUTSIDE_ROOM`）、门净宽（`DOOR_TOO_NARROW`）、模板开启区与固定障碍（`DOOR_OPENING_BLOCKED`，房内门扇区 `door segment × door_mm` + 走廊接近区 `door segment × clearance`）、路径折线独立核验（`DOOR_PATH_MISSING/INVALID`、长度不一致）、可达性/面积/锁/闭合；任一候选复核失败返回 `validation_failed`，不降级为无解。MCP `plan_export` 写文件前对导出候选再次 `verify_for_delivery`，失败报 `VALIDATION_FAILED` 且不落盘；JSON/SVG/DXF 均只从复核通过候选生成。
- 测试：`door_clear_opening_must_cover_the_passage_width`、`door_2000_needs_door_plus_partition_and_reports_deficit`、`door_margin_is_separate_from_clear_opening_and_adds_to_room_width`、`verifier_catches_tampered_door_center_segment_and_path`、`verifier_rejects_obstacle_in_swing_zone_and_never_marks_it_passed`、`verifier_and_generator_disagreement_is_validation_failed`、`only_the_failing_allocations_are_eliminated_not_the_whole_search`、`v12_*`、`old_inputs_default_door_margin_to_zero_and_report_it`。

**T2 通行证明**
- `CorridorField` 改为**精确轴对齐板分解**（`crates/palpa-plan/src/corridor.rs`）：走廊两侧各内缩 clearance/2，障碍膨胀 clearance/2，按所有 x 边界切片求闭自由 y 区间并 BFS；边界允许（净宽 `>=` 含等号），等宽走廊保留零余量中心线；不再依赖格心采样与网格原点。入口取 `(entry_x, 走廊中线)`，门连接点 `(door_x, cy1 - clearance/2)`；折线逐段由 `verify_path` 独立核验端点与净空（障碍开矩形、线段进入检测）。
- 状态语义：`Reachable` 附路径与长度；`Blocked` 附 blocker（`corridor-width`/障碍 ID）；证据不足（>512 障碍、>2048 切片、路径核验失败、非有限数）返回 `Unknown{reason:"corridor_unproven", detail:{precision_mm, obstacle_ids, …}}` 且不生成无解证明。贯穿/错位障碍仍证明阻断（E、窄缝、入口被占、错位组合测试保持）。
- 平移不变性：`translation_does_not_change_status_widths_or_locked_geometry` 对 6 例 + baseline + lock-ab 施加 `(0,0)/(0.37,-0.41)/(13.5,7.25)/(1.3e7,-3.3e5)` 偏移，状态、净宽、相对门/墙几何逐项一致。临界等宽 800 间隙测试 `clearance_lower_bound_is_inclusive_exactly_eight_hundred`（800 过、799 阻断）。
- 一致性：`plan_validate.lower_bound` 改用有效居宽下界，与 `precheck`/`solve` 同源。

**T3 草案到任务**
- `space::draft_site_with_refusals`（`draft_site` 兼容旧调用）：band 标准字段改为 `corridor`（不再输出 `corridor_y`）；`RefusedObject`（handle/class/reason/detail/impact/at）按选区外扩 600 mm 分类——选区内或无法定位的对象以 `blocking:true, kind: skipped_region/skipped_unlocatable, refs:[handle…]` 写入 `missing` 并使草案 `status=blocked`；无关对象写入 `skipped.ignored` 仅作透明记录。`Skipped.at` 取锚点（洞口插入点/墙中线中点），取不到即无法定位而阻断。
- 多窗：北窗逐樘取段 → `normalize_windows` 并集合并（重叠只计一次）；单段输出 `[a,b]`；多段不连续输出分段列表 `[[a,b],…]` + `window_evidence{segments, effective_total_mm}` + `missing` 中 `confirm:true` 待确认项（[0,600]+[1000,1600] 有效总长 1200，非 1600）。`Band.window` 改为并集分段 `Vec<(f64,f64)>`，`window_mm` 为与并集交集；SVG/DXF/JSON 均多段绘制。
- 显式完成：`site::complete_draft(draft_text, fill, expect_revision)` + CLI `palpa draft complete --draft … --fill … --out … [--expect-revision]`；`palpa draft convert` 把旧 `band.corridor_y` 草案转标准 `band.corridor`，双字段冲突返回 `DRAFT_CORRIDOR_CONFLICT`，Site 解析拒绝单旧字段。补齐只接受 `title/band/program/locks/search/confirm`，校验 revision（`REVISION_CONFLICT`）、`status=blocked`/阻断项（`DRAFT_BLOCKED`）、`confirm:true` 项（`CONFIRM_REQUIRED`）、必填缺失（`DRAFT_INCOMPLETE`）；产出规范 Site JSON（无 `kind/missing` 残留），继续保留未完成草案禁排（`Site::from_json` 直接喂草案仍拒绝）。
- 验收：`completed_draft_is_one_task_for_cli_and_plan_import`（合成真实重建房间 → 生成草案 → 只补缺项 → CLI `palpa plan --site` 与 MCP `plan_import`+`plan_analyze` 读同一文件，同为首案顺序/3 案/可行）；`end_to_end.rs` 改用 `palpa draft complete`。旧版本冲突测试：`a_site_draft_refuses_a_stale_revision`、`legacy_draft_is_converted_and_completion_needs_only_missing_fields`、`completion_requires_confirmations_and_refuses_blocked_drafts`、`two_disjoint_north_windows_*`、`overlapping_north_windows_are_counted_once`、`unrelated_skipped_objects_do_not_block_the_draft`、`a_missing_wall_in_the_selection_is_linked_to_missing_and_blocks_solving`、`an_unlocatable_refused_object_blocks_the_draft`。

**T4 Agent 交付**
- 9 个 `plan_*` 工具声明 `outputSchema`（`required` + `properties`，`kind.const` 锁定）；stdio `tools/call` 对 plan 工具同时返回旧 `content[0].text` 与匹配的 `structuredContent`（同值），`cad_*` 8 个工具保持原样。集成测试 `plan_tools_return_text_and_schema_matching_structured_content` 用真实 stdio 进程验证 `initialize → tools/list → plan_import → plan_inspect`。统一状态词典 `job_status_guide` 随 solve/job 返回（running/cancelling/cancelled/feasible/infeasible/unsupported/validation_failed/unknown/needs_rerun）。
- 持久化：`palpa_plan::outcome_to_storage/from_storage` 无损存储 Outcome（含全精度几何、路径、issue）；job 记录落盘 `result{outcome, record}`，`record` 含 `geometry_digest`、`original_ranking`（rank/candidate_id/order/geometry）、`rules`（门/净宽/通行的规则集）、`verification`（`verify_for_delivery` 复核记录）。新进程加载只恢复记录，**不重算**；缺 `result` 的旧存档/中断作业标 `needs_rerun`，`plan_job` 给 `JOB_RESULT_MISSING` 提示与 `rerun` 参数，`plan_export` 拒绝（不偷偷算），`plan_solve {rerun:true}` 生成独立新 job（新 id、`parent_job_id`、`run_index`）。
- 交付追溯：`plan_export`（及 `plan.json`、`manifest.json`）始终携带 `selection{job_id,revision,candidate,candidate_id,original_rank,original_order,original_total,original_ranking}` 与 `result_record`，仅导出第 2 案也能回溯原排名；导出前再次独立复核，失败 `VALIDATION_FAILED`。
- 测试 `persisted_job_restores_selection_and_traces_original_ranking`：限时 job（`time_limit_ms=5000`）3 案 → 选第 2 案导出 → 重启加载后 `plan_job`/`plan_export #2` 直接可用，对比 job/revision/candidate_id/几何摘要/DXF（实体数 + 字节摘要）完全一致；跨项目 `PROJECT_MISMATCH`、viewer 轮询可但导出/重跑 `PERMISSION_DENIED`；删 `result` 模拟旧存档 → `needs_rerun`、导出 `JOB_RESULT_MISSING`、`rerun:true` 得新 job 且旧档案保持 `needs_rerun`。原有取消/角色/ACL/token/跨进程测试继续通过。

**工作区测试**　`cargo test --locked --workspace` → **149 passed, 0 failed**（规划 87，CLI 单元 30，`end_to_end` 1，`mcp_structured` 3，其余 dwg/codec/cad/core/schema 28）。`cargo build --locked -p palpa-cli` 通过。

**遗留限制**
- Antara 宿主不可用：`plan_*` 对 Antara 侧的联调、资源引用恢复与项目权限仍为**未验收项**（本批只测本地 MCP 与 CLI）。
- 开启方向未建模：开启区是模板几何（门扇区 + 走廊接近区），不代表真实门扇摆动；方向未知时未检项。房内柱洞仍 `unsupported`；多层/异形/原生 DWG 写回不在本批。
- 通行证明仅轴对齐矩形；超过 512 个走廊障碍或 2048 个切片/路径核验失败时返回 `unknown (corridor_unproven)` 并保留精度与障碍 ID，需人工复核；监控/时间限制下候选取舍与 `time_limit_ms` 结果依赖实际耗时。
- `--store` 仍是单写者本地目录（atomic rename，无跨进程锁）；`rerun` 的新 job id 含纳秒时间戳，不承诺可复现的 id，只保证进行记录唯一与内容几何摘要可复现。
- `door_margin_mm` 是每侧预留的模板参数，不是门框构造做法；旧输入缺省 0 并在 check/manifest/outcome 中回报。
- DXF 读回核对的是实体数；独立读图器 ≤1 mm 的逐点校验只在合成图 `end_to_end` 上自动化，真实底图仍需人工/独立读图器复核。

### Antara 回复处理（2026-12-27）

Antara 侧独立 Node stdio 客户端实测回执见 [ANTARA-ACCEPTANCE-REPLY.md](ANTARA-ACCEPTANCE-REPLY.md)，处理与复测见 [ANTARA-ACCEPTANCE-RESOLUTION.md](ANTARA-ACCEPTANCE-RESOLUTION.md)。4 项发现全部在 Palpa 侧修复：

- 清单启动命令：`--principal` 与 `--auth` 可并存（`--auth` 解析的主体优先，`--principal` 被忽略）；清单与帮助文本已改。
- B7/C3 口径：`PlanStore` 增加项目级 head（`heads.json` 持久化，旧 store 以最新会话文件兜底）。`plan_patch` 的 `base_revision` 非当前 head 时返回 `REVISION_CONFLICT` 并附当前版本；`dry_run` 同；同 `request_id` 同内容重试仍先返回原结果；`plan_import` 设 head；被拒的过期 patch 不产生新会话（不再分支）。
- `plan_export.files`：`outputSchema` 给出元素 `{path, role, bytes, sha256}`（required + properties）。
- 交付包路径脱敏：`plan_export` 的 `files[].path` 改为相对 `dir`（`plan.json` 等），`verification[].path` 为 `plan.dxf`，`plan.json`/`manifest.json` 的 `source` 只保留 basename（`inline` 原样），并写 `path_scope{"files":"relative_to_export_dir","source":"basename"}`；CLI `palpa plan --manifest` 同步（`files[].path` 相对 manifest 目录、`source.site/space` 取 basename、`path_scope.files="relative_to_manifest_dir"`）。响应顶层 `dir` 仍是绝对路径（定位用）。

新增测试：`plan_patch_from_a_stale_base_is_a_revision_conflict_with_the_current_head`、`stale_request_retry_still_returns_its_original_result`、`project_head_survives_a_store_reload_and_still_rejects_stale_bases`、`auth_principal_coexists_with_principal_flag_and_stale_patch_conflicts`（真实 `palpa mcp` stdio）；导出路径断言并入既有 export 与 `end_to_end` 测试。Antara 的 A1–A6 首期本地契约已接受；真实 Antara 宿主（项目资源服务、外部身份、审批后端、作业系统）联调仍**未验收**，B5/B6/B9/B12 与 C1–C5 也未由 Antara 侧复验。

---

## 第一、二批历史记录

## 目标和边界

让 Agent 能区分可信候选、已证明无解和证据不足。保持现有单矩形带、南侧固定走廊、满深房间、CLI 与只读 CAD 工具兼容。先解决已知误判，再连接空间模型和规划接口。多层、自由形房间、GUI 重构和原生 DWG 写回留给独立任务。

现有 [space](../crates/palpa-plan/src/space.rs) 负责围合和补丁，[site](../crates/palpa-plan/src/site.rs) 解析显式输入，[求解器](../crates/palpa-plan/src/lib.rs) 排列房间，[CLI](../crates/palpa-cli/src/main.rs) 串接比较、出图及清单。真实图纸演示仍需人工填写带、走廊、入口和需求。以下五份合成数据只验证规划环节。

## 第一批 · 先写失败测试，再修复

在仓库根目录执行。依赖已缓存时可加 --offline。输出写入临时目录，不覆盖 out 内既有证据。

```sh
cargo build --locked -p palpa-cli
cargo test --locked --workspace
target/debug/palpa plan all
results=$(mktemp -d)
for site in docs/fixtures/plan-review/*.json; do
  echo "$site"
  target/debug/palpa plan --site "$site" --json "$results/$(basename "$site")"
done
```

基准带 3100 × 1900 mm，走廊宽 1200 mm，两间房，隔墙厚 100 mm。下表描述修复前的行为。将 [JSON 样例](fixtures/plan-review/) 纳入自动化回归，断言状态、几何、引用和面积，不能只断言进程成功。

| 文件 | 当前结果 | 验收条件 |
|---|---|---|
| baseline.json | 3 案，净面积 5.70 m² | 保持可行。5.70 净区 + 0.19 墙带 = 5.89 m²。 |
| column.json | 加柱后仍为 3 案、5.70 m² | 固定占用 0.60 m² 只扣一次。若允许房内柱洞，净面积合计 5.10 m² 并复核净宽和碰撞。若模板无法表达柱洞，返回 unsupported 和障碍 ID，不得原样通过。 |
| tiny.json | 10 × 10 mm 边缘障碍引发 CORRIDOR_BLOCKED | 对 800 mm 通行宽度，剩余 1190 mm 可绕过，入口到两门均可达。PRD E 的贯穿障碍仍须阻断。 |
| lock-ab.json / lock-ba.json | 同一任务仅交换数组顺序，分别 unknown / feasible | 均可行。B 固定于 x=[0,1200]，A 位于 [1300,3100]。按 ID 比较几何一致。 |

### R1 固定占用与独立复核

在 pack 前建立局部坐标下的固定占用并集。跨带障碍分别裁剪到带和走廊。独立检查器只读 Site、规则及候选的实际几何，重新核算边界、重叠、墙、门、锁和面积平衡。禁止直接使用候选自报的面积、可达性或评分作为通过依据。添加重叠障碍、贴边、门被柱挡和人为篡改候选测试。全部候选复核失败时返回 validation_failed 并附对象和冲突位置，不能据此推断无解。

### R2 通行判定

替换 reach 中把所有相交障碍投影成全宽阻断的逻辑。将通行宽度与门宽分开建模，记录取值与来源。上述 800 mm 是回归参数，不是规范值。旧输入若需默认值须显式回报。入口和门在边界时定义向内连接点，检查连接段。用二维自由空间和净宽校验路径，返回折线或阻断证据。补测窄缝、入口被占、多个错位障碍组合封堵。搜索超时返回 unknown。

### R3 实例锁与去重

检查 kind_orders、layout_space 和 same_scheme。先保留锁、净宽、偏好等不同的实例，再对等价排列去重。相同类型不同要求不能合并。将排列生成也计入搜索预算，避免预算检查之前穷举全部顺序。补测同类不同净宽、不同临窗偏好、重复冲突锁及输入乱序。保留原 A–F、等价换号去重和小规模穷举对照。

### R4 读图可信度

代码审阅发现 [load_doc / space_input](../crates/palpa-cli/src/mcp.rs) 可保留回环失败字段，进入空间重建前缺 verified 过滤，缺失 kind 会默认成 0。此项为静态发现，尚无真实图误判统计。用合成对象测试未验证墙、未知洞口类型、缺失旋转角和正常门窗。保留原始对象供查询，报告 handle、原因及影响范围。禁止静默丢弃或据此推断通行。涉及关键未知边界时要求确认。回环成功仍需独立几何参照。

## 第一批验收记录（2026-12-27）

### 命令与结果

```sh
cargo build --locked -p palpa-cli           # 通过
cargo test --locked --workspace             # 91 passed, 0 failed；其中规划模块 54
cargo test --locked -p palpa-cli mcp::tests # 6 passed（R4 合成对象）
target/debug/palpa plan all                 # A/B 各 3 案；C/D/E infeasible；F unknown 1/6
```

五份 fixture 按交接单的循环逐份运行，JSON 写入临时目录，不覆盖 `out/` 内既有证据。

| 文件 | 修复前 | 修复后实测 |
|---|---|---|
| baseline.json | 3 案，净 5.70 m² | feasible 3 案；净 5.70 + 隔墙 0.19 = 5.89 m²；A [0,1200] 2.28 m²，B [1300,3100] 3.42 m²；两门可达，路径折线 350 / 1950 mm |
| column.json | 加柱后仍 3 案、5.70 m²（柱被忽略） | unsupported；`UNSUPPORTED_BAND_OBSTACLE`，refs `["column"]`，带内重叠 0.60 m²；无候选 |
| tiny.json | 10×10 mm 边缘障碍误报 `CORRIDOR_BLOCKED` | feasible 3 案，几何同 baseline；入口到两门均可达并返回路径；PRD E 的贯穿障碍仍 `CORRIDOR_BLOCKED` |
| lock-ab.json | `unknown`（`no_layout`） | feasible 1 案；B [0,1200] 2.28 m²，A [1300,3100] 3.42 m²；B@600、A@2200 门均可达 |
| lock-ba.json | feasible | feasible 1 案；与 lock-ab 按 ID 逐位一致（B [0,1200]，A [1300,3100]） |

`--manifest` / `--diff` 在 baseline 上复跑：manifest 记录 5 个文件、3 个候选；diff 生成 3 对比较；文件摘要与 `shasum -a 256` 一致。

### R1 固定占用与独立复核

- 排布前先检查带内固定占用：按带裁剪后报告 `UNSUPPORTED_BAND_OBSTACLE` 与 `refs`、`overlap_area_m2`，不把柱当作不存在的面积。测试：`a_band_obstacle_is_unsupported_not_ignored`、`overlapping_band_obstacles_are_clipped_and_all_reported`、`a_band_obstacle_flush_with_the_edge_is_occupied`。
- 走廊侧只处理实际门位：`a_column_in_front_of_a_door_blocks_that_door_only` 证明柱只挡住对应门，并在 `blocked_doors` 中给出 `blocked_by`，而不是整条走廊全宽阻断。
- 重叠与裁剪：带内障碍按带裁剪后逐个报 ID，不进入面积扣减（因此不会重复扣）；走廊侧二维场按矩形并集判定，重叠障碍不会重复计数。
- `verify_candidate` 只读 Site、规则和候选实际几何，重算房间链、净宽、锁、面积、门位、可达性、带闭合、面积平衡与效率；不使用候选自报值。`verifier_rejects_tampered_candidates` 覆盖人为篡改；任一候选复核失败即整体返回 `validation_failed`，不据此推断无解。
- 边界：本模板不能表达房内柱洞，因此带内柱返回 `unsupported`，不会伪造 5.10 m² 的净面积；柱洞模板留给后续独立任务。

### R2 通行判定

- 用 `CorridorField` 的二维自由格替换“障碍投影成全宽阻断”：格心距障碍和走廊边缘至少半个净宽，入口洪泛，门在边界时使用向内连接点；返回折线、长度和 `blocked_by`。通行宽度 `Band.clearance_mm` 与门宽 `Demand.door_mm` 分开记录。
- 800 mm 是 fixture 回归参数；site 未声明时默认 800 并在 CLI `check` 与 manifest 损失清单中显式回报（五份 fixture 均 `clearance_default: reported`）。
- 补测：`a_narrow_gap_is_not_a_passage_until_it_is_wide_enough`（700 mm 窄缝阻断，1000 mm 留有 200 mm 自由带后放行）、`an_obstacle_over_the_entry_leaves_no_passage`（入口被占）、`staggered_obstacles_can_block_together`（两个单独可绕的错位障碍组合封堵）、`a_column_in_front_of_a_door_blocks_that_door_only`。
- `Search.time_limit_ms` 可选；超时返回 `unknown` / `reason: "timeout"`，预算用尽返回 `unknown` / `"budget"`，都不生成无解证明。测试：`a_wall_clock_limit_returns_unknown_not_a_proof`、`case_f_budget_returns_unknown_without_a_proof`。
- 边界：默认不设墙钟上限，只受 `max_layouts` 约束；不允许借道房间；入口未声明仍报 `ENTRY_UNKNOWN`，不猜测。

### R3 实例锁与去重

- 排列改为完整实例排列；`requirement_key` 包含类型、最小净宽、临窗偏好和锁区间，只有这些完全相同的标签互换才按等价去重。同类不同净宽、不同临窗偏好均保留。测试：`same_kind_rooms_with_different_widths_are_not_merged`、`same_kind_rooms_with_different_window_preferences_are_not_merged`、`same_kind_swaps_are_not_new_candidates`。
- 重复冲突锁不再静默取第一个：`duplicate_conflicting_locks_are_refused` 返回 `LOCK_CONFLICT` 并列出两个区间；完全相同的重复锁视为同一把。
- 排列改为惰性生成：每产出一个顺序先检查预算/超时，`total` 用 `n! × 每序分配数` 直接计算，不再先物化全部顺序；分配逐个计入 `explored`。F 仍为 1/6，需求不被删减。lock-ab / lock-ba 的输入乱序由 fixture 测试覆盖。
- 边界：锁仍是矩形轮廓 + 门位，不支持关系锁；同类型不同要求的实例在完整排列中各自保留。

### R4 读图可信度

- `space_input` 在重建前调用 `select_space_objects`：墙必须 `verified` 且有可解码轴线；洞口必须 `verified` 且 `insert_x/insert_y`、`width > 0`、`rotation`、`kind ∈ {0,1}` 齐全。缺失 `kind` 不再默认成门。
- 被拒绝对象进入 `skipped`，字段为 `handle / class / reason / detail / impact`；CLI 逐条打印并提示“未知墙/洞边界需先确认（`--patch manual_faces / confirms`）”，JSON 同步输出 `skipped[]`。原始对象仍由 `cad_list` / `cad_get` / `cad_query` 返回，并带 `verified` 标志，过滤只发生在空间重建入口。
- 合成测试：`unverified_wall_never_enters_the_space_graph`、`verified_wall_without_an_axis_is_reported`、`opening_kind_is_never_defaulted_to_door`（缺失 kind 与 kind=2）、`opening_without_rotation_or_width_is_not_guessed`、`unverified_opening_is_skipped`、`normal_door_and_window_are_kept`。
- 真实样例 `out/handoff/kit/01-T1.dwg` 复跑：146 道墙 / 40 个洞口 / 0 个 skipped，说明的是该图解码覆盖，不是几何正确性证明。
- 真实图审计（2026-12-27，`palpa space --json` 的 `audit` 字段）：8 个样例 DWG 共接受 292 道墙、80 个洞口、66 个房间；868 个对象全部以 `UNVERIFIED` 被拒，没有静默进入空间图。`t1-src` 与 `01-T1` 各 146 墙 / 40 洞口 / 33 房间 / 0 skipped；`space-base/ctl/mod/src` 各 124 个 `UNVERIFIED`；`t1-v9` 与 `PALPA-WIN/sample` 各 186 个 `UNVERIFIED`。这些图在补 schema/解码前不会产生房间，属于读图阻断而非几何误判。
- 边界：`verified` 只代表回环成功，不代表几何正确；空间多边形仍需已知面积用例和规划独立复核作参照。已有解码覆盖审计，但尚无带标注真值的误判率；关键未知边界要求人工确认，不据此推断通行。

### 尚未覆盖 / 下一批

- 第二批未开始：Space → Site 草案、Antara `plan_*` MCP 工具、DXF 关键点 ≤1 mm 的端到端记录。
- 本目录不是 git 仓库，无法按“每批独立提交”落 commit；本批变更保留在工作区。
- 仍需补：真实底图的 R4 误判统计、房内柱洞模板、可选墙钟超时的默认策略、关系锁。

## 第二批 · 打通空间与工具

1. **Space → Site**。从指定 revision 和房间 ID 生成 Site 草案。继承来源、坐标变换、禁区和已确认边界。走廊、入口、窗段和需求缺失时列出待补字段。不得把房间包围盒当作真实可排区域。用改动前后的快照验证旧版本被拒绝。
2. **Antara MCP**。按 PRD 第 5 节复用 CLI 用例。先开放 import、inspect、validate、analyze，再接 patch、solve、job、compare、export，工具名均加 plan_。验收包括 tools/list、结构化输入输出、同键重试、版本冲突、取消、项目隔离及新会话恢复。已有 8 个 cad_* 工具保持兼容。
3. **端到端**。授权底图或可分发合成图 → 空间修正 → 生成 Site → 锁定重排 → 独立复核 → 比较 → 导出。用独立读图器验证 DXF 关键点误差 ≤1 mm。若缺真实底图或 Antara 宿主，单列未验证步骤，不能以模拟通过替代联调。

### 第二批进度（2026-12-27）

**Space → Site 草案**

- `palpa space <dwg> --draft-site room#N --draft-out draft.json [--expect-revision sha]`。
- 只有房间多边形是轴对齐矩形时才生成 band：用归一化鞋带面积与包围盒面积比较（10 mm² 容差），并检查每个顶点落在包围盒边上；L 形、斜边、缺口返回 `band: null`，`missing.band` 写明原因，不用 bbox 代替真实可排区域。
- 继承 `source.space/revision/room`、面积/周长/名称/`confirmed`/`excluded`、identity 坐标与 patch 的 `exclusion_zones`；北边窗可推导为 `band.window` 并标注“需确认”，非北边窗只列缺失。
- 不推断：`band.corridor_y`、`band.entry_x`、`program.rooms/partition_mm/door_mm/step_mm` 全部进入 `missing`；`band.clearance_mm` 可选并说明默认 800 mm。
- `--expect-revision` 不匹配返回 `REVISION_CONFLICT`。草案带 `kind: palpa-site-draft`，直接喂给 `palpa plan --site` 会被拒绝并列出 required 字段。
- 真实样例 `out/handoff/kit/01-T1.dwg`：room#10 生成 1700 × 1900 band、8 个 missing；patch 的 confirm + set_entry 继承 `room_confirmed`/名称/入口说明；exclude 使 `status=blocked` 并继承 `z1` 禁区。
- 测试：space 草案 6 项 + site 拒绝草案 1 项。

**plan_* MCP（9 个工具）**

- `tools/list` 共 17 个：原 8 个 `cad_*` 不变，新增 `plan_import` / `plan_inspect` / `plan_validate` / `plan_analyze` / `plan_patch` / `plan_solve` / `plan_job` / `plan_compare` / `plan_export`。
- revision 为 Site 内容摘要 `sha256("palpa-site-v1\n" + text)`；同内容重复导入返回 `unchanged`；`revision` 参数不符返回 `REVISION_CONFLICT`；未知 revision 返回 `REVISION_NOT_FOUND`。
- `plan_validate` 与求解器共用 `precheck`（锁冲突、重复冲突锁、带内障碍、带长下界），不再各写一套；`plan_analyze` 复用 `outcome_json`，输出 status/candidates/issues/progress。
- `plan_patch` 只接受 `set` 操作，路径限制在 `title`、`band.*`、`program.*`、`locks`、`search.*`；`dry_run` 校验但不存 revision，实际补丁产生新的内容 revision。`request_id` 做同键幂等，同键异内容返回 `REQUEST_CONFLICT`。
- `plan_solve` 以 revision + 候选上限 + search 生成确定性 `job_id`，在后台线程求解并立即返回 running；`k` 限制 1–3。`plan_job` 轮询终态、候选、问题与进度；`cancel` 设置取消标志，求解器在下一个布局检查点停止并返回 `unknown/cancelled`；已完成作业的 cancel 保留结果和诊断。
- `plan_compare` 取基线 job 与每个候选 job 的第一个可行候选，复用 `palpa_plan::diff` 输出逐房间差异；无可行候选或作业未完成时列为 `incompatible`。
- `plan_export` 输出 `plan.json/svg/csv/dxf` 与 `manifest.json`，每个文件带 sha256；DXF 写出后立即用 `palpa-cad` 读回核对实体数。`candidate` 可按 1-based 排名只导出单案，选案记录写入返回值。
- 项目隔离：所有 `plan_*` 接受可选 `project`（默认 `default`）；session 以 `project + revision` 为键，job 归属项目，跨项目访问返回 `PROJECT_MISMATCH`。
- 本地角色门：`palpa mcp --role viewer|planner|admin`（默认 planner）。viewer 可 import/inspect/validate/analyze/compare 与轮询 job，但 patch、solve、export、cancel 返回 `PERMISSION_DENIED`；planner/admin 拥有完整计划权限。
- 按项目授权：`--principal <name> --acl acl.json`，ACL 形如 `{"alice": {"alpha": "planner", "beta": "viewer"}}`。ACL 存在时，未列出的项目自动降为 viewer；未知角色报 `ROLE_INVALID`。stdio 实测 alice 在 alpha 可 solve、beta 被拒；bob 在 alpha 被拒。
- 本地 token 认证：`--auth auth.json --token <token>`（或 `PALPA_MCP_TOKEN`），auth 形如 `{"tokens": {"secret": "alice"}}`；token 解析出的 principal 再参与 ACL。缺失/错误 token 在启动时分别报 `AUTH_REQUIRED` / `AUTH_INVALID`。stdio 实测 secret → alice 可 import，wrong 启动失败。
- store 写入改为临时文件 + rename，避免并发读看到半个 JSON；仍是单写者语义，没有跨进程锁。
- 新会话恢复：`palpa mcp --store <dir>` 把 session 的 Site 文本和 job 请求写入本地目录；新进程启动时加载并重算 job，取消状态保留。两个独立 stdio 进程实测：进程 1 import/solve，进程 2 直接 `plan_job` 得到 feasible 并成功 export。
- stdio 实测：initialize → tools/list(17) → import baseline → patch dry_run/real → solve 两个 revision → job 轮询/取消 → compare 1 对 → export 4 个文件 + manifest；跨项目 job 访问被拒绝；大搜索作业 cancel 后从 running → cancelling → cancelled，候选为空且 progress 带 `reason: cancelled`。
- 测试 16 项（含幂等、未知路径、零 k、未知 job、导出读回、项目隔离、跨进程恢复、取消求解器、角色门、ACL、token）。

**DXF 端到端**

- [end_to_end.rs](../crates/palpa-cli/tests/end_to_end.rs)：合成墙体重建 → `draft_site` → 补齐 corridor/entry/program/lock → 真实 `palpa plan` 产出 JSON / DXF / diff / manifest → 独立 ASCII DXF 解析器（只按 group code 读 LINE，不经过 palpa-cad）验证 3 个候选面板、每间房四边与门铰链点，容差 0.5 mm；diff 3 对，manifest 每个文件 64 位 sha256。
- 覆盖 Space → Site 草案 → 锁定重排 → 独立复核后的 feasible → 比较 → 导出。自动化链路从合成墙体开始（仓库不能生成合成 DWG）；真实 DWG 的 Space 段仍用 `out/handoff/kit/01-T1.dwg` 单独验证。

**尚未覆盖**

- 有本地 token 认证、角色门与 JSON ACL，但没有外部身份提供方、会话令牌轮换/撤销、多用户并发锁；`--store` 为本地目录。
- Space → Site 只支持单房间、矩形；program、corridor、entry 仍需人工填写。
- Antara 宿主不可用，未做联调。
- 工作区 115 项测试通过（规划 62）。

## 交付清单

每批独立提交代码、回归用例、测试命令和结果、已知限制及 PRD 进度。第一批需附五份输入的修复前后对照与 R4 证据，第二批需附工具契约及一次可重放的端到端记录。禁止修改预期值来迁就旧结果。无需提交 target、真实客户图纸和本机逆向产物。
