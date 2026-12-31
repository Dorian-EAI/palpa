# Palpa 使用说明

Palpa 是纯 Rust 的天正（TArch）DWG 读取、空间重建与布局规划工具，可在没有 Windows / AutoCAD / 天正安装的 macOS 上直接运行。产品名、二进制、MCP 服务与环境变量统一为 `palpa`（仓库目录名 `tianz/` 为历史路径）。

**三条原则**

1. **原图只读**：另存一律写新文件，导出 DXF 也不覆盖源图。
2. **证据优先**：所有解码字段带 schema 校验状态；未验证的字段不猜、不补默认值。
3. **改动需确认**：`cad_scene resize` 是内存预演；写回必须带基准版本 + 确认后的预演摘要 + 操作 ID。

---

## 1. 获取与运行

| 方式 | 命令 / 路径 | 说明 |
|---|---|---|
| macOS arm64 发布包 | `dist/Palpa-macOS-arm64/Palpa.app`、`dist/Palpa-macOS-arm64/bin/palpa` | 含 `schema/classes` 与 `samples/t1-src.dwg`，已 ad-hoc 签名；`Palpa-macOS-arm64.zip` 为同内容备份 |
| 桌面启动 | `open dist/Palpa-macOS-arm64/Palpa.app` | 无参启动会标「样图」；也可 `Palpa.app/Contents/MacOS/Palpa <dwg>` 打开指定图 |
| 源码构建 | `cargo build --release --locked --offline -p palpa-cli -p palpa-gui` | 需要 Rust；MCP/场景校验脚本另需 Node 与 Python 3 |
| 全量测试 | `cargo test --workspace --locked --offline` | 226 项测试 |

默认 schema 目录由 CLI 自动定位到可执行文件旁的 `schema/classes`，也可用全局参数 `--schema-dir <DIR>` 覆盖。

---

## 2. 桌面 GUI

启动后左栏顶部是「另存 DWG」「导出 DXF」和 Palpa 标题，下方是三个页签：

1. **命令面板**（默认）
   - 21 类、428 条中文命令；220 条可执行（142 条原生/工具接入 + 78 条转发 CADCraft 交互引擎），其余 208 条逐条显示所属桶与原因，不做假。
   - 命令栏支持模式条（放置中/已放置 N/CAD 命令运行中）、状态全文悬停、前缀候选弹层；Esc / 右键退出放置。
   - 参数窗（绘制墙体/门窗/标准柱/双跑楼梯等）应用后同时重绘画布并原位改写原生 `TCH_*` 位流；墙体宽度走 `palpa-edit` 共享操作，写 `TDbWall.faces` + 墙高并移底图面线。
2. **规划排房**：表单输入长/进深/走廊/房间数/净宽/门宽等，调 `palpa-plan` 求解，展示基准+对比面板并导出 DXF；参数漂移或求解失败即标「过期」，禁导出。选中 `TCH_SPACE` 可作带来源，「回到源房间」可跳回源图定位。
3. **场景复核**（P1）
   - 填墙句柄（或「取选中墙」）+ 目标墙厚（0 = 当前厚度 + 100，居中加厚），点「预演墙厚」。
   - 画布叠出：旧边界（红）、新边界（蓝，待确认橙）、加厚后墙面（橙），绘制在 `PALPA_PREVIEW*` 图层；只进画布、不进 DWG、不推 undo。
   - 下方列出不变/旧/新边界数与 IoU、场景问题前 60 条，每行「定位」把视图框到 bbox；「清除叠图」清空。保存、导出 DXF、关闭保存或任何构件编辑前会自动清除叠图。

**布局与保存**

- 默认精简布局：画布优先，右侧属性面板默认收起；点左栏「特性」展开，「完整布局 / 精简布局」切换，或环境变量 `PALPA_GUI_COMPACT=0` 启动即完整。`PALPA_GUI_WINDOW=WxH`、`PALPA_GUI_LAYOUT_PROBE=1` 可复测画布占比。
- 另存 DWG：原生保存对话框，写出新文件（目标已存在或等于源图会被拒绝），同时写 `<stem>.changes.json` 审计日志，并自动回读校验；会披露「仅画布或同句柄原位改动」图元（这类内容需导出 DXF 才能保留）。
- 关闭有修改的页签时弹出自有确认窗：「保存副本并关闭 / 不保存并关闭 / 取消」（Esc = 取消）。

