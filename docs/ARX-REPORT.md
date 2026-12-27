# 天正 ARX 反编译报告（REA 证据，2026-12-27 续）

- 对象：本机安装的 **天正建筑 TArch T20V8**（`A:\Tangent\TArchT20V8`）与
  **AutoCAD 2024**（`C:\Program Files\Autodesk\AutoCAD 2024`）
- 目标：用真实二进制回答"DWG 猜不出来"的问题：字段顺序、类型、条件分支、数据地图格式
- 方法：PE 导出表解析 → RTTI/vtable 槽位锚定 → Filers 槽位映射 → `dwgInFields` 反汇编
  → 按代码顺序在 `out/s01/body` 的比特流上逐位复算（exact-fit 才算数）
- 脚本：`tools/arx/`（Python 3.12 + `pefile` + `capstone`）

> 上一版报告（`docs/REA-REPORT.md`）的 N5「ARX 反编译未开始」由本报告关闭；
> N2「f06 不是字高」也被解释（`f06` 是取值流切分的伪影，不是字段，见 §5）。

## 1. 环境与样本文件

| 项 | 值 |
|---|---|
| 天正安装 | 注册表 `HKLM\SOFTWARE\Tangent\TArch\20V8\Location` = `A:\Tangent\TArchT20V8` |
| 版本目录 | `sys18x64` … `sys24x64`（按 AutoCAD 版本分目录；本机 AutoCAD 2024 → `sys24x64`） |
| 主模块 | `tch_kernal.arx` 9,704,960 B，PE32+ x64，ImageBase `0x1C000000` |
| SHA-256 | `tch_kernal.arx` = `45E12B5BB9F365FD4B93F482A92B288146ABB0AF5E9083A9426E3BF8FE3C8AA3` |
| AutoCAD 数据库 | `acdb24.dll`（SHA-256 `A3BFC86F…723CD4`），导出 19,985 个符号（含 `AcDbObject`/`AcDbEntity`/`AcDbDwgFiler` 方法名与 `??_7*` vtable） |
| 已复制到工作区 | `out/arx/sys24x64/{tch_kernal,tch_common,tch_public,tch_initstart}.arx`（`out/` 在 `.gitignore`，可再取） |

注：`pefile` 读 `tch_kernal.arx` 只拿到 8,192 个名字（上限），手工读导出目录得到
完整 **18,971 个导出**，其中 `TDb*` 类方法 2,467 个、`??_7*` vtable 642 个。
`tch_kernal.arx` 保留了完整修饰名（MSVC C++ mangling），所以类名/方法名/地址可直接对上。

## 2. 怎么定位一个类的 `dwgInFields`

1. **vtable 槽位锚定**：在 `acdb24.dll` 导出里找到
   `?dwgInFields@AcDbObject@@UEAA…`（RVA `0x37e9c`）与 `?dwgOutFields@AcDbObject@@…`（RVA `0x37c1c`），
   扫描 `.rdata` 里的 vtable 指针并用前面的 CompleteObjectLocator（RTTI）确认 vtable 基址，
   得出所有派生类 vtable 中：**slot 31 = `dwgInFields`，slot 32 = `dwgOutFields`，
   slot 33 = `dwgIn`，slot 34 = `dwgOut`**（`AcDbEntity` 的 `dwgInFields` 同样落在 31）。
2. **在 ARX 里取槽**：`??_7TDbWall@@6BAcDbCurve@@@`（TDbWall 的 AcDbCurve 子对象 vtable）
   第 31 槽即 `TDbWall::dwgInFields`。`tools/arx/arx_classes.py` 对 106 个类批量做了这件事，
   结果 `out/arx/classes.tsv`。

| 类（C++） | vtable（AcDb* 子对象） | dwgInFields | dwgOutFields | dwgIn | dwgOut |
|---|---|---|---|---|---|
| `TDbEntity`（基类） | `??_7TDbEntity@@6BAcDbEntity@@@` @0x68c488 | `0x426c70` | `0x426cc0` | `0x426d00` | `0x426d80` |
| `TDbText` | `??_7TDbText@@6BAcDbEntity@@@` @0x67e050 | `0x32bbf0` | `0x32bea0` | `0x32c1a0` | `0x32c610` |
| `TDbWall` | `??_7TDbWall@@6BAcDbCurve@@@` @0x65d2a8 | `0x186480` | `0x1879d0` | `0x188e40` | `0x1894d0` |
| `TDbBaseWall` | `??_7TDbBaseWall@@6BAcDbCurve@@@` @0x64dc28 | `0xc38e0` | `0xc3b30` | `0xc3d30` | `0xc3d40` |
| `TDbOpening` | `??_7TDbOpening@@6BAcDbEntity@@@` @0x66ecf0 | `0x278600` | `0x279140` | `0x2799f0` | `0x27a430` |
| `TDbGroupOpening` | `??_7TDbGroupOpening@@6BAcDbEntity@@@` @0x66cc98 | `0x2576e0` | `0x257870` | `0x2579e0` | `0x257b20` |
| `TDbColumn` | `??_7TDbColumn@@6BAcDbEntity@@@` @0x64e8f8 | `0xcdaa0` | `0xce080` | `0xce530` | `0xce950` |
| `TDbCurtainWall` | `??_7TDbCurtainWall@@6BAcDbCurve@@@` @0x6677f0 | `0x205270` | `0x2056e0` | `0x205bc0` | `0x2060a0` |
| `TDbDimension2` | `??_7TDbDimension2@@6BAcDbCurve@@@` @0x66a690 | `0x22af40` | `0x22c200` | `0x22ce60` | `0x22d350` |
| `TDbWallPatch` | `??_7TDbWallPatch@@6BAcDbEntity@@@` @0x65e8f0 | `0x191d90` | `0x192060` | `0x192270` | `0x1926e0` |

（`TDbEntity::dwgInFields` = `assertWriteEnabled` + `AcDbEntity::dwgInFields`（acdb24，
R2000+ 实体不写位）+ `TEntityBase::DwgInFields(this+0x18)`；所有 TDb 实体都经由它。）

## 3. `AcDbDwgFiler` 槽位表（读/写方法名 → vtable 偏移）

由 `TEntityField::DwgIn`（`0x47a010`）与 `TEntityField::DwgOut`（`0x47a4f0`）的
getter/setter 分支直接读出，并用 `acdb24.dll` 的 `AcDb*DwgFiler` vtable 核对：

| 槽 | read | 槽 | write |
|---|---|---|---|
| `0x068` | `readHardOwnershipId` | `0x070` | `writeHardOwnershipId` |
| `0x078` | `readSoftOwnershipId` | `0x080` | `writeSoftOwnershipId` |
| `0x088` | `readHardPointerId` | `0x090` | `writeHardPointerId` |
| `0x098` | `readSoftPointerId` | `0x0a0` | `writeSoftPointerId` |
| `0x0a8` | `readInt8` | `0x0b0` | `writeInt8` |
| `0x0c0` | `readString` | `0x0d0` | `writeString` |
| `0x0e8` | `readAcDbHandle` | `0x0f0` | `writeAcDbHandle` |
| `0x0f8` | `readInt64` | `0x100` | `writeInt64` |
| `0x108` | `readInt32` | `0x110` | `writeInt32` |
| `0x118` | `readInt16` | `0x120` | `writeInt16` |
| `0x138` | `readUInt32` | `0x140` | `writeUInt32` |
| `0x148` | `readUInt16` | `0x150` | `writeUInt16` |
| `0x158` | `readUInt8` | `0x160` | `writeUInt8` |
| `0x168` | `readBoolean` | `0x170` | `writeBoolean` |
| `0x188` | `readDouble` | `0x190` | `writeDouble` |
| `0x198` | `readPoint2d` | `0x1a0` | `writePoint2d` |
| `0x1a8` | `readPoint3d` | `0x1b0` | `writePoint3d` |
| `0x1b8` | `readVector2d` | `0x1c0` | `writeVector2d` |
| `0x1c8` | `readVector3d` | `0x1d0` | `writeVector3d` |
| `0x1d8` | `readScale3d` | `0x1e0` | `writeScale3d` |
| `0x1e8` | `readBytes` | `0x1f0` | `writeBytes` |

位级编码（与 `acadrust` 的 `filer_record` 一致，已用下面 §5 的 exact-fit 验证）：
`readUInt8` = 8 原始位；`readInt16/readInt32` = BS/BL（2-bit 码：`00` 全宽 LE、`01` 8 位、
`10` = 0、`11` = 256）；`readDouble` = BD（`00` + 8 字节 LE、`01` = 1.0、`10` = 0.0）；
`readPoint3d` = 3×BD；`readString`/句柄走独立流（R2007+：text 流 / handle 流，不占主流位）。

## 4. 三段"数据地图"的线格式

天正实体在 `TEntityBase` 里挂了三张表，**都会**在 `DwgInFields` 里按版本条件被读：

### 4.1 `TEntityBase`（`this+0x18` 子对象；`DwgInFields` @`0x421340`，`DwgOutFields` @`0x421740`）

布局：`+0x8` double、`+0x10` double、`+0x20` 句柄表、`+0x60` 句柄表、
`+0xa0` `TEntityFields`、`+0xd0` `TDbXDataMap*`、`+0x110` 宽字符串。

线格式（读）：

```
v = readUInt8()           // 必须 ≤ 9；写侧按 DWG 版本全局量写 2,3,4,5,5,6,7,8,9
if v == 9:                // 新路径
    s = readUInt8()
    readDouble(&+0x8); readDouble(&+0x10)
    flag = readUInt8(); 位0→读句柄表1、位1→读句柄表2（每项 readSoftPointerId）
    if v>=5: TEntityFields::DwgIn(&+0xa0)
    if v>=6: TDbXDataMap::Read(*(+0xd0))
    if v>=8: readString(&+0x110)
else:                     // v<=8 旧路径（本样本 v=7）
    if v>1: readDouble(&+0x8)
    if v>2: readDouble(&+0x10)
    if v>3: flag=readUInt8(); if flag&1: n=readUInt8() (+0xfb if v>6); n×句柄; if flag&2: 同
    if v>4: TEntityFields::DwgIn(&+0xa0)
    if v>5: TDbXDataMap::Read(*(+0xd0))
    if v>7: readString(&+0x110)
```

### 4.2 `TEntityFields` / `TEntityField`（`0x418160` / `0x4181f0` / `0x47a010` / `0x47a4f0`）

```
count = readInt32()
repeat count 次:
    name = readString()           // text 流
    tag  = readInt16()            // BS
    value = 由 tag 决定（表见下）
tag → 类型（读侧槽 / 写侧槽）:
  0x00 bool         0x168/0x170      0x01,0x02 int8        0xa8/0xb0
  0x03 uint8        0x158/0x160      0x04 int16            0x118/0x120
  0x05 uint16       0x148/0x150      0x06 int32            0x108/0x110
  0x07 uint32       0x138/0x140      0x64 嵌套 TEntityFields（递归）
  0x65 string       0xc0/0xd0        0xc8 double           0x188/0x190
  0xc9 Point2d      0x198/0x1a0      0xca Point3d          0x1a8/0x1b0
  0xcb Vector2d     0x1b8/0x1c0      0xcc Vector3d         0x1c8/0x1d0
  0xcd Scale3d      0x1d8/0x1e0      0xce HardOwnershipId  0x68/0x70
  0xcf SoftOwnershipId 0x78/0x80     0xd0 HardPointerId    0x88/0x90
  0xd1 SoftPointerId 0x98/0xa0       0xd2 AcDbHandle       0xe8/0xf0
```

`TCH_OPENING` 的 `门窗用途=普通门`、`门口线偏移距离` 就是这张表里的命名条目
（名字走 text 流，值按 tag 走主流）。

### 4.3 `TDbXDataMap`（vtable @`0x68be50`，Read = slot 4 → `0x41f0c0`，Write = slot 3 → `0x41f480`）

