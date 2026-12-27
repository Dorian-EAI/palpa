# MAC 融合交接说明（2026-12-27 第十一轮：v9/s16 泛化 + DSL `stu`/`sv` + 差分 E01–E14）

> 读者：拿到整份 `palpa` 工作区拷贝、要在 macOS 上继续/融合的同事或 agent。
> 本文件只讲「这轮改了什么、结果如何验证、融合时注意什么」；完整技术细节在
> `docs/ARX-REPORT.md`（§6.13 / §6.14 / §9 / §7）与 `.workbuddy/memory/2026-12-27.md`（十一续）。

## 0. 一句话状态

AutoCAD 2024 + 天正 T20V8 重存的 AC1027 走新 **v9/s16** 线格式：数值改从 text 流读
'A'-对编码的值字符串。本轮把它从 TCH_SPACE 推广到 8 个类（**259/259 记录，main+text 双流 exact-fit**），
DSL 加 `stu`/`sv` 双流读器并落成 8 个 `*.v9.toml`（真 `palpa verify --version 1027v9` = 259/259 equal），
并用天正「编辑房间」对话框做了 14 组单变量差分（语义表进 ARX-REPORT §9）。
全部为正交新增，未破坏旧格式（`verify out/s01/body --version 1027` 仍 259/259；`cargo test` 15/15）。

## 1. 拷贝范围 / 目录清单

工作区不是 git 仓库，直接整目录拷。`out/` 是证据与实验产物（不入库，但这次建议一起拷）：

| 路径 | 内容 | 是否必须 |
|---|---|---|
| `crates/` | Rust 工作区（palpa-schema / palpa-codec / palpa-dwg / palpa-core / palpa-cli） | 必须 |
| `schema/classes/` | 26 个旧 TOML + **8 个新 `*.v9.toml`** | 必须 |
| `tools/arx/` | Python 反汇编/exact-fit 工具（本轮新增见 §2） | 必须 |
| `docs/` | ARX-REPORT.md（主报告，本轮新增 §6.13/§6.14）、REA-REPORT.md、PRD.md、WINDOWS-EXPERIMENTS.md、本文件 | 必须 |
| `.workbuddy/memory/2026-12-27.md` | 全天过程记录（十续=差分#1，**十一续=本轮**） | 建议 |
| `out/arx/sys24x64/` | ARX 副本：`tch_kernal.arx`、`tch_common.arx`、`tch_public.arx`、`tch_initstart.arx`、**`tch_kerncmd.arx`**（本轮新拷） | 建议（静态分析证据） |
| `out/arx/*.txt` | 各类 `dwgInFields` 带注解反汇编 + 本轮 `TDbConfig_v9_trace.txt`、`TDbDim2_v9_trace.txt`、`TDbDim2_out_trace.txt` | 建议 |
| `out/v9_body_t1/` | **t1-v9.dwg 的 8 类 259 条 body**（`<CLS>/<handle>.{main,text,handles}.bin`）、`manifest_<CLS>.json` + `manifest_all.json`、`v9_decoded.json`（sim_v9 输出）、`export_v9.json`（palpa export 输出） | **必须**（验证 v9 TOML 用） |
| `out/exp_space/` | TCH_SPACE 差分实验：#1 的 `space-{src,base,ctl,mod}.dwg`、`body-{base,ctl,mod}-space/`；`t1-v9.dwg`、`t1-src.dwg`；**E01–E14**：`exp/e01..e14-*.dwg`、`body-e*-space/`、`body-e*-cfg/`；Windows 驱动脚本 `room_*.ps1`（Mac 不可用） | 建议（语义证据） |

## 2. 本轮改动 / 新增文件

### 2.1 Rust
- `crates/palpa-schema/src/lib.rs`：`Reader` 新增 `Stu`（text 流 TU 字符串，BS 字符数 + UTF-16LE）
  与 `Sv`（text 流值字符串 → 按字段类型解析）；`check_pair` 允许 `string+stu`、任意数值/布尔类型 + `sv`。
