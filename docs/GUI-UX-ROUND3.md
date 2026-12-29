# Palpa GUI 易用性批次 3 — 关闭确认接管 / 仅画布披露 / 撤销上限 / 反馈 / 精简布局

对应 [GUI-UX-HANDOFF](GUI-UX-HANDOFF.md) 的剩余项，接续 [GUI-UX-ROUND2](GUI-UX-ROUND2.md)。基线 `14fea81`，CADCraft 1.4.7。

## 1. 关闭确认接管（closing.rs「Save」分支）

**原状**：CADCraft 的 `closing.rs` 在 `editor.ui` 内同步处理「保存」——`qsave` → `pick_save` 返回 `None` → 判定未保存 → 提示 "was not saved; stays open"。保存永远不成立，且「保存」对原生 TCH 写回没有语义。

**语义决定**（写进弹窗提示）：关闭确认里的「保存副本并关闭」= **另写一份新文件并关闭页签**，永远不覆盖源图：

- 画布没有「仅画布实体」（见 §2）且有原生 `cad_doc` → 写 **DWG 副本**（`save_native_dwg_to`，原生 TCH 改写 + 全部画布图元，回读校验）；
- 否则（DXF 来源 / 方案预览页签 / 画布有仅画布图元）→ 写 **DXF**（全部画布图元，无原生 TCH）；
- 保存成功后把该页签标记为已保存（`st.saved = st.doc.clone()`），再交还引擎的关闭队列（`answer_close(Discard)`——文档此时已 clean，`close_front` 立即关闭并继续处理队列里下一个脏页签或退出流程）；
- 文件对话框取消 → 等同「取消」；保存失败（已存在/同名原图/无权限）→ 弹窗保留，状态栏给出原因，可重试或取消。

**实现**（`main.rs`）：

- `take_close_prompt()`：在 `ui()` 开头、`editor.ui` 之前检查 `editor.closing.is_some() && close_prompt().is_some()` → 把 `closing` 从引擎 `take()` 走（引擎自带英文弹窗不再出现），存进 `PendingClose { closing, title }`。重复的窗口关闭请求产生的引擎 prompt 被吞掉。
- `close_prompt_window()`：`egui::Modal`（阻塞式，底层页签/面板不可点）+ `canvas_click_or_place` 在 `pending_close.is_some()` 时直接返回；显示「保存副本并关闭 / 不保存并关闭 / 取消」，Esc = 取消；显示当前「保存」会产出什么格式，以及有仅画布图元时按图层列出。
- `handle_close_action()`：取消/不保存 → 把原 `Closing` 放回 `editor.closing` 再 `editor.answer_close(Choice::Cancel / Discard)`，队列与退出意图（`quit`）保持引擎原逻辑；保存 → `close_with_save()`（选格式 → 原生保存对话框 → `close_with_save_to()`）。
- `close_with_save_to(pc, path)`：显式目标路径的保存+关闭（供 demo 钩子绕过对话框测试）。

**证据**：`PALPA_GUI_DEMO=close_check`（真实 GUI 进程）：

```
CLOSE-CHECK applied=true dirty=true prompt_ok=true pending_ok=true saved_ok=true reloaded_faces=true docs_after=0 -> PASS
```

流程：墙参数改 280/280/高 3300（走对话框同一路径并令页签变脏）→ `request_close(Some(active))` 产生引擎 prompt 且标题匹配 → `take_close_prompt()` 后 `pending_close=Some`、`editor.closing=None` → `close_with_save_to(临时.dwg)` → 临时 DWG 写出并 `tianz::load` 重读同 handle 墙高 ≈ 3300 → 页签已关闭（`docs_after=0`）。

## 2. 「仅画布实体」核算与保存披露

