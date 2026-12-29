//! Tianzheng-style interaction layer driven by the GUI REA.
//!
//! Every label, default and grouping here comes from the T20V8 capture under
//! `out/arx/gui/` and `docs/palpa-GUI.md`:
//!
//! - left tool panel: 21 categories from `02-toolpanel-default.png`, 428
//!   commands from `tchcmd.txt` / `commands.json` (embedded as
//!   `assets/tch_commands.tsv`);
//! - parameter windows: `03-draw-wall-dialog.png` (墙体 ｜ 玻璃幕: 左宽/右宽/
//!   墙高/底高/材料/用途/防火), `04-opening-dialog.png` (TOpening: 编号/类型/
//!   门宽/门高/门槛高/距/个数/查表/收藏), `05-column-dialog.png` (标准柱),
//!   `05-stair-dialog.png` (双跑楼梯);
//! - properties panel: `06-properties-panel-wall.png` (类型 墙 / 数据: 左侧宽、
//!   右侧宽), which map to `TDbWall.faces[0..1]` / `height`.
//!
//! Palpa is read-only in this layer: parameter windows display REA defaults or
//! the selected object's decoded fields; write-back is not implemented yet.

use crate::tianz::TchObject;
use eframe::egui;
use serde_json::Value;

/// T20V8 天正面板命令表：分类、面板名称、命令别名（REA，见文件头注释）。
pub const CATALOG: &str = include_str!("../assets/tch_commands.tsv");

// ── Palpa theme: logo gradient (#5290DF → #8352DF) on indigo-slate panels ───
//
// The wordmark gradient runs from #5290DF (H 214°, S 69%, L 60%) to #8352DF
// (H 261°, S 69%, L 60%): constant saturation, hue gliding blue → purple.
// ACCENT sits at the midpoint hue (~237°), same S=69%, L lifted to 70% so text
// and strokes stay legible on dark panels; PURPLE is the logo's purple stop
// lifted to the same L=70% for secondary headings and badges.

/// Logo gradient stops (exact).
pub const GRAD_START: egui::Color32 = egui::Color32::from_rgb(0x52, 0x90, 0xDF);
pub const GRAD_END: egui::Color32 = egui::Color32::from_rgb(0x83, 0x52, 0xDF);
/// Primary accent: midpoint of the logo gradient at dark-mode lightness (#7E83E7).
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x7E, 0x83, 0xE7);
/// Secondary accent: logo purple stop at dark-mode lightness (#A27EE7).
pub const PURPLE: egui::Color32 = egui::Color32::from_rgb(0xA2, 0x7E, 0xE7);
/// Dimmer indigo used for window/dialog borders.
pub const ACCENT_DIM: egui::Color32 = egui::Color32::from_rgb(0x4F, 0x54, 0x96);
/// Dark indigo ink used on ACCENT fills (contrast 5.45:1 on ACCENT).
pub const INK: egui::Color32 = egui::Color32::from_rgb(18, 19, 43);
pub const PANEL_BG: egui::Color32 = egui::Color32::from_rgb(27, 28, 41);
pub const DIALOG_BG: egui::Color32 = egui::Color32::from_rgb(35, 36, 54);
pub const INPUT_BG: egui::Color32 = egui::Color32::from_rgb(19, 20, 30);
pub const ROW_BG: egui::Color32 = egui::Color32::from_rgb(43, 45, 66);
pub const BORDER: egui::Color32 = egui::Color32::from_rgb(74, 78, 120);
pub const TEXT: egui::Color32 = egui::Color32::from_rgb(232, 232, 244);
pub const TEXT_WEAK: egui::Color32 = egui::Color32::from_rgb(162, 164, 190);

/// The wordmark's `#5290DF → #8352DF` gradient drawn as a slim bar under a
/// heading (vertex-colored quad, no texture needed).
pub fn logo_gradient_bar(ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 3.0), egui::Sense::hover());
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.left_top(), GRAD_START);
    mesh.colored_vertex(rect.right_top(), GRAD_END);
    mesh.colored_vertex(rect.left_bottom(), GRAD_START);
    mesh.colored_vertex(rect.right_bottom(), GRAD_END);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    ui.painter().add(egui::epaint::Shape::mesh(mesh));
}

/// Install the blue-purple theme into one panel / window's Ui (local override;
/// CADCraft's own chrome keeps its native theme).
pub fn apply_theme(ui: &mut egui::Ui) {
    let v = ui.visuals_mut();
    v.dark_mode = true;
    v.panel_fill = PANEL_BG;
    v.window_fill = DIALOG_BG;
    v.extreme_bg_color = INPUT_BG;
    v.faint_bg_color = ROW_BG;
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = PURPLE;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = egui::Stroke::new(1.0, INK);
    v.widgets.hovered.bg_fill = egui::Color32::from_rgb(49, 52, 90);
    v.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(49, 52, 90);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, ACCENT);
    v.widgets.active.bg_fill = ACCENT;
    v.widgets.active.weak_bg_fill = ACCENT;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, INK);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    v.widgets.open.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    v.window_stroke = egui::Stroke::new(1.0, ACCENT_DIM);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub label: String,
    pub command: String,
}

#[derive(Clone, Debug)]
pub struct Category {
    pub name: String,
    pub commands: Vec<Command>,
}

/// Parse the embedded command table, preserving category and command order.
pub fn catalog() -> Vec<Category> {
    let mut cats: Vec<Category> = Vec::new();
    for line in CATALOG.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        let (Some(category), Some(label), Some(command)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        match cats.iter_mut().find(|c| c.name == category) {
            Some(cat) => cat.commands.push(Command {
                label: label.to_string(),
                command: command.to_string(),
            }),
            None => cats.push(Category {
                name: category.to_string(),
                commands: vec![Command {
                    label: label.to_string(),
                    command: command.to_string(),
                }],
            }),
        }
    }
    cats
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Wall,
    Opening,
    Column,
    Stair,
}

impl DialogKind {
    pub fn label(self) -> &'static str {
        match self {
            DialogKind::Wall => "绘制墙体",
            DialogKind::Opening => "门窗",
            DialogKind::Column => "标准柱",
            DialogKind::Stair => "双跑楼梯",
        }
    }
}

/// Tianzheng panel commands that Palpa actually executes (the rest only echo
/// a "not wired" hint from the REA command table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymTool {
    Place(crate::symbols::SymbolKind),
    ElevValueEdit,
}

/// Selection-based standard-CAD text edits (bucket G in CATALOG-321-INVENTORY).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOp {
    SnapRotation,
    ConvertKind,
    Merge,
    T2S,
    EqualHeight,
    AddFrame,
    Swap,
    CutMid,
    Extract,
    ChangeAlign,
}

/// Selection-based standard-CAD geometry ops (交点打断 / 搜索轮廓).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelOp {
    IntersectBreak,
    Outline,
}

/// Selection-based line edits (剖面加粗 / 扶手接头).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineOp {
    ConnectHandrail,
    BoldCenter,
    BoldInward,
    BoldClear,
}

