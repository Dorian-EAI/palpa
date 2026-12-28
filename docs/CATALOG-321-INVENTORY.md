# 321 条未接入目录条目盘点（428 总表逐条分流）

> 口径日期：2026-12-28。数据源：`crates/palpa-gui/assets/tch_commands.tsv`（428 条面板命令）、`out/arx/gui/*.dialogs.json`（215 个对话框）、`out/arx/classes.tsv`（106 个已映射 TDb 类）、`schema/classes/*.toml`（36 份已闭合 schema）、`cadcraft-engine 1.4.7` 命令注册表（386 条内置命令）。机器可读写明细：`docs/CATALOG-321-INVENTORY.tsv`；同一份判定也写进 `crates/palpa-gui/src/triage.rs`（带单元测试，界面点击未接入命令时显示对应原因）。

## 一、428 条总表的完整切分

| 层 | 唯一别名 | 目录条目 | 证据 |
|---|---:|---:|---|
| ▌ 原生/参数接入（`tianz_ui::wired`） | 39 | 39 | 39 条映射、参数框/原生写回、单元测试 |
| ↗ 基础 CAD 等价转发（`forward.rs`） | 66 | 68 | 66 个唯一别名、68 个条目（TQuickDim/TArrow 各出现两次）；循环测试校验目标都在 CADCraft 注册表 |
| ○ 未接入（本盘点） | 320 | 321 | 320 个唯一别名（Tclip 在立面与工具各出现一次）；下表逐条分流 |
| **合计** | **425** | **428** | 39 + 66 + 320 = 425；39 + 68 + 321 = 428 |

> 修正：此前文档写的「61 个唯一别名」「58 个唯一别名」是上一轮的过期数字，代码实际为 **66 个唯一别名 / 68 个条目**。

## 二、判定桶定义（互斥，每条只有一个主桶）

| 桶 | 名称 | 条目数 | 判定标准（可操作） |
|---|---|---:|---|
| `F` | 可转发（未接） | 10 | 命令在 cadcraft-engine 1.4.7 注册表里存在且带可交互的 CommandSpec，语义只到基础 CAD 等价 |
| `N1` | 原生可做 | 39 | 目标 TCH_* 类在 schema/classes/ 有 status=confirmed 且 main+text 双闭合的 schema（或已在现有 writeback 通道内） |
| `N2` | 原生待逆 | 29 | ARX 类已在 out/arx/classes.tsv 定位，但 schema 未闭合或关键字段语义未做样本实证 |
| `G` | 普通几何/文字可做 | 136 | 不需要 TCH 原生对象即可用 Drawing/Text/Line 表数据完成，界面标注非原生 |
| `K` | 需三维/投影/实体内核 | 61 | 命令产出三维几何/三维显示/漫游渲染，或依赖三维建筑模型正投影/剖切，二维底座做只能是假图 |
| `L` | 需专有库/规范/外部模块 | 40 | 依赖外部文件/库、规范表、独立可执行程序、文档格式或联网服务 |
| `U` | 界面/配置/帮助 | 6 | 只读写会话/界面状态或展示信息，不产生绘图数据 |
| **合计** | | **321** | |

说明：`N1` 与 `N2` 的分界是**证据状态**而不是难度——`N1` 的目标类能在 `schema/classes/` 找到 `status = "confirmed"` 且 main+text 双闭合的 schema，可以直接用现有 `writeback` 通道；`N2` 的 ARX 类已列在 `out/arx/classes.tsv`，但对应 schema 未闭合或关键字段语义没做过样本实证，先逆完再动，不在盘点阶段猜位流。`G` 是普通 CAD 图元/文字/线表格的诚实实现，必须像第七版轴网/符号那样在界面标明「非原生参数化对象」。

## 三、桶 × 分类矩阵（条目数）

| 分类 | 可转发 | 原生可做 | 原生待逆 | 几何可做 | 三维内核 | 库/外部 | 界面配置 | 合计 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 设置 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 2 |
| 轴网柱子 | 0 | 4 | 0 | 12 | 0 | 0 | 0 | 16 |
| 墙体 | 0 | 10 | 3 | 3 | 6 | 0 | 0 | 22 |
| 门窗 | 0 | 4 | 12 | 2 | 0 | 4 | 1 | 23 |
| 房间屋顶 | 0 | 3 | 0 | 7 | 5 | 1 | 0 | 16 |
| 楼梯其他 | 0 | 2 | 2 | 16 | 0 | 0 | 0 | 20 |
| 立面 | 0 | 0 | 0 | 1 | 5 | 3 | 0 | 9 |
| 剖面 | 0 | 0 | 0 | 15 | 2 | 0 | 0 | 17 |
| 文字表格 | 1 | 0 | 1 | 13 | 0 | 7 | 0 | 22 |
| 尺寸标注 | 0 | 15 | 0 | 0 | 0 | 0 | 0 | 15 |
| 符号标注 | 0 | 0 | 3 | 4 | 0 | 0 | 0 | 7 |
| 图层控制 | 0 | 0 | 0 | 2 | 0 | 1 | 0 | 3 |
| 工具 | 6 | 0 | 0 | 18 | 12 | 2 | 0 | 38 |
| 图块图案 | 0 | 1 | 6 | 12 | 0 | 3 | 0 | 22 |
| 建筑防火 | 0 | 0 | 1 | 0 | 0 | 7 | 0 | 8 |
| 场地布置 | 0 | 0 | 0 | 26 | 0 | 0 | 0 | 26 |
| 三维建模 | 0 | 0 | 0 | 0 | 31 | 0 | 0 | 31 |
| 文件布图 | 3 | 0 | 0 | 5 | 0 | 7 | 0 | 15 |
| 其它 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 1 |
| 数据中心 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 5 |
| 帮助演示 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 3 |
| **合计** | 10 | 39 | 29 | 136 | 61 | 40 | 6 | 321 |

## 四、可立即扩展转发的 10 条（本轮只盘点，未接入）

筛选标准：CADCraft 注册表里有**真实存在且可交互执行**的命令（已核对 `cadcraft-engine` 源码的 `CommandSpec` 与交互状态机），语义只到基础 CAD 等价，按 `forward.rs` 现有惯例在说明里写明边界。

| 分类 | 面板名称 | 别名 | 转发目标 | 边界说明 |
|---|---|---|---|---|
| 文字表格 | 拆分表格 | `TSplitSheet` | `table.break` | 转发 CADCraft TABLE 的 table.break（交互选表格后按高度拆分；仅对 CADCraft 原生 TABLE 生效，天正原生表格对象不适用） |
| 工具 | 视图存盘 | `TSaveView` | `view` | 转发 Named Views：VIEW 保存命名视图（含可选图层快照） |
| 工具 | 局部隐藏 | `TMkHide` | `hideobjects` | 转发 HIDEOBJECTS（隐藏所选对象，本会话生效） |
| 工具 | 局部可见 | `TLocVis` | `isolateobjects` | 转发 ISOLATEOBJECTS（只显示所选对象，本会话生效） |
| 工具 | 恢复可见 | `TUnHide` | `unisolateobjects` | 转发 UNISOLATEOBJECTS（恢复被隐藏/隔离的对象） |
| 工具 | 平行 | `ParallelEnt` | `offset`（Through） | 转发 OFFSET（通过点模式：选直线→T/Through→指定通过点，画已知直线的平行线） |
| 工具 | 统一标高 | `TModElev` | `flatten` | 转发 FLATTEN（Z 归零、三维多段线转二维多段线） |
| 文件布图 | 定义视口 | `TMakeVPNew` | `mview` | 转发 MVIEW 创建视口（交互点角点的基础矩形视口；天正多视口对象 TDbMultiViewInsert 不等价） |
| 文件布图 | 整图比对 | `tzbd` | `compare` | 转发 COMPARE（交互输入另一打开图纸名或文件路径，做图元增/删/改差异比对；对话框 9089/9097 图纸比对） |
| 文件布图 | 批量绑定 | `TBindReference` | `-xref`（Bind） | 转发 -XREF 的 Bind 选项（把外部参照绑定为内部块） |

排除的近似项（不作为 F）：`TSelObj`→QSELECT（CADCraft 无交互状态机，仅程序化接口）、`XCLIP`→VPCLIP（只有视口裁剪，无图元/参照裁剪）、`TPartSaveAs`→WBLOCK/EXPORT（无交互表单）、`TPolyBool`/`TSolUnion` 等→UNION/SUBTRACT/INTERSECT（只有二维 region，不是三维实体）、`TBlkBasePt`→BASE（图纸基点不是块基点）、`TFreezeOtherLayer`→LAYFRZ（冻结所选对象层，不是冻结其它层）。

## 五、逐分类逐条清单

