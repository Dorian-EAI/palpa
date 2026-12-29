# 天正的 GUI 逻辑（静态资源 + Windows 实采）

天正的界面不是普通 AutoCAD 菜单：它是一套 MFC/ARX 对话框 + 自定义工具面板，
资源就编译在 `tch_*.arx` 的 `.rsrc` 段里。把资源读出来，就能回答"墙体/门窗
命令到底问用户要哪些参数、控件 id 是多少、提示语怎么写的"——**不需要开 Windows**。

## 一、工具

```bash
python3 tools/arx/winres.py list    out/arx/sys24x64/tch_kerncmd.arx   # 资源清点
python3 tools/arx/winres.py dialogs out/arx/sys24x64/tch_kerncmd.arx --json out/arx/gui/x.json
python3 tools/arx/winres.py strings out/arx/sys24x64/tch_kerncmd.arx --json out/arx/gui/x.strings.json
```

纯 Python、无依赖：自己走 PE 头和资源目录（`IMAGE_RESOURCE_DIRECTORY`）。

## 二、规模（已 dump）

| 模块 | 对话框 | 控件 |
|---|---|---|
| `tch_kerncmd.arx` | 161（152 可解析） | 1,506 |
| `tch_public.arx` | 34 | 388 |
| `tch_initstart.arx` | 15 | 147 |
| `tch_kernal.arx` | 5 | 34 |
| **合计** | **215** | **2,075** |

另有 `tch_kerncmd` 124 条 RT_STRING 参数提示语（如"两跑楼梯的总高度"、"输入
一个概略的踏步高设计初值，由楼梯高度与一跑步数推算出最接近初值的设计值"）。

## 三、两个必须处理的坑

1. **资源类型标错。** `RT_DIALOG`(5) 里有装 DIALOGEX 模板的（头是
   `01 00 FF FF`），`RT_DIALOGEX`(240) 里反而有装下拉列表数据的。判定必须按
   **内容签名**，不能按类型。
2. **编码混用。** 同一模块里既有 UTF-16 模板也有 GBK 模板。做法：两种都解析，
   按字符串可读性打分（ASCII/CJK 加分，Latin-1 扩充区/替换符扣分）取高分。

## 四、样例：这是"GUI 逻辑"长什么样

`门连窗`（dialog 5006，22 个控件）：

```
编号 / 门高 / 总宽 / 窗高 / 门宽 / 门槛高 / 单侧改宽 / 距离 / 查表 / 收藏
```

`凸窗`（dialog 178，27 个）：

```
编号 / 型式 / 宽度 W / 高度 / 窗台高 / 出挑长A / 梯形宽B / 左·右侧挡板 / 挡板厚
```

对照我们已确认的 `TDbOpening`（v=5）：`width / height / sill / rotation / type`
+ `TEntityFields` 的 `门窗用途`,`门口线偏移距离` —— 对话框里的"总宽/门宽/窗高/
门槛高/距离"正好是这些字段的编辑界面。**控件 id 就是 ARX 代码里比对的常量**，
所以它把"界面参数"和"`dwgInFields` 字段"钉在了一起。

门窗一族完整清单（标题 / 控件）：

| id | 标题 | 参数 |
|---|---|---|
| 5006 | 门连窗 | 编号 门高 总宽 窗高 门宽 门槛高 单侧改宽 距离 查表 |
| 5020 | 子母门 | 大门样式 编号 总门宽 门高 大门宽 门槛高 小门样式 单侧改宽 距离 |
| 5104 | 组合门窗 | 编号 高度 宽度 底高 查表 单侧改宽 距离 |
| 5043 | 绘制角窗（39 控件） | 落地凸窗 凸窗 出挑长1 窗框高 窗框厚 窗台高 窗高 延伸1/2 玻璃内凹 窗板厚 玻璃图层 窗框图层 窗台板图层 编号 挡板 |
| 5092 | 门窗套 | 加/消门窗套 伸出墙长度 门窗套宽度 |
| 5200 | 门口线 | 位置（居中/单侧/双侧/所有位置）+ **偏移距离** |
| 5209 | 门窗归整 | 垛宽≤ 规整为 门窗居中 轴线/墙柱边 中距/边距 |

`5200 门口线` 是硬证据：它的"偏移距离"就是 `TEntityFields` 里的
`门口线偏移距离`，界面与字段一一对上。

`凸窗` 则是另一路：它有出挑长、梯形宽、挡板，不是 `TDbOpening`，说明存在一个
我们还没逆向的窗类型对象。

## 五、还没做的部分

- `RT_MENU`（4 个）与 169 个 `RT_BITMAP`：菜单层级和工具面板分组——"命令怎么
  被组织给用户"。
- 运行时行为：命令别名（`acedRegCmds`）、对话框交互顺序、非标控件
  （天正是自绘面板，`tch_initstart` 里的 bitmap 就是工具条图标）。
- 这些要靠 Windows 上的实际操作录像/截图，静态只能给到"参数表"。

## 六、交互层（Windows 实采，2026-12-27）

在 Win11 + AutoCAD 2024 + T20 天正 V8.0（`A:\Tangent\TArchT20V8`）上采集，
产物在 `out/arx/gui/`（`win/` 为配置与清单，`screenshots/` 为界面，`commands.json`
为命令表）。采集脚本见 `PALPA-WIN/`。

| 项 | 结果 |
|---|---|
| 命令面 | **428 条**中文命令 ↔ `T*` 命令（`out/arx/gui/commands.json`） |
| 安装清单 | 1,505 个文件（`win/install-files.csv`） |
| 模块 | `Tch.dll`, `tch10_com18.dll`, `tch_3dsolids.arx`, `tch_kernal.arx` … |
| 界面定义 | `TCHUI.cui`（只是 rollover 提示，不是菜单树） |
| 菜单文件 | `appdata/…/acad.pgp`、`*.cuix` |

### 墙体：对话框 = 特性面板 = TDb 字段

`绘制墙体` 浮窗（`screenshots/03-draw-wall-dialog.png`）：

```
左宽/右宽  30 60 120 180 200 240 300 360 预设     墙高 3000   底高 0
材质 砖     用途 内墙     防火 A级                （墙体 / 玻璃幕 两个页签）
```

选中墙体后 `特性` 面板的 `数据` 组（`06-properties-panel-wall.png`）：

```
标高 0.000    左侧宽 0.000    右侧宽 100.000
```

对照已解出的 `TDbWall` blob：`faces[0]/faces[1]` 就是**左侧宽/右侧宽**（带符号的
基线偏移，我们原先只当作"半厚偏移"），`height` 是**墙高 3000**。这一下把三个
无名浮点数变成了界面上的字段名。

### 门窗：对话框直接就是 schema

`插入门窗` 浮窗（`04-opening-dialog.png`）：

```
编号 ▼   类型 普通门   门宽 900   门高 2100   门槛高 0   距 300   个数 1
```

正是 `TDbOpening` v=5 的 `width / height / sill / type`，加上沿墙位置与个数。
默认值（900 / 2100 / 0）可以直接作为我们写回时的默认参数。

### 结论（修订）

参数模型与字段语义现在**两侧闭合**：界面上的名字（左侧宽、墙高、门槛高）
和二进制里的位置（`d1a8/d1b0`、`0x3d`、`sill`）对得上，不需要再猜。
仍未闭合的只有**操作顺序**（先选墙再改、还是先设参数再画）与面板分组细节。

## 七、Palpa GUI 交互层（按 REA 落地，2026-12-27）

`palpa-gui` 外层按下面的 REA 提供天正交互（左侧 21 分类面板、右侧「特性」面板、底部 `命令:` 栏），内层保留完整的 CADCraft 原生界面（工具栏、文件页签、工具集、图层/特性面板、ViewCube、CADCraft 命令行与状态栏）：

| 天正 REA（证据） | palpa-gui 中的实现 |
|---|---|
| 左侧工具面板 21 分类（`02-toolpanel-default.png`） | 左侧「天正建筑」折叠面板：设置 / 轴网柱子 / 墙体 / 门窗 / 房间屋顶 / 楼梯其他 / 立面 / 剖面 / 文字表格 / 尺寸标注 / 符号标注 / 图层控制 / 工具 / 图块图案 / 建筑防火 / 场地布置 / 三维建模 / 文件布图 / 其它 / 数据中心 / 帮助演示 |
| `tchcmd.txt` / `commands.json` 428 条命令 | 内嵌 `crates/palpa-gui/assets/tch_commands.tsv`（分类 → 面板名称 → 命令别名），点未接入命令在面板底部提示「已登记于 REA 命令表，Palpa 未接入执行」 |
| `03-draw-wall-dialog.png` 绘制墙体（墙体｜玻璃幕） | `TgWall` 参数框：左宽/右宽 + 30…360 预设列、墙宽（左+右）、墙高 3000、底高 0、材料 砖、用途 内墙、防火 A级；玻璃幕页签只列 TDbCurtainWall 已解字段 |
| `04-opening-dialog.png` TOpening | `TOpening` 参数框：编号、类型（普通门/普通窗/电梯门/墙洞）、门宽 900、门高 2100、门槛高 0、距 300、个数 1、查表/收藏（查表列图纸中的门窗规格，收藏存本会话预设） |
| `05-column-dialog.png` 标准柱｜异形柱 | `TGColumn` 参数框：截面 矩形/圆形/多边、横向 600、纵向 600、柱高 3000、材料 钢筋砼、转角 0 |
| `05-stair-dialog.png` 双跑楼梯 | `TRStair` 参数框：楼梯高度 3000、踏步总数 20、一跑 10、二跑 10、踏步高 150、踏步宽 270、梯间宽 2560、梯段宽 1230、井宽 100、休息平台 矩形、上楼位置 左/右/居中/自由 |
| `06-properties-panel-wall.png` 特性：类型「墙」/ 数据：左侧宽、右侧宽 | 右侧「特性」面板：选中 `TCH_*` 后显示类型（墙/门/窗/柱/文字…）与数据组——`TCH_WALL` 起点/终点/墙长/左侧宽/右侧宽/墙高（`faces[0..1]`/`height`）；`TCH_OPENING` 类型/门宽/门高/门槛高/插入点/转角/洞口深（`width`/`height`/`insert_z`/`kind`/`rotation`/`depth`），圆形柱显示柱高 3000；完整 schema 字段折叠在「解码字段」 |

参数框在打开时若右侧选中了同类对象会带入其解码值（如选中墙 → 左宽/右宽/墙高），并标明「来自选中墙 0x…」。

### 二版（2026-12-27 晚）：编辑、命令行、画布点选、主题黄