```
反复 readString() 直到出现 "TDBXDATAMAP_BLOCK_BEGIN_"
循环:
    key = readString(); 若 key == "TDBXDATAMAP_BLOCK_END_" 结束
    type = readInt32()
    type: 3 → int32          5 → double         8 → string
          0x13 → readSoftPointerId(16B?)       0x15 → readHardPointerId
          0x4005/0x4006 → readPoint3d (flag 0/1)
          0x4007/0x4008 → readVector3d + 格式化字符串
          0x4009 → string
```

这解释了两条一直靠猜的观测：`TDBXDATAMAP_BLOCK_BEGIN_` / `..._END_` 是**数据地图的哨兵字符串**；
`TCH_WALL`/`TCH_COLUMN` 的 text 流只有这两个哨兵 → 它们的 XDataMap 为空。

## 5. `TCH_TEXT` 已被 ARX 完全解出（30/30，312/312 bits）

`TDbText::dwgInFields`（`0x32bbf0`）读字段顺序（v=2 落 `v<=2` 分支）：

```
TDbEntity::dwgInFields(this, filer)             // 即 TEntityBase（见 4.1，v=7 旧路径）
v2 = readUInt8()                                // ≤3；否则 eInvalidInput(0x12d)
if v2>=3: s=readUInt8()
readHardPointerId(&+0x160)                      // handle 流
readString(&+0x130)                             // text 流
readPoint3d(&+0x138)                            // 3×BD —— T3 插入点
readDouble(&+0x150); readDouble(&+0x158)
u1 = readUInt8() → [this+0x168]
if v2>1: readUInt8(&+0x16c)
```

`tools/arx/sim_text.py` 按这个顺序读 `out/s01/body/TCH_TEXT/*`：**30/30 条精确用满 312 bits**
（`out/arx/TCH_TEXT_decoded.json`）。字段值与统计：

| 字段 | ARX 偏移 | 样本 01 的值（30 条） | 判读 |
|---|---|---|---|
| `entity_base_v` | `TEntityBase` | 恒 `7` | 基础版本字节 |
| `eb_d1` | `+0x8` | `100.0` ×5（上/下）、`150.0` ×25（房间名） | 图面比例（1:100 / 1:150） |
| `eb_d2` | `+0x10` | 恒 `0.0` | — |
| `eb_flag` | 旧路径 flag | 恒 `0` | 无句柄列表 |
| `fields_count` | `TEntityFields` | 恒 `0` | 无 TEntityFields |
| `text_version` | `TDbText` | 恒 `2` | — |
| `text_style_id` | `+0x160` | handle 流（首条 `0x267B`） | 文字样式引用 |
| `text_str` | `+0x130` | `上/下/卧室/露台/设备平台/…`（30 条全对） | 图上文字 |
| `text_pt` | `+0x138` | 与 T3 `TEXT` 插入点逐位相同 | 插入点（x,y,0） |
| `text_d1` | `+0x150` | `2.7`（上/下）、`1.8393574297188562`（房间名）、`10.0`（面积条） | 未知语义（非 T3 字高） |
| `text_d2` | `+0x158` | 恒 `0.0` | — |
| `text_u1`/`text_u2` | `+0x168`/`+0x16c` | 恒 `10` / `0` | 未知枚举 |

**对旧结论的更正**：旧 schema 的 `f04 = BL 192`、`f06 = 8.0964 / 2070.0` 以及
"f06 不是字高"（N2）都来自取值流的**最便宜切分**——`192` 实际上是 `v=7` 的末两位加
`BD 100.0` 的编码头，`8.0964`/`2070.0` 是把 `150.0`/`100.0` 的字节重新分段后的伪值。
真实字段就是上表：没有 `f04/f06`，`+0x8` 是 `100/150`（比例）。

## 6. `TCH_OPENING` 已被 ARX 完全解出（826/826，v=5 单布局）

`TDbOpening::dwgInFields`（`0x278600`）在 `v<=5` 走 `0x278b17` 分支（本样本 826 条全部 `v=5`），
读序如下（`out/arx/TDbOpening_dwgInFields.txt` / 写侧对照 `TDbOpening_dwgOutFields.txt`）：

```
TDbOpening::dwgInFields(this, filer):
  TDbEntity::dwgInFields(this, filer)          // 即 TEntityBase（v=7：d1=100.0, d2=0, flag=3,
                                               //   两个句柄表计数 0，TEntityFields 0/1/2 条，XDataMap 空）
  v = readUInt8()                              // ≤6；本样本恒 5
  readPoint3d(&+0x138)                         // 插入点 (x, y, 窗台高)
  readDouble(&+0x150)                          // 宽 width
  readDouble(&+0x158)                          // 厚 thickness
  readDouble(&+0x160)                          // 高 height
  readDouble(&+0x168)                          // 旋转角 rotation（弧度）
  readUInt8(&+0x170)                           // 0..3（开启方向？待定）
  readUInt8(&+0x174)→int                       // 类型：0=门类，1=窗
  readDouble(&+0x178)                          // 恒 0
  readString(&+0x198)                          // 恒 ""（编号/文字）
  readHardPointerId(&+0x1a0); readHardPointerId(&+0x1a8)
  readPoint3d(&+0x180)                         // 另一端点/标注位置
  readSoftPointerId(&+0x1b0)
  flag = readUInt16(&+0x1b8)                   // v>1；门 0/512/1536，窗 0，电梯门 64
  if (flag & 1) || type == 0xa: readDouble(+0x1c0); readDouble(+0x1c8)
  if type == 4:        0x7f530(ptr, filer, v)  // 读 0x28 字节内置结构（u8 + 3/4 doubles）
  elif type in {6,7,10}: readDouble(+0x1d8); if type in {6,10}: readDouble(+0x1e0)
  if v > 1:
      readHardPointerId ×5 (+0x228,+0x230,+0x2c8,+0x2d0,+0x2d8)
      readDouble ×4 (+0x238,+0x2c0,+0x2e0,+0x2e8)     // 3.5, 100, 40, 40
      n = readUInt16(); n × [Point2d, Point2d, Double] → 曲线段列表(+0x2f0)
  if v > 2:
      readInt32(+0x1e8); readUInt16(+0x330); readBool(+0x332); readString(+0x338);
      readDouble ×4 (+0x340,+0x348,+0x350,+0x358)     // 本样本 0,0,0,0
  if v > 3: readDouble(+0x1f0)                        // 100
```

`tools/arx/sim_opening.py` 按此顺序播放；`tools/arx/sim_open_all.py` 扫 6 份 AC1027 图纸：

| body 目录 | 洞口数 | exact fit |
|---|---|---|
| `out/s01/body` | 40 | 40 |
| `out/body_f1` | 100 | 100 |
| `out/body_f2` | 265 | 265 |
| `out/body_f3` | 40 | 40 |
| `out/body_f4` | 96 | 96 |
| `out/body_f6` | 285 | 285 |
| **合计** | **826** | **826（逐条用满 main bits）** |

AC1018 的 `out/body_ac1018*` 是 R2004（字符串内联、无 text 流），暂不在本模拟里。

**语义核对（样本 01，40 条，`out/arx/TCH_OPENING_decoded.json`）**：

- `+0x138` 插入点 (x,y) == T3 块参照 insert 的 (x,y)：**40/40** 逐位相同；
  z 分量 = 窗台高：普通窗 900、门 0，与旧 oracle 结论一致。
- `+0x150` 宽 == `|T3 块 scaleX|`：**40/40**（1000/1100/1200/800/2700…；T3 的负号是镜像）。
- `+0x168` 旋转角 == T3 块 `rotation`：**40/40**（0, π/2, π, 3π/2, 2π）。
- `+0x160` 高：门 2100 / 2400，窗 1500；`+0x158` 厚：100/60/200/50。
- `+0x174` 类型：0 = 门类（普通门/电梯门），1 = 普通窗。
- `TEntityFields` 携带 `门窗用途`（tag 0x65 string：普通门/普通窗/电梯门）与
  `门口线偏移距离`（tag 0xC8 double，值 0.0）；`TDbXDataMap` 为空（只有 BEGIN/END 哨兵）。
- 旧 schema 的 `object_version 0x02070A06/0x010D140C/0x020D140C`、`offset_a=200/offset_b=0`、
  `BL 192` 等全部是**取值流最便宜切分**的产物：`200` 实际是标签字节 `0xC8`（double 标签），
  "layout A/B 两个 34-bit 版本字窗口重叠"是同一 `v=5` 布局被错位读两次的结果；
  真正的版本字节是 `readUInt8` 的 `v=5`（`v>5` 才是另一条分支）。`TDbOpening` 的 `v>5` 分支
  （`+0x138` 点位 + 4 个 double + 2 个 u8 + double + String + 2 HardPtr + Point3d + SoftPtr +
  `0x42f190` 读 UInt16 等）已从反汇编记录，但本样本没有落在这条分支的记录。

补充：`TDbGroupOpening::dwgInFields`（`0x2576e0`）= `TDbOpening::dwgInFields` + 组扩展
（`v≤1`；`v==1` 时 `s=readUInt8()` 再 `0x42ed10` 读 int32 计数，否则 `readInt32`；然后 `count` 次
新建 `TDbOpening` 并调其 vtable `0xf8` 槽 = `TDbOpening::dwgInFields`）。样本 01 的 CLASSES
把 `TCH_OPENING` 登记为 `TDbGroupOpening`，但 40 条 body 在 `TDbOpening::dwgInFields` 处就已经
逐位用满（没有组扩展位），说明这些记录的实际版本字节就是 `TDbOpening` 的 `v=5` 布局，
无法再容纳组扩展的 `v_g + count` 字节——组扩展属于 T20V8 写出的另一种记录，待有样本再验。

### 6.1 `TCH_WALL` 已被 ARX 解出（134/134，v=10 单布局）

`TDbWall::dwgInFields`（`0x186480`）：先 `TDbEntity::dwgInFields`（`TEntityBase` 恒
`v=7, d1=100.0, d2=0.0, flag=3, fields=0, XDataMap 空`，正好 102 bits），随后
`v=readUInt8()`（≤ 0xc）。134 条墙全部 `v=10`，走 `0x186ec2` 分支（`v>0xb` 是另一条 0x59 字节
blob 分支，`v≤9` 走 `0x18710b`，本样本都没有）：

```
v=10
readBytes(0x1e8, 0x55)             // 85 字节 blob，8 位原始字节
反混淆（原地，b[0] 为密钥）:
  4 组 × 22 字节 (下标 1..22, 23..44, 45..66, 67..88):
     b[i] = rol4(b[i]) ^ b[0]；每组最后一个字节先半字节交换再 ^ b[0]
  → b[0] 低半字节校验 == 0xa（134/134 通过）
解包: blob+1/9/17  → +0x150/+0x158/+0x160   (double×3)  终点 (x, y, z)
      blob+25/33/41→ +0x138/+0x140/+0x148   (double×3)  起点 (x, y, z)（z 恒 0）
      blob+0x31    → qword temp
      blob+0x39    → dword +0x180（标志位：0/2/12/14/1036/1038/8192/8194）
      blob+0x3d    → double +0x1a0（恒 3000.0，墙高/层高）
      blob+0x45    → double +0x198（半厚/右偏移：100/0/20/50）
      blob+0x4d    → double +0x190（半厚/左偏移：100/0/50/20）
尾段 (0x1873fc 起):
  6×SoftPointerId (+0x1c8..+0x1f0)
  readUInt8 → +0x17c（恒 0）
  [若 +0x180 & 0x10 → poly2D 分支；本样本无]
  n = readUInt16(); n×SoftPointerId → 句柄表 +0x2d8（n ∈ {0,1,2}）
  readUInt8 → +0x178（枚举 40 / 20 / 10）
  nb = readUInt8(); nb×SoftPointerId → 句柄表 +0x318（恒 0）
  readDouble → +0x188（恒 80.08）
  readDouble×4 → +0x1a8/+0x1b0/+0x1b8/+0x1c0（多为 0 / ±100，少数 400 / 66.667 / 2400…）
  readHardPointerId×4 (+0x360..+0x378) + SoftPointerId×2 (+0x380,+0x388)
  v>5:  u8 n → n×SoftPointerId 表 +0x210（0）；readBool +0x2c0（false）；
        readString +0x2c8（""）；readDouble +0x2d0（0.0）
  v>8:  SoftPointerId×2 (+0x1f8,+0x200)；u8 n → n×SoftPointerId 容器 +0x390（0）
```