---

## 3. 命令行（CLI）

以发布包内二进制为例（源码构建则替换为 `target/release/palpa`）：

```sh
PALPA=dist/Palpa-macOS-arm64/bin/palpa
DWG=out/exp_space/t1-src.dwg      # 自带真实样图；也可换成自己的天正 DWG
```

### 3.1 读出图纸与出图

```sh
$PALPA scan "$DWG"                       # 列出 TCH_* 类与未知类记录
$PALPA native "$DWG" --json              # 导出标准实体几何（schema 对照 oracle）
$PALPA dxf "$DWG" --out out/t1.dxf       # DWG → DXF（经 palpa-cad 基底）
$PALPA preview "$DWG" --out out/t1.png   # 无 CAD 环境渲染 PNG/SVG/PDF
$PALPA plan --site docs/fixtures/plan-review/baseline.json
$PALPA bench labels.json --json out/bench.json
```

### 3.2 空间重建与只读场景包

```sh
$PALPA space "$DWG" --scene-out out/scene-review-01
node tools/check-scene.mjs out/scene-review-01
python3 tools/check-scene-mcp.py $PALPA "$DWG"
```

`--scene-out` 目录必须尚不存在，包含：

- `scene.json`（`palpa.scene/1`：DWG 模型坐标、mm、面积 m²、Y 向上、旋转弧度）
- `floor.svg`（墙面多边形、洞口线、房间多边形；SVG id 对应 JSON id）
- `manifest.json`（`palpa.scene.bundle/1`，最后发布；只读取列出的相对文件并核对大小与 SHA256）

`tools/check-scene.mjs` 校验清单、对象引用和 SVG ID；`tools/check-scene-mcp.py` 启动独立 stdio 进程，核对完整场景相等、旧版本拒绝、变更仅预演、原图摘要不变、篡改 SVG 被拒绝。

### 3.3 墙厚预演与几何复核（只读）

```sh
$PALPA scene-review "$DWG" --wall 0xFF9E5 --thickness 300 --out out/review-0xFF9E5
```

产出 `overlay.svg`（旧红/新蓝/待确认橙/加厚墙面橙）、`review.json`（`palpa.scene.review/1`：预演摘要 + 分类）、`review.md`。分类区分 `boundary_change` / `split` / `merge` / `vanished` / `new_unmatched`；1:1 低 IoU、多对多、或**双向接缝台阶**（同时失去与新增 > 0.01 m²）标 `pending_confirmation: true`；距墙轴线 > 1500 mm 的任何变化进 `anomalies`。真实案例与人工标注见 `docs/SCENE-GEOMETRY-REVIEW.md`。

### 3.4 墙宽编辑事务（写新 DWG）

```sh
# 1) 取 base_revision（与 cad_scene 同源）
$PALPA space "$DWG" --scene-out out/base
BASE=$(python3 -c 'import json;print(json.load(open("out/base/scene.json"))["revision"])')

# 2) 取确认预演的 after.revision（通过 MCP cad_scene resize；示例 JSON 见 §4）
AFTER=<preview.after.revision>

# 3) 提交事务
$PALPA edit wall "$DWG" --out out/edited.dwg --wall 0xFF9E5 --thickness 300 \
  --base-revision "$BASE" --confirm-preview "$AFTER" --operation-id op-1
```

输出含 `applied/replayed`、`face_lines`（每侧 from/to/handles，未匹配侧为 `null`）、`hosts`、`verified{native_faces,face_lines,hosts_preserved,scene_matches_preview}` 与 `out_sha256`。同 `operation_id` + 同参数重放返回记录结果且不重写输出；同 ID 改参数报 `OPERATION_CONFLICT`。旁边写 `<out>.ops.json` 日志（`palpa.edit.journal/1`）。

### 3.5 稳定 ID ledger

```sh
$PALPA lineage init out/base/scene.json --out ledger.json
$PALPA lineage map ledger.json out/edited/scene.json --out ledger2.json --report rep.json
```

