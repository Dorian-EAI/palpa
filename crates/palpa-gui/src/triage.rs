//! Audited triage of every catalog entry that is neither natively wired
//! (`tianz_ui::wired`) nor forwarded to CADCraft's command engine (`forward`).
//!
//! Single source for the GUI reason strings and for
//! `docs/CATALOG-321-INVENTORY.md` / `.tsv`: 321 entries, 320 unique aliases
//! (Tclip appears in both 立面 and 工具). Each entry has exactly one bucket and
//! a concrete, checkable reason; `tests` below fails if the catalog, the wired
//! map or the forward table drifts away from this table.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    /// Basic CAD equivalent exists in CADCraft's registry, not yet forwarded.
    Forward,
    /// Target TCH class has a confirmed closed schema; native write-back is actionable.
    NativeReady,
    /// ARX class located but schema/field semantics not yet verified by samples.
    NativeBlocked,
    /// Honest plain CAD geometry / text / line-table implementation is possible.
    Geometry,
    /// Needs a 3D building model, projection, solid kernel or 3D view/render pipeline.
    ThreeD,
    /// Needs component/pattern libraries, code tables, external analysis modules,
    /// Office/WPS converters, project-level batch tooling or proprietary services.
    Library,
    /// Pure UI / settings / help; produces no drawing entities.
    Ui,
}

impl Bucket {
    pub fn code(self) -> &'static str {
        match self {
            Bucket::Forward => "F",
            Bucket::NativeReady => "N1",
            Bucket::NativeBlocked => "N2",
            Bucket::Geometry => "G",
            Bucket::ThreeD => "K",
            Bucket::Library => "L",
            Bucket::Ui => "U",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Bucket::Forward => "可转发（未接）",
            Bucket::NativeReady => "原生可做",
            Bucket::NativeBlocked => "原生待逆",
            Bucket::Geometry => "普通几何/文字可做",
            Bucket::ThreeD => "需三维/投影/实体内核",
            Bucket::Library => "需专有库/规范/外部模块",
            Bucket::Ui => "界面/配置/帮助",
        }
    }
}

pub struct Triage {
    pub alias: &'static str,
    pub bucket: Bucket,
    pub reason: &'static str,
}

