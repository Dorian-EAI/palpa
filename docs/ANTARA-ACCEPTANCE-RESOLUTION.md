# Antara 联调回复 · Palpa 侧处理记录

> 对应 [ANTARA-ACCEPTANCE-CHECKLIST.md](ANTARA-ACCEPTANCE-CHECKLIST.md) 与 Antara 的 [ANTARA-ACCEPTANCE-REPLY.md](ANTARA-ACCEPTANCE-REPLY.md)（2026-12-27）。
> 结论：回复中 4 项发现全部在 Palpa 侧修复并有自动化测试锁定；A1–A6 作为首期本地契约接受。真实 Antara 宿主联调保持**未验收**。

## 1. 四项发现与处理

| # | Antara 发现 | 处理 | 复测 |
|---|---|---|---|
| 1 | `--principal` 与 `--auth` 互斥，清单启动命令不可执行 | CLI 取消 `conflicts_with`：两者可并存，`--auth` 解析出的主体优先，`--principal` 被忽略；清单与 `--help` 改为不传 `--principal` 的示例 | `auth_principal_coexists_with_principal_flag_and_stale_patch_conflicts`（真实 `palpa mcp` stdio，token 主体通过 `--acl`，未授权项目 `PERMISSION_DENIED`） |
| 2 | B7/C3：旧 `base_revision` 不返回 `REVISION_CONFLICT`，而是再派生分支 | `PlanStore` 增加项目级 head（`<store>/heads.json` 原子写，旧 store 用最新会话文件兜底）。`plan_patch` 的 `base_revision` 不是当前 head → 返回 `REVISION_CONFLICT: base_revision <old> 已过期，项目 <p> 当前版本为 <head>；…`；`dry_run` 同。`plan_import` 设 head，成功的 patch 前移 head；被拒的过期 patch 不落新会话。同键同内容重试仍先返回原结果（幂等优先于冲突） | `plan_patch_from_a_stale_base_is_a_revision_conflict_with_the_current_head`、`stale_request_retry_still_returns_its_original_result`、`project_head_survives_a_store_reload_and_still_rejects_stale_bases`，以及上面的 stdio 测试 |
| 3 | `plan_export.files` 是对象数组，文档没写元素 schema | `plan_export.outputSchema.properties.files.items` 显式声明 `{path, role, bytes, sha256}`（required + 类型，`path` 注明相对 `dir`） | `structured_results_match_their_declared_output_schemas` 用嵌套 schema 校验真实导出结果；Antara 式 stdio smoke 读 `tools/list` 得到 `files.items.required = [path, role, bytes, sha256]` |
| 4 | `manifest.json` 的 `source.path`、`files[].path` 是绝对路径，与 A6 冲突 | `plan_export`：`files[].path` 改为相对 `dir` 的文件名（`plan.json` 等）；`verification[].path` 为 `plan.dxf`；`plan.json` / `manifest.json` 的 `source` 只保留 basename（`inline` / `restored` 原样）；写 `path_scope`。CLI `palpa plan --manifest` 同步：`files[].path` 相对 manifest 目录、`source.site/space` 取 basename、DXF 校验路径相对化。响应顶层 `dir` 保留绝对路径（定位用，不进交付包） | 既有 export 测试与 `end_to_end` 新增断言：文件均相对、在导出目录下可解析、manifest 文本不含临时目录路径；stdio smoke 的 `manifest.json` / `plan.json` 无宿主路径 |

## 2. 修订后的契约口径（发给 Antara 对齐）

- **启动**：`PALPA_MCP_TOKEN=<token> palpa mcp --store <dir> --role planner --acl acl.json --auth auth.json`；`--principal` 可省略；若同时传，`--auth` 生效。
- **B7 / C3**：项目有单一线性的当前版本（head）。`plan_patch` 必须基于当前 head（含 `dry_run`），过时 base 返回 `REVISION_CONFLICT` 并给出当前版本；不覆盖、不分支。同 `request_id` 同内容重试返回原结果。`plan_import` 总是把导入的 revision 设为 head。历史 revision 只读（`inspect/validate/analyze/export` 可用）。`--store` 仍为单写者（一个 MCP 进程），不支持两个进程同时写同一 store。
- **B4 `plan_export.files`**：`[{path, role, bytes, sha256}]`，`path` 相对响应 `dir`；响应 `dir` 是唯一绝对路径字段。
- **交付包**：`manifest.json` / `plan.json` 内 `files[].path` 相对导出目录，`source` 为 basename 或 `inline`，并带 `path_scope`（MCP：`relative_to_export_dir`；CLI manifest：`relative_to_manifest_dir`）。验收清单 D 组样例、B/C 其余项口径不变。

## 3. 本地复测结果（2026-12-27）

- `cargo test --locked --workspace`：**149 passed, 0 failed**（规划 87、CLI 单元 30、`end_to_end` 1、`mcp_structured` 3、其余 28）。
- Antara 式 stdio 冒烟（同一套 `--store/--role/--acl/--auth` 与 `PALPA_MCP_TOKEN`，项目 `antara-demo`）：
  - `tools/list` 9 个 `plan_*`，`plan_export.files.items.required = [path, role, bytes, sha256]`；
  - `plan_patch A→B` 成功（`patched`）；对 A 再 patch（内容不同）→ `isError=true`，`REVISION_CONFLICT: … 当前版本为 <B>…`；
  - 同 `request_id` 重试返回同一 revision；`plan_solve` → `feasible`；
  - `plan_export`：`files[].path = [plan.json, plan.svg, plan.csv, plan.dxf]`，`manifest.source.path = inline`，manifest 文本不含 store/导出根路径。

## 4. 仍未验收（不说成"已联调"）

- 真实 Antara 宿主：项目资源服务、外部身份提供方、审批后端、作业队列——Antara 侧当前无这些服务，**未验收**；A1–A6 只是首期本地契约。
- Antara 侧尚未独立复验：B5（状态词典解释）、B6（同键异内容拒绝）、B9（取消终态）、B12（旧存档 `needs_rerun` 与 `rerun:true`），以及 C1–C5 端到端（含独立读图器 ≤1 mm、并发冲突在真实客户端上的复现）。这些在 Palpa 本地测试中有覆盖，但不等于 Antara 侧验收。
- E 组（真实底图误判率、房内柱洞、多层/异形、DWG 写回、开启方向、跨进程 store 锁）仍为后续排期，不阻塞本次联调。