/// Immediate site tools (counts / renumber / outline / coordinate table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteOp {
    BuildOutline,
    ParkingStatistic,
    ParkingNumber,
    ParkingDelete,
    TreeCount,
    RedLineBack,
    CoordSheet,
    HatchArea,
    ProjectArea,
    RoofLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WiredCommand {
    Dialog(DialogKind),
    ObjectInfo,
    ObjectEdit,
    /// 图层全开（所有图层打开/解冻）。
    AllLayersOn,
    /// 图层恢复（打开并解冻全部图层）。
    LayersDefault,
    /// 关闭选中对象所在图层。
    OffSelectedLayer,
    /// 冻结选中对象所在图层。
    FreezeSelectedLayer,
    /// 解冻选中对象所在图层。
    ThawSelectedLayer,
    /// 图层管理（打开 CADCraft 图层管理/图层特性）。
    LayerManager,
    /// 图形导出 TSaveAs：立即导出当前图为非覆盖 DXF 副本。
    ExportDxfNow,
    /// 符号/轴网工具（参数框 + 画布取点生成标准几何）。
    SymbolTool(SymTool),
    /// 查询选中/全部原生房间面积（TCH_SPACE 多边形实算）。
    RoomAreaQuery,
    /// 套内面积（原生房间实算汇总视图）。
    RoomAreaSuite,
    /// 房间轮廓（把 TCH_SPACE 边界生成到画布与 DWG）。
    RoomOutline,
    /// 搜索房间（重新汇总原生 TCH_SPACE 对象）。
    RoomSearch,
    /// 面积累加（点选房间累加原生实算面积）。
    RoomAreaAccum,
    /// 轴号显隐（切换 AXIS_LABEL 图层）。
    LabelToggle,
    /// 删除轴号（删除 AXIS_LABEL 图层图元）。
    LabelDelete,
    /// 重排轴号（按位置排序重编 AXIS_LABEL 文字）。
    LabelRenumber,
    /// 图变单色（画布图层显示单色预览，不改原生数据）。
    MonoView,
    /// 颜色恢复（还原画布图层原色）。
    RestoreColorView,
    /// 符号对齐（本次放置的符号水平对齐基准 Y）。
    AlignSymbols,
    /// 标高对齐（本次放置的标高符号对齐基准 Y）。
    AlignElevations,
    /// 对齐/间距（选中图元按外接框平移）。
    Align(crate::ops2d::AlignMode),
    /// 文字工具（选中 TEXT/MTEXT 的普通 CAD 编辑）。
    Text(TextOp),
    /// 直线工具（剖面加粗/扶手接头）。
    Line(LineOp),
    /// 取点生成的标准 CAD 工具（剖面局部构件 / 场地布置 / 曲线文字），值为命令别名。
    Tool2d(&'static str),
    /// 场地统计/编号/轮廓等立即命令。
    Site(SiteOp),
    /// 原生房间按位置重排编号（写 TCH_SPACE s150）。
    RoomRenumber,
    /// 道路圆角（选两条直线 + 半径弹窗，普通几何）。
    FilletRoad,
    /// 选择集几何操作（交点打断 / 搜索轮廓）。
    Sel(SelOp),
    /// 纯界面/信息命令（当前比例/自定义/编号设置/日积月累/版本/问题报告）。
    Ui(&'static str),
    /// 图层「冻结其它 / 锁定其它」。
    LayerOther(bool),
    /// 原生门窗填墙（删除选中 TCH_OPENING）。
    FillOpening,
    /// 墙体平行生线（选 TCH_WALL，两侧偏移出辅助线）。
    WallParallel,
    /// 柱齐墙边（选中 TCH_COLUMN，贴最近 TCH_WALL 边线并原生写回）。
    AlignColumn,
}

/// Map a T20V8 command alias to its wired handler. Parameter-window aliases
/// belong to the same REA dialog family (TgWall / 改高度 / 改墙厚 all edit the
/// wall parameter window, TOpening / 门窗参数 the opening window).
pub fn wired(command: &str) -> Option<WiredCommand> {
    match command {
        "TgWall" | "TChHeight" | "TWallThick" | "TChEWallHeight" | "TExtThick" => {
            Some(WiredCommand::Dialog(DialogKind::Wall))
        }
        "TOpening" | "TEWPara" => Some(WiredCommand::Dialog(DialogKind::Opening)),
        "TGColumn" | "TCornColu" | "TFortiColu" | "TPolyColu" => {
            Some(WiredCommand::Dialog(DialogKind::Column))
        }
        "TRStair" => Some(WiredCommand::Dialog(DialogKind::Stair)),
        "TObjinfo" => Some(WiredCommand::ObjectInfo),
        "TObjEdit" => Some(WiredCommand::ObjectEdit),
        "TopenAllLayer" => Some(WiredCommand::AllLayersOn),
        "TResetAllLayer" => Some(WiredCommand::LayersDefault),
        "TOffLayer" => Some(WiredCommand::OffSelectedLayer),
        "TFreezeLayer" => Some(WiredCommand::FreezeSelectedLayer),
        "TUnFreezeLayer" => Some(WiredCommand::ThawSelectedLayer),
        "TLayerManager" => Some(WiredCommand::LayerManager),
        "TSaveAs" => Some(WiredCommand::ExportDxfNow),
        "TRectAxis" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::Grid))),
        "TSingleAxis" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::SingleAxis))),
        "TDrawingName" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::DrawingName))),
        "TMElev" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::Elevation))),
        "TNorthThumb" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::NorthThumb))),
        "TSymmetry" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::Symmetry))),
        "TSymbCut" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::Rupture))),
        "TSection" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::Section))),
        "TPOINTINDEX" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::IndexPointer))),
        "TINSIGHT" => Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::Insight))),
        "TChangeValElev" => Some(WiredCommand::SymbolTool(SymTool::ElevValueEdit)),
        "TSpArea" => Some(WiredCommand::RoomAreaQuery),
        "TApartArea" => Some(WiredCommand::RoomAreaSuite),
        "TSpOutline" => Some(WiredCommand::RoomOutline),
        "TUpdSpace" => Some(WiredCommand::RoomSearch),
        "TPlusText" => Some(WiredCommand::RoomAreaAccum),
        "TShowLabel" => Some(WiredCommand::LabelToggle),
        "TDelLabel" => Some(WiredCommand::LabelDelete),
        "TReAxisNo" => Some(WiredCommand::LabelRenumber),
        "TMONO" => Some(WiredCommand::MonoView),
        "TResColor" => Some(WiredCommand::RestoreColorView),
        "TSymbAlign" => Some(WiredCommand::AlignSymbols),
        "TArrangeElev" => Some(WiredCommand::AlignElevations),
        "ALXLEFT" => Some(WiredCommand::Align(crate::ops2d::AlignMode::Left)),
        "ALXRIGHT" => Some(WiredCommand::Align(crate::ops2d::AlignMode::Right)),
        "ALXMID" => Some(WiredCommand::Align(crate::ops2d::AlignMode::HCenter)),
        "ALYTOP" => Some(WiredCommand::Align(crate::ops2d::AlignMode::Top)),
        "ALYBOTTOM" => Some(WiredCommand::Align(crate::ops2d::AlignMode::Bottom)),
        "ALYMID" => Some(WiredCommand::Align(crate::ops2d::AlignMode::VCenter)),
        "HoriDistribution" => Some(WiredCommand::Align(crate::ops2d::AlignMode::DistributeH)),
        "VertDistribution" => Some(WiredCommand::Align(crate::ops2d::AlignMode::DistributeV)),
        "TTextAdjust" => Some(WiredCommand::Text(TextOp::SnapRotation)),
        "TTextConv" => Some(WiredCommand::Text(TextOp::ConvertKind)),
        "TTextMerge" => Some(WiredCommand::Text(TextOp::Merge)),
        "TBIG5_GB" => Some(WiredCommand::Text(TextOp::T2S)),
        "TEqualTextHeight" => Some(WiredCommand::Text(TextOp::EqualHeight)),
        "TTextAddFrame" => Some(WiredCommand::Text(TextOp::AddFrame)),
        "TTextExchange" => Some(WiredCommand::Text(TextOp::Swap)),
        "TTextCut" => Some(WiredCommand::Text(TextOp::CutMid)),
        "TTextraText" => Some(WiredCommand::Text(TextOp::Extract)),
        "TConnectHandRail" => Some(WiredCommand::Line(LineOp::ConnectHandrail)),
        "sltoplc2" => Some(WiredCommand::Line(LineOp::BoldCenter)),
        "sltopli2" => Some(WiredCommand::Line(LineOp::BoldInward)),
        "pltosl" => Some(WiredCommand::Line(LineOp::BoldClear)),
        "sdwall" => Some(WiredCommand::Tool2d("sdwall")),
        "sdfloor" => Some(WiredCommand::Tool2d("sdfloor")),
        "sfloor1" => Some(WiredCommand::Tool2d("sfloor1")),
        "sbeam" => Some(WiredCommand::Tool2d("sbeam")),
        "TSectWin" => Some(WiredCommand::Tool2d("TSectWin")),
        "MCGL" => Some(WiredCommand::Tool2d("MCGL")),
        "sroof" => Some(WiredCommand::Tool2d("sroof")),
        "TSectStair" => Some(WiredCommand::Tool2d("TSectStair")),
        "rltplib" => Some(WiredCommand::Tool2d("rltplib")),
        "handrail" => Some(WiredCommand::Tool2d("handrail")),
        "handrail1" => Some(WiredCommand::Tool2d("handrail1")),
        "TCurveText" => Some(WiredCommand::Tool2d("TCurveText")),
        "TDriftLabel" => Some(WiredCommand::Tool2d("TDriftLabel")),
        "DrawRedLine" => Some(WiredCommand::Tool2d("DrawRedLine")),
        "TRoad" => Some(WiredCommand::Tool2d("TRoad")),
        "TRoadElev" => Some(WiredCommand::Tool2d("TRoadElev")),
        "TRoadGrade" => Some(WiredCommand::Tool2d("TRoadGrade")),
        "TRoadWideDim" => Some(WiredCommand::Tool2d("TRoadWideDim")),
        "TArcRadDim" => Some(WiredCommand::Tool2d("TArcRadDim")),
        "TUndergroundRamp" => Some(WiredCommand::Tool2d("TUndergroundRamp")),
        "TParkingSpace" => Some(WiredCommand::Tool2d("TParkingSpace")),
        "TMultTree" => Some(WiredCommand::Tool2d("TMultTree")),
        "TSingleTree" => Some(WiredCommand::Tool2d("TSingleTree")),
        "tlandscape" => Some(WiredCommand::Tool2d("tlandscape")),
        "tzele" => Some(WiredCommand::Tool2d("tzele")),
        "TCOORDGRID" => Some(WiredCommand::Tool2d("TCOORDGRID")),
        "TWINDROSE" => Some(WiredCommand::Tool2d("TWINDROSE")),
        "TLayoutLegend" => Some(WiredCommand::Tool2d("TLayoutLegend")),
        "TTreeNameLable" => Some(WiredCommand::Tool2d("TTreeNameLable")),
        "TLStair" => Some(WiredCommand::Tool2d("TLStair")),
        "TBuildOutLine" => Some(WiredCommand::Site(SiteOp::BuildOutline)),
        "TParkingStatistic" => Some(WiredCommand::Site(SiteOp::ParkingStatistic)),
        "TParkingNumber" => Some(WiredCommand::Site(SiteOp::ParkingNumber)),
        "TParkingDelete" => Some(WiredCommand::Site(SiteOp::ParkingDelete)),
        "TTreeCount" => Some(WiredCommand::Site(SiteOp::TreeCount)),
        "TRedLineBack" => Some(WiredCommand::Site(SiteOp::RedLineBack)),
        "TCoordSheet" => Some(WiredCommand::Site(SiteOp::CoordSheet)),
        "THatchArea" => Some(WiredCommand::Site(SiteOp::HatchArea)),
        "TSortSpace" => Some(WiredCommand::RoomRenumber),
        "filroad" => Some(WiredCommand::FilletRoad),
        "TTextChangeAlign" => Some(WiredCommand::Text(TextOp::ChangeAlign)),
        "tlinebk" => Some(WiredCommand::Sel(SelOp::IntersectBreak)),
        "TSeOutline" => Some(WiredCommand::Sel(SelOp::Outline)),
        "TPScale" => Some(WiredCommand::Ui("TPScale")),
        "TCustomize" => Some(WiredCommand::Ui("TCustomize")),
        "TSetWinLab" => Some(WiredCommand::Ui("TSetWinLab")),
        "TCurTips" => Some(WiredCommand::Ui("TCurTips")),
        "TAbout" => Some(WiredCommand::Ui("TAbout")),
        "TReportBug" => Some(WiredCommand::Ui("TReportBug")),
        "TFreezeOtherLayer" => Some(WiredCommand::LayerOther(true)),
        "TLockOtherLayer" => Some(WiredCommand::LayerOther(false)),
        "TProjectArea" => Some(WiredCommand::Site(SiteOp::ProjectArea)),
        "TRoflna" => Some(WiredCommand::Site(SiteOp::RoofLine)),
        "TFillOpening" => Some(WiredCommand::FillOpening),
        "TWall2Curve" => Some(WiredCommand::WallParallel),
        "TAlignColu" => Some(WiredCommand::AlignColumn),
        "TSECTINDEX" => Some(WiredCommand::Tool2d("TSECTINDEX")),
        "TIndexDim" => Some(WiredCommand::Tool2d("TIndexDim")),
        "TApart" => Some(WiredCommand::Tool2d("TApart")),
        "TClap" => Some(WiredCommand::Tool2d("TClap")),
        "TStrm" => Some(WiredCommand::Tool2d("TStrm")),
        "TRoofOutLet" => Some(WiredCommand::Tool2d("TRoofOutLet")),
        "TElevator" => Some(WiredCommand::Tool2d("TElevator")),
        "TStep" => Some(WiredCommand::Tool2d("TStep")),
        "TAscent" => Some(WiredCommand::Tool2d("TAscent")),
        "TBalcony" => Some(WiredCommand::Tool2d("TBalcony")),
        "tdrawautostair" => Some(WiredCommand::Tool2d("tdrawautostair")),
        "TDrawParallelStair" => Some(WiredCommand::Tool2d("TDrawParallelStair")),
        "TDrawDoubleMulStair" => Some(WiredCommand::Tool2d("TDrawDoubleMulStair")),
        "TDrawScissorsStair" => Some(WiredCommand::Tool2d("TDrawScissorsStair")),
        "TDrawCrossStair" => Some(WiredCommand::Tool2d("TDrawCrossStair")),
        "TDrawCornerStair" => Some(WiredCommand::Tool2d("TDrawCornerStair")),
        "TDrawTriangleStair" => Some(WiredCommand::Tool2d("TDrawTriangleStair")),
        "TMultiStair" => Some(WiredCommand::Tool2d("TMultiStair")),
        "TOutlna" => Some(WiredCommand::Tool2d("TOutlna")),
        "TLinePattern" => Some(WiredCommand::Tool2d("TLinePattern")),
        "THandRail" => Some(WiredCommand::Tool2d("THandRail")),
        _ => None,
    }
}

/// Backwards-compatible view: which dialog a command opens, if any.
#[cfg(test)]
pub fn implemented(command: &str) -> Option<DialogKind> {
    match wired(command)? {
        WiredCommand::Dialog(kind) => Some(kind),
        _ => None,
    }
}

/// Resolve a typed command line token: exact Chinese panel label first, then
/// case-insensitive T20V8 alias.
pub fn resolve_command(input: &str) -> Option<Command> {
    let needle = input.trim();
    if needle.is_empty() {
        return None;
    }
    let cats = catalog();
    let mut alias_hit: Option<Command> = None;
    for cat in &cats {
        for cmd in &cat.commands {
            if cmd.label == needle {
                return Some(cmd.clone());
            }
            if alias_hit.is_none() && cmd.command.eq_ignore_ascii_case(needle) {
                alias_hit = Some(cmd.clone());
            }
        }
    }
    alias_hit
}

/// Pick the TCH object nearest to a canvas click in world coordinates.
/// Walls are hit-tested along their axis segment; other objects at their
/// placement anchor (opening insert point, column base point, text insert).
pub fn pick_object(objects: &[TchObject], x: f64, y: f64, tol: f64) -> Option<usize> {
    // A wall only wins over a non-wall hit that is within this margin (mm):
    // clicking a door frame / column edge stays on the opening / column even
    // when the wall face line runs right under the cursor.
    const WALL_BIAS: f64 = 50.0;
    let mut best_wall: Option<(f64, usize)> = None;
    let mut best_other: Option<(f64, usize)> = None;
    // A click inside a room's boundary polygon is a *region* hit: it only wins
    // when no drawn geometry (wall face, opening frame, column outline…) is
    // within tolerance, so clicking a wall inside a room still picks the wall.
    let mut best_room: Option<(f64, usize)> = None;
    for (i, o) in objects.iter().enumerate() {
        // Distance to the object's drawn geometry (wall faces, opening frame,
        // column outline, stair treads), not just to its anchor.
        let mut d = f64::INFINITY;
        let (segs, circles) = crate::live::object_geometry(o);
        for (a, b) in &segs {
            d = d.min(dist_to_segment(x, y, a[0], a[1], b[0], b[1]));
        }
        for (cx, cy, r) in &circles {
            let c = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            d = d.min((c - r).abs());
            if c <= *r {
                d = 0.0;
            }
        }
        if d.is_infinite() {
            if let Some((ax, ay)) = o.anchor {
                d = ((x - ax).powi(2) + (y - ay).powi(2)).sqrt();
            }
        }
        if d <= tol {
            let is_wall = matches!(o.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL");
            let slot = if is_wall { &mut best_wall } else { &mut best_other };
            if slot.map_or(true, |(bd, _)| d < bd) {
                *slot = Some((d, i));
            }
            continue;
        }
        if o.class == "TCH_SPACE" {
            let poly = crate::tianz::space_polygon_of(&o.fields);
            if poly.len() >= 3 && point_in_polygon(x, y, &poly) {
                // Innermost (smallest) containing room wins for nested polygons.
                let area = polygon_area_abs(&poly);
                if best_room.map_or(true, |(ba, _)| area < ba) {
                    best_room = Some((area, i));
                }
            }
        }
    }
    match (best_wall, best_other) {
        (Some((wd, wi)), Some((od, oi))) => {
            if od <= wd + WALL_BIAS {
                Some(oi)
            } else {
                Some(wi)
            }
        }
        (Some((_, wi)), None) => Some(wi),
        (None, Some((_, oi))) => Some(oi),
        (None, None) => best_room.map(|(_, i)| i),
    }
}

fn polygon_area_abs(poly: &[(f64, f64)]) -> f64 {
    let mut s = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        s += a.0 * b.1 - b.0 * a.1;
    }
    (s / 2.0).abs()
}