pub const ROWS: &[Triage] = &[
    // 设置
    Triage { alias: "TPScale", bucket: Bucket::Ui, reason: "会话标注比例设置（改 Palpa 会话状态与默认字高，不生成图元）" },
    Triage { alias: "TCustomize", bucket: Bucket::Ui, reason: "工具条/界面自定义（对话框 5185 天正自定义、6100 定制天正工具条）" },
    // 轴网柱子
    Triage { alias: "TArcAxis", bucket: Bucket::Geometry, reason: "圆弧轴网：轴号圈+弧线+尺寸线普通图元生成（同第七版 TRectAxis，非原生轴网对象）" },
    Triage { alias: "TWall2Axis", bucket: Bucket::Geometry, reason: "从已解析 TCH_WALL 轴线自动提取轴网并画普通图元" },
    Triage { alias: "TMultAxisDim", bucket: Bucket::Geometry, reason: "给已有轴网补尺寸线与轴号文字（普通图元）" },
    Triage { alias: "TSingleAxisDim", bucket: Bucket::Geometry, reason: "单轴标注：一个轴号圈+文字（普通图元）" },
    Triage { alias: "TAddLabel", bucket: Bucket::Geometry, reason: "补画轴号圈/文字并接入现有轴号管理（同第七版轴号生成器）" },
    Triage { alias: "TInsAxis", bucket: Bucket::Geometry, reason: "插入新轴线图元并重排轴号文字" },
    Triage { alias: "TClipAxis", bucket: Bucket::Geometry, reason: "按边界修剪轴线普通图元（二维裁剪）" },
    Triage { alias: "TMergeAxis", bucket: Bucket::Geometry, reason: "合并两组轴网图元并重排轴号" },
    Triage { alias: "TAxisDote", bucket: Bucket::Geometry, reason: "把轴线图层/图元线型改为点划线（改线型属性）" },
    Triage { alias: "TMutiLabel", bucket: Bucket::Geometry, reason: "一轴多号：同一轴线生成多个轴号圈文字" },
    Triage { alias: "TChAxisNo", bucket: Bucket::Geometry, reason: "主轴号↔附轴号样式转换（文字/圈图元）" },
    Triage { alias: "TCornColu", bucket: Bucket::NativeReady, reason: "角柱：TCH_COLUMN 已闭合，可在墙转角克隆柱实例并写截面/转角" },
    Triage { alias: "TFortiColu", bucket: Bucket::NativeReady, reason: "构造柱：克隆 TCH_COLUMN 并写矩形截面与柱高（对话框 5034 构造柱参数）" },
    Triage { alias: "TPolyColu", bucket: Bucket::NativeReady, reason: "异形柱：TCH_COLUMN 的 o*_pt* 顶点轮廓已可缩放/旋转并原生写回" },
    Triage { alias: "TAlignColu", bucket: Bucket::NativeReady, reason: "柱齐墙边：按相邻 TCH_WALL 边线平移 TCH_COLUMN 插入点并写回" },
    Triage { alias: "TLabelMerge", bucket: Bucket::Geometry, reason: "轴号组合：多轴号合成组合标签（普通文字/圆圈排版）" },
    // 墙体
    Triage { alias: "TDivWall", bucket: Bucket::NativeReady, reason: "等分加墙：在 TCH_WALL 间等分克隆原生墙并切分轴线（墙 schema 已闭合）" },
    Triage { alias: "TPartwall", bucket: Bucket::NativeReady, reason: "墙体分段：选点把一条 TCH_WALL 拆成两条原生墙（克隆+改轴线/墙高）" },
    Triage { alias: "TSWall", bucket: Bucket::NativeReady, reason: "单线变墙：选直线折叠成 TCH_WALL 克隆并写左右宽/墙高" },
    Triage { alias: "TFixWall", bucket: Bucket::NativeReady, reason: "修墙角：对相邻原生墙轴线/面线做二维修剪再写回（算法中工作量）" },
    Triage { alias: "TAdjWallBase", bucket: Bucket::NativeReady, reason: "基线对齐：平移 TCH_WALL 使轴线对齐基线并写回坐标" },
    Triage { alias: "TAlignWall", bucket: Bucket::NativeReady, reason: "边线对齐：平移 TCH_WALL 使墙边线对齐指定线（改原生轴线）" },
    Triage { alias: "TExtThick", bucket: Bucket::NativeReady, reason: "改外墙厚：先识别/指定外墙，再写 v9 d190/d198 或原地拉伸面线" },
    Triage { alias: "TAddInsulate", bucket: Bucket::Geometry, reason: "墙柱保温：沿墙/柱外缘偏移生成保温层双线普通图元（无原生保温类）" },
    Triage { alias: "TChEWallHeight", bucket: Bucket::NativeReady, reason: "改外墙高：对识别出的外墙写 TCH_WALL 墙高（v9 d1a0 或 blob 0x3d）" },
    Triage { alias: "TShapeWall", bucket: Bucket::ThreeD, reason: "异型立面：墙面非矩形立面轮廓属三维墙面造型（TDbWallPatch）" },
    Triage { alias: "TDelWallShape", bucket: Bucket::ThreeD, reason: "矩形立面：清除墙面异型轮廓还原矩形，依赖 TDbWallPatch/三维墙面" },
    Triage { alias: "TUcsWall", bucket: Bucket::ThreeD, reason: "墙面 UCS：三维墙面局部坐标系（CADCraft 亦无 UCS 命令）" },
    Triage { alias: "TMarkWall", bucket: Bucket::Geometry, reason: "识别内外：按墙体连通/外轮廓判定外墙（二维图论算法，结果供改外墙厚/高用）" },
    Triage { alias: "TMarkIntWall", bucket: Bucket::NativeBlocked, reason: "指定内墙：内外墙标志位在 TCH_WALL v9/blob 中未定位并实证（不能乱写 flags180）" },
    Triage { alias: "TMarkExtWall", bucket: Bucket::NativeBlocked, reason: "指定外墙：同指定内墙，需先在 ARX/样本中证实内外墙标志位" },
    Triage { alias: "THLExtWall", bucket: Bucket::Geometry, reason: "加亮外墙：按分类结果临时高亮显示（视图层操作，不改对象）" },
    Triage { alias: "TAddPatch", bucket: Bucket::ThreeD, reason: "墙体造型：TDbWallPatch 三维墙面补丁对象" },
    Triage { alias: "TWallAlignroof", bucket: Bucket::ThreeD, reason: "墙齐屋顶：需三维屋顶求交并裁齐墙顶" },
    Triage { alias: "TAUpdPatch", bucket: Bucket::ThreeD, reason: "更新造型：重算 TDbWallPatch 三维补丁" },
    Triage { alias: "TWall2Curve", bucket: Bucket::NativeReady, reason: "平行生线：读 TCH_WALL 两侧宽偏移生成平行线普通图元" },
    Triage { alias: "TConvertCurtain", bucket: Bucket::NativeReady, reason: "幕墙转换：TCH_CURTAIN_WALL.v9 schema 已闭合，可克隆/重建为幕墙原生实例" },
    Triage { alias: "TChWallTerm", bucket: Bucket::NativeBlocked, reason: "墙端封口：墙端封口标志位在 blob/v9 中未定位（已证实字段仅轴线/转角/墙高）" },
    // 门窗
    Triage { alias: "TBanWin", bucket: Bucket::NativeBlocked, reason: "带形窗是独立原生类 TDbBandWin（schema 未闭合）；可退化为连续 TCH_OPENING 克隆并标注" },
    Triage { alias: "TGroupOpening", bucket: Bucket::NativeBlocked, reason: "组合门窗为原生 TDbGroupOpening（schema 未闭合），需先逆字段" },
    Triage { alias: "TCornerWin", bucket: Bucket::NativeBlocked, reason: "转角窗 TDbCornerWin（schema 未闭合）；可退化为两段相交窗几何" },
    Triage { alias: "TPolyHole", bucket: Bucket::NativeBlocked, reason: "异形洞：TCH_OPENING.v9 的 type-4 curves 子对象字段语义未实证" },
    Triage { alias: "TMirWinIO", bucket: Bucket::NativeReady, reason: "内外翻转：TCH_OPENING 已闭合，按墙法向翻转插入点/转角并写回" },
    Triage { alias: "TMirWinLR", bucket: Bucket::NativeReady, reason: "左右翻转：TCH_OPENING 已闭合，沿墙向翻转插入点/方向并写回" },
    Triage { alias: "TOpSlot", bucket: Bucket::NativeBlocked, reason: "门窗套为独立原生类 TDbOpeningSlot（schema 未闭合）" },
    Triage { alias: "TDoorLine", bucket: Bucket::NativeReady, reason: "门口线：TCH_OPENING.v9 的 field_items 已含门口线偏移距离，可写原生字段" },
    Triage { alias: "TResetLabPos", bucket: Bucket::NativeBlocked, reason: "编号复位：编号文字位置字段（s198/pt180）语义未实测" },
    Triage { alias: "TLabelFix", bucket: Bucket::NativeBlocked, reason: "编号后缀：v9 文本流编号字符串 s198 语义未实证，需样本对照" },
    Triage { alias: "TValidOp", bucket: Bucket::Geometry, reason: "门窗检查：遍历已解析 TCH_OPENING 校验宽/高/门槛/重叠并出表（只读，可立即做）" },
    Triage { alias: "TStatOp", bucket: Bucket::Geometry, reason: "门窗表：由 TCH_OPENING 实例宽/高/门槛/类型汇总生成普通线+文字表格" },
    Triage { alias: "TPrjOP", bucket: Bucket::Library, reason: "门窗总表：全工程多图纸汇总，依赖工程管理（多图纸项目数据库）" },
    Triage { alias: "TOpeningSlot", bucket: Bucket::NativeBlocked, reason: "加装饰套：与门窗套同属 TDbOpeningSlot 原生类（schema 未闭合）" },
    Triage { alias: "TExpWinFrame", bucket: Bucket::NativeBlocked, reason: "窗棂展开：窗棂为门窗子对象/原生参数展开，需逆向 TDbOpening 子结构" },
    Triage { alias: "TMapWinFrame", bucket: Bucket::NativeBlocked, reason: "窗棂映射：同窗棂展开，依赖未闭合的门窗子结构" },
    Triage { alias: "TOpTem", bucket: Bucket::Library, reason: "门窗原型：常用门窗库管理（外部门窗库/对话框 40250）" },
    Triage { alias: "TWin2Lib", bucket: Bucket::Library, reason: "门窗入库：写入外部门窗构件库" },
    Triage { alias: "TSetWinLab", bucket: Bucket::Ui, reason: "编号设置：门窗编号格式/规则（会话配置，不生成图元）" },
    Triage { alias: "TWDRegul", bucket: Bucket::NativeBlocked, reason: "门窗归整：归整编号/位置（对话框 5209），依赖编号字符串与位置字段语义（未实证）" },
    Triage { alias: "TFillOpening", bucket: Bucket::NativeReady, reason: "门窗填墙：删除/填实 TCH_OPENING 处墙体（删原生实例+面线修补）" },
    Triage { alias: "TMirWinText", bucket: Bucket::NativeBlocked, reason: "编号翻转：编号文字侧别翻转，依赖 s198/pt180 字段语义（未实证）" },
    Triage { alias: "TOpeningLib", bucket: Bucket::Library, reason: "门窗库：门窗构件库浏览器（外部库文件）" },
    // 房间屋顶
    Triage { alias: "TShareArea", bucket: Bucket::NativeReady, reason: "公摊面积：TCH_SPACE.v9 房间编号/名称/面积已闭合，可分摊并写回原生字段" },
    Triage { alias: "TSortSpace", bucket: Bucket::NativeReady, reason: "房间排序：按面积/编号重排并写 TCH_SPACE 的 s150 编号" },
    Triage { alias: "TProjectArea", bucket: Bucket::Geometry, reason: "住宅面积：读 TCH_SPACE 汇总套内/公摊出普通线+文字表（对话框 5195）" },
    Triage { alias: "TKickBoard", bucket: Bucket::Geometry, reason: "加踢脚线：沿 TCH_SPACE 边界多边形内偏移生成踢脚线图元" },
    Triage { alias: "TSan", bucket: Bucket::Library, reason: "布置洁具：卫生间洁具图块库构件+布置规则（外部图库）" },
    Triage { alias: "TApart", bucket: Bucket::Geometry, reason: "布置隔断：按房间内隔断布置生成隔断双线/图元（普通几何）" },
    Triage { alias: "TClap", bucket: Bucket::Geometry, reason: "布置隔板：搁板/隔板布置生成普通图元" },
    Triage { alias: "TRoflna", bucket: Bucket::Geometry, reason: "搜屋顶线：从外墙轮廓搜索闭合屋顶边线（二维轮廓算法）" },
    Triage { alias: "TSlopeRoof", bucket: Bucket::ThreeD, reason: "任意坡顶：三维屋顶对象 TDbSlopeRoof（对话框 151）" },
    Triage { alias: "TDualSlopeRoof", bucket: Bucket::ThreeD, reason: "人字坡顶：三维屋顶 TDbDualSlopeRoof（对话框 5105）" },
    Triage { alias: "TRectRoof", bucket: Bucket::ThreeD, reason: "矩形屋顶：三维屋顶对象（TDbMountRoof 等）" },
    Triage { alias: "TCuspRoof", bucket: Bucket::ThreeD, reason: "攒尖屋顶：三维屋顶 TDbCuspRoof（对话框 5107）" },
    Triage { alias: "TDormer", bucket: Bucket::ThreeD, reason: "加老虎窗：三维屋顶构件 TDbDormer" },
    Triage { alias: "TStrm", bucket: Bucket::Geometry, reason: "加雨水管：沿建筑/屋顶轮廓放置雨水管普通图元" },
    Triage { alias: "TRoofOutLet", bucket: Bucket::Geometry, reason: "屋面排水：屋面分水线/坡向箭头普通图元（对话框 40395）" },
    Triage { alias: "TDevideRoom", bucket: Bucket::NativeReady, reason: "房间分格：拆分并改写 TCH_SPACE 边界多边形 poly1b0 写回原生对象" },
    // 楼梯其他
    Triage { alias: "TLStair", bucket: Bucket::NativeReady, reason: "直线梯段：TCH_LINESTAIR schema 已闭合（ARX 已验证），可克隆/原生写回" },
    Triage { alias: "TAStair", bucket: Bucket::Geometry, reason: "圆弧梯段：扇形踏步平面几何普通图元（TDbArcStair schema 未闭合）" },
    Triage { alias: "TCStair", bucket: Bucket::Geometry, reason: "任意梯段：任意折线梯段平面几何普通图元（对话框 5015）" },
    Triage { alias: "THandRail", bucket: Bucket::NativeReady, reason: "添加扶手：TCH_HANDRAIL schema 已闭合，沿梯段/平台生成原生扶手或几何" },
    Triage { alias: "TLinkHand", bucket: Bucket::Geometry, reason: "连接扶手：扶手线段延长求交连接（普通几何）" },
    Triage { alias: "TMultiStair", bucket: Bucket::Geometry, reason: "多跑楼梯：多段梯段+平台平面几何普通图元（非原生 TDbMultiStair）" },
    Triage { alias: "TElevator", bucket: Bucket::Geometry, reason: "电梯：井道/轿厢平面图元（矩形+线+文字符号）" },
    Triage { alias: "tdrawautostair", bucket: Bucket::Geometry, reason: "自动扶梯：平面符号生成（对话框 5145，普通图元）" },
    Triage { alias: "TDrawParallelStair", bucket: Bucket::Geometry, reason: "双分平行楼梯：平面几何普通图元（TDbParallelStair 未闭合）" },
    Triage { alias: "TDrawCornerStair", bucket: Bucket::Geometry, reason: "双分转角楼梯：平面几何普通图元（TDbCornerStair 未闭合）" },
    Triage { alias: "TDrawDoubleMulStair", bucket: Bucket::Geometry, reason: "双分三跑楼梯：平面几何普通图元（TDbDoubleMulStair 未闭合）" },
    Triage { alias: "TDrawScissorsStair", bucket: Bucket::Geometry, reason: "交叉楼梯：平面几何普通图元（TDbScissorsStair 未闭合）" },
    Triage { alias: "TDrawCrossStair", bucket: Bucket::Geometry, reason: "剪刀楼梯：平面几何普通图元（TDbCrossStair 未闭合）" },
    Triage { alias: "TDrawTriangleStair", bucket: Bucket::Geometry, reason: "三角楼梯：平面几何普通图元（TDbTriangleStair 未闭合）" },
    Triage { alias: "TBalcony", bucket: Bucket::Geometry, reason: "阳台：栏板+地面平面几何普通图元（对话框 5011/5117）" },
    Triage { alias: "TStep", bucket: Bucket::Geometry, reason: "台阶：踏步线平面几何普通图元（对话框 5009/5116）" },
    Triage { alias: "TAscent", bucket: Bucket::Geometry, reason: "坡道：坡道平面图元（对话框 5017/5120）" },
    Triage { alias: "TOutlna", bucket: Bucket::Geometry, reason: "散水：沿建筑外轮廓偏移生成散水线普通图元（对话框 5091）" },
    Triage { alias: "TStepStoneSwitch", bucket: Bucket::NativeBlocked, reason: "踏步切换：原生楼梯开关字段 u1a0/u1a1/u1a2 语义未实证（不知哪个是踏步）" },
    Triage { alias: "TRailingSwitch", bucket: Bucket::NativeBlocked, reason: "栏板切换：原生楼梯栏杆/栏板开关字段未实证" },
    // 立面
    Triage { alias: "TBudElev", bucket: Bucket::ThreeD, reason: "建筑立面：从三维建筑模型正投影生成立面，需墙/门窗/屋顶三维数据" },
    Triage { alias: "TObjElev", bucket: Bucket::ThreeD, reason: "构件立面：三维构件正投影" },
    Triage { alias: "TEWinLib", bucket: Bucket::Library, reason: "立面门窗：门窗立面样式库+立面投影放置（外部图库）" },
    Triage { alias: "elwct", bucket: Bucket::Library, reason: "立面窗套：立面窗套样式库（依赖立面对象/图库）" },
    Triage { alias: "TEBalLib", bucket: Bucket::Library, reason: "立面阳台：阳台立面样式库（TDbBalcony/图库）" },
    Triage { alias: "tlmroof", bucket: Bucket::ThreeD, reason: "立面屋顶：由三维屋顶投影生成" },
    Triage { alias: "TEStrm", bucket: Bucket::ThreeD, reason: "雨水管线（立面）：由三维模型/立面投影生成" },
    Triage { alias: "TElevOutline", bucket: Bucket::ThreeD, reason: "立面轮廓：三维模型正投影轮廓" },
    Triage { alias: "Tclip", bucket: Bucket::Geometry, reason: "图形裁剪：二维图元按闭合边界裁剪（求交+拆分/多边形裁剪算法，非原生）" },
    // 剖面
    Triage { alias: "TBudSect", bucket: Bucket::ThreeD, reason: "建筑剖面：从三维建筑模型剖切投影生成（TDbSection 等）" },
    Triage { alias: "TObjSect", bucket: Bucket::ThreeD, reason: "构件剖面：三维构件剖切投影" },
    Triage { alias: "sdwall", bucket: Bucket::Geometry, reason: "画剖面墙：剖面墙双线+填充普通图元" },
    Triage { alias: "sdfloor", bucket: Bucket::Geometry, reason: "双线楼板：剖面楼板双线+填充普通图元" },
    Triage { alias: "sfloor1", bucket: Bucket::Geometry, reason: "预制楼板：楼板分块剖面图元（普通几何）" },
    Triage { alias: "sbeam", bucket: Bucket::Geometry, reason: "加剖断梁：剖断梁剖面图元（普通几何）" },
    Triage { alias: "TSectWin", bucket: Bucket::Geometry, reason: "剖面门窗：剖面门窗图例图元（普通线+填充；样式对话框 5056）" },
    Triage { alias: "MCGL", bucket: Bucket::Geometry, reason: "门窗过梁：过梁剖面矩形图元" },
    Triage { alias: "sroof", bucket: Bucket::Geometry, reason: "剖面檐口：檐口剖面线条图元" },
    Triage { alias: "TSectStair", bucket: Bucket::Geometry, reason: "参数楼梯（剖面）：踏步/梯段剖面几何生成（普通图元）" },
    Triage { alias: "rltplib", bucket: Bucket::Geometry, reason: "参数栏杆：栏杆剖面/立面图元生成（普通线）" },
    Triage { alias: "handrail", bucket: Bucket::Geometry, reason: "楼梯栏杆：栏杆剖面图元生成（普通几何）" },
    Triage { alias: "handrail1", bucket: Bucket::Geometry, reason: "楼梯拦板：栏板剖面图元生成（普通几何）" },
    Triage { alias: "TConnectHandRail", bucket: Bucket::Geometry, reason: "扶手接头：扶手接头线段求交修整（普通几何）" },
    Triage { alias: "sltoplc2", bucket: Bucket::Geometry, reason: "居中加粗：改剖面中心线线宽（普通属性）" },
    Triage { alias: "sltopli2", bucket: Bucket::Geometry, reason: "向内加粗：加粗剖面线（偏移/线宽，普通图元）" },
    Triage { alias: "pltosl", bucket: Bucket::Geometry, reason: "取消加粗：恢复原线宽（普通属性）" },
    // 文字表格
    Triage { alias: "TTextAdjust", bucket: Bucket::Geometry, reason: "转角自纠：按文字夹角修正 TCH_TEXT/普通 TEXT 转角与对齐（普通属性）" },
    Triage { alias: "TTextConv", bucket: Bucket::Geometry, reason: "文字转化：TEXT/MTEXT/TCH_TEXT 间转换（普通文字读写）" },
    Triage { alias: "TTextMerge", bucket: Bucket::Geometry, reason: "文字合并：多行单行文字合并为一个多行文字（普通文字）" },
    Triage { alias: "TSplitSheet", bucket: Bucket::Forward, reason: "转发 CADCraft TABLE 的 table.break（交互选表格后按高度拆分；仅对 CADCraft 原生 TABLE 生效，天正原生表格对象不适用）" },
    Triage { alias: "TMergeSheet", bucket: Bucket::NativeBlocked, reason: "合并表格：天正表格为原生 TDbSheet（schema 未闭合）；CADCraft 无整表合并命令" },
    Triage { alias: "TBIG5_GB", bucket: Bucket::Geometry, reason: "繁简转换：按内置简繁映射表替换文字（普通文字）" },
    Triage { alias: "TEqualTextHeight", bucket: Bucket::Geometry, reason: "统一字高：批量设 TEXT/MTEXT/TCH_TEXT 字高（普通文字属性；对话框 9013）" },
    Triage { alias: "TWordLib", bucket: Bucket::Library, reason: "专业词库：外部词库文件 usr_vocable.txt 管理" },
    Triage { alias: "TTextAddFrame", bucket: Bucket::Geometry, reason: "文字加框：按文字外接框生成矩形/多段线图元" },
    Triage { alias: "TTextExchange", bucket: Bucket::Geometry, reason: "文字互换：两处文字内容互换（普通文字读写）" },
    Triage { alias: "TTextChangeAlign", bucket: Bucket::Geometry, reason: "调字基点：调整文字对齐基点/插入点（普通属性）" },
    Triage { alias: "TTextCut", bucket: Bucket::Geometry, reason: "文字打断：在指定点把单行文字拆成两段（普通文字）" },
    Triage { alias: "TCurveText", bucket: Bucket::Geometry, reason: "曲线文字：沿弧线逐字旋转排布单行文字（普通文字图元）" },
    Triage { alias: "TDriftLabel", bucket: Bucket::Geometry, reason: "轴号示意：轴号示意符号（普通圆+文字图元）" },
    Triage { alias: "TTextAtrExc", bucket: Bucket::Geometry, reason: "属字转换：块属性↔文字互转（普通图元/属性读写）" },
    Triage { alias: "TTextraText", bucket: Bucket::Geometry, reason: "文字提取：提取图中文字到列表/剪贴板（只读遍历）" },
    Triage { alias: "Sheet2Word", bucket: Bucket::Library, reason: "转出 Word：需生成 .docx 排版文档（外部格式）" },
    Triage { alias: "Word2Sheet", bucket: Bucket::Library, reason: "读入 Word：需解析 .docx 并转表格（外部格式）" },
    Triage { alias: "Sheet2Excel", bucket: Bucket::Library, reason: "转出 Excel：需生成 .xlsx 表格（外部格式）" },
    Triage { alias: "Excel2Sheet", bucket: Bucket::Library, reason: "读入 Excel：需解析 .xlsx 数据（外部格式）" },
    Triage { alias: "Sheet2WPS", bucket: Bucket::Library, reason: "转出 WPS：需 WPS 文档格式兼容（外部格式）" },
    Triage { alias: "WPS2Sheet", bucket: Bucket::Library, reason: "读入 WPS：需解析 WPS 表格（外部格式）" },
    // 尺寸标注
    Triage { alias: "TResetDimT", bucket: Bucket::NativeReady, reason: "文字复值：把 TCH_DIMENSION2 的标注文字恢复为实测值（v9 含实测值/文字表/标志）" },
    Triage { alias: "TDimTrimExt", bucket: Bucket::NativeReady, reason: "裁剪延伸：改 TCH_DIMENSION2 标注界线与段端点（几何列表已闭合，算法中工作量）" },
    Triage { alias: "TDimDel", bucket: Bucket::NativeReady, reason: "取消尺寸：从连续 TCH_DIMENSION2 删去一段并重排原生数据" },
    Triage { alias: "TMergeDim", bucket: Bucket::NativeReady, reason: "连接尺寸：两段共线 TCH_DIMENSION2 合并为一段（写原生几何/标志）" },
    Triage { alias: "TConbineDim", bucket: Bucket::NativeReady, reason: "合并区间：合并 TCH_DIMENSION2 区间并写回原生记录" },
    Triage { alias: "TDimDivide", bucket: Bucket::NativeReady, reason: "拆分区间：把一段 TCH_DIMENSION2 拆成两段并写回" },
    Triage { alias: "TAverageDim", bucket: Bucket::NativeReady, reason: "等分区间：按等分点重写 TCH_DIMENSION2 区间数据" },
    Triage { alias: "TDimTog", bucket: Bucket::NativeReady, reason: "切换角标：翻转 TCH_DIMENSION2 角标/标志位（u1f8 标志字）" },
    Triage { alias: "TConvDim", bucket: Bucket::NativeReady, reason: "尺寸转化：读 TCH_DIMENSION2 实测值/关联点生成普通 CAD 标注或分解图元" },
    Triage { alias: "TDimAdjust", bucket: Bucket::NativeReady, reason: "尺寸自调：按标注对象间距重排 TCH_DIMENSION2 位置（写原生字段）" },
    Triage { alias: "TOuterDimTOuterDim", bucket: Bucket::NativeReady, reason: "外包尺寸：在 TCH_DIMENSION2 外侧生成/改写外包标注原生数据" },
    Triage { alias: "TDivideDim", bucket: Bucket::NativeReady, reason: "等式标注：写 TCH_DIMENSION2 的文字表（list200）为等式文本" },
    Triage { alias: "TMirDim", bucket: Bucket::NativeReady, reason: "标注翻转：镜像 TCH_DIMENSION2 的几何/文字方向并写回" },
    Triage { alias: "TDimLoc", bucket: Bucket::NativeReady, reason: "定位标注：TCH_DIMENSION2 关联点列表 list1b0 与文字表已闭合（定位样式设置另有 ini 文件）" },
    Triage { alias: "TMergemovedim", bucket: Bucket::NativeReady, reason: "合并标注：合并相邻 TCH_DIMENSION2 并写回原生数据" },
    // 符号标注
    Triage { alias: "wordcoord", bucket: Bucket::Geometry, reason: "设坐标系：设置本图坐标基准/原点方向（会话状态，类比轻量 UCS；CADCraft 无 UCS 命令）" },
    Triage { alias: "TCheckCoord", bucket: Bucket::Geometry, reason: "坐标检查：按设定坐标系校验坐标标注值并标错（文字解析+坐标计算）" },
    Triage { alias: "TSECTINDEX", bucket: Bucket::Geometry, reason: "剖切索引：剖切号+索引号组合符号（普通图元，同第七版符号生成器）" },
    Triage { alias: "TIndexDim", bucket: Bucket::Geometry, reason: "索引图名：索引圈+图名文字（普通图元，同第七版 TIndexPointer）" },
    Triage { alias: "TComposing", bucket: Bucket::NativeBlocked, reason: "作法标注：原生 TDbSymbComposing 对象（schema 未闭合）；可用普通引线+文字近似" },
    Triage { alias: "TAddLeaderPt", bucket: Bucket::NativeBlocked, reason: "加引注点：多引线/引注为原生 TDbSymbMultiLeader（schema 未闭合）" },
    Triage { alias: "TDelLeaderPt", bucket: Bucket::NativeBlocked, reason: "删引注点：同 TDbSymbMultiLeader（schema 未闭合）" },
    // 图层控制
    Triage { alias: "TFreezeOtherLayer", bucket: Bucket::Geometry, reason: "冻结其它：冻结除选中对象所在层外所有层（复用已有图层标志读写，改 Drawing+cad_doc）" },
    Triage { alias: "TLockOtherLayer", bucket: Bucket::Geometry, reason: "锁定其它：锁定除选中对象所在层外所有层（复用已有图层标志读写）" },
    Triage { alias: "TLayerConvert", bucket: Bucket::Library, reason: "图层转换：天正图层标准映射（对话框 5097/5096，需图层标准配置库）" },
    // 工具
    Triage { alias: "TGroupFloor", bucket: Bucket::ThreeD, reason: "三维组合：多楼层三维模型组合（依赖工程管理与三维模型；对话框 173 楼层组合）" },
    Triage { alias: "TMaxVport", bucket: Bucket::Geometry, reason: "视口放大：放大当前布局视口显示（视图/视口操作，非原生对象）" },
    Triage { alias: "TResVport", bucket: Bucket::Geometry, reason: "视口恢复：恢复上一视口显示" },
    Triage { alias: "TSaveView", bucket: Bucket::Forward, reason: "转发 Named Views：VIEW 保存命名视图（含可选图层快照）" },
    Triage { alias: "TUcsElev", bucket: Bucket::ThreeD, reason: "设置立面：立面观察方向/立面坐标系（三维）" },
    Triage { alias: "TCamLocator", bucket: Bucket::ThreeD, reason: "定位观察：相机定位观察（三维视图）" },
    Triage { alias: "GJKW", bucket: Bucket::Library, reason: "构件库：天正构件库浏览器（外部库资源）" },
    Triage { alias: "InsertGJK", bucket: Bucket::Library, reason: "构件入库：写入外部构件库" },
    Triage { alias: "TCamera", bucket: Bucket::ThreeD, reason: "相机透视：透视图/Live 相机（对话框 5019 编辑照相机）" },
    Triage { alias: "TFixView", bucket: Bucket::ThreeD, reason: "视图固定：固定三维观察视图状态（三维）" },
    Triage { alias: "TVrCamera", bucket: Bucket::ThreeD, reason: "虚拟漫游：三维虚拟漫游" },
    Triage { alias: "TPathVideo", bucket: Bucket::ThreeD, reason: "环绕动画：三维环绕漫游视频输出（对话框 5029）" },
    Triage { alias: "TWalkVideo", bucket: Bucket::ThreeD, reason: "穿梭动画：三维穿梭漫游视频输出（对话框 5045）" },
    Triage { alias: "TMkHide", bucket: Bucket::Forward, reason: "转发 HIDEOBJECTS（隐藏所选对象，本会话生效）" },
    Triage { alias: "TLocVis", bucket: Bucket::Forward, reason: "转发 ISOLATEOBJECTS（只显示所选对象，本会话生效）" },
    Triage { alias: "TUnHide", bucket: Bucket::Forward, reason: "转发 UNISOLATEOBJECTS（恢复被隐藏/隔离的对象）" },
    Triage { alias: "TSelObj", bucket: Bucket::Geometry, reason: "对象选择：按 Palpa 对象类型/图层/特性筛选已有 TchObject 列表（CADCraft QSELECT 无交互命令行）" },
    Triage { alias: "TInplaceEdit", bucket: Bucket::Geometry, reason: "在位编辑：编辑块参照内图元（CADCraft 无块编辑器，需自实现块内编辑，工作量 L；对话框 5102）" },
    Triage { alias: "FillImage", bucket: Bucket::Geometry, reason: "图片填充：把图片读入并作为填充/贴图放入闭合区域（需图像读写与渲染，工作量 L）" },
    Triage { alias: "TMaterial", bucket: Bucket::ThreeD, reason: "材质附着：三维材质（TDb 材质/渲染）" },
    Triage { alias: "TMatMan", bucket: Bucket::ThreeD, reason: "材质管理：三维材质库管理" },
    Triage { alias: "TQuickRender", bucket: Bucket::ThreeD, reason: "简单渲染：三维渲染出图" },
    Triage { alias: "TPolyBool", bucket: Bucket::ThreeD, reason: "布尔运算：三维实体布尔（CADCraft 仅二维 region 布尔，不等价）" },
    Triage { alias: "tlinebk", bucket: Bucket::Geometry, reason: "交点打断：在交点处打断直线/多段线（二维求交算法，非原生）" },
    Triage { alias: "TChDash", bucket: Bucket::Geometry, reason: "虚实变换：切换选定图元线型（实线/虚线，改图元线型属性）" },
    Triage { alias: "ALXLEFT", bucket: Bucket::Geometry, reason: "水平齐左：按外接框把选中对象左对齐（二维平移）" },
    Triage { alias: "ALXRIGHT", bucket: Bucket::Geometry, reason: "水平齐右：按外接框右对齐（二维平移）" },
    Triage { alias: "ALXMID", bucket: Bucket::Geometry, reason: "水平齐中：按外接框水平居中对齐（二维平移）" },
    Triage { alias: "ALYTOP", bucket: Bucket::Geometry, reason: "垂直齐顶：按外接框顶对齐（二维平移）" },
    Triage { alias: "ALYBOTTOM", bucket: Bucket::Geometry, reason: "垂直齐底：按外接框底对齐（二维平移）" },
    Triage { alias: "ALYMID", bucket: Bucket::Geometry, reason: "垂直齐中：按外接框垂直居中对齐（二维平移）" },
    Triage { alias: "HoriDistribution", bucket: Bucket::Geometry, reason: "水平间距：按外接框水平等间距分布（二维平移）" },
    Triage { alias: "VertDistribution", bucket: Bucket::Geometry, reason: "垂直间距：按外接框垂直等间距分布（二维平移）" },
    Triage { alias: "ParallelEnt", bucket: Bucket::Forward, reason: "转发 OFFSET（通过点模式：选直线→T/Through→指定通过点，画已知直线的平行线）" },
    Triage { alias: "TModElev", bucket: Bucket::Forward, reason: "转发 FLATTEN（Z 归零、三维多段线转二维多段线）" },
    Triage { alias: "TSeOutline", bucket: Bucket::Geometry, reason: "搜索轮廓：由所选闭合图元搜索外轮廓生成多段线（二维轮廓算法；CADCraft BOUNDARY 为内点拾取，语义不同）" },
    Triage { alias: "TCutDrawing", bucket: Bucket::Geometry, reason: "图形切割：沿切割线拆分/裁剪图元（二维几何切割）" },
    // 图块图案
    Triage { alias: "tkw", bucket: Bucket::Library, reason: "通用图库：图块库浏览器/外部图块资源" },
    Triage { alias: "TSlb", bucket: Bucket::Library, reason: "幻灯管理：幻灯片(.sld)库管理与预览" },
    Triage { alias: "TRepIns", bucket: Bucket::Geometry, reason: "图块替换：按名称替换块参照（读写块表/INSERT，普通块操作）" },
    Triage { alias: "TChMvBlock", bucket: Bucket::Geometry, reason: "取二维块：把选中图元定义为普通块参照" },
    Triage { alias: "TBlkConv", bucket: Bucket::NativeReady, reason: "图块转化：TCH_BLOCK_INSERT schema 已闭合，可在普通块与原生图块间转换（对话框 5278）" },
    Triage { alias: "TBlkMask1", bucket: Bucket::Geometry, reason: "矩形屏蔽：用矩形遮罩/WIPEOUT 屏蔽块后背景（普通几何遮罩）" },
    Triage { alias: "TBlkMask2", bucket: Bucket::Geometry, reason: "精确屏蔽：按块内轮廓生成精确遮罩多段线/WIPEOUT" },
    Triage { alias: "TBlkUnMask", bucket: Bucket::Geometry, reason: "取消屏蔽：删除块关联遮罩图元" },
    Triage { alias: "THatchAddHole", bucket: Bucket::Geometry, reason: "图案加洞：向填充图案加入内孔边界（读写 HATCH 边界环）" },
    Triage { alias: "THatchDelHole", bucket: Bucket::Geometry, reason: "图案减洞：移除填充图案内孔边界环" },
    Triage { alias: "XCLIP", bucket: Bucket::Geometry, reason: "参照裁剪：外部参照/块参照裁剪边界（CADCraft 无 XCLIP，仅 VPCLIP 视口裁剪；需自实现裁剪边界）" },
    Triage { alias: "TAW", bucket: Bucket::Library, reason: "图案管理：填充图案库管理/自定义 .pat（外部图案库）" },
    Triage { alias: "TCellInsertBlock", bucket: Bucket::NativeBlocked, reason: "单元插图：天正表格 TDbSheet 单元格插图（schema 未闭合）" },
    Triage { alias: "TCellEdit", bucket: Bucket::NativeBlocked, reason: "单元编辑：天正表格 TDbSheet 单元格编辑（schema 未闭合）" },
    Triage { alias: "TCopyAndPlus", bucket: Bucket::NativeBlocked, reason: "单元递增：天正表格 TDbSheet 递增值（schema 未闭合）" },
    Triage { alias: "TSumCellDigit", bucket: Bucket::NativeBlocked, reason: "单元累加：天正表格 TDbSheet 数值累加（schema 未闭合）" },
    Triage { alias: "TCellMerge", bucket: Bucket::NativeBlocked, reason: "单元合并：天正表格 TDbSheet 合并（schema 未闭合；CADCraft table.merge 无交互命令行且只认 CADCraft TABLE）" },
    Triage { alias: "TDelMerge", bucket: Bucket::NativeBlocked, reason: "撤销合并：天正表格 TDbSheet 撤销合并（schema 未闭合）" },
    Triage { alias: "TLinePattern", bucket: Bucket::Geometry, reason: "线图案：沿路径重复排列线型图案图元（2D 参数化生成；对话框 5032）" },
    Triage { alias: "tblockdim", bucket: Bucket::Geometry, reason: "图块标注：对图块参照自动标注尺寸/编号（普通图元）" },
    Triage { alias: "TBlkBasePt", bucket: Bucket::Geometry, reason: "改块基点：修改块定义基点并平移块内图元（块表操作；CADCraft BASE 是图纸基点，不等价）" },
    Triage { alias: "TEntOrderInBlk", bucket: Bucket::Geometry, reason: "块内次序：调整块定义内图元绘制次序（改块内句柄顺序，普通块表操作）" },
    // 建筑防火
    Triage { alias: "TFireZoneSetting", bucket: Bucket::Library, reason: "标注设置：防火分区标注/规范限值配置（TDbFireZone）" },
    Triage { alias: "TFireZoneCreate", bucket: Bucket::Library, reason: "分区创建：防火分区对象+规范限值（对话框 7034/40237）" },
    Triage { alias: "TFireZoneUpdata", bucket: Bucket::Library, reason: "面积修正：按消防规范限值修正防火分区面积（对话框 40236）" },
    Triage { alias: "TLocalSpray", bucket: Bucket::Library, reason: "局部喷淋：局部喷淋设置（规范/消防图元，对话框 7004）" },
    Triage { alias: "TAddHole", bucket: Bucket::NativeBlocked, reason: "楼板洞口：结构专业对象 TDbStruSlabHole/TDbStruHole（schema 未闭合）" },
    Triage { alias: "TEvacuationExit", bucket: Bucket::Library, reason: "疏散出口：疏散出口对象+规范判定（TDbEvacuationPath，对话框 40221）" },
    Triage { alias: "TSpaceEvacuatepath", bucket: Bucket::Library, reason: "房间路径：房间疏散路径分析（TDbEvacuationPath，对话框 40271）" },
    Triage { alias: "TWalkWayEvacuatepath", bucket: Bucket::Library, reason: "走道路径：走道疏散路径分析（TDbEvacuationPath，对话框 40272）" },
    // 场地布置
    Triage { alias: "TConvertReliefmap", bucket: Bucket::Geometry, reason: "转地形图：由离散高程点/等高线生成地形图图元（读图元+二维生成，工作量 L）" },
    Triage { alias: "DrawRedLine", bucket: Bucket::Geometry, reason: "场地红线：绘制闭合红线多段线/填充（普通图元）" },
    Triage { alias: "TRoad", bucket: Bucket::Geometry, reason: "道路绘制：由道路中心线生成边线/交叉圆角（2D 参数化几何）" },
    Triage { alias: "filroad", bucket: Bucket::Geometry, reason: "道路圆角：交叉口边线圆角（2D 几何圆角）" },
    Triage { alias: "TRoadElev", bucket: Bucket::Geometry, reason: "道路标高：沿道路放置标高符号（复用已实现之标高标准符号）" },
    Triage { alias: "TRoadGrade", bucket: Bucket::Geometry, reason: "道路坡度：坡度箭头+百分比文字（普通图元）" },
    Triage { alias: "TArcRadDim", bucket: Bucket::Geometry, reason: "道路半径：圆弧半径标注（普通标注/文字）" },
    Triage { alias: "TRoadWideDim", bucket: Bucket::Geometry, reason: "路宽标注：道路宽度标注（普通标注/文字）" },
    Triage { alias: "TUndergroundRamp", bucket: Bucket::Geometry, reason: "地下坡道：坡道平面图元+标高（普通几何）" },
    Triage { alias: "TParkingSpace", bucket: Bucket::Geometry, reason: "车位布置：沿路径/区域布置车位矩形（普通图元）" },
    Triage { alias: "TParkingStatistic", bucket: Bucket::Geometry, reason: "车位统计：统计车位数量/面积并出表（读图元）" },
    Triage { alias: "TParkingDelete", bucket: Bucket::Geometry, reason: "删除车位：删除车位图元" },
    Triage { alias: "TMultTree", bucket: Bucket::Geometry, reason: "成片布树：按区域/行列布置树木符号（内建简单树符号，普通图元）" },
    Triage { alias: "TSingleTree", bucket: Bucket::Geometry, reason: "任意布树：单株树木符号放置（普通图元）" },
    Triage { alias: "tlandscape", bucket: Bucket::Geometry, reason: "绘景观路：景观路径图元绘制（普通几何）" },
    Triage { alias: "tzele", bucket: Bucket::Geometry, reason: "总图标高：总图标高符号（复用已实现之标高符号生成器）" },
    Triage { alias: "TCOORDGRID", bucket: Bucket::Geometry, reason: "坐标网格：绘制带坐标文字的网格（普通线+文字）" },
    Triage { alias: "TWINDROSE", bucket: Bucket::Geometry, reason: "风玫瑰：按风频数据绘制极坐标风玫瑰（折线+文字，普通图元）" },
    Triage { alias: "TLayoutLegend", bucket: Bucket::Geometry, reason: "总平图例：生成总平面图例表（内建基础图例，线+文字）" },
    Triage { alias: "TBuildOutLine", bucket: Bucket::Geometry, reason: "建筑轮廓：从外墙/房间边界提取建筑外轮廓多段线（对话框 40209）" },
    Triage { alias: "TRedLineBack", bucket: Bucket::Geometry, reason: "红线退让：对红线做等距偏移退让（偏移算法）" },
    Triage { alias: "TParkingNumber", bucket: Bucket::Geometry, reason: "车位编号：给车位图元写编号文字" },
    Triage { alias: "TTreeNameLable", bucket: Bucket::Geometry, reason: "树名标注：树木图元引线+名称文字" },
    Triage { alias: "TTreeCount", bucket: Bucket::Geometry, reason: "树木统计：统计树木图块数量/规格出表" },
    Triage { alias: "TCoordSheet", bucket: Bucket::Geometry, reason: "生坐标表：按点生成坐标表（线+文字表格）" },
    Triage { alias: "THatchArea", bucket: Bucket::Geometry, reason: "填充面积：读取填充边界计算面积（HATCH 边界 shoelace，已有算法）" },
    // 三维建模
    Triage { alias: "TSlab", bucket: Bucket::ThreeD, reason: "平板：三维楼板实体（TCH_SLAB schema 虽闭合，但三维实体显示/布尔需内核）" },
    Triage { alias: "TVertSlab", bucket: Bucket::ThreeD, reason: "竖板：三维竖向板实体（对话框 249 线面加厚）" },
    Triage { alias: "TCurveMesh", bucket: Bucket::ThreeD, reason: "路径曲面：三维曲面网格生成（对话框 5036/5046）" },
    Triage { alias: "TPolyMesh", bucket: Bucket::ThreeD, reason: "变截面体：三维放样/变截面网格" },
    Triage { alias: "TSlope", bucket: Bucket::ThreeD, reason: "等高建模：按等高线生成三维地形/曲面" },
    Triage { alias: "TRailLib", bucket: Bucket::ThreeD, reason: "栏杆库：三维栏杆库/截面库" },
    Triage { alias: "TRail", bucket: Bucket::ThreeD, reason: "路径排列：沿三维路径排列构件" },
    Triage { alias: "TNetShelf", bucket: Bucket::ThreeD, reason: "三维网架：网架三维建模" },
    Triage { alias: "TLine2Face", bucket: Bucket::ThreeD, reason: "线转面：二维/三维线生成三维面片" },
    Triage { alias: "TSol2Face", bucket: Bucket::ThreeD, reason: "实体转面：三维实体抽面（TDbPolyMesh2）" },
    Triage { alias: "TMergeFace", bucket: Bucket::ThreeD, reason: "面片合成：三维面片合并" },
    Triage { alias: "THideEdge", bucket: Bucket::ThreeD, reason: "隐去边线：三维消隐显示" },
    Triage { alias: "TClip3D", bucket: Bucket::ThreeD, reason: "三维切割：三维实体裁切" },
    Triage { alias: "TCurve2Face", bucket: Bucket::ThreeD, reason: "厚线变面：带厚度线生成三维面" },
    Triage { alias: "TSF3D", bucket: Bucket::ThreeD, reason: "线面加厚：三维线/面加厚成实体" },
    Triage { alias: "TSolBox", bucket: Bucket::ThreeD, reason: "基本形体：三维长方体/圆柱等基本体建模" },
    Triage { alias: "TSolExtrude", bucket: Bucket::ThreeD, reason: "截面拉伸：二维截面拉伸成三维实体" },
    Triage { alias: "TSolRevolve", bucket: Bucket::ThreeD, reason: "截面旋转：二维截面旋转成回转体" },
    Triage { alias: "TSolSweep", bucket: Bucket::ThreeD, reason: "截面放样：截面沿路径放样成实体" },
    Triage { alias: "TSolUnion", bucket: Bucket::ThreeD, reason: "布尔并集：三维实体并集（CADCraft 仅二维 region 布尔）" },
    Triage { alias: "TSolSubtract", bucket: Bucket::ThreeD, reason: "布尔差集：三维实体差集" },
    Triage { alias: "TSolIntersect", bucket: Bucket::ThreeD, reason: "布尔交集：三维实体交集" },
    Triage { alias: "TSolEdit", bucket: Bucket::ThreeD, reason: "编辑实体：三维实体面/边编辑" },
    Triage { alias: "TSolSlice", bucket: Bucket::ThreeD, reason: "实体切割：三维实体剖切" },
    Triage { alias: "TSolSeparate", bucket: Bucket::ThreeD, reason: "分离最近：拆分三维布尔结果" },
    Triage { alias: "TSolSeparateAll", bucket: Bucket::ThreeD, reason: "完全分离：拆分全部三维实体" },
    Triage { alias: "TSolPurge", bucket: Bucket::ThreeD, reason: "去除参数：把参数化三维实体转为基础几何" },
    Triage { alias: "TShow2D", bucket: Bucket::ThreeD, reason: "完全二维：三维对象强制二维显示（三维显示模式）" },
    Triage { alias: "TShow3D", bucket: Bucket::ThreeD, reason: "完全三维：三维对象三维显示（三维显示模式）" },
    Triage { alias: "TShowAuto", bucket: Bucket::ThreeD, reason: "自动确定：按视角自动切换二/三维显示（三维显示模式）" },
    Triage { alias: "TShowAll", bucket: Bucket::ThreeD, reason: "显示全部：恢复全部三维对象显示（非隐藏对象命令，是三维显示模式）" },
    // 文件布图
    Triage { alias: "TProjectManager", bucket: Bucket::Library, reason: "工程管理：多图纸工程/楼层管理数据库（对话框 5068/5069）" },
    Triage { alias: "TConvTch", bucket: Bucket::Library, reason: "旧图转换：旧版天正对象升级转换（依赖旧版对象格式，对话框 5023）" },
    Triage { alias: "TBatSave", bucket: Bucket::Library, reason: "批量转旧：批量图纸版本转换（遍历文件+外部批处理；对话框 305 文件批量转换）" },
    Triage { alias: "TMap2D", bucket: Bucket::Geometry, reason: "图形变线：把三维/曲面图元投影为二维线（几何投影+输出，工作量 M）" },
    Triage { alias: "TMakeVPNew", bucket: Bucket::Forward, reason: "转发 MVIEW 创建视口（交互点角点的基础矩形视口；天正多视口对象 TDbMultiViewInsert 不等价）" },
    Triage { alias: "TTitleFrame", bucket: Bucket::Library, reason: "插入图框：图框模板库 TTitleFrame.xml（A0-A4 图框块/标题栏，外部模板库）" },
    Triage { alias: "TTitleList", bucket: Bucket::Geometry, reason: "图纸目录：由已插入图框/图纸块汇总生成目录表（线+文字，工作量 M）" },
    Triage { alias: "TProtect", bucket: Bucket::Library, reason: "图纸保护：TDbProtectEntity/DWG 加密保护（专有保护机制，对话框 208）" },
    Triage { alias: "TSavexe", bucket: Bucket::Library, reason: "插件发布：打包插件/可执行发布（外部工具链）" },
    Triage { alias: "TChScale", bucket: Bucket::Geometry, reason: "改变比例：按新比例整体缩放图元并联动标注/字高（大范围变换，工作量 L）" },
    Triage { alias: "TLayoutRot", bucket: Bucket::Geometry, reason: "布局旋转：布局/图纸空间旋转（二维变换+布局支持，工作量 M）" },
    Triage { alias: "TPartSaveAs", bucket: Bucket::Geometry, reason: "局部导出：筛选部分图元另存新文件（复用现有 DWG/DXF 写出，工作量 M）" },
    Triage { alias: "bdct", bucket: Bucket::Library, reason: "备档拆图：批量拆图/备档（对话框 9086 拆图，工程级批处理）" },
    Triage { alias: "tzbd", bucket: Bucket::Forward, reason: "转发 COMPARE（交互输入另一打开图纸名或文件路径，做图元增/删/改差异比对；对话框 9089/9097 图纸比对）" },
    Triage { alias: "TBindReference", bucket: Bucket::Forward, reason: "转发 -XREF 的 Bind 选项（把外部参照绑定为内部块）" },
    // 其它
    Triage { alias: "TGirDer", bucket: Bucket::NativeBlocked, reason: "绘制梁：结构梁为 TDbStruBeam 等结构专业对象（schema 未闭合）" },
    // 数据中心
    Triage { alias: "TTgDownLoad", bucket: Bucket::Library, reason: "资源下载：联网下载构件/图库资源（外部网络服务）" },
    Triage { alias: "openbec_", bucket: Bucket::Library, reason: "节能分析：调用天正节能分析外部模块（BEC，独立程序/规范库）" },
    Triage { alias: "opensun_", bucket: Bucket::Library, reason: "日照分析：调用天正日照分析外部模块（Sun，独立程序）" },
    Triage { alias: "TGetXML", bucket: Bucket::Library, reason: "BIM 导出：专有 BIM/XML 数据交换格式导出" },
    Triage { alias: "TIMPORTXML", bucket: Bucket::Library, reason: "BIM 导入：专有 BIM/XML 数据交换格式导入" },
    // 帮助演示
    Triage { alias: "TCurTips", bucket: Bucket::Ui, reason: "日积月累：启动提示窗口（对话框 172 已 dump，可展示 Palpa 提示）" },
    Triage { alias: "TAbout", bucket: Bucket::Ui, reason: "版本信息：关于/版本面板（纯 UI；对话框 168/240）" },
    Triage { alias: "TReportBug", bucket: Bucket::Ui, reason: "问题报告：问题反馈表单/链接（纯 UI/外部链接）" },
];

