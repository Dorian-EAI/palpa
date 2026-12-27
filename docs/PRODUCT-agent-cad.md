# Palpa — Agent 原生的 CAD / 天正

**名字**：Palpa ｜ **全称**：**P**arametric **A**gent for **L**ayout **P**lanning & **A**nalysis
**本义**：拉丁 `palpare`「触摸、抚过」；秘鲁 Palpa 高原上的地画（geoglyphs）——铺在平地上的线条画。
**一句话**：**命令即 API 的 CAD 内核**——agent 不需要 GUI，只用结构化命令就能读、查、改、造图纸，而且每一步都能被验证。
**tagline**：`Palpa — touch the plan.`
**命令**：`palpa` ｜ **包名**：crates `palpa`、npm `palpa`（两个注册表都空）

## 1. 为什么现在做

- 天正数据已经能读：`palpa` 能把 20 份真实图纸的 51 个 `TCH_*` 类、28,064 条记录切出来，洞口/文字的放置点已用 `_t3` 逐位验证。
- 格式知识有了生产线：REA 负责把 ARX 的 `dwgInFields` 变成带证据的 schema，运行时只读 schema，不依赖 REA。
- 现有 CAD 的接口都是给人用的：AutoCAD 靠 GUI/COM（Windows + 授权 + 界面），天正更封闭，agent 既看不见也点不到。**"给 agent 用的 CAD"目前是空的。**

## 2. 五条产品原则

1. **一切皆命令**：没有只能在 GUI 里完成的操作。绘图、改属性、查关系、导出，都是命令。
2. **命令有契约**：每个命令有 JSON Schema、稳定 id、明确单位（mm）、幂等、结果确定性。
3. **结果自带证据**：每条命令返回"改了哪些对象、前后差异、验证结论"，而不是一句 `ok`。
4. **可预演、可回滚**：`dry_run` 先返回计划，`transaction` 提交/回滚，agent 敢动手。
5. **错误是结构化的**：`code + message + hint + 可选修复命令`，agent 能自己纠错。

## 3. 分层

```
L4  agent 适配   MCP server / CLI / HTTP；能力清单 + 工具描述
L3  命令面       read / query / edit / create / measure / verify / export
L2  会话模型     document、transaction、stable object id、单位与坐标系
L1  CAD 基座     palpa-cad（cadcraft-doc）：图层 / 块 / 变换 / 实体 / CoW 快照
                 └ bridge：acadrust 实体流 → Drawing；dxf feature：cadcraft-io 写/读 DXF
L1b 语义 IR      Wall / Opening / Column / Text / Axis + 天正属性表
L0  格式层       palpa：DWG 解析、类体切分、TDb 字段解码（schema 驱动）
        ▲
        └── REA：把 ARX 变成 schema 的生产线（离线，不参与运行时）
```

关键边界：**L0/L1 只解决"读对"，L2/L3 才解决"好用"**。现在的位置在 L0→L1，L1 的桥接与 DXF 出口已通（样例 01：模型 1,100→1,100，`t1-src` 模型 315→315、块 4,659→4,658）。

## 4. 命令面（MVP 草案）

| 组 | 命令 | 说明 |
|---|---|---|
| read | `doc.open` `doc.list` `obj.get` | 打开/枚举/取对象，返回 IR |
| query | `q.find` `q.near` `q.by_prop` | 按类型、范围、天正属性查 |
| measure | `m.distance` `m.area` `m.intersect` | 几何度量，单位 mm |
| edit | `e.set_prop` `e.move` `e.copy` `e.delete` | 在 IR 上改，带事务 |
| create | `c.wall` `c.opening` `c.text` | 造对象（先只支持基础类型） |
| verify | `v.roundtrip` `v.oracle` `v.diff` | 复现性 + 语义 + 变更 diff |
| export | `x.json` `x.dxf` | 先 DXF（可被天正/AutoCAD 打开验证） |

每个命令的返回统一为：

```json
{ "ok": true, "changed": ["0x2A"], "evidence": {...}, "diff": {...}, "verify": {...} }
```

## 5. 为什么先 DXF、不先 DWG

- DWG 写回要完整 serializer + 天正对象兼容，风险高、验证难。
- DXF 能被天正/AutoCAD 直接打开，**人眼 + 我们的 oracle 双重验证**，闭环快。
- 等字段覆盖足够、schema 晋级 `confirmed`，再把 DXF 模型映射回 DWG。

## 6. 里程碑

| 阶段 | 内容 | 出口条件 |
|---|---|---|
| M0 读 | DWG 解析、类体切分、schema 解码 | 已完成：有样本的 18 个 `TCH_*` 类全部 confirmed（1027），AC1018 六类补齐，v9/s16 八类 259/259；`verify`（位级）+ `oracle`（语义）双门 |
| M1 查 | `doc.* / q.* / m.*` + MCP server | **进行中**：`palpa mcp` 8 个只读工具（open/list/get/query+半径/stats/distance/measure/bbox），真实图纸 259/259 verified；墙轴几何已进 Rust（`wallgeom.rs`，ARX blob 反混淆），度量=墙长/墙面积/洞口面积/包围盒；仍缺属性表透出 |
| M2 改 | IR 编辑 + 事务 + DXF 导出 | **DXF 与预览已交付**（`palpa dxf` 两个独立读取器回读一致；`palpa preview` 出白底 PNG/SVG/PDF）；编辑事务待做。出口条件不变：改一段墙后在 AutoCAD 里打开、几何一致 |
| M3 造 | `c.wall / c.opening` 从零建图 | 生成一张可被天正打开的平面图 |
| M4 回写 | DWG/TDb 写回 | 天正打开无报错，属性表完整 |

## 7. 成功度量

- **字段覆盖**：每个类 `verified` + `oracle` 双门通过的比例。
- **命令覆盖**：agent 完成一个真实任务（如"把 1 号户型的门都改成 1000 宽"）所需命令是否齐备。
- **任务成功率**：给定自然语言任务，agent 仅用命令完成的比例；失败必须能归因到某个结构化错误。

## 8. 风险

| 风险 | 应对 |
|---|---|
| 天正写回涉及格式兼容与法律边界 | 只做互操作；不绕过加密/授权；写回放最后 |
| 字段覆盖不足 | schema 带证据 + 双门；未覆盖的类显式拒绝，不猜 |
| agent 误操作 | 事务 + dry_run + 变更 diff，破坏性命令二次确认 |
| 坐标系/单位混乱 | IR 强制 mm + 世界坐标，转换只在边界发生 |
| GUI 依赖偷偷回来 | 任何功能先在命令面实现，可视化只是消费者 |

## 9. 与现有资产的关系

- `palpa`（本仓库）：L0/L1 的实现与验证工具，继续按 REA 证据流推进。
- `rea`：schema 生产线，离线用；产物是 `schema/classes/*.toml` + 反编译证据。
- 未来的产品：在 `palpa` 的 IR 上长出 L2/L3/L4，先以 MCP server 形态出现，再考虑编辑器。
