# 天正 DWG 逆向报告（REA 证据账本）

- 日期：2026-12-27
- 对象：天正建筑 TArch 自定义对象（DWG 内 `TCH_*` / C++ `TDb*`）的文件格式
- 目标：不依赖 Windows、AutoCAD、天正安装，从 DWG 读出天正对象的字段
- 方法：REA（evidence-first）四步 —— 观测 → 解释 → 重建 → 验证
- 工具：`palpa`（本项目 Rust CLI）+ `rea` 6.7.0（`tools/bin/rea`，Ghidra Rust worker）

## 0. 结论摘要

1. 天正对象在 DWG 里是 `CLASSES` 表登记的**自定义类**，DXF 名 `TCH_*`、C++ 名 `TDb*`，应用名 `TCH_KERNAL`（proxy 文本是"缺乏解释器天正图形看不见…"）。它们以未知类记录被 acadrust 无损保留，原始对象字节可直接拿到。
2. **类号不稳定**：同一 `TCH_WALL` 在不同图纸里是 506 / 513 / 520 / 524 / 532。任何实现都不能用类号做键。
3. **同名不同实现**：`TCH_OPENING` 对应 `TDbOpening` 和 `TDbGroupOpening` 两个 C++ 类；`TCH_CORNER_WINDOW` 对应 `TDbBandWin` / `TDbCornerWin`。schema 必须以「DXF 名 + C++ 名 + 版本」为键。
4. 已经能把这些对象的**类体**（AcDbEntity 公共头之后）切成主流 / 字符串流 / 句柄流三份，并给出可逐位复验的取值流：6 份 AC1027 图纸共 **4,328 条记录 0 失败**。
5. 两个字段已被 `_t3` 导出证实：`TCH_TEXT` 的插入点（29/30 精确相同）、`TCH_OPENING` 的插入点（40/40 精确相同）。第一份 schema `TCH_TEXT` 已落地（partial，覆盖类体前 226/312 bits，30/30 回环相等）。
6. 反编译天正 ARX 的路仍然堵着：本机没有 TArch 的 `.arx`，`rea` 已就绪但无对象可分析（`rea analyze` 对 DWG 返回 `unsupported binary format`，符合预期——rea 不是 CAD 工具）。

## 1. 证据等级

| 等级 | 含义 | 例子 |
|---|---|---|
| E0 | 断言 / 猜测，未复验 | "`f06` 可能是字高" |
| E1 | 单次观测 | 某条记录的字节前缀 |
| E2 | 可复验的批量观测（命令 + 产物） | `palpa filer` 的 4,328 条值流 |
| E3 | 有 oracle 佐证的字段 | `TCH_TEXT` / `TCH_OPENING` 的插入点 |

本报告里每条结论都标注了等级；E0 不能进 IR，E3 才能写 `status = "confirmed"`。

## 2. 工具链现状

| 工具 | 状态 | 说明 |
|---|---|---|
| `palpa scan` | 可用 | 类表 + 未知类记录 + 原始 payload |
| `palpa filer` | 可用（R2010+） | 类体取值流（主流/字符串/句柄），逐字节回环验证 |
| `palpa body` | 可用 | 量出公共头结束位，把类体三流单独落盘 |
| `palpa native` | 可用 | `_t3` 导出的普通几何（LINE/TEXT/ARC/LWPOLYLINE/INSERT…），当 oracle |
| `palpa decode / roundtrip` | 可用 | schema 驱动解码与逐位复验 |
| `palpa ir` | 可用（门禁） | 只接受 `status = confirmed` 的 schema |
| `rea` 6.7.0 | 已构建（macOS） | `rea doctor`：ghidra-rust / node / host 健康；hopper / ida / jadx / kuna 未安装 |
| TArch `.arx` | **已拿到**（2026-12-27 续） | 本机 Windows 装有天正 T20V8：`A:\Tangent\TArchT20V8\sys24x64\tch_kernal.arx`；改用 PE 导出表 + 反汇编直接读字段序列，见 [ARX-REPORT.md](./ARX-REPORT.md) |

## 3. 观测记录

### O1 样本集（E2）

`~/Downloads/03-第四代住宅 CAD 户型-20套/`：20 份天正原图 + 各自一份 `_t3` 导出（天正自己把自定义对象炸成普通实体的结果）。