每行格式：面板名称 `别名` — **桶** — 说明 / 依据。

### 设置（2 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 当前比例 | `TPScale` | U 界面/配置/帮助 | 会话标注比例设置（改 Palpa 会话状态与默认字高，不生成图元） | — |
| 自定义 | `TCustomize` | U 界面/配置/帮助 | 工具条/界面自定义（对话框 5185 天正自定义、6100 定制天正工具条） | 对话框 5185/6100 |

### 轴网柱子（16 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 绘制轴网 | `TArcAxis` | G 普通几何/文字可做 | 圆弧轴网：轴号圈+弧线+尺寸线普通图元生成（同第七版 TRectAxis，非原生轴网对象） | — |
| 墙生轴网 | `TWall2Axis` | G 普通几何/文字可做 | 从已解析 TCH_WALL 轴线自动提取轴网并画普通图元 | — |
| 轴网标注 | `TMultAxisDim` | G 普通几何/文字可做 | 给已有轴网补尺寸线与轴号文字（普通图元） | — |
| 单轴标注 | `TSingleAxisDim` | G 普通几何/文字可做 | 单轴标注：一个轴号圈+文字（普通图元） | — |
| 添补轴号 | `TAddLabel` | G 普通几何/文字可做 | 补画轴号圈/文字并接入现有轴号管理（同第七版轴号生成器） | — |
| 添加轴线 | `TInsAxis` | G 普通几何/文字可做 | 插入新轴线图元并重排轴号文字 | — |
| 轴线裁剪 | `TClipAxis` | G 普通几何/文字可做 | 按边界修剪轴线普通图元（二维裁剪） | — |
| 轴网合并 | `TMergeAxis` | G 普通几何/文字可做 | 合并两组轴网图元并重排轴号 | — |
| 轴改线型 | `TAxisDote` | G 普通几何/文字可做 | 把轴线图层/图元线型改为点划线（改线型属性） | — |
| 一轴多号 | `TMutiLabel` | G 普通几何/文字可做 | 一轴多号：同一轴线生成多个轴号圈文字 | — |
| 主附转换 | `TChAxisNo` | G 普通几何/文字可做 | 主轴号↔附轴号样式转换（文字/圈图元） | — |
| 角柱 | `TCornColu` | N1 原生可做 | 角柱：TCH_COLUMN 已闭合，可在墙转角克隆柱实例并写截面/转角 | TCH_COLUMN.v9; TDbColumn |
| 构造柱 | `TFortiColu` | N1 原生可做 | 构造柱：克隆 TCH_COLUMN 并写矩形截面与柱高（对话框 5034 构造柱参数） | TCH_COLUMN.v9; 对话框 5034 |
| 异形柱 | `TPolyColu` | N1 原生可做 | 异形柱：TCH_COLUMN 的 o*_pt* 顶点轮廓已可缩放/旋转并原生写回 | TCH_COLUMN; TDbColumn |
| 柱齐墙边 | `TAlignColu` | N1 原生可做 | 柱齐墙边：按相邻 TCH_WALL 边线平移 TCH_COLUMN 插入点并写回 | TCH_COLUMN.v9 + TCH_WALL.v9 |
| 轴号组合 | `TLabelMerge` | G 普通几何/文字可做 | 轴号组合：多轴号合成组合标签（普通文字/圆圈排版） | — |

### 墙体（22 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 等分加墙 | `TDivWall` | N1 原生可做 | 等分加墙：在 TCH_WALL 间等分克隆原生墙并切分轴线（墙 schema 已闭合） | TCH_WALL.v9; TDbWall |
| 墙体分段 | `TPartwall` | N1 原生可做 | 墙体分段：选点把一条 TCH_WALL 拆成两条原生墙（克隆+改轴线/墙高） | TCH_WALL.v9; TDbWall |
| 单线变墙 | `TSWall` | N1 原生可做 | 单线变墙：选直线折叠成 TCH_WALL 克隆并写左右宽/墙高 | TCH_WALL.v9; TDbWall |
| 修墙角 | `TFixWall` | N1 原生可做 | 修墙角：对相邻原生墙轴线/面线做二维修剪再写回（算法中工作量） | TCH_WALL.v9 |
| 基线对齐 | `TAdjWallBase` | N1 原生可做 | 基线对齐：平移 TCH_WALL 使轴线对齐基线并写回坐标 | TCH_WALL.v9 |
| 边线对齐 | `TAlignWall` | N1 原生可做 | 边线对齐：平移 TCH_WALL 使墙边线对齐指定线（改原生轴线） | TCH_WALL.v9 |
| 改外墙厚 | `TExtThick` | N1 原生可做 | 改外墙厚：先识别/指定外墙，再写 v9 d190/d198 或原地拉伸面线 | TCH_WALL.v9 d190/d198 |
| 墙柱保温 | `TAddInsulate` | G 普通几何/文字可做 | 墙柱保温：沿墙/柱外缘偏移生成保温层双线普通图元（无原生保温类） | — |
| 改外墙高 | `TChEWallHeight` | N1 原生可做 | 改外墙高：对识别出的外墙写 TCH_WALL 墙高（v9 d1a0 或 blob 0x3d） | TCH_WALL.v9 d1a0 |
| 异型立面 | `TShapeWall` | K 需三维/投影/实体内核 | 异型立面：墙面非矩形立面轮廓属三维墙面造型（TDbWallPatch） | TDbWallPatch |
| 矩形立面 | `TDelWallShape` | K 需三维/投影/实体内核 | 矩形立面：清除墙面异型轮廓还原矩形，依赖 TDbWallPatch/三维墙面 | TDbWallPatch |
| 墙面UCS | `TUcsWall` | K 需三维/投影/实体内核 | 墙面 UCS：三维墙面局部坐标系（CADCraft 亦无 UCS 命令） | TDbWall |
| 识别内外 | `TMarkWall` | G 普通几何/文字可做 | 识别内外：按墙体连通/外轮廓判定外墙（二维图论算法，结果供改外墙厚/高用） | — |
| 指定内墙 | `TMarkIntWall` | N2 原生待逆 | 指定内墙：内外墙标志位在 TCH_WALL v9/blob 中未定位并实证（不能乱写 flags180） | TCH_WALL.v9 flags180 未证实 |
| 指定外墙 | `TMarkExtWall` | N2 原生待逆 | 指定外墙：同指定内墙，需先在 ARX/样本中证实内外墙标志位 | TCH_WALL.v9 flags180 未证实 |
| 加亮外墙 | `THLExtWall` | G 普通几何/文字可做 | 加亮外墙：按分类结果临时高亮显示（视图层操作，不改对象） | — |
| 墙体造型 | `TAddPatch` | K 需三维/投影/实体内核 | 墙体造型：TDbWallPatch 三维墙面补丁对象 | TDbWallPatch |
| 墙齐屋顶 | `TWallAlignroof` | K 需三维/投影/实体内核 | 墙齐屋顶：需三维屋顶求交并裁齐墙顶 | — |
| 更新造型 | `TAUpdPatch` | K 需三维/投影/实体内核 | 更新造型：重算 TDbWallPatch 三维补丁 | TDbWallPatch |
| 平行生线 | `TWall2Curve` | N1 原生可做 | 平行生线：读 TCH_WALL 两侧宽偏移生成平行线普通图元 | TCH_WALL.v9 d190/d198 |
| 幕墙转换 | `TConvertCurtain` | N1 原生可做 | 幕墙转换：TCH_CURTAIN_WALL.v9 schema 已闭合，可克隆/重建为幕墙原生实例 | TCH_CURTAIN_WALL.v9; TDbCurtainWall |
| 墙端封口 | `TChWallTerm` | N2 原生待逆 | 墙端封口：墙端封口标志位在 blob/v9 中未定位（已证实字段仅轴线/转角/墙高） | TCH_WALL blob 85 字节 |

