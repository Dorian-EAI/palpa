# 墙宽编辑事务（P0）与几何复核（P0）交付记录 — 2026-12-29

对应 [SCENE-HANDOFF](SCENE-HANDOFF.md) §5 的两项 P0（主工程负责人）：**编辑事务**与**几何复核**；同时补记 `palpa-GUI.md` 十四版（精简布局默认）。几何复核的案例与人工标注见 [SCENE-GEOMETRY-REVIEW](SCENE-GEOMETRY-REVIEW.md)，案例包在 `docs/scene-review/`。

## 1. 抽取：`palpa-edit` 新 crate（GUI 与 MCP/CLI 共用同一操作）

| 模块 | 内容 | 谁在用 |
|---|---|---|
| `scene_input.rs` | 从 `mcp.rs` 整体迁出：`Object`/`Doc`/`load_doc`/`space_input`/`select_space_objects`/`Skipped`/`SpaceInput`、`scene_from_path`/`scene_from_input`（未打补丁源图、2 mm 容差） | MCP `cad_scene`/`cad_edit`、CLI `space --scene-out`/`scene-review`/`edit`、tx 校验 |
| `wall.rs` | `model_segments`/`dominant_side_cluster`/`measure_side`/`measure_wall_faces`/`move_wall_face_lines`/`transform_drawing_entities` 与共享操作 **`apply_wall_width(doc, drawing, schema_dir, handle, new_faces, new_height)`**：把已验证的 `TDbWall.faces`（blob `0x45`/`0x4d`）与墙高写入原生 blob（自校验 `patch_custom_entity`），同时原地移动底图两侧面线 | GUI 墙体对话框（偏心/独立左右宽）、CLI/MCP 居中事务 |
| `tx.rs` | 文件级事务 `apply_wall_resize(WallResizeRequest)`：基准校验、预演摘要校验、journal 幂等、原子写、重开校验 | CLI `palpa edit wall`、MCP `cad_edit`（op=`wall_resize`） |
| `lib.rs` | `sha256_hex`、`space_revision`（与 `palpa space`/`cad_scene` 同一摘要口径） | 全部 |

- `palpa-gui/src/live.rs`：旧的 `model_segments`/`dominant_side_cluster`/`measure_wall_faces`/`move_wall_face_lines`/`transform_drawing_entities` 改为 `palpa_edit::wall` 的薄封装（`TchObject` 字段仍由 GUI 维护）。
- `palpa-gui/src/main.rs::after_object_edited_with_pre`：墙体分支改为调用共享 `apply_wall_width`；成功后把返回的 `blob_hex` 写回 `objects[i].fields["blob_raw"]`，并跳过旧的 `patch_native_for_object` 路径。GUI 原生写回从「只写轴/高、faces 保持旧值」升级为「faces + 高 + 轴一起写」，与 MCP 事务完全同源。
- `crates/palpa-cli/src/mcp.rs`：删除本地 `Object/Doc/load_doc/space_input/select_space_objects`，改为 `palpa_edit::scene_input` 导入；`cad_scene` 行为不变。

### 面线移动的安全规则（修复真实图上的折线畸变）

真实样图里墙面线常是房间闭合轮廓的 **LwPolyline**（如 `0xFF9E5` 南面 = `0x10A9CA`，一个 4 顶点矩形）。旧逻辑按「沿墙纵向 ±250 mm 窗口」移动顶点，会把矩形北边只移一个端点，变成斜线。现在：

- `LINE`：只有**两个端点都落在本墙跨度内**（`t ∈ [-250, l+250]`）才移动；跨墙共享线（一端在外）整条不动，该侧报 `null`。
- `LwPolyline`：移动该偏移上的**整条共线顶点串**（矩形整边平移，相邻边自然伸缩），不再歪斜。
- 只匹配到一侧就只移一侧；两侧都没匹配才返回错误。结果里每侧都有 `from`/`to`/`handles`，未匹配为 `null`，不编造。

