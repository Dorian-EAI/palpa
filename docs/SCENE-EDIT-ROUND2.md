# 稳定 ID / 按对象与范围查询 / GUI 预演叠图与问题定位（P1）交付记录 — 2026-12-29

对应 [SCENE-HANDOFF](SCENE-HANDOFF.md) §5 的两项 P1：**数据负责人（稳定 ID 与源版本映射）** 与 **Agent 与 GUI 负责人（MCP 按对象和范围查询、GUI 预演叠图与问题定位）**。P0（编辑事务 + 几何复核）见 [SCENE-EDIT-ROUND1](SCENE-EDIT-ROUND1.md)。

## 1. 稳定 ID 与源版本映射（`palpa_plan::lineage`）

场景 ID 是源摘要绑定的（`wall-<source sha>-<handle>`、`room-<source sha>-<boundary digest>`）：另存即换源摘要、边界挪 1 bit 即换房间 ID。`lineage` 用一份 JSON **ledger**（`palpa.lineage/1`）保存跨版本稳定 ID；交接单要求「先验证再引入 SQLite 或 .palpa 容器」，因此本轮只做 JSON 文档 + CLI，未引入容器。

| 对象 | 稳定 ID | 规则 |
|---|---|---|
| 墙 | `wall#<handle>` | DWG 句柄跨另存/编辑稳定；几何（axis/left/right）变化记 `changed`，消失记 `retired`（ledger 保留 `active:false`），同句柄再现仍复用原 ID |
| 洞口 | `opening#<handle>` | 同上；比较 kind/center/width/rotation/host |
| 房间 | `room#<n>`（一次性分配） | ① 边界摘要完全相同（忽略起点/绕向）→ 同 ID，携带 `name`/`confirmed`/`excluded`；② 剩余房间做重叠图（同一套栅格 IoU，份额 ≥ 0.15）：唯一 1:1 且 IoU ≥ 0.8 且**非双向接缝台阶**（失去与新增面积均 ≤ 0.01 m²）→ **reshape**，保留 ID 与 `name`/`excluded`，但 **丢弃 `confirmed`**（被确认的边界已不存在，计入 `confirmations_dropped`）；③ 1→N **split**、N→1 **merge**、1:1 低 IoU、双向接缝台阶（`bidirectional_seam_step`）、多对多 → **新 ID**，记 `parents`，`needs_review:true`，**不继承任何人工确认/名称**；④ 无匹配 → 新增；旧房间退役但保留在 ledger（谱系） |

- 房间条目在 ledger 中保留多边形（重叠匹配需要）与边界摘要；`space_ref` 随新场景更新（房号重排只改引用，不改 ID）。
- CLI：`palpa lineage init <scene.json> --out ledger.json`（首代）与 `palpa lineage map <ledger.json> <scene.json> --out new.json [--report r.json]`（打印 `counts`：各状态数量、`confirmations_carried/dropped`、`needs_review`）。
- 实测（`t1-src` 场景 → 加厚后场景）：`walls unchanged 145 changed 1`（`wall#0xFF9E5`），`rooms unchanged 28 reshaped 4 ambiguous 1`（`room#7` 东端双向接缝台阶，`needs_review 1`；`split/merged/added/retired` 全 0），`openings unchanged 40`；另存（仅改源摘要）映射：33 房间、146 墙、40 洞口全部 `unchanged`，ID 不变。
- 测试（`cargo test`）：`lineage` 4 项单测（重排+另存保留 ID 与名称；split/merge/低 IoU 不继承确认；reshape 保留 ID/名称但丢弃边界确认；墙句柄改动/退役/再现）+ `crates/palpa-edit/tests/lineage_real.rs` 真实样图（另存 33 不变 → 加厚 28 不变 + 5 reshape，33 个稳定 ID 无重复无缺号）。

## 2. MCP 按对象与范围查询（`cad_scene` 扩展）

同一 `revision` 下的对象引用与范围过滤，全部复用场景自身的 ID 与对象：

| view | 参数 | 返回 |
|---|---|---|
| `object` | `id` | `{revision, kind, object, refs}`：墙 → `footprint` + 宿主洞口 + 洞口关联房间；洞口 → `host_wall` + `left_room`/`right_room`/`rooms`；房间 → `openings` + `walls`（轴线距房间边界 ≤ max(左右宽)+30 mm 的墙，附 `walls_note` 说明口径）；未知 ID → `UNKNOWN_OBJECT`，缺 ID → `MISSING_ID` |
| `within` | `bbox:[x0,y0,x1,y1]` 或 `near:{x,y,radius_mm}` | `{revision, query, counts, items:{walls, openings, rooms}}`；bbox：墙按墙脚包围盒、洞口按中心点、房间按多边形与框相交（顶点/框角/边相交）；near：墙按轴线距离 ≤ r+max(左右宽)、洞口按中心距离、房间按点在多边形内或到边界距离 ≤ r；缺范围 → `MISSING_RANGE`，非法框 → `INVALID_BBOX` |