### 门窗（23 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 带形窗 | `TBanWin` | N2 原生待逆 | 带形窗是独立原生类 TDbBandWin（schema 未闭合）；可退化为连续 TCH_OPENING 克隆并标注 | TDbBandWin |
| 组合门窗 | `TGroupOpening` | N2 原生待逆 | 组合门窗为原生 TDbGroupOpening（schema 未闭合），需先逆字段 | TDbGroupOpening; 对话框 5104 |
| 转角窗 | `TCornerWin` | N2 原生待逆 | 转角窗 TDbCornerWin（schema 未闭合）；可退化为两段相交窗几何 | TDbCornerWin; 对话框 5043 |
| 异形洞 | `TPolyHole` | N2 原生待逆 | 异形洞：TCH_OPENING.v9 的 type-4 curves 子对象字段语义未实证 | TCH_OPENING.v9 curves（未实证） |
| 内外翻转 | `TMirWinIO` | N1 原生可做 | 内外翻转：TCH_OPENING 已闭合，按墙法向翻转插入点/转角并写回 | TCH_OPENING.v9; TDbOpening |
| 左右翻转 | `TMirWinLR` | N1 原生可做 | 左右翻转：TCH_OPENING 已闭合，沿墙向翻转插入点/方向并写回 | TCH_OPENING.v9; TDbOpening |
| 门窗套 | `TOpSlot` | N2 原生待逆 | 门窗套为独立原生类 TDbOpeningSlot（schema 未闭合） | TDbOpeningSlot; 对话框 5092 |
| 门口线 | `TDoorLine` | N1 原生可做 | 门口线：TCH_OPENING.v9 的 field_items 已含门口线偏移距离，可写原生字段 | TCH_OPENING.v9 field_items; 对话框 5200 |
| 编号复位 | `TResetLabPos` | N2 原生待逆 | 编号复位：编号文字位置字段（s198/pt180）语义未实测 | TCH_OPENING.v9 s198/pt180（未实证） |
| 编号后缀 | `TLabelFix` | N2 原生待逆 | 编号后缀：v9 文本流编号字符串 s198 语义未实证，需样本对照 | TCH_OPENING.v9 s198（未实证） |
| 门窗检查 | `TValidOp` | G 普通几何/文字可做 | 门窗检查：遍历已解析 TCH_OPENING 校验宽/高/门槛/重叠并出表（只读，可立即做） | TCH_OPENING.v9; 对话框 5160 |
| 门窗表 | `TStatOp` | G 普通几何/文字可做 | 门窗表：由 TCH_OPENING 实例宽/高/门槛/类型汇总生成普通线+文字表格 | TCH_OPENING.v9; 对话框 5328 |
| 门窗总表 | `TPrjOP` | L 需专有库/规范/外部模块 | 门窗总表：全工程多图纸汇总，依赖工程管理（多图纸项目数据库） | — |
| 加装饰套 | `TOpeningSlot` | N2 原生待逆 | 加装饰套：与门窗套同属 TDbOpeningSlot 原生类（schema 未闭合） | TDbOpeningSlot |
| 窗棂展开 | `TExpWinFrame` | N2 原生待逆 | 窗棂展开：窗棂为门窗子对象/原生参数展开，需逆向 TDbOpening 子结构 | 对话框 5035/5036/5047 |
| 窗棂映射 | `TMapWinFrame` | N2 原生待逆 | 窗棂映射：同窗棂展开，依赖未闭合的门窗子结构 | — |
| 门窗原型 | `TOpTem` | L 需专有库/规范/外部模块 | 门窗原型：常用门窗库管理（外部门窗库/对话框 40250） | 对话框 40250 |
| 门窗入库 | `TWin2Lib` | L 需专有库/规范/外部模块 | 门窗入库：写入外部门窗构件库 | 对话框 40250 |
| 编号设置 | `TSetWinLab` | U 界面/配置/帮助 | 编号设置：门窗编号格式/规则（会话配置，不生成图元） | — |
| 门窗归整 | `TWDRegul` | N2 原生待逆 | 门窗归整：归整编号/位置（对话框 5209），依赖编号字符串与位置字段语义（未实证） | 对话框 5209 |
| 门窗填墙 | `TFillOpening` | N1 原生可做 | 门窗填墙：删除/填实 TCH_OPENING 处墙体（删原生实例+面线修补） | TCH_OPENING.v9; TCH_WALL.v9 |
| 编号翻转 | `TMirWinText` | N2 原生待逆 | 编号翻转：编号文字侧别翻转，依赖 s198/pt180 字段语义（未实证） | TCH_OPENING.v9 s198/pt180（未实证） |
| 门 窗 库 | `TOpeningLib` | L 需专有库/规范/外部模块 | 门窗库：门窗构件库浏览器（外部库文件） | 对话框 40250 |

### 房间屋顶（16 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 公摊面积 | `TShareArea` | N1 原生可做 | 公摊面积：TCH_SPACE.v9 房间编号/名称/面积已闭合，可分摊并写回原生字段 | TCH_SPACE.v9; TDbSpace |
| 房间排序 | `TSortSpace` | N1 原生可做 | 房间排序：按面积/编号重排并写 TCH_SPACE 的 s150 编号 | TCH_SPACE.v9 s150 |
| 住宅面积 | `TProjectArea` | G 普通几何/文字可做 | 住宅面积：读 TCH_SPACE 汇总套内/公摊出普通线+文字表（对话框 5195） | TCH_SPACE.v9; 对话框 5195 |
| 加踢脚线 | `TKickBoard` | G 普通几何/文字可做 | 加踢脚线：沿 TCH_SPACE 边界多边形内偏移生成踢脚线图元 | TCH_SPACE.v9 poly1b0 |
| 布置洁具 | `TSan` | L 需专有库/规范/外部模块 | 布置洁具：卫生间洁具图块库构件+布置规则（外部图库） | — |
| 布置隔断 | `TApart` | G 普通几何/文字可做 | 布置隔断：按房间内隔断布置生成隔断双线/图元（普通几何） | — |
| 布置隔板 | `TClap` | G 普通几何/文字可做 | 布置隔板：搁板/隔板布置生成普通图元 | — |
| 搜屋顶线 | `TRoflna` | G 普通几何/文字可做 | 搜屋顶线：从外墙轮廓搜索闭合屋顶边线（二维轮廓算法） | — |
| 任意坡顶 | `TSlopeRoof` | K 需三维/投影/实体内核 | 任意坡顶：三维屋顶对象 TDbSlopeRoof（对话框 151） | TDbSlopeRoof; 对话框 151 |
| 人字坡顶 | `TDualSlopeRoof` | K 需三维/投影/实体内核 | 人字坡顶：三维屋顶 TDbDualSlopeRoof（对话框 5105） | TDbDualSlopeRoof; 对话框 5105 |
| 矩形屋顶 | `TRectRoof` | K 需三维/投影/实体内核 | 矩形屋顶：三维屋顶对象（TDbMountRoof 等） | TDbMountRoof |
| 攒尖屋顶 | `TCuspRoof` | K 需三维/投影/实体内核 | 攒尖屋顶：三维屋顶 TDbCuspRoof（对话框 5107） | TDbCuspRoof; 对话框 5107 |
| 加老虎窗 | `TDormer` | K 需三维/投影/实体内核 | 加老虎窗：三维屋顶构件 TDbDormer | TDbDormer |
| 加雨水管 | `TStrm` | G 普通几何/文字可做 | 加雨水管：沿建筑/屋顶轮廓放置雨水管普通图元 | — |
| 屋面排水 | `TRoofOutLet` | G 普通几何/文字可做 | 屋面排水：屋面分水线/坡向箭头普通图元（对话框 40395） | 对话框 40395 |
| 房间分格 | `TDevideRoom` | N1 原生可做 | 房间分格：拆分并改写 TCH_SPACE 边界多边形 poly1b0 写回原生对象 | TCH_SPACE.v9 poly1b0 |