| 项 | 值 |
|---|---|
| 文件版本 | AC1027 × 7，AC1018 × 13 |
| 原图天正对象记录 | 28,064 条，分布在 32 个有记录的类 |
| 类表里出现的天正类 | 51 个（去重 DXF 名） |
| 只剩余 `TCH_DBCONFIG` 的图 | 4 份（对象已被炸平） |
| `_t3` 兄弟文件 | 未知类实体 0 条（几何全部落地） |

证据：`out/batch/*.json`（20 份 `palpa scan --json`）。

### O2 类表结构（E2）

- CLASSES 条目：`dxf_name = TCH_*`、`cpp_name = TDb*`、`application_name = TCH_KERNAL|缺乏解释器天正图形看不见…`（管道后是给 AutoCAD 的 proxy 提示文本）。
- **类号随图纸变化**：`TCH_WALL` ∈ {506, 513, 520, 524, 532}；`TCH_TEXT` ∈ {509, 511, 513, 531, 536, 544}。
- **同名不同实现**：`TCH_OPENING` → {`TDbOpening`, `TDbGroupOpening`}；`TCH_CORNER_WINDOW` → {`TDbBandWin`, `TDbCornerWin`}。
- 其它应用名：`TCH_PIPEWIRE`、`tch_PipeBase`（给排水对象，数量少）。

结论（E2）：键必须是 `(dxf_name, cpp_name, dwg_version)`，不能是类号；同名两类需要分开的 schema。

### O3 取值流（E2）

`palpa filer` 用 acadrust 的 DWG filer 切分器，把类体拆成 `dwgOutFields` 写出的值（bit/BL/BD）、字符串流、句柄流；只有"重新编码 == 源字节"才返回。

| 项 | 值 |
|---|---|
| 可解的图纸 | 6 份 AC1027（第 7 份 AC1027 已无天正实体） |
| 记录 | 4,328 条 / 18 个类 / **0 失败** |
| 产物 | `out/filer/f1..f6.json`（43 MB） |
| 不可解 | 13 份 AC1018，原因 `common data`（locator 只支持 R2010+） |

### O4 类体三流（E2）

`palpa body` 复刻 acadrust 的槽位计算（`DwgObjectReader::read_raw_record` + `read_common_entity_data`），量出公共头结束位：

- 样张 01：259/259 条 body；墙的 `body_start_bit = 157`，主流 909 bits，字符串流 758 bits。
- 产物：`out/s01/body/<class>/<handle>.{main,text,handles}.bin` + `manifest.json`。
- 意义：schema 不需要再建模 `AcDbEntity`，从类体 bit 0 开始即可。

### O5 字符串流是语义的（E2）

- `TCH_OPENING`：属性键/值 —— `门窗用途` → `普通门`(319) / `普通窗`(46) / `电梯门`(19) / `墙洞`(12)，`门口线偏移距离`(91)。
- `TCH_TEXT`：图上文字本身（`卧室`、`露台`、`上`/`下`）。
- `TCH_DBCONFIG`：图纸配置键（`钢筋混凝土`、`普通砖`、`单行文字样式`、`幕墙样式`、`轴号字高系数`…）。
- `TCH_WALL` / `TCH_COLUMN`：只有两个 `TDBXDATAMAP_BLOCK_*` 标记，内容全在 bit/句柄流里。

### O6 T3 oracle（E2）

`palpa native` 在样张 01 的 `_t3` 上得到 3,336 个实体：LINE 2,099、ARC 498、LWPOLYLINE 388、INSERT 195、CIRCLE 70、TEXT 57、MTEXT 29。这是天正自己对同一批对象的分解结果，可作为字段语义的对照。

### O7 TDBXDATAMAP 尾巴（E1）

30 个 `TCH_TEXT` body 都是 312 bits，但取值流切分分成两种：

- 25 token：`… l0 b b l0 l169 l0 l153 l0 l153 l0 l153 l655893`
- 23 token：`… l0 b l229 l0 b b d9022.986053589357 b b b`

`d9022.986` 在多个房间名记录里恒定；`153/169/229` 这类数字反复出现，含义未定。洞口的公共前缀也有两种（`l200` vs `d1.0`），说明存在未建模的条件分支。

### O8 洞口两种布局（E2）

`TCH_OPENING` 的类体有两种位布局，用 `object_version` 区分：

| 布局 | object_version | 记录数（6 图） | 版本字位置 | 插入点位置 | 状态 |
|---|---|---|---|---|---|
| A | `0x010D140C` / `0x020D140C` | 304 + 91 | bit 76 | bit 128（有 `200,0` 对时 140） | schema `variant="a"`，覆盖到 `width` |
| B | `0x02070A06` | 428 | bit 75 | bit 110 | schema `variant="b"`，覆盖到插入点 |