- `live::uncaptured_canvas_entities(drawing, cad_doc, objects, sym_instances)`：Drawing 模型空间里 handle 不在 `cad_doc`、也不在 `objects[*].canvas_handles` / `sym_instances[*].canvas_handles` 里的实体，按图层计数。这类实体（典型：用 CADCraft 自带 `LINE`/`CIRCLE` 等命令画的）只存在于画布，**不进 DWG 副本，但进 DXF**。单测 `uncaptured_canvas_entities_lists_drawing_only_entities_by_layer`。
- 用于：`save_dwg_copy_to` / `save_dwg_copy` 成功消息末尾追加披露——0 个：「画布图元已全部包含/映射，无仅画布内容」；>0：「注意：画布另有 N 个仅画布图元（`图层×数量`…）不会写入 DWG 副本，需保留请用「导出 DXF」」；关闭确认弹窗的保存格式选择与黄色提示行。
- 已知边界：**原位修改**（CADCraft 命令改已有图元的几何/图层，handle 不变）检测不到——只按 handle 归属判断；这类改动在 DWG 副本里仍是原几何。列在「未做/限制」中。

## 3. 撤销日志内存上限与 Evicted 标记

- `JournalSlot::{Snap(NativeSnap), Engine, Evicted}`；`NATIVE_UNDO_CAP = 32`。每次推入新 `Snap` 后 `evict_old_native_snaps()` 把最旧的 `Snap` 改成 `Evicted`（计数仍占位，保持与引擎 undo 栈逐位对齐）。
- 撤销/重做走到 `Evicted`：不恢复原生状态（本来也没存），状态栏+历史明确警告「该步超出原生回滚深度（保留最近 32 步），原生 TCH 修改未能回滚/未重做，请核对后再另存」——不再静默不一致。
- `record_edit_undo` 额外处理 `UNDO Control::One`（栈被清到只剩 1 条）：`undo_native` 清空后挂本步 `pre`。
- **更正 ROUND2 说法**：`UNDO Back` / 撤销标记在引擎里是循环调用 `session.undo()`（每次 undo 缩小、redo 增长），日志逐级恢复是正确的，不需要特殊处理；只有 `Control::None/One` 清栈与 `marks.retain` 截断走「只截日志不恢复」。
- 残留：引擎 `MAX_UNDO = 2000` 时 `push_undo` 会从栈头丢弃最旧条目（长度不变，日志看不出位移）；32 步上限 + 一次会话 2000 次可撤销编辑才可能触及，未处理，列为已知边界。

## 4. P1-F 命令与反馈（本批做的部分）

- **模式提示**：命令栏新增橙色模式条——放置中显示 `● 放置中：<构件类型> · 已放置 N · Esc/右键退出`；转发 CADCraft 命令运行中显示 `● CAD 命令运行中（<id>）· Esc 取消`。
- **完整状态**：状态行仍单行截断，但悬停显示完整文本（`on_hover_text`）。
- **输入候选**：命令输入框非空时左侧上方弹出候选列表（最多 8 条；别名/中文名前缀优先，其次包含；每条带 `▌ 原生/工具接入` / `↗ 转发 CAD` / `○ 未接入` 标记），点击即填入并执行。
- Esc 退出顺序未变（放置 → 参数窗 → CAD 命令 → 面积累加）。
- **未验证**：中文输入法组合态下的 Enter 归属（egui 侧没有可自动触发的输入法事件）；需真人按交接单第 3 节手测。

## 5. 批次 3 布局：精简布局（可切换）

- 左栏标题右侧「布局:精简 / 布局:完整」按钮（运行时切换，`compact` 字段）；也可 `PALPA_GUI_COMPACT=1` 启动。
- 精简时：`ui.show_toolsets = false; ui.show_palettes = false`（收起 CADCraft 自带的工具集 / 图层·特性两个停靠面板，重复入口去掉）；Palpa 外栏换用独立面板 id（`palpa_tianz_tools_c` / `palpa_tianz_properties_c`，默认宽 220 / 276 而非 256 / 318），保留可拖拽。CADCraft 的工具栏、文件页签、命令行、状态栏全部保留（已核对 `chrome::title_and_toolbar` / `lib.rs::draw` 依赖，隐藏 dock 不影响菜单与快捷键）。
- `PALPA_GUI_WINDOW=1280x800` 固定窗口尺寸（默认仍最大化 1680×1000）；`PALPA_GUI_LAYOUT_PROBE=1` 打印实际画布/内容宽比。
- **实测**（同一张 `t1-src.dwg`、同一台机、1280×800 逻辑尺寸）：