### 楼梯其他（20 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 直线梯段 | `TLStair` | N1 原生可做 | 直线梯段：TCH_LINESTAIR schema 已闭合（ARX 已验证），可克隆/原生写回 | TCH_LINESTAIR; TDbLineStair |
| 圆弧梯段 | `TAStair` | G 普通几何/文字可做 | 圆弧梯段：扇形踏步平面几何普通图元（TDbArcStair schema 未闭合） | TDbArcStair; 对话框 5119 |
| 任意梯段 | `TCStair` | G 普通几何/文字可做 | 任意梯段：任意折线梯段平面几何普通图元（对话框 5015） | 对话框 5015 |
| 添加扶手 | `THandRail` | N1 原生可做 | 添加扶手：TCH_HANDRAIL schema 已闭合，沿梯段/平台生成原生扶手或几何 | TCH_HANDRAIL; TDbHandRail |
| 连接扶手 | `TLinkHand` | G 普通几何/文字可做 | 连接扶手：扶手线段延长求交连接（普通几何） | — |
| 多跑楼梯 | `TMultiStair` | G 普通几何/文字可做 | 多跑楼梯：多段梯段+平台平面几何普通图元（非原生 TDbMultiStair） | TDbMultiStair |
| 电梯 | `TElevator` | G 普通几何/文字可做 | 电梯：井道/轿厢平面图元（矩形+线+文字符号） | — |
| 自动扶梯 | `tdrawautostair` | G 普通几何/文字可做 | 自动扶梯：平面符号生成（对话框 5145，普通图元） | TDbAutoStair; 对话框 5145 |
| 双分平行 | `TDrawParallelStair` | G 普通几何/文字可做 | 双分平行楼梯：平面几何普通图元（TDbParallelStair 未闭合） | TDbParallelStair |
| 双分转角 | `TDrawCornerStair` | G 普通几何/文字可做 | 双分转角楼梯：平面几何普通图元（TDbCornerStair 未闭合） | TDbCornerStair |
| 双分三跑 | `TDrawDoubleMulStair` | G 普通几何/文字可做 | 双分三跑楼梯：平面几何普通图元（TDbDoubleMulStair 未闭合） | TDbDoubleMulStair |
| 交叉楼梯 | `TDrawScissorsStair` | G 普通几何/文字可做 | 交叉楼梯：平面几何普通图元（TDbScissorsStair 未闭合） | TDbScissorsStair |
| 剪刀楼梯 | `TDrawCrossStair` | G 普通几何/文字可做 | 剪刀楼梯：平面几何普通图元（TDbCrossStair 未闭合） | TDbCrossStair |
| 三角楼梯 | `TDrawTriangleStair` | G 普通几何/文字可做 | 三角楼梯：平面几何普通图元（TDbTriangleStair 未闭合） | TDbTriangleStair |
| 阳台 | `TBalcony` | G 普通几何/文字可做 | 阳台：栏板+地面平面几何普通图元（对话框 5011/5117） | TDbBalcony; 对话框 5011/5117 |
| 台阶 | `TStep` | G 普通几何/文字可做 | 台阶：踏步线平面几何普通图元（对话框 5009/5116） | TDbStep; 对话框 5009/5116 |
| 坡道 | `TAscent` | G 普通几何/文字可做 | 坡道：坡道平面图元（对话框 5017/5120） | TDbAscent; 对话框 5017/5120 |
| 散水 | `TOutlna` | G 普通几何/文字可做 | 散水：沿建筑外轮廓偏移生成散水线普通图元（对话框 5091） | TDbApron; 对话框 5091 |
| 踏步切换 | `TStepStoneSwitch` | N2 原生待逆 | 踏步切换：原生楼梯开关字段 u1a0/u1a1/u1a2 语义未实证（不知哪个是踏步） | TCH_RECTSTAIR u1a0..u1a2 未证实 |
| 栏板切换 | `TRailingSwitch` | N2 原生待逆 | 栏板切换：原生楼梯栏杆/栏板开关字段未实证 | TCH_RECTSTAIR 未证实 |

### 立面（9 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 建筑立面 | `TBudElev` | K 需三维/投影/实体内核 | 建筑立面：从三维建筑模型正投影生成立面，需墙/门窗/屋顶三维数据 | — |
| 构件立面 | `TObjElev` | K 需三维/投影/实体内核 | 构件立面：三维构件正投影 | — |
| 立面门窗 | `TEWinLib` | L 需专有库/规范/外部模块 | 立面门窗：门窗立面样式库+立面投影放置（外部图库） | — |
| 立面窗套 | `elwct` | L 需专有库/规范/外部模块 | 立面窗套：立面窗套样式库（依赖立面对象/图库） | — |
| 立面阳台 | `TEBalLib` | L 需专有库/规范/外部模块 | 立面阳台：阳台立面样式库（TDbBalcony/图库） | TDbBalcony |
| 立面屋顶 | `tlmroof` | K 需三维/投影/实体内核 | 立面屋顶：由三维屋顶投影生成 | — |
| 雨水管线 | `TEStrm` | K 需三维/投影/实体内核 | 雨水管线（立面）：由三维模型/立面投影生成 | — |
| 立面轮廓 | `TElevOutline` | K 需三维/投影/实体内核 | 立面轮廓：三维模型正投影轮廓 | — |
| 图形裁剪 | `Tclip` | G 普通几何/文字可做 | 图形裁剪：二维图元按闭合边界裁剪（求交+拆分/多边形裁剪算法，非原生） | — |

### 剖面（17 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 建筑剖面 | `TBudSect` | K 需三维/投影/实体内核 | 建筑剖面：从三维建筑模型剖切投影生成（TDbSection 等） | — |
| 构件剖面 | `TObjSect` | K 需三维/投影/实体内核 | 构件剖面：三维构件剖切投影 | — |
| 画剖面墙 | `sdwall` | G 普通几何/文字可做 | 画剖面墙：剖面墙双线+填充普通图元 | — |
| 双线楼板 | `sdfloor` | G 普通几何/文字可做 | 双线楼板：剖面楼板双线+填充普通图元 | — |
| 预制楼板 | `sfloor1` | G 普通几何/文字可做 | 预制楼板：楼板分块剖面图元（普通几何） | — |
| 加剖断梁 | `sbeam` | G 普通几何/文字可做 | 加剖断梁：剖断梁剖面图元（普通几何） | — |
| 剖面门窗 | `TSectWin` | G 普通几何/文字可做 | 剖面门窗：剖面门窗图例图元（普通线+填充；样式对话框 5056） | 对话框 5056 |
| 门窗过梁 | `MCGL` | G 普通几何/文字可做 | 门窗过梁：过梁剖面矩形图元 | — |
| 剖面檐口 | `sroof` | G 普通几何/文字可做 | 剖面檐口：檐口剖面线条图元 | — |
| 参数楼梯 | `TSectStair` | G 普通几何/文字可做 | 参数楼梯（剖面）：踏步/梯段剖面几何生成（普通图元） | — |
| 参数栏杆 | `rltplib` | G 普通几何/文字可做 | 参数栏杆：栏杆剖面/立面图元生成（普通线） | — |
| 楼梯栏杆 | `handrail` | G 普通几何/文字可做 | 楼梯栏杆：栏杆剖面图元生成（普通几何） | — |
| 楼梯拦板 | `handrail1` | G 普通几何/文字可做 | 楼梯拦板：栏板剖面图元生成（普通几何） | — |
| 扶手接头 | `TConnectHandRail` | G 普通几何/文字可做 | 扶手接头：扶手接头线段求交修整（普通几何） | — |
| 居中加粗 | `sltoplc2` | G 普通几何/文字可做 | 居中加粗：改剖面中心线线宽（普通属性） | — |
| 向内加粗 | `sltopli2` | G 普通几何/文字可做 | 向内加粗：加粗剖面线（偏移/线宽，普通图元） | — |
| 取消加粗 | `pltosl` | G 普通几何/文字可做 | 取消加粗：恢复原线宽（普通属性） | — |

### 文字表格（22 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 转角自纠 | `TTextAdjust` | G 普通几何/文字可做 | 转角自纠：按文字夹角修正 TCH_TEXT/普通 TEXT 转角与对齐（普通属性） | — |
| 文字转化 | `TTextConv` | G 普通几何/文字可做 | 文字转化：TEXT/MTEXT/TCH_TEXT 间转换（普通文字读写） | — |
| 文字合并 | `TTextMerge` | G 普通几何/文字可做 | 文字合并：多行单行文字合并为一个多行文字（普通文字） | — |
| 拆分表格 | `TSplitSheet` | F 可转发（未接） | 转发 CADCraft TABLE 的 table.break（交互选表格后按高度拆分；仅对 CADCraft 原生 TABLE 生效，天正原生表格对象不适用） | — |
| 合并表格 | `TMergeSheet` | N2 原生待逆 | 合并表格：天正表格为原生 TDbSheet（schema 未闭合）；CADCraft 无整表合并命令 | TDbSheet |
| 繁简转换 | `TBIG5_GB` | G 普通几何/文字可做 | 繁简转换：按内置简繁映射表替换文字（普通文字） | — |
| 统一字高 | `TEqualTextHeight` | G 普通几何/文字可做 | 统一字高：批量设 TEXT/MTEXT/TCH_TEXT 字高（普通文字属性；对话框 9013） | 对话框 9013 |
| 专业词库 | `TWordLib` | L 需专有库/规范/外部模块 | 专业词库：外部词库文件 usr_vocable.txt 管理 | usr_vocable.txt |
| 文字加框 | `TTextAddFrame` | G 普通几何/文字可做 | 文字加框：按文字外接框生成矩形/多段线图元 | — |
| 文字互换 | `TTextExchange` | G 普通几何/文字可做 | 文字互换：两处文字内容互换（普通文字读写） | — |
| 调字基点 | `TTextChangeAlign` | G 普通几何/文字可做 | 调字基点：调整文字对齐基点/插入点（普通属性） | — |
| 文字打断 | `TTextCut` | G 普通几何/文字可做 | 文字打断：在指定点把单行文字拆成两段（普通文字） | — |
| 曲线文字 | `TCurveText` | G 普通几何/文字可做 | 曲线文字：沿弧线逐字旋转排布单行文字（普通文字图元） | — |
| 轴号示意 | `TDriftLabel` | G 普通几何/文字可做 | 轴号示意：轴号示意符号（普通圆+文字图元） | — |
| 属字转换 | `TTextAtrExc` | G 普通几何/文字可做 | 属字转换：块属性↔文字互转（普通图元/属性读写） | — |
| 文字提取 | `TTextraText` | G 普通几何/文字可做 | 文字提取：提取图中文字到列表/剪贴板（只读遍历） | — |
| 转出Word | `Sheet2Word` | L 需专有库/规范/外部模块 | 转出 Word：需生成 .docx 排版文档（外部格式） | — |
| 读入Word | `Word2Sheet` | L 需专有库/规范/外部模块 | 读入 Word：需解析 .docx 并转表格（外部格式） | — |
| 转出Excel | `Sheet2Excel` | L 需专有库/规范/外部模块 | 转出 Excel：需生成 .xlsx 表格（外部格式） | — |
| 读入Excel | `Excel2Sheet` | L 需专有库/规范/外部模块 | 读入 Excel：需解析 .xlsx 数据（外部格式） | — |
| 转出WPS | `Sheet2WPS` | L 需专有库/规范/外部模块 | 转出 WPS：需 WPS 文档格式兼容（外部格式） | — |
| 读入WPS | `WPS2Sheet` | L 需专有库/规范/外部模块 | 读入 WPS：需解析 WPS 表格（外部格式） | — |