fn point_in_polygon(x: f64, y: f64, poly: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-12 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
    ((px - (ax + t * dx)).powi(2) + (py - (ay + t * dy)).powi(2)).sqrt()
}

/// The Tianzheng command whose parameter window edits a given TCH class.
pub fn command_for_class(class: &str) -> Option<DialogKind> {
    match class {
        "TCH_WALL" | "TCH_CURTAIN_WALL" => Some(DialogKind::Wall),
        "TCH_OPENING" => Some(DialogKind::Opening),
        "TCH_COLUMN" => Some(DialogKind::Column),
        "TCH_RECTSTAIR" | "TCH_LINESTAIR" => Some(DialogKind::Stair),
        _ => None,
    }
}

// ── Parameter windows (values from the REA screenshots) ────────────────────

/// 左宽/右宽 preset list captured from the 绘制墙体 dialog (mm).
pub const WALL_WIDTH_PRESETS: [f64; 8] = [0.0, 60.0, 120.0, 180.0, 200.0, 240.0, 300.0, 360.0];
pub const WALL_MATERIALS: [&str; 3] = ["砖", "砌块", "混凝土"];
pub const WALL_USAGES: [&str; 2] = ["内墙", "外墙"];
pub const WALL_FIRE: [&str; 3] = ["A级", "B1级", "B2级"];
pub const OPENING_TYPES: [&str; 4] = ["普通门", "普通窗", "电梯门", "墙洞"];
pub const COLUMN_MATERIALS: [&str; 3] = ["钢筋砼", "钢", "砌体"];
pub const STAIR_PLATFORMS: [&str; 3] = ["矩形", "弧形", "无"];
pub const STAIR_POSITIONS: [&str; 4] = ["左", "右", "居中", "自由"];

#[derive(Clone, Debug)]
pub struct WallParams {
    /// 0 = 墙体 tab, 1 = 玻璃幕 tab.
    pub tab: usize,
    pub left: f64,
    pub right: f64,
    pub height: f64,
    pub base: f64,
    pub material: usize,
    pub usage: usize,
    pub fire: usize,
    /// Set when the values came from the selected TCH object.
    pub prefill: Option<String>,
}

impl Default for WallParams {
    fn default() -> Self {
        // 绘制墙体 dialog: 墙宽 240 (left + right = 240), 墙高 3000, 底高 0,
        // 材料 砖, 用途 内墙, 防火 A级.
        Self {
            tab: 0,
            left: 120.0,
            right: 120.0,
            height: 3000.0,
            base: 0.0,
            material: 0,
            usage: 0,
            fire: 0,
            prefill: None,
        }
    }
}

impl WallParams {
    pub fn from_selection(selected: Option<&TchObject>) -> Self {
        let mut p = Self::default();
        p.set_from(selected);
        p
    }

    /// Fill 左宽/右宽/墙高 from a selected wall (`TDbWall.faces[0..1]` /
    /// `height`, REA: 特性面板 左侧宽/右侧宽).
    pub fn set_from(&mut self, selected: Option<&TchObject>) -> bool {
        let Some(o) = selected else { return false };
        if !matches!(o.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL") {
            self.prefill = None;
            return false;
        }
        let Some(w) = &o.wall else {
            self.prefill = None;
            return false;
        };
        self.tab = 0;
        let mf = o.edit.measured_faces;
        self.left = mf.map(|f| f[0]).unwrap_or(w.faces[0]);
        self.right = mf.map(|f| f[1]).unwrap_or(w.faces[1]);
        self.height = w.height;
        self.prefill = Some(format!(
            "来自选中墙 {}：左面线 {:.1} · 右面线 {:.1}（{}）· 墙高 {:.0}",
            o.handle, self.left, self.right,
            if mf.is_some() { "画布实测面线" } else { "模型参数" }, w.height
        ));
        true
    }
}

#[derive(Clone, Debug)]
pub struct OpeningParams {
    pub number: String,
    pub kind: usize,
    pub width: f64,
    pub height: f64,
    pub sill: f64,
    pub distance: f64,
    pub count: i32,
    pub prefill: Option<String>,
    /// 查表 dropdown: unique opening sizes from the drawing + session favorites.
    pub show_table: bool,
    /// 收藏: (kind, width, height, sill) presets kept for this dialog session.
    pub favorites: Vec<(usize, f64, f64, f64)>,
}

impl Default for OpeningParams {
    fn default() -> Self {
        // 插入门窗 dialog: 编号 空, 类型 普通门, 门宽 900, 门高 2100,
        // 门槛高 0, 距 300, 个数 1.
        Self {
            number: String::new(),
            kind: 0,
            width: 900.0,
            height: 2100.0,
            sill: 0.0,
            distance: 300.0,
            count: 1,
            prefill: None,
            show_table: false,
            favorites: Vec::new(),
        }
    }
}

impl OpeningParams {
    pub fn from_selection(selected: Option<&TchObject>) -> Self {
        let mut p = Self::default();
        p.set_from(selected);
        p
    }

    /// Fill 类型 / 门宽 / 门高 / 门槛高 from a selected opening
    /// (`TDbOpening`: width / height / insert_z / kind).
    pub fn set_from(&mut self, selected: Option<&TchObject>) -> bool {
        let Some(o) = selected else { return false };
        if o.class != "TCH_OPENING" {
            self.prefill = None;
            return false;
        }
        let width = opening_width(o);
        let height = opening_height(o);
        let sill = opening_sill(o);
        if width.is_none() && height.is_none() {
            self.prefill = None;
            return false;
        }
        if let Some(w) = width {
            self.width = w;
        }
        if let Some(h) = height {
            self.height = h;
        }
        if let Some(s) = sill {
            self.sill = s;
        }
        self.kind = if opening_kind(o) == 1.0 { 1 } else { 0 };
        self.prefill = Some(format!(
            "来自选中门窗 {}：{} {:.0}×{:.0}，门槛高 {:.0}",
            o.handle,
            OPENING_TYPES[self.kind],
            self.width,
            self.height,
            self.sill
        ));
        true
    }
}

#[derive(Clone, Debug)]
pub struct ColumnParams {
    /// 0 = 标准柱 tab, 1 = 异形柱 tab.
    pub tab: usize,
    /// 0 矩形 / 1 圆形 / 2 多边.
    pub shape: usize,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub material: usize,
    pub angle: f64,
    pub prefill: Option<String>,
}

impl Default for ColumnParams {
    fn default() -> Self {
        // 标准柱 dialog: 矩形, 横向 600, 纵向 600, 柱高 3000, 材料 钢筋砼, 转角 0.
        Self {
            tab: 0,
            shape: 0,
            width: 600.0,
            depth: 600.0,
            height: 3000.0,
            material: 0,
            angle: 0.0,
            prefill: None,
        }
    }
}

impl ColumnParams {
    pub fn from_selection(selected: Option<&TchObject>) -> Self {
        let mut p = Self::default();
        p.set_from(selected);
        p
    }

    pub fn set_from(&mut self, selected: Option<&TchObject>) -> bool {
        let Some(o) = selected else { return false };
        if o.class != "TCH_COLUMN" {
            self.prefill = None;
            return false;
        }
        let Some(height) = field_f64(o, "d1d0") else {
            self.prefill = None;
            return false;
        };
        self.tab = 0;
        self.height = height;
        self.shape = if field_f64(o, "d1d8") == Some(2.0) {
            1
        } else if field_f64(o, "n_outline").unwrap_or(6.0) > 6.0 {
            2
        } else {
            0
        };
        let (mut w, mut d) = (self.width, self.depth);
        if let Some(out) = &o.outline {
            let (bw, bd) = out.bbox();
            if bw > 1e-6 { w = bw; }
            if bd > 1e-6 { d = bd; }
        } else if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
            let _ = (x, y);
        }
        self.width = w;
        self.depth = if self.shape == 1 { w } else { d };
        self.prefill = Some(format!(
            "来自选中柱 {}：柱高 {:.0} · 横向 {:.0} · 纵向 {:.0}（{}）",
            o.handle, self.height, self.width, self.depth,
            if self.shape == 1 { "圆形" } else { "多边形" }
        ));
        true
    }
}

#[derive(Clone, Debug)]
pub struct StairParams {
    pub height: f64,
    pub total: i32,
    pub first: i32,
    pub second: i32,
    pub riser: f64,
    pub tread: f64,
    pub well: f64,
    pub flight: f64,
    pub gap: f64,
    pub platform: usize,
    pub up: usize,
    pub prefill: Option<String>,
}

impl StairParams {
    pub fn from_selection(selected: Option<&TchObject>) -> Self {
        let mut p = Self::default();
        p.set_from(selected);
        p
    }

    pub fn set_from(&mut self, selected: Option<&TchObject>) -> bool {
        let Some(o) = selected.filter(|o| o.class == "TCH_RECTSTAIR") else {
            self.prefill = None;
            return false;
        };
        let mut got = false;
        if let Some(v) = field_f64(o, "d140") { self.tread = v; got = true; }
        if let Some(v) = field_f64(o, "d138") { self.riser = v; got = true; }
        if let Some(v) = field_f64(o, "u178") { self.first = v as i32; got = true; }
        if let Some(v) = field_f64(o, "u179") { self.second = v as i32; got = true; }
        if let Some(v) = field_f64(o, "d148") { self.flight = v; got = true; }
        if self.first + self.second > 0 { self.total = self.first + self.second; }
        self.prefill = Some(format!(
            "来自选中楼梯 {}：踏步 {:.0}×{:.0}，一跑 {} 步，二跑 {} 步",
            o.handle, self.riser, self.tread, self.first, self.second
        ));
        got
    }
}