- **黄色主题**：`#F2C14E`（logo 背景黄）作为主色：标题/选中项/主按钮/命令提示用黄，深色纸面换暖灰（`PANEL_BG #24211C`），输入框 `#181612`，选中填充黄底深字（`INK`）；面板、对话框、命令历史同一套 `apply_theme`。
- **参数框可应用（内存）**：`确定（应用到内存）` 把参数写入选中的 `TCH_*` 对象并标 `● 已改（内存）`，状态栏给出 旧→新 证据（例：`左侧宽 0.000→50.000，右侧宽 100.000→200.000，墙高 3000→3600`）。可写字段：`TCH_WALL` 左/右宽、墙高（`faces`/`height`）；`TCH_OPENING` 门宽/门窗宽、高、门槛高、类型 `kind`（仅 0 门/1 窗）；`TCH_COLUMN` 柱高（`d1d0`，截面形状须保持原样）。其余字段（墙的材料/用途/防火/底高、门窗距/个数/编号、柱截面尺寸、双跑楼梯参数）只显示不回写，应用时会明确拒绝或说明。**二进制 DWG 写回仍未实现**——改动只在本次会话内存与面板/画布标注里生效。
- **命令行**：底部 `命令:` 输入框接受全部 428 条天正命令的中文名或别名（大小写不敏感，如 `TgWall`/`tgwall`/`绘制墙体`/`改高度`/`对象查询`），其余转发给 CADCraft 命令行（如 `PLINE`、`ZOOM`）；`历史 F2` 或 F2 键打开命令历史窗口；Esc 关闭参数框。
- **画布点选**：画布点选靠近墙轴线段或门窗/柱/文字插入点的 `TCH_*` 对象（容差 14 px 换算到图纸单位），选中的墙画蓝色（二版曾为金色，三版起改蓝）轴线 + 端点圆圈，其余画锚点圆与类型/句柄标注；对话框打开时点击对话框内不会误选。
- **已接入 9 条**（`▌` 高亮）：`TgWall` 绘制墙体、`TChHeight` 改高度、`TWallThick` 改墙厚 → 墙体参数框；`TOpening` 门窗、`TEWPara` 门窗参数 → 门窗参数框；`TGColumn` 标准柱 → 柱参数框；`TRStair` 双跑楼梯；`TObjinfo` 对象查询；`TObjEdit` 对象编辑（按选中对象类开对应参数框）。
- **对话框内功能**：门窗 `查表` 列出当前图纸中出现的门窗规格（宽×高/门槛高）+ 本会话 `收藏`，点击填入；墙体 `玻璃幕` 页显示选中幕墙的 `cw_*` 解码字段；柱 `异形柱` 页显示选中柱的 `n_outline`/`d1d8`/`d1d0`/插入点与轮廓摘要；`双跑楼梯` 参数字段完整但未绑定 `TCH_*` 对象（确定按钮禁用并注明）。

边界（诚实标注）：其余 419 条命令只登记未执行（面板点击/命令行都会提示「已登记于 REA 命令表，Palpa 未接入执行」）；命令分类按 `tchcmd.txt` 顺序 + 截图 02 的 21 项对齐，尚未逐条在 Windows 面板核对分组归属；编辑不写回 DWG，也不改变会话之外的磁盘文件。

复现/截图开关：`PALPA_GUI_SELECT=TCH_WALL PALPA_GUI_DIALOG=wall|opening|column|stair palpa-gui x.dwg` 启动即选中该类的首个对象并打开对应参数框（`wall`/`opening`/`column` 会带入对象值）。单元测试：`cargo test -p palpa-gui`（8 项：命令表 21 类 428 条、9 条接入映射、命令行解析、画布点选、对话框默认值、特性字段映射、内存应用与拒绝规则）。

### 三版（2026-12-27 深夜）：恢复紫色 UI 元素，黄色改蓝色

- **恢复 CADCraft 原生界面元素**：撤销二版之后的「只画 `canvas::show`、关闭全部 `show_*` 开关、金色描边盖住紫色边框」做法，改回 `self.editor.ui(ui)`，并保留 `UiState` 默认全开的 `show_toolsets / show_palettes / show_toolbar / show_file_tabs / show_status_bar / show_command_line / show_viewcube`。CADCraft 的 Aphrody 紫/藕紫配色不做删改。
- **布局嵌套**：先在外层 `ui` 画天正左栏（`palpa_tianz_tools`，可调宽，默认 236）、右栏「特性」（默认 318）、底部 `命令:` 栏，再调 `self.editor.ui(ui)`。egui 0.36 的 `Panel`/`CentralPanel` 都按 `ui.available_rect_before_wrap()` 排布，因此天正三栏在最外圈，CADCraft 的顶栏/页签/状态栏/停靠面板/画布依次排在剩余区域，互不遮挡。窗口默认最大化打开（`with_maximized(true)`，默认尺寸 1680×1000）。
- **蓝色主题**：天正自有面板、对话框、命令历史、选中高亮统一用 `BLUE = #4DA6FF`、`BLUE_DIM = #2B5C94`，配冷蓝灰底（`PANEL_BG #161C26`、`DIALOG_BG #1C2432`、`INPUT_BG #0E131C`）与深墨蓝字 `INK #0A1628`；`apply_theme` 只作用于各面板/窗口自己的 `Ui` 子作用域，不污染 CADCraft 全局主题。
- **截图证据**：`out/gui-rea/06-blue-theme-chrome-restored-wall-dialog.png`（蓝色墙体参数框 + 恢复的紫色 CADCraft 面板）、`out/gui-rea/07-blue-theme-chrome-restored-overview.png`（总览 + 画布蓝色选中标注）。已同步重打包 `dist/Palpa-macOS-arm64/Palpa.app` 与 zip。

### 四版（2026-12-27 深夜）：去「天正」字样，主题对齐 logo 蓝紫渐变

- **界面去「天正」与「REA」字样**：所有可见文案中的「天正」替换为 `Palpa` 或去掉（左栏标题 `天正建筑` → `Palpa`、右栏 `天正对象` → `Palpa 对象`、提示语与状态栏同步替换），左栏副标 `T20V8 · REA` 直接删除；随后追加清理全部可见 `REA` 字样（状态栏「（REA）」后缀、「已登记于 REA 命令表」改为「已登记于 Palpa 命令表，暂未接入执行」、对话框底部 `REA：` 前缀去掉、错误提示内 `REA` 改为「目前仅支持」）。命令别名如 `TgWall`、类名 `TCH_WALL` 属命令/类型标识，保留。源码字符串扫描确认无残留。
- **主题改为 logo 蓝紫坡道**：字标渐变 `#5290DF`（H214°, S69%, L60%）→ `#8352DF`（H261°, S69%, L60%）恒饱和度、色相蓝→紫平滑过渡。之前纯天蓝 `#4DA6FF`（S≈100%）不在该色坡上，与 CADCraft 暖紫面板冲突，弃用：
  - `ACCENT = #7E83E7`（渐变中点色相 237°、S69%、L 提至 70%，主标题/选中/主按钮/画布高亮，深底对比度 ≥4.8:1）；
  - `PURPLE = #A27EE7`（紫端 `#8352DF` 同法提亮，用于属性分组标题、`● 已改` 标记）；
  - `GRAD_START #5290DF` → `GRAD_END #8352DF` 原色渐变条画在左栏 `Palpa` 标题正下方（顶点着色四边形 `logo_gradient_bar`，无纹理依赖）；
  - 面板底色改低饱和靛紫灰（`PANEL_BG #1B1C29`、`DIALOG_BG #232436`、`INPUT_BG #13141E`），`INK #12132B`（按钮深字对比度 5.45:1）；`apply_theme` 补 `widgets.noninteractive.fg_stroke = TEXT`，修掉 `ui.strong` 继承 CADCraft 暗色导致 `墙宽` 数值发暗的问题。
- **证据**：`out/gui-rea/08-palpa-brand-indigo-violet-dialog.png`、`out/gui-rea/09-palpa-brand-final.png`。已重打包 `Palpa.app` 与 zip 并推送。

### 五版（2026-12-27 深夜）：原生 DWG 写回、画布实时同步、画布放置、规划进 GUI

针对上一轮列出的硬伤逐项落地，并在真实样图「写盘 → 重开」上做了字节级验证：

#### 1. 原生 DWG 自定义对象写回（`palpa-dwg/src/writeback.rs` + `palpa-codec` 文本流编码）
- **原理**：acadrust 把 `TCH_*` 自定义实体存为 `EntityType::Unknown`，完整保留 `raw_dwg_data`（记录合并流原始字节），`DwgWriter` 写出时按原版本重新打 `ModularShort` 长度、`ModularChar(handle_bits)`（R2010+）和 CRC-16，正文原样输出。因此改写类体位流即可得到**真正的原生 `TCH_*` 记录**，而非贴皮。
- **三流回填公式（按 `DwgMergedWriter::merge_three_stream` 与 `DwgBitReader::set_position_by_flag` 核对）**：
  `[公共头前缀][新 main 位流 + 原 main 尾填充][新 text 位流][size 字 + 文本存在标志位][原句柄流及尾填充]`，重算 `handle_start` 与 `handle_bits = 总字节×8 − handle_start`。
  - **硬自证（单元测试）**：不改任何字段重建时，`t1-src.dwg`（标准 `1027`，**258 个实体**）与 `space-base.dwg`（`1027v9` 非空文本流，**>100 个实体**）重建出的 `raw` **逐字节等于原文件**，`handle_bits` 完全一致。
- **v9 `sv` 文本流数值写回**：发现 `TCH_OPENING.v9` 等的宽/高/门槛高/类型是 `sv` 读者，存在文本流里（`'A'-pair` base-26 编码字符串 + `TU` UTF-16LE）。为此在 `palpa-codec` 新增 `encode_value_string`（`decode_value_string` 精确逆变换）与 `encode_text_stream`：按与 `encode_into` 相同的条件/重复/嵌套组顺序遍历，未改项逐位拷贝原 `TU` 片段，改过的 `sv` 重新编码为 `TU`。
- **安全闸门**：每次改写前必须用 `verified_body_schema` 找到逐位闭合 schema（支持 `"1027"` 与 `"1027v9"` 版本标签），重写后先 `layout` + `decode_with_text` 解码并**逐字段比对全部字段值等于目标值**、主/文本流自编码幂等，全部通过才写进 `CadDocument`；任一失败拒绝提交。写盘后 GUI 还会 `load_doc` 重读磁盘文件确认可打开。
- **支持的原生字段写回范围**：
  - 墙（`TCH_WALL`/`TCH_CURTAIN_WALL`）：`blob_raw` 内左/右面宽标量（`0x4d`/`0x45`，逆混淆 `obfuscate` 已做精确往返测试）与墙高（`0x3d`）。
  - 门窗（`TCH_OPENING`）：宽、高、门槛高、`kind`（普通门 0 / 普通窗 1），**标准 `width/height/insert_z/kind` 与 v9 `d150/d160/d158/u174` 两种版式都支持**（v9 同步更新 `pt138.z`）；代码与端到端测试实测了 `space-base.dwg` 的 v9 门窗写盘后磁盘重读生效。
  - 柱（`TCH_COLUMN`）：`d1d0` 柱高 + 标准版式平铺 `o{n}_pt{i}` 截面顶点按目标横向/纵向缩放（圆截面改直径、按圆心等比缩放；多边形按外接框中心缩放）。已实证柱高 3000→3800、截面缩放写入 DWG 并重读生效。
  - **限制**：仅 R2010+（AC1024/1027/1032）做原生位流写回，AC1018/R2007 明确拒绝并提示导出几何 DXF/DWG；无逐位闭合 schema 的对象拒绝写原生记录（仍可导出画布几何 DXF）。