## 2. 编辑事务（`palpa edit wall` / MCP `cad_edit`）

```
palpa edit wall <dwg> --out <new.dwg> --wall <id|handle> --thickness <mm>
    --base-revision <scene revision> --confirm-preview <preview after.revision> --operation-id <id>
```

| 规则 | 实现 |
|---|---|
| 操作 | 仅 `wall_resize`：以原轴线为中心，`left = right = thickness / 2`（与预演一致，偏心墙重新居中）；`thickness ∈ (0, 10000]`。 |
| 基准版本 | `base_revision` 必须等于对源图新鲜计算出的场景 `revision`，否则 `REVISION_CONFLICT`；读源图前后再比一次源摘要，中途被改也拒绝。 |
| 确认预演 | `confirm_preview` 必须等于对同一墙+厚度新鲜预演的 `after.revision`，否则 `PREVIEW_MISMATCH`（`after.revision` 只是假设结果，不能当基准）。 |
| 操作 ID 幂等 | journal `<out>.ops.json`（`palpa.edit.journal/1`）按 `operation_id` 记录 `request_digest`（源摘要+墙+厚度+基准+预演+ID）与结果：同 ID 同参数 → 返回记录结果 `replayed:true`，**不碰输出文件**；同 ID 不同参数 → `OPERATION_CONFLICT`；输出缺失 → `OUTPUT_MISSING`。 |
| 另存不覆盖 | `out` 必须不存在且不等于源图（`OUTPUT_IS_SOURCE` / `OUTPUT_EXISTS`）；源图字节全程不变。 |
| 失败整体回滚 | 全部改动在内存 `CadDocument` 上完成 → 写临时文件（`.<name>.tmp-<pid>`，`TempGuard` 出错即删）→ 重开校验全部通过才 `rename` 到 `out`，再原子写 journal；任何一步失败：无 `out`、无 journal 条目、临时文件清理、源图不动。 |
| 重开校验（提交前） | ① 原生字段：重开 DWG 解码目标墙 `blob_raw`，`faces == [t/2, t/2]`、墙高与轴线不变；② 墙线：被移动的面线句柄在重开图中仍存在，`measure_side` 重测匹配侧偏移 == 目标（±0.5 mm）；③ 宿主关系：`host_wall_id` 指向该墙的洞口句柄集合前后一致；④ 全场景：重开图重建场景（归一化去源摘要 ID 后）与预演期望场景的 `walls/openings/rooms/issues/skipped` 逐项相等。 |
| 权限 | MCP：`viewer` 拒绝（`PERMISSION_DENIED`），`planner`/`admin` 可调用；沿用 `--auth/--token`、`--principal/--acl`。CLI：本地命令。 |

结果 JSON（`text` 与 `structuredContent` 同值）：`operation_id / applied / replayed / out / out_sha256 / bytes / source_sha256 / base_revision / preview_revision / wall_before / wall_after / face_lines{moved,matched_sides,left,right,canvas_entities,native_entities} / native{changed_fields,faces_mm,height_mm,axis} / hosts{wall_id,before,after} / verified{native_faces,face_lines,hosts_preserved,scene_matches_preview} / journal`。

### 实测（真实样图 `out/exp_space/t1-src.dwg`，`0xFF9E5` 200→300 mm）