impl Default for StairParams {
    fn default() -> Self {
        // 双跑楼梯 dialog: 楼梯高度 3000, 踏步总数 20, 一跑 10, 二跑 10,
        // 踏步高 150, 踏步宽 270, 梯间宽 2560, 梯段宽 1230, 井宽 100,
        // 休息平台 矩形, 上楼位置 左.
        Self {
            height: 3000.0,
            total: 20,
            first: 10,
            second: 10,
            riser: 150.0,
            tread: 270.0,
            well: 2560.0,
            flight: 1230.0,
            gap: 100.0,
            platform: 0,
            up: 0,
            prefill: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ActiveDialog {
    Wall(WallParams),
    Opening(OpeningParams),
    Column(ColumnParams),
    Stair(StairParams),
}

impl ActiveDialog {
    pub fn for_kind(kind: DialogKind, selected: Option<&TchObject>) -> Self {
        match kind {
            DialogKind::Wall => ActiveDialog::Wall(WallParams::from_selection(selected)),
            DialogKind::Opening => ActiveDialog::Opening(OpeningParams::from_selection(selected)),
            DialogKind::Column => ActiveDialog::Column(ColumnParams::from_selection(selected)),
            DialogKind::Stair => ActiveDialog::Stair(StairParams::from_selection(selected)),
        }
    }
}

// ── Properties (AutoCAD 特性-style panel, Chinese labels from the REA) ──────

pub fn type_label(o: &TchObject) -> String {
    match o.class.as_str() {
        "TCH_WALL" => "墙".to_string(),
        "TCH_CURTAIN_WALL" => "幕墙".to_string(),
        "TCH_OPENING" => {
            if opening_kind(o) == 1.0 { "窗".to_string() } else { "门".to_string() }
        }
        "TCH_COLUMN" => "柱".to_string(),
        "PALPA_STAIR" => "楼梯（平面几何）".to_string(),
        "TCH_TEXT" | "TCH_MTEXT" => "文字".to_string(),
        "TCH_DIMENSION2" => "尺寸标注".to_string(),
        "TCH_SPACE" => "房间".to_string(),
        "TCH_SLAB" => "板".to_string(),
        "TCH_RECTSTAIR" | "TCH_LINESTAIR" | "TCH_ARCSTAIR" => "楼梯".to_string(),
        "TCH_BLOCK_INSERT" => "图块".to_string(),
        "TCH_HANDRAIL" => "扶手".to_string(),
        "TCH_ELEVATION" => "标高符号".to_string(),
        "TCH_ARROW" => "箭头符号".to_string(),
        other => other.strip_prefix("TCH_").unwrap_or(other).to_string(),
    }
}

/// Chinese property rows per group, mirroring `06-properties-panel-wall.png`
/// (常规: 图层; 数据: 左侧宽 / 右侧宽 / 墙高 …). All values come from decoded
/// fields; nothing is invented when a class has no mapped field yet.
pub fn property_groups(o: &TchObject) -> Vec<(&'static str, Vec<(String, String)>)> {
    let mut regular: Vec<(String, String)> = vec![(
        "图层".to_string(),
        o.layer.clone().unwrap_or_else(|| "—".to_string()),
    )];
    if let Some(variant) = &o.variant {
        regular.push(("变体".to_string(), variant.clone()));
    }
    regular.push((
        "验证".to_string(),
        if o.is_new {
            "新建·标准几何".to_string()
        } else if o.verified {
            "逐位相等".to_string()
        } else {
            "未验证".to_string()
        },
    ));

    let mut data: Vec<(String, String)> = Vec::new();
    match o.class.as_str() {
        "TCH_WALL" | "TCH_CURTAIN_WALL" => {
            if let Some(w) = &o.wall {
                data.push(("起点".to_string(), point(w.start[0], w.start[1])));
                data.push(("终点".to_string(), point(w.end[0], w.end[1])));
                data.push(("墙长".to_string(), mm(w.length())));
                data.push(("左侧宽".to_string(), mm(w.faces[0])));
                data.push(("右侧宽".to_string(), mm(w.faces[1])));
                data.push(("墙高".to_string(), mm(w.height)));
                data.push(("起点标高".to_string(), mm(w.start[2])));
            }
        }
        "TCH_OPENING" => {
            let is_window = opening_kind(o) == 1.0;
            data.push((
                "类型".to_string(),
                if is_window { "普通窗" } else { "普通门" }.to_string(),
            ));
            if let Some(w) = opening_width(o) {
                data.push((if is_window { "窗宽" } else { "门宽" }.to_string(), mm(w)));
            }
            if let Some(h) = opening_height(o) {
                data.push((if is_window { "窗高" } else { "门高" }.to_string(), mm(h)));
            }
            if let Some(s) = opening_sill(o) {
                data.push(("门槛高".to_string(), mm(s)));
            }
            if let Some((x, y)) = opening_xy(o) {
                data.push(("插入点".to_string(), point(x, y)));
            }
            data.push(("转角".to_string(), format!("{:.1}°", opening_rotation(o).to_degrees())));
            if let Some(num) = o.fields.get("palpa_number").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                data.push(("编号".to_string(), num.to_string()));
            }
            if let Some(d) = field_f64(o, "depth") {
                data.push(("洞口深".to_string(), mm(d)));
            }
            if let Some(offset) = field_f64(o, "field1_double") {
                data.push(("门口线偏移距离".to_string(), mm(offset)));
            }
        }
        "TCH_COLUMN" => {
            if let Some(h) = field_f64(o, "d1d0") {
                data.push(("柱高".to_string(), mm(h)));
            }
            if let Some(out) = &o.outline {
                let (w, d) = out.bbox();
                data.push(("横向（截面宽）".to_string(), mm(w)));
                data.push(("纵向（截面深）".to_string(), mm(d)));
            }
            if let Some(kindy) = field_f64(o, "d1d8") {
                data.push((
                    "类型".to_string(),
                    if kindy == 2.0 { "圆形柱" } else { "多边形柱" }.to_string(),
                ));
            }
            if let Some(n) = field_f64(o, "n_outline") {
                data.push(("轮廓点数".to_string(), format!("{n:.0}")));
            }
            if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
                data.push(("插入点".to_string(), point(x, y)));
            }
        }
        "TCH_TEXT" | "TCH_MTEXT" => {
            if let Some(s) = json_text_of(o.fields.get("text_str")) {
                data.push(("文字内容".to_string(), s));
            }
            if let Some(p) = o.fields.get("pt138").and_then(|v| v.as_array()).and_then(|a| {
                if a.len() >= 2 { Some((a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0))) } else { None }
            }).or_else(|| {
                if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) { Some((x, y)) } else { None }
            }) {
                data.push(("插入点".to_string(), point(p.0, p.1)));
            }
        }
        "TCH_SPACE" => {
            if let Some(no) = json_text_of(o.fields.get("s150")) {
                data.push(("房间编号".to_string(), no));
            }
            if let Some(nm) = json_text_of(o.fields.get("s158")) {
                data.push(("房间名称".to_string(), nm));
            }
            if let Some(a) = crate::tianz::space_area_m2(o) {
                data.push(("轮廓实算净面积".to_string(), format!("{:.2} m²", a)));
            }
            let pts = crate::tianz::space_polygon_of(&o.fields);
            if !pts.is_empty() {
                data.push(("边界多边形顶点".to_string(), format!("{} 个", pts.len())));
            }
            if let Some((x, y)) = o.anchor {
                data.push(("标签锚点".to_string(), point(x, y)));
            }
        }
        "TCH_BLOCK_INSERT" => {
            if let Some(arr) = o.fields.get("insert_pt").and_then(|v| v.as_array()) {
                if arr.len() >= 2 {
                    data.push(("插入点".to_string(), point(arr[0].as_f64().unwrap_or(0.0), arr[1].as_f64().unwrap_or(0.0))));
                }
            }
            if let Some(r) = field_f64(o, "rotation") {
                data.push(("旋转角".to_string(), format!("{:.2}°", r.to_degrees())));
            }
            if let Some(sx) = field_f64(o, "scale_x") {
                let sy = field_f64(o, "scale_y").unwrap_or(sx);
                data.push(("比例因子".to_string(), format!("{:.3} / {:.3}", sx, sy)));
            }
        }
        "TCH_DIMENSION2" => {
            for vk in ["values", "list170"] {
                if let Some(arr) = o.fields.get(vk).and_then(|v| v.as_array()) {
                    let summary: Vec<String> = arr.iter().take(8).filter_map(|v| v.as_f64()).map(|f| format!("{:.0}", f)).collect();
                    data.push(("标注数值列表".to_string(), format!("[{}]（共 {} 段）", summary.join(", "), arr.len())));
                    break;
                }
            }
            if let Some(r) = field_f64(o, "angle").or_else(|| field_f64(o, "d148")) {
                data.push(("标注角度".to_string(), format!("{:.1}°", r.to_degrees())));
            }
        }
        "TCH_RECTSTAIR" => {
            if let Some(v) = field_f64(o, "d138") {
                data.push(("踏步高".to_string(), mm(v)));
            }
            if let Some(v) = field_f64(o, "d140") {
                data.push(("踏步宽".to_string(), mm(v)));
            }
            if let Some(v) = field_f64(o, "u178") {
                data.push(("一跑踏步数".to_string(), format!("{:.0}", v)));
            }
            if let Some(v) = field_f64(o, "u179") {
                data.push(("二跑踏步数".to_string(), format!("{:.0}", v)));
            }
            if let Some(v) = field_f64(o, "d148") {
                data.push(("梯段宽".to_string(), mm(v)));
            }
            if let Some(arr) = o.fields.get("pt158").and_then(Value::as_array) {
                let x = arr.first().and_then(Value::as_f64).unwrap_or(0.0);
                let y = arr.get(1).and_then(Value::as_f64).unwrap_or(0.0);
                data.push(("原点".to_string(), point(x, y)));
            }
        }
        "PALPA_STAIR" => {
            data.push(("类型".to_string(), "双跑楼梯平面几何（标准线段）".to_string()));
            for (k, label) in [
                ("stair_height", "楼梯高度"),
                ("first", "一跑步数"),
                ("second", "二跑步数"),
                ("riser", "踏步高"),
                ("tread", "踏步宽"),
                ("flight", "梯段宽"),
                ("well", "梯间宽"),
            ] {
                if let Some(v) = field_f64(o, k) {
                    data.push((label.to_string(), mm(v)));
                }
            }
        }
        _ => {
            if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
                data.push(("插入点".to_string(), point(x, y)));
            }
        }
    }

    let mut groups: Vec<(&'static str, Vec<(String, String)>)> = vec![("常规", regular)];
    if !data.is_empty() {
        groups.push(("数据", data));
    }
    groups
}

/// Extract text from a JSON field that is either `"..."` or `{"text": "..."}` (codec Text to_json).
pub fn json_text_of(v: Option<&Value>) -> Option<String> {
    let v = v?;
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    v.get("text").and_then(|x| x.as_str()).map(|s| s.to_string())
}

pub fn field_f64(o: &TchObject, key: &str) -> Option<f64> {
    o.fields.get(key).and_then(Value::as_f64)
}

fn field_f64_any(o: &TchObject, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| field_f64(o, k))
}

/// Opening width: standard v5 `width` (`+0x150`) or v9 `d150` (`+0x150`).
pub fn opening_width(o: &TchObject) -> Option<f64> {
    field_f64_any(o, &["width", "d150"])
}
/// Opening height: standard `height` (`+0x160`) or v9 `d160` (`+0x160`).
pub fn opening_height(o: &TchObject) -> Option<f64> {
    field_f64_any(o, &["height", "d160"])
}
/// Opening sill (门槛高): standard `insert_z` (`+0x148`) or v9 `d158` (`+0x158`).
pub fn opening_sill(o: &TchObject) -> Option<f64> {
    field_f64_any(o, &["insert_z", "d158"])
}
/// Opening kind: standard `kind` (`+0x174`) or v9 `u174` (`+0x174`).
pub fn opening_kind(o: &TchObject) -> f64 {
    field_f64_any(o, &["kind", "u174"]).unwrap_or(0.0)
}
pub fn opening_rotation(o: &TchObject) -> f64 {
    field_f64_any(o, &["rotation", "d168"]).unwrap_or(0.0)
}
pub fn opening_xy(o: &TchObject) -> Option<(f64, f64)> {
    if let Some(a) = o.anchor {
        return Some(a);
    }
    if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
        return Some((x, y));
    }
    o.fields.get("pt138").and_then(|v| v.as_array()).and_then(|a| {
        let x = a.first().and_then(Value::as_f64)?;
        let y = a.get(1).and_then(Value::as_f64)?;
        Some((x, y))
    })
}

/// Update the first existing key from `keys` (else insert `keys[0]`).
fn put_field_any(o: &mut TchObject, keys: &[&str], val: Value) {
    for k in keys {
        if o.fields.contains_key(*k) {
            o.fields.insert((*k).to_string(), val);
            return;
        }
    }
    if let Some(k0) = keys.first() {
        o.fields.insert((*k0).to_string(), val);
    }
}

fn hex_encode(b: &[u8]) -> String {
    let mut s = String::with_capacity(2 + b.len() * 2);
    s.push_str("0x");
    for byte in b {
        s.push_str(&format!("{byte:02x}"));
    }
    s
}

fn point(x: f64, y: f64) -> String {
    format!("{x:.3}, {y:.3}")
}

fn mm(v: f64) -> String {
    format!("{v:.3}")
}

// ── Dialog rendering ────────────────────────────────────────────────────────

fn selected_object<'a>(objects: &'a [TchObject], selected: Option<usize>) -> Option<&'a TchObject> {
    selected.and_then(|i| objects.get(i))
}

fn row(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.label(egui::RichText::new(key).color(TEXT_WEAK));
    ui.label(egui::RichText::new(value).color(TEXT));
    ui.end_row();
}

/// Draw the active parameter window. Returns the window rect so canvas clicks
/// landing on the dialog are not treated as object picks. `apply` writes the
/// dialog's parameters into the selected TCH object in memory, flags it
/// modified and reports the old→new evidence in `status`.
#[derive(Default)]
pub struct DialogFrame {
    pub rect: Option<egui::Rect>,
    /// `apply_dialog` succeeded into `objects[selected]` this frame.
    pub applied: bool,
    /// Dialog (with its current parameters) cloned when「放置新…」was clicked.
    pub place_dialog: Option<ActiveDialog>,
}