两个 34-bit 版本窗口重叠 33 位，**两种读法都位合法**：A 的读法让插入点落在 T3 块的位置上，B 的读法也一样。谁是真边界只能靠 ARX 代码或差分实验定夺——这也是"取值流只是探针、不是 schema"的最好例证。

**变体重验（`palpa verify`，6 图 826 个洞口）**：每份 body 只会被一个变体认领，没有一条被两个变体同时通过。

| 图纸 | 洞口数 | variant a | variant b |
|---|---|---|---|
| f1 | 100 | 75 | 25 |
| f2 | 265 | 244 | 21 |
| f3 | 40 | 40 | 0 |
| f4 | 96 | 0 | 96 |
| f5（样张 01） | 40 | 40 | 0 |
| f6 | 285 | 0 | 285 |
| 合计 | 826 | 399 | 427 |

B 的 schema 只到插入点：`insert_y` 之后门直接是宽、窗先有窗台，区分二者的标志位还没找到；强行猜会把宽读成窗台且照样回环——这正是本项目拒绝的静默错误。

注意：取值流对这两种图给出的是**逐字节合法但边界不同**的切分（B 把版本字放在 bit 75，A 放在 bit 76），它自己不能告诉你哪个才是 `dwgOutFields` 的字段边界——所以真正的判据只能是 `palpa body` 的位偏移 + oracle/ARX，而不是 token 序号。

`palpa verify <body-dir>` 把每个类的回环结果打成一张表（可复现性门）；`palpa oracle <body-dir> --t3 <dwg>` 再把解出的插入点与 `_t3` 的放置点比对（语义门）。两道门都过，字段才算成立。

### O9 AC1018 类体可切、schema 不可迁移（E2）

对 13 份 AC1018 图纸跑 `palpa body`：类体切分本身可用（样张 07-T2 一次切出 2,600 条洞口 body，2.9 秒），说明公共实体头的定位不依赖 R2010+。

位级证据（样张 14-T2，85 个洞口）：在 75 个 body 里都能唯一找到 T3 块插入点，位置固定在 **bit 514**（AC1027 的 A 布局是 bit 128/140、B 是 bit 110）。body 里还能直接看到内联字符串——`TDBXDATAMAP_BLOCK_BEGIN_`（BS 长度 25 = 24 字符 + NUL）位于 bit 112、`…_END_` 位于 bit 322，即 R2004 把数据地图的字符串写进了主流，而不是 R2007+ 的独立字符串流。

但同一份 schema 在 AC1018 上虽然 **2,600/2,600 回环相等**，解出的插入点却是常量 `1.0`——布局不同，值却自洽。这是本项目最重要的一条负结果：**回环通过只说明可复现，不说明字段正确**。因此 CLI 加了版本门（`versions` 不含该 DXF 版本就拒绝解码）与 `palpa oracle` 语义门，AC1018 的 schema 需要单独逆向。

## 4. 已验证字段

### P1 `TCH_TEXT` 插入点（E3）

- 取值流 #11 / #12 两个 BD 等于 `_t3` 里同字符串 `TEXT` 的 `insert`，29/30 精确相同（第 30 条 `户型面积：315㎡` 在 T3 里是块内容）。
- schema：[schema/classes/TCH_TEXT.toml](../schema/classes/TCH_TEXT.toml)，`status = "partial"`，15 字段，覆盖 226/312 bits。
- 复验：`palpa roundtrip TCH_TEXT` 在 30 个 body 上 **30/30 相等**。

### P2 `TCH_OPENING` 插入点与宽（E3 / E2）

- 40/40 个洞口，类体里第一对大双精度 = `_t3` 里块参照（`$DorLib2D$…` / `$WINLIB2D$…`）的插入点，逐位相同。
- 全量复核（6 份 AC1027，826 个洞口）：**528 个**能在 T3 里找到插入点完全一致的块参照，且这 528 个的宽 **528/528** 等于块的 X 缩放——没有反例。
- 未命中的 298 个主要是 oracle 覆盖问题：f1 的 12 个 `墙洞` 全部未命中（墙洞在 T3 里没有块，符合预期），f2 的 T3 导出里 `WINDOW` 图层块为 0。
- **关键切分修正**：门与窗在插入点之后不是"门有 `BL 0`、窗有 `BD 900`"，而是同一个 `BD sill`——门的 0.0 写成 `10`，正是取值流里显示为 `BL 0` 的那两位。按 `bd` 读之后，样张 01 的 40/40 个洞口回环相等。
- schema：[schema/classes/TCH_OPENING.toml](../schema/classes/TCH_OPENING.toml)，`status = "partial"`，21 字段，覆盖到 `width` 为止：`sill, width` 之后厚度/高度仍因缺 oracle 未命名。
- **布局 B 未建模**：另有一批洞口（`object_version = 0x02070A06`，428 条）在同一个位置少一位、插入点之后直接是 `BD`，布局 A 的 schema 在它们上回环失败（f4 的 96 条 0/96），这是刻意的"响亮失败"而不是静默读错。

