# Antara 对 Palpa 联调验收清单的回复

> 回复对象：[ANTARA-ACCEPTANCE-CHECKLIST.md](ANTARA-ACCEPTANCE-CHECKLIST.md)（Palpa v1.2 第三批，2026-12-27）
> 回复方：Antara 侧（Dorian） · 2026-12-27
> 口径：本回复中的 A1–A6 是 Antara 侧的**首期最小本地契约**，**Dorian 已于 2026-12-27 确认**，作为 Antara 正式答复；B/C 组中未经 Antara 独立客户端复验的项目明确标为未验收，不拿 Palpa 本地 145 项测试冒充联调。

## 现状判定（先看这条）

Antara 当前是**单机本地原型**：iOS App + 本地 Node 引擎 + 场景 IR / 判定链，**没有可挂载的宿主服务**——无项目资源服务、无外部身份提供方（IdP）、无作业队列、无服务端审批存储、无遥测上报。多户多用户/服务端记忆/部署形态在架构里属于产品期事项，不在本期。

因此 G3 的"Antara 宿主联调"不能按真实多租户宿主验收。可做的是：**本地目录 + Palpa 本地 token/ACL 的最小宿主契约**，完成契约级联调；`plan_*` 对真实 Antara 项目服务、跨账号权限、审批后端的联调继续保持**未验收**。

---

## F 模板回复

```
A1 资源ID映射：本地目录契约。project = Antara 项目 slug（prompt 名/项目目录名，snake-case）；
   资源 = 项目目录内 Site JSON 文件（source_ref/path 只允许项目根内路径），revision = Palpa 内容 sha256；
   首期不做分页/范围过滤（一项目一资源集，大图走文件）。
   负责人：Dorian（Antara 侧） / 时间：本轮联调起执行；项目资源服务列产品期，不阻塞本版。
A2 身份与权限：首期无外部 IdP。用 Palpa --auth token 文件 + --acl 按项目授权；
   主体：antara.local.agent（Antara 对话 Agent）。角色映射：对话 Agent = planner；
   只读审阅/预览 = viewer；项目所有者/运维 = admin（人工，不给 Agent）。
   token 只放本地文件/环境变量 PALPA_MCP_TOKEN，不入日志、不入库。
   负责人：Dorian / 时间：本轮联调。
A3 审批与选案记录：Antara 不设独立审批后端。选案 = 用户（设计师）在当前会话确认；
   选案记录以 Palpa 落盘的 selection/result_record 为准，Antara 侧只存 job_id + candidate_id 引用，
   不复制几何。首期导出不要求审批令牌；对外发布/付费交付场景再补审批字段。
   负责人：Dorian / 时间：本轮联调；审批后端待产品期。
A4 作业调度与取消：Antara 不接外部作业系统。首期 Palpa 自管后台线程 + store；
   Antara 只做 plan_solve → plan_job 轮询、cancel=true 透传；取消语义沿用 Palpa 现状
   （布局检查点停止、保留已产出、终态 cancelled、不回滚）。
   超时预算由 Antara 调用方传入 time_limit_ms（联调默认 5000ms，实测可行），语义由 Palpa 定。
   负责人：Dorian / 时间：本轮联调；不承诺跨进程队列与重试。
A5 产物留存：首期导出到 Antara 项目目录
   Antara/data/out/palpa/<project>/<job_id>/，以 manifest.json 逐文件 sha256 校验；
   导出目录只增不改，不自动清理（保留期由人工管理）；store 与导出目录分开保存。
   负责人：Dorian / 时间：本轮联调；生命周期管理待产品期。
A6 日志与传输：Antara 无遥测、无外发。联调全程本地 stdio + 本地文件。
   允许落日志字段：工具名、request_id、project、revision（摘要）、job_id、状态/错误码、耗时、字节数。
   禁止：原始图纸/坐标几何、房间文字与名称、绝对路径、token。
   外部传输默认关闭。
B/C 组联调环境：
   MCP 启动命令（实测可用，见下方"启动命令实测修正"）：
     PALPA_MCP_TOKEN=<token> target/debug/palpa mcp \
       --store <Antara项目目录>/palpa/store \
       --role planner \
       --acl <dir>/acl.json \
       --auth <dir>/auth.json
   acl.json：{"antara.local.agent": {"<project>": "planner"}}
   auth.json：{"tokens": {"<token>": "antara.local.agent"}}
   principal：antara.local.agent（由 token 解析；不要再传 --principal）
   store 挂载点：本地目录 Antara/data/out/palpa/<project>/store（不共享、不并发写）
   底线图路径：首期只用合成样例 docs/fixtures/plan-review/baseline.json 与
     docs/fixtures/plan-v12/*.json（可分发）；真实户型底图未授权分发，不用于本次联调。
需 Palpa 补充的对接文档/字段：
   1) 修正清单里的启动命令（--principal 与 --auth 互斥，见"发现"1）；
   2) 明确 B7/C3 的版本冲突口径或实现（见"发现"2）；
   3) plan_export.files 元素 schema 写进文档（见"发现"3）；
   4) 交付包内绝对路径脱敏约定（见"发现"4）。
```