/// Triage row for an unimplemented catalog alias.
pub fn triage(alias: &str) -> Option<&'static Triage> {
    let a = alias.trim();
    ROWS.iter().find(|r| r.alias == a)
}

/// `未接入（<码> <桶>）：<原因>` — shown in the tooltip and status line.
pub fn note(alias: &str) -> Option<String> {
    triage(alias).map(|t| format!("未接入（{} {}）：{}", t.bucket.code(), t.bucket.label(), t.reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn triage_partitions_every_unimplemented_catalog_entry() {
        let cats = crate::tianz_ui::catalog();
        let mut remaining_entries = 0usize;
        let mut remaining_aliases: HashSet<String> = HashSet::new();
        for cat in &cats {
            for cmd in &cat.commands {
                if crate::tianz_ui::wired(&cmd.command).is_some()
                    || crate::forward::forward_for(&cmd.command).is_some()
                {
                    continue;
                }
                remaining_entries += 1;
                remaining_aliases.insert(cmd.command.clone());
            }
        }
        assert_eq!(remaining_entries, 321, "428 catalog entries - 39 native - 68 forwarded = 321");
        assert_eq!(remaining_aliases.len(), 320, "Tclip appears twice");
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for r in ROWS {
            *seen.entry(r.alias).or_default() += 1;
            assert!(remaining_aliases.contains(r.alias), "{} is wired/forwarded or not in catalog", r.alias);
            assert!(!r.reason.is_empty(), "{} has no reason", r.alias);
            assert!(crate::tianz_ui::wired(r.alias).is_none(), "{} is wired; drop its triage row", r.alias);
            assert!(crate::forward::forward_for(r.alias).is_none(), "{} is forwarded; drop its triage row", r.alias);
        }
        for (alias, n) in &seen {
            assert_eq!(*n, 1, "duplicate triage row for {alias}");
        }
        assert_eq!(ROWS.len(), 320);
        for alias in &remaining_aliases {
            assert!(seen.contains_key(alias.as_str()), "no triage row for {alias}");
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for r in ROWS {
            *counts.entry(r.bucket.code()).or_default() += 1;
        }
        let expected = [("F", 10), ("N1", 39), ("N2", 29), ("G", 135), ("K", 61), ("L", 40), ("U", 6)];
        for (code, n) in expected {
            assert_eq!(counts.get(code).copied().unwrap_or(0), n, "bucket {code} count");
        }
        assert_eq!(counts.values().sum::<usize>(), 320);
        assert!(note("TBudElev").unwrap().contains("需三维"), "TBudElev reason should be a 3D bucket");
        assert!(triage("TkWall").is_none());
    }
}