## 5. 反证与未解

| 编号 | 结论 | 等级 | 说明 |
|---|---|---|---|
| N1 | 洞口的大坐标点**不在** T3 墙面上 | E2 | 40 个洞口点与 T3 顶点重合数 0；最近墙面 500–900 mm。说明它存的不是世界坐标墙点 |
| N2 | `f06` 不是字高 | **已解释** | ARX 复算：`f06` 不存在，是取值流最便宜切分的伪影；真实字段是 `TEntityBase +0x8` 的 `100.0`/`150.0`（图面比例），见 ARX-REPORT §5 |
| N3 | 数据地图未解 | **已解格式** | `TDBXDATAMAP_BLOCK_BEGIN_/_END_` 是 `TDbXDataMap` 哨兵；另有一张 `TEntityFields`（名字+int16 类型标签+值）。标签表与线格式见 ARX-REPORT §4 |
| N4 | AC1018 不可解 | E2 | acadrust 的 filer locator 只支持 R2010+，13 份样本被挡在门外 |
| N5 | ARX 反编译未开始 | **已完成** | 本机天正 T20V8 的 `tch_kernal.arx` 保留 18,971 个导出符号与 642 个 vtable；已定位 106 个 TDb 类的 `dwgInFields/dwgOutFields`，并解出 `TCH_TEXT` 全部 312 bits（30/30 exact fit），见 ARX-REPORT |
| N6 | oracle 覆盖不均匀 | E2 | 826 个洞口里 528 个能在 T3 找到块参照；f2 的 T3 没有 `WINDOW` 层块，`墙洞` 也没有块。缺失是 oracle 缺口，不是解码错误，但每份图要单独核 |
| N7 | **回环相等 ≠ 语义正确** | E2 | AC1018 图纸的类体同样能切出来（2600/2600），用 AC1027 的 schema 也能 100% 回环，但解出的 `insert_x/insert_y` 全是常量 `1.0`——布局不同、值却是自洽的。回环只证明"可复现"，语义必须靠 oracle。CLI 已加版本门：schema 的 `versions` 不含该 DXF 版本时直接拒绝 |

## 6. 证据清单

| 产物 | 路径 | 大小 | 生成方式 | 支撑结论 |
|---|---|---|---|---|
| 扫描报告 ×20 | `out/batch/*.json` | 740 KB | `palpa scan --json` | O1 / O2 |
| 取值流 ×6 | `out/filer/*.json` | 43 MB | `palpa filer --json` | O3 / O5 |
| 类体三流 | `out/s01/body/` | 7.4 MB | `palpa body --out` | O4 |
| T3 几何 | `out/s01/t3_native.json` | — | `palpa native --json` | O6 / P1 / P2 |
| 单样本汇总 | `out/s01/{scan,filer}.json` | — | `palpa scan` / `palpa filer` | P1 / P2 / N1 |

（`out/` 在 `.gitignore` 里，属于可再生证据，不入库。）

## 7. 风险与依赖

1. **数据面偏窄**：能解的是 AC1027；AC1018 占样本 65%。不补 R2004，结论只覆盖新版天正。
2. **语义靠 oracle**：`_t3` 只暴露几何，不暴露属性；宽度能对，字高/厚度这类属性要对不上就得靠 DLL 或差分实验。
3. **同名不同实现**：`TCH_OPENING` 两个 C++ 类若字段不同，schema 必须分家，否则会静默读错。
4. **法律边界**：只做格式互操作（读取用户有权使用的图纸），不做加密图纸/授权/加密锁绕过。

## 8. ARX 反编译结果（2026-12-27 续，详见 [ARX-REPORT.md](./ARX-REPORT.md)）

本机 Windows 上本就有天正建筑 TArch T20V8（`A:\Tangent\TArchT20V8`），`sys24x64\tch_kernal.arx`
（9.7 MB，AutoCAD 2024）保留了完整 MSVC 修饰名导出（18,971 个导出、2,467 个 `TDb*` 方法、
642 个 `??_7*` vtable）以及 `dwgInFields`/`dwgOutFields` 实现。用 pefile/capstone 直接解析：