---

## 独立客户端实测（Antara 侧 Node stdio 客户端，非 Palpa 自带测试）

环境：`target/debug/palpa` v0.1.0，`--store /tmp/antara-palpa-check/store`，`--role planner`，`--acl`，`--auth`，`PALPA_MCP_TOKEN` 解析主体 `antara.local.agent`，项目 `antara-demo`。

| 项 | 结果 | 证据 |
|---|---|---|
| B1 | 通过 | `tools/list` 返回 `plan_*` 9 个（import/inspect/validate/analyze/patch/solve/job/compare/export），均有 `outputSchema`，`type=object`、`required` 含 `kind`、`properties.kind.const` 等于工具名 |
| B2 | 通过 | `cad_*` 8 个仍在，均无 `outputSchema` |
| B3 | 通过 | `plan_import` 同时返回 `content[0].text` 与 `structuredContent`，解析 text 后与 `structuredContent` 深比较相等，`isError=false` |
| B4（import/validate/solve/job/export） | 通过 | baseline import revision `2e01dde8…`、pending 4 项；validate `lower_bound` 含 `door_margin_mm`/`corridor_height_mm`/`clearance_mm`；solve 得 job `0a4c6cb3…`，轮询终态 `feasible`/`terminal=true`；job 返回含 `status_guide`、`result_record`、`terminal` 等键；export 成功产出 4 个文件 + `manifest.json`，selection 带 job_id/原排名列表 |
| B8 | 通过 | door-600 走 `plan_validate`：`isError=false`、`status=infeasible`、`DOOR_TOO_NARROW`、`deficit_mm=200` |
| B10 | 通过 | 用 `project=other-project` 查同一 job：`isError=true`，`PROJECT_MISMATCH: job … 属于项目 antara-demo，当前项目 other-proje…` |
| B11 | 通过 | 新进程加载同一 store 直接 `plan_job`：`status=feasible`、`terminal=true`、`geometry_digest=48b25329…`，未重算 |
| B13 | 通过 | `plan_export {candidate:2}`：`selection={candidate:2, candidate_id:ab17cc08…, original_rank:2}`，仍带原排名 |
| B7 | **不通过（口径/实现不符）** | 见"发现"2 |
| 其余 B5/B6/B9/B12、C 组 | 未由 Antara 侧复验 | 需在真实宿主/完整流程下验收，不据此标通过 |

---

## 发现（需 Palpa 侧处理）

1. **清单启动命令不可执行（实测）**：`palpa mcp --principal <...> --auth <...>` 被 clap 拒绝：
   `error: the argument '--principal <PRINCIPAL>' cannot be used with '--auth <AUTH>'`。
   使用 `--auth` 时不能同时传 `--principal`，主体由 token 映射解析。请改文档示例，或让 CLI 支持并存并说明优先级。
2. **B7 / C3 与实现口径不一致（实测）**：`plan_patch` 带旧 `base_revision`（A）在 A 已派生 B 之后再次提交，**不返回** `REVISION_CONFLICT`，而是再派生一个分支 revision：
   - A = `2e01dde889bc…`
   - patch(A, door_mm=900) → `status=patched, revision=6a33af1080c6…`
   - patch(A, door_mm=950) → `status=patched, revision=7a264184131b…`（不是冲突）
   - 只有 `plan_import {revision: "deadbeef"}` 才返回 `REVISION_CONFLICT`（且是导入期望校验，不是 patch）
   实际语义是内容寻址 + 多分支，没有项目级"当前版本"指针，所以 C3"两个客户端同时 patch 同一 base，一个成功一个冲突"也不成立——两个都成功、生成两个分支。要么加项目级 latest 指针并对过时 base 返回 `REVISION_CONFLICT`，要么把 B7/C3 改成"分支式 revision，不覆盖旧版本、不承诺冲突拒绝"。这直接影响 Antara 侧 A3/C3 的验收口径。
3. **`plan_export.files` 是对象数组**：元素为 `{path, role, bytes, sha256}`，不是字符串；B4/文档应写明元素 schema。
4. **交付包内含绝对路径**：`manifest.json` 的 `source.path` 与 `files[].path` 为绝对路径（实测出现 `/Users/dorian/.../baseline.json`、`/tmp/...`）。若交付包要外发或跨机器复核，需脱敏为相对路径/项目内 ref，或提供 `--strip-paths` 类开关；否则与 A6 的最小化口径冲突。

## 未验收（明确保留）

- 真实 Antara 宿主联调（项目资源服务、外部身份、审批后端、作业系统）：Antara 侧无此服务，**未验收**。
- B5/B6/B9/B12、C1–C5 端到端：本次只做了 Antara 侧独立客户端 smoke，未覆盖；不标通过。
- 真实底图标注统计、房内柱洞、多层/异形、DWG 写回等 E 组项不混入本次联调。