pub fn show_dialog(
    ctx: &egui::Context,
    active: &mut Option<ActiveDialog>,
    objects: &mut [TchObject],
    selected: Option<usize>,
    status: &mut String,
) -> DialogFrame {
    let Some(mut dialog) = active.take() else {
        return DialogFrame::default();
    };
    let mut open = true;
    let mut apply = false;
    let mut place = false;
    let title = match &dialog {
        ActiveDialog::Wall(_) => "绘制墙体 · 墙体 ｜ 玻璃幕",
        ActiveDialog::Opening(_) => "门窗 · TOpening",
        ActiveDialog::Column(_) => "标准柱 ｜ 异形柱",
        ActiveDialog::Stair(_) => "双跑楼梯",
    };
    let window = egui::Window::new(title)
        .default_pos([276.0, 108.0])
        .default_width(392.0)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .frame(
            egui::Frame::NONE
                .fill(DIALOG_BG)
                .inner_margin(10.0)
                .stroke(egui::Stroke::new(1.0, ACCENT_DIM)),
        )
        .show(ctx, |ui| {
            apply_theme(ui);
            match &mut dialog {
                ActiveDialog::Wall(p) => wall_dialog(ui, p, objects, selected, &mut apply, &mut place),
                ActiveDialog::Opening(p) => opening_dialog(ui, p, objects, selected, &mut apply, &mut place),
                ActiveDialog::Column(p) => column_dialog(ui, p, objects, selected, &mut apply, &mut place),
                ActiveDialog::Stair(p) => stair_dialog(ui, p, objects, selected, &mut apply, &mut place),
            }
        });
    let rect = window.map(|w| w.response.rect);
    let mut applied_ok = false;
    if apply {
        let result = match selected {
            Some(i) if i < objects.len() => apply_dialog(&dialog, &mut objects[i]),
            _ => Err("先选择对象（右侧「特性」列表或画布点选）再应用".to_string()),
        };
        match result {
            Ok(msg) => {
                *status = msg;
                applied_ok = true;
            }
            Err(err) => *status = format!("未应用：{err}"),
        }
    }
    if place {
        open = false;
    }
    let place_dialog = if place { Some(dialog.clone()) } else { None };
    if open {
        *active = Some(dialog);
    }
    DialogFrame {
        rect,
        applied: applied_ok,
        place_dialog,
    }
}

/// Apply a dialog's parameters to one TCH object model (`TchObject` fields +
/// wall/outline geometry). The GUI layer (`live.rs`) subsequently syncs the
/// canvas `Drawing` and patches the native `CadDocument` for DWG write-back.
pub fn apply_dialog(dialog: &ActiveDialog, o: &mut TchObject) -> Result<String, String> {
    match dialog {
        ActiveDialog::Wall(p) => {
            if !matches!(o.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL") {
                return Err(format!("选中对象 {} 不是墙（TCH_WALL / TCH_CURTAIN_WALL）", o.class));
            }
            if p.left < 0.0 || p.right < 0.0 {
                return Err("左宽/右宽不能为负".into());
            }
            if p.left + p.right <= 0.0 {
                return Err("墙宽（左宽 + 右宽）必须大于 0".into());
            }
            if p.height <= 0.0 {
                return Err("墙高必须大于 0".into());
            }
            let Some(wall) = o.wall.as_mut() else {
                return Err("该墙的 blob_raw 未解码，无法应用".into());
            };
            let before = (wall.faces, wall.height);
            wall.faces = [p.left, p.right];
            wall.height = p.height;
            // Keep blob_raw axis/height in sync for native write-back (do not touch unconfirmed face scalars).
            if let Some(old_hex) = o.fields.get("blob_raw").and_then(Value::as_str) {
                let hex_str = old_hex.trim_start_matches("0x");
                let raw: Vec<u8> = (0..hex_str.len() / 2)
                    .filter_map(|i| u8::from_str_radix(&hex_str[i * 2..i * 2 + 2], 16).ok())
                    .collect();
                if raw.len() == 85 {
                    if let Ok(nb) = palpa_dwg::wallgeom::set_wall_axis_height(&raw, (wall.start[0], wall.start[1]), (wall.end[0], wall.end[1]), p.height) {
                        let hs_new = hex_encode(&nb);
                        o.fields.insert("blob_raw".into(), Value::from(hs_new));
                    }
                }
            }
            o.modified = true;
            o.edit.base_faces_moved = false;
            Ok(format!(
                "已写入对象模型：左宽 {:.1}→{:.1}，右宽 {:.1}→{:.1}，墙高 {:.0}→{:.0}（左右宽平移画布与 DWG 的墙面线；墙高与轴转角写原生 blob；原生墙厚样式引用未改）",
                before.0[0], p.left, before.0[1], p.right, before.1, p.height
            ))
        }
        ActiveDialog::Opening(p) => {
            if o.class != "TCH_OPENING" {
                return Err(format!("选中对象 {} 不是门窗（TCH_OPENING）", o.class));
            }
            if p.kind > 1 {
                return Err("电梯门/墙洞尚未映射到 TDbOpening.kind（目前仅支持 0=门 / 1=窗）".into());
            }
            if p.width <= 0.0 || p.height <= 0.0 {
                return Err("门宽/门高必须大于 0".into());
            }
            if p.count < 1 {
                return Err("个数必须 ≥ 1".into());
            }
            let before_w = opening_width(o);
            let before_h = opening_height(o);
            let before_s = opening_sill(o);
            let before_k = opening_kind(o);
            put_field_any(o, &["width", "d150"], Value::from(p.width));
            put_field_any(o, &["height", "d160"], Value::from(p.height));
            put_field_any(o, &["insert_z", "d158"], Value::from(p.sill));
            put_field_any(o, &["kind", "u174"], Value::from(p.kind as i64));
            // v9 also stores insert point (x, y, sill) in pt138 — keep its z consistent.
            if let Some(arr) = o.fields.get("pt138").and_then(Value::as_array).cloned() {
                if arr.len() >= 3 {
                    let x = arr[0].as_f64().unwrap_or(0.0);
                    let y = arr.get(1).and_then(Value::as_f64).unwrap_or(0.0);
                    o.fields.insert("pt138".into(), serde_json::json!([x, y, p.sill]));
                    o.anchor = Some((x, y));
                }
            } else if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
                o.anchor = Some((x, y));
            }
            o.modified = true;
            Ok(format!(
                "已写入对象模型：{} {} {:.0}×{:.0}→{:.0}×{:.0}，门槛高 {:.0}→{:.0}，类型 {}→{}（距/个数/编号为放置参数，不改既有对象）",
                o.handle,
                OPENING_TYPES[p.kind],
                before_w.unwrap_or(0.0),
                before_h.unwrap_or(0.0),
                p.width,
                p.height,
                before_s.unwrap_or(0.0),
                p.sill,
                OPENING_TYPES.get(before_k as usize).copied().unwrap_or("门"),
                p.kind,
            ))
        }
        ActiveDialog::Column(p) => {
            if o.class != "TCH_COLUMN" {
                return Err(format!("选中对象 {} 不是柱（TCH_COLUMN）", o.class));
            }
            if p.height <= 0.0 {
                return Err("柱高必须大于 0".into());
            }
            if p.width <= 0.0 || p.depth <= 0.0 {
                return Err("横向/纵向截面尺寸必须大于 0".into());
            }
            let current_shape = if field_f64(o, "d1d8") == Some(2.0) { 1 } else { 0 };
            if (p.shape == 1) != (current_shape == 1) {
                return Err("截面形状（圆↔多边形拓扑）不可互换：请保持原截面形状，可改横向/纵向尺寸与柱高".into());
            }
            let before_h = field_f64(o, "d1d0");
            o.fields.insert("d1d0".into(), Value::from(p.height));

            let entries = crate::tianz::column_point_entries(&o.fields);
            let mut before_w = p.width;
            let mut before_d = p.depth;
            let mut scaled_pts = false;
            if !entries.is_empty() {
                let (mut xmin, mut xmax, mut ymin, mut ymax) =
                    (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                for (_, pt) in &entries {
                    xmin = xmin.min(pt[0]);
                    xmax = xmax.max(pt[0]);
                    ymin = ymin.min(pt[1]);
                    ymax = ymax.max(pt[1]);
                }
                if current_shape == 1 {
                    // Circular outline: o2_pt1 / o2_pt2 are two endpoints of a
                    // diameter (often horizontal so y-span of points is 0!).
                    // Use max pairwise distance (true diameter) + midpoint.
                    let (mut diam, mut cx, mut cy) = (0.0_f64, (xmin + xmax) / 2.0, (ymin + ymax) / 2.0);
                    for i in 0..entries.len() {
                        for j in (i + 1)..entries.len() {
                            let d = (entries[i].1[0] - entries[j].1[0])
                                .hypot(entries[i].1[1] - entries[j].1[1]);
                            if d > diam {
                                diam = d;
                            }
                        }
                    }
                    if let Some(out) = &o.outline {
                        let (ocx, ocy) = out.center();
                        if diam < 1e-6 {
                            diam = out.bbox().0;
                            cx = ocx;
                            cy = ocy;
                        } else if entries.len() == 2 {
                            cx = (entries[0].1[0] + entries[1].1[0]) / 2.0;
                            cy = (entries[0].1[1] + entries[1].1[1]) / 2.0;
                        }
                    }
                    before_w = diam;
                    before_d = diam;
                    if diam > 1e-6 {
                        let k = p.width / diam;
                        for (name, pt) in &entries {
                            let nx = cx + (pt[0] - cx) * k;
                            let ny = cy + (pt[1] - cy) * k;
                            o.fields.insert(name.clone(), serde_json::json!([nx, ny]));
                        }
                        if let Some(out) = o.outline.take() {
                            o.outline = Some(match out {
                                crate::tianz::ColumnOutline::Circle { r, .. } => {
                                    crate::tianz::ColumnOutline::Circle {
                                        cx,
                                        cy,
                                        r: r * k,
                                    }
                                }
                                crate::tianz::ColumnOutline::Poly(pts) => {
                                    crate::tianz::ColumnOutline::Poly(
                                        pts.into_iter()
                                            .map(|(x, y)| (cx + (x - cx) * k, cy + (y - cy) * k))
                                            .collect(),
                                    )
                                }
                            });
                        } else {
                            o.outline = crate::tianz::column_outline_of(&o.fields);
                        }
                        scaled_pts = true;
                    }
                } else {
                    let (cur_w, cur_d) = (xmax - xmin, ymax - ymin);
                    before_w = cur_w;
                    before_d = cur_d;
                    if cur_w > 1e-6 && cur_d > 1e-6 {
                        let (kx, ky) = (p.width / cur_w, p.depth / cur_d);
                        let cx = (xmin + xmax) / 2.0;
                        let cy = (ymin + ymax) / 2.0;
                        for (name, pt) in &entries {
                            let nx = cx + (pt[0] - cx) * kx;
                            let ny = cy + (pt[1] - cy) * ky;
                            o.fields.insert(name.clone(), serde_json::json!([nx, ny]));
                        }
                        if let Some(out) = o.outline.take() {
                            o.outline = Some(match out {
                                crate::tianz::ColumnOutline::Circle { cx: ccx, cy: ccy, r } => {
                                    crate::tianz::ColumnOutline::Circle {
                                        cx: cx + (ccx - cx) * kx,
                                        cy: cy + (ccy - cy) * ky,
                                        r: r * ((kx.abs() + ky.abs()) / 2.0),
                                    }
                                }
                                crate::tianz::ColumnOutline::Poly(pts) => {
                                    crate::tianz::ColumnOutline::Poly(
                                        pts.into_iter()
                                            .map(|(x, y)| (cx + (x - cx) * kx, cy + (y - cy) * ky))
                                            .collect(),
                                    )
                                }
                            });
                        } else {
                            o.outline = crate::tianz::column_outline_of(&o.fields);
                        }
                        scaled_pts = true;
                    }
                }
            } else if let Some(out) = o.outline.take() {
                // New/unflattened outline: scale around its own bbox center.
                let (ow, od) = out.bbox();
                if ow > 1e-6 && od > 1e-6 {
                    before_w = ow;
                    before_d = od;
                    let (cx, cy) = out.center();
                    let (kx, ky) = if current_shape == 1 {
                        let k = p.width / ow;
                        (k, k)
                    } else {
                        (p.width / ow, p.depth / od)
                    };
                    o.outline = Some(match out {
                        crate::tianz::ColumnOutline::Circle { r, .. } => {
                            crate::tianz::ColumnOutline::Circle {
                                cx,
                                cy,
                                r: (r * kx).max(1.0),
                            }
                        }
                        crate::tianz::ColumnOutline::Poly(pts) => {
                            crate::tianz::ColumnOutline::Poly(
                                pts.into_iter()
                                    .map(|(x, y)| (cx + (x - cx) * kx, cy + (y - cy) * ky))
                                    .collect(),
                            )
                        }
                    });
                    scaled_pts = true;
                } else {
                    o.outline = Some(out);
                }
            }
            let d_ang_deg = p.angle - o.edit.applied_angle_deg;
            if d_ang_deg.abs() > 1e-9 {
                if let Some(out0) = o.outline.clone() {
                    let (cx, cy) = out0.center();
                    let rad = d_ang_deg.to_radians();
                    let (cs, sn) = (rad.cos(), rad.sin());
                    let rot_pt = |x: f64, y: f64| (cx + (x - cx) * cs - (y - cy) * sn, cy + (x - cx) * sn + (y - cy) * cs);
                    for (name, pt) in crate::tianz::column_point_entries(&o.fields) {
                        let (nx, ny) = rot_pt(pt[0], pt[1]);
                        o.fields.insert(name, serde_json::json!([nx, ny]));
                    }
                    o.outline = Some(match out0 {
                        crate::tianz::ColumnOutline::Circle { cx: ccx, cy: ccy, r } => {
                            let (nx, ny) = rot_pt(ccx, ccy);
                            crate::tianz::ColumnOutline::Circle { cx: nx, cy: ny, r }
                        }
                        crate::tianz::ColumnOutline::Poly(pts) => crate::tianz::ColumnOutline::Poly(
                            pts.into_iter().map(|(x, y)| rot_pt(x, y)).collect(),
                        ),
                    });
                    o.edit.applied_angle_deg = p.angle;
                }
            }
            o.edit.base_faces_moved = false;
            o.modified = true;
            let pt_note = if scaled_pts {
                "截面顶点坐标已同步改写（原生 o*_pt* 字段/轮廓几何）"
            } else {
                "截面顶点未平铺解码，仅柱高落字段"
            };
            Ok(format!(
                "已写入对象模型：{} 柱高 {:.0}→{:.0}，横向 {:.0}→{:.0}，纵向 {:.0}→{:.0}，累计转角 {:.1}°；{}（材料未映射）",
                o.handle,
                before_h.unwrap_or(0.0),
                p.height,
                before_w,
                p.width,
                before_d,
                if current_shape == 1 { p.width } else { p.depth },
                o.edit.applied_angle_deg,
                pt_note
            ))
        }
        ActiveDialog::Stair(p) => {
            if o.class != "TCH_RECTSTAIR" {
                return Err(format!(
                    "双跑楼梯绑定不匹配：当前选中是 {}，不是 TCH_RECTSTAIR 楼梯对象；可点参数框「放置新楼梯」在画布生成双跑楼梯平面几何",
                    o.class
                ));
            }
            if p.riser <= 0.0 || p.tread <= 0.0 || p.first <= 0 || p.second < 0 || p.flight <= 0.0 {
                return Err("踏步高/宽/梯段宽必须大于 0，一跑/二跑步数非法".into());
            }

            let (br, bt, b1, b2) = (
                field_f64(o, "d138"), field_f64(o, "d140"),
                field_f64(o, "u178"), field_f64(o, "u179"),
            );
            for (k, v) in [
                ("d138", Value::from(p.riser)),
                ("d140", Value::from(p.tread)),
                ("u178", Value::from(p.first as i64)),
                ("u179", Value::from(p.second as i64)),
                ("d148", Value::from(p.flight)),
                ("d150", Value::from(p.flight)),
            ] {
                if o.fields.contains_key(k) {
                    o.fields.insert(k.to_string(), v);
                }
            }
            o.modified = true;
            Ok(format!(
                "已写入原生楼梯模型：{} 踏步高 {:.0}→{:.0}，踏步宽 {:.0}→{:.0}，一跑 {:.0}→{}，二跑 {:.0}→{}，梯段宽 {:.0}（d138/d140/u178/u179/d148/d150；层高/平台等用于几何预览）",
                o.handle, br.unwrap_or(0.0), p.riser, bt.unwrap_or(0.0), p.tread,
                b1.unwrap_or(0.0), p.first, b2.unwrap_or(0.0), p.second, p.flight
            ))
        }
    }
}