### 尺寸标注（15 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 文字复值 | `TResetDimT` | N1 原生可做 | 文字复值：把 TCH_DIMENSION2 的标注文字恢复为实测值（v9 含实测值/文字表/标志） | TCH_DIMENSION2.v9; TDbDimension2 |
| 裁剪延伸 | `TDimTrimExt` | N1 原生可做 | 裁剪延伸：改 TCH_DIMENSION2 标注界线与段端点（几何列表已闭合，算法中工作量） | TCH_DIMENSION2.v9 list170 |
| 取消尺寸 | `TDimDel` | N1 原生可做 | 取消尺寸：从连续 TCH_DIMENSION2 删去一段并重排原生数据 | TCH_DIMENSION2.v9 |
| 连接尺寸 | `TMergeDim` | N1 原生可做 | 连接尺寸：两段共线 TCH_DIMENSION2 合并为一段（写原生几何/标志） | TCH_DIMENSION2.v9 |
| 合并区间 | `TConbineDim` | N1 原生可做 | 合并区间：合并 TCH_DIMENSION2 区间并写回原生记录 | TCH_DIMENSION2.v9 |
| 拆分区间 | `TDimDivide` | N1 原生可做 | 拆分区间：把一段 TCH_DIMENSION2 拆成两段并写回 | TCH_DIMENSION2.v9 |
| 等分区间 | `TAverageDim` | N1 原生可做 | 等分区间：按等分点重写 TCH_DIMENSION2 区间数据 | TCH_DIMENSION2.v9 |
| 切换角标 | `TDimTog` | N1 原生可做 | 切换角标：翻转 TCH_DIMENSION2 角标/标志位（u1f8 标志字） | TCH_DIMENSION2.v9 u1f8 |
| 尺寸转化 | `TConvDim` | N1 原生可做 | 尺寸转化：读 TCH_DIMENSION2 实测值/关联点生成普通 CAD 标注或分解图元 | TCH_DIMENSION2.v9 |
| 尺寸自调 | `TDimAdjust` | N1 原生可做 | 尺寸自调：按标注对象间距重排 TCH_DIMENSION2 位置（写原生字段） | TCH_DIMENSION2.v9 |
| 外包尺寸 | `TOuterDimTOuterDim` | N1 原生可做 | 外包尺寸：在 TCH_DIMENSION2 外侧生成/改写外包标注原生数据 | TCH_DIMENSION2.v9 |
| 等式标注 | `TDivideDim` | N1 原生可做 | 等式标注：写 TCH_DIMENSION2 的文字表（list200）为等式文本 | TCH_DIMENSION2.v9 list200 |
| 标注翻转 | `TMirDim` | N1 原生可做 | 标注翻转：镜像 TCH_DIMENSION2 的几何/文字方向并写回 | TCH_DIMENSION2.v9 |
| 定位标注 | `TDimLoc` | N1 原生可做 | 定位标注：TCH_DIMENSION2 关联点列表 list1b0 与文字表已闭合（定位样式设置另有 ini 文件） | TCH_DIMENSION2.v9 list1b0 |
| 合并标注 | `TMergemovedim` | N1 原生可做 | 合并标注：合并相邻 TCH_DIMENSION2 并写回原生数据 | TCH_DIMENSION2.v9 |

### 符号标注（7 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 设坐标系 | `wordcoord` | G 普通几何/文字可做 | 设坐标系：设置本图坐标基准/原点方向（会话状态，类比轻量 UCS；CADCraft 无 UCS 命令） | — |
| 坐标检查 | `TCheckCoord` | G 普通几何/文字可做 | 坐标检查：按设定坐标系校验坐标标注值并标错（文字解析+坐标计算） | — |
| 剖切索引 | `TSECTINDEX` | G 普通几何/文字可做 | 剖切索引：剖切号+索引号组合符号（普通图元，同第七版符号生成器） | — |
| 索引图名 | `TIndexDim` | G 普通几何/文字可做 | 索引图名：索引圈+图名文字（普通图元，同第七版 TIndexPointer） | — |
| 作法标注 | `TComposing` | N2 原生待逆 | 作法标注：原生 TDbSymbComposing 对象（schema 未闭合）；可用普通引线+文字近似 | TDbSymbComposing |
| 加引注点 | `TAddLeaderPt` | N2 原生待逆 | 加引注点：多引线/引注为原生 TDbSymbMultiLeader（schema 未闭合） | TDbSymbMultiLeader |
| 删引注点 | `TDelLeaderPt` | N2 原生待逆 | 删引注点：同 TDbSymbMultiLeader（schema 未闭合） | TDbSymbMultiLeader |

### 图层控制（3 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 冻结其它 | `TFreezeOtherLayer` | G 普通几何/文字可做 | 冻结其它：冻结除选中对象所在层外所有层（复用已有图层标志读写，改 Drawing+cad_doc） | — |
| 锁定其它 | `TLockOtherLayer` | G 普通几何/文字可做 | 锁定其它：锁定除选中对象所在层外所有层（复用已有图层标志读写） | — |
| 图层转换 | `TLayerConvert` | L 需专有库/规范/外部模块 | 图层转换：天正图层标准映射（对话框 5097/5096，需图层标准配置库） | 对话框 5097/5096 |