#### 2. 画布实时同步、非覆盖另存与防误覆盖（`palpa-gui/src/live.rs`、`main.rs`）
- 参数框按钮改为「应用到选中对象」：先 `apply_dialog` 更新对象模型，再在同一事务里重画画布几何（`PALPA_TCH` 图层，带 CADCraft undo 快照与 `revision` 递增，可 Ctrl+Z 撤销画布叠加层），并同步 `cad_doc` 的标准几何与原生 `TCH` 位流。只有 `modified || is_new` 的对象画叠加几何，**未改对象零污染**。
- **柱横向/纵向现在可改**（圆形为直径，对话框联动禁用纵向重复输入），特性面板新增「横向（截面宽）/纵向（截面深）」。柱高、墙高是竖向尺寸，平面外轮廓/双线间距不随其变，状态文案明确说明。
- **安全另存**：左栏常驻「另存 DWG」「导出 DXF」：
  - `non_clobber_path` 永不返回已存在路径（自动 `_1`、`_2` 后缀），写出后再从磁盘 `load_doc` / `dxf::read` 回读校验；另写 `<名>.changes.json` 审计清单记录每个原生补丁字段、比特长度变化、放置/删除/图层操作事件。
  - 可用环境变量 `PALPA_GUI_SAVE_DIR` 指定另存目录。
- **防 CADCraft Ctrl+S 误覆盖原 DWG**：CADCraft `Drawing` 不含 `Unknown` 自定义类，若用自带 qsave 覆盖原 `.dwg` 会丢掉天正类。现在 `open_drawing` 传 `path: None`，CADCraft `qsave` 自动路由到 `ui.saveas`，而 `pick_save` 为 `None` 时 `ui.saveas` 是**零写盘空操作**（`cadcraft-ui-egui/menus.rs` 已核对源码）。原图物理上不会被本软件覆盖。

#### 3. 画布新建构件（连续取点放置）
- 墙/门窗/柱参数框新增「放置新…」按钮（无需先选对象）：关闭参数框、画布顶部出现自动折行提示横幅和实时橡皮筋预览（紫色线框）：
  - 新墙：第 1 次点击取起点，第 2 次取终点生成 `左宽/右宽/墙高` 墙（段长 < 50 mm 拒绝），随后继续下一段，连续绘制；
  - 新柱：点击中心放置 `横向×纵向`（支持 `转角` 旋转）矩形/圆形截面；
  - 新门窗：点击靠近墙轴线（容差 `左右宽和 + 300` mm）自动吸附到墙轴投影、继承墙转角与墙厚，空白处自由放置。
- Esc 或画布内右键退出放置；右栏「删除选中构件」需**连点两次确认**，会删除画布叠加几何、`cad_doc` 中对应标准几何，以及（非新建对象）原生 `TCH` 自定义记录（`acadrust::remove_entity` 同步清理块表归属）。
- **诚实边界**：新建构件写入的是 `PALPA_TCH` 图层上的标准 LINE/CIRCLE 几何（与 T3 导出图的表达同级），不是新建二进制原生 `TCH` 自定义类实例（伪造新句柄/所有者链会破坏 DWG 记录一致性，刻意不做）；双跑楼梯仍未绑定 `TCH_RECTSTAIR` 实例，参数框不开放放置/应用。

#### 4. 规划排房接进 GUI
- 左栏新增 `[命令面板] [规划排房]` 切换页签（默认仍在命令页）。规划页提供带长/进深/走廊宽/走廊净宽校验/北窗相对起终点/房间数/单间最小净宽/门净宽/门侧预留/隔墙厚/步长输入，直接调用 `palpa_plan::solve`（原规划内核，含精确通行证明与独立复核，非另一套简化算法）。
- 「求解排房」：结果在新页签（`Palpa 方案 #N`）展示**首选单案**（`scheme::build` 单面板，房间面积/临窗/门位/走廊/指标文字），视口按真实画布纵横比拟合宽高并跨页签切换保持数帧不被覆盖；`Infeasible`/`Unsupported`/`Unknown` 如实展示原因，不当可行解。
- 「导出方案 DXF」：导出含**基准面板 + 前 5 个候选对比面板**的完整方案图（`PALPA-BAND/ROOM/DOOR/WINDOW/TEXT` 图层），非覆盖命名并回读校验。

#### 5. 命令接入扩充（9 → 15 条）与剩余边界
- 新增 6 条图层控制真实实现（不是弹「已登记」）：`TopenAllLayer` 图层全开、`TResetAllLayer` 图层恢复（开+解冻）、`TOffLayer` 关闭图层（选中对象所在层）、`TFreezeLayer` 冻结图层、`TUnFreezeLayer` 解冻图层、`TLayerManager` 图层管理（调 CADCraft `LAYER` 并提示右侧图层停靠面板）。图层修改同步写入 `Drawing` 图层表与 `cad_doc` 图层标志（另存 DWG 同样生效）。
- 其余 **413 条** 命令仍只登记未接入（尺寸标注、符号、立面剖面、三维等未伪造实现）。`wired` 计数测试同步更新为 15。
- 注意 `blob` `0x45/0x4d` 面宽标量：实测样本值多为 `100/100`、`0/100`、`50` 等，并非全部墙的真实左右半宽（厚墙参数体系未完全逆完），因此墙左/右宽目前沿用该映射并在界面与文案中注明其性质；柱截面顶点坐标与门窗宽高则是经坐标/块比例 oracle 实证与逐位往返校验的字段。

#### 6. 测试与实证材料
- `cargo test --workspace`：**167 passed / 0 failed / 0 warnings**。新增覆盖：墙 blob 逆混淆往返、主/文本流不变重建逐字节相等、原生补丁写盘重开（未改对象逐位不变）、`t1-src` 墙+柱 与 `space-base` v9 门窗 GUI 模型→应用→原生写回→非覆盖另存→磁盘重读全链路、放置吸附与旋转截面、图层命令、默认规划参数可解与 DXF 导出、非覆盖文件名不冲突。
- 端到端截图：`out/gui-rea/11-demo-apply-wall-native-canvas.png`（改墙后画布叠加几何 + 右栏已改值 + 原生计数）、`12-demo-place-wall-canvas.png`（放置横幅与新建墙对象）、`13-demo-plan-scheme-tab.png`（规划表单 + `Palpa 方案 #1` 首选方案图）。
- 演示/截图开关：`PALPA_GUI_DEMO=apply_wall|place_wall|plan`、`PALPA_GUI_LEFT_TAB=1|plan`、`PALPA_GUI_SAVE_DIR=<目录>`（原有 `PALPA_GUI_SELECT`/`PALPA_GUI_DIALOG` 保留）。

### 六版（2026-12-27 深夜续）：原生新建实例、真实面线原地拉伸、基础 CAD 命令批量转发、楼梯/距/转角落地

本轮继续补边界，原则：**能真做的不留假边界；做不出真的不伪造（含「幽灵原生对象」）**。全工作区 **173 passed / 0 failed / 0 warnings**。

#### 1. 原生 `TCH_*` 新实例写入模型空间（真自定义类，不再只是线段）
- 新能力：`writeback::clone_custom_entity` 在**同一 `CadDocument`** 内克隆一条已验证闭合的原生 `TCH_*` 记录，分配全新句柄写入 DWG：
  - **main 流前缀 `own_handle` 替换**：`AcDbObject` 公共数据首字段 `read_handle()` 读出的自身句柄（位于 `type_code` 后 `data_start_bit` 处，已用 `layout.own_handle` 强校验相等）重编码为新句柄，前缀比特精确重拼（`push_bits_from` 的 `len` 参数经过严格核对）。
  - **句柄流 delta 重编码**：DWG handle stream 中 code 6/8/A/C 相对 `own_handle` 编码。克隆时按 `old_own` 解码整段句柄引用序列，再以 `new_own` 为基准重写；自引用改指 `new_own`；公共句柄区的图层引用（`layer_handle` 由官方 `read_common_entity_data` 精确给出）重映射为目标图层句柄；owner 引用一并重映射。写完后用解码循环核对全部引用目标与 `ref_type` 逐项一致。
  - **强制落模型空间**：测试中发现部分样图墙位于块定义（如 `"werfwegwergh"`）内，若保留模板 `owner_handle` 会把新墙塞进块定义（用户看不见或所有块参照多出墙）。现在 `clone_custom_entity` 强制 `owner_handle = model_space_block_handle` 并由 `add_entity` 挂入 `*MODEL_SPACE.entity_handles`。
- **磁盘级硬测试（已通过）**：`t1-src.dwg` 克隆 `TCH_WALL`（改轴线平移 +1200/+800、高 3456）与 `TCH_COLUMN`（`d1d0`→4123）→ `DwgWriter` 写盘 → 重读：
  - 磁盘 `filer::bodies` 总数精确 +2，新句柄 body 的 `class` 就是原生 `TCH_WALL` / `TCH_COLUMN`；
  - 字段值重解码生效；新实体 `common.layer` 正确解析到新图层（句柄流重编码闭环验证）；两个新句柄都在 `*MODEL_SPACE.entity_handles` 且 `owner_handle == model_space_block_handle`；
  - 模板原墙 `main`/`text` 位流与原文件逐字节相等。
- **新建对象位置一致性闸门（反「幽灵对象」）**：`build_clone_overrides` 从**模板原生记录**读取基底 `blob_raw`/`pt138`/插入点键名再覆写新对象坐标——避免新建对象 `fields` 里没有 `blob_raw` 而漏传坐标、把模板原位置克隆进模型空间。
  - 墙：写入新轴线 `start/end`、墙高和转角 `blob[0x31]`；门窗：写插入点、宽高门槛高、`kind` 与转角；柱：仅当新截面顶点槽位数与模板平铺 `o{n}_pt{i}` 数量完全一致才写原生截面并克隆，**否则回退标准几何并说明原因**，绝不放一个截面错位的柱子。
  - 克隆成功后立刻从新实例解码完整字段表回填 `TchObject.fields`：新建的原生对象后续再改参数，`patch_native_for_object` 依然能继续改写它自己的原生 `raw_dwg_data`（有测试实证：新建原生墙高再改 4100 写盘重读生效）。