- `tools/check-edit-mcp.py`（独立 stdio 进程）：`PASS 0xFF9E5 thickness 300.0 rooms 33 -> 33 hosts 1 face_sides 1`。覆盖：viewer 拒绝、`REVISION_CONFLICT`、`PREVIEW_MISMATCH`、`OUTPUT_IS_SOURCE`、拒绝路径不产生输出、成功 `verified` 全 true、源图摘要不变、重复请求 `replayed:true` 且输出字节/mtime 不变、`OPERATION_CONFLICT`、`OUTPUT_EXISTS`、`cad_scene` 重读输出墙 `left_mm/right_mm = 150/150` 且轴线不变。
- `palpa edit wall …` 实际结果：`verified` 四项全 true；`face_lines.matched_sides = 1`（`0xFF9E5` 只有南侧面线 `0x10A9CA`，北侧底图无面线，如实 `left: null`），`right.from 100.0 → to 150.0`，`native_entities 1 / canvas_entities 1`；`hosts.before = hosts.after = ["0xFF9CD"]`；输出 441,464 B。
- 重开输出 `palpa space`：146 墙 / 40 洞口 / 33 房间；`room#2` 19.90 → 19.84 m²，与预演一致。
- GUI 同源验证：`PALPA_GUI_DEMO=undo_check` → `PASS`（应用墙宽/高→撤销→磁盘重读墙面还原→重做）；`PALPA_GUI_DEMO=close_check` → `PASS`（保存副本→重读同 handle 墙高）。
- 全工作区测试 **218 passed / 0 failed / 0 warnings**（新增 `palpa-edit` 3 项、`scene` 分类 1 项、`space` 薄墙/手工补线 2 项、`scene_review` 1 项；`mcp` 工具计数 10 个 `cad_*`）。

## 3. 几何复核（P0）

工具 `palpa scene-review <dwg> --wall <id|handle> --thickness <mm> --out <dir>`：只读，输出 `overlay.svg`（旧红/新蓝/待确认橙圈/加厚墙面橙框/图例）、`review.json`（`palpa.scene.review/1`：预演摘要 + 分类）、`review.md`（报告骨架）。

`palpa-plan::scene::classify_rooms(before, after, wall_id)`：按多边形重叠（确定性栅格，IoU）把移除/新增房间分组为 `boundary_change`（1:1）、`split`/`split_child`（1→N）、`merge`/`merge_part`（N→1）、`vanished`、`new_unmatched`；除高置信 1:1（IoU ≥ 0.8）外一律 `pending_confirmation: true`；距墙轴线 > 1500 mm 的任何变化进 `anomalies`（`distant_room_changed`）。房号 `space_ref` 会随重建顺序重排，分类只看多边形。

三个真实案例（详见 [SCENE-GEOMETRY-REVIEW](SCENE-GEOMETRY-REVIEW.md)）：`0xFF9E5` 200→300（28 不变 / 5 对 1:1 / 0 待确认 / 0 异常）、`0xB57F8` 薄墙 100→200（33 全不变）、`0xFFB87` 偏心宿主墙 0/100→100/100（33 不变 + 1 新条带 `new_unmatched` 待确认）。

## 4. 未做与限制

- **只支持 `wall_resize` 一种操作**；其它字段（洞口、柱、文字、楼梯等）的写回仍在 GUI 内，未进事务层；GUI 仍是独立撤销日志（32 步），与 CLI/MCP journal 不互通。
- GUI 对话框仍允许偏心左右宽（独立输入）；只有事务固定居中。`apply_wall_width` 本身接受任意 `[left, right]`，偏心策略在调用方。
- 面线移动依赖底图面线与轴线的共线聚类（5 mm 分箱、±600 mm 搜索）；跨墙共享 LINE 不移动（该侧 `null`）；接缝处的面线截断/台阶不在自动分类里标记（`0xFF9E5` 案例的 `room#7` 东端 200×200 mm 台阶由人工标注记录）。
- 事务 journal 是输出旁的 `.ops.json`（一个输出文件对应一条操作链，后续操作需另存新文件并用新基准）；没有跨进程锁；`base_revision`+源摘要只防源图被改，不防同一输出目录并发写不同文件。
- MCP 仍固定未打补丁源图与 2 mm 容差；`cad_scene` 按类返回不分页；大图未测耗时/字节。
- 自动分类的 IoU/重叠为栅格估计；`anomalies` 只按距墙距离判定，不做拓扑影响传播。
- 未做 Antara 侧 Scene IR 映射（P0 另一负责人）与稳定 ID（P1）、按对象查询（P1）。