`tools/arx/sim_wall.py` 按此顺序播放：**134/134 条墙体 body 逐位用满**（`out/arx/TCH_WALL_decoded.json`）。

**语义/对照（样本 01）**：

- `+0x138/+0x140` → `+0x150/+0x158` 是墙基线起点/终点：131/134 条在图纸世界坐标（如
  `(13563900.70,-330226.81) → (13563900.70,-329526.81)`，长 700），3 条在局部原点附近
  （如 `(0,1250) → (4680,1250)`，长 4680）。
- T3 对照：54/134 个起点、55/134 个终点与 T3 `WALL` 层 LINE 端点逐位重合（33 条两端都中，
  即墙交点）；0xFF9DD 的 T3 墙面线在 `x = 13563900.70 ± 100`（= 13563800.70 / 13564000.70），
  0xFF9DB 的墙面线在 `y = -330226.81 ± 100`，正好是基线 ± `+0x190` → `+0x190` 是半厚
  （或左/右偏移；74/134 条 +0x190 == +0x198，其余两侧不等）。T3 的墙面线在交点处被裁剪，
  所以不能要求每条墙的中点都落在 T3 线上。
- `+0x1a0` = 3000.0（全部）、`+0x188` = 80.08（全部）→ 墙高/层高与某个基准偏移（待差分确认）；
  `+0x178` 枚举 40/20/10（墙类别）；`+0x1a8..+0x1c0` 多为 0/±100。

### 6.2 `TCH_COLUMN` 已被 ARX 解出（23/23 exact fit + 23/23 T3 oracle）

`TDbColumn::dwgInFields`（`0xcdaa0`）：`TDbEntity::dwgInFields`（`TEntityBase`，102 bits）后
`v=readUInt8()`（≤7；23 条全部 `v=6`，走 `0xcdd82` 的 `v≤6` 路径）：

```
v=6
readPoint3d(+0x1b8)                   // 柱基准点 (x, y, 0)
0x455f10(filer, this+0x1e0)           // 轮廓段：u8 flag；u16 n；n×[Point2d(2×RD), Double(BD)]
readDouble(+0x1d0)                    // 恒 3000.0（柱高）
u8 → int (+0x1d8)                     // 2 = 圆柱（n=2 顶点 ±200, 角度 π）；0 = 多边形柱（n=6/12 顶点）
u8 n → n×SoftPointerId → 句柄表 (+0x270: 0..7)
u8 枚举 (+0x1dc)                      // 23 条恒 60（0x3c）
v>3: readUInt16(+0x2c0)（恒 0）; readHardPointerId(+0x2c8)
     若 [(+0x2c0)>>3]&1: String(+0x2d0) + Point2d(+0x2d8) + 2×HardPointerId + Double(+0x300)（本样本无）
v>4: u8 n → n×SoftPointerId → 句柄表 (+0x138: 恒 0)
v>5: readDouble(+0x2b0)（恒 80.08）; readHardPointerId(+0x2b8)
```

`out/arx/TCH_COLUMN_decoded.json`：**23/23 条 body 逐位用满**（816 / 1208 / 1988 bits）。
线格式修正（本节新证据）：`readPoint2d`（槽 `0x198`）是 **2×RD**（两个 64 位原始 double），
不是 2×BD；`BD` 的 `11` 码按 0.0 处理（2 bits）。

**T3 oracle（样本 01，23 条全中）**：

- 16 条多边形柱：解出的每个轮廓顶点都精确落在 T3 `COLUMN` 层 LINE 的端点上（16/16）。
- 7 条圆柱（`+0x1d8=2`）：T3 `COLUMN` 层是块参照 `_YZH`，insert == `+0x1b8`（逐位相同），
  scale 400 = 2×200（两个 ±200 的顶点）。
- `+0x1d0` = 3000.0（柱高）、`+0x2b0` = 80.08（与墙 `+0x188` 同一常量）。

### 6.3 `TCH_CURTAIN_WALL` 已被 ARX 解出（12/12 exact fit）

`TDbCurtainWall::dwgInFields`（`0x205270`）= **先调 `TDbWall::dwgInFields`（0x186480，§6.1）**
再读幕墙扩展（`v=readUInt8()≤3`，12 条全部 `v=2` 走 `0x2054f2`）：

```
v=2
u8 → +0x450                    // 恒 1
double×6 → +0x458,+0x460,+0x468,+0x470,+0x478,+0x480   // 100,100,100,100,0,0
u8 → +0x488（=1，列表1长度）; u8 → +0x489（=1，列表2长度）
清列表 +0x3d0 / +0x410
若 !(w180 & 0x100):    读 [+0x488]×double → 列表 +0x3d0
若 !(w180 & 0x10000):  读 [+0x489]×double → 列表 +0x410
HardPointerId×3 → +0x490,+0x498,+0x4a0
```

- `v>2` 分支（`0x205328`）带子版本字节 `s=readUInt8()`，double 走 `0x42eab0(s)`（`s≥16` 时字符串化）。
- `v==1` 且 `w180 & 0x80` 时会把 `w180` 的 bit7 清掉、bit0x10 置上（`0x2052ea`）。
- 12 条幕墙的 `w180` 是 `98560 = 0x18100`（1 条 `98572 = 0x1810C`）：`0x100` 与 `0x10000` 都置位，
  所以两个 double 列表都不读（长度字段仍是 1）；`used == main_bits`：12/12。
- `out/arx/TCH_CURTAIN_WALL_decoded.json`。

### 6.4 `TCH_DIMENSION2` 已被 ARX 解出（AC1027 9/9 + AC1018 8/8，T3 PUB_DIM oracle）

`TDbDimension2::dwgInFields`（`0x22af40`，反汇编 `out/arx/TDbDimension2_dwgInFields.txt`）
= `TDbEntity::dwgInFields`（`TEntityBase`：v=7, d1=150.0, d2=0.0, flag=0, fields_count=0, XDataMap 空，
86 bits）之后读 `v=readUInt8()`（≤2；样本 01 的 9 条与样本 09 的 8 条全部 `v=1`，走原始槽路径）：

```
v=1
Point3d → +0x130（3×BD；z 读后由代码清零到 +0x140）
Double  → +0x148   // 方向角：0 / π/2 / π / 3π/2（样本 01），0 / π / π/2 / 2π（样本 09）
Double  → +0x150   // ±6.6667 / ±13.3333（样本 01），±8 / ±16（样本 09）——语义未定
HardPointerId → +0x168（handle 流；0x319B / 0x8DD）
UInt16 n → n×Double → +0x170
UInt16 flags → +0x1f8；清表 +0x1b0
if flags & 0x02:  UInt16 n → n×[UInt16 tag, Point2d(2×RD)] → +0x1b0
if flags & 0x04:  UInt16 n → n×[UInt16 id, readString] → +0x200（串在 text 流，主流只有 id）
if flags & 0x01:  SoftPointerId → +0x1f0（handle 流）
if (flags>>4)&1（0x225d90）: Double +0x158, Double +0x160
if flags & 0x80:  UInt16 n → n×Double → +0x240
filer status
```

`v==2` 分支（`0x22afc4`）先读 `s=readUInt8()`，其余字段经 `0x42f490 / 0x42eab0 / 0x42ebe0 / 0x42f190 /
0x42f480 / 0x42f470` 带 `s` 的 helper 读（`s<16` 时等价于原始槽的 BD/RD/BS/句柄槽）；样本里没有 `v=2` 的记录。

`tools/arx/sim_dim.py`：样本 01 的 **9/9 条 exact fit**（384 / 448 / 582 / 786 / 852 / 860 / 992 bits，
main 与 text 流都用满；`out/arx/TCH_DIMENSION2_decoded.json`）。flags 只有 128 与 130
（0x80 恒置位且 `n_240=0`；4 条带 0x02 关联点，`n=1`）。

**T3 oracle（样本 01，T3 把标注导出成 `PUB_DIM` 层的 LINE / INSERT / MTEXT）**：

- `+0x170` 列表 = 该道标注链的实测尺寸，顺序与 T3 `PUB_DIM` MTEXT 标注文字一致：
  0xFF9CE 解出 `[4500, 5100, 5000, 7300, 3300, 4500, 600]`，T3 同一行（y≈-342748.96）从右到左的
  MTEXT 正是 `4500 / 5100 / 5000 / 7300 / 3300 / 4500`，再加一条竖排 `\A1;600`；
  单段标注 0xFF9C6 `[30300]` ↔ T3 `\A1;30300`，0xFF9CB / 0xFFA48 `[15000]` ↔ `\A1;15000`。
- `+0x1b0` 的 Point2d = 被改位/关联标注文字的位置：4 条 tie 的 Point2d 与 T3 `PUB_DIM` MTEXT 的
  insert **逐位相同**（`600` @13550991.21,-341676.81 与 13550991.21,-323676.81；
  `1200` @13549650.70,-324873.02 与 13582950.70,-324873.02）。
- tag 观测值 0 / 4 / 6；`0x22af40` 之后紧接的 `0x22b7f0` 是 `TDbDimension::dwgInFields`（另一个类，别混）。

### 6.5 `TCH_MTEXT` 已被 ARX 解出（AC1018 4/4）与 AC1018 双流定位

样本 01（AC1027）里**没有** `TCH_MTEXT`；4 条 `TCH_MTEXT` 在样本 09（AC1018，CLASSES `TDbMText`
class# 547）的 `out/sample09/payloads` 里，且只有整条记录的 raw payload（含 AcDbEntity 公共头），
没有 `palpa body` 切好的三流。为此新增：

- `tools/arx/ac1018.py`：移植 acadrust `DwgObjectReader::read_raw_record` / `read_common_data` /
  `read_common_entity_data` 的 R2004 分支。R2004 记录 = `[BS type_code][RL main_size_bits][H 自身 handle]
  [EED][B has_graphic + RL size + bytes][BB entity_mode][(H owner)][BL reactors + H×n]
  [B xdic_missing][(H xdic)][BS EN 颜色 (+BL packed/+BL transparency)][(H color_book)][BD linetype_scale]
  [H layer][BB lt flags (+H)][BB plotstyle flags (+H)][BS invisible][RC line_weight]`，之后 main 流到
  `main_size_bits` 为止是类字段，handle 流从 `main_size_bits` 一直到记录末尾。
  12 条 MTEXT/DIMENSION2 的 `body_start=196`；type_code 547/512 与 CLASSES 类号一致，自身 handle
  解析值与记录 handle 一致（证明公共头对齐正确）。
- `tools/arx/sim_ac1018.py`：AC1018 下 `readString` = TV（BS 字节数 + GBK 字节、含结尾 NUL，
  acadrust 读侧剥 NUL），句柄走 handle 流（H = 1 字节 code<<4|counter + counter 字节），
  其余位编码同 AC1027；字符串与其余字段读序同 ARX。

`TDbMText::dwgInFields`（`0x32bb10`）= `assertWriteEnabled` → **调 `TDbText::dwgInFields`（`0x32bbf0`）**
→ `v=readUInt8()`（>2 返回 `0x12d`）→ `v==2` 时 `s=readUInt8()` 再 `2×Double(s)`；`v≤1` 时 `2×readDouble`；
最后 filer status。因此 `TCH_MTEXT` 体 = TDbText 体 + `v` +（可选 `s`）+ 2 个 double（+0x170 / +0x178）。