- **类 → 函数地址**：以 `acdb24.dll` 的 `AcDbObject` vtable 为锚，得出派生类 vtable
  **slot 31/32/33/34 = dwgInFields/dwgOutFields/dwgIn/dwgOut**，批量解出 106 个类
  （`out/arx/classes.tsv`）：`TDbText 0x32bbf0`、`TDbWall 0x186480`、`TDbOpening 0x278600`、
  `TDbGroupOpening 0x2576e0`、`TDbColumn 0xcdaa0`、`TDbCurtainWall 0x205270` …
- **Filers 槽位表**：`readUInt8 0x158`、`readInt32 0x108`、`readDouble 0x188`、`readPoint3d 0x1a8`、
  `readString 0xc0`、`readHardPointerId 0x88` … 全部由 `TEntityField::DwgIn/DwgOut` 分支读出。
- **三张数据地图的线格式**：`TEntityBase`（版本字节 v=7 旧路径：2 个 double + 2 个句柄表 +
  `TEntityFields` + `TDbXDataMap` + 尾部字符串）、`TEntityFields`（count + [name, int16 标签, 值]，
  标签表 0x00..0xd2 已解）、`TDbXDataMap`（`_BEGIN_`/`_END_` 哨兵 + key + int32 类型 + 值）。
- **`TCH_TEXT` 全解**：按 `TDbText::dwgInFields` 的读序在 30 个 body 上模拟，**30/30 精确用满
  312/312 bits**：`TEntityBase{+0x8=100/150（比例）, +0x10=0, flag=0}` + `TDbText{v=2,
  +0x130 文字, +0x138 插入点, +0x150=2.7/1.839…/10.0, +0x158=0, +0x168=10, +0x16c=0}`。
  旧 schema 的 `f04=192`、`f06=8.0964/2070` 证明是取值流切分伪影。
- **洞口全解**：`TDbOpening::dwgInFields`（`v=5` 布局）经 `tools/arx/sim_opening.py` 复算，
  6 份 AC1027 图纸 **826/826 条 exact fit**（逐条用满 main bits）。字段：`+0x138` 插入点(x,y,窗台高)、
  `+0x150` 宽、`+0x158` 厚、`+0x160` 高、`+0x168` 旋转角、`+0x170` u8、`+0x174` 类型(0=门/1=窗)、
  `+0x180` 标注点、`+0x1b8` 标志位、`+0x238/+0x2c0/+0x2e0/+0x2e8` 等；`TEntityFields` 里的
  `门窗用途`/`门口线偏移距离` 被真实读出（`0x65` string / `0xC8` double）。样本 01 上
  插入点 40/40、宽 40/40、旋转 40/40 与 T3 块参照一致。旧 "layout A/B 变体" 与
  `object_version` 均确认为取值流切分的伪影（`200` 实际是 double 标签 `0xC8`）。
- **墙体全解**：`TDbWall::dwgInFields` 的 `v=10` 路径（85 字节 `readBytes` blob + rol4/xor 反混淆 +
  尾段）经 `tools/arx/sim_wall.py` 复算，样本 01 的 **134/134 条 TCH_WALL exact fit**。blob 解出
  起点/终点（`+0x138..+0x148` / `+0x150..+0x160`）、半厚/偏移（`+0x190/=+0x198`，多数 100）、
  墙高 `+0x1a0=3000.0`、标志 `+0x180`、`+0x188=80.08`、`+0x178` 枚举 40/20/10 等；
  T3 对照：起点 54/134、终点 55/134 与 `WALL` 层 LINE 端点重合，墙面线在基线 ± `+0x190`。
- **柱全解**：`TDbColumn::dwgInFields` 的 `v=6` 路径经 `tools/arx/sim_column.py` 复算，
  **23/23 exact fit**；T3 oracle **23/23**：16 条多边形柱的每个顶点都落在 `COLUMN` 层 LINE 端点，
  7 条圆柱的 `+0x1b8` == 块 `_YZH` 的 insert（scale 400 = 2×200 顶点）。顺带修正线格式：
  `readPoint2d` 是 2×RD（不是 2×BD），BD 码 `11` 读作 0.0。