### 工具（38 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 三维组合 | `TGroupFloor` | K 需三维/投影/实体内核 | 三维组合：多楼层三维模型组合（依赖工程管理与三维模型；对话框 173 楼层组合） | 对话框 173/5068/5069 |
| 视口放大 | `TMaxVport` | G 普通几何/文字可做 | 视口放大：放大当前布局视口显示（视图/视口操作，非原生对象） | — |
| 视口恢复 | `TResVport` | G 普通几何/文字可做 | 视口恢复：恢复上一视口显示 | — |
| 视图存盘 | `TSaveView` | F 可转发（未接） | 转发 Named Views：VIEW 保存命名视图（含可选图层快照） | — |
| 设置立面 | `TUcsElev` | K 需三维/投影/实体内核 | 设置立面：立面观察方向/立面坐标系（三维） | — |
| 定位观察 | `TCamLocator` | K 需三维/投影/实体内核 | 定位观察：相机定位观察（三维视图） | — |
| 构件库 | `GJKW` | L 需专有库/规范/外部模块 | 构件库：天正构件库浏览器（外部库资源） | — |
| 构件入库 | `InsertGJK` | L 需专有库/规范/外部模块 | 构件入库：写入外部构件库 | — |
| 相机透视 | `TCamera` | K 需三维/投影/实体内核 | 相机透视：透视图/Live 相机（对话框 5019 编辑照相机） | TDbCamera; 对话框 5019 |
| 视图固定 | `TFixView` | K 需三维/投影/实体内核 | 视图固定：固定三维观察视图状态（三维） | — |
| 虚拟漫游 | `TVrCamera` | K 需三维/投影/实体内核 | 虚拟漫游：三维虚拟漫游 | — |
| 环绕动画 | `TPathVideo` | K 需三维/投影/实体内核 | 环绕动画：三维环绕漫游视频输出（对话框 5029） | 对话框 5029 |
| 穿梭动画 | `TWalkVideo` | K 需三维/投影/实体内核 | 穿梭动画：三维穿梭漫游视频输出（对话框 5045） | 对话框 5045 |
| 局部隐藏 | `TMkHide` | F 可转发（未接） | 转发 HIDEOBJECTS（隐藏所选对象，本会话生效） | — |
| 局部可见 | `TLocVis` | F 可转发（未接） | 转发 ISOLATEOBJECTS（只显示所选对象，本会话生效） | — |
| 恢复可见 | `TUnHide` | F 可转发（未接） | 转发 UNISOLATEOBJECTS（恢复被隐藏/隔离的对象） | — |
| 对象选择 | `TSelObj` | G 普通几何/文字可做 | 对象选择：按 Palpa 对象类型/图层/特性筛选已有 TchObject 列表（CADCraft QSELECT 无交互命令行） | — |
| 在位编辑 | `TInplaceEdit` | G 普通几何/文字可做 | 在位编辑：编辑块参照内图元（CADCraft 无块编辑器，需自实现块内编辑，工作量 L；对话框 5102） | 对话框 5102 |
| 图片填充 | `FillImage` | G 普通几何/文字可做 | 图片填充：把图片读入并作为填充/贴图放入闭合区域（需图像读写与渲染，工作量 L） | — |
| 材质附着 | `TMaterial` | K 需三维/投影/实体内核 | 材质附着：三维材质（TDb 材质/渲染） | — |
| 材质管理 | `TMatMan` | K 需三维/投影/实体内核 | 材质管理：三维材质库管理 | — |
| 简单渲染 | `TQuickRender` | K 需三维/投影/实体内核 | 简单渲染：三维渲染出图 | — |
| 布尔运算 | `TPolyBool` | K 需三维/投影/实体内核 | 布尔运算：三维实体布尔（CADCraft 仅二维 region 布尔，不等价） | TDbPolyMesh/TDbRegion |
| 交点打断 | `tlinebk` | G 普通几何/文字可做 | 交点打断：在交点处打断直线/多段线（二维求交算法，非原生） | — |
| 虚实变换 | `TChDash` | G 普通几何/文字可做 | 虚实变换：切换选定图元线型（实线/虚线，改图元线型属性） | — |
| 水平齐左 | `ALXLEFT` | G 普通几何/文字可做 | 水平齐左：按外接框把选中对象左对齐（二维平移） | — |
| 水平齐右 | `ALXRIGHT` | G 普通几何/文字可做 | 水平齐右：按外接框右对齐（二维平移） | — |
| 水平齐中 | `ALXMID` | G 普通几何/文字可做 | 水平齐中：按外接框水平居中对齐（二维平移） | — |
| 垂直齐顶 | `ALYTOP` | G 普通几何/文字可做 | 垂直齐顶：按外接框顶对齐（二维平移） | — |
| 垂直齐底 | `ALYBOTTOM` | G 普通几何/文字可做 | 垂直齐底：按外接框底对齐（二维平移） | — |
| 垂直齐中 | `ALYMID` | G 普通几何/文字可做 | 垂直齐中：按外接框垂直居中对齐（二维平移） | — |
| 水平间距 | `HoriDistribution` | G 普通几何/文字可做 | 水平间距：按外接框水平等间距分布（二维平移） | — |
| 垂直间距 | `VertDistribution` | G 普通几何/文字可做 | 垂直间距：按外接框垂直等间距分布（二维平移） | — |
| 平行 | `ParallelEnt` | F 可转发（未接） | 转发 OFFSET（通过点模式：选直线→T/Through→指定通过点，画已知直线的平行线） | — |
| 统一标高 | `TModElev` | F 可转发（未接） | 转发 FLATTEN（Z 归零、三维多段线转二维多段线） | — |
| 搜索轮廓 | `TSeOutline` | G 普通几何/文字可做 | 搜索轮廓：由所选闭合图元搜索外轮廓生成多段线（二维轮廓算法；CADCraft BOUNDARY 为内点拾取，语义不同） | — |
| 图形裁剪 | `Tclip` | G 普通几何/文字可做 | 图形裁剪：二维图元按闭合边界裁剪（求交+拆分/多边形裁剪算法，非原生） | — |
| 图形切割 | `TCutDrawing` | G 普通几何/文字可做 | 图形切割：沿切割线拆分/裁剪图元（二维几何切割） | — |

### 图块图案（22 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 通用图库 | `tkw` | L 需专有库/规范/外部模块 | 通用图库：图块库浏览器/外部图块资源 | — |
| 幻灯管理 | `TSlb` | L 需专有库/规范/外部模块 | 幻灯管理：幻灯片(.sld)库管理与预览 | — |
| 图块替换 | `TRepIns` | G 普通几何/文字可做 | 图块替换：按名称替换块参照（读写块表/INSERT，普通块操作） | — |
| 取二维块 | `TChMvBlock` | G 普通几何/文字可做 | 取二维块：把选中图元定义为普通块参照 | — |
| 图块转化 | `TBlkConv` | N1 原生可做 | 图块转化：TCH_BLOCK_INSERT schema 已闭合，可在普通块与原生图块间转换（对话框 5278） | TCH_BLOCK_INSERT.v9; 对话框 5278 |
| 矩形屏蔽 | `TBlkMask1` | G 普通几何/文字可做 | 矩形屏蔽：用矩形遮罩/WIPEOUT 屏蔽块后背景（普通几何遮罩） | — |
| 精确屏蔽 | `TBlkMask2` | G 普通几何/文字可做 | 精确屏蔽：按块内轮廓生成精确遮罩多段线/WIPEOUT | — |
| 取消屏蔽 | `TBlkUnMask` | G 普通几何/文字可做 | 取消屏蔽：删除块关联遮罩图元 | — |
| 图案加洞 | `THatchAddHole` | G 普通几何/文字可做 | 图案加洞：向填充图案加入内孔边界（读写 HATCH 边界环） | — |
| 图案减洞 | `THatchDelHole` | G 普通几何/文字可做 | 图案减洞：移除填充图案内孔边界环 | — |
| 参照裁剪 | `XCLIP` | G 普通几何/文字可做 | 参照裁剪：外部参照/块参照裁剪边界（CADCraft 无 XCLIP，仅 VPCLIP 视口裁剪；需自实现裁剪边界） | — |
| 图案管理 | `TAW` | L 需专有库/规范/外部模块 | 图案管理：填充图案库管理/自定义 .pat（外部图案库） | — |
| 单元插图 | `TCellInsertBlock` | N2 原生待逆 | 单元插图：天正表格 TDbSheet 单元格插图（schema 未闭合） | TDbSheet |
| 单元编辑 | `TCellEdit` | N2 原生待逆 | 单元编辑：天正表格 TDbSheet 单元格编辑（schema 未闭合） | TDbSheet |
| 单元递增 | `TCopyAndPlus` | N2 原生待逆 | 单元递增：天正表格 TDbSheet 递增值（schema 未闭合） | TDbSheet |
| 单元累加 | `TSumCellDigit` | N2 原生待逆 | 单元累加：天正表格 TDbSheet 数值累加（schema 未闭合） | TDbSheet |
| 单元合并 | `TCellMerge` | N2 原生待逆 | 单元合并：天正表格 TDbSheet 合并（schema 未闭合；CADCraft table.merge 无交互命令行且只认 CADCraft TABLE） | TDbSheet |
| 撤销合并 | `TDelMerge` | N2 原生待逆 | 撤销合并：天正表格 TDbSheet 撤销合并（schema 未闭合） | TDbSheet |
| 线图案 | `TLinePattern` | G 普通几何/文字可做 | 线图案：沿路径重复排列线型图案图元（2D 参数化生成；对话框 5032） | 对话框 5032 |
| 图块标注 | `tblockdim` | G 普通几何/文字可做 | 图块标注：对图块参照自动标注尺寸/编号（普通图元） | — |
| 改块基点 | `TBlkBasePt` | G 普通几何/文字可做 | 改块基点：修改块定义基点并平移块内图元（块表操作；CADCraft BASE 是图纸基点，不等价） | — |
| 块内次序 | `TEntOrderInBlk` | G 普通几何/文字可做 | 块内次序：调整块定义内图元绘制次序（改块内句柄顺序，普通块表操作） | — |

### 建筑防火（8 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 标注设置 | `TFireZoneSetting` | L 需专有库/规范/外部模块 | 标注设置：防火分区标注/规范限值配置（TDbFireZone） | TDbFireZone; 对话框 5258 |
| 分区创建 | `TFireZoneCreate` | L 需专有库/规范/外部模块 | 分区创建：防火分区对象+规范限值（对话框 7034/40237） | TDbFireZone; 对话框 7034 |
| 面积修正 | `TFireZoneUpdata` | L 需专有库/规范/外部模块 | 面积修正：按消防规范限值修正防火分区面积（对话框 40236） | TDbFireZone; 对话框 40236 |
| 局部喷淋 | `TLocalSpray` | L 需专有库/规范/外部模块 | 局部喷淋：局部喷淋设置（规范/消防图元，对话框 7004） | 对话框 7004 |
| 楼板洞口 | `TAddHole` | N2 原生待逆 | 楼板洞口：结构专业对象 TDbStruSlabHole/TDbStruHole（schema 未闭合） | TDbStruSlabHole; TDbStruHole |
| 疏散出口 | `TEvacuationExit` | L 需专有库/规范/外部模块 | 疏散出口：疏散出口对象+规范判定（TDbEvacuationPath，对话框 40221） | TDbEvacuationPath; 对话框 40221 |
| 房间路径 | `TSpaceEvacuatepath` | L 需专有库/规范/外部模块 | 房间路径：房间疏散路径分析（TDbEvacuationPath，对话框 40271） | TDbEvacuationPath; 对话框 40271 |
| 走道路径 | `TWalkWayEvacuatepath` | L 需专有库/规范/外部模块 | 走道路径：走道疏散路径分析（TDbEvacuationPath，对话框 40272） | TDbEvacuationPath; 对话框 40272 |