结果（样本 09，4 条，`out/arx/sample09_ac1018_decoded.json`）：

| handle | main bits | text_v | text_str | text_pt | text_d1 | text_u1/u2 | mt_v | +0x170 | +0x178 |
|---|---|---|---|---|---|---|---|---|---|
| 0x204 | 874/874 | 2 | `强\r\n电\r\n` | 10694039.50, 2147828.34, 0 | 3.5 | 10 / 0 | 1 | 200.0 | 0.0 |
| 0x205 | 874/874 | 2 | `弱\r\n电\r\n` | 10694039.50, 2146246.93, 0 | 3.5 | 10 / 0 | 1 | 200.0 | 0.0 |
| 0x206 | 858/858 | 2 | `风\r\n井` | 10694039.50, 2143895.87, 0 | 3.5 | 10 / 0 | 1 | 200.0 | 0.0 |
| 0x207 | 858/858 | 2 | `水\r\n井` | 10691497.18, 2147308.74, 0 | 3.5 | 10 / 0 | 1 | 200.0 | 0.0 |

- main 流 4/4 一位不剩；handle 流 48/50（0x204/0x205）与 48/48（0x206/0x207），余 ≤2 padding 位：
  第一个 handle 是公共头的 layer（0x200），body 的 text style 是第二个 handle（0x202），
  公共头与 body 共用同一条 handle 流游标（`parse_layout` 返回的 handle reader 位置续读）。
- 同样的双流模拟顺带把样本 09 的 8 条 `TCH_DIMENSION2` 也跑通（**8/8**，main 流全满，
  handle 流只余 0 或 6 padding 位），与 §6.4 的 AC1027 结果互证。
- 样本 09 没有 `_t3` 导出，`强电/弱电/风井/水井` 是按字面判读；AC1027 的 `TCH_MTEXT`
  （`v=2` 带 `s` 的子版本路径）仍缺样本。

### 6.6 schema TOML 重写（`schema/classes/*.toml`）与 DSL 缺口

六类 TOML 已按 ARX 读序重写为 `status = "confirmed"`、`versions = ["1027"]`（每个 `doc` 标注 ARX 偏移与
oracle 分子/分母）：
`TCH_TEXT` / `TCH_OPENING`（替换旧 variant a，并删除已多余的 `TCH_OPENING.b.toml`）/ `TCH_WALL` /
`TCH_COLUMN` / `TCH_CURTAIN_WALL` / `TCH_DIMENSION2`。`TCH_RECTSTAIR.toml` 仍是占位。

本机没有 cargo/rustc，`palpa verify` 跑不了；新增 `tools/arx/schema_check.py` 按
`crates/palpa-codec/src/engine.rs` 的 `decode` / `encode_fields` / `roundtrip` 与 `cond.rs` 的条件语法
逐条复刻（含 BS/BL/BD 规范编码、点/字节/handle、条件、repeat、coerce），对每个 body 的 `main.bin`
做逐位往返并核对 `bits_consumed == manifest.main_bits`：

| TOML | 样本 | equal | 满位（consumed==main_bits） |
|---|---|---|---|
| `TCH_TEXT.toml` | `out/s01/body` 30 | 30/30 | 30/30（312 bits） |
| `TCH_OPENING.toml` | s01 40 + f1 100 + f2 265 + f3 40 + f4 96 + f6 285 | **826/826** | 826/826 |
| `TCH_WALL.toml` | `out/s01/body` 134 | 134/134 | 134/134（909 bits） |
| `TCH_COLUMN.toml` | `out/s01/body` 23 | 23/23 | 23/23（816/1208/1988） |
| `TCH_CURTAIN_WALL.toml` | `out/s01/body` 12 | 12/12 | 12/12（1209…1473） |
| `TCH_DIMENSION2.toml` | `out/s01/body` 9 | 9/9 | 9/9（384…992） |

需在能跑 Rust 的机器上复跑：`cargo run -q -p palpa-cli -- verify out/s01/body`，以及
`--dir out/body_f1 … f6` 与 `oracle out/s01/body --t3 …`（`insert_x/insert_y` 命名保持与 `oracle` 期望一致）。

**DSL 缺口（本轮写 TOML 时逐条撞到的，按影响排序）**：

1. **条件语言无条件按位运算**（`cond.rs` 只有比较 + `&&`/`||`/`!` + 括号，没有 `&`、`>>`、算术）。
   - 已用观测值等价式绕过：`flags1f8 == 130` 代 `flags & 0x02`，`flags1f8 == 128 || flags1f8 == 130`
     代 `flags & 0x80`，`eb_flag == 1 || eb_flag == 3` 代 `flag & 1`（样本 flag ∈ {0,3}）。
   - 无法表达：`TDbColumn` 的 `(w2c0 >> 3) & 1` 可选块、`TDbWall` 的 `+0x180 & 0x10` poly2D 分支、
     `TDbCurtainWall` 的 `!(w180 & 0x100)` / `!(w180 & 0x10000)` 双列表——后两者依赖的 `w180`
     还在不透明 blob 里（见 3），只能省略（样本均未走这些分支）。
2. **没有「重复异质组」（group）**：`repeat` 只能重复单个字段，不能重复一组不同 reader 的字段。
   - `TCH_COLUMN` 轮廓 `n×[Point2d rd, Double bd]`：按观测 n∈{2,6,12} 展开成 40 个字段（`o2_pt1`…`o12_ang12`），
     换顶点数的柱会回环失败（响铃而不是静默）。
   - `TCH_DIMENSION2` 的 `+0x1b0` `n×[UInt16, Point2d]` 只写了 `n=1`（样本全为 1）。
   - `TCH_OPENING` 曲线段 `n×[Point2d, Point2d, Double]`：样本 `n=0`，只读了计数。
3. **没有读取后变换**：`TCH_WALL` / `TCH_CURTAIN_WALL` 的 85 字节 `readBytes` + rol4/xor 反混淆不能在 DSL 表达，
   blob 以 `blob_raw`（`bytes`, `length=85`）原样保留；反混淆结果（起终点/半厚/墙高/标志）见 §6.1，
   由 `sim_wall.py` / `sim_curtain.py` 解出。blob 内字段因此不能用于后续条件。
4. **没有跨流字段**：R2007+ 的 text 流与 handle 流不占 main bits；`handle` reader 读的是 main 流内联 H，
   不等价于独立 handle 流。HardPointer/SoftPointer/句柄表都不进 TOML；TEntityFields 的 name 在 text 流，
   TOML 只读 tag 与主流里的值。
5. **条件求值不短路**：`And`/`Or` 两侧都会 `eval_node`，引用被条件跳过的字段会 `UnknownIdent` 报错。
   因此条件只能引用已必读的字段（例：`field1_double` 的守卫写成 `fields_count == 2` 而不是
   `tag1 == 200`，因为 `fields_count==0` 时 `tag1` 不在 env 里）。
6. **`bytes.length` 只能是字面量或单个整数字段**，不能写 `17*n` 这类表达式。

缺口 1–6 都不影响六类在现有样本上的全覆盖验证；若后续要写非样本分支（poly2D、幕墙列表、任意顶点数），
需先给 `palpa-schema`/`palpa-codec` 补 `&`/`>>`、`group`、或「解码变换钩子」。

**续 4 补记（Rust 实测后）**：`length` 在 Rust 侧是 `Option<String>`（TOML 里必须写 `"85"` 而不是 `85`，
已改）；DSL 还缺 **DD（bit double with default：2-bit 码 00=默认值/01=4 字节/10=6 字节/11=原始 RD）**
reader——`AcDbBlockReference` 的 scale 用它编码，所以 `TCH_BLOCK_INSERT` 只能停在 `insert_pt + data_flags`
（见 §6.8），其余字段要等 `reader = "dd"`。

### 6.7 AC1018 六类全部解出并被真 `palpa verify` 确认

- `tools/arx/split_sample09.py`：按 `ac1018.parse_layout` 把 `out/sample09/payloads` 的 222 条 raw payload
  切成 `out/sample09_1018_body/<class>/<handle>.{main,handles}.bin`（222 中 221 条切成功；
  `TCH_DBCONFIG` 0xA88 的公共头解析 EOF，未切）。类别：TCH_WALL 132、TCH_OPENING 40、TCH_TEXT 35、
  TCH_MTEXT 4、TCH_DIMENSION2 8、TCH_LINESTAIR 2、TCH_CURTAIN_WALL 1。
- `tools/arx/sim_sample09_1018.py`（六类 ARX 读序，TV 字符串内联、句柄只计数）：
  **TCH_TEXT 35/35、TCH_MTEXT 4/4、TCH_DIMENSION2 8/8、TCH_WALL 132/132、TCH_CURTAIN_WALL 1/1** 逐位用满。
- `tools/arx/sim_ac1018_open.py`：`out/body_ac1018` **85/85**、`out/body_ac1018_big` **2,600/2,600**、
  `out/sample09_1018_body` **40/40** 洞口 exact fit（手切 body 版；AC1018 2,685+40 条）。
- 写出的 AC1018 TOML（全部 `versions=["1018"]`）：
  `TCH_TEXT.1018.toml`、`TCH_MTEXT.1018.toml`、`TCH_DIMENSION2.1018.toml`、`TCH_WALL.1018.toml`、
  `TCH_CURTAIN_WALL.1018.toml`、`TCH_OPENING.1018a.toml` + `TCH_OPENING.1018b.toml`。
  洞口为什么拆两个变体：tag 值决定值类型是 double 还是 string，而 DSL 条件不能引用可能被跳过的
  `tag1`（`fields_count==0` 时不存在）；实测 2,685 条里 `count=0` 879、`count=1 tag101` 1,248、
  `count=1 tag200` 162、`count=2 (200,101)` 396。注意 tag200 的 double 0.0 编码 `10` 与空 TV 串
  （BS 长度 0 = `10`）逐位相同，所以 1018a（double 版）必须排在 1018b（string 版）前面，否则会把这 162 条
  静默解成空串。
- **真 `palpa verify --version 1018` 结果**（§6.9 的 Windows 构建）：
  `out/sample09_1018_body`：CURTAIN_WALL 1/1、DIMENSION2 8/8、MTEXT 4/4、TEXT 35/35、WALL 132/132、
  OPENING 1018a 7 + 1018b 33 = 40/40（每条恰被一个变体认领）；
  `out/body_ac1018`：OPENING 1018a 85/85；
  `out/body_ac1018_big`：OPENING 1018a 1,352 + 1018b 1,248 = 2,600/2,600。

### 6.8 `TCH_BLOCK_INSERT`（TDbBlockInsert，AC1027）10/10 exact fit

`TDbBlockInsert::dwgInFields`：`??_7TDbBlockInsert@@6BAcDbBlockReference@@@` @0x68ea58 第 31 槽 = `0x465be0`
（`TDbBlockInsert` 不在 `classes.tsv` 的 106 类里，因为它继承 AcDbBlockReference 而不是 AcDbEntity/AcDbCurve）。
读序（`tools/arx/sim_blockinsert.py`）：

```
AcDbEntity::dwgInFields（thunk 0x5f4e3c → acdb24 AcDbEntity::dwgInFields @0x7de3c，跳内部虚槽，不占主位）
AcDbBlockReference 字段（同 acadrust read_insert，AC1027）:
   Point3d insert (3×BD)         // T3 范围，如 (13567745.06, -336863.32, 0.0)
   BB data_flags
   scale: flags 0 → x=RD, y=DD(x), z=DD(x)；1 → y=DD(1),z=DD(1)；2 → x=RD,y=z=x；3 → 全 1
   BD rotation；normal = 3×BD；B has_attribs；若 true: BL owned_count（R2004+）；块 handle（handle 流）
v = readUInt8（≤4；10 条全 v=4）
u8 → +0x130（10 条全 0）
v==1: 0x465950 由 GetBlock2dFromBlock3d 推 2D 块 id（不占主位）；否则 HardPointerId → +0x138（handle 流）
(u8>>2)&1 且 v==2 时置 +0x130 bit3（不占主位）
v>3: TEntityBase::DwgInFields(this+0x18)（同 sim_opening.t_entity_base）
```

