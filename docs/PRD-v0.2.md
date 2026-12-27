# Palpa PRD — 给 agent 用的天正 DWG 工具

- 版本：v0.2（2026-12-27，合并 Windows 线后）
- 状态：M0/M1 已交付，M2（agent 工具面）进行中
- 相关文档：[REA 逆向报告](./REA-REPORT.md) · [ARX 反编译报告](./ARX-REPORT.md) · [产品方向](./PRODUCT-agent-cad.md)

## 一、定位

**Palpa 不是 agent，是 agent 的操作面。**

它不对话、不规划、不自主决策；它提供一组确定性的 CAD 命令，让上层 agent 能读、查、量、改天正图纸，并且每一步都能被验证。智能来自 agent，可靠性来自 Palpa。

一句话：**把天正 DWG 读成可验证的结构化数据，并以 agent 友好的命令面暴露出来。**

## 二、背景

天正建筑（TArch）把墙、门窗、柱、楼梯存成 AutoCAD 自定义对象（`TCH_*` / `TDb*`）。没有天正环境时，这些对象在 AutoCAD 里只是 proxy 图形加一句"缺乏解释器天正图形看不见"，数据不可读。现有做法要么装天正（Windows + 授权），要么人工导出 `_t3`（有损、不可批量）。

目标用户手里常有一批这样的图纸（设计院归档、户型库、图纸数据平台），需要在不装天正的前提下批量拿到几何与属性——现在还要再加一类用户：**替人操作这些图纸的 agent**。

## 三、用户与场景

| 用户 | 场景 | 关键诉求 |
|---|---|---|
| Agent（一等公民） | "这个户型有多少门、总面积多少、把 1 号户型的门都改成 1000 宽" | 工具少而深、返回值自带证据、错误结构化 |
| 图纸数据平台开发者 | 批量把户型图转成结构化数据 | 吞吐、稳定、字段可解释 |
| 设计院 IT | 归档图纸检索/统计（墙长、洞口面积） | 不装天正、可审计 |
| 独立开发者 | 户型分析/可视化产品 | 轻量库 + CLI，可嵌 Rust |

## 四、目标与非目标

目标：

1. 任意天正图纸，列出全部天正类与实例数（不依赖类号）。
2. 每个类有可复验的 schema；每条字段写清证据来源（ARX 偏移 / oracle 分子分母）。
3. 墙 / 洞 / 柱 / 文字能产出稳定 IR。
4. 命令面适合 agent：一次调用一个意图、结果带 verification、错误带 hint。
5. 全过程无 Windows 依赖；失败说清原因（版本、类、字段）。

非目标（当前版本）：

- 不做对话式 agent、不做自然语言接口、不做自主规划。
- 不做 GUI。
- 不做 DWG 写回（先走 DXF）。
- 不追求覆盖天正全部 51 个类，只做建筑主体。

## 五、功能需求

### P0 格式层（已交付）

| 编号 | 需求 | 验收标准 | 状态 |
|---|---|---|---|
| F1 | `scan`：列出天正类与未知类记录 | 20 份样本跑通（51 类、28,064 条记录） | 已交付 |
| F2 | `filer`：类体取值流 | 6 份 AC1027 共 4,328 条，0 失败 | 已交付 |
| F3 | `body`：类体主/字符串/句柄三流切分 | 样张 01 259/259 | 已交付 |
| F4 | `native`：`_t3` 几何导出（oracle） | 样张 01 3,336 实体 | 已交付 |
| F5 | `decode` / `roundtrip`：schema 驱动解码与逐位复验 | `equal=true` 才允许采用 | 已交付 |
| F6 | `ir`：只接受 confirmed schema | hypothesis/partial 被拒绝 | 已交付 |
| F7 | schema 注册表（TOML）+ 加载校验 | 非法 schema 加载即报错 | 已交付 |

### P1 证据层（已交付）

| 编号 | 需求 | 验收标准 | 状态 |
|---|---|---|---|
| F8 | `verify`：整目录回环质量表 | 每类一行 bodies / equal / differ / bits | 已交付；1027 六图 826/826，`s01` 259/259，v9 259/259 |
| F9 | `oracle`：解出坐标与 `_t3` 放置点比对 | 输出 bodies / verified / insert / hit | 已交付；洞口 40/40、文字 30/30、柱 23/23 |
| F10 | `diff`：两图类体按句柄逐位差分 | 输出首个差异位 | 已交付；自比 40/40 |
| F11 | `export`：批量解码成 JSON | 只导出回环通过的变体，未通过显式标注 | 已交付；`s01` 259 verified / 0 unverified |
| F12 | 版本门 | `versions` 不含当前版本时拒绝解码 | 已交付（AC1018 反例驱动） |
| F13 | ARX 反编译管线 | 真实 ARX → `dwgInFields` 字段序 → TOML | 已交付：本机 T20V8 `tch_kernal.arx`，18 类 1027 + 6 类 1018 + 8 类 v9 |

