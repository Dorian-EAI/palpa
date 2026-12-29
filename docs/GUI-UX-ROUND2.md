# Palpa GUI 易用性批次 2 — P0-C 撤销与原生写回同步

对应 [GUI-UX-HANDOFF](GUI-UX-HANDOFF.md) 的 **P0-C（撤销与持久化）**，接续 [GUI-UX-ROUND1](GUI-UX-ROUND1.md)。基线 `36b2c51`，CADCraft 1.4.7。

## 问题

CADCraft 的撤销/重做快照（`DocState.undo: Vec<Snapshot>`）只含画布 `Drawing` + 选区；Palpa 的原生 `cad_doc`（acadrust `CadDocument`，承载 TCH 自定义记录改写）、`objects` 列表、`change_log` 都不在快照内。结果：**撤销后画布看起来恢复了，但「另存 DWG」写出的仍是改后的原生字段**（交接单 T3 的三种路径里「撤销后保存」会得到新值）。

## 方案：并行原生日志（按 tab、与引擎 undo/redo 栈等长对齐）

- `NativeSnap { objects, cad_doc, change_log, native_patch_count, sym_instances }`：一个 tab 的原生状态快照（`CadDocument: Clone`、`TchObject` 加 `#[derive(Clone)]`）。
- 每个 tab 两条日志 `undo_native: Vec<Option<NativeSnap>>`、`redo_native: Vec<Option<NativeSnap>>`，与 `DocState.undo` / `DocState.redo` **逐位对齐**（进 `DocStash`，切页签一起搬）。
- **`palpa_tx!` 宏**：把全部 **30 处** `live::edit_drawing_tx(&mut self.editor.session, label, |d| …)` 调用点机械替换为 `palpa_tx!(self, label, |d| …)`。展开为：先 `sync_undo_state()` 对齐 → 取 `NativeSnap` → 跑 `edit_drawing_tx`（引擎推入 1 条 undo）→ `record_edit_undo(ok, before_len, snap)` 把快照挂到新条目上。画布编辑与原生写回（`after_object_edited` 里 tx 之后的 `sync_object_native` / `patch_native_for_object`、`delete_selected_confirmed` 里 tx 之后的 `remove_native_entity`、放置后的 `clone_native_instances_for_new_range`）都发生在同一操作里，所以撤销恢复的 pre 快照同时覆盖画布与原生变化。
- **只改原生、不改画布的命令**（3 处，无 `edit_drawing_tx`）：`apply_native_quick_edit`（原生字段改写）、`sort_room_numbers`（`TCH_SPACE.s150` 重排）、`align_column_to_wall`（柱齐墙边）→ `record_native_only_undo(label, pre)`：推入一条同画布内容的 undo 条目（这样 Ctrl+Z 会经过它）+ 记录 pre 快照。
- **对话框应用（关键陷阱）**：`show_dialog` 原来在内部 `apply_dialog` 改 `objects[i]` 之后才让 main 调 `after_object_edited`，快照会取到「对象已改、原生未改」的中间态。改为 `show_dialog` 不再应用参数，只返回 `DialogFrame.apply_request`；main 在调用 `apply_dialog` **之前** `capture_native_snap()`，成功后再 `after_object_edited_with_pre(selected, Some(pre))`（旧 `after_object_edited` 保留为薄包装，供 demo 钩子用）。
- **同步时机** `sync_undo_state()`：`ui()` 开头、`editor.ui()` + `process_file_requests()` 之后（CADCraft 的 Ctrl+Z / 菜单 / 命令行的 undo/redo 在 `editor.ui` 内完成）、`palpa_tx!` 与 `record_native_only_undo` 内部。规则：
  - `undo` 缩小且 `redo` 增大 → 弹出日志条目；`Some(snap)` 则先把当前状态记到 `redo_native` 再恢复快照，`None` 则只推 `None`；
  - `redo` 缩小且 `undo` 增大 → 反向恢复；
  - 栈被清空 / undo marks 截断（len 缩小但 redo 未同步增长）→ 仅截断日志，不动原生状态；
  - 引擎自己推的条目（CADCraft 原生命令）→ 补 `None`（原生不变）。
- 恢复快照时 `restore_native_snap`：换回 `objects/cad_doc/change_log/native_patch_count/sym_instances`，越界的选中清空，关掉指向旧对象的确认删除/参数窗。

## 证据