- `crates/palpa-codec/src/engine.rs`：
  - 新增 `TextStream`（按位读 `TU`）、`decode_value_string`（'A'-对 → base26 → `^5` → ASCII）、`decode_sv`；
  - 新增 `decode_with_text` / `roundtrip_with_text`（`text=None` 时等价旧行为）；
    `Decoded`、`RoundtripReport` 增 `text_bits_consumed` / `text_total_bits` / `text_bits_in`，`to_json` 带出；
  - `roundtrip_with_text` 的 `equal` = 主位流逐位相等 且 text 流用到最后一位（余 <8 位且全 0 的字节填充允许）；
  - 编码侧：`stu`/`sv` 字段不写主位流（roundtrip 只比主位流 + text 消耗到位）。
- `crates/palpa-codec/src/cond.rs`：条件语言加整数字位运算 `&` `|`（优先级：比较 < `|` < `&` < `!`/primary），
  用于 `flags180 & 16 != 0` 之类守卫；新增单测。
- `crates/palpa-codec/src/lib.rs`：导出 `decode_with_text`、`roundtrip_with_text`、`decode_value_string`、`TextStream`。
- `crates/palpa-cli/src/main.rs`：`verify`/`export` 对每个 `*.main.bin` 自动找同名 `.text.bin`；
  **仅当 schema 使用 `stu`/`sv`** 时走 `roundtrip_with_text`（否则保持旧的主位流 roundtrip，避免旧 TOML 因 text 未建模被误判）；
  `--version 1027v9`：`version_opts()` 去掉尾部 `v9` 再解析数字版本，`version_code()` 保留 `1027v9` 用于匹配 `versions`；
  `verify` 的 bits covered 列对 v9 显示 `main bits+tN`。

### 2.2 新 schema TOML（`variant = "v9"`, `versions = ["1027v9"]`）
`TCH_TEXT.v9.toml`、`TCH_WALL.v9.toml`、`TCH_CURTAIN_WALL.v9.toml`、`TCH_OPENING.v9.toml`、
`TCH_COLUMN.v9.toml`、`TCH_DIMENSION2.v9.toml`、`TCH_BLOCK_INSERT.v9.toml`、`TCH_DBCONFIG.v9.toml`。
公共结构：`TEntityBase` v9 前缀（`eb_version=9, eb_s=16, eb_d1/d2/flag` 为 `sv`，list 计数条件读，
`fields_count` BL + `field_items` group：`name`=stu、`tag`=BS、值按 tag：0 bit / 1,2 rc / 3 rc / 4 bs / 5 bs / 6,7 bl / 101 stu / 200 bd，
再 `xd_begin`/`xd_end`/`eb_tail` 三个 stu 串）。局限：XDataMap 仅空表；handle 流不建模。

### 2.3 Python 工具（`tools/arx/`）
- 新增 `sim_v9.py`：8 类 v9 解码器（`Ctx` + `dec_text/dec_wall/dec_curtain/dec_opening/dec_column/dec_dim2/dec_block_insert/dec_dbconfig`），
  读 `manifest_all.json`，写 `v9_decoded.json`，打印每类 exact 计数（**259/259**）。
- 新增 `find_versioned_helpers.py`（扫出 `*_v(s)` helper：0x42eab0 Double_v、0x42f070 UInt8_v、0x42f190 UInt16_v、
  0x42f2b0 UInt32_v、0x42ed10 Int32_v、0x42ef50 Int8_v、0x42e990 Bool_v 等）、`v9trace.py`（带注解反汇编，`--arx <path>` 可看任意模块）、
  `probe_v9_prefix.py`、`scan_dlgids.py`（在全部 ARX 里按控件 ID/中文标题找对话框）、`scan_member_refs.py`（扫 `[reg+disp]` 引用）。
- 修改 `schema_check.py`：镜像 `stu`/`sv`、`TextStream`、`&`/`|`、双流 roundtrip；`check_class` 对 `versions` 带 `v9` 的 schema
  自动读 `.text.bin` 并要求 text 位消耗 == manifest `text_bits`；manifest 同时兼容 `manifest.json` 与 `manifest_all.json`。
- 未改：`sim_space_v9.py`、`space_v9_diff.py`（差分 #1 用）。