墙/洞口 ID 为 `wall#<handle>` / `opening#<handle>`，房间为一次性分配的 `room#<n>`。同边界摘要跨另存/重排保持 ID；唯一 1:1 高 IoU reshape 保留 ID 与名称但丢弃边界确认；split/merge/低 IoU/双向台阶分配新 ID + `parents` + `needs_review`，不继承人工确认。当前是单文件 JSON ledger，未引入 SQLite/`.palpa` 容器。

---

## 4. MCP / Agent 接入

```sh
$PALPA mcp --role planner              # viewer | planner(默认) | admin
$PALPA mcp --store DIR --auth tokens.json --acl acl.json --principal alice
```

stdio JSON-RPC，共 **19 个工具**：9 个只读 `cad_*` + 1 个写事务 `cad_edit` + 9 个 `plan_*` 任务工具。`--role viewer` 拒绝 `cad_edit` 与 `plan_*` 写操作；有 ACL 时按 `principal → project → role` 判定（未列项目退回 viewer）。

### 4.1 查询与预演（`cad_scene`）

```json
{"name":"tools/call","arguments":{"name":"cad_scene","arguments":{
  "path":"out/exp_space/t1-src.dwg","view":"walls"}}}
```
```json
{"name":"tools/call","arguments":{"name":"cad_scene","arguments":{
  "path":"out/exp_space/t1-src.dwg","view":"object","id":"wall-aa543055303959c419c63b22240b52f43fb521672b645923364e2b10a438f58a-0xFF9E5"}}}
```
```json
{"name":"tools/call","arguments":{"name":"cad_scene","arguments":{
  "path":"out/exp_space/t1-src.dwg","view":"within","near":{"x":13563101,"y":-330227,"radius_mm":120}}}}
```
```json
{"name":"tools/call","arguments":{"name":"cad_scene","arguments":{
  "path":"out/exp_space/t1-src.dwg",
  "resize":{"base_revision":"<上次响应的 revision>","wall_id":"<walls 中的 id>","thickness_mm":300}}}}
```

- `view` 可选 `summary | walls | rooms | openings | issues | skipped | full | object | within`；`object` 需 `id`，返回 `refs`（墙→`footprint`/宿主洞口/房间；洞口→`host_wall`/左右房间；房间→洞口/相邻墙）；`within` 需 `bbox:[x0,y0,x1,y1]` 或 `near:{x,y,radius_mm}`。
- 先查 `summary`/`walls` 拿 `revision` 与 ID，大图不要直接取 `full`。`t1-src.dwg` 的 8 类典型查询耗时约 0.33–0.40 s/次，响应字节 5.8KB–146KB，回归样例在 `docs/scene-query-regression.json`（`tools/check-scene-query.py --check` 逐字节核对）。
- `resize` 以原轴线为中心，`left = right = thickness/2`，偏心墙会重新居中；只改内存，不写 DWG。返回 `before`/`after`、`removed_rooms`/`added_rooms`、`changed_openings`、`issues_added`/`issues_removed`，`requires_review` 恒为 true。

### 4.2 写事务（`cad_edit`）

```json
{"name":"tools/call","arguments":{"name":"cad_edit","arguments":{
  "path":"out/exp_space/t1-src.dwg",
  "out":"out/edited.dwg",
  "op":"wall_resize",
  "wall":"0xFF9E5",
  "thickness_mm":300,
  "base_revision":"<cad_scene 当前 revision>",
  "confirm_preview":"<resize 响应的 after.revision>",
  "operation_id":"op-1"}}}
```

- `after.revision` **只是假设结果**，不能作为下次预演的基准；基准过期报 `REVISION_CONFLICT`，预演不新鲜报 `PREVIEW_MISMATCH`。
- 输出必须是不存在的新文件且不能等于源图（`OUTPUT_EXISTS` / `OUTPUT_IS_SOURCE`）；失败整体回滚，不留临时文件。
- 提交前重开文件校验：原生 `TDbWall.faces` + 墙高 + 轴线、底图面线偏移、宿主洞口集合、归一化后的全场景等于预演期望。
- 回归脚本 `python3 tools/check-edit-mcp.py $PALPA out/exp_space/t1-src.dwg` 覆盖上述拒绝路径、幂等重放与重读输出。