- **幕墙全解**：`TDbCurtainWall::dwgInFields` = `TDbWall::dwgInFields` + 幕墙扩展（`v=2`）：
  `+0x450=1`、6 个 double（100,100,100,100,0,0）、两个 u8 长度、按 `w180` 位 `0x100/0x10000`
  条件读的两个 double 列表（本样本都被跳过）、3 个 HardPointerId。**12/12 exact fit**。

### 8.1 2026-12-27 续 3（Dimension2 / MText / schema TOML，详见 ARX-REPORT §6.4–§6.6）

- **`TCH_DIMENSION2` 全解**（`TDbDimension2::dwgInFields 0x22af40`，`tools/arx/sim_dim.py`）：
  样本 01 **9/9 exact fit**（384…992 bits）。`v=1`：定义点 Point3d → `+0x148` 方向角 → `+0x150`
  （±6.6667/±13.3333）→ `+0x170` double 列表 → `flags(+0x1f8)` → 条件读 `+0x1b0` 关联点与 `+0x240` 列表。
  T3 oracle（`PUB_DIM` 层）：`+0x170` = 标注链实测值，与 T3 MTEXT 标注字逐项一致；`+0x1b0` 的 Point2d
  = 改写标注文字位置，4/4 与 T3 `PUB_DIM` MTEXT insert 逐位相同（`600` ×2、`1200` ×2）。
- **`TCH_MTEXT` 全解**（`TDbMText::dwgInFields 0x32bb10` = `TDbText` + `v` + 2 doubles）：
  样本 01（AC1027）没有该类；样本 09（AC1018）4 条。新增 `tools/arx/ac1018.py`（移植 acadrust 的 R2004
  记录头解析，body_start=196、handle 流从 main_size_bits 起）与 `tools/arx/sim_ac1018.py`（双流：
  TV 字符串内联 GBK+NUL、句柄走 handle 流）：**MTEXT 4/4 + DIMENSION2 8/8 exact fit**，main 流全用满。
  4 条 MTEXT 文本为 `强电/弱电/风井/水井`（world 坐标插入点，字高字段 3.5，+0x170=200.0）。
- **schema TOML 重写**：六类 `schema/classes/*.toml` 全部按 ARX 读序写成 `status="confirmed"`、
  `versions=["1027"]`；`TCH_OPENING` 旧 variant a/b 删除（ARX 单布局覆盖 826/826）。本机无 cargo/rustc →
  新增 `tools/arx/schema_check.py` 复刻 `palpa-codec` 的 decode/encode/roundtrip + 条件语言：
  **TCH_TEXT 30/30、TCH_OPENING 826/826（6 份图）、TCH_WALL 134/134、TCH_COLUMN 23/23、
  TCH_CURTAIN_WALL 12/12、TCH_DIMENSION2 9/9，全部 `equal=true` 且 `bits_consumed == main_bits`**。
  Rust 侧 `palpa verify` 仍待在能 `cargo build` 的机器上复跑。
- **DSL 缺口**（已写入 ARX-REPORT §6.6）：无条件按位 `&`/`>>`（`flags&2` 等只能写观测值等价式；
  blob 内 `w180` 的 poly2D/幕墙列表条件无法表达）、无重复异质组 `group`（TCH_COLUMN 轮廓按 n∈{2,6,12}
  展开 40 字段）、无读取后变换（墙 blob 保持不透明 `blob_raw`）、无跨流字段、条件不短路（不能引用
  可能被跳过的字段）、`bytes.length` 不能写表达式。
- **语义未定清单**：ARX-REPORT §9 按类列出未定常量/枚举 + 候选解释 + 建议差分实验。

### 8.2 2026-12-27 续 4（真 Rust 实测 / AC1018 六类 / MTEXT / BLOCK_INSERT，详见 ARX-REPORT §6.7–§6.9）

- **真 `palpa` 跑起来了**：本机装了 rustup 1.101（`x86_64-pc-windows-gnu` 宿主），用 Rust 自带 `rust-lld`
  链接（无 MSVC；winlibs binutils 在本机崩溃）+ 一个 Rust 小 shim 顶替 `dlltool`（调 `lld-link` 生成 import lib）+
  本地 `C:\temp\acadrust`（rev 4733d712）patch。`palpa.exe` 0.1.0 实测：`verify out/s01/body` 六类
  **248/248 differ=0**（TCH_COLUMN 23、CURTAIN_WALL 12、DIMENSION2 9、OPENING 40、TEXT 30、WALL 134；
  BLOCK_INSERT 10 / DBCONFIG 1 暂无 schema）；`verify out/body_f1..f6` 洞口 **826/826**；
  `verify out/f3_mtext_body` **4/4**；`oracle` 洞口 40/40、文字 30/30、柱 23 verified/7 hit；
  `export` 248 verified / 11 unverified；`cargo test` 14/14。
