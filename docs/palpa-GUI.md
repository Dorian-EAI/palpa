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