10/10 条 main 位逐位用满（383 / 447 / 451 bits）；scale 多为 0.192（±0.192 镜像），旋转 1.571/4.075/4.672/5.35；
TEntityBase v=7、d1=100.0、flag=0、fields_count=0。**未写 TOML**：DD reader 缺失（见 §6.6 补记），
只写到 `data_flags` 的 partial schema 意义不大，故暂不写。

### 6.9 Rust 侧实测（Windows，真 `palpa` 0.1.0）

Windows 本机原先没有 Rust；本轮装了 rustup 1.101.0（`x86_64-pc-windows-gnu` 宿主）+ 用 Rust 自带
`rust-lld`（`-C linker-flavor=ld.lld`）链接（本机无 MSVC，winlibs 的 binutils `as/ld/dlltool` 在这台机器上直接
崩溃，退出码 0xC0E90002）；`windows-sys` 的 raw-dylib 需要 `dlltool`，用一个 Rust 小 shim
（读 `-d/-D/-l`，给 .def 补 `LIBRARY` 行后调 `gcc-ld/lld-link.exe` 生成 import lib）顶替；
acadrust 用本地 `C:\temp\acadrust`（git rev 4733d712，与 Cargo.lock 一致）patch（github.com git 拉取不通）。
构建产物 `palpa.exe` 在 `C:\temp\palpa-target2\release\`（gcc-ld 运行库 dll 已拷到旁边；配置在
`%USERPROFILE%\.cargo\config.toml`；**不是仓库文件**）。然后在本机真实跑了：

- `palpa verify out\s01\body`（1027）：TCH_COLUMN 23/23、TCH_CURTAIN_WALL 12/12、TCH_DIMENSION2 9/9、
  TCH_OPENING 40/40、TCH_TEXT 30/30、TCH_WALL 134/134，**全部 differ=0**（248 条 = 259 减去 10 条
  BLOCK_INSERT + 1 条 DBCONFIG）；`TCH_BLOCK_INSERT` / `TCH_DBCONFIG` 显示 `-`（无 schema）。
- `palpa verify out\body_f1..f6`（1027，TCH_OPENING）：100/100、265/265、40/40、96/96、285/285 — 合计 826/826。
- `palpa verify out\f3_mtext_body`（1027，TCH_MTEXT）：4/4（见下）。
- `palpa verify out\sample09_1018_body --version 1018`：220/220（§6.7）；
  `palpa verify out\body_ac1018 --version 1018`：85/85；`out\body_ac1018_big`：2,600/2,600。
- `palpa oracle out\s01\body --t3 out\handoff\kit\01-T1_t3.dwg --version 1027`：
  TCH_OPENING 40 verified / 40 insert / **40 oracle hit**；TCH_TEXT 30/30/30；TCH_COLUMN 23 verified / 23 insert /
  **7 hit**（正好是 7 条圆柱 `_YZH` 块 insert）；其余三类无 insert_x 字段（墙 blob 不透明、幕墙/标注无 insert）。
- `palpa export out\s01\body --out out\s01\bodies.json --version 1027`：**248 verified, 11 unverified**
  （10 BLOCK_INSERT + 1 DBCONFIG）。
- `cargo test --release -p palpa-schema -p palpa-codec -p palpa-core`：14/14 通过。

**AC1027 的 `TCH_MTEXT` 也补上了**：样本 04（`out/filer/f3.json`，AC1027）有 4 条 `TCH_MTEXT` 记录，
原始 DWG 不在本机，但 filer 的 value token 流是逐位可重编码的，`tools/arx/recon_filer_main.py` 把 fields
重编码成 main.bin（`out/f3_mtext_body`），用与 §6.5 相同的读序模拟：**4/4 exact fit（388/388 bits）**，
真 `palpa verify --version 1027 out\f3_mtext_body` → **4/4**。值与 AC1018 的 4 条完全同构
（text_v=2、d1=3.5、u1=10、mt_v=1、+0x170=200.0、+0x178=0.0）。`schema/classes/TCH_MTEXT.toml` 由此写出。

### 6.10 `TCH_LINESTAIR`（TDbLineStair）解出：AC1027 18/18 + AC1018 2/2

`TDbLineStair::dwgInFields`（`0x3cb920`，反汇编 `out/arx/TDbLineStair_dwgInFields.txt`）
= `TDbStair::dwgInFields`（`0x3cba90`）+ 自己的 `v2` 段：

```
TDbStair::dwgInFields (0x3cba90):
  TDbEntity::dwgInFields → v=readUInt8 (≤4)
  v>3: s=u8; 0x42f190 UInt16→+0x130; 0x42eab0 Double→+0x138; 0x42f070 UInt8→+0x150;
       Double→+0x140/+0x148; 0x42f2b0 UInt32(BL)→+0x170; Double→+0x178/+0x180/+0x188;
       0x42ebe0 HardPointerId→+0x198,+0x190
  v≤3: UInt16(BL…BS)→+0x130; Double→+0x138; UInt8→+0x150;
       [v≥2: Double→+0x140,+0x148]；[v≥3: UInt32(BL)→+0x170; Double→+0x178,+0x180,+0x188;
       HardPointerId→+0x198,+0x190（handle 流）]
TDbLineStair 自身: v2=readUInt8 (≤3)
  v2>2: s=u8 + 同构 helper 读 +0x1a0,+0x1a8(Double)、+0x1b0(Point3d)、+0x1c8,+0x1d0(Double)
  v2≤2: +0x1a0,+0x1a8 Double；+0x1b0 Point3d；+0x1c8 Double；[v2>1: +0x1d0 Double]
```

- `tools/arx/sim_linestair.py`：sample09 AC1018 body **2/2 exact（1264 bits，v=3, v2=2）**；
  AC1027 用 `out/filer/f{1,2,3,4}.json` 的 filer token 重建 main.bin（`out/linestair_1027_body`）**18/18 exact**
  （804 / 860 / 868 / 932 bits，全部 v=3, v2=2）。
- 值：`+0x130=18`（踏步数？）、`+0x138=166.67`、`+0x150=19`、`+0x140/+0x148` 成对和为 1（0.578/0.422 或 0.4/0.6）、
  `+0x170=0`、`+0x178=200`、`+0x180=120`、`+0x188=120`；`+0x1a0=260`、`+0x1a8=1200`、
  `+0x1b0` 世界坐标点、`+0x1c8=π/2 或 3π/2`（方向）、`+0x1d0=0.0`。这些语义是按数值形状猜的（无 `_t3`）。
- schema：`TCH_LINESTAIR.toml`（1027）与 `TCH_LINESTAIR.1018.toml`；真 `palpa verify`：
  `out/linestair_1027_body` **18/18**、`out/sample09_1018_body` 里 `LINESTAIR 1018` **2/2**。

### 6.11 其余 TCH_* 类全部解出（AC1027，10 类 103 条 exact fit）+ DSL 扩展 `dd` / `group`

对 `out/filer/f*.json` 里剩余所有有天正记录的类，沿用 §6.10 的方法：反汇编 `dwgInFields`
（`out/arx/TDb*_dwgInFields.txt`，另有 `tools/arx/summ.py` 把反汇编压成“调用+目标偏移”清单），
用 `recon_filer_main.enc_fields` 把 filer token 重编码回 main 位流，`tools/arx/sim_misc.py`
按读序逐位复算，再用 `tools/arx/recon_all_misc.py` 落盘到 `out/misc_1027_body` 跑真 `palpa verify`。

| 类（DXF → C++） | dwgInFields | 样本 | exact-fit / 真 verify | 主要观察（v 值 → 分支） |
|---|---|---|---|---|
| `TCH_SLAB` → `TDbSlab` | `0x2b02c0` | 3（f2） | 3/3，782 bits | v=2；−120.0、1575.0、矩形 4 点、法向 (0,0,1) |
| `TCH_HANDRAIL` → `TDbHandRail` | `0x3737b0`（基 `0x29ee10`） | 9（f1/f2/f6） | 9/9，750/1350 bits | v=2；e138 枚举；n 个 (Point3d,double)；d1e0/d1e8/d1d8/u13c/u1f0 |
| `TCH_DRAWINGNAME` → `TDbDrawingName` | `0x2439e0` | 4（f4） | 4/4，643 bits | v=BS 3；图名“B户型标准层平面”/比例“1:100”在 text 流；5 doubles、1 bool、2 u16 |
| `TCH_ERRORMSG` → `TDbPromptMark` | `0x2a2720` | 2（f6） | 2/2，384 bits | v=3；u32、u8、“重合的墙体”、Point2d、40/40/0、u16=48208 |
| `TCH_RECTSTAIR` → `TDbRectStair` | `0x3ab520`（基 `0x29ee10`） | 4（f2） | 4/4，1726/1790 bits | v=6；175（踏步高?）、270（宽?）、9 步、30°=0.5236、3.5 |
| `TCH_SPACE` → `TDbSpace` | `0x2bcd70` | 20（f2/f3/f6） | 20/20，1388..5210 bits | v=7 旧分支；房号“1002”/房名“房间”、3000.0、面积 125400.0、“SOLID”/“ROOM”、3.5 |
| `TCH_ARROW` → `TDbSymbArrow` | `0x309980`（基 `0x30c8f0`） | 27（f1/f2/f4/f6） | 27/27，619..1007 bits | v=5；e158 箭头类型；文字“上”；折线 2 点；3.0/−1000.0/false |
| `TCH_ELEVATION` → `TDbSymbElevation` | `0x30a970`（基 `0x30c8f0`） | 18（f4） | 18/18，720 bits | v=4；flag ∈ {0,2}；标高文字“0.00000”；12.65；u1b8=71 |
| `TCH_DBCONFIG` → `TDbConfig` | `0x1ede70`（非实体） | 6（f1..f6 各 1） | 6/6，2109..2169 bits | v=11；d20=100、d28=3000；材料“普通砖/天然石材/钢筋混凝土/金属”；13 条 TEntityFields（tag 0/6/101/200，名如 `THvac_HideExtent`） |
| `TCH_BLOCK_INSERT` → `TDbBlockInsert` | `0x465be0` | 10（s01） | 10/10，409 bits | 见 §6.8；本轮补上 `TCH_BLOCK_INSERT.toml`（用 `dd`） |

共 **103 条**新增 exact fit（93 条 `out/misc_1027_body` + 10 条 `TCH_BLOCK_INSERT`）。
真 `palpa verify` 输出（`--version 1027`）：

```
out\misc_1027_body: ARROW 27/27、DBCONFIG 6/6、DRAWINGNAME 4/4、ELEVATION 18/18、ERRORMSG 2/2、
                    HANDRAIL 9/9、RECTSTAIR 4/4、SLAB 3/3、SPACE 20/20   （differ 全 0）