- 所有引用对象与 `view=full` 中同 ID 对象逐字段相等（同一 revision，同一份场景）；`resize` 预演里的 `wall_before`/`removed_rooms`/`changed_openings` 的 ID 也都能在 `full` 中找到（脚本断言）。
- 校验脚本 `tools/check-scene-query.py BINARY DRAWING [--record FILE] [--check FILE]`：单进程 stdio 客户端，断言上述引用对称性、范围过滤与全量场景逐项相等、预演 ID 一致、错误码；同时记录每次调用的 `elapsed_ms` 与响应字节数。回归样例 `docs/scene-query-regression.json`（`palpa.scene.query-regression/1`：revision、每条查询的字节数与观测耗时）；`--check` 要求 counts 与响应字节**逐字节相等**，耗时只在 >10× 记录值时告警。
- 实测（`t1-src.dwg`，本机 debug 构建，每次调用服务端重新读盘解码以保证 revision 新鲜）：

| 查询 | 响应字节 | 耗时 ms（观测） |
|---|---|---|
| `view=full` | 146,112 | ~397 |
| `view=object` 墙 / 洞口 / 房间 | 5,872 / 9,054 / 15,092 | ~330 |
| `view=within` 全图 / 门口 400mm 框 | 127,808 / 5,825 | ~339 / ~329 |
| `view=within` near 门口 r=120 | 5,933 | ~331 |
| `resize` 预演 | 30,243 | ~365 |
| 合计 8 次 | **345,939** | 单次约 0.33–0.40 s |

  说明：每次 `cad_scene` 调用都重新读源图并解码（revision 新鲜度要求），耗时主要在这里；`within`/`object` 的响应远小于 `full`（门口 400 mm 框约 5.8 KB vs 全量 146 KB）。

## 3. GUI 场景复核页签：预演叠图与问题定位

左栏第三个页签「场景复核」（`left_tab = 2`，`scene_tab_ui`）：

- **输入**：当前页签源图（`source_path`）、墙句柄（可手输或「取选中墙」）、目标墙厚（0 = 当前厚度 + 100，居中加厚 `left=right=厚度/2`）。「预演墙厚」按源图重新读取场景（`palpa_edit::scene_input::scene_from_path`）→ `palpa_plan::scene::preview` → 重建 after 场景 → `classify_rooms`，与 MCP `cad_scene` 的 `revision`/`after.revision` 完全一致。
- **叠图**：在活动画布上新增 `PALPA_PREVIEW_OLD`（红，旧边界多边形边）、`PALPA_PREVIEW_NEW`（蓝，新边界）、`PALPA_PREVIEW_PENDING`（橙，待确认新边界）、`PALPA_PREVIEW_WALL`（橙，加厚后墙脚）四条图层的线段；只进 `Drawing`，不进 `cad_doc`、不推 undo、不写 DWG；预演后自动框到变化区域。
- **列表与定位**：摘要行（不变/旧边界/新边界/待确认/异常/rev 前 8 位）；旧边界行 `旧 #N 面积 [分类] → 匹配新房间 IoU`、新边界行 `新 #N 面积 [分类] ← 匹配旧房间 IoU`、场景问题列表（前 60 条，其余提示用 `cad_scene view=issues`）；每行「定位」按钮把视图框到该 bbox（`pending_view`）。
- **清理与不泄漏**：`清除叠图` 删除全部预览图元并清空结果；页签切换时 `scene_review` 随 `DocStash` 随页签走（预览图元留在该页签的 Drawing 里）；保存 DWG / 导出 DXF / 关闭保存 / 任何构件编辑（`after_object_edited_with_pre`）前先 `clear_scene_preview_overlay()`，因此叠图不会进入 DWG/DXF，也不会被「仅画布图元」披露误计。
- **演示钩子**：`PALPA_GUI_DEMO=scene_check` → `SCENE-CHECK preview_ok=true removed=5 added=5 pending=2 overlay_entities=160 in_drawing=160 issues=101 cleared=true rev=fa7a3379 after=aa871a68 -> PASS`（`rev`/`after` 与 `cad_scene` 预演一致）；`scene_show` 保留叠图在屏幕上。`undo_check`、`close_check` 仍 PASS。
- 截图：本轮未留 GUI 截图（`screencapture` 会抓到用户其它窗口，已删除误抓文件）；证据为上述 `SCENE-CHECK` 输出与 `out/scene-review-*` 的叠图 SVG。

## 4. 验证汇总与限制

- `cargo test --workspace --locked --offline`：**226 passed / 0 failed / 0 warnings**（新增 `lineage` 5、`lineage_real` 1、`scene` 查询 2；此前 218）。
- `python3 tools/check-scene-mcp.py` PASS；`python3 tools/check-edit-mcp.py` PASS；`python3 tools/check-scene-query.py --check docs/scene-query-regression.json` PASS（8 次查询字节合计 345,939 与样例一致）；`node tools/check-scene.mjs` PASS。
- 限制：
  - ledger 是单文件 JSON，无并发锁/事务；`generation` 单调递增；尚无 SQLite/`.palpa` 容器；旧 ledger 未做迁移。
  - 房间重叠匹配沿用栅格 IoU 估计；1:1 低 IoU 阈值 0.8 与分类器一致；同名/同确认只在精确或高 IoU 1:1 时保留。
  - `room → walls` 的邻接是几何近似（轴线到边界距离 ≤ max(左右宽)+30 mm），不是拓扑证明。
  - `cad_scene` 每次调用重新解码（~0.33 s/次，t1-src）；大图（更多对象）未做缓存与分页；`within` 返回完整对象（非摘要）。
  - GUI 叠图仅对「有源图路径的页签」可用；方案预览页签、纯画布页签不能预演；叠图线段不做虚线样式（按图层颜色区分）；问题列表最多显示 60 条。
  - Antara 侧 Scene IR 映射（P0 另一负责人）仍未做。
