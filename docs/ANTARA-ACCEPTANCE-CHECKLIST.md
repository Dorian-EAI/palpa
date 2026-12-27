# Antara 联调待验收清单

> 来源：Palpa v1.2 第三批（2026-12-27，含 Antara 回复后的修订，见 [处理记录](ANTARA-ACCEPTANCE-RESOLUTION.md)）。本地 CLI + MCP 已 149 项测试通过；**A/C 组宿主侧是唯一未验收项**，需要 Antara 宿主配合。其余为已知限制，供排期参考，不要和联调混在一起。
>
> 启动方式（stdio MCP）：

```sh
PALPA_MCP_TOKEN=<token> target/debug/palpa mcp \
  --store <项目存储目录> \
  --role planner \
  --acl <acl.json> \
  --auth <tokens.json>
```

主体由 `--auth` 从 token 解析；`--principal` 只在没有 `--auth` 时作为本地断言。两者同时传时 `--auth` 优先、`--principal` 被忽略（不报错）。

---

## A. 宿主侧必须先定的契约（阻塞联调，需 Antara 回答）

| # | 待确认项 | 现状（Palpa 侧） | 需要 Antara 给出 |
|---|---|---|---|
| A1 | 项目资源 ID 映射 | `source_ref` / `revision` / `job_id` / 导出产物都是本地路径或内容摘要；`--store` 是本地目录 | 项目内资源 ID 怎么映射、怎么引用、分页/范围过滤怎么走 |
| A2 | 身份与权限 | `--auth` 的 token 映射解析主体后参与 `--acl`；无 `--auth` 时 `--principal` 是本地断言。ACL 有表时未列出的项目降为 `viewer` | 外部身份提供方如何传主体；viewer / planner / admin 三角色与 Antara 权限的对应 |
| A3 | 审批与选案记录 | `plan_export` 的 `selection`（job/revision/candidate_id/original_rank）已落盘可追溯 | 选案记录/审批上下文存在哪、谁写、导出是否要审批令牌 |
| A4 | 作业调度与取消 | `plan_solve` 起后台线程，`plan_job cancel=true` 在布局检查点停止，保留已产出不回滚 | 是否接 Antara 作业系统；取消语义与超时预算谁定 |
| A5 | 产物留存 | 导出到显式 `dir`，`manifest.json` 带逐文件 sha256 与损失清单 | 产物迁到项目资源的路径、留存与清理策略 |
| A6 | 日志与传输 | 默认不写原始图纸、绝对路径、房间文字；外部传输默认关闭 | Antara 侧日志/遥测是否同样脱敏；哪些字段允许落日志 |

---

## B. 工具契约联调（9 个 `plan_*` + 8 个 `cad_*`）

启动后先 `initialize` → `tools/list` 核对：

- [ ] B1 `tools/list` 返回 9 个 `plan_*`：`plan_import` / `plan_inspect` / `plan_validate` / `plan_analyze` / `plan_patch` / `plan_solve` / `plan_job` / `plan_compare` / `plan_export`；每个都带 `outputSchema`（`type=object`、`required` 含 `kind`、`kind.const` 锁定工具名）。
- [ ] B2 现有 8 个只读 CAD 工具 `cad_open` / `cad_list` / `cad_get` / `cad_query` / `cad_stats` / `cad_distance` / `cad_measure` / `cad_bbox` 仍在、无 `outputSchema`、行为不变。
- [ ] B3 `tools/call` 调 `plan_*` 同时返回 `content[0].text`（旧文本调用者兼容）与 `structuredContent`，两者同值且匹配 `outputSchema`。
- [ ] B4 逐工具跑通并核对必填字段：
  - `plan_import` → `revision / summary / pending`
  - `plan_inspect` → `task / pending`
  - `plan_validate` → `lower_bound`（含 `door_margin_mm`、`corridor_height_mm`、`clearance_mm`）
  - `plan_analyze` → `status / candidates / issues`
  - `plan_patch` → 支持 `dry_run`、内容 `revision`、`request_id`
  - `plan_solve` → `job_id / status`
  - `plan_job` → `terminal / result_record / status_guide`
  - `plan_compare` → `baseline / diffs / incompatible`
  - `plan_export` → `dir / files / selection / result_record`；`files` 是对象数组，元素 `{path, role, bytes, sha256}`，`path` 相对 `dir`（不含绝对路径）；响应里的 `dir` 是唯一的绝对路径字段，供调用方定位文件