fn footer(ui: &mut egui::Ui, source: &str, prefill: Option<&str>) {
    ui.separator();
    if let Some(note) = prefill {
        ui.label(egui::RichText::new(note).small().color(TEXT));
    }
    ui.label(
        egui::RichText::new(source.to_string())
            .small()
            .color(TEXT_WEAK),
    );
    ui.label(
        egui::RichText::new("修改同步画布与原生 DWG 内存文档（标 ● 已改），点左侧「另存 DWG」写出副本，不覆盖原图")
            .small()
            .color(ACCENT),
    );
}

pub fn primary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let text = egui::RichText::new(label)
        .strong()
        .color(if enabled { INK } else { TEXT_WEAK });
    let button = egui::Button::new(text).fill(if enabled { ACCENT } else { ROW_BG });
    ui.add_enabled(enabled, button).clicked()
}

fn preset_column(ui: &mut egui::Ui, title: &str, current: f64, on_pick: &mut dyn FnMut(f64)) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(title).small().color(TEXT_WEAK));
        for preset in WALL_WIDTH_PRESETS {
            let selected = (current - preset).abs() < 1e-6;
            let text = egui::RichText::new(format!("{preset:.0}")).color(if selected { INK } else { TEXT });
            let button = egui::Button::new(text)
                .fill(if selected { ACCENT } else { egui::Color32::TRANSPARENT })
                .min_size(egui::vec2(32.0, 16.0));
            if ui.add(button).clicked() {
                on_pick(preset);
            }
        }
    });
}

fn wall_dialog(
    ui: &mut egui::Ui,
    p: &mut WallParams,
    objects: &[TchObject],
    selected: Option<usize>,
    apply: &mut bool,
    place: &mut bool,
) {
    let sel = selected_object(objects, selected);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut p.tab, 0, "墙体");
        ui.selectable_value(&mut p.tab, 1, "玻璃幕");
    });
    ui.separator();
    if p.tab == 1 {
        ui.label("玻璃幕（TCH_CURTAIN_WALL）：TDbCurtainWall = TDbWall + 扩展，已解字段：");
        match sel.filter(|o| o.class == "TCH_CURTAIN_WALL") {
            Some(o) => {
                egui::Grid::new("curtain_fields")
                    .num_columns(2)
                    .spacing([10.0, 4.0])
                    .show(ui, |ui| {
                        for key in ["cw_v", "cw_s", "cw_450", "cw_d458", "cw_n3d0", "cw_n410"] {
                            if let Some(text) = o.field_text(key) {
                                row(ui, key, &text);
                            }
                        }
                        if let Some(w) = &o.wall {
                            row(ui, "左侧宽/右侧宽", &format!("{:.0} / {:.0}", w.faces[0], w.faces[1]));
                            row(ui, "墙高", &format!("{:.0}", w.height));
                        }
                    });
            }
            None => {
                ui.label(
                    egui::RichText::new("选中对象不是 TCH_CURTAIN_WALL；玻璃幕参数页尚无编辑项。")
                        .color(TEXT_WEAK),
                );
            }
        }
        footer(ui, "03-draw-wall-dialog.png 玻璃幕页签 + TDbCurtainWall 字段", p.prefill.as_deref());
        return;
    }

    let mut left = p.left;
    let mut right = p.right;
    ui.horizontal_top(|ui| {
        preset_column(ui, "左宽预设", p.left, &mut |v| left = v);
        preset_column(ui, "右宽预设", p.right, &mut |v| right = v);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label("左宽");
                ui.add(egui::DragValue::new(&mut left).speed(10.0).range(0.0..=5000.0));
                ui.label("右宽");
                ui.add(egui::DragValue::new(&mut right).speed(10.0).range(0.0..=5000.0));
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("墙宽").color(TEXT));
                ui.label(egui::RichText::new(format!("{:.0}", left + right)).color(TEXT).strong());
            });
            ui.horizontal(|ui| {
                ui.label("墙高");
                ui.add(egui::DragValue::new(&mut p.height).speed(50.0).range(0.0..=100_000.0));
            });
            ui.horizontal(|ui| {
                ui.label("底高");
                ui.add(egui::DragValue::new(&mut p.base).speed(10.0).range(-100_000.0..=100_000.0));
            });
            ui.horizontal(|ui| {
                ui.label("材料");
                egui::ComboBox::from_id_salt("wall_material")
                    .selected_text(WALL_MATERIALS[p.material])
                    .show_ui(ui, |ui| {
                        for (i, m) in WALL_MATERIALS.iter().enumerate() {
                            ui.selectable_value(&mut p.material, i, *m);
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label("用途");
                egui::ComboBox::from_id_salt("wall_usage")
                    .selected_text(WALL_USAGES[p.usage])
                    .show_ui(ui, |ui| {
                        for (i, m) in WALL_USAGES.iter().enumerate() {
                            ui.selectable_value(&mut p.usage, i, *m);
                        }
                    });
                ui.label("防火");
                egui::ComboBox::from_id_salt("wall_fire")
                    .selected_text(WALL_FIRE[p.fire])
                    .show_ui(ui, |ui| {
                        for (i, m) in WALL_FIRE.iter().enumerate() {
                            ui.selectable_value(&mut p.fire, i, *m);
                        }
                    });
            });
        });
    });
    p.left = left;
    p.right = right;
    let is_wall = sel.is_some_and(|o| matches!(o.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL"));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(is_wall, egui::Button::new("从选中墙取值"))
            .clicked()
        {
            p.set_from(sel);
        }
        if primary_button(ui, "应用到选中对象", is_wall) {
            *apply = true;
        }
        if ui.button("放置新墙").clicked() {
            *place = true;
        }
    });
    footer(
        ui,
        "绘制墙体：左宽/右宽/墙高 ↔ blob 面宽标量/height；应用即改画布并重编码原生 DWG（另存副本生效）；放置新墙在画布连续取点",
    
        p.prefill.as_deref(),
    );
}

fn opening_dialog(
    ui: &mut egui::Ui,
    p: &mut OpeningParams,
    objects: &[TchObject],
    selected: Option<usize>,
    apply: &mut bool,
    place: &mut bool,
) {
    let sel = selected_object(objects, selected);
    egui::Grid::new("opening_grid")
        .num_columns(4)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("编号");
            ui.add(egui::TextEdit::singleline(&mut p.number).desired_width(64.0));
            ui.label("类型");
            egui::ComboBox::from_id_salt("opening_kind")
                .selected_text(OPENING_TYPES[p.kind])
                .show_ui(ui, |ui| {
                    for (i, t) in OPENING_TYPES.iter().enumerate() {
                        ui.selectable_value(&mut p.kind, i, *t);
                    }
                });
            ui.end_row();

            ui.label("门宽");
            ui.add(egui::DragValue::new(&mut p.width).speed(10.0).range(0.0..=10_000.0));
            ui.label("门高");
            ui.add(egui::DragValue::new(&mut p.height).speed(10.0).range(0.0..=10_000.0));
            ui.end_row();

            ui.label("门槛高");
            ui.add(egui::DragValue::new(&mut p.sill).speed(10.0).range(0.0..=10_000.0));
            ui.label("距");
            ui.add(egui::DragValue::new(&mut p.distance).speed(10.0).range(0.0..=100_000.0));
            ui.end_row();

            ui.label("个数");
            ui.add(egui::DragValue::new(&mut p.count).speed(1).range(1..=99));
            ui.horizontal(|ui| {
                if ui.selectable_label(p.show_table, "查表").clicked() {
                    p.show_table = !p.show_table;
                }
                if ui.button("收藏").clicked() {
                    let entry = (p.kind.min(1), p.width, p.height, p.sill);
                    if !p.favorites.contains(&entry) {
                        p.favorites.push(entry);
                    }
                }
            });
            ui.end_row();
        });

    if p.show_table {
        // 查表: the opening sizes present in the loaded drawing + session favorites.
        let mut entries: Vec<(usize, f64, f64, f64)> = objects
            .iter()
            .filter(|o| o.class == "TCH_OPENING")
            .filter_map(|o| {
                Some((
                    if field_f64(o, "kind") == Some(1.0) { 1 } else { 0 },
                    field_f64(o, "width")?,
                    field_f64(o, "height")?,
                    field_f64(o, "insert_z").unwrap_or(0.0),
                ))
            })
            .collect();
        entries.extend(p.favorites.iter().copied());
        entries.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                .then(a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
        });
        entries.dedup();
        ui.separator();
        ui.label(
            egui::RichText::new(format!(
                "查表：图纸中的门窗 + 本会话收藏（{} 项，点击填入）",
                entries.len()
            ))
            .small()
            .color(TEXT_WEAK),
        );
        egui::ScrollArea::vertical()
            .id_salt("opening_table")
            .max_height(110.0)
            .show(ui, |ui| {
                for (kind, width, height, sill) in entries {
                    let label = format!(
                        "{}  {width:.0}×{height:.0}  门槛 {sill:.0}",
                        OPENING_TYPES[kind.min(OPENING_TYPES.len() - 1)]
                    );
                    if ui.selectable_label(false, label).clicked() {
                        p.kind = kind.min(1);
                        p.width = width;
                        p.height = height;
                        p.sill = sill;
                    }
                }
            });
    }

    let is_opening = sel.is_some_and(|o| o.class == "TCH_OPENING");
    ui.horizontal(|ui| {
        if ui
            .add_enabled(is_opening, egui::Button::new("从选中门窗取值"))
            .clicked()
        {
            p.set_from(sel);
        }
        if primary_button(ui, "应用到选中对象", is_opening) {
            *apply = true;
        }
        if ui.button("放置新门窗").clicked() {
            *place = true;
        }
    });
    footer(
        ui,
        "门窗参数：门宽/门高/门槛高/类型 ↔ width(d150)/height(d160)/insert_z(d158)/kind(u174)；应用写原生对象与画布；放置新门窗点选墙自动吸附",
        p.prefill.as_deref(),
    );
}