#### 2. 墙左/右宽语义纠偏：原地拉伸真实面线，不再叠加重影
- **字段实证结论**：`blob` 的 `0x45/0x4d` 在本样本中几乎恒为 `100.0`（不随两侧实际面线偏移 100/120 变化），**不是主墙左右宽**（主墙厚由样式引用指针携带，不在已闭合明文标量内）；`0x45/0x4d` 已不再被写入污染。`blob[0x31]` 实测 `{0.0, 1.571}` 与竖直墙 `atan2 = π/2` 吻合，确认为**墙轴方向角（弧度）**，与轴线坐标、墙高 `0x3d` 一起写入原生 `blob`。
- **左/右宽真正作用到底图面线**：`live::move_wall_face_lines` 在画布 `Drawing` 模型空间中找出该墙两侧「平行主簇」面线（排除 `PALPA_TCH` 叠加层、按 5mm 桶投票、**平票取离轴更近簇**，避免选到 350mm 邻墙线），只平移垂距落在该簇 ±6mm、轴向投影在该墙段附近的顶点（两侧独立位移量 `d_pos = new_left - old_pos`、`d_neg = -new_right - old_neg`），多段线拐角自然伸缩、远处邻墙线不动。同步通过 `writeback::transform_native_geometry` 修改 `cad_doc` 中的 `Line`/`LwPolyline` 顶点，故「另存 DWG」里的底层墙双线也真的移动了。
- **无重影**：成功原地平移后设 `base_faces_moved = true`，`needs_overlay` 返回 `false`，不再往 `PALPA_TCH` 画一套重复双线（旧叠加线也一并清掉）；匹配不到底图面线（如部分幕墙）才回退叠加显示并如实说明。选中墙时参数框左/右宽优先预填画布实测面线宽（`measured_faces`）。
- **柱「转角」生效**：按会话累计转角差绕截面中心旋转 `o*_pt*` 顶点（原生写回）与 `outline` 轮廓；新建柱放置也按 `angle` 旋转。

#### 3. 门窗「距 / 个数 / 编号」与楼梯落地
- **门窗距/个数/编号**：「个数」>1 时按净距 `pitch = 门宽 + 距` 沿墙方向连续生成 N 个独立门窗对象（各自画布几何与原生克隆实例）；「编号」非空写入 `palpa_number`（批量时 `-1/-2/-3` 序号）并在右栏「特性 → 数据」显示（未伪造未闭合的原生编号字符串字段）。
- **双跑楼梯**：
  - 核实 `schema/classes/TCH_RECTSTAIR.toml` 为 **`confirmed`**（ARX `0x3ab520` 反编译，`sim_misc.py` 4/4 exact fit），非空占位。选中真实 `TCH_RECTSTAIR` 实例时，楼梯参数框可「从选中楼梯取值」「应用到选中楼梯」，原生写回 `d138` 踏步高、`d140` 踏步宽、`u178/u179` 一/二跑步数、`d148/d150` 梯段宽（受 `writeback` 全套自校验保护）。
  - 本机 `t1-src.dwg` 等 DWG 的 `TCH_RECTSTAIR` 注册类 `count=0`（无原生实例可点选或克隆），因此「放置新楼梯」两点（起点 + 一跑方向点）在画布和 `cad_doc` 生成**双跑平面几何**（两跑踏步线、梯段边线、梯井、休息平台、45° 折断线、上下行箭头）放 `STAIR` 图层，右栏显示「楼梯（平面几何）/ PALPA_STAIR」及参数；明确标注非原生参数化楼梯实例。

#### 4. 命令转发：66 个唯一别名（左栏 68 个条目）真实交给内置 CAD 引擎
- 新增 `crates/palpa-gui/src/forward.rs` 审计映射表：只按精确别名匹配，每个目标都对应 CADCraft 内置命令注册表中的真实命令（含 `qdim` 快速标注、`dimradius/dimdiameter/dimangular/dimarc/dimaligned/dimlinear/dimcontinue/dimedit/dimtedit/dimbreak/dimspace/dimordinate`、`leader`、`style/text/mtext/table/find/textedit`、`layiso/layon/laylck/layulk/laycur/laymrg`、`area/list/measuregeom`、`hatch/wipeout/block/rename/ncopy`、`move/copy/offset/fillet/chamfer/join/overkill/draworder/explode/pedit/rectang/pasteclip`、`units`，`TFullView` 执行 `ZOOM E`）。
- `TSaveAs`（图形导出）接入 `WiredCommand::ExportDxfNow`（立即非覆盖导出画布 DXF，而非转发会触发 UI 对话框空操作的 saveas）。
- **执行方式**：调 `self.editor.cmdline(target)` 交给 CADCraft 真交互状态机（用户可在画布连续取点、看 CADCraft 原生命令提示与橡皮筋）；双命令行互通——当 CADCraft 有正在运行的命令时，我们底部命令框直接把它收到的文本/坐标/空回车转发给该命令，Esc 同时调用 `session.cancel()`。修复了 `LayerManager` 对 `cmdline` 返回值的判断（`None` 为成功，`Some` 为错误）。
- **诚实边界**：转发是**基础 CAD 等价命令**（作用于普通图元，不生成参数化 `TCH_*` 对象），例如 `TFillet` 转 `FILLET` 处理线段而非天正墙端算法；左栏按钮用 **`▌`（蓝紫加粗）标原生/参数框接入**、**`↗`（浅紫）标基础 CAD 等价转发（悬停显示目标命令与说明）**、**灰色标未接入**，左栏顶部与底部实时显示可执行计数（按条目计：原生 16 + 转发 71 = **87 个可执行条目**，另有重复别名在多个分类出现）。
- 其余约 **341 个条目**（建筑立面/剖面投影、日照/节能、门窗库/构件库、参数化轴网与房间屋顶对象、三维造型实体算法等）依赖未闭合三维/参数化模型与 `.arx` 算法，明确不伪造执行。

#### 5. 测试策略（少而硬，不堆数量）
针对「有必要都测吗」的回答落地为分层测试：
- **位流/句柄级高风险核心**必测不变量：`wallgeom` 轴线高度转角往返、克隆写盘重读原生类/模型空间归属/图层句柄/模板零污染、合成画布面线位移与邻线零干扰且无叠加、新建原生克隆二次改参落盘验证、门窗批量净距/楼梯几何段数/柱 90° 转角。
- **66 条转发映射**不写 66 个重复测试，用**一个循环测试**断言所有目标命令（含脚本首词）在 CADCraft 注册表真实存在且别名无重复。
- 截图证据：`out/gui-rea/14-wall-stretch-inplace-native.png`（原地拉开面线+右栏已改值+原生计数）、`15-stair-place-geometry.png`（双跑楼梯平面几何与参数面板）、`16-forward-cmd-list.png`（`↗` 转发标记与 QDIM 真实进入 CADCraft 命令行 `Command: QDIM` 并取消）。

### 七版（2026-12-28 凌晨）：原生文字/房间名/图块变换/标注值改写、原生房间接入、建筑轴网与二维符号生成器

本轮把边界里**有真实 schema 与反编译证据支撑**的原生对象读写继续啃下，并补齐建筑二维符号与轴网生成。全工作区 **178 passed / 0 failed / 0 warnings**。

#### 1. 两份新补齐并逐位验证的原生 schema（main + text 双闭合）
- **`schema/classes/TCH_TEXT.textstr.toml`**（`variant = "textstr"`, `versions = ["1027"]`）：原标准版 `TCH_TEXT.toml` 只闭合了 main 流（312 位），文字内容在文本流里未建模。实测 `t1-src.dwg` 全部 30 条记录的文本流恰好是 **3 个 `TU` 字符串**（`TDBXDATAMAP_BLOCK_BEGIN_`、`TDBXDATAMAP_BLOCK_END_`、文字内容 `text_str`）+ 末尾 2 位零填充。补入这 3 个 `stu` 字段后：
  - 30/30 条记录 main+text 经 `roundtrip_with_text` **逐位闭合**（解出「玄关」「家庭起居室」「卧室」「储藏」「无边泳池」「空中庭院」「户型面积：315㎡」「上」「下」等真实文字）；
  - 原生改写 `text_str` 写盘重读验证：目标 `TCH_TEXT` 的 `text_str` 变成新字符串、`insert_x` 不变、**其余 29 条 `main`/`text` 位流逐字节不变**。
- **`schema/classes/TCH_SPACE.v9.toml`**（`variant = "v9"`, `versions = ["1027v9"]`）：按 `tools/arx/sim_space_v9.py`（ARX `TDbSpace::dwgInFields 0x2bcd70` v=8 分支，`sim_space_v9.py` 14/14 exact 拟合）逐字段转写（`s150` 房间编号 `stu`、`s158` 房间名称 `stu`、`pt138` 标签锚点 raw Point3d、`poly1b0` 原生边界多边形 raw `rd`/`bs`、其余数值 `sv`）：
  - `space-base.dwg` 14 个原生房间全部通过 `verified_body_schema` main+text 逐位闭合；
  - 原生改写房间名称 `s158`（例如「储藏」→「储藏间」）写盘重读验证持久化，其余 13 个房间位流逐字节不变。
- **`verified_body_schema` 选择策略升级**：当记录有非空文本流时，优先采用**同时闭合文本流（含 `sv`/`stu` reader）**的 schema 变体；对含文本流字段的 schema 若 main+text 未闭合不再退回 main-only 结果。这使 GUI 解码出的 `TCH_TEXT` 自带 `text_str`、v9 `TCH_SPACE` 正常解码（`space-base` 在 GUI 打开后对象列表 `verified` 数由原先大幅提升到 284，包含全部 14 个原生房间）。

#### 2. 右栏「原生字段改写（写原生 TCH 位流）」面板（选中即改真原生记录）
在右栏「特性」滚动区内新增原生改写组件（全部走 `patch_custom_entity` 全套字段/文本流自校验 + 写入待保存 `cad_doc` + 左栏「另存 DWG」非覆盖落盘）：
- `TCH_TEXT`（标准 `textstr` 或 v9，含 `text_str`）：改写**原生文字内容** `text_str`（v9 也支持）。
- `TCH_SPACE`（v9）：改写**原生房间名称** `s158`。
- `TCH_BLOCK_INSERT`（标准与 v9）：改写**插入点 `insert_pt`、旋转角 `rotation`（度→弧度）、缩放 `scale_x`**（仅当对应字段在原对象解码字段表中存在才写入）。
- `TCH_DIMENSION2`（标准 `values` 或 v9 `list170` 简单浮点数组）：改写**首段标注数值**（`values` 注释实证为 `+0x170 measured values — equal to the T3 PUB_DIM MTEXT labels`），已写盘重读测试验证磁盘上标注值持久化。
- **诚实提示**：原生字段在 DWG 记录里已真实改变并经重读验证；天正 DWG 同时保存了二维代理显示图形（proxy graphics），未装天正解释器的查看器看的是代理图形缓存，**在天正宿主打开后可能需要重生成（REGEN）刷新外观，或天正按关联几何重测覆盖标注值**（界面文案与本文均已注明，本机 macOS 无天正宿主未实测打开）。