### 2.4 文档
- `docs/ARX-REPORT.md`：新增 **§6.13**（v9 推广 8 类：表、每条线格式要点、新发现 `readPoint2d=2×RD`）、
  **§6.14**（DSL `stu`/`sv` + verify 结果 + 局限）、§7 复现补 7 行命令、**§9** 重写 TCH_SPACE 表 + 新增 TCH_DBCONFIG 开关表 + 对话框静态定位。
- `.workbuddy/memory/2026-12-27.md`：十一续。

## 3. 验证（macOS 上重跑）

```bash
cargo test --release
cargo build --release -p palpa-cli

# v9：8 类 259/259 equal（main+text 双流）
./target/release/palpa verify out/v9_body_t1 --version 1027v9
./target/release/palpa export out/v9_body_t1 --out out/v9_body_t1/export_v9.json --version 1027v9   # 259 verified, 0 unverified

# 旧格式回归（必须仍全绿）
./target/release/palpa verify out/s01/body --version 1027                                          # 259/259

# Python 镜像（先把 tools/arx/schema_check.py 顶部 ROOT 改成工作区路径）
python tools/arx/schema_check.py --dir out/v9_body_t1 TCH_TEXT.v9.toml TCH_WALL.v9.toml TCH_CURTAIN_WALL.v9.toml \
  TCH_OPENING.v9.toml TCH_COLUMN.v9.toml TCH_DIMENSION2.v9.toml TCH_BLOCK_INSERT.v9.toml TCH_DBCONFIG.v9.toml   # 259/259 full-bit
python tools/arx/schema_check.py                                                                    # 旧 s01 259/259
python tools/arx/sim_v9.py out/v9_body_t1                                                           # 259/259 exact
```

Windows 上本轮的实测输出（供对照）：v9 verify 每类 `equal=bodies`（BLOCK_INSERT 10/10、COLUMN 23/23、CURTAIN_WALL 12/12、
DBCONFIG 1/1、DIMENSION2 9/9、OPENING 40/40、TEXT 30/30、WALL 134/134），bits 形如 `168/168+t3988`、`301/303+t9319`
（`+tN`=平均 text 消耗位数，+ 号前为 main；`301/303` 的 303 是文件字节×8，含 ≤7 位零填充）。

## 4. 关键结论速查（细节见 §6.13）

- 规则：`s>=16` 时所有 `X_v(s)` 版本化 helper 改从 text 流读 TU 值字符串（'A' 对 → `(a*26+c)^5` → ASCII 数字）；
  仅原始 filer 调用占 main：`readPoint3d`(3×BD)、`readString`、`readBytes`、`TGGePoly2D`(u8 ver,u16 n,n×(2×RD+BD))、
  **`readPoint2d`(slot 0x198)=2×RD（裸 double，不是 BD）**。
- `TDbWall v=12`：无 0x55 blob；pt138/pt150(Point3d) + `flags180`(u32)+d190/d198/d1a0 等；`flags180&16` 才有 poly；`+0x178` 枚举、`+0x2c0` 经 `0x42e870`。
- `TDbCurtainWall`：Wall v=12 + `v2=3` 块；`flags180&0x100`/`&0x10000` 为 1 时跳过两个 double 列表。
- `TDbOpening v=6`：`u1b8&1||u174==10`→d1c0/d1c8；`u174==4`→`sub_7f530` 子对象(u8+4 BD)；`u174∈{6,7,10}`→d1d8；`u174∈{6,10}`→d1e0；曲线项=Point2d×2+Double_v。
- `TDbColumn v=7`：pt1b8 + poly + `u2c0&8` 才有 s2d0/pt2d8/d300。
- `TDbDimension2 v=2`：`u1f8` 位门控 — bit1 `+0x1b0`[u16 tag+Point2d 2×RD]、bit2 `+0x200`[u16+str]、bit4 两 double、bit7 `+0x240` double 列表。
- `TDbBlockInsert v=4`：AcDbBlockReference(raw) + v + u130 + TEntityBase v9；`TDbText v=3` 同旧字段换版本化。
- `TDbConfig v=11`（TCH_DBCONFIG，非实体）：无 s；全 raw + text 字符串；TEntityFields(+0x228) 13 项（名字在 text 流）。
- TEntityFields（v9）：name=text 流、tag=BS、值按 tag；TCH_OPENING 解出 `门口线偏移距离`、`门窗用途`（普通门/电梯门）。