### 4.3 规划任务（`plan_*`）

`plan_import` / `plan_inspect` / `plan_validate` / `plan_analyze` / `plan_patch` / `plan_solve` / `plan_job` / `plan_compare` / `plan_export`。Site 修订为内容摘要；patch 支持 `dry_run` + `request_id`；solve 异步可轮询/取消；export 写 JSON/SVG/CSV/DXF + SHA256 manifest。`project` 隔离会话与任务，`--store` 可在新进程恢复。

---

## 5. 推荐 Agent 工作流

1. `palpa space <dwg> --scene-out <dir>` 生成场景包，跑 `node tools/check-scene.mjs <dir>` 验证清单与引用。
2. `cad_scene view=summary` → `walls` → 按需 `object` / `within` / `issues`；用 `resize` 做墙厚预演，读 `removed_rooms`/`added_rooms`/`changed_openings` 与待确认项。
3. **人工确认预演**（尤其偏心墙重居中、双向接缝台阶）；把 `after.revision` 作为 `confirm_preview`。
4. `cad_edit` 提交到新 DWG，核对 `verified` 四项与 `lineage map`，把稳定 ID 写入下游。
5. 不把原始图纸、坐标、房名、令牌及绝对路径写入宿主日志。

---

## 6. 数据约定与常见坑

| 项 | 约定 |
|---|---|
| ID | 墙/洞口 ID 取源摘要+类型+句柄；房间 ID 取源摘要+规范化边界摘要（忽略起点/绕向/重复闭合点）。坐标微扰、顶点增减或源文件重存都会影响身份；`space_ref` 仅用于当前版本定位 |
| 关系 | `host_wall_id`、`left_room_id`、`right_room_id`、`room_ids`；空引用表示未识别，**不能自动推断为室外**。门/窗用 `kind` 区分，窗不作通行边 |
| 摘要 | `source_sha256` 标识输入，`space_revision` 为旧空间修正链，`revision` 标识导出场景内容与容差；三者与 `plan_*` 的 Site revision 各有用途，不可互换 |
| SVG | 模型→SVG 用户坐标 `(x,-y)`；屏幕点击还需逆变换视图缩放与平移；包内不含原图、完整 CAD 图层或材料，不能从 SVG 还原 DWG |
| 仅画布 / 原位改动 | CADCraft 自带命令画的图元或 handle 不变但画布几何已改的原位编辑不会按当前几何写进 DWG 副本；保存披露会列出图层，需保留请用「导出 DXF」 |
| 容差 | `cad_scene` / `cad_edit` 固定未打补丁源图与 2 mm 容差；其他容差或修正后版本不能用来提交预演 |

**已知边界**：`cad_edit` 目前只支持 `wall_resize`；GUI 撤销日志（32 步）与事务 journal 不互通；`room → walls` 邻接为几何近似；ledger 无并发锁/迁移；非 macOS 原生对话框、中文输入法 Enter、T1–T6 人工录屏（缺辅助功能权限）与完整布局重排未做；Antara 侧 Scene IR 映射由 Antara 负责。

---

## 7. 文档索引

- 逆向与数据依据：[REA 逆向报告](REA-REPORT.md) · [ARX 反编译报告](ARX-REPORT.md) · [PRD](PRD.md) · [产品方向](PRODUCT-agent-cad.md)
- GUI 与交互：[palpa-GUI](palpa-GUI.md)（至十六版）· [GUI-UX-ROUND1](GUI-UX-ROUND1.md) · [ROUND2](GUI-UX-ROUND2.md) · [ROUND3](GUI-UX-ROUND3.md)
- 场景与编辑交接：[SCENE-HANDOFF](SCENE-HANDOFF.md) · [SCENE-EDIT-ROUND1](SCENE-EDIT-ROUND1.md) · [SCENE-EDIT-ROUND2](SCENE-EDIT-ROUND2.md) · [SCENE-GEOMETRY-REVIEW](SCENE-GEOMETRY-REVIEW.md) · 案例包 `docs/scene-review/`
- 打包与目录：[SPACE-AND-PACKAGE](SPACE-AND-PACKAGE.md) · [CATALOG-321-INVENTORY](CATALOG-321-INVENTORY.md)