### 场地布置（26 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 转地形图 | `TConvertReliefmap` | G 普通几何/文字可做 | 转地形图：由离散高程点/等高线生成地形图图元（读图元+二维生成，工作量 L） | — |
| 场地红线 | `DrawRedLine` | G 普通几何/文字可做 | 场地红线：绘制闭合红线多段线/填充（普通图元） | — |
| 道路绘制 | `TRoad` | G 普通几何/文字可做 | 道路绘制：由道路中心线生成边线/交叉圆角（2D 参数化几何） | — |
| 道路圆角 | `filroad` | G 普通几何/文字可做 | 道路圆角：交叉口边线圆角（2D 几何圆角） | — |
| 道路标高 | `TRoadElev` | G 普通几何/文字可做 | 道路标高：沿道路放置标高符号（复用已实现之标高标准符号） | — |
| 道路坡度 | `TRoadGrade` | G 普通几何/文字可做 | 道路坡度：坡度箭头+百分比文字（普通图元） | — |
| 道路半径 | `TArcRadDim` | G 普通几何/文字可做 | 道路半径：圆弧半径标注（普通标注/文字） | — |
| 路宽标注 | `TRoadWideDim` | G 普通几何/文字可做 | 路宽标注：道路宽度标注（普通标注/文字） | — |
| 地下坡道 | `TUndergroundRamp` | G 普通几何/文字可做 | 地下坡道：坡道平面图元+标高（普通几何） | — |
| 车位布置 | `TParkingSpace` | G 普通几何/文字可做 | 车位布置：沿路径/区域布置车位矩形（普通图元） | — |
| 车位统计 | `TParkingStatistic` | G 普通几何/文字可做 | 车位统计：统计车位数量/面积并出表（读图元） | — |
| 删除车位 | `TParkingDelete` | G 普通几何/文字可做 | 删除车位：删除车位图元 | — |
| 成片布树 | `TMultTree` | G 普通几何/文字可做 | 成片布树：按区域/行列布置树木符号（内建简单树符号，普通图元） | — |
| 任意布树 | `TSingleTree` | G 普通几何/文字可做 | 任意布树：单株树木符号放置（普通图元） | — |
| 绘景观路 | `tlandscape` | G 普通几何/文字可做 | 绘景观路：景观路径图元绘制（普通几何） | — |
| 总图标高 | `tzele` | G 普通几何/文字可做 | 总图标高：总图标高符号（复用已实现之标高符号生成器） | — |
| 坐标网格 | `TCOORDGRID` | G 普通几何/文字可做 | 坐标网格：绘制带坐标文字的网格（普通线+文字） | — |
| 风玫瑰 | `TWINDROSE` | G 普通几何/文字可做 | 风玫瑰：按风频数据绘制极坐标风玫瑰（折线+文字，普通图元） | — |
| 总平图例 | `TLayoutLegend` | G 普通几何/文字可做 | 总平图例：生成总平面图例表（内建基础图例，线+文字） | — |
| 建筑轮廓 | `TBuildOutLine` | G 普通几何/文字可做 | 建筑轮廓：从外墙/房间边界提取建筑外轮廓多段线（对话框 40209） | 对话框 40209 |
| 红线退让 | `TRedLineBack` | G 普通几何/文字可做 | 红线退让：对红线做等距偏移退让（偏移算法） | — |
| 车位编号 | `TParkingNumber` | G 普通几何/文字可做 | 车位编号：给车位图元写编号文字 | — |
| 树名标注 | `TTreeNameLable` | G 普通几何/文字可做 | 树名标注：树木图元引线+名称文字 | — |
| 树木统计 | `TTreeCount` | G 普通几何/文字可做 | 树木统计：统计树木图块数量/规格出表 | — |
| 生坐标表 | `TCoordSheet` | G 普通几何/文字可做 | 生坐标表：按点生成坐标表（线+文字表格） | — |
| 填充面积 | `THatchArea` | G 普通几何/文字可做 | 填充面积：读取填充边界计算面积（HATCH 边界 shoelace，已有算法） | — |

### 三维建模（31 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 平板 | `TSlab` | K 需三维/投影/实体内核 | 平板：三维楼板实体（TCH_SLAB schema 虽闭合，但三维实体显示/布尔需内核） | TCH_SLAB; TDbSlab |
| 竖板 | `TVertSlab` | K 需三维/投影/实体内核 | 竖板：三维竖向板实体（对话框 249 线面加厚） | TDbVertSlab; 对话框 249 |
| 路径曲面 | `TCurveMesh` | K 需三维/投影/实体内核 | 路径曲面：三维曲面网格生成（对话框 5036/5046） | TDbCurveMesh; 对话框 5036 |
| 变截面体 | `TPolyMesh` | K 需三维/投影/实体内核 | 变截面体：三维放样/变截面网格 | TDbPolyMesh |
| 等高建模 | `TSlope` | K 需三维/投影/实体内核 | 等高建模：按等高线生成三维地形/曲面 | TDbSlope |
| 栏杆库 | `TRailLib` | K 需三维/投影/实体内核 | 栏杆库：三维栏杆库/截面库 | — |
| 路径排列 | `TRail` | K 需三维/投影/实体内核 | 路径排列：沿三维路径排列构件 | TDbPolyPathArray |
| 三维网架 | `TNetShelf` | K 需三维/投影/实体内核 | 三维网架：网架三维建模 | TDbNetshelf |
| 线转面 | `TLine2Face` | K 需三维/投影/实体内核 | 线转面：二维/三维线生成三维面片 | — |
| 实体转面 | `TSol2Face` | K 需三维/投影/实体内核 | 实体转面：三维实体抽面（TDbPolyMesh2） | TDbPolyMesh2 |
| 面片合成 | `TMergeFace` | K 需三维/投影/实体内核 | 面片合成：三维面片合并 | — |
| 隐去边线 | `THideEdge` | K 需三维/投影/实体内核 | 隐去边线：三维消隐显示 | — |
| 三维切割 | `TClip3D` | K 需三维/投影/实体内核 | 三维切割：三维实体裁切 | — |
| 厚线变面 | `TCurve2Face` | K 需三维/投影/实体内核 | 厚线变面：带厚度线生成三维面 | TDbPolyCurveEnt |
| 线面加厚 | `TSF3D` | K 需三维/投影/实体内核 | 线面加厚：三维线/面加厚成实体 | — |
| 基本形体 | `TSolBox` | K 需三维/投影/实体内核 | 基本形体：三维长方体/圆柱等基本体建模 | — |
| 截面拉伸 | `TSolExtrude` | K 需三维/投影/实体内核 | 截面拉伸：二维截面拉伸成三维实体 | — |
| 截面旋转 | `TSolRevolve` | K 需三维/投影/实体内核 | 截面旋转：二维截面旋转成回转体 | — |
| 截面放样 | `TSolSweep` | K 需三维/投影/实体内核 | 截面放样：截面沿路径放样成实体 | — |
| 布尔并集 | `TSolUnion` | K 需三维/投影/实体内核 | 布尔并集：三维实体并集（CADCraft 仅二维 region 布尔） | — |
| 布尔差集 | `TSolSubtract` | K 需三维/投影/实体内核 | 布尔差集：三维实体差集 | — |
| 布尔交集 | `TSolIntersect` | K 需三维/投影/实体内核 | 布尔交集：三维实体交集 | — |
| 编辑实体 | `TSolEdit` | K 需三维/投影/实体内核 | 编辑实体：三维实体面/边编辑 | — |
| 实体切割 | `TSolSlice` | K 需三维/投影/实体内核 | 实体切割：三维实体剖切 | — |
| 分离最近 | `TSolSeparate` | K 需三维/投影/实体内核 | 分离最近：拆分三维布尔结果 | — |
| 完全分离 | `TSolSeparateAll` | K 需三维/投影/实体内核 | 完全分离：拆分全部三维实体 | — |
| 去除参数 | `TSolPurge` | K 需三维/投影/实体内核 | 去除参数：把参数化三维实体转为基础几何 | — |
| 完全二维 | `TShow2D` | K 需三维/投影/实体内核 | 完全二维：三维对象强制二维显示（三维显示模式） | — |
| 完全三维 | `TShow3D` | K 需三维/投影/实体内核 | 完全三维：三维对象三维显示（三维显示模式） | — |
| 自动确定 | `TShowAuto` | K 需三维/投影/实体内核 | 自动确定：按视角自动切换二/三维显示（三维显示模式） | — |
| 显示全部 | `TShowAll` | K 需三维/投影/实体内核 | 显示全部：恢复全部三维对象显示（非隐藏对象命令，是三维显示模式） | — |