#### 3. 房间 `TCH_SPACE` 专用功能（5 条命令真接原生对象，替代原基础 AREA 转发）
- 右栏 `TCH_SPACE` 专属中文特性：房间编号（`s150`）、房间名称（`s158`）、**轮廓实算净面积 m²**（用原生 `poly1b0` 多边形顶点 Shoelace 公式精确计算，不猜测面积标量）、边界顶点数、标签锚点。
- `TSpArea` 查询面积 / `TApartArea` 套内面积 / `TUpdSpace` 搜索房间：打开「原生房间面积表」窗口（列出全部房间的编号、名称、实算面积 m²、顶点数与「定位选中」按钮，底部合计总面积；空房间名如实留空，不编造名称）。若当前图没有 `TCH_SPACE`（如默认 `t1-src.dwg` 房间用文字标签表达），如实说明并提供一键「打开含 14 个原生房间的样图 space-base.dwg」按钮。
- `TSpOutline` 房间轮廓：生成房间边界线到画布与待保存 DWG 的 `ROOM_POLY` 图层（选中房间则只生成选中房间，否则全部）。
- `TPlusText` 面积累加：开启累加模式后，点选画布或列表中的原生房间自动去重累加其净面积，状态栏实时显示累计面积与房间数，Esc 或再次点击命令结束并输出合计。

#### 4. 二维建筑符号与轴网生成器（`crates/palpa-gui/src/symbols.rs`）
生成标准 CAD 图元（`LINE`/`CIRCLE`/`TEXT`）写入画布指定图层并同步 `cad_doc`（已测试写盘重读后文字字符串与图层归属持久化，圆内轴号 `Center+Middle` 精确居中）：
- **轴网与轴号（2 条取点生成 + 3 条立即管理）**：
  - `TRectAxis` 绘制轴网（参数框支持开间/进深列表与 `3*3600` 倍数写法、起始 X/Y 轴号、出头长度、圆半径、字高；点画布基准左下角）生成横纵轴线（`AXIS` 层）和四边轴号圆与文字（`AXIS_LABEL` 层，字母轴号按 GB/T 50001 惯例**跳过 I/O/Z**）。
  - `TSingleAxis` 单轴绘制（两点 + 末端轴号圆文字）。
  - `TReAxisNo` 重排轴号：按 X 重编数字组、按 Y 从下往上重编字母组（跳 I/O/Z），画布与 `cad_doc` 文字同步改。
  - `TShowLabel` 轴号隐现：切换 `AXIS_LABEL` 图层开关；`TDelLabel` 删除轴号：删除 `AXIS_LABEL` 图层图元（画布与 `cad_doc` 同步，可撤销）。
- **建筑符号（8 种取点生成，画布+DWG 双写）**：`TDrawingName` 图名标注（图名+比例+双下划线）、`TMElev` 标高标注（标准倒三角+横线+`x.xxx` 三位小数文字，连续放置）、`TNorthThumb` 画指北针（外圆+指针三角+`N`）、`TSymmetry` 画对称轴（长划点划链+两端双平行短杠）、`TSymbCut` 加折断线（标准 Z 形折断线）、`TSection` 剖切符号（位置粗划+方向引出线+编号）、`TPOINTINDEX` 指向索引（分半圆+上下编号文字）、`TINSIGHT` 内视符号。
- **符号编辑与视图（4 条立即命令）**：`TChangeValElev` 标高改值（参数框输入新标高 m，修改已放置标高符号的文字）；`TSymbAlign` 符号对齐 / `TArrangeElev` 标高对齐（对本次放置的符号实例整组线段/圆/文字平移对齐基准 Y，画布与 `cad_doc` 同步）；`TMONO` 图变单色 / `TResColor` 颜色恢复——实现为**画布图层显示单色预览开关**（首次开启保存颜色快照，不修改 `cad_doc` 图层颜色，因此另存的 DWG 保持原色，不会破坏文件颜色数据）。
- **诚实边界**：这批轴网与符号是**标准 CAD 几何表达**（与 T3 图形同级，任何 CAD 都能直接显示和编辑），不是参数化原生 `TCH` 符号类实例（`TCH_AXIS_LABEL`/`TCH_ELEVATION` 等本机实例的 1027 版未闭合 schema，不伪造）。

#### 5. 命令接入总量与剩余未做清单（不含糊）
- 左栏 `▌` 原生/参数/专用算法接入由 **16 条增至 39 条**；`↗` 基础 CAD 等价转发为 **66 个唯一别名（左栏 68 个条目，TQuickDim/TArrow 各出现两次）**；合计左栏**可执行 107 个目录条目**（顶部实时显示「可执行 107（原生 39 + 转发）」）。428 条 = 39 原生 + 68 转发 + 321 未接入（320 个唯一别名，`Tclip` 在立面与工具各出现一次）。
- 其余 **321 个目录条目**已逐条盘点（`docs/CATALOG-321-INVENTORY.md` / `.tsv`，八版）：10 条 CADCraft 已有可交互等价命令可立即转发，39 条原生可做（schema 已闭合），29 条原生待逆（schema 未闭合/字段未证实），136 条可用普通几何/文字诚实实现，61 条需三维/投影/实体内核，40 条需专有库/规范/外部模块，6 条纯界面配置。未接入命令点击不再只给一句笼统提示，而是显示所属判定桶与具体原因（`triage.rs`）。
- 实证截图：`out/gui-rea/17-native-rooms-area-table-and-rename.png`（`space-base.dwg` 14 个原生房间面积表、右栏餐厅 17.83 m² 属性与原生改名面板）、`18-generated-axis-grid-and-elev-symbols.png`（画布生成的完整轴网、居中轴号、标高与图名符号）。

### 八版（2026-12-28）：321 条未接入目录条目逐条盘点（判定桶 + 审计表 + 界面原因）

本轮只盘点，不改任何命令的执行状态：可执行条目仍是 **107（原生 39 + 转发 68）**，剩余 **321 条（320 个唯一别名）**逐条分流。完整明细见 [CATALOG-321-INVENTORY](CATALOG-321-INVENTORY.md)（逐分类 321 行）与 [CATALOG-321-INVENTORY.tsv](CATALOG-321-INVENTORY.tsv)（机器可读）；同一份判定写进 `crates/palpa-gui/src/triage.rs`，并由单元测试锁死与 428 条总表的划分关系。

#### 1. 428 条总表的完整切分与修正

| 层 | 唯一别名 | 目录条目 | 说明 |
|---|---:|---:|---|
| ▌ 原生/参数接入（`tianz_ui::wired`） | 39 | 39 | 参数框/原生写回/专用算法 |
| ↗ 基础 CAD 等价转发（`forward.rs`） | 66 | 68 | `TQuickDim`、`TArrow` 各在目录中出现两次 |
| ○ 未接入（本盘点） | 320 | 321 | `Tclip` 在立面与工具各出现一次 |
| 合计 | 425 | 428 | 39 + 66 + 320 = 425；39 + 68 + 321 = 428 |

> 此前文档中的「61 个唯一别名」「58 个唯一别名」为过期数字，代码实际为 **66 个唯一别名 / 68 个条目**，已同步改正。

#### 2. 七个判定桶（互斥，每条只有一个主桶）

| 桶 | 条目数 | 判定标准（可操作） |
|---|---:|---|
| `F` 可转发（未接） | 10 | CADCraft 注册表有真实存在且带可交互 `CommandSpec` 的命令，语义只到基础 CAD 等价 |
| `N1` 原生可做 | 39 | 目标 `TCH_*` 类在 `schema/classes/` 有 `status=confirmed` 且 main+text 双闭合的 schema（或已在现有 `writeback` 通道） |
| `N2` 原生待逆 | 29 | ARX 类已在 `out/arx/classes.tsv` 定位，但 schema 未闭合或关键字段语义未做样本实证 |
| `G` 普通几何/文字可做 | 136 | 不需要 TCH 原生对象，用普通 CAD 图元/文字/线表格诚实实现（界面须标注非原生） |
| `K` 需三维/投影/实体内核 | 61 | 三维几何/三维显示/漫游渲染，或依赖三维建筑模型正投影/剖切 |
| `L` 需专有库/规范/外部模块 | 40 | 图库/构件库/规范表/外部独立程序/Office-WPS/工程级批处理/联网服务 |
| `U` 界面/配置/帮助 | 6 | 只读写会话或界面状态，不产生绘图数据 |

#### 3. 盘点结论（逐桶可执行路径）

- **F（10 条，只差加进 `forward.rs`）**：`TMkHide`→`hideobjects`、`TLocVis`→`isolateobjects`、`TUnHide`→`unisolateobjects`、`TModElev`→`flatten`、`ParallelEnt`→`offset`（Through）、`TSaveView`→`view`、`TMakeVPNew`→`mview`、`TSplitSheet`→`table.break`、`tzbd`→`compare`、`TBindReference`→`-xref`（Bind）。全部核对过 `cadcraft-engine 1.4.7` 源码的 CommandSpec 与交互状态机；近似但语义不等价的不列入（`TSelObj`→QSELECT 无交互状态机、`XCLIP`→VPCLIP 只裁视口、`TPartSaveAs`→WBLOCK/EXPORT 无交互入口、`TPolyBool`→UNION/SUBTRACT/INTERSECT 只有二维 region、`TBlkBasePt`→BASE 是图纸基点、`TFreezeOtherLayer`→LAYFRZ 不是冻结其它层）。
- **N1（39 条，可直接走现有原生写回通道）**：墙/柱/门窗/房间连续编辑（分段、拆分、单线变墙、修墙角、翻转、门口线、填墙、公摊、排序、分格等，复用 `patch_custom_entity`/`clone_custom_entity`）；15 条尺寸标注编辑全部基于已闭合的 `TCH_DIMENSION2.v9`（`list170/list200/list1b0/u1f8`）；直线梯段/扶手对应 `TCH_LINESTAIR`/`TCH_HANDRAIL`；`TBlkConv` 对应 `TCH_BLOCK_INSERT`。每条落地前仍需补该类样本级写回与逐位自检测试。
- **N2（29 条，先逆完再动位流）**：`TDbGroupOpening`/`TDbCornerWin`/`TDbOpeningSlot`/`TDbBandWin`/`TDbSheet`/`TDbSymbComposing`/`TDbSymbMultiLeader`/`TDbStruBeam`/`TDbStruSlabHole` 等未闭合类；以及已闭合类上未证实的字段——`TCH_WALL` 内外墙标志位与墙端封口、`TCH_OPENING.v9` 的 `s198/pt180` 编号字段与 type-4 轮廓、`TCH_RECTSTAIR` 的 `u1a0..u1a2` 开关语义。**未见证的位流不写。**
- **G（136 条，普通几何/文字）**：按 ROI 第一批建议：对齐/间距 8 条（纯二维变换）、文字类 13 条、剖面局部构件 15 条、场地符号/表格 26 条（复用标高/符号生成器与 shoelace 面积）；随后轴网扩展、各类楼梯平面几何、房间汇总表；`Tclip`/`TInplaceEdit`/`TChScale`/`FillImage` 工作量最大放最后。全部须像第七版轴网/符号一样在界面标注「非原生参数化对象」。
- **K（61 条）**：三维建模整个分类 31 条 + 立面/剖面三维投影 + 屋顶/老虎窗 + 墙体造型 + 三维视图/漫游/渲染，需独立 BRep/网格内核与正投影管线，不在二维 CADCraft 底座里做假图。
- **L（40 条）**：图库/构件库/图案/幻灯/词库/图框模板/图层标准 15 条、Office/WPS 转换 6 条、建筑防火规范 7 条、工程管理/旧图转换/保护/发布/批处理 7 条、数据中心外部模块与 BIM 5 条。
- **U（6 条）**：`TPScale`/`TCustomize`/`TSetWinLab`/`TCurTips`/`TAbout`/`TReportBug`，纯界面/配置/帮助。