out\s01\body:       BLOCK_INSERT 10/10、DBCONFIG 1/1 + 原有 7 类 248/248 = 259/259（differ 全 0）
palpa export out\misc_1027_body → 93 verified, 0 unverified
```

反汇编里几个关键子结构（都已 exact-fit 验证）：

- `0x29ee10`（HandRail/RectStair 的公共基类读）：`TDbEntity::dwgInFields` → `base_v=u8`（≤3）
  `[base_v>2: s=u8]` → `SoftPointerId`（handle 流）→ status。
- `0x30c8f0`（SymbArrow/SymbElevation 的公共基类读）：`TDbEntity::dwgInFields` → `base_v=u8`（≤4）
  `[base_v>3: s=u8]` → HardPtr → Double → `[base_v>1: Double, HardPtr]` → `[base_v>2: UInt16]` → status。
- `0x455f10` = `TGGePoly2D` 读：`u8 ver` → `u16 n` → n × (`readPoint2d` = 2×RD + `readDouble` = BD)；
  `0x459ff0` 把同一个 `d_base` 写进每个顶点（不占位）。slab/space/arrow 的轮廓都用它。
- `TEntityFields::DwgIn` 的通用模式：`Int32 count (BL)` + count × (`tag=BS` + 按 tag 读值)。
  TCH_SPACE 的 1 条是 `tag=7`（u32，`填充真彩颜色`），TCH_DBCONFIG 的 13 条混有 tag 0(bool)/6(i32)/101(str)/200(double)。

**DSL 扩展**（`crates/palpa-schema/src/lib.rs`、`crates/palpa-codec/src/{engine.rs,value.rs}`，Python 镜像
`tools/arx/schema_check.py` 同步）：

- `reader = "dd"`：带默认值的 bit double（`00` 用默认 / `01` 只换低 4 字节 / `10` 先写字节 4,5 再写 0..3 /
  `11` 全 8 字节），语义同 acadrust `read_bit_double_with_default` / `write_bit_double_with_default`；
  字段用 `default = 1.0` 或 `default = "前面 f64 字段名"` 指定默认。用于 `TCH_BLOCK_INSERT` 的 scale y/z。
- `type = "group", reader = "group"` + 嵌套 `fields`（TOML 可写 `[[fields.fields]]` 或内联 `fields = [...]`），
  可带 `repeat` / `if`；嵌套字段名只在本 group 实例内可见，父作用域字段仍可被条件引用；
  解码成 `Value::Object`（JSON 对象），带 `repeat` 时是对象数组。两个用途：
  1) `TGGePoly2D` / 顶点列表（group 套 repeat group：poly → pts）；
  2) `TEntityFields` 的按 tag 分派：组内先读 `tag`（BS），再按 `tag == 0 / 6 / 200 / ...` 条件读对应值。
- 新增单测 `dd_and_group_roundtrip`；`cargo test --release -p palpa-schema -p palpa-codec -p palpa-core` **15/15**。

**“完全不需要打开天正吗？”** —— 分两层回答：

- 线格式（字段顺序、类型、宽度、条件分支、值）**不需要**开天正：ARX 反汇编 + filer/样本位流 exact-fit +
  可选 T3 oracle 已把有样本的 18 个 TCH_* 类全部解到逐位可重编码，`palpa verify` 全绿。
- 未定常量/枚举的**语义**（§9 清单：如 80.08、±半厚、+0x150 与 T3 字高的比例、各枚举位）静态只能给候选；
  最快的定名手段仍是在天正里做单变量差分（改一个属性 → 另存 → diff 位），也可以继续反汇编
  “消费端”代码（绘图/属性页）来推断，但更慢。GUI 差分实验本轮未做（见 §9 实验篮）。

### 6.12 天正内单变量差分实验 #1：`TCH_SPACE` 板厚 120→150（AutoCAD 2024 + T20V8）

**目标**：给 `TCH_SPACE` 未定字段定名。样本：`A:\Tangent\TArchT20V8\samples\上海别墅\FVilla-03.dwg`
（AC1018，14 个 TCH_SPACE：车库/餐厅/会客厅/门厅/客房/早餐/家庭厅/厨房/…/储藏）。

**流程**（在天正 T20V8 + AutoCAD 2024 里做；COM 自动化 + UIA + AutoLISP）：

1. `acad.exe /p TArch20V8 /t ...\sys24x64\acad.dwt` 启动（经 WMI `Win32_Process.Create` 启动，
   避免子进程随调用方 Shell 作业结束被回收），COM `Documents.Open(space-src.dwg)` →
   `SaveAs(path, 60)`（ac2013_dwg）得 AC1027 基线 `out/exp_space/space-base.dwg`（14 个 TCH_SPACE，353,672 B）。
2. AutoLISP `(sssetfirst nil (ssadd (handent "DA9")))` 选中“厨房”（handle 0xDA9），
   天正命令 `DXBJ`（对象编辑）→ 弹出“编辑房间”对话框（UIA 完整可见：编号 1003 灰、名称 厨房、
   板厚 120、类型 房间面积、粉刷层厚 0、比例 100、若干复选项）。
3. **对照 ctl**：不改任何值直接点“确定”→ 另存 `space-ctl.dwg`（AC1027，357,863 B）。
4. **实验 mod**：再次打开对话框，把“板厚” 120 改为 150（只改这一处），确定 → 另存
   `space-mod.dwg`（AC1027，357,868 B）。

**结果**（`palpa body <dwg> --class TCH_SPACE` → `tools/arx/sim_space_v9.py` 14/14 exact；
`tools/arx/space_v9_diff.py` 字段级差分）：

- **ctl vs base**（“确定”本身会重写该房间，17 处，仅 0xDA9）：
  `TEntityFields` `fields_count` 0→2，新增 `填充真彩颜色`(tag 7 u32 = −1073741824) 与
  `粉刷层厚度`(tag 200 double 0.0)；`s340` 填充图案 ''→'SOLID'；`poly1b0` 顶点顺序轮转（同一多边形，起点变了）；
  `d160` 13.686380983600866→13.686380983600825（尾数微差）；`d1a0` 14640.0→14941.634682715858（重算）。
- **mod vs ctl（纯单变量，恰好 1 处）**：`d2a8` **120.0 → 150.0** ⇒
  **`TDbSpace::+0x2a8` = 楼板厚度（对话框“板厚”，mm）**；其余字段与主位流逐位相同
  （`palpa diff space-ctl.dwg space-mod.dwg --class TCH_SPACE`：14 对 13 identical、1 differing，
  `differing_bits=0`、`text_differs=true` —— v9 格式下数值在 text 流字符串里）。

**顺带发现：AutoCAD 2024 + T20V8 重存的 AC1027 是新 v9/s16 线格式**：

- `TEntityBase::DwgInFields` 0x421340 走 v==9 新分支：`v=u8(9); s=u8(16);` d1/d2 经 `Double_v(s)`，
  `flag=UInt8_v(s)`；**s≥16 时所有版本化 helper（含句柄表计数、UInt8/16/32、Int32、Int8）改为从 text 流
  读字符串**（0x42eab0 → `_wtof`，0x42f070/UInt16/UInt32/Int32 …），不再占 main 位；
  然后 `TEntityFields::DwgIn`、`TDbXDataMap::Read`、尾部 GUID 字符串（+0x110，如 `{B0713E6B-…}`）。
- `TDbSpace::dwgInFields` v==8 分支（v>7，s=16）：`*_v(s)` 全部读 text 字符串；
  仅 `Point3d`（0x42f490，3×BD）与 `TGGePoly2D`（0x455f10 原语）仍在 main 位流。
- **数值字符串编码**（0x42eab0 s≥16 → 0x42f690 → 0x4abf90）：字符串每 2 个字母一对，
  `(c1−'A')*26+(c2−'A')`（0..675）→ `^ 0x05` → ASCII 字符；连起来就是十进制数字串
  （`CB`→'0'、`CA`→'1'、`BW`→'5'、`BR`→'.'…），再 `_wtof` 解析（如 `CACD…`→"120.0000000000000000"）。
  解码后：`eb_d1=50.0`（图面比例 1:50）、`u130=51360`、`d160`≈13.6864（房间面积，图面标注 13.69 m²）、
  `d168=14.85`、`d170=13.0356`、`d178=39.57`、`d198=3000.0`（层高）、`d1a0≈14640/14941.6`、`d1a8=13640`、
  `d2a8=120/150`（板厚）、`d298=5.0`、`d300=26.0`、`d308=18.0`、`u348=256`、`d358=100.0`（比例）、`d2b8=3.5`。
- 14/14 条 TCH_SPACE 的 main 与 text 位流均精确用满（main 706..1746 bits；text 16714..17318 bits）。
- 说明：旧 `schema/classes/TCH_SPACE.toml` 只覆盖 v=7 旧格式文件；v9 新格式解码器在
  `tools/arx/sim_space_v9.py`（`TEntityBase` v9 分支亦可推广到其他类）。

**实验产物**（`out/exp_space/`，`out/` 不入库）：`space-src.dwg`（AC1018 原件副本）、`space-base.dwg`、
`space-ctl.dwg`、`space-mod.dwg`；`body-{base,ctl,mod}-space/`（body + `space_v9_decoded.json`）；
`diff-ctl-mod.json`；工具 `tools/arx/sim_space_v9.py`、`tools/arx/space_v9_diff.py`。

### 6.13 v9/s16 线格式推广到 8 个类（259/259，main+text 双流 exact-fit）

在运行中的天正里用 COM 把 `out/handoff/kit/01-T1.dwg` 另存为 AC2013（`out/exp_space/t1-v9.dwg`），
`palpa body` 按类导出 8 个类 259 条 body（`out/v9_body_t1/`）。`tools/arx/sim_v9.py` 逐条复算
（每条同时要求 main 位与 text 位精确用满）：

| 类 | 记录数 | 类版本 v | exact | main bits | text bits |
|---|---|---|---|---|---|
| TCH_WALL | 134 | 12 | 134/134 | 238..302 | 9158 |
| TCH_OPENING (TDbOpening) | 40 | 6 | 40/40 | 320..332 | 11818..11940 |
| TCH_TEXT | 30 | 3 | 30/30 | 168 | 3966..3984 |
| TCH_COLUMN | 23 | 7 | 23/23 | 574 | 4278 |
| TCH_CURTAIN_WALL | 12 | 12 + v2=3 | 12/12 | 318 | 13248..13376 |
| TCH_BLOCK_INSERT | 10 | 4（AcDbBlockReference 原样 + TEntityBase v9） | 10/10 | 307..375 | 2694 |
| TCH_DIMENSION2 | 9 | 2 | 9/9 | 168..296 | 4760..8840 |
| TCH_DBCONFIG | 1 | 11（**无 s 字节、无版本化 helper**） | 1/1 | 2109 | 1968 |

线格式要点（新增/更正）：

- **v9 通用规则**：`s>=16` 时凡 `X_v(s)` 版本化 helper 一律从 text 流读 `TU` 字符串再经值字符串编码
  （`A`-对 → base26 → `^5` → ASCII 数字），只有原始 filer 调用留在 main 位流：`readPoint3d`
  (`0x42f490`, 3×BD)、`readString` (`0x1c00cc90`, TU→text)、`readBytes`、`TGGePoly2D` (`0x455f10`)、
  以及 **`readPoint2d`（slot 0x198，`0x42f480`）= 2×RD（裸 64 位 double，不是 2×BD）**。
  证据：TCH_DIMENSION2 `list1b0` 的点按 2×RD 解出 (13549650.70, −324873.02) 才用满 296/296 bits。
- **TDbWall v=12**（`0x1864e9`）：不再写旧的 0x55 字节混淆 blob；改为 Point3d 起点/终点 + 版本化
  Double/UInt32 字段（`flags180`、`d190/d198/d1a0` 等），`flags180 & 16` 时才有 `TGGePoly2D`。
  `0x42e870`（版本化 filer slot 0x178，文本值 '0'）用于 `+0x2c0`（墙）/ `+0x332`（洞口）。
- **TDbCurtainWall v2=3**：先走 TDbWall v=12，再读自身块；`flags180 & 0x100 / 0x10000` 为 1 时跳过
  两个 double 列表（样本 12/12 都跳过）。
- **TDbOpening v=6**：`u1b8 & 1 || u174 == 10` → 读 d1c0/d1c8；`u174 == 4` → 子对象（raw filer，
  `sub_7f530`：u8+4×double）；`u174 ∈ {6,7,10}` → d1d8；`u174 ∈ {6,10}` → d1e0；
  `0x2f0` 曲线段列表每项 = Point2d(2×RD)×2 + Double_v。`u174` 样本只有 0/1。
- **TDbColumn v=7**：Point3d 插入点 + `TGGePoly2D` 轮廓 + 版本化字段；`u2c0 & 8`（`sub_ccd10`）时
  才有 `+0x2d0` 字符串 + Point2d + double。
- **TDbDimension2 v=2**：`u1f8` 标志字：bit1 `+0x1b0` 列表（每项 u16 tag + Point2d 2×RD）、
  bit2 `+0x200` 列表（u16 tag + 字符串）、bit4 附加 2 double（`sub_225d90`）、bit7 `+0x240` double 列表。
- **TDbText v=3 / TDbBlockInsert v=4**：TDbBlockInsert 先读 AcDbBlockReference（原始，同旧格式），
  再 v=4/u130，再 TEntityBase v9；TDbText 即旧字段顺序换版本化读法。
- **TDbConfig（TCH_DBCONFIG，非实体）v=11**：全是 raw filer 调用 + text 流字符串（`stu`）；无 s；
  `TEntityFields::DwgIn`（+0x228）名字来自 text 流；`+0x258/+0x259` u8；`+0x19/+0x18/+0x1a` 为
  1-bit bool（filer slot 0x178）；`+0x260` double。
- **TEntityFields 命名条目**：v9 里 `name` 走 text 流、`tag` 走 main(BS)——TCH_OPENING 解出
  `门口线偏移距离`(200, double)、`门窗用途`(101, 字符串："普通门"/"电梯门")；TCH_DBCONFIG 解出 13 项
  （`凸窗加保温`、`单行文字样式`=STANDARD、`幕墙样式界限比例`=150、`轴号字高系数`=0.7 …）。
- **XDataMap**：样本里恒空 → text 流固定三串 `TDBXDATAMAP_BLOCK_BEGIN_` / `…_END_` / GUID
  `{B0713E6B-AFF6-4871-A273-7896834D6676}`（与旧格式相同）。

### 6.14 DSL 扩展：text 流读器 `stu` / `sv`、条件位运算、v9 TOML 与真 `palpa verify`

- `palpa-schema`：`Reader` 新增 `stu`（text 流 TU 字符串）与 `sv`（text 流值字符串 → 按字段类型解析）。
- `palpa-codec`：新增 `TextStream`（按位读 `TU`：BS 字符数 + UTF-16LE）、`decode_value_string`（A-对值字符串
  解码）、`decode_with_text` / `roundtrip_with_text`；`Decoded`/`RoundtripReport` 增加 text 位消耗；
  编码侧 `stu`/`sv` 不占主位流；`cond.rs` 增加整数字位运算 `&` `|`（优先级低于比较、高于 `!`/primary，
  用于 `flags180 & 16 != 0` 等守卫）。`palpa-cli`：`verify`/`export` 自动配对 `<stem>.text.bin`，
  仅当 schema 用 text 读器时走双流 roundtrip；`--version 1027v9` 选择 v9 变体（数值部分仍按 1027 解析）。
- 新增 8 个 v9 TOML：`schema/classes/TCH_{TEXT,WALL,CURTAIN_WALL,OPENING,COLUMN,DIMENSION2,BLOCK_INSERT,DBCONFIG}.v9.toml`
  （`variant = "v9"`, `versions = ["1027v9"]`）。
- 实测（真 Rust `palpa.exe verify out/v9_body_t1 --version 1027v9`）：**8 类 259/259 equal**，
  main 与 text 双流都消耗到位（如 TCH_WALL 301/303 + t9319）；`export --version 1027v9` → 259 verified / 0
  unverified（`out/v9_body_t1/export_v9.json`）。旧格式回归：`verify out/s01/body --version 1027` 仍 259/259；
  `cargo test` 15 项通过。
- Python 镜像 `tools/arx/schema_check.py` 同步支持 `stu`/`sv`/`&`/`|`/双流：v9 TOML 对 `out/v9_body_t1`
  **259/259 equal 且 259 full-bit**（main+text 用满 manifest）；旧 s01 259/259 不变。
- 局限：XDataMap 只建模空表（3 个哨兵/尾串）；handle 流未建模（不占 main/text 位，不影响 exact-fit）。

## 7. 复现

```powershell
python -m pip install pefile capstone
python tools/arx/arx_classes.py                 # -> out/arx/classes.tsv（106 类）
python tools/arx/arxlib.py                      # 自检：PE/导出
python tools/arx/filer_ann.py 0x278600 0xb40 out/arx/TDbOpening_dwgInFields.txt
python tools/arx/filer_ann.py 0x279140 0x8b0 out/arx/TDbOpening_dwgOutFields.txt
python tools/arx/sim_text.py                    # TCH_TEXT 30/30 exact fit
python tools/arx/sim_opening.py                 # 样本 01 洞口（40/40 exact fit）
python tools/arx/sim_open_all.py                # 6 份 AC1027 洞口 826/826 exact fit
python tools/arx/sim_wall.py                    # 样本 01 墙体（134/134 exact fit）
python tools/arx/sim_column.py                  # 样本 01 柱（23/23 exact fit + 23/23 T3 oracle）
python tools/arx/sim_curtain.py                 # 样本 01 幕墙（12/12 exact fit）
python tools/arx/sim_dim.py                     # 样本 01 标注 TCH_DIMENSION2（9/9 exact fit）
python tools/arx/ac1018.py                      # 样本 09 AC1018 记录头 → body_start=196 / handle_start
python tools/arx/sim_ac1018.py                  # 样本 09 AC1018 双流：TCH_MTEXT 4/4 + TCH_DIMENSION2 8/8
python tools/arx/schema_check.py                # Python 复刻 engine.rs：全部 TOML 校验
python tools/arx/trace_main.py wall             # 主位流读序（wall/column/curtain/dim/opening）
python tools/arx/filer_ann.py 0x22af40 0x8a5 out/arx/TDbDimension2_dwgInFields.txt
python tools/arx/filer_ann.py 0x32bb10 0x2c0 out/arx/TDbMText_dwgInFields.txt
python tools/arx/filer_ann.py 0x465be0 0x110 out/arx/TDbBlockInsert_dwgInFields.txt
python tools/arx/thunk.py 5f40aa 5f4e3c         # 导入 thunk → acdb24 符号名