### 文件布图（15 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 工程管理 | `TProjectManager` | L 需专有库/规范/外部模块 | 工程管理：多图纸工程/楼层管理数据库（对话框 5068/5069） | 对话框 5068/5069 |
| 旧图转换 | `TConvTch` | L 需专有库/规范/外部模块 | 旧图转换：旧版天正对象升级转换（依赖旧版对象格式，对话框 5023） | 对话框 5023 |
| 批量转旧 | `TBatSave` | L 需专有库/规范/外部模块 | 批量转旧：批量图纸版本转换（遍历文件+外部批处理；对话框 305 文件批量转换） | 对话框 305 |
| 图形变线 | `TMap2D` | G 普通几何/文字可做 | 图形变线：把三维/曲面图元投影为二维线（几何投影+输出，工作量 M） | — |
| 定义视口 | `TMakeVPNew` | F 可转发（未接） | 转发 MVIEW 创建视口（交互点角点的基础矩形视口；天正多视口对象 TDbMultiViewInsert 不等价） | — |
| 插入图框 | `TTitleFrame` | L 需专有库/规范/外部模块 | 插入图框：图框模板库 TTitleFrame.xml（A0-A4 图框块/标题栏，外部模板库） | TTitleFrame.xml |
| 图纸目录 | `TTitleList` | G 普通几何/文字可做 | 图纸目录：由已插入图框/图纸块汇总生成目录表（线+文字，工作量 M） | — |
| 图纸保护 | `TProtect` | L 需专有库/规范/外部模块 | 图纸保护：TDbProtectEntity/DWG 加密保护（专有保护机制，对话框 208） | TDbProtectEntity; 对话框 208 |
| 插件发布 | `TSavexe` | L 需专有库/规范/外部模块 | 插件发布：打包插件/可执行发布（外部工具链） | — |
| 改变比例 | `TChScale` | G 普通几何/文字可做 | 改变比例：按新比例整体缩放图元并联动标注/字高（大范围变换，工作量 L） | — |
| 布局旋转 | `TLayoutRot` | G 普通几何/文字可做 | 布局旋转：布局/图纸空间旋转（二维变换+布局支持，工作量 M） | — |
| 局部导出 | `TPartSaveAs` | G 普通几何/文字可做 | 局部导出：筛选部分图元另存新文件（复用现有 DWG/DXF 写出，工作量 M） | — |
| 备档拆图 | `bdct` | L 需专有库/规范/外部模块 | 备档拆图：批量拆图/备档（对话框 9086 拆图，工程级批处理） | 对话框 9086 |
| 整图比对 | `tzbd` | F 可转发（未接） | 转发 COMPARE（交互输入另一打开图纸名或文件路径，做图元增/删/改差异比对；对话框 9089/9097 图纸比对） | 对话框 9089/9097 |
| 批量绑定 | `TBindReference` | F 可转发（未接） | 转发 -XREF 的 Bind 选项（把外部参照绑定为内部块） | — |

### 其它（1 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 绘制梁 | `TGirDer` | N2 原生待逆 | 绘制梁：结构梁为 TDbStruBeam 等结构专业对象（schema 未闭合） | TDbStruBeam |

### 数据中心（5 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 资源下载 | `TTgDownLoad` | L 需专有库/规范/外部模块 | 资源下载：联网下载构件/图库资源（外部网络服务） | — |
| 节能分析 | `openbec_` | L 需专有库/规范/外部模块 | 节能分析：调用天正节能分析外部模块（BEC，独立程序/规范库） | — |
| 日照分析 | `opensun_` | L 需专有库/规范/外部模块 | 日照分析：调用天正日照分析外部模块（Sun，独立程序） | — |
| BIM导出 | `TGetXML` | L 需专有库/规范/外部模块 | BIM 导出：专有 BIM/XML 数据交换格式导出 | — |
| BIM导入 | `TIMPORTXML` | L 需专有库/规范/外部模块 | BIM 导入：专有 BIM/XML 数据交换格式导入 | — |

### 帮助演示（3 条）

| 面板名称 | 别名 | 桶 | 说明 | 依据 |
|---|---|---|---|---|
| 日积月累 | `TCurTips` | U 界面/配置/帮助 | 日积月累：启动提示窗口（对话框 172 已 dump，可展示 Palpa 提示） | 对话框 172 |
| 版本信息 | `TAbout` | U 界面/配置/帮助 | 版本信息：关于/版本面板（纯 UI；对话框 168/240） | 对话框 168/240 |
| 问题报告 | `TReportBug` | U 界面/配置/帮助 | 问题报告：问题反馈表单/链接（纯 UI/外部链接） | — |

## 六、按桶给下一步的实际路径（不含糊）

- **F（10 条）**：在 `forward.rs` 的 `TABLE` 追加 10 行即可，现有循环测试自动校验目标存在；注意 `-xref` 首词是命令不是脚本，`table.break` 要提示仅对 CADCraft TABLE 生效。
- **N1（39 条）**：分三类——① 墙/门窗/柱/房间的连续编辑（分段/拆分/翻转/编号/对齐/公摊等，复用 `writeback` + `patch_custom_entity`/`clone_custom_entity`）；② 15 条标注编辑全部基于已闭合的 `TCH_DIMENSION2.v9`（`list170/list200/list1b0/u1f8`）；③ 直线梯段/扶手基于 `TCH_LINESTAIR`/`TCH_HANDRAIL`。每条都需要先补该类的样本级写回测试再接线。
- **N2（29 条）**：先补 ARX 逆向与样本验证（`TDbGroupOpening`/`TDbCornerWin`/`TDbOpeningSlot`/`TDbBandWin`/`TDbSheet`/`TDbSymbComposing`/`TDbSymbMultiLeader`/`TDbFireZone` 等），以及 `TCH_WALL` 内外墙标志位、`TCH_OPENING.v9` 的 `s198/pt180` 编号字段、`TCH_RECTSTAIR` 的 `u1a0..u1a2` 开关语义。**未见证的位流不写**。
- **G（136 条）**：按 ROI 排序的第一批建议：对齐/间距 8 条（纯二维变换，最小）、文字类 13 条（TEXT/MTEXT/TCH_TEXT 读写已有通道）、剖面局部构件 15 条（双线/填充图元）、场地符号与表格 26 条（复用标高/符号生成器与 shoelace 面积）。轴网扩展、楼梯多跑平面几何、房间汇总表次之；`Tclip`/`TInplaceEdit`/`TChScale`/`FillImage` 等工作量 L，放最后。
- **K（61 条）**：需要真正的三维/投影/渲染内核，不在当前二维 CADCraft 底座内做假；若要做，路径是独立 BRep/网格内核 + 正投影管线，量级是独立项目。
- **L（40 条）**：外部依赖可列清——图库/构件库/图案/幻灯/词库/图框模板/图层标准 15 条（TOpTem/TWin2Lib/TOpeningLib/TSan/TEWinLib/elwct/TEBalLib/TWordLib/TLayerConvert/GJKW/InsertGJK/tkw/TSlb/TAW/TTitleFrame）、Office/WPS 转换 6 条、建筑防火规范 7 条、工程/转换/保护/发布/批处理 7 条（TPrjOP/TProjectManager/TConvTch/TBatSave/TProtect/TSavexe/bdct）、数据中心外部模块与 BIM 5 条。
- **U（6 条）**：纯界面信息/设置，最省事，但也不产生绘图能力。

## 七、边界与不做假的承诺

1. 本盘点不修改任何一条命令的执行状态；可执行条目仍是 107（原生 39 + 转发 68）。
2. 「同方式」= 每一条都有唯一判定桶、具体理由、可查的依据（类名/对话框编号/schema/字段名）以及代码内可测试的对应表 `triage.rs`；没有「其它/杂项」兜底桶。
3. 任何 G/N1 落地时都必须遵守前几轮规则：新增原生写回必须有逐位自检闸门；普通几何实现必须在 UI 与命令说明中标注非原生；不得生成幽灵原生对象。