fn column_dialog(
    ui: &mut egui::Ui,
    p: &mut ColumnParams,
    objects: &[TchObject],
    selected: Option<usize>,
    apply: &mut bool,
    place: &mut bool,
) {
    let sel = selected_object(objects, selected);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut p.tab, 0, "标准柱");
        ui.selectable_value(&mut p.tab, 1, "异形柱");
    });
    ui.separator();
    if p.tab == 1 {
        match sel.filter(|o| o.class == "TCH_COLUMN") {
            Some(o) => {
                egui::Grid::new("poly_column_fields")
                    .num_columns(2)
                    .spacing([10.0, 4.0])
                    .show(ui, |ui| {
                        for key in ["n_outline", "d1d8", "d1d0", "insert_x", "insert_y"] {
                            if let Some(text) = o.field_text(key) {
                                row(ui, key, &text);
                            }
                        }
                        row(
                            ui,
                            "轮廓顶点",
                            if field_f64(o, "d1d8") == Some(2.0) {
                                "圆形（2 点）"
                            } else {
                                "多边形（o6_*/o12_* 顶点字段已解码）"
                            },
                        );
                    });
            }
            None => {
                ui.label(
                    egui::RichText::new("选中对象不是 TCH_COLUMN；异形柱（TPolyColu）参数页尚无编辑项。")
                        .color(TEXT_WEAK),
                );
            }
        }
        footer(ui, "05-column-dialog.png 异形柱页签 + TDbColumn outline", p.prefill.as_deref());
        return;
    }
    ui.horizontal(|ui| {
        ui.label("截面");
        ui.radio_value(&mut p.shape, 0, "矩形");
        ui.radio_value(&mut p.shape, 1, "圆形");
        ui.radio_value(&mut p.shape, 2, "多边");
    });
    egui::Grid::new("column_grid")
        .num_columns(4)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label(if p.shape == 1 { "直径" } else { "横向" });
            ui.add(egui::DragValue::new(&mut p.width).speed(10.0).range(1.0..=10_000.0));
            ui.label("纵向");
            ui.add_enabled(p.shape != 1, egui::DragValue::new(&mut p.depth).speed(10.0).range(1.0..=10_000.0));
            ui.end_row();
            ui.label("柱高");
            ui.add(egui::DragValue::new(&mut p.height).speed(50.0).range(0.0..=100_000.0));
            ui.label("转角");
            ui.add(egui::DragValue::new(&mut p.angle).speed(1.0).range(-360.0..=360.0));
            ui.end_row();
            ui.label("材料");
            egui::ComboBox::from_id_salt("column_material")
                .selected_text(COLUMN_MATERIALS[p.material])
                .show_ui(ui, |ui| {
                    for (i, m) in COLUMN_MATERIALS.iter().enumerate() {
                        ui.selectable_value(&mut p.material, i, *m);
                    }
                });
            ui.end_row();
        });
    if p.shape == 1 {
        p.depth = p.width;
    }
    let is_column = sel.is_some_and(|o| o.class == "TCH_COLUMN");
    ui.horizontal(|ui| {
        if ui
            .add_enabled(is_column, egui::Button::new("从选中柱取值"))
            .clicked()
        {
            p.set_from(sel);
        }
        if primary_button(ui, "应用到选中对象", is_column) {
            *apply = true;
        }
        if ui.button("放置新柱").clicked() {
            *place = true;
        }
    });
    footer(
        ui,
        "标准柱：横向/纵向改 o*_pt* 截面顶点（平面立即可见），柱高写 d1d0（竖向，平面外轮廓不变）；支持原生 DWG 写回与画布放置",
        p.prefill.as_deref(),
    );
}