`PALPA_GUI_DEMO=undo_check`（实际 GUI 进程内执行，日志 `/tmp/palpa-undo.log`）：

```
UNDO-CHECK applied=true changed=true undo_ok=true disk_undo_ok=true redo_ok=true -> PASS
```

流程：取启动图第一面原生墙 → `WallParams` 改左/右宽 260、墙高 3600 → `apply_dialog` + `after_object_edited_with_pre`（与点「确定」同一路径）→ 记下改前/改后 `fields` JSON 与整份 `cad_doc` → `session.undo()` + `sync_undo_state()`：

- `undo_ok`：`objects[i].fields` 回到改前 JSON，且 `cad_doc == before_doc`（整个 acadrust 文档逐字段相等，说明被重编码的 `TCH_WALL` 记录恢复了原值）；
- `disk_undo_ok`（T3「撤销后保存」）：把撤销后的 `cad_doc` 用 `save_native_dwg_to` 写出临时 DWG 并用 `tianz::load` 重读，同 handle 的墙 `faces` 等于原值（不是 260/3600）；
- `redo_ok`：`session.redo()` + `sync_undo_state()` 后 `objects[i].fields == after_fields` 且 `cad_doc == after_doc`。

`cargo test --workspace`：**206 passed / 0 failed / 0 warnings**（P0-C 是 GUI 事件循环里的行为，用上面的实机钩子验证；原有 206 项单测全过，说明 30 处事务改写和 `show_dialog` 拆分没有回退参数应用/放置/原生写回逻辑）。

## 已知边界（如实列出）

- **内存开销**：每个可撤销的画布/原生编辑在日志里保存一份 `cad_doc` 全量克隆（`objects` 也已克隆）。样例图（t1-src 259 对象 / space-base 352 对象，~0.4 MB DWG）下可接受；大图 + 几十步撤销会显著吃内存。没有设上限：超限丢弃旧快照会让更早的撤销静默不一致，宁可保留（后续可换增量记录）。
- **`undoctl` marks / 撤销分组**：引擎的 marks 截断或 `Control::None/One` 清栈只同步截断日志，不恢复原生状态（这类操作 Rare，且 CADCraft 自己也会丢画布快照，行为一致）。ROUND3 更正：`UNDO Back`/撤销标记在引擎里循环调用 `session.undo()`，日志本来就能逐级恢复；ROUND3 另补了 `Control::One` 清栈处理与 32 步内存上限。
- **原生-only 撤消条目**：用 `edit_drawing_tx(|_| true)` 推一条「同画布」的 undo 条目，所以 Ctrl+Z 会先经过它（视觉无变化，但原生对象回滚）。
- **`sym_instances` 纳入快照**：符号/标高操作的撤销会一并恢复符号实例记录；`sym_instances` 的还原只覆盖本 tab 的列表，画布上的几何由引擎快照恢复。
- **关闭确认里的 Save 分支**仍未接管（CADCraft `closing.rs` 的 `Choice::Save` 同步检查 `!is_dirty()`，而 `pick_save` 返回 `None`）：第一次仍可能提示 "was not saved; it stays open"，下一帧 Palpa 才真正落盘。见 ROUND1 未做清单。
- **纯 CADCraft 画布实体**（用户用 CADCraft 原生命令直接画的 LINE 等）不在 `cad_doc` 里，因此不在「另存 DWG」副本中；保存消息还没有逐项列出这类「仅画布可见」内容。
- P1-F 输入反馈、批次 3 布局精简 仍未做。

## 改动文件

- `crates/palpa-gui/src/tianz.rs`（`TchObject` 加 `Clone`）
- `crates/palpa-gui/src/tianz_ui.rs`（`DialogFrame` 去掉 `applied`、新增 `apply_request`；`show_dialog` 不再自行 `apply_dialog`，改为把待应用对话框交回调用方）
- `crates/palpa-gui/src/main.rs`：`NativeSnap`、`palpa_tx!` 宏、`capture_native_snap`/`restore_native_snap`/`sync_undo_state`/`record_edit_undo`/`record_native_only_undo`、`DocStash`/`PalpaWindow` 的 `undo_native`/`redo_native`、`after_object_edited_with_pre` + 对话框应用前快照、3 处原生-only 命令接入日志、全部 30 处事务调用点改用宏、demo 钩子 `undo_check`
- `docs/palpa-GUI.md`（十二版）、`README.md`
