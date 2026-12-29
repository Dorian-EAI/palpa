# Palpa GUI 易用性批次 1 执行记录

对应 [GUI-UX-HANDOFF](GUI-UX-HANDOFF.md) 的批次 1（P0-A/B/C）与批次 2（P0-D）中**已复现并修复**的部分，外加 P1-E 的选中/退出。基线 `999418d`，CADCraft 1.4.7。仅记录真实完成项与真实缺口；未测项明确列为缺口。

## 已修复

### P0-A 文件入口与保存路由

| 问题（原状） | 现在 |
|---|---|
| 无参数或路径不存在都静默打开样图 | `resolve_startup_path`：显式路径不存在 → 报错退出（exit 2，stderr 给出用法）；无参数才打开样图并**显式标记**（窗口标题 `Palpa — t1-src.dwg（样图）`、初始状态行「样图模式：…」） |
| `Services { pick_open: None, pick_save: None }` → 打开/保存图标、`⌘O`/`⌘S`、`QSAVE` 全部静默空操作 | `filedlg.rs` 提供 macOS 原生对话框（`osascript choose file` / `choose file name`）。回调**不把路径交回引擎**，只把选择写入 `FileBridge` 并返回 `None`；`PalpaWindow::process_file_requests` 在下一帧按 Palpa 自己的路径执行：`.dwg/.dxf` 打开走 `open_dwg_in_new_tab`（桥接 + TCH 解码）；保存走 `save_native_dwg_to`（原生副本 + 回读校验 + `.changes.json`）或 `export_drawing_dxf_to`（画布 DXF） |
| 引擎自己的 `saveas` 只写画布 `Drawing`，会丢掉原生 TCH 写回 | 引擎永远拿不到路径：`pick_save` 返回 `None` → CADCraft 不会自行写 DWG/DXF；全部经由 Palpa 校验路径 |
| 可能覆盖原图/已有文件 | `save_dwg_copy_to` / `export_canvas_dxf_to` → `save_native_dwg_to` / `export_drawing_dxf_to`：目标 == 源图或目标已存在 → 拒绝并给出具体原因；左侧「另存 DWG」按钮保持原非覆盖自动命名路径 |
| 只能开 dwg/dxf | 选到其它扩展名 → 状态行说明「Palpa 只能打开 .dwg / .dxf 图纸」，不静默 |

涉及：`crates/palpa-gui/src/filedlg.rs`（新）、`live.rs::save_native_dwg_to` / `export_drawing_dxf_to`、`main.rs::resolve_startup_path` / `process_file_requests` / `save_dwg_copy_to` / `export_canvas_dxf_to` / `main()`。

### P0-B 文档归属（按页签隔离）

根因：`objects / cad_doc / source_path / change_log / selected` 只有单份；`open_dwg_in_new_tab` 直接覆盖，切页签（CADCraft 文件页签 / `document.switch`）不恢复；`trace_plan_source` 用启动时索引 `source_doc`，A→B→方案→回源落入 A。

- `DocKind::{SourceDwg, Canvas, PlanPreview}` + `DocStash`：每页签独立保存对象表、原生文档、路径、修改日志、`native_patch_count`、选中、`sym_instances`、`room_accum`、`mono_backup`、`native_qe`。
- 以 `DocState.uid` 为键（不是索引）：CADCraft 的 `close` 会 `docs.remove(i)` 导致索引位移，uid 不会；每次同步清理已关闭页签的 stash。
- `sync_active_tab()` 在每帧 `ui()` 开头和 `editor.ui()` 之后各调用一次（文件页签栏与 File 菜单在 `editor.ui` 内触发切页）；切页时 `leave_tab_transient()` 退出取点/放置、关闭参数窗/确认删除/房间窗；被激活的新页签若无 stash 且引擎带 `path`，`adopt_tab_file` 按同一条桥接路径载入。
- `open_dwg_in_new_tab` 与 `run_plan_now`（新方案预览页签）打开前先 stash 当前页签；预览页签拿到独立空上下文（`cad_doc=None`、无 `source_path`，左栏「另存 DWG」自动禁用）。
- 方案回溯：`plan_source_uid` 记录取带时所在页签 uid；`trace_plan_source` 按 uid 找页签（页签已关闭 → 明确报错不猜测），再按 **handle** 在源页签对象表重找（对象被删 → 明确报错），不再用旧下标。

证据：`PALPA_GUI_DEMO=tab_switch_check`（打开 A，开 B 新页签，切回 A，再切 B；每步校验 `active_uid / objects.len / source_path / cad_doc`）输出：

```
TAB-SWITCH-CHECK A(259 objects) B(352 objects) open_ok=true back_ok=true fwd_ok=true -> PASS
```

截图 `out/gui-rea/19-tab-switch-check.png`（双页签 `t1-src.dwg` / `space-base.dwg`，状态栏显示 PASS）。

### P0-D 方案时效

- `plan_params_sig(&PlanForm)`：全部 12 个求解参数签名；`plan_solved_sig` 记录最近一次**成功**求解的签名。
- 求解成功：`plan_stale=false`、记录签名、导出按钮显示 `导出方案 DXF（#N，含基准+对比面板）`。
- 表单任一参数与签名不一致 → `plan_stale=true`；求解 `Err` → `plan_stale=true`（上次 `plan_drawing` 保留仅供查看）。
- 过期时：导出按钮禁用（hover 说明原因），求解按钮下方出现警示行「参数已改变：上次方案（#N）未按当前参数重算，仅供查看、不可导出」；`do_export` 分支再守卫一次；`plan_export_allowed(has_drawing, stale)` 纯函数 + 单测。