# AC1018 / 续 4
python tools/arx/split_sample09.py              # sample09 payloads → out/sample09_1018_body
python tools/arx/sim_sample09_1018.py           # AC1018 六类 exact fit（TEXT 35/MTEXT 4/DIM 8/WALL 132/CURTAIN 1/OPEN 40）
python tools/arx/sim_ac1018_open.py out/body_ac1018 out/body_ac1018_big out/sample09_1018_body
python tools/arx/recon_filer_main.py out/filer/f3.json TCH_MTEXT out/f3_mtext_body
python tools/arx/sim_blockinsert.py             # TDbBlockInsert 10/10 exact fit（AC1027）
python tools/arx/sim_linestair.py               # TCH_LINESTAIR：AC1027 18/18 + AC1018 2/2 exact fit
palpa.exe verify out\linestair_1027_body        # TCH_LINESTAIR 1027 18/18

# 续 6：v9/s16 泛化（8 类 259/259）+ DSL stu/sv + 差分 E1–E14
python tools\arx\sim_v9.py out\v9_body_t1                       # 8 类双流 exact-fit
palpa.exe verify out\v9_body_t1 --version 1027v9                # v9 TOML 259/259 equal
palpa.exe export out\v9_body_t1 --out out\v9_body_t1\export_v9.json --version 1027v9
python tools\arx\schema_check.py --dir out\v9_body_t1 TCH_WALL.v9.toml TCH_TEXT.v9.toml ...  # Python 镜像
python tools\arx\find_versioned_helpers.py                      # *_v(s) 版本化 filer helper 清单
python tools\arx\v9trace.py 0x186480 --arx out\arx\sys24x64\tch_kerncmd.arx   # 任意 ARX 带注解反汇编
python tools\arx\scan_dlgids.py                                 # 在各 ARX 里按控件 ID/标题定位对话框
out\exp_space\room_exp.ps1 -name e05-fill -action toggle -id 5429 -prev body-e04-areaunit-space -prevdwg e04-areaunit

# 续 5：misc 类（SLAB/HANDRAIL/DRAWINGNAME/ERRORMSG/RECTSTAIR/SPACE/ARROW/ELEVATION/DBCONFIG）
python tools/arx/summ.py out\arx\TDbSpace_dwgInFields.txt        # 反汇编压缩视图（可选）
python tools/arx/sim_misc.py                                     # 9 类 exact-fit 汇总（Python 模拟器）
python tools/arx/recon_all_misc.py                               # filer token → out/misc_1027_body（93 条）
python tools/arx/schema_check.py --dir out\misc_1027_body        # Python 镜像校验 9 个 TOML
palpa.exe verify out\misc_1027_body --version 1027               # 93/93
palpa.exe verify out\s01\body --version 1027                     # 259/259（含 BLOCK_INSERT 10 + DBCONFIG 1）
palpa.exe export out\misc_1027_body --out out\misc_1027_bodies.json --version 1027