- [ ] B5 统一状态词典（`status_guide` 随 solve/job 返回）：`running / cancelling / cancelled / feasible / infeasible / unsupported / validation_failed / unknown / needs_rerun`，Antara Agent 按此解释，不自行造词。
- [ ] B6 同键重试：同 `request_id` 同内容返回原结果；同键异内容拒绝。
- [ ] B7 版本冲突：每个项目有单一线性的当前版本（head）。`plan_patch` 的 `base_revision` 不是当前 head 时返回 `REVISION_CONFLICT`，错误文本给出当前版本；不自动覆盖、不派生分支。`dry_run` 同样要求 `base_revision` 为当前 head。同键同内容的 `request_id` 重试在 head 已前进后仍返回原结果（幂等优先于冲突）。`plan_import` 总是把该 revision 设为项目 head；历史 revision 只读（`inspect/validate/analyze/export` 可用）。
- [ ] B8 业务无解不是错误：`plan_validate` 返回 `status=infeasible` + `issues[{code,refs,required_mm,available_mm,deficit_mm,formula}]`，工具调用本身成功（isError=false）。
- [ ] B9 取消：`plan_job cancel=true` 后到 `cancelled` 终态，已产出结果与诊断保留、不回滚。
- [ ] B10 跨项目隔离：异项目查/导同一 `job_id` 返回 `PROJECT_MISMATCH`；`viewer` 可轮询但导出/重跑 `PERMISSION_DENIED`。
- [ ] B11 跨会话恢复：新进程用同一 `--store` 启动，`plan_job` 直接返回存档终态结果，**不重算**；`geometry_digest` 与重启前一致。
- [ ] B12 旧存档/中断作业：删掉记录的 `result` 后返回 `needs_rerun` + `JOB_RESULT_MISSING` + `rerun` 参数；`plan_export` 拒绝；`plan_solve {rerun:true}` 生成新 job（新 id、`parent_job_id`、`run_index`），旧档案保持 `needs_rerun`。
- [ ] B13 仅凭资源引用恢复选案（G3 出口）：新会话拿 `job_id` + `candidate_id` 能恢复选案并导出；导出单案（只导第 2 案）仍带 `original_ranking` 可回溯原排名。

## C. 端到端（G3 出口）

- [ ] C1 授权底图或可分发合成图 → 空间修正（`palpa space --patch`：补线/指定宿主/划禁区/重命名/确认边界/入口）→ 生成 Site 草案 → `palpa draft complete`（只补缺项）→ 锁定重排 → 独立复核 → 比较 → 导出。
- [ ] C2 独立读图器回读 DXF：生成墙端点、门中心、范围角点坐标误差 ≤ 1 mm；原图摘要前后一致。
- [ ] C3 并发冲突：同一个 `--store`（单写者，一个 MCP 进程）下，两个客户端基于同一 base revision 各提交一次 `plan_patch`，后到者返回 `REVISION_CONFLICT` 并给出当前 head，不静默覆盖；同一 `request_id` 同内容重试不报冲突、返回原结果。注：`--store` 不支持两个进程同时写，跨进程写锁不在本版。
- [ ] C4 重放：固定输入/预算/种子重放的规范化几何摘要一致；墙钟超时任务保存实际结果并记录 `time_limit_ms`。
- [ ] C5 DXF 叠图：导出 DXF 按源坐标叠加到原图，图层/单位/分层核对通过。

## D. 联调可用样例（本地已验收，供 Antara 对齐预期）

| 样例 | 期望结果 |
|---|---|
| `docs/fixtures/plan-v12/door-2000.json` | `infeasible`，`BAND_TOO_SHORT`，required 4100 / available 3100 / deficit 1000 mm |
| `docs/fixtures/plan-v12/door-600.json` | `infeasible`，`DOOR_TOO_NARROW`，required 800 / available 600 / deficit 200 mm，refs A,B |
| `docs/fixtures/plan-v12/corridor-799.json` | `infeasible`，`CORRIDOR_TOO_NARROW`，deficit 1 mm |
| `docs/fixtures/plan-v12/corridor-800.json` | `feasible` 3 案（等宽零余量中心线，两门可达） |
| `docs/fixtures/plan-v12/corridor-805.json` | `feasible` 3 案 |
| `docs/fixtures/plan-v12/corridor-815.json` | `feasible` 3 案 |
| `docs/fixtures/plan-review/baseline.json` | `feasible` 3 案 |
| `docs/fixtures/plan-review/column.json` | `unsupported`（房内柱洞，模板不支持） |
| `docs/fixtures/plan-review/lock-ab.json` / `lock-ba.json` | 各 1 案（锁 A 的 P） |
| `docs/fixtures/plan-review/tiny.json` | `feasible` 3 案 |

`palpa plan all` 另含 A–F 全量用例（A/B 3 案、C 缺 200 mm、D 锁冲突+恢复、E 贯穿障碍、F `unknown` budget）。

---

## E. 非 Antara、排期参考（不要混进本次联调验收）

- E1 真实底图标注统计：带标注真值的误判率仍缺（现有真实图 R4 审计：292 墙 / 80 洞口 / 66 房间 / 868 `UNVERIFIED` 被拒）。
- E2 房内柱洞排布（当前返回 `unsupported`）。
- E3 多层、异形（L 形/缺口）排布、原生 DWG 写回。
- E4 开启方向未建模（开启区为模板几何：门扇区 + 走廊接近区）。
- E5 `--store` 跨进程写锁（当前单写者本地目录 + atomic rename）。
- E6 通行证明仅轴对齐矩形；>512 走廊障碍 / >2048 切片 / 路径核验失败返回 `unknown (corridor_unproven)`，需人工复核。
- E7 `door_margin_mm` 为每侧预留的模板参数，不是门框构造做法。

---

## F. 回复模板（请 Antara 按此回）

```
A1 资源ID映射：____（方案/负责人/时间）
A2 身份与权限：____
A3 审批与选案记录：____
A4 调度与取消：____
A5 产物留存：____
A6 日志与传输：____
B/C 组联调环境：MCP 启动命令、principal/token、store 挂载点、底线图路径
需 Palpa 补充的对接文档/字段：____
```