截图 `out/gui-rea/20-plan-stale-export-blocked.png`（带长 9000→9500 后导出按钮置灰 + 警示行 + 摘要变色）。

### P1-E 选中与退出

- `pick_object` 改为按**绘制几何**求距（`live::object_geometry`：墙面线/洞口框/柱轮廓/踏步等），无几何时回退锚点；不再只比锚点/墙轴线。
- `TCH_SPACE`：点在原生边界多边形内视为**区域命中**（最小包含多边形优先），但只在容差内无任何绘制几何命中时生效 → 房间内部可选中房间，墙/门窗/柱仍优先于房间。
- 非墙对象与墙同时在容差内时，非墙距离 ≤ 墙距离 + 50 mm 优先 → 点门框/窗框选中门窗而非它所在的墙。
- 画布空白点击清除 Palpa 选中（状态行「点击空白：已清除选择」）；不再保留上一个对象供面板继续编辑。
- 单测：`tianz_ui::tests::pick_object_uses_geometry_and_room_polygon`。

## 验证

- `cargo test --workspace`：**206 passed / 0 failed / 0 warnings**（原 201 + 新增 5：`filedlg` 2、`pick_object` 1、`startup_path_never_substitutes_the_sample` 1、`plan_export_requires_a_fresh_solve` 1）。
- 手工/实机：
  - `palpa-gui /tmp/palpa-nonexistent-xyz.dwg` → stderr `找不到图纸文件：…`，exit 2，无窗口。
  - `PALPA_GUI_DEMO=tab_switch_check palpa-gui out/exp_space/t1-src.dwg` → PASS（见上）。
  - `PALPA_GUI_DEMO=plan_stale palpa-gui out/exp_space/t1-src.dwg` → 截图 20。
  - 无参数启动 → 截图 `out/gui-rea/21-sample-mode-flagged-title.png`（标题含「（样图）」，状态行「样图模式：未指定图纸路径…」）。

## 明确未做（不要当作已解决）

| 项 | 现状 | 说明 |
|---|---|---|
| **P0-C 撤销与持久化** | 已在批次 2 修复（见 [GUI-UX-ROUND2](GUI-UX-ROUND2.md)） | 本批未做时的状态：CADCraft 的 undo 快照只含画布 `Drawing` + 选区，原生 `cad_doc`、`objects`、`change_log` 不在其内，撤销/重做后另存 DWG 仍写出改后原生字段。ROUND2 加了与 undo/redo 栈对齐的原生快照日志（`palpa_tx!` 宏 + 原生-only 命令日志 + 对话框应用前快照），实机 `undo_check` 验证 undo/redo 与撤销后写盘重读均回到原值。 |
| 关闭确认里的 Save 分支 | 部分 | `closing.rs` 的 `Choice::Save` 同步检查 `!d.is_dirty()`；`pick_save` 返回 `None`，所以第一次会提示 "was not saved; it stays open"，下一帧 Palpa 才真正落盘（状态行给出已写出路径）。再次关闭可正常处理。需要接管关闭流程才能一致。 |
| 顶栏 CADCraft 保存提示语义 | 未改 | 保存后状态行给出路径；画布内只用 CADCraft 原生绘图命令绘制、未进 `cad_doc` 的实体不在 DWG 副本内（只在 `Drawing`），尚未在保存消息里逐项列出这类「仅画布可见内容」。 |
| 左栏「另存 DWG」选路径 | 未改 | 仍自动写 `<源名>_palpa.dwg`（非覆盖）；要选路径走 文件 ▸ 另存为 / ⌘S。 |
| 非 macOS 文件对话框 | 无 | `filedlg` 的 picker 在非 macOS 返回 `None`（保持原静默行为）。 |
| 方案过期后的画布视图 | 未清 | 过期方案的预览页签仍存在供查看（按设计），页签标题不含「过期」字样。 |
| P1-F 命令与反馈 | 未修 | 状态行截断、模式提示、中文输入法焦点竞争、搜索补全未动。 |
| 批次 3 布局精简 | 未做 | `show_toolsets/show_palettes/...` 的恢复布局试验、画布 60%/50% 目标未做。 |
| T1–T6 全量手测 | 部分 | 本轮做了 T1（打开路径/样图标识）、T5 的页签归属与过期导出、T3 的页签隔离；T1–T6 的完整手工走查（含关闭确认四入口、DIST 量净距、跨页撤销）仍需按交接单第 3 节录屏留证。 |

## 改动文件

- `crates/palpa-gui/src/filedlg.rs`（新）
- `crates/palpa-gui/src/main.rs`（`DocKind`/`DocStash`/`plan_params_sig`/`resolve_startup_path`、`sync_active_tab`/`adopt_tab_file`/`leave_tab_transient`/`process_file_requests`/`save_dwg_copy_to`/`export_canvas_dxf_to`、`plan_tab_ui` 过期门禁、`trace_plan_source`、空白点击清选、`main()` 启动路径与 FileBridge、demo 钩子 `plan_stale`/`tab_switch_check`、4 个单测）
- `crates/palpa-gui/src/live.rs`（`save_native_dwg_to`、`export_drawing_dxf_to`）
- `crates/palpa-gui/src/tianz_ui.rs`（`pick_object` 几何/多边形/偏好重写 + 单测）
- `docs/palpa-GUI.md`（十一版）、`README.md`