| 模式 | 画布宽 | 内容宽 | 画布占宽 | 目标 |
|---|---:|---:|---:|---|
| 完整布局（现状） | 283 | 1280 | **22.1%** | — |
| 精简布局 | 784 | 1280 | **61.3%** | ≥60% ✓ |

`PALPA_GUI_WINDOW=1440x900` 在本机被屏幕宽度限制为内容宽 1352：精简下画布 856 → **63.3%**（编程请求 1440 无法在本机 1366 屏兑现，如实记录）。规划排房页在精简布局下同一组外栏宽度（784/1280 同比例），满足交接单规划 ≥50%。截图：`out/gui-rea/22-compact-1280x800.png`、`23-full-1280x800.png`。

**未做/限制**：这不是交接单设想的完整重排（顶栏页签分组、属性抽屉、多选共同字段编辑、命令搜索常驻等未做）；运行时点击「布局」按钮切换未单独截图验证（与 `PALPA_GUI_COMPACT=1` 走同一 `palpa_apply_layout` + 面板 id 切换路径）；高缩放与触控板未测。

## 6. 其它

- **左栏「另存 DWG」**：改为弹原生保存对话框（默认名 `<源名>_palpa.dwg`，自动落在源图目录/上次位置；填 `.dxf` 后缀则改导出 DXF）；取消则不写文件（macOS 不再静默自动命名）。非 macOS 回退旧自动非覆盖命名。
- **方案过期页签标题**：保存最近一次方案预览页签的 uid（`plan_preview_uid`），过期时页签标题加「（过期）」后缀（`refresh_plan_preview_title`），重新求解成功后恢复。
- 新增 `save_dwg_copy_dialog` / `do_save_dwg_to` / `do_export_dxf_to` 拆分，`save_dwg_copy` 仅留作非 macOS 回退。

## 7. 验证汇总

- `cargo test --workspace`：**207 passed / 0 failed / 0 warnings**（+1：`uncaptured_canvas_entities_lists_drawing_only_entities_by_layer`）。
- 实机钩子：`undo_check` PASS、`tab_switch_check` PASS、`plan_stale`（截图 20）、`close_check` PASS（本轮新增）、layout probe（1280/1440 两组）。
- 文档：`docs/palpa-GUI.md` 十三版、`README.md` 同步。

## 8. 仍未做 / 仍受限

- **T1–T6 完整人工录屏**：仍受辅助功能权限（`osascript System Events` 被拒 -10004）限制，只能做上述钩子 + 截图；手点按钮/中文输入法/真实对话框选择路径的路径未走。
- **原位修改检测（已修，后续轮次）**：`live::uncaptured_canvas_entities` 现在比较同句柄标准实体的几何签名（Line/LwPolyline/Circle/Arc/Text/MText），把「handle 不变、画布几何已改」的原位编辑按「图层（原位改动）」计入保存/关闭披露，单测覆盖；**`MAX_UNDO` 2000 位移**：原生日志上限 32 步先于引擎 `MAX_UNDO=2000` 触发 `Evicted` 警告，实际不会先撞 2000；**中文输入法 Enter**（§4）仍未做。
- **非 macOS 原生文件对话框**：仍无（目标平台只有 macOS arm64，无验证环境）。
- **完整布局重排**（§5 限制）。
- 关闭弹窗「取消 / 不保存」已补自动化钩子：`PALPA_GUI_DEMO=close_cancel_check` → `CLOSE-CANCEL-CHECK dirty=true pending_ok=true docs_after=1 -> PASS`；`close_discard_check` → `CLOSE-DISCARD-CHECK dirty=true pending_ok=true docs_after=0 -> PASS`（此前仅代码审阅）。