- **AC1018（R2004）六类补齐**：`split_sample09.py` 把 sample09 的 raw payload 按 `ac1018.py` 切出 221 条 body
  （`out/sample09_1018_body`）；`sim_sample09_1018.py` 六类 exact fit（TEXT 35、MTEXT 4、DIM 8、WALL 132、
  CURTAIN 1、OPENING 40）；`sim_ac1018_open.py` 另外把 `out/body_ac1018` 85/85 与 `out/body_ac1018_big`
  2,600/2,600 洞口解出。新增 6 个 AC1018 TOML（`TCH_*.1018*.toml`，洞口拆 1018a/1018b 两变体，因 tag 决定值类型
  且 double 0.0 与空串位模式相同），真 `palpa verify --version 1018` 全绿（sample09 220/220；
  body_ac1018 85/85；big 2,600/2,600）。
- **AC1027 的 `TCH_MTEXT`**：样本 04（`out/filer/f3.json`）4 条，原始 DWG 不在本机；用
  `recon_filer_main.py` 从 filer token 流重编码 main.bin（`out/f3_mtext_body`），ARX 读序 **4/4 exact（388/388）**，
  真 `verify` 4/4；`TCH_MTEXT.toml`（1027）写出，另加 `TCH_MTEXT.1018.toml`。
- **`TCH_BLOCK_INSERT`（TDbBlockInsert，AC1027）**：`0x465be0` = AcDbEntity::dwgInFields +
  AcDbBlockReference 字段（3BD 插入点、BB flags、scale（DD）、BD 旋转、3BD normal、attribs）+
  v=4 + u8 + handle + TEntityBase；`sim_blockinsert.py` **10/10 exact（383/447/451 bits）**。DSL 缺 DD reader，
  暂不写 TOML（ARX-REPORT §6.6 补记）。
- 清理：删掉工作区里 19,060 个 macOS `._*` AppleDouble 垃圾文件（否则 `schema/classes` 加载与
  `palpa verify` 的文件计数都会被污染）。
- **`TCH_LINESTAIR`（TDbLineStair，0x3cb920 = TDbStair 0x3cba90 + v2 段）**：`sim_linestair.py`
  AC1027 18/18（filer 重建 main.bin）+ AC1018 2/2 exact fit；`TCH_LINESTAIR.toml` 与
  `TCH_LINESTAIR.1018.toml` 写出，真 verify 18/18 与 2/2（ARX-REPORT §6.10）。

### 8.3 2026-12-27 续 5（其余 TCH_* 全解 + DSL `dd`/`group`，详见 ARX-REPORT §6.11）

- **剩余 9 类 AC1027 全部 exact-fit 并写出 TOML**：`TCH_SLAB` 3/3、`TCH_HANDRAIL` 9/9、`TCH_DRAWINGNAME` 4/4、
  `TCH_ERRORMSG` 2/2、`TCH_RECTSTAIR` 4/4、`TCH_SPACE` 20/20、`TCH_ARROW` 27/27、`TCH_ELEVATION` 18/18、
  `TCH_DBCONFIG` 6/6（共 93 条，filer token 重建 main 位流 → `out/misc_1027_body`）；
  `TCH_BLOCK_INSERT`（10 条 s01）补上 TOML。共 **103 条**新增。
- **DSL 增强**：`reader = "dd"`（bit double with default，`default` 可字面量或前面字段名）；
  `type = "group"` + 嵌套 `fields`（支持 `repeat`/`if`，解码成 `Value::Object`，JSON 对象/对象数组）。
  `schema_check.py` 同步支持。单测 15/15。
- **真 `palpa verify` 全绿**：`out/misc_1027_body` 93/93；`out/s01/body` **259/259**（含 BLOCK_INSERT 10 + DBCONFIG 1）；
  既有各目录回归不变（f1..f6 826/826、f3_mtext 4/4、linestair_1027 18/18、sample09 220/220、body_ac1018 85/85、
  big 2,600/2,600）；`palpa export out/misc_1027_body` → 93 verified / 0 unverified。
- **关于“是否要打开天正”**：线格式学习不需要（静态 ARX + exact-fit + T3 oracle 足够）；
  §9 的语义常量定名仍以天正内单变量差分实验最直接，本轮仍未自动执行 GUI。

### 8.4 2026-12-27 续 6（天正 GUI 差分实验 #1：`TCH_SPACE` 板厚，详见 ARX-REPORT §6.12）