# 真 palpa（Windows 构建，见 §6.9；exe 在 C:\temp\palpa-target2\release\palpa.exe）
palpa.exe verify out\s01\body
palpa.exe verify out\body_f1                 # 同理 f2 f3 f4 f6
palpa.exe verify out\f3_mtext_body
palpa.exe verify out\sample09_1018_body --version 1018
palpa.exe verify out\body_ac1018 --version 1018
palpa.exe verify out\body_ac1018_big --version 1018
palpa.exe oracle out\s01\body --t3 out\handoff\kit\01-T1_t3.dwg --version 1027
palpa.exe export out\s01\body --out out\s01\bodies.json --version 1027
```

脚本说明：`arxlib.py`（PE+导出+vtable 读取）、`ann.py`/`filer_ann.py`（带 Filers 槽位名注释的
反汇编）、`pdata.py`（.pdata 函数边界）、`thunk.py`（IAT thunk → 符号名）、
`nameof.py`/`dataref.py`（符号/数据引用）、`sim_text.py`/`sim_opening.py`/`sim_open_all.py`/
`sim_wall.py`/`sim_column.py`/`sim_curtain.py`/`sim_dim.py`（六类 ARX 模拟）、
`ac1018.py`/`sim_ac1018.py`（AC1018 R2004 头 + 双流：MTEXT、DIMENSION2）、
`schema_check.py`（palpa-codec 的 Python 复刻，校验 schema TOML）、
`trace_main.py`（把模拟器的 main 位读取序列打出来，供写 TOML 用）。

## 8. 边界

只分析本机已安装、用于格式互操作的天正/AutoCAD 模块；不涉及授权、加密锁、加密图纸的绕过，
也不分发任何天正二进制。`out/arx/sys24x64/*.arx` 仅作本机证据，`out/` 不入库。

## 9. 语义未定常量 / 枚举清单（待差分实验）

以下是**线格式已 exact-fit、语义未定**的量；建议用天正单变量差分（改一个属性 → 另存 AC1027 →
`palpa diff` / `sim_*.py` 重放 → 看哪个字段/位变了）。每项给出「字段 → 观测值 → 候选解释 → 实验」。

**通用 `TEntityBase`**

| 字段 | 观测 | 候选 | 实验 |
|---|---|---|---|
| `+0x8`（eb_d1） | 文字 100/150；墙/柱/洞口 100；标注 150 | 图面比例 1:100/1:150 之类 | 改当前注释比例后重存，看它是否跟着变 |
| `+0x10`（eb_d2） | 全部 0.0 | — | — |
| `+0x8` 与 T3 的关系 | 与 T3 几何无关 | — | — |

**`TCH_WALL`（`+0x180/+0x190/+0x198/+0x1a0/+0x188/+0x178`）**

| 字段 | 观测 | 候选 | 实验 |
|---|---|---|---|
| blob `+0x180` dword | 0/2/12/14/1036/1038/8192/8194/24578 | 墙标志位组：0x80? 0x100? 0x10000? 0x200? 0x400? | 改「墙对齐/保温/材料/是否幕墙」逐位看 |
| blob `+0x190` / `+0x198` | 100/0/50/20；74/134 两条相等，其余不等 | 左/右半厚（T3 面线 = 基线 ± `+0x190`） | 改「墙厚」200→240、改「左/右对齐」 |
| blob `+0x1a0` | 恒 3000.0 | 墙高/层高 | 改「墙高」或层高，看是否变 |
| `+0x188`（与柱 `+0x2b0` 同值） | 恒 80.08 | 某个基准偏移/字高（两处相同） | 改「墙厚/柱表」无关属性不应动；试改「默认层高/标注比例」 |
| `+0x178` | 40 / 20 / 10 | 墙类别枚举（3 种） | 切换「墙体类型/结构/填充」 |
| `+0x1a8..+0x1c0` | 多为 0/±100，少数 400/66.667/2400 | 层高/高度相关的扩展量 | 改墙高/楼层数 |

**`TCH_COLUMN`（`+0x1dc=60`、`+0x2b0=80.08`、轮廓 double、`+0x1d8`、`+0x1d0`）**

| 字段 | 观测 | 候选 | 实验 |
|---|---|---|---|
| `+0x1dc` u8 | 恒 60（0x3c） | 材料/柱类型枚举 | 切换柱类型/混凝土标号 |
| `+0x2b0` | 恒 80.08 | 同墙 `+0x188` | 同上 |
| 轮廓 double | 恒 π（每条） | 圆弧角/转角 | 改「圆柱直径/异形柱」 |
| `+0x1d0` | 恒 3000.0 | 柱高（已确认） | 改柱高确认 |

**`TCH_OPENING`（`+0x158`、`+0x170`、`+0x180`、`+0x1b8`、`+0x1f0`、`+0x238` 等）**

| 字段 | 观测 | 候选 | 实验 |
|---|---|---|---|
| `+0x158` | 100（多数门）/60/200/50；== \|T3 scaleY\| 仅 5/40 | 框厚/洞口深（与块 scaleY 不一致） | 改「门窗厚/墙厚」 |
| `+0x170` u8 | 0/1/2/3（门 0..3、窗 2/3） | 开启方向/编号序号 | 翻转「开启方向/左开右开」 |
| `+0x180` Point3d | 第 2 个点，与 T3 插入点不重合 | 洞口另一点/标注点 | 拖「洞口位置/编号位置」 |
| `+0x1b8` u16 | 0/64/512/1536（全偶） | 标志位组（0x40 / 0x200 / 0x400） | 改「是否落地/是否推拉/编号显示」 |
| `+0x238`/`+0x2c0`/`+0x2e0`/`+0x2e8` | 3.5 / 100 / 40 / 40 | 字高/间距/线宽等常量 | 改「编号字高/框线宽」 |
| `+0x1f0`、`+0x1e8`、`+0x330`、`+0x332`、`+0x340..+0x358` | 100 / 0 / 7 / false / 0 | 未定 | 改「编号显示/比例」 |

**`TCH_TEXT`（`+0x150`、`+0x158`、`+0x168=10`、`+0x16c=0`）**

| 字段 | 观测 | 候选 | 实验 |
|---|---|---|---|
| `+0x150` | 房间名 1.8393574297188562 → T3 207.2187（比值 8900/79）；上/下 2.7 → 205.0633（6000/79）；面积 10.0 → 751.05 | 未定：T3 字高 = d1 × 每记录不同的因子 | **改字高 ×2**：看 `+0x150` 是否变、T3 字高如何变（最关键） |
| `+0x158` | 恒 0.0 | 旋转角/宽度因子？ | 改旋转/宽度因子 |
| `+0x168`/`+0x16c` | 恒 10 / 0 | 对齐方式枚举/宽度因子 | 改对齐（左/中/右）、宽度因子 |

**`TCH_DIMENSION2`（`+0x150`、`+0x1f8`、`+0x1b0` tag、`+0x240`）**

| 字段 | 观测 | 候选 | 实验 |
|---|---|---|---|
| `+0x150` | ±6.6667 / ±13.3333（s01）；±8 / ±16（s09） | 标注线偏移/文字偏移（如 1000/75、1000/150 的倒数） | 拖动标注线偏移或文字位置 |
| `+0x1f8` | bit 0x80 恒置、bit 0x02 偶发；0x04/0x01/0x10 未观测 | 关联点/字符串表/软指针/附加 double 的守卫位 | 拖文字→看 0x02 与 `+0x1b0`；加「改写文字」看 0x04 |
| `+0x1b0` tag | 0 / 4 / 6 | 关联点类型（端点/中点/文字位） | 拖文字/改标注关联 |
| `+0x168` 句柄 | 0x319B（s01）/ 0x8DD（s09） | 标注样式（DIMSTYLE） | 换标注样式 |
| `+0x240` | 恒空 | 附加 double 列表 | 改「公差/前缀」看是否写入 |

**`TCH_MTEXT`（`+0x170=200.0`、`+0x178=0.0`）**

| 字段 | 观测 | 候选 | 实验 |
|---|---|---|---|
| `+0x170` | 恒 200.0 | 多行文字宽度/字宽 | 改「宽度/字宽」；另存 AC1027 补 AC1027 样本（现有 4 条全是 AC1018） |
| `+0x178` | 恒 0.0 | 行距/旋转 | 改行距/旋转 |

**`TCH_SPACE`（2026-12-27 差分实验 #1–#14，§6.12 + 本节）**

编辑房间对话框（`DXBJ`）单变量差分：以 `space-ctl.dwg`（对话框 OK 一次后的状态，厨房 DA9，板厚 120，
e34=1，u288=4）为基线，每次只改一个控件 → 确定 → 另存 AC1027（v9）→ `palpa body` → `sim_space_v9`
+ `space_v9_diff`（TCH_SPACE）与整图 `palpa diff`（所有类，捕获写到 TCH_DBCONFIG 的位）。
产物 `out/exp_space/exp/e01..e14-*.dwg`、`body-e*-space/`、`body-e*-cfg/`。

| 字段（TCH_SPACE） | 观测（差分实验） | 结论 |
|---|---|---|
| `s150`（+0x150） | 恒 "1003"；控件 1060「编号」禁用 | 房间编号（只读） |
| `s158`（+0x158） | E01：厨房→厨房A，**唯一变化** | **房间名称**（对话框「名称」） |
| `d2a8`（+0x2a8） | §6.12：120→150 唯一变化 | **楼板厚度（板厚）** |
| `u288`（+0x288 u8） | E05：+0x80「显示填充」；E06：+0x40「按一半面积计算」；E07：−0x04「封三维地面」；E08：+0x08「显示轮廓线」；E09：+0x01「屏蔽掉背景」 | **显示/计算标志位组**：0x01 屏蔽背景、0x04 封三维地面、0x08 显示轮廓线、0x40 按一半、0x80 显示填充；0x02/0x10/0x20 未观测 |
| `i33c`（+0x33c i8） | E12：类型 combo 0→1（房间面积→套内面积），唯一变化 | **面积类型枚举**（combo 5370：0 房间面积/1 套内面积/2 建筑轮廓面积/3 洞口面积/4 公摊面积/5 阳台面积） |
| `d160`（+0x160） | 13.6863809836…，图面 13.69 m²；E13 粉刷层厚 0→20 后 13.6864→13.3892 | 房间面积（m²，随粉刷层厚内缩重算） |
| `d1a0`（+0x1a0） | 14640→14941.63（OK 副作用）；E13 后 14941.63→14781.12 | 面积类派生量（随内缩同步减 160.5；候选：地面/展开面积） |
| `TEntityFields` `粉刷层厚度`(tag 200) | E13：粉刷层厚 0→20 → 0.0→20.0，同时 `poly1b0` 轮廓各顶点内缩 20、d160/d1a0 重算 | **粉刷层厚**（+0x60 条目），写字段 + 重算轮廓/面积 |
| `s340` + `填充真彩颜色`(tag 7) | §6.12 ctl：OK 后 ''→SOLID、新增两字段 | 填充图案/真彩颜色（OK 副作用） |
| `poly1b0` | 顶点起点轮转（OK）；E13 内缩 | 房间净轮廓多边形（TGGePoly2D） |
| `d198` 3000.0 / `d1a8` 13640 / `d168` 14.85 / `d170` 13.0356 / `d178` 39.57 / `d298` 5.0 / `d300` 26.0 / `d308` 18.0 / `d358` 100.0 / `d2b8` 3.5 / `u130` 51360 / `u348` 256 | E01–E14 均未变 | 层高/周长/字高/偏移/比例等常量级字段，仍待差分 |

**写进 `TCH_DBCONFIG`（TDbConfig）的对话框开关**（整图 `palpa diff` + `sim_v9.dec_dbconfig` 解码）：

| 控件（ID） | 效果 | 结论 |
|---|---|---|
| 标注面积（5166） | E03：e34 9→8（bit0 清） | `TDbConfig+0x34` bit0 = 标注面积 |
| 面积单位（5169） | E04：e34 8→10（bit1 置） | +0x34 bit1 = 面积单位 |
| 显示房间编号（5427）/ 显示房间名称（5426） | E02/E10/E11/E14：e34 按 **(编号,名称) 状态** 编码：仅名称=0x00、仅编号=+0x04（bit2）、都显示=+0x08（bit3）、都不显示=+0x10（bit4） | +0x34 的 bit2..bit4 是「编号/名称显示模式」状态位（非独立开关）；基线 (0,1)=0 |
| 粉刷层厚、板厚、类型、显示填充、按一半、封三维、轮廓线、屏蔽背景 | 只改 TCH_SPACE（或 text），`TCH_DBCONFIG` 仅 text 尾差 | — |

**对话框静态定位（任务 5）**：控件在 `tch_kerncmd.arx`（`A:\Tangent\TArchT20V8\sys24x64`，不在 `out/arx`
的拷贝里，可再拷）。`DoDataExchange` @`0x26b460` 的 DDX 调用把控件 ID 映射到对话框对象（`rsi`）成员：
`0x416cad`=DDX_Text（0x425 名称→+0x300，0x42a 板厚→+0x310，0x42b 粉刷层厚→+0x328）；
`0x41686f`=DDX_Check（0x13ca 屏蔽背景→+0x318，0x13ea 封三维地面→+0x31c，0x142e 标注面积→+0x320，
0x1431 面积单位→+0x324，0x14fd 显示轮廓线→+0x3f8，0x14fe 按一半→+0x3fc，0x1533 显示编号→+0x404，
0x1532 显示名称→+0x408，0x1535 显示填充→+0x40c）；`0x416ee7`=DDX_CBIndex（0x14fa 类型→+0x3f4）；
`0x416875`=DDX_CBString/Text（0x153d→+0x418，0x14fb 颜色→+0x618）；`0x416ed5`（0x153b 比例→+0x8f8，
0x146f→+0x900）。`0x26c8a0` 附近：combo 类型=2（建筑轮廓面积）时禁用「显示房间编号/名称」两个复选框
（`0x1532/0x1533` EnableWindow），其它类型启用。`scan_dlgids.py` 可按控件 ID/汉字节标题在 30 个 ARX 中定位；
`scan_member_refs.py` 可扫 `[reg+disp]` 引用。

**建议的差分实验篮（一张底图，每次只改一处，存 AC1027；若天正只能存 2004 则另存 -2004）**：
墙厚 200→240、墙高改、墙类型切换、墙对齐翻转、柱类型/柱高改、门窗宽 1000→1200、窗台 900→600、
开启方向翻转、门窗用途「普通门→普通窗」、门窗编号显示开关、文字字高 ×2、文字对齐改居中、
文字宽度因子改 0.8、标注文字拖动、标注线偏移改、标注样式换、多行文字宽度改。
回流后 `palpa diff a.dwg b.dwg --class TCH_WALL --json out/diff.json`，或对 body 重放 `sim_*.py`
并对比 `TCH_*_decoded.json`。`exp-01..exp-06` 的原始清单仍见 `out/handoff/kit/WINDOWS-EXPERIMENTS.md`。