**差分实验 E01–E14（对话框控件 ID 见 §9 表）**
- TCH_SPACE：`s158`=名称（E01 唯一变）；`d2a8`=板厚（差分 #1）；`i33c`=面积类型枚举（E12，combo 5370：0 房间面积/1 套内面积/2 建筑轮廓面积/3 洞口/4 公摊/5 阳台）；
  `u288`：0x01 屏蔽背景、0x04 封三维地面、0x08 显示轮廓线、0x40 按一半面积、0x80 显示填充（E05–E09）；0x02/0x10/0x20 未知；
  E13 粉刷层厚 0→20 → `TEntityFields 粉刷层厚度`(tag200)=20、`poly1b0` 顶点内缩 20、`d160` 13.6864→13.3892、`d1a0` 14941.63→14781.12。
- TCH_DBCONFIG `+0x34`（e34）：bit0=标注面积、bit1=面积单位、bit2..4=编号/名称显示**状态**（仅名称=0x00、仅编号=+0x04、都显示=+0x08、都不显示=+0x10，非独立开关）。
- 静态：`tch_kerncmd.arx` 对话框 `DoDataExchange@0x26b460`（`0x41686f`=DDX_Check：0x13ca→+0x318 屏蔽背景、0x13ea→+0x31c 封三维、
  0x142e→+0x320 标注面积、0x1431→+0x324 面积单位、0x14fd→+0x3f8 轮廓线、0x14fe→+0x3fc 按一半、0x1533→+0x404 显示编号、
  0x1532→+0x408 显示名称、0x1535→+0x40c 显示填充；`0x416cad`=DDX_Text：0x425 名称→+0x300、0x42a 板厚→+0x310、0x42b 粉刷层厚→+0x328；
  `0x416ee7`=DDX_CBIndex 0x14fa 类型→+0x3f4）；`0x26c8a0` 一带 combo==2 时禁用 0x1532/0x1533。

## 5. 融合注意点 / 遗留项

1. **Windows 硬编码路径**（Mac 需改）：`tools/arx/schema_check.py` 的 `ROOT`；`tools/arx/v9trace.py` 默认 `ARX`；
   `out/arx/*.py`（arxlib 等）默认路径是 `C:\Users\12620\Desktop\palpa\out\arx\...`；`tools/arx/sim_v9.py`/`sim_space_v9.py` 顶部 `ROOT`。
2. `out/exp_space/room_*.ps1` 是 Windows 专用（COM + UIA + Win32 消息驱动天正对话框），Mac 不可用；需要重跑差分时留在 Windows。
3. `TCH_SPACE` 的 v9 **只有** `sim_space_v9.py`，没有 `TCH_SPACE.v9.toml`（可仿照 8 个 v9 TOML 补：主干顺序见 `sim_space_v9.decode` 与 §6.13）。
4. DSL 局限：XDataMap 仅空表（哨兵+尾串模型）；`eb_list*`/`n2d8`/`n318` 等只记计数、handle 流不建模；`fields_count` 假定非负；
   TCH_WALL/CURTAIN `flags180` 的其它未观测位（见 §9）。
5. 其余类的语义未定字段（WALL/OPENING/COLUMN/TEXT/DIMENSION2/MTEXT）仍在 ARX-REPORT §9；需要 Windows+天正做对话框差分的，
   或改成静态反汇编（`out/arx/sys24x64/*.arx` + `v9trace.py --arx`；对话框代码在 `tch_kerncmd.arx` 而非 kernal）。
6. 旧格式（v<=8，AC1027/AC1018）的 14 个 TOML 与所有旧工具**未改动语义**；v9 变体靠 `variant="v9"` + `versions=["1027v9"]` 并列存在，
   默认 `--version 1027` 不会选到 v9 变体。
7. `out/v9_body_t1/manifest.json` 只含最后一次 `palpa body` 的类（TCH_DBCONFIG）；全量清单在 `manifest_all.json`（`verify` 不读 manifest，只用于对照位长）。