- 在 AutoCAD 2024 + 天正 T20V8 里对 `samples\上海别墅\FVilla-03.dwg` 的 14 个 TCH_SPACE 做单变量实验：
  基线 `space-base.dwg`（另存 AC1027）、对照 `space-ctl.dwg`（打开“编辑房间”对话框不改值→确定）、
  实验 `space-mod.dwg`（仅把“板厚”120→150）。产物在 `out/exp_space/`。
- **对照 ctl vs base**：“确定”本身重写该房间（0xDA9）：TEntityFields 0→2（`填充真彩颜色` tag7、
  `粉刷层厚度` tag200）、`s340` ''→'SOLID'、轮廓顶点轮转、`d160` 尾数微差、`d1a0` 14640→14941.63。
- **纯单变量 mod vs ctl**：恰好 1 个字段变化 `d2a8` 120.0→150.0 ⇒ **`TDbSpace::+0x2a8` = 板厚**（已确认）。
  `palpa diff` 14 对 13 identical、1 differing（differing_bits=0，text_differs=true）。
- **新线格式 v9/s16**：AutoCAD 2024 + T20V8 重存的 AC1027 走 `TEntityBase` v=9、`TDbSpace` v=8、s=16：
  `*_v(s)` helper 全部改为读 text 流里的“字母对”编码数值（`(c1-A)*26+(c2-A) ^ 5` → ASCII → `_wtof`），
  main 位流只剩 Point3d/多边形等原语。`tools/arx/sim_space_v9.py` 14/14 精确解出 main+text；
  `tools/arx/space_v9_diff.py` 做字段级差分。旧 `TCH_SPACE.toml`（v=7）不覆盖 v9 文件。

## 9. 下一步（按优先级）

1. ~~**`TDbDimension2`（`0x22af40`）/ `TDbMText`**：同法 exact-fit。~~ **已完成（续 3/续 4）**：DIMENSION2 9/9（s01）
   + 8/8（s09 AC1018）；MTEXT 4/4（s09 AC1018）+ 4/4（样本 04 AC1027，filer 重建 main.bin）。
2. ~~**把 ARX 结论写成 palpa schema 并回归**~~ **已完成（续 4）**：六类 1027 TOML + 六类 1018 TOML 均被真
   `palpa verify` 该版本全绿（s01 248/248、f1..f6 826/826、f3 MTEXT 4/4、sample09 220/220、body_ac1018 2,685/2,685）；
   `oracle` 与 `export` 结果见 ARX-REPORT §6.9。
3. **语义收尾常量**：按 ARX-REPORT §9 清单做差分实验（墙厚/墙高/对齐、柱类型、门窗开启方向/厚度、
   文字字高 ×2、标注线偏移/文字拖动、多行文字宽度等）。**已开始（续 6）**：`TCH_SPACE` 板厚单变量实验完成
   （`+0x2a8`=板厚确认，见 §8.4 / ARX-REPORT §6.12）；其余清单仍待做。
4. ~~**其余类**~~ **已完成（续 5，ARX-REPORT §6.11）**：`TCH_LINESTAIR` 18 条 + `TCH_RECTSTAIR` 4、`TCH_HANDRAIL` 9、
   `TCH_ARROW` 27、`TCH_SLAB` 3、`TCH_SPACE` 20、`TCH_DRAWINGNAME` 4、`TCH_ELEVATION` 18、`TCH_DBCONFIG` 6、
   `TCH_ERRORMSG` 2、`TCH_BLOCK_INSERT` 10 全部 exact-fit 且 TOML 经真 `palpa verify` 全绿
   （`out/misc_1027_body` 93/93、`out/s01/body` 259/259）。`TDbGroupOpening` 组扩展仍未见到样本。
5. **AC1018（R2004）剩余**：`TCH_DBCONFIG`（1 条，ac1018 公共头解析 EOF）未建模；`palpa filer` 仍只支持 R2010+。
6. ~~**schema DSL 增强（可选）**~~ **已做（续 5）**：`dd` reader 与 `group`（嵌套 `fields` + `repeat`）已实现并被
   `TCH_BLOCK_INSERT`/`TCH_SLAB`/`TCH_SPACE`/`TCH_ARROW`/`TCH_DBCONFIG` 使用；`&`/`>>`、短路条件仍可选（§6.6）。
7. **语义常量差分实验**（§9 清单）：需要天正 GUI 单变量改图；或继续静态反汇编消费端代码。