#### 4. 界面与测试落地

- **未接入命令的具体原因**：`triage::note(alias)` 返回 `未接入（G 普通几何/文字可做）：<具体原因>`；左栏未接入命令的悬停提示与点击后的状态栏/命令历史都改为显示所属桶与具体原因，不再是笼统的「依赖参数化对象模型/立面投影」。
- **审计测试**：`triage.rs` 的 `triage_partitions_every_unimplemented_catalog_entry` 反向从 428 条目录重新计算 `wired`/`forward` 未覆盖集合，断言恰好 321 个条目 / 320 个唯一别名，`ROWS` 恰好 320 行、无重复、无遗漏、每行别名都不在 `wired`/`forward` 中，并逐桶断言计数 `F=10, N1=39, N2=29, G=135, K=61, L=40, U=6`（唯一别名口径；G 条目口径 136）。
- **数据来源全部本地可查**：`tch_commands.tsv`、`out/arx/gui/*.dialogs.json`（215 对话框）、`out/arx/classes.tsv`（106 个 TDb 类）、`schema/classes/*.toml`（36 份 schema）、`cadcraft-engine 1.4.7` 源码命令注册表（386 个命令）。

### 九版（2026-12-28）：按盘点「都干」— F 10 全转发 + 2D 工具/普通几何 66 条落地 + 原生房间重排（可执行 183 条）

首轮盘点（八版）之后的本轮执行：把 `F` 10 条、`N1` 中 7 条、`G` 中 59 条（共 76 个唯一别名）接成真实可执行能力。**428 总表：105 条原生/工具/参数接入 + 78 条转发 = 183 条可执行；剩余 245 条（244 唯一别名）继续由 `triage.rs` 逐条说明（F 0 / N1 32 / N2 29 / G 76 / K 61 / L 40 / U 6）。**

#### 1. 转发扩充 10 条（`forward.rs` 66 → 76 个唯一别名，68 → 78 个条目）
`TMkHide`→`hideobjects`、`TLocVis`→`isolateobjects`、`TUnHide`→`unisolateobjects`、`TModElev`→`flatten`、`ParallelEnt`→`offset`（Through）、`TSaveView`→`view`、`TMakeVPNew`→`mview`、`TSplitSheet`→`table.break`、`tzbd`→`compare`、`TBindReference`→`-xref`（Bind）。全部由原有循环测试核对：目标在 `cadcraft-engine 1.4.7` 注册表存在且带交互状态机；说明文字写清边界（会话级隐藏、仅 CADCraft 原生 TABLE、多视口对象不等价等）。

#### 2. `ops2d.rs`（新）：选择集驱动的标准 CAD 编辑（21 条 + filroad）
- **对齐/间距 8 条**：`ALXLEFT/ALXRIGHT/ALXMID/ALYTOP/ALYBOTTOM/ALYMID/HoriDistribution/VertDistribution`。操作对象 = CADCraft 当前选择集（`session.selection()`），用 `entity_bounds` 求每个图元外接框，按「齐边/居中/等间隙」算平移量；**同一批句柄同时平移 `Drawing` 与 `CadDocument`**（复用桥接保留句柄不变量；扩展 `writeback::transform_native_geometry` 支持 Arc/Ellipse/MText/Point/Insert）。
- **文字 11 条**：`TTextAdjust` 转角正交自纠（±5° 容差）、`TTextConv` TEXT↔MTEXT 互转（明确为基础 CAD 等价，不是 TCH_TEXT）、`TTextMerge` 并为 MTEXT（`\P` 分段）、`TBIG5_GB` 内置常用繁简表、`TEqualTextHeight` 数值弹窗设字高、`TTextAddFrame` 同图层四线外框、`TTextExchange` 两字互换、`TTextCut` 按字符均分打断（原对象留左半）、`TTextraText` 提取到 `out/txt/text-extract-*.txt`（TSV）、`TCurveText` 三点圆弧逐字排布、`TDriftLabel` 轴号示意。
- **剖面线工具 4 条**：`TConnectHandRail`（选两条直线延长/裁剪到交点，≤5 m）、`sltoplc2`/`sltopli2`（线宽 0.50 mm）、`pltosl`（恢复 ByLayer）。`filroad` 道路圆角：选两条直线 + 半径弹窗，切线弧折线 + 两线裁到切点（半径过大/平行拒绝并说明）。
- **双写细节**：新图元（MTEXT、打断后半段、框线）由 `Drawing::new_handle()` 取号并**用同一句柄写入 `CadDocument`**（acadrust `add_entity` 保留预设句柄），因此新建实体仍可被后续操作/另存 DWG 正确同步。`writeback.rs` 新增 `patch_native_text`、`add_mtexts`、`add_rotated_texts`、`set_native_lineweight`、`set_native_line_points`、`remove_native_entities_on_layer`；`symbols.rs` 新增 `Prim::RotText`（旋转单行文字），`emit` 同步写画布与原生 TEXT。

#### 3. `tools2d.rs`（新）：30 个取点工具（参数窗 + 1–3 点 + 实时预览 + 连续放置）
- **剖面局部构件 11 条**（`PALPA_SECT` 图层，普通图元）：`sdwall`（双线墙+45° 斜线填充）、`sdfloor`、`sfloor1`（预制板分缝）、`sbeam`（剖断梁+斜杠）、`TSectWin`（窗框+双玻线+窗台）、`MCGL` 过梁、`sroof` 檐口线脚、`TSectStair`（踏步锯齿+斜板+填充）、`rltplib`（栏杆立杆）、`handrail`（扶手双线+立柱托架）、`handrail1`（栏板+填充）。
- **场地布置 16 条**：`DrawRedLine`（红线矩形+角点）、`TRoad`（双边线+端封+中心虚线）、`TRoadElev`/`tzele`（复用标准标高符号）、`TRoadGrade`（坡向箭头+`i=% L=m` 文字）、`TRoadWideDim`（尺寸线+界线+文字）、`TArcRadDim`（三点圆弧+半径线+`R=`）、`TUndergroundRamp`（双边线+人字箭头+文字）、`TParkingSpace`（沿排向按车位宽排布+编号）、`TMultTree`（矩形网格树符号，>4000 株拒绝）、`TSingleTree`、`tlandscape`、`TCOORDGRID`（网格+坐标文字，>20000 格拒绝）、`TWINDROSE`（严格校验 8 向风频，圆/辐射线/折线/方位字）、`TLayoutLegend`（标准图例框 4 行）、`TTreeNameLable`（树圈+引线+树名）。
- **其他 3 条**：`TLStair` 直线梯段（`STAIR` 图层：双边线+踏步线+上行箭头+文字；非原生 `TCH_LINESTAIR`）、`TCurveText`、`TDriftLabel`。
- **参数**：每个工具带 `ToolSpec` 字段表（DragValue 范围/步长 + 可选文字），`PlaceJob::Tool2d` 复用 `PlaceStep::SymbolPlaced` 与 `sym_instances` 追踪；预览按当前取点实时重算。

#### 4. 立即命令（9 条）+ 原生路由（6 条）
- **场地立即命令**（`tools2d` 辅助函数）：`TBuildOutLine`（全部 `TCH_WALL` 轴线端点凸包 → `SITE_OUTLINE`，带说明文字）、`TParkingStatistic`（`SITE_PARKING` 数字编号计数）、`TParkingNumber`（按上→下、左→右重排编号，画布与 DWG 同改）、`TParkingDelete`（清空 `SITE_PARKING` 画布与原生图层）、`TTreeCount`（`SITE_TREE` 树冠圆计数）、`TRedLineBack`（`SITE_REDLINE` 矩形内缩，距离弹窗 → `SITE_REDLINE_BACK`）、`TCoordSheet`（对象锚点坐标表，最多 40 行）、`THatchArea`（HATCH 边界 shoelace，外环加/内孔减，弧段按弦近似；有选区按选区，否则全图）。
- **原生批量**：`TSortSpace` 房间排序 — 按位置重排 `TCH_SPACE.s150` 并逐条 `patch_custom_entity` 自校验写回（4 位编号沿用 1001 起，否则 1 起），状态栏列出改写/跳过/失败计数与样例。
- **参数窗路由**：`TCornColu`/`TFortiColu`/`TPolyColu` → 柱参数窗；`TChEWallHeight`/`TExtThick` → 墙体参数窗（均有选中对象带入与原生写回/克隆路径）。

#### 5. 交互、测试、边界
- **交互**：选择类命令要求先在 CADCraft 画布点选/框选；未选时状态栏如实提示。取点工具：命令面板点击 → 参数窗 → 「在画布放置」→ 画布点击（1–3 点，带预览）→ 连续放置，Esc/右键退出。`edit_drawing_tx` 事务包住每次修改，画布可 Ctrl+Z。
- **测试**（`cargo test --workspace` 全过，含新增）：`ops2d` 5 项（对齐/间距双文档同句柄、文字双写与繁简、框/互换/合并/打断/线宽、TEXT↔MTEXT 同句柄同步、圆角裁切与拒绝、直线接头）、`tools2d` 4 项（30 个工具默认参数全部可生成、剖面结构计数、车位/树/风玫瑰校验、图层计数/重排/凸包）、`triage` 划分测试（剩余 245 条目/244 别名、桶计数、无重复无遗漏）、`forward` 循环测试（76 个别名）、`wired` 计数 105。
- **诚实边界**：`G` 类产物全部是**标准 CAD 图元/文字**，界面与本文均标注非原生；`TTextConv` 是 TEXT↔MTEXT 不是 TCH_TEXT；剖面/场地符号为简化标准图元（不画真三维屋顶/结构计算）；`TWINDROSE` 为 8 向折线；`TParkingStatistic`/`TTreeCount` 按 Palpa 自己生成的图层文字/圆计数；`THatchArea` 弧段按弦近似。剩余 245 条按 `docs/CATALOG-321-INVENTORY.md` 第六节继续；`K`(61)/`L`(40) 不伪造，`N1` 32 条需逐条样本级写回验证（尤其 15 条尺寸标注编辑），`N2` 29 条仍需 ARX 字段实证。