**schema 覆盖现状**：34 份 TOML；有样本的 18 个 `TCH_*` 类全部 `confirmed`（AC1027）；AC1018 六类（`TCH_*.1018*.toml`）；T20V8 重存的 v9/s16 八类（`*.v9.toml`，主流 + text 双流）。

### P2 Agent 工具面（进行中）

| 编号 | 需求 | 验收标准 | 状态 |
|---|---|---|---|
| F14 | `palpa mcp`：stdio MCP server | 工具可被发现、可调用、返回 JSON | 已交付 8 个只读工具 |
| F15 | 度量：墙长/墙面积/洞口面积/包围盒 | 在真实图纸上给出带 basis 的数字 | **已交付**：134 条墙 225,438 mm；40 个洞口 98.8 m²；bbox 附 extremes |
| F16 | 空间查询：窗口 + 半径 | `near(x,y,r)` 按距离排序返回 | 已交付（`cad_query` 的 `near_x/near_y/radius`） |
| F17 | 属性表与样式暴露 | `门窗用途`、`门口线偏移距离`、图层/样式进入 IR 与工具 | 待做 |
| F18 | DXF 导出 | 导出的 DXF 能在天正/AutoCAD 打开且几何一致 | **已交付**：`palpa dxf <dwg> --out x.dxf`；样例 01 `_t3` 模型 1,100→1,100；`t1-src` 模型 315→315、块 4,659→4,659、149 块；acadrust 独立回读 4,974 条 = 桥接映射总数，逐类型一致；**ezdxf 1.4.5 严格读：audit 0 error / 0 fix**；源图 4,603 条 native 实体全部导出（另加 371 个 ELLIPSE）；保留源版本头与图层/线型/文字样式表。已知损失：仅被未映射 DIMENSION 引用的 29 个 `*D*` 尺寸定义块在写出时被裁剪 |
| F19 | 编辑事务 | `dry_run` → 提交 → `diff` / 回滚令牌 | 待做 |
| F19c | CAD 基座（`palpa-cad`） | 图层/块/变换/实体/CoW 快照可用，天正依赖的块参照能落地 | **可行性与桥接均已验**：`cadcraft-doc` 1.4.7（MIT/Apache）；1,100 模型 + 2,665 块内实体落入 `Drawing`，handle 保号；块归属取自 `BlockRecord::entity_handles`，块名大小写不敏感（DWG 里是 `*MODEL_SPACE`） |
| F18b | 预览出图 | 不装 CAD 也能看见图纸 | **已交付**：`palpa preview <dwg> --out x.png/svg/pdf`；白底 2400×1600，按几何范围取景（可用 `--window x0,y0,x1,y1` 覆盖） |

**MCP 工具清单（当前 8 个）**：`cad_open`、`cad_list`、`cad_get`、`cad_query`、`cad_stats`、`cad_distance`、`cad_measure`、`cad_bbox`。

### P3 写回（远期）

| 编号 | 需求 | 验收标准 |
|---|---|---|
| F20 | DWG/TDb 写回 | 天正打开无报错，属性表完整 |

## 六、契约

### CLI

```
palpa scan|filer|body|native|verify|export|oracle|diff|dxf|preview|mcp ...
palpa decode  <class> --hex @blob --version 1027
palpa roundtrip <class> --hex @blob --version 1027
palpa ir      <class> --hex @blob --version 1027 --handle N --layer L
palpa dxf     <dwg> --out <file.dxf> [--json report.json]
palpa preview <dwg> --out <file.png|svg|pdf> [--window x0,y0,x1,y1] [--json report.json]
```

`--version` 接受 `1018` / `1027` / `1027v9`；`1027v9` 只选择 v9 变体，数字部分仍按 1027 解析。

### MCP 工具返回

每个工具返回 JSON 文本；几何量必须带 `basis`（证据来源），可度量对象带 `verified`，列表类结果带 `count`，错误走 `isError: true` + 可读原因。

```json
{ "kind": "wall_length", "unit": "mm", "count": 134, "total": 225438.45,
  "basis": "TDbWall v=10 blob axis (ARX-confirmed; T3 oracle start 54/134, end 55/134)",
  "objects": [{ "handle": "0xB57F8", "layer": "WALL", "length_mm": 4680.0, "verified": true }] }
```

### schema（`schema/classes/<class>.toml`）

必填：`schema`、`class`、`status`、`fields`。字段：`name`、`type`、`reader`、可选 `if`、`repeat`、`length`、`default`、`fields`、`doc`。

