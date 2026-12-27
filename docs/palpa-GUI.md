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