### 十版（2026-12-28）：继续干完 — 再接入 37 条（工具 51 个、可执行 220 条；U 桶清空）

428 总表当前：**142 条原生/工具/参数 + 78 条转发 = 220 条可执行；剩余 208 条（207 唯一别名）**。剩余桶：`F` 0 / `N1` 28 / `N2` 29 / `G` 49 / `K` 61 / `L` 40 / `U` 0。

#### 1. 本轮新增 37 条
- **U 界面/配置/帮助 6 条（全部接入，U 清空）**：`TPScale`（比例分母数值弹窗，保存会话比例 1:N）、`TCustomize`/`TSetWinLab`/`TCurTips`/`TAbout`（动态统计 428 = 原生/工具 + 转发 + 未接入）/`TReportBug` 信息窗；只展示真实状态与边界，不假装打开原天正对话框。
- **图层其它 2 条**：`TFreezeOtherLayer` / `TLockOtherLayer`（`LayerCmd::{FreezeOthers, LockOthers}`：保留选中对象所在层，冻结/锁定其余层，跳过 0/Defpoints；`Drawing` 与 `CadDocument` 标志同步）。
- **文字/选择集/场地 G 5 条**：`TTextChangeAlign` 调字基点（`ops2d::normalize_text_base`：TEXT→Left/Baseline、MTEXT→BottomLeft，锚到外接框左下；新增 `writeback::patch_native_text_align`）；`tlinebk` 交点打断（`split_lines_at_intersections`：所选直线两两求交，内部交点分裂，原句柄保留首段、新段同句柄双写）；`TSeOutline` 搜索轮廓（所选图元外接框点凸包 → `PALPA_OUTLINE`，标注非布尔并外轮廓）；`TProjectArea` 住宅面积表（`TCH_SPACE` 实算汇总 → `PALPA_TABLE`）；`TRoflna` 搜屋顶线（墙轴线端点凸包 → `ROOF`）。
- **取点工具 +21（`tools2d` 30 → 51 个）**：`TSECTINDEX` 剖切索引（圆分半+上下编号+引出线）、`TIndexDim` 索引图名；`TApart` 隔断双线阵列、`TClap` 隔板层高、`TStrm` 雨水管符号、`TRoofOutLet` 屋脊线+坡向箭头；`TElevator`（带门洞缺口+对角线的电梯井）、`TStep` 台阶、`TAscent` 坡道、`TBalcony` 阳台+栏板、`tdrawautostair` 自动扶梯、`TDrawParallelStair` 双分平行、`TDrawDoubleMulStair` 双分三跑、`TDrawScissorsStair` 交叉楼梯、`TDrawCrossStair` 剪刀楼梯、`TDrawCornerStair` 三点 L 形转角楼梯、`TDrawTriangleStair` 三点三角楼梯、`TMultiStair` 多跑（2–4 跑参数）、`TOutlna` 散水、`TLinePattern` 线图案（沿线等距圆）；`THandRail` 添加扶手（平面双线+立柱，界面标明标准几何、非原生 `TCH_HANDRAIL`）。
- **原生 N1 3 条**：`TFillOpening` 门窗填墙（选中 `TCH_OPENING` → 移除原生记录与叠加几何；墙双线保留即填洞，复用删除构件流程）；`TWall2Curve` 平行生线（读 `TCH_WALL` 两侧面宽 `faces`，偏移并出头 600 mm → `PALPA_AUX`）；`TAlignColu` 柱齐墙边（`ops2d::column_align_delta` 纯函数 + 单元测试：按最近 `TCH_WALL` 法向/面线求平移，移动 `o*_pt*` 轮廓点与 anchor，经 `native_overrides_for` + `patch_custom_entity` 自校验写回）。

#### 2. 交互与测试
- 新增界面：信息窗 `info_win`；`AskAction::SetScale`；`THandRail`/楼梯工具复用 `ToolPlace` 1–3 点取点与参数窗；`TAlignColu`/`TWall2Curve`/`TFillOpening` 为选中对象立即命令。
- 测试：`cargo test --workspace` **201 passed / 0 failed / 0 warnings**（`ops2d` 6 项新增调字基点/交点打断/柱齐墙边断言；`tools2d` 4 项遍历 51 个工具默认参数全部可生成；`triage` 划分测试更新为剩余 208 条目/207 别名、桶计数 F0/N1 28/N2 29/G 49/K 61/L 40/U 0；`wired` 计数 142；`forward` 76 别名）。
- 文档：`docs/CATALOG-321-INVENTORY.md`/`.tsv` 同步为第三轮进度；README 更新。

#### 3. 仍不做的与真实原因
- **N1 28 条**：15 条 `TCH_DIMENSION2.v9` 标注编辑（`list170/list200/list1b0/u1f8` 语义需逐条样本实证）、7 条墙编辑（分段/等分/单线变墙/修墙角/基线对齐/边线对齐/幕墙转换）、4 条 `TCH_OPENING`（内外/左右翻转、门口线、编号字段）、`TShareArea`/`TDevideRoom`/`TBlkConv`。
- **N2 29 条**：未闭合类与未证实字段（`TDbGroupOpening`/`TDbCornerWin`/`TDbSheet`/`TDbSymbComposing`/`TDbSymbMultiLeader` 等；`TCH_WALL` 内外墙标志、`TCH_OPENING.v9` `s198/pt180`、`TCH_RECTSTAIR` `u1a0..u1a2`）。没有 ARX 反编译/样本 oracle 不写位流。
- **G 49 条**：轴网扩展 12、图块/单元格 12、工具 10（`TInplaceEdit`/`Tclip`/`TCutDrawing`/`FillImage` 等）、楼梯其余（`TAStair`/`TCStair`/`TLinkHand`）、`TKickBoard`、`TTextAtrExc`、`wordcoord`/`TCheckCoord`、墙体 3 条几何、`TConvertReliefmap` 等。
- **K 61 / L 40**：三维内核与外部库/规范/Office-WPS/工程级服务；不伪造。`U` 0（已全部接入）。

### 十一版（2026-12-29）：GUI 易用性批次 1 — 文件入口 / 页签归属 / 方案时效 / 选中

按 `docs/GUI-UX-HANDOFF.md` 修复 P0-A/B/D 与 P1-E，完整记录见 [GUI-UX-ROUND1](GUI-UX-ROUND1.md)：

- **P0-A 文件入口**：`resolve_startup_path` 对不存在的显式路径报错退出（exit 2），不再静默开样图；无参启动在窗口标题与状态行标明「样图模式」。新增 `filedlg.rs`：macOS 原生打开/另存对话框只把路径记入 `FileBridge` 并返回 `None`（CADCraft 不再自行打开或写画布-only 文件），下一帧由 Palpa 执行 `open_dwg_in_new_tab` / `save_native_dwg_to` / `export_drawing_dxf_to`；目标等于源图或已存在一律拒绝。
- **P0-B 页签归属**：`DocKind` + `DocStash`（键 `DocState.uid`，关闭页签导致索引位移不错位）保存每页签 objects / cad_doc / source_path / change_log / native_patch_count / selected / sym_instances / room_accum / mono_backup / native_qe；`sync_active_tab` 在 `ui()` 开头与 `editor.ui()` 后调用；切页退出取点/放置、关闭参数窗与确认；方案预览页签独立空上下文；`plan_source_uid` + handle 重找替代旧 `source_doc` 下标回溯。实机钩子 `PALPA_GUI_DEMO=tab_switch_check` → `A(259) B(352) open_ok=true back_ok=true fwd_ok=true -> PASS`（`out/gui-rea/19-tab-switch-check.png`）。
- **P0-D 方案时效**：`plan_params_sig` / `plan_solved_sig` / `plan_stale`；参数改动或求解失败即过期，导出按钮禁用、求解按钮下方出现警示行，`plan_export_allowed` 守卫导出并单测；导出按钮标明「#N，含基准+对比面板」（`out/gui-rea/20-plan-stale-export-blocked.png`）。
- **P1-E 选中与退出**：`pick_object` 按绘制几何距离（墙面线/洞口框/柱轮廓/踏步）；`TCH_SPACE` 原生边界多边形区域命中仅作兜底（墙/门窗/柱仍优先）；非墙命中在墙距离 + 50 mm 内优先（点门框选中门窗）；空白点击清除选中。
- **未做**：P0-C 撤销与原生写回同步（undo 栈不含原生文档/对象，仍是下一批第一优先）、关闭确认 Save 分支接管、P1-F 输入反馈、批次 3 布局精简。
- 测试：`cargo test --workspace` **206 passed / 0 failed / 0 warnings**（+5 新单测）。

### 十二版（2026-12-29）：GUI 易用性批次 2 — P0-C 撤销/重做同步原生写回

按 `docs/GUI-UX-HANDOFF.md` 补上 P0-C，完整记录见 [GUI-UX-ROUND2](GUI-UX-ROUND2.md)：

- **并行原生日志**：`NativeSnap { objects, cad_doc, change_log, native_patch_count, sym_instances }`；每 tab 的 `undo_native` / `redo_native` 与 `DocState.undo/redo` 等长对齐（进 `DocStash` 随页签切换）。
- **`palpa_tx!` 宏**：30 处 `edit_drawing_tx` 调用点统一走「同步日志 → 取 pre 快照 → 画布事务 → 把 pre 快照挂到新 undo 条目」；tx 之后的原生写回（`after_object_edited`、删除构件、新建原生克隆）同属该条目。3 处只改原生的命令（`apply_native_quick_edit`/`sort_room_numbers`/`align_column_to_wall`）经 `record_native_only_undo` 推同画布 undo 条目并记 pre。
- **对话框应用前快照**：`show_dialog` 不再自行 `apply_dialog`，通过 `DialogFrame.apply_request` 交回 main，在改 `objects[i]` 之前捕捉原生快照，避免撤销落到「对象已改、原生未改」中间态（`after_object_edited_with_pre`）。
- **`sync_undo_state`**：`ui()` 开头、`editor.ui()` 后、每次事务内对齐；undo/redo 恢复 `objects/cad_doc/change_log/sym_instances` 并清掉指向旧对象的选中/弹窗；引擎自带条目记 `None`；栈被清或 marks 截断只截日志不恢复。
- **实机验证** `PALPA_GUI_DEMO=undo_check`：墙参数 260/3600 应用 → Undo → `objects.fields` 与整份 `cad_doc` 回到改前（`undo_ok=true`）、撤销后另存 DWG 重读同 handle 墙面宽度为原值（`disk_undo_ok=true`）→ Redo 回到改后（`redo_ok=true`）→ `PASS`。
- **边界**：每个可撤销编辑保存一份 `cad_doc` 克隆（样例 ~0.4 MB DWG 可接受，大图多步 undo 吃内存，未设上限以免静默不一致）；`undoctl` marks 仅截断；关闭确认 Save 分支、纯 CADCraft 画布实体的保存披露、P1-F、布局精简仍未做。
- 测试 **206 passed / 0 failed / 0 warnings**；`TchObject: Clone`、`DialogFrame` 增 `apply_request`（去 `applied`）。