- `reader`：`rc/bs/bl/bd/rd`、`tu/tv`、`stu/sv`（v9 text 流）、`dd`、`group`、`bytes`。
- 同一 `class` 可有多份 schema，用 `variant` 区分；`verify` 下每条 body 只能被一个变体认领。
- 同名不同 C++ 类必须拆文件（`TCH_OPENING` 的 `TDbOpening` / `TDbGroupOpening`）。
- DSL 缺口（无 blobs 变换、无跨流字段、条件不短路）见 [ARX-REPORT](./ARX-REPORT.md) §6.6；墙的 blob 反混淆在 Rust `wallgeom.rs` 里完成。

### CAD 基座

`crates/palpa-cad` 薄封装 `cadcraft-doc`（MIT OR Apache-2.0）：`Drawing` + `Layer` + `Block` + `EntityKind`（含 `Unknown`，可原样保留天正代理对象）+ `Insert::transform`（块参照 → 世界坐标）+ 整图 clone 即撤销快照。不引入渲染/UI/绘图命令。

- `bridge::from_acadrust(&CadDocument) -> Bridge`：DWG 仍由 acadrust 读，实体流转成 `Drawing`。handle 保号；块归属取 `BlockRecord::entity_handles`；图层、线型、文字样式三张表一并带过去（否则每个读图器都会按 `UNDEFINED_LINETYPE` / `UNDEFINED_TEXT_STYLE` 修补掉）；无映射的实体会被**计数**（`BridgeReport::skipped`），不伪造占位。
- `io` feature（默认关）：`cadcraft_io` 写/读 DXF、`cadcraft_render` 出图，供 `palpa dxf` / `palpa preview` 使用。`cadcraft-io` 不写 `EntityKind::Unknown`，故导出报告必须与 `skipped` 对照。

### IR（JSON）

```json
{ "kind": "wall", "handle": "0x2A", "layer": "WALL",
  "start": [0.0, 0.0], "end": [3000.0, 0.0], "thickness": 200.0, "height": 3000.0 }
```

## 七、质量门

1. **逐位复验**：任何 schema 必须 `roundtrip equal=true`，否则不得晋级。
2. **批量门**：`palpa verify <body-dir>` 全绿才算该类达标；布局不一致必须失败，不得静默。
3. **oracle 门**：回环只证明可复现（AC1018 反例：2,600 条全部回环，插入点却是常量 `1.0`）。几何字段必须过 `palpa oracle`，报告写清分子/分母。
4. **版本门**：`versions` 不含当前 DXF 版本时拒绝解码，不允许"用旧 schema 猜新版本"。
5. **证据可追溯**：每个字段指向 `out/` 的一个产物 + 一条命令。
6. **诚实标注**：partial / hypothesis 不得进入 IR；工具输出必须带 `verified` 与 `basis`。

## 八、里程碑

| 阶段 | 内容 | 出口条件 | 状态 |
|---|---|---|---|
| M0 | 观测与工具链 | 20 份样本跑通，4,328 条值流 0 失败 | 已达成 |
| M1 | schema + 证据闭环 | 18 类 confirmed，oracle 分子分母齐全 | 已达成 |
| M2 | agent 工具面 | 读/查/量齐备，真实图纸全绿 | **进行中**：读/查/量、CAD 基座、DXF 导出已交付；属性表未做 |
| M3 | 改 | 改一段墙后在 AutoCAD 打开几何一致 | 未开始 |
| M4 | 回写 | 天正打开无报错，属性表完整 | 未开始 |

## 九、风险

| 风险 | 影响 | 应对 |
|---|---|---|
| 属性表只在 text 流 / 数据地图里 | 语义查询缺失 | 先把已解出的 tag 透出，再补 XDataMap |
| 同名不同 C++ 类 | 静默读错 | schema 键含 cpp 名 + 版本；分版本回归 |
| 墙轴与 T3 面线不完全重合 | 度量口径争议 | `basis` 写明轴线口径；面积注明"毛面积、未扣洞口" |
| 图例/样例对象在图外原点 | 包围盒被撑大 | `cad_bbox` 返回 `extremes`，不隐式裁剪 |
| 格式随版本漂移 | schema 失效 | 版本门 + `versions` + 回归集（1027 / 1027v9 / 1018） |
| ARX 属第三方二进制 | 合规风险 | 仅本机证据，`out/` 不入库、不随仓库分发 |

## 十、合规

- 仅处理用户有权使用的图纸；不绕过加密图纸、不绕过授权/加密锁。
- 仓库不含天正二进制；`out/arx/` 是本机静态分析证据，已被 `.gitignore` 排除，不随代码分发。
- `_t3` 导出仅作本机 oracle，不随仓库分发。
- schema 来自对文件格式的逆向与公开文档。