fn stair_dialog(
    ui: &mut egui::Ui,
    p: &mut StairParams,
    objects: &[TchObject],
    selected: Option<usize>,
    apply: &mut bool,
    place: &mut bool,
) {
    egui::Grid::new("stair_grid")
        .num_columns(4)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("楼梯高度");
            ui.add(egui::DragValue::new(&mut p.height).speed(50.0).range(0.0..=100_000.0));
            ui.label("踏步总数");
            ui.add(egui::DragValue::new(&mut p.total).speed(1).range(1..=200));
            ui.end_row();
            ui.label("一跑");
            ui.add(egui::DragValue::new(&mut p.first).speed(1).range(1..=200));
            ui.label("二跑");
            ui.add(egui::DragValue::new(&mut p.second).speed(1).range(0..=200));
            ui.end_row();
            ui.label("踏步高");
            ui.add(egui::DragValue::new(&mut p.riser).speed(1.0).range(0.0..=1000.0));
            ui.label("踏步宽");
            ui.add(egui::DragValue::new(&mut p.tread).speed(1.0).range(0.0..=2000.0));
            ui.end_row();
            ui.label("梯间宽");
            ui.add(egui::DragValue::new(&mut p.well).speed(10.0).range(0.0..=100_000.0));
            ui.label("梯段宽");
            ui.add(egui::DragValue::new(&mut p.flight).speed(10.0).range(0.0..=100_000.0));
            ui.end_row();
            ui.label("井宽");
            ui.add(egui::DragValue::new(&mut p.gap).speed(10.0).range(0.0..=100_000.0));
            ui.label("休息平台");
            egui::ComboBox::from_id_salt("stair_platform")
                .selected_text(STAIR_PLATFORMS[p.platform.min(STAIR_PLATFORMS.len() - 1)])
                .show_ui(ui, |ui| {
                    for (i, m) in STAIR_PLATFORMS.iter().enumerate() {
                        ui.selectable_value(&mut p.platform, i, *m);
                    }
                });
            ui.end_row();
        });
    if let Some(note) = &p.prefill {
        ui.label(egui::RichText::new(note).small().color(TEXT_WEAK));
    }
    ui.horizontal(|ui| {
        ui.label("上楼位置");
        for (i, pos) in STAIR_POSITIONS.iter().enumerate() {
            ui.radio_value(&mut p.up, i, *pos);
        }
    });
    let is_stair = selected
        .and_then(|i| objects.get(i))
        .is_some_and(|o| o.class == "TCH_RECTSTAIR");
    ui.horizontal(|ui| {
        if ui.add_enabled(is_stair, egui::Button::new("从选中楼梯取值")).clicked() {
            p.set_from(selected.and_then(|i| objects.get(i)));
        }
        if primary_button(ui, "应用到选中楼梯", is_stair) {
            *apply = true;
        }
        if ui.button("放置新楼梯").clicked() {
            *place = true;
        }
    });
    footer(
        ui,
        "双跑楼梯：选中 TCH_RECTSTAIR 对象时可原生改写踏步高/宽/跑数/梯段宽（confirmed schema）；「放置新楼梯」在画布生成双跑平面几何（标准线段，非原生参数化楼梯实例）",
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn object(class: &str, fields: &[(&str, f64)]) -> TchObject {
        let mut map = BTreeMap::new();
        for (k, v) in fields {
            map.insert(k.to_string(), Value::from(*v));
        }
        TchObject {
            handle: "0x2A".into(),
            class: class.into(),
            layer: Some("WALL".into()),
            variant: None,
            verified: true,
            fields: map,
            anchor: None,
            wall: None,
            modified: false,
            is_new: false,
            canvas_handles: Vec::new(),
            native_handles: Vec::new(),
            outline: None,
            edit: Default::default(),
        }
    }

    #[test]
    fn catalog_carries_the_21_categories_and_428_commands() {
        let cats = catalog();
        assert_eq!(cats.len(), 21, "T20V8 面板 21 个分类（截图 02）");
        let names: Vec<&str> = cats.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "设置", "轴网柱子", "墙体", "门窗", "房间屋顶", "楼梯其他", "立面", "剖面",
                "文字表格", "尺寸标注", "符号标注", "图层控制", "工具", "图块图案", "建筑防火",
                "场地布置", "三维建模", "文件布图", "其它", "数据中心", "帮助演示"
            ]
        );
        let total: usize = cats.iter().map(|c| c.commands.len()).sum();
        assert_eq!(total, 428, "tchcmd.txt / commands.json 428 条命令");
        // Aliases are not unique in the capture (TQuickDim, Tclip, TArrow each
        // appear twice under different panel labels) — every entry is kept.
        let quick: Vec<&str> = cats
            .iter()
            .flat_map(|c| c.commands.iter())
            .filter(|x| x.command == "TquickDim" || x.command == "TQuickDim")
            .map(|x| x.label.as_str())
            .collect();
        assert_eq!(quick.len(), 2, "自由标注 / 快速标注 both map to TQuickDim");
        // The wall category mirrors screenshot 01/02: 绘制墙体 / 幕墙转换 …
        let wall = cats.iter().find(|c| c.name == "墙体").unwrap();
        assert!(wall.commands.iter().any(|c| c.label == "绘制墙体" && c.command == "TgWall"));
        assert!(wall.commands.iter().any(|c| c.command == "TConvertCurtain"));
    }

    #[test]
    fn wired_commands_map_to_their_rea_dialogs_and_object_tools() {
        assert_eq!(implemented("TgWall"), Some(DialogKind::Wall));
        assert_eq!(implemented("TChHeight"), Some(DialogKind::Wall));
        assert_eq!(implemented("TWallThick"), Some(DialogKind::Wall));
        assert_eq!(implemented("TOpening"), Some(DialogKind::Opening));
        assert_eq!(implemented("TEWPara"), Some(DialogKind::Opening));
        assert_eq!(implemented("TGColumn"), Some(DialogKind::Column));
        assert_eq!(implemented("TRStair"), Some(DialogKind::Stair));
        assert_eq!(wired("TObjinfo"), Some(WiredCommand::ObjectInfo));
        assert_eq!(wired("TObjEdit"), Some(WiredCommand::ObjectEdit));
        assert_eq!(wired("TopenAllLayer"), Some(WiredCommand::AllLayersOn));
        assert_eq!(wired("TResetAllLayer"), Some(WiredCommand::LayersDefault));
        assert_eq!(wired("TOffLayer"), Some(WiredCommand::OffSelectedLayer));
        assert_eq!(wired("TFreezeLayer"), Some(WiredCommand::FreezeSelectedLayer));
        assert_eq!(wired("TUnFreezeLayer"), Some(WiredCommand::ThawSelectedLayer));
        assert_eq!(wired("TLayerManager"), Some(WiredCommand::LayerManager));
        assert_eq!(wired("TRectAxis"), Some(WiredCommand::SymbolTool(SymTool::Place(crate::symbols::SymbolKind::Grid))));
        assert!(wired("TInplaceEdit").is_none());
        let cats = catalog();
        let count: usize = cats
            .iter()
            .flat_map(|c| c.commands.iter())
            .filter(|c| wired(&c.command).is_some())
            .count();
        assert_eq!(wired("TSaveAs"), Some(WiredCommand::ExportDxfNow));
        assert_eq!(count, 142, "142 条原生/参数/房间/2D 工具/场地/界面命令接入");
    }

    #[test]
    fn command_line_resolves_aliases_and_chinese_labels_case_insensitively() {
        assert_eq!(resolve_command("TgWall").unwrap().command, "TgWall");
        assert_eq!(resolve_command("tgwall").unwrap().command, "TgWall");
        assert_eq!(resolve_command("TOpening").unwrap().label, "门窗");
        assert_eq!(resolve_command("绘制墙体").unwrap().command, "TgWall");
        assert_eq!(resolve_command(" 改高度 ").unwrap().command, "TChHeight");
        assert!(resolve_command("PLINE").is_none(), "CAD command falls through to CadApp");
        assert!(resolve_command("").is_none());
    }

    #[test]
    fn canvas_pick_prefers_the_wall_segment_and_uses_tolerance() {
        let mut wall = object("TCH_WALL", &[]);
        wall.wall = Some(palpa_dwg::wallgeom::WallGeom {
            start: [0.0, 0.0, 0.0],
            end: [6000.0, 0.0, 0.0],
            height: 3000.0,
            faces: [100.0, 100.0],
            flags: 0,
        });
        let mut opening = object("TCH_OPENING", &[("insert_x", 3000.0), ("insert_y", 400.0)]);
        opening.handle = "0x2B".into();
        opening.anchor = Some((3000.0, 400.0));
        let objects = vec![wall, opening];
        // Near the wall axis, away from the opening anchor → wall wins.
        assert_eq!(pick_object(&objects, 1000.0, 80.0, 200.0), Some(0));
        // Near the opening anchor → opening wins.
        assert_eq!(pick_object(&objects, 3020.0, 420.0, 200.0), Some(1));
        // Outside tolerance → nothing.
        assert_eq!(pick_object(&objects, 1000.0, 900.0, 200.0), None);
    }

    #[test]
    fn apply_dialog_updates_wall_opening_and_column_in_memory_with_evidence() {
        let mut wall = object("TCH_WALL", &[]);
        wall.wall = Some(palpa_dwg::wallgeom::WallGeom {
            start: [0.0, 0.0, 0.0],
            end: [3000.0, 0.0, 0.0],
            height: 3000.0,
            faces: [0.0, 100.0],
            flags: 0,
        });
        let mut p = WallParams::from_selection(Some(&wall));
        p.left = 50.0;
        p.right = 200.0;
        p.height = 3600.0;
        let msg = apply_dialog(&ActiveDialog::Wall(p), &mut wall).unwrap();
        assert!(msg.contains("左宽 0.0→50.0"), "{msg}");
        assert!(wall.modified);
        let w = wall.wall.as_ref().unwrap();
        assert_eq!((w.faces, w.height), ([50.0, 200.0], 3600.0));
        // Invalid wall (both faces zero) is refused and leaves the object untouched.
        let mut bad = WallParams::default();
        bad.left = 0.0;
        bad.right = 0.0;
        let err = apply_dialog(&ActiveDialog::Wall(bad), &mut wall).unwrap_err();
        assert!(err.contains("墙宽"), "{err}");

        let mut opening = object(
            "TCH_OPENING",
            &[("kind", 0.0), ("width", 900.0), ("height", 2100.0), ("insert_z", 0.0), ("insert_x", 100.0), ("insert_y", 200.0)],
        );
        let mut op = OpeningParams::from_selection(Some(&opening));
        op.width = 1000.0;
        op.height = 2200.0;
        op.sill = 50.0;
        apply_dialog(&ActiveDialog::Opening(op), &mut opening).unwrap();
        assert!(opening.modified);
        assert_eq!(field_f64(&opening, "width"), Some(1000.0));
        assert_eq!(field_f64(&opening, "height"), Some(2200.0));
        assert_eq!(field_f64(&opening, "insert_z"), Some(50.0));
        // kind 0=普通门 only; 电梯门/墙洞 refused until mapped.
        let mut elevator = OpeningParams::default();
        elevator.kind = 2;
        let err = apply_dialog(&ActiveDialog::Opening(elevator), &mut opening).unwrap_err();
        assert!(err.contains("电梯门"), "{err}");
        // Opening dialog refuses a wall object (no type confusion).
        let err = apply_dialog(&ActiveDialog::Opening(OpeningParams::default()), &mut wall).unwrap_err();
        assert!(err.contains("不是门窗"), "{err}");

        let mut column = object("TCH_COLUMN", &[("d1d0", 3000.0), ("d1d8", 0.0), ("n_outline", 6.0)]);
        for (i, (x, y)) in [(0.0, 0.0), (600.0, 0.0), (600.0, 600.0), (0.0, 600.0), (0.0, 300.0), (300.0, 300.0)].iter().enumerate() {
            column.fields.insert(format!("o6_pt{}", i + 1), serde_json::json!([x, y]));
        }
        column.outline = crate::tianz::column_outline_of(&column.fields);
        let mut cp = ColumnParams::from_selection(Some(&column));
        cp.height = 4200.0;
        cp.width = 1200.0;
        cp.depth = 900.0;
        apply_dialog(&ActiveDialog::Column(cp), &mut column).unwrap();
        assert_eq!(field_f64(&column, "d1d0"), Some(4200.0));
        assert!(column.modified);
        let out = column.outline.as_ref().unwrap().bbox();
        assert!((out.0 - 1200.0).abs() < 1e-6 && (out.1 - 900.0).abs() < 1e-6, "scaled outline span {out:?}");
        // Changing the section shape is refused (no writable outline fields yet).
        let mut wrong = ColumnParams::from_selection(Some(&column));
        wrong.shape = 1;
        let err = apply_dialog(&ActiveDialog::Column(wrong), &mut column).unwrap_err();
        assert!(err.contains("截面形状"), "{err}");
        // Stair has no bound TCH object yet.
        let err = apply_dialog(&ActiveDialog::Stair(StairParams::default()), &mut column).unwrap_err();
        assert!(err.contains("双跑楼梯"), "{err}");
    }

    #[test]
    fn width_presets_and_dialog_defaults_match_the_rea_screenshots() {
        assert_eq!(WALL_WIDTH_PRESETS, [0.0, 60.0, 120.0, 180.0, 200.0, 240.0, 300.0, 360.0]);
        let wall = WallParams::default();
        assert_eq!(wall.left + wall.right, 240.0, "墙宽 240");
        assert_eq!(wall.height, 3000.0, "墙高 3000");
        assert_eq!(wall.base, 0.0, "底高 0");
        assert_eq!(WALL_MATERIALS[wall.material], "砖");
        assert_eq!(WALL_USAGES[wall.usage], "内墙");
        assert_eq!(WALL_FIRE[wall.fire], "A级");

        let opening = OpeningParams::default();
        assert_eq!(OPENING_TYPES[opening.kind], "普通门");
        assert_eq!((opening.width, opening.height, opening.sill), (900.0, 2100.0, 0.0));
        assert_eq!((opening.distance, opening.count), (300.0, 1));

        let column = ColumnParams::default();
        assert_eq!((column.width, column.depth, column.height), (600.0, 600.0, 3000.0));
        assert_eq!(COLUMN_MATERIALS[column.material], "钢筋砼");
        assert_eq!(column.angle, 0.0);

        let stair = StairParams::default();
        assert_eq!(
            (stair.height, stair.total, stair.first, stair.second),
            (3000.0, 20, 10, 10)
        );
        assert_eq!((stair.riser, stair.tread), (150.0, 270.0));
        assert_eq!((stair.well, stair.flight, stair.gap), (2560.0, 1230.0, 100.0));
    }

    #[test]
    fn wall_properties_use_autocad_field_names_from_the_properties_panel() {
        let mut o = object("TCH_WALL", &[]);
        o.wall = Some(palpa_dwg::wallgeom::WallGeom {
            start: [0.0, 0.0, 0.0],
            end: [6000.0, 0.0, 0.0],
            height: 3000.0,
            faces: [0.0, 100.0],
            flags: 0,
        });
        let groups = property_groups(&o);
        let data = &groups.iter().find(|(g, _)| *g == "数据").unwrap().1;
        let get = |k: &str| data.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("左侧宽"), Some("0.000"));
        assert_eq!(get("右侧宽"), Some("100.000"));
        assert_eq!(get("墙高"), Some("3000.000"));
        assert_eq!(get("墙长"), Some("6000.000"));
        assert_eq!(type_label(&o), "墙");

        let p = WallParams::from_selection(Some(&o));
        assert_eq!((p.left, p.right, p.height), (0.0, 100.0, 3000.0));
        assert!(p.prefill.as_deref().unwrap().contains("0x2A"));
    }

    #[test]
    fn opening_and_column_properties_map_to_tdb_fields() {
        let opening = object(
            "TCH_OPENING",
            &[
                ("kind", 1.0),
                ("width", 900.0),
                ("height", 2100.0),
                ("insert_z", 0.0),
                ("insert_x", 1000.0),
                ("insert_y", 2500.0),
                ("rotation", std::f64::consts::FRAC_PI_2),
            ],
        );
        assert_eq!(type_label(&opening), "窗");
        let groups = property_groups(&opening);
        let data = &groups.iter().find(|(g, _)| *g == "数据").unwrap().1;
        let get = |k: &str| data.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("类型"), Some("普通窗"));
        assert_eq!(get("窗宽"), Some("900.000"));
        assert_eq!(get("窗高"), Some("2100.000"));
        assert_eq!(get("门槛高"), Some("0.000"));
        assert_eq!(get("转角"), Some("90.0°"));
        let p = OpeningParams::from_selection(Some(&opening));
        assert_eq!((p.width, p.height, p.sill, p.kind), (900.0, 2100.0, 0.0, 1));

        let column = object(
            "TCH_COLUMN",
            &[("d1d0", 3000.0), ("d1d8", 2.0), ("n_outline", 2.0), ("insert_x", 0.0), ("insert_y", 0.0)],
        );
        assert_eq!(type_label(&column), "柱");
        let groups = property_groups(&column);
        let data = &groups.iter().find(|(g, _)| *g == "数据").unwrap().1;
        let get = |k: &str| data.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("柱高"), Some("3000.000"));
        assert_eq!(get("类型"), Some("圆形柱"));
        let c = ColumnParams::from_selection(Some(&column));
        assert_eq!((c.height, c.shape), (3000.0, 1));
    }

    fn wall_geom(sx: f64, sy: f64, ex: f64, ey: f64, half: f64) -> palpa_dwg::wallgeom::WallGeom {
        palpa_dwg::wallgeom::WallGeom {
            start: [sx, sy, 0.0],
            end: [ex, ey, 0.0],
            height: 3000.0,
            faces: [half, half],
            flags: 0,
        }
    }

    #[test]
    fn pick_object_uses_geometry_and_room_polygon() {
        // Room polygon 0..4000 x 0..3000 with its anchor at the far corner:
        // clicking in the middle must still select the room.
        let mut room = object("TCH_SPACE", &[]);
        room.anchor = Some((3900.0, 2900.0));
        room.fields.insert(
            "poly1b0".into(),
            serde_json::json!({
                "pts": [{"xy":[0.0,0.0]},{"xy":[4000.0,0.0]},{"xy":[4000.0,3000.0]},{"xy":[0.0,3000.0]}]
            }),
        );
        // Wall axis y = 2600 from x = 0..6000, faces ±100.
        let mut wall = object("TCH_WALL", &[]);
        wall.wall = Some(wall_geom(0.0, 2600.0, 6000.0, 2600.0, 100.0));
        // Window inside the wall at (2000, 2600), width 900, depth 200, rotation 0.
        let mut win = object("TCH_OPENING", &[("width", 900.0), ("depth", 200.0), ("rotation", 0.0)]);
        win.anchor = Some((2000.0, 2600.0));

        let objs = vec![room, wall, win];
        // Inside the room, far from every anchor → room.
        let hit = pick_object(&objs, 1500.0, 1200.0, 120.0).unwrap();
        assert_eq!(objs[hit].class, "TCH_SPACE", "click inside room picks the room");
        // On the window's centre line → opening, not the wall it sits in.
        let hit = pick_object(&objs, 2000.0, 2600.0, 120.0).unwrap();
        assert_eq!(objs[hit].class, "TCH_OPENING", "door/window frame wins over its wall");
        // Far along the wall, away from the opening → wall.
        let hit = pick_object(&objs, 5000.0, 2601.0, 120.0).unwrap();
        assert_eq!(objs[hit].class, "TCH_WALL");
        // Nothing within tolerance → None (used to clear the selection).
        assert!(pick_object(&objs, 1500.0, 9000.0, 120.0).is_none());
    }
}