### 十三版（2026-12-29）：GUI 易用性批次 3 — 关闭确认接管 / 仅画布披露 / 撤销上限 / 反馈 / 精简布局

对应 `docs/GUI-UX-HANDOFF.md` 剩余项，完整记录见 [GUI-UX-ROUND3](GUI-UX-ROUND3.md)：

- **关闭确认接管**：`take_close_prompt()` 在 `editor.ui` 前把 `editor.closing` 从引擎取走（英文弹窗不再出现），`close_prompt_window()` 用阻塞式 `egui::Modal` 问「保存副本并关闭 / 不保存并关闭 / 取消」。语义：保存 = 另写新文件不覆盖源图——画布无仅画布图元且含原生文档 → DWG 副本；否则 → DXF；成功后 `st.saved = st.doc.clone()` 并把原 `Closing` 放回 `editor.answer_close(Discard)`，引擎的关闭队列/退出流程照常继续；失败保留弹窗；对话框取消 = 取消。`PALPA_GUI_DEMO=close_check` → `PASS`（墙高改 3300 → 请求关闭 → 接管 prompt → 存临时 DWG → 重读同 handle 墙高 3300 → `docs_after=0`）。
- **仅画布实体披露**：`live::uncaptured_canvas_entities` 按 handle 归属统计 Drawing 里不在 `cad_doc`/overlay 跟踪中的实体（CADCraft 自带命令画的）；DWG 另存状态与关闭弹窗列出「图层×数量」并建议导出 DXF。单测 +1。
- **撤销上限**：`JournalSlot::{Snap, Engine, Evicted}`、`NATIVE_UNDO_CAP = 32`；超过后最旧快照变 `Evicted`，撤销/重做越过时状态栏明确警告原生未回滚/未重做；补 `UNDO Control::One` 清栈处理。
- **P1-F 部分**：命令栏模式条（放置中 · 已放置 N · Esc/右键退出 / CAD 命令运行中 id）；状态行悬停完整文本；输入候选弹出（最多 8 条，前缀优先，`▌/↗/○` 标记，点击执行）。
- **精简布局（批次 3）**：左栏「布局:精简/完整」按钮或 `PALPA_GUI_COMPACT=1`；`palpa_apply_layout` 隐藏 CADCraft 自带 `show_toolsets`/`show_palettes` 停靠面板，Palpa 外栏换独立 id 默认 220/276（完整 256/318），工具栏/页签/命令行/状态栏保留。实测 1280×800：完整 **22.1%**（283/1280）→ 精简 **61.3%**（784/1280）；1440×900 请求在本机 1366 屏被钳到 1352 长，精简 **63.3%**（`PALPA_GUI_WINDOW`+`PALPA_GUI_LAYOUT_PROBE`）。截图 `out/gui-rea/22`、`23`。
- **其它**：左栏「另存 DWG」改原生保存对话框（默认 `<源名>_palpa.dwg`，`.dxf` 后缀转导出 DXF，取消不写）；方案过期时预览页签标题加「（过期）」。
- 未做/限制见 ROUND3 §8（原位修改检测、`MAX_UNDO` 位移、中文输入法 Enter、非 macOS 对话框、完整布局重排、T1–T6 人工录屏仍缺辅助功能权限）。测试 **207 passed / 0 failed / 0 warnings**。

### 十四版（2026-12-29）：精简布局设为默认 + 墙体宽度走共享操作（`palpa-edit`）

- **精简布局默认**：`compact` 默认 `true`（`PALPA_GUI_COMPACT=0` 启动即完整布局）；精简模式下右侧属性面板默认收起（`compact_properties = false`），左栏新增「特性」开关展开/收起对象列表与属性；按钮文案改为「完整布局 / 精简布局」（精简时显示「完整布局」）。`palpa_apply_layout` 与 `PALPA_GUI_WINDOW` / `PALPA_GUI_LAYOUT_PROBE` 不变。
- **共享墙宽操作**：GUI 墙体对话框应用后，`after_object_edited_with_pre` 改为调用 `palpa_edit::wall::apply_wall_width(doc, drawing, schema_dir, handle, [左宽, 右宽], 墙高)`——与 MCP `cad_edit`（op=`wall_resize`）同一实现。原生 blob 写 `TDbWall.faces`（`0x45`/`0x4d`）+ 墙高（`0x3d`），经 `patch_custom_entity` 自校验；同时原地移动底图两侧面线。成功后把返回的 `blob_hex` 写回 `objects[i].fields["blob_raw"]`，跳过旧的 `patch_native_for_object` 墙体路径（此前只写轴/高、faces 留旧值）。原生写回失败时回退到只移画布面线并保留原错误提示。
- **面线移动安全规则**：`LINE` 仅当两个端点都在本墙跨度内（`t ∈ [-250, l+250]`）才移动，跨墙共享线整条不动；`LwPolyline`（房间闭合轮廓）移动该偏移上的整条共线顶点串——修复旧逻辑只移窗口内顶点、把矩形轮廓拉成斜线的问题（真实样图 `0xFF9E5` 南面 = 矩形 `0x10A9CA`）。
- `live.rs` 的 `measure_wall_faces`/`move_wall_face_lines`/`transform_drawing_entities` 改为 `palpa_edit::wall` 的薄封装（`TchObject` 的 `measured_faces`/`wall.faces`/`base_faces_moved` 仍由 GUI 维护）。
- 验证：`cargo test --workspace` **218 passed / 0 failed / 0 warnings**；`PALPA_GUI_DEMO=undo_check` → `PASS`（共享操作 → 撤销 → 磁盘重读还原 → 重做）；`PALPA_GUI_DEMO=close_check` → `PASS`。事务与复核细节见 [SCENE-EDIT-ROUND1](SCENE-EDIT-ROUND1.md)。

### 十五版（2026-12-29）：场景复核页签 — 墙厚预演叠图与问题定位（P1）

对应 [SCENE-HANDOFF](SCENE-HANDOFF.md) §5 P1「Agent 与 GUI 负责人」，完整记录见 [SCENE-EDIT-ROUND2](SCENE-EDIT-ROUND2.md)。

- 左栏新增第三个页签「场景复核」（`left_tab = 2`，`scene_tab_ui`）。输入：当前页签源图、墙句柄（手输或「取选中墙」）、目标墙厚（0 = 当前厚度 + 100；居中加厚 `left = right = 厚度/2`）。
- 「预演墙厚」：`palpa_edit::scene_input::scene_from_path` 重新读取源图场景 → `palpa_plan::scene::preview` → 重建 after 场景 → `classify_rooms`，与 MCP `cad_scene` 的 `revision` / `after.revision` 同一口径。
- 叠图：活动画布新增 `PALPA_PREVIEW_OLD`（红，旧边界）/ `PALPA_PREVIEW_NEW`（蓝，新边界）/ `PALPA_PREVIEW_PENDING`（橙，待确认）/ `PALPA_PREVIEW_WALL`（橙，加厚后墙脚）四条图层的线段，只进 `Drawing`、不进 `cad_doc`、不推 undo、不写 DWG；预演后自动框到变化区域。
- 列表与定位：摘要行（不变/旧边界/新边界/待确认/异常/rev 前 8 位）；旧/新边界行（房号、面积、分类、匹配 IoU）+ 场景问题列表（前 60 条），每行「定位」把视图框到该 bbox（`pending_view`）。「清除叠图」删除全部预览图元并清空结果。
- 生命周期：`SceneReviewState` 进 `DocStash` 随页签保存/恢复；保存 DWG、导出 DXF、关闭保存、任何构件编辑前先 `clear_scene_preview_overlay()`，叠图不会进入 DWG/DXF，也不会被「仅画布图元」披露误计。
- 演示钩子：`PALPA_GUI_DEMO=scene_check` → `SCENE-CHECK preview_ok=true removed=5 added=5 pending=0 overlay_entities=160 in_drawing=160 issues=101 cleared=true rev=fa7a3379 after=aa871a68 -> PASS`；`scene_show` 保留叠图。`undo_check`、`close_check` 仍 PASS。测试 **225 passed / 0 failed / 0 warnings**。

### 十六版（2026-12-29）：原位改动披露 + 关闭弹窗分支验证 + 双向台阶自动待确认

- **原位修改检测（补齐 GUI-UX-ROUND3 §8）**：`live::uncaptured_canvas_entities` 对同句柄标准实体（Line / LwPolyline / Circle / Arc / Text / MText）比较画布与原生 `CadDocument` 的几何签名；handle 不变但画布几何已改时按「`{图层}（原位改动）`」计入披露（保存状态、关闭弹窗、仅画布统计），不再把「画布已改、DWG 副本仍是旧几何」静默放过。`live.rs` 单测覆盖同句柄相同几何=不报、不同几何=报。
- **关闭弹窗取消/不保存自动化验证（补齐 ROUND3 §8）**：`PALPA_GUI_DEMO=close_cancel_check` → `CLOSE-CANCEL-CHECK dirty=true pending_ok=true docs_after=1 -> PASS`（取消后页签仍脏且保持打开）；`close_discard_check` → `CLOSE-DISCARD-CHECK dirty=true pending_ok=true docs_after=0 -> PASS`（不保存并关闭，队列继续）。`close_check` / `undo_check` / `scene_check` 仍 PASS。
- **场景复核双向台阶规则**：`scene::classify_rooms` 与 `lineage` 统一：1:1 高 IoU（≥0.8）但**同时失去与新增 > 0.01 m²**（墙端接缝台阶）也标 `pending_confirmation`，`review.json` 输出 `lost_m2`/`gained_m2`；`0xFF9E5` 案例的 `room#7` 自动橙圈待确认（`pending=2` 行，同一房间对旧/新），`lineage` 该房间不再沿用 ID/名称/确认（`bidirectional_seam_step`、`needs_review`）。重叠栅格加密到最长边 /240、步长 ≥5 mm。
- 验证：`cargo test --workspace --locked --offline` **226 passed / 0 failed / 0 warnings**。
