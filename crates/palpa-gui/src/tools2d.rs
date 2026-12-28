//! Click-placed 2D generators: 剖面局部构件（分组 10）与场地布置（分组 15）。
//!
//! Every tool is an honest standard-CAD geometry generator (LINE / CIRCLE / TEXT
//! primitives written through `symbols::emit` to the canvas and the native
//! `CadDocument`), not a Tianzheng parametric native object. Tools take 1–3
//! clicks with a small parameter set (defaults + one dialog window).

use crate::symbols::{emit, Prim, SymInstance, SymParams, SymbolKind};
use palpa_cad::doc::Drawing;
use palpa_dwg::writeback;

#[derive(Clone, Copy, Debug)]
pub struct FieldSpec {
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

const fn fd(label: &'static str, unit: &'static str, min: f64, max: f64, step: f64) -> FieldSpec {
    FieldSpec { label, unit, min, max, step }
}

#[derive(Clone, Debug)]
pub struct ToolParams {
    pub nums: [f64; 4],
    pub text: String,
}

#[derive(Clone, Copy, Debug)]
pub struct ToolSpec {
    pub alias: &'static str,
    pub title: &'static str,
    pub layer: &'static str,
    pub clicks: u8,
    pub prompt: &'static str,
    pub fields: &'static [FieldSpec],
    pub defaults: [f64; 4],
    pub text_label: Option<&'static str>,
    pub default_text: &'static str,
}

impl ToolSpec {
    pub fn params(&self) -> ToolParams {
        ToolParams { nums: self.defaults, text: self.default_text.to_string() }
    }
}

pub const L_SECT: &str = "PALPA_SECT";
pub const L_SITE: &str = "SITE";
pub const L_REDLINE: &str = "SITE_REDLINE";
pub const L_ROAD: &str = "SITE_ROAD";
pub const L_PARKING: &str = "SITE_PARKING";
pub const L_TREE: &str = "SITE_TREE";
pub const L_COORD: &str = "SITE_COORD";
pub const L_LEGEND: &str = "SITE_LEGEND";

const F_THICK: &[FieldSpec] = &[fd("厚度", "mm", 20.0, 2000.0, 10.0)];
const F_SLAB: &[FieldSpec] = &[
    fd("板厚", "mm", 40.0, 1000.0, 10.0),
    fd("板宽", "mm", 200.0, 4000.0, 50.0),
];
const F_SLAB_THICK: &[FieldSpec] = &[fd("板厚", "mm", 40.0, 1000.0, 10.0)];
const F_BEAM: &[FieldSpec] = &[fd("梁高", "mm", 100.0, 3000.0, 50.0)];
const F_WIN: &[FieldSpec] = &[
    fd("窗宽", "mm", 300.0, 6000.0, 50.0),
    fd("窗高", "mm", 300.0, 6000.0, 50.0),
    fd("窗台高", "mm", 0.0, 3000.0, 50.0),
];
const F_LINTEL: &[FieldSpec] = &[fd("过梁高", "mm", 60.0, 1200.0, 10.0)];
const F_EAVES: &[FieldSpec] = &[
    fd("檐口高", "mm", 100.0, 2000.0, 20.0),
    fd("挑出", "mm", 0.0, 3000.0, 50.0),
];
const F_SSTAIR: &[FieldSpec] = &[
    fd("踏步高", "mm", 100.0, 300.0, 5.0),
    fd("踏步宽", "mm", 150.0, 400.0, 5.0),
    fd("梯板厚", "mm", 60.0, 600.0, 10.0),
];
const F_RAIL: &[FieldSpec] = &[
    fd("栏杆高", "mm", 400.0, 2000.0, 50.0),
    fd("立杆间距", "mm", 60.0, 600.0, 10.0),
];
const F_HAND: &[FieldSpec] = &[
    fd("扶手高", "mm", 300.0, 1500.0, 50.0),
    fd("扶手直径", "mm", 20.0, 150.0, 5.0),
];
const F_BALUSTER: &[FieldSpec] = &[
    fd("栏板高", "mm", 300.0, 1500.0, 50.0),
    fd("栏板厚", "mm", 40.0, 400.0, 10.0),
];
const F_CURVETEXT: &[FieldSpec] = &[fd("字高", "mm", 80.0, 2000.0, 20.0)];
const F_LSTAIR: &[FieldSpec] = &[
    fd("梯段宽", "mm", 600.0, 4000.0, 50.0),
    fd("踏步宽", "mm", 180.0, 400.0, 5.0),
    fd("踏步高", "mm", 100.0, 300.0, 5.0),
    fd("级数", "级", 2.0, 40.0, 1.0),
];
const F_BUBBLE: &[FieldSpec] = &[fd("圆半径", "mm", 100.0, 3000.0, 50.0)];
const F_ROAD: &[FieldSpec] = &[
    fd("路宽", "mm", 1500.0, 40000.0, 500.0),
    fd("中心线虚距", "mm", 500.0, 4000.0, 100.0),
];
const F_ELEV: &[FieldSpec] = &[
    fd("标高值", "m", -100.0, 300.0, 0.05),
    fd("符号半宽", "mm", 100.0, 800.0, 10.0),
];
const F_GRADE: &[FieldSpec] = &[fd("坡度", "%", 0.1, 30.0, 0.1)];
const F_RAMP: &[FieldSpec] = &[fd("坡道宽", "mm", 1000.0, 20000.0, 500.0)];
const F_PARK: &[FieldSpec] = &[
    fd("车位宽", "mm", 1800.0, 4000.0, 50.0),
    fd("车位深", "mm", 3500.0, 7000.0, 100.0),
];
const F_TREE: &[FieldSpec] = &[fd("树冠半径", "mm", 200.0, 3000.0, 50.0)];
const F_TREE_GRID: &[FieldSpec] = &[
    fd("株距", "mm", 1000.0, 12000.0, 500.0),
    fd("树冠半径", "mm", 200.0, 2000.0, 50.0),
];
const F_LAND: &[FieldSpec] = &[fd("景观路宽", "mm", 500.0, 10000.0, 100.0)];
const F_GRID: &[FieldSpec] = &[
    fd("网格间距", "mm", 1000.0, 50000.0, 1000.0),
    fd("字高", "mm", 100.0, 1000.0, 50.0),
];
const F_WIND: &[FieldSpec] = &[
    fd("最大半径", "mm", 500.0, 10000.0, 100.0),
    fd("字高", "mm", 100.0, 1000.0, 50.0),
];
const F_INDEX: &[FieldSpec] = &[fd("圆半径", "mm", 150.0, 2000.0, 50.0)];
const F_PARTITION: &[FieldSpec] = &[
    fd("隔断间距", "mm", 400.0, 3000.0, 50.0),
    fd("隔断厚", "mm", 20.0, 200.0, 5.0),
];
const F_SHELF: &[FieldSpec] = &[fd("层高", "mm", 150.0, 1500.0, 50.0)];
const F_PIPE: &[FieldSpec] = &[fd("管半径", "mm", 40.0, 400.0, 10.0)];
const F_ELEVATOR: &[FieldSpec] = &[fd("门宽", "mm", 600.0, 2400.0, 50.0)];
const F_STEPW: &[FieldSpec] = &[
    fd("台阶宽", "mm", 500.0, 8000.0, 100.0),
    fd("踏步宽", "mm", 150.0, 600.0, 10.0),
];
const F_RAMP2: &[FieldSpec] = &[
    fd("坡道宽", "mm", 1000.0, 12000.0, 100.0),
    fd("坡度", "%", 0.5, 20.0, 0.5),
];
const F_BALCONY: &[FieldSpec] = &[fd("阳台进深", "mm", 500.0, 4000.0, 100.0)];
const F_ESCALATOR: &[FieldSpec] = &[
    fd("梯宽", "mm", 600.0, 2400.0, 50.0),
    fd("梯级距", "mm", 200.0, 800.0, 20.0),
];
const F_MAXIS: &[FieldSpec] = &[
    fd("梯段宽", "mm", 800.0, 3000.0, 50.0),
    fd("梯井宽", "mm", 0.0, 600.0, 20.0),
    fd("踏步宽", "mm", 180.0, 400.0, 5.0),
];
const F_MULTI: &[FieldSpec] = &[
    fd("梯段宽", "mm", 800.0, 3000.0, 50.0),
    fd("踏步宽", "mm", 180.0, 400.0, 5.0),
    fd("梯井宽", "mm", 0.0, 600.0, 20.0),
    fd("跑数", "跑", 2.0, 4.0, 1.0),
];
const F_OUTLNA: &[FieldSpec] = &[fd("散水宽", "mm", 300.0, 3000.0, 50.0)];
const F_LINEPAT: &[FieldSpec] = &[
    fd("图案间距", "mm", 200.0, 4000.0, 50.0),
    fd("图案半径", "mm", 30.0, 600.0, 10.0),
];

pub const TOOLS: &[ToolSpec] = &[
    // ── 剖面局部构件（分组 10）────────────────────────────────────────────
    ToolSpec {
        alias: "sdwall", title: "画剖面墙", layer: L_SECT, clicks: 2,
        prompt: "两点定剖面墙基线（墙厚取参数）", fields: F_THICK, defaults: [240.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "sdfloor", title: "双线楼板", layer: L_SECT, clicks: 2,
        prompt: "两点定楼板长度（板厚取参数）", fields: F_SLAB_THICK, defaults: [120.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "sfloor1", title: "预制楼板", layer: L_SECT, clicks: 2,
        prompt: "两点定预制楼板长度（板厚/板宽取参数）", fields: F_SLAB, defaults: [120.0, 600.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "sbeam", title: "加剖断梁", layer: L_SECT, clicks: 2,
        prompt: "两点定梁宽/长度基线（梁高取参数）", fields: F_BEAM, defaults: [300.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TSectWin", title: "剖面门窗", layer: L_SECT, clicks: 2,
        prompt: "两点定窗的宽度基线（窗高/窗台高取参数）", fields: F_WIN, defaults: [1500.0, 1500.0, 900.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "MCGL", title: "门窗过梁", layer: L_SECT, clicks: 2,
        prompt: "两点定洞口宽度基线（过梁高取参数）", fields: F_LINTEL, defaults: [180.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "sroof", title: "剖面檐口", layer: L_SECT, clicks: 2,
        prompt: "两点定檐口下沿（檐口高/挑出取参数）", fields: F_EAVES, defaults: [300.0, 600.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TSectStair", title: "参数楼梯", layer: L_SECT, clicks: 2,
        prompt: "两点定楼梯梯段投影长度（踏步高/宽、梯板厚取参数）", fields: F_SSTAIR,
        defaults: [150.0, 270.0, 120.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "rltplib", title: "参数栏杆", layer: L_SECT, clicks: 2,
        prompt: "两点定栏杆长度（栏杆高/立杆间距取参数）", fields: F_RAIL, defaults: [1000.0, 150.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "handrail", title: "楼梯栏杆", layer: L_SECT, clicks: 2,
        prompt: "两点定扶手投影线（扶手高/直径取参数）", fields: F_HAND, defaults: [900.0, 50.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "handrail1", title: "楼梯拦板", layer: L_SECT, clicks: 2,
        prompt: "两点定栏板长度（栏板高/厚取参数）", fields: F_BALUSTER, defaults: [900.0, 100.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TLStair", title: "直线梯段", layer: "STAIR", clicks: 2,
        prompt: "两点定梯段起点→上行方向（梯段宽/踏步宽/高/级数取参数）", fields: F_LSTAIR,
        defaults: [1200.0, 270.0, 150.0, 9.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TCurveText", title: "曲线文字", layer: L_SITE, clicks: 3,
        prompt: "依次点【起点】【通过点】【终点】三点定圆弧，文字沿弧线排布", fields: F_CURVETEXT,
        defaults: [300.0, 0.0, 0.0, 0.0], text_label: Some("文字"), default_text: "曲线文字示例",
    },
    ToolSpec {
        alias: "TDriftLabel", title: "轴号示意", layer: crate::symbols::LAYER_AXIS_LABEL, clicks: 1,
        prompt: "点击轴号圈圆心", fields: F_BUBBLE, defaults: [400.0, 0.0, 0.0, 0.0],
        text_label: Some("轴号"), default_text: "1",
    },
    // ── 场地布置（分组 15）────────────────────────────────────────────────
    ToolSpec {
        alias: "DrawRedLine", title: "场地红线", layer: L_REDLINE, clicks: 2,
        prompt: "两点定用地红线矩形范围（普通闭合多段线四边）", fields: &[], defaults: [0.0; 4],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TRoad", title: "道路绘制", layer: L_ROAD, clicks: 2,
        prompt: "两点定道路中心线（路宽/虚距取参数）", fields: F_ROAD, defaults: [6000.0, 1500.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TRoadElev", title: "道路标高", layer: L_SITE, clicks: 1,
        prompt: "点击放置道路标高符号（复用标准标高符号）", fields: F_ELEV, defaults: [0.0, 300.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TRoadGrade", title: "道路坡度", layer: L_ROAD, clicks: 2,
        prompt: "两点定坡度方向（起点→终点），坡度取参数", fields: F_GRADE, defaults: [2.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TRoadWideDim", title: "路宽标注", layer: L_ROAD, clicks: 2,
        prompt: "两点定标注宽度", fields: &[], defaults: [0.0; 4], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TArcRadDim", title: "道路半径", layer: L_ROAD, clicks: 3,
        prompt: "依次点圆弧【起点】【通过点】【终点】标注半径 R", fields: &[], defaults: [0.0; 4],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TUndergroundRamp", title: "地下坡道", layer: L_ROAD, clicks: 2,
        prompt: "两点定坡道方向/长度（坡道宽取参数）", fields: F_RAMP, defaults: [4000.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TParkingSpace", title: "车位布置", layer: L_PARKING, clicks: 2,
        prompt: "两点定车位排起点→终点（沿该方向按车位宽排布）", fields: F_PARK,
        defaults: [2400.0, 5300.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TMultTree", title: "成片布树", layer: L_TREE, clicks: 2,
        prompt: "两点定布树矩形范围（株距/树冠半径取参数）", fields: F_TREE_GRID,
        defaults: [3000.0, 600.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TSingleTree", title: "任意布树", layer: L_TREE, clicks: 1,
        prompt: "点击放置树木符号（树冠半径取参数）", fields: F_TREE, defaults: [600.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "tlandscape", title: "绘景观路", layer: L_SITE, clicks: 2,
        prompt: "两点定景观路中心线（路宽取参数）", fields: F_LAND, defaults: [2000.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "tzele", title: "总图标高", layer: L_SITE, clicks: 1,
        prompt: "点击放置总图标高符号（复用标准标高符号）", fields: F_ELEV, defaults: [0.0, 300.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TCOORDGRID", title: "坐标网格", layer: L_COORD, clicks: 2,
        prompt: "两点定坐标网格矩形范围（网格间距/字高取参数）", fields: F_GRID,
        defaults: [5000.0, 250.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TWINDROSE", title: "风玫瑰", layer: L_SITE, clicks: 1,
        prompt: "点击风玫瑰圆心（8 向风频在参数框按 N,NE,E,SE,S,SW,W,NW 填写）", fields: F_WIND,
        defaults: [3000.0, 250.0, 0.0, 0.0], text_label: Some("风频 N,NE,E,SE,S,SW,W,NW"),
        default_text: "16,12,9,6,8,10,14,18",
    },
    ToolSpec {
        alias: "TLayoutLegend", title: "总平图例", layer: L_LEGEND, clicks: 1,
        prompt: "点击图例框左上角（生成标准总平面图例框）", fields: &[], defaults: [0.0; 4],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TTreeNameLable", title: "树名标注", layer: L_TREE, clicks: 1,
        prompt: "点击树木位置（树名在参数框填写）", fields: F_TREE, defaults: [300.0, 0.0, 0.0, 0.0],
        text_label: Some("树名"), default_text: "香樟",
    },
    // ── 符号标注 / 房间 / 楼梯 / 图案（补全 G 类）─────────────────────────
    ToolSpec {
        alias: "TSECTINDEX", title: "剖切索引", layer: crate::symbols::LAYER_SYM, clicks: 1,
        prompt: "点击剖切索引符号圆心（上下编号按「剖切号/索引号」填写，如 1/02）", fields: F_INDEX,
        defaults: [400.0, 0.0, 0.0, 0.0], text_label: Some("剖切号/索引号"), default_text: "1/02",
    },
    ToolSpec {
        alias: "TIndexDim", title: "索引图名", layer: crate::symbols::LAYER_SYM, clicks: 1,
        prompt: "点击索引圈圆心（图名在参数框填写）", fields: F_INDEX,
        defaults: [300.0, 0.0, 0.0, 0.0], text_label: Some("图名"), default_text: "节点详图",
    },
    ToolSpec {
        alias: "TApart", title: "布置隔断", layer: "ROOM_FITOUT", clicks: 2,
        prompt: "两点定隔断布置范围（隔断间距/厚取参数）", fields: F_PARTITION,
        defaults: [900.0, 60.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TClap", title: "布置隔板", layer: "ROOM_FITOUT", clicks: 2,
        prompt: "两点定隔板布置范围（层高取参数）", fields: F_SHELF, defaults: [350.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TStrm", title: "加雨水管", layer: L_SITE, clicks: 1,
        prompt: "点击雨水管位置", fields: F_PIPE, defaults: [120.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TRoofOutLet", title: "屋面排水", layer: L_SITE, clicks: 2,
        prompt: "两点定屋面矩形范围（生成屋脊线与坡向箭头）", fields: &[], defaults: [0.0; 4],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TElevator", title: "电梯", layer: "STAIR", clicks: 2,
        prompt: "两点定电梯井矩形范围（门宽取参数）", fields: F_ELEVATOR, defaults: [900.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TStep", title: "台阶", layer: "STAIR", clicks: 2,
        prompt: "两点定台阶起点→行进方向（台阶宽/踏步宽取参数）", fields: F_STEPW,
        defaults: [1500.0, 300.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TAscent", title: "坡道", layer: L_ROAD, clicks: 2,
        prompt: "两点定坡道起点→终点（坡道宽/坡度取参数）", fields: F_RAMP2,
        defaults: [3000.0, 8.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TBalcony", title: "阳台", layer: "STAIR", clicks: 2,
        prompt: "两点定阳台长度边（进深取参数）", fields: F_BALCONY, defaults: [1200.0, 0.0, 0.0, 0.0],
        text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "tdrawautostair", title: "自动扶梯", layer: "STAIR", clicks: 2,
        prompt: "两点定自动扶梯方向/长度（梯宽/梯级距取参数）", fields: F_ESCALATOR,
        defaults: [1200.0, 400.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TDrawParallelStair", title: "双分平行", layer: "STAIR", clicks: 2,
        prompt: "两点定双分平行楼梯方向/长度（梯段宽/梯井/踏步宽取参数）", fields: F_MAXIS,
        defaults: [1650.0, 100.0, 270.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TDrawDoubleMulStair", title: "双分三跑", layer: "STAIR", clicks: 2,
        prompt: "两点定双分三跑楼梯方向/长度（梯段宽/梯井/踏步宽取参数）", fields: F_MAXIS,
        defaults: [1200.0, 100.0, 270.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TDrawScissorsStair", title: "交叉楼梯", layer: "STAIR", clicks: 2,
        prompt: "两点定交叉楼梯矩形范围", fields: F_MAXIS,
        defaults: [1500.0, 100.0, 270.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TDrawCrossStair", title: "剪刀楼梯", layer: "STAIR", clicks: 2,
        prompt: "两点定剪刀楼梯矩形范围", fields: F_MAXIS,
        defaults: [1500.0, 100.0, 270.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TDrawCornerStair", title: "双分转角", layer: "STAIR", clicks: 3,
        prompt: "依次点【起点】【转角点】【终点】定 L 形转角楼梯", fields: F_MAXIS,
        defaults: [1200.0, 100.0, 270.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TDrawTriangleStair", title: "三角楼梯", layer: "STAIR", clicks: 3,
        prompt: "依次点三点定三角形楼梯范围", fields: F_MAXIS,
        defaults: [1000.0, 100.0, 270.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TMultiStair", title: "多跑楼梯", layer: "STAIR", clicks: 2,
        prompt: "两点定多跑楼梯方向/长度（梯段宽/踏步宽/梯井/跑数取参数）", fields: F_MULTI,
        defaults: [1200.0, 270.0, 100.0, 3.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TOutlna", title: "散水", layer: L_SITE, clicks: 2,
        prompt: "两点定建筑外墙矩形范围（散水宽取参数）", fields: F_OUTLNA,
        defaults: [800.0, 0.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "TLinePattern", title: "线图案", layer: L_SITE, clicks: 2,
        prompt: "两点定线图案路径（图案间距/半径取参数）", fields: F_LINEPAT,
        defaults: [600.0, 120.0, 0.0, 0.0], text_label: None, default_text: "",
    },
    ToolSpec {
        alias: "THandRail", title: "添加扶手", layer: "STAIR", clicks: 2,
        prompt: "两点定扶手走向（平面双线扶手 + 端立柱）", fields: F_RAIL,
        defaults: [900.0, 900.0, 0.0, 0.0], text_label: None, default_text: "",
    },
];

pub fn find(alias: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|t| t.alias == alias)
}

fn line(out: &mut Vec<(String, Prim)>, layer: &str, a: [f64; 2], b: [f64; 2]) {
    if (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-6 {
        out.push((layer.to_string(), Prim::Line(a, b)));
    }
}

fn add(a: [f64; 2], dx: f64, dy: f64) -> [f64; 2] {
    [a[0] + dx, a[1] + dy]
}

fn rect(out: &mut Vec<(String, Prim)>, layer: &str, p: [f64; 2], q: [f64; 2]) {
    line(out, layer, p, [q[0], p[1]]);
    line(out, layer, [q[0], p[1]], q);
    line(out, layer, q, [p[0], q[1]]);
    line(out, layer, [p[0], q[1]], p);
}

fn text(out: &mut Vec<(String, Prim)>, layer: &str, x: f64, y: f64, h: f64, s: &str) {
    out.push((layer.to_string(), Prim::Text { x, y, h, value: s.to_string() }));
}

fn center_text(out: &mut Vec<(String, Prim)>, layer: &str, x: f64, y: f64, h: f64, s: &str) {
    out.push((layer.to_string(), Prim::CenterText { cx: x, cy: y, h, value: s.to_string() }));
}

/// Unit direction and left normal of a→b, with length; errors on zero length.
fn frame(a: [f64; 2], b: [f64; 2]) -> Result<(f64, f64, f64, f64, f64), String> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = dx.hypot(dy);
    if len < 50.0 {
        return Err("两点距离太短（至少 50mm）".into());
    }
    Ok((dx / len, dy / len, -dy / len, dx / len, len))
}

fn fmt_mm(v: f64) -> String {
    format!("{:.0}", v)
}

/// Strip hatch: diagonal 45° lines inside a band of half-thickness `half` around a→b.
fn strip_hatch(
    out: &mut Vec<(String, Prim)>,
    layer: &str,
    a: [f64; 2],
    u: (f64, f64),
    n: (f64, f64),
    len: f64,
    half: f64,
    spacing: f64,
) {
    let off = (half * 2.0).max(40.0);
    let step = spacing.max(20.0);
    let mut s = step * 0.5;
    let mut guard = 0;
    while s + off <= len + 1.0 && guard < 500 {
        guard += 1;
        let p0 = [a[0] + u.0 * s - n.0 * half, a[1] + u.1 * s - n.1 * half];
        let p1 = [a[0] + u.0 * (s + off) + n.0 * half, a[1] + u.1 * (s + off) + n.1 * half];
        line(out, layer, p0, p1);
        s += step;
    }
}

/// Circle through three points → (center, radius, start_angle, end_angle going
/// through b). Returns None when collinear.
fn arc3(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64, f64, f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-9 {
        return None;
    }
    let a2 = a[0] * a[0] + a[1] * a[1];
    let b2 = b[0] * b[0] + b[1] * b[1];
    let c2 = c[0] * c[0] + c[1] * c[1];
    let ux = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let uy = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let r = (a[0] - ux).hypot(a[1] - uy);
    let ang = |p: [f64; 2]| (p[1] - uy).atan2(p[0] - ux);
    let (ta, tb, tc) = (ang(a), ang(b), ang(c));
    // Sweep from a to c that passes through b.
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
    let a_to_c = ccw(ta, tc);
    let a_to_b = ccw(ta, tb);
    let (start, sweep) = if a_to_b <= a_to_c {
        (ta, a_to_c)
    } else {
        (tc, -ccw(tc, ta))
    };
    Some(([ux, uy], r, start, start + sweep))
}

fn tree_symbol(out: &mut Vec<(String, Prim)>, layer: &str, c: [f64; 2], r: f64) {
    out.push((layer.to_string(), Prim::Circle(c[0], c[1], r)));
    let k = r * 0.55;
    line(out, layer, add(c, -k, 0.0), add(c, k, 0.0));
    line(out, layer, add(c, 0.0, -k), add(c, 0.0, k));
    // small crown scallops at 45°
    let d = k * 0.7071;
    line(out, layer, add(c, -d, -d), add(c, d, -d));
    line(out, layer, add(c, d, -d), add(c, d, d));
    line(out, layer, add(c, d, d), add(c, -d, d));
    line(out, layer, add(c, -d, d), add(c, -d, -d));
}

/// Pure generator: `(anchor, prims)` for a tool with the clicked points.
pub fn generate(
    spec: &ToolSpec,
    p: &ToolParams,
    pts: &[(f64, f64)],
) -> Result<((f64, f64), Vec<(String, Prim)>), String> {
    let need = spec.clicks as usize;
    if pts.len() < need {
        return Err(format!("{} 需要 {} 个取点", spec.title, need));
    }
    let a = [pts[0].0, pts[0].1];
    let b = if need >= 2 { [pts[1].0, pts[1].1] } else { a };
    let c = if need >= 3 { [pts[2].0, pts[2].1] } else { b };
    let layer = spec.layer;
    let mut out: Vec<(String, Prim)> = Vec::new();
    let anchor = pts[0];
    match spec.alias {
        "sdwall" | "sdfloor" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let t = p.nums[0].clamp(20.0, 2000.0);
            let half = t / 2.0;
            let u = (ux, uy);
            let n = (nx, ny);
            for side in [-half, half] {
                line(
                    &mut out,
                    layer,
                    [a[0] + nx * side, a[1] + ny * side],
                    [b[0] + nx * side, b[1] + ny * side],
                );
            }
            line(&mut out, layer, [a[0] + nx * half, a[1] + ny * half], [a[0] - nx * half, a[1] - ny * half]);
            line(&mut out, layer, [b[0] + nx * half, b[1] + ny * half], [b[0] - nx * half, b[1] - ny * half]);
            strip_hatch(&mut out, layer, a, u, n, len, half, t * 0.9);
        }
        "sfloor1" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let t = p.nums[0].clamp(40.0, 1000.0);
            let pw = p.nums[1].clamp(200.0, 4000.0);
            let half = t / 2.0;
            for side in [-half, half] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            line(&mut out, layer, [a[0] + nx * half, a[1] + ny * half], [a[0] - nx * half, a[1] - ny * half]);
            line(&mut out, layer, [b[0] + nx * half, b[1] + ny * half], [b[0] - nx * half, b[1] - ny * half]);
            let mut s = pw;
            while s < len - 1.0 {
                line(
                    &mut out,
                    layer,
                    [a[0] + ux * s + nx * half, a[1] + uy * s + ny * half],
                    [a[0] + ux * s - nx * half, a[1] + uy * s - ny * half],
                );
                s += pw;
            }
            strip_hatch(&mut out, layer, a, (ux, uy), (nx, ny), len, half, t * 0.9);
        }
        "sbeam" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let h = p.nums[0].clamp(100.0, 3000.0);
            let p1 = [a[0] + nx * h, a[1] + ny * h];
            let p2 = [b[0] + nx * h, b[1] + ny * h];
            line(&mut out, layer, a, b);
            line(&mut out, layer, p1, p2);
            line(&mut out, layer, a, p1);
            line(&mut out, layer, b, p2);
            // 剖断斜杠 at both ends
            let k = h * 0.35;
            line(&mut out, layer, [a[0] - ux * k - nx * k, a[1] - uy * k - ny * k], [a[0] + ux * k + nx * (h + k), a[1] + uy * k + ny * (h + k)]);
            line(&mut out, layer, [b[0] - ux * k - nx * k, b[1] - uy * k - ny * k], [b[0] + ux * k + nx * (h + k), b[1] + uy * k + ny * (h + k)]);
            let ac = [a[0] + nx * h / 2.0, a[1] + ny * h / 2.0];
            strip_hatch(&mut out, layer, ac, (ux, uy), (nx, ny), len, h / 2.0, h * 0.5);
        }
        "TSectWin" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let used_w = p.nums[0].clamp(300.0, 6000.0);
            let h = p.nums[1].clamp(300.0, 6000.0);
            let sill = p.nums[2].max(0.0);
            let bw = used_w.min(len);
            let base = [a[0] + nx * sill, a[1] + ny * sill];
            let q = [base[0] + ux * bw + nx * h, base[1] + uy * bw + ny * h];
            rect(&mut out, layer, base, q);
            for frac in [0.35, 0.7] {
                let p0 = [base[0] + nx * h * frac, base[1] + ny * h * frac];
                let p1 = [base[0] + ux * bw + nx * h * frac, base[1] + uy * bw + ny * h * frac];
                line(&mut out, layer, p0, p1);
            }
        }
        "MCGL" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let h = p.nums[0].clamp(60.0, 1200.0);
            let p1 = [a[0] + nx * h, a[1] + ny * h];
            let p2 = [b[0] + nx * h, b[1] + ny * h];
            line(&mut out, layer, a, b);
            line(&mut out, layer, p1, p2);
            line(&mut out, layer, a, p1);
            line(&mut out, layer, b, p2);
            let _ = (ux, uy, len);
        }
        "sroof" => {
            let (ux, uy, nx, ny, _len) = frame(a, b)?;
            let h = p.nums[0].clamp(100.0, 2000.0);
            let ov = p.nums[1].clamp(0.0, 3000.0);
            let a2 = [a[0] - ux * ov, a[1] - uy * ov];
            let b2 = [b[0] + ux * ov, b[1] + uy * ov];
            let a_top = [a2[0] + nx * h, a2[1] + ny * h];
            let b_top = [b2[0] + nx * h, b2[1] + ny * h];
            line(&mut out, layer, a2, b2); // soffit
            line(&mut out, layer, a_top, b_top); // top
            line(&mut out, layer, a2, a_top);
            line(&mut out, layer, b2, b_top);
            // drip edge
            line(&mut out, layer, add(a_top, -nx * h * 0.25, -ny * h * 0.25), add(b_top, -nx * h * 0.25, -ny * h * 0.25));
        }
        "TSectStair" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let riser = p.nums[0].clamp(100.0, 300.0);
            let tread = p.nums[1].clamp(150.0, 400.0);
            let slab = p.nums[2].clamp(60.0, 600.0);
            let n = (len / tread).round().clamp(1.0, 80.0) as usize;
            let mut prev = a;
            for i in 0..n {
                let up = [prev[0] + nx * riser, prev[1] + ny * riser];
                line(&mut out, layer, prev, up);
                let next = if i + 1 == n { b } else { [a[0] + ux * tread * (i as f64 + 1.0), a[1] + uy * tread * (i as f64 + 1.0)] };
                let right = [next[0] + nx * riser, next[1] + ny * riser];
                line(&mut out, layer, up, right);
                prev = right;
            }
            // underside slab parallel to the incline from a to b, offset -slab
            let under_a = [a[0] - nx * slab, a[1] - ny * slab];
            let top_b = [b[0] + nx * (riser * n as f64), b[1] + ny * (riser * n as f64)];
            let under_b = [top_b[0] - nx * slab, top_b[1] - ny * slab];
            line(&mut out, layer, under_a, under_b);
            line(&mut out, layer, a, under_a);
            line(&mut out, layer, top_b, under_b);
            let total_rise = riser * n as f64;
            let ramp_len = len.hypot(total_rise);
            let ru = (len / ramp_len, total_rise / ramp_len);
            let rn = (-ru.1, ru.0);
            let hc = [under_a[0] + rn.0 * slab / 2.0, under_a[1] + rn.1 * slab / 2.0];
            strip_hatch(&mut out, layer, hc, ru, rn, ramp_len, slab / 2.0, slab);
        }
        "rltplib" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let h = p.nums[0].clamp(400.0, 2000.0);
            let sp = p.nums[1].clamp(60.0, 600.0);
            let rail_d = (h * 0.05).clamp(30.0, 80.0);
            for off in [h - rail_d, h] {
                line(&mut out, layer, [a[0] + nx * off, a[1] + ny * off], [b[0] + nx * off, b[1] + ny * off]);
            }
            let n_posts = (len / sp).floor().max(1.0) as usize;
            for i in 0..=n_posts {
                let s = (i as f64 * sp).min(len);
                line(
                    &mut out,
                    layer,
                    [a[0] + ux * s, a[1] + uy * s],
                    [a[0] + ux * s + nx * (h - rail_d), a[1] + uy * s + ny * (h - rail_d)],
                );
            }
        }
        "handrail" => {
            let (ux, uy, nx, ny, _len) = frame(a, b)?;
            let h = p.nums[0].clamp(300.0, 1500.0);
            let d = p.nums[1].clamp(20.0, 150.0);
            for off in [h - d / 2.0, h + d / 2.0] {
                line(&mut out, layer, [a[0] + nx * off, a[1] + ny * off], [b[0] + nx * off, b[1] + ny * off]);
            }
            // end posts + brackets below the rail
            for base in [a, b] {
                line(&mut out, layer, base, [base[0] + nx * (h - d / 2.0), base[1] + ny * (h - d / 2.0)]);
                let inward = if base == a { 1.0 } else { -1.0 };
                let k = 80.0;
                let b0 = [base[0] + nx * (h - d / 2.0 - k), base[1] + ny * (h - d / 2.0 - k)];
                line(&mut out, layer, b0, [b0[0] + ux * inward * k * 1.2, b0[1] + uy * inward * k * 1.2]);
                line(&mut out, layer, b0, [base[0] + nx * (h - d / 2.0 - k * 0.2), base[1] + ny * (h - d / 2.0 - k * 0.2)]);
            }
        }
        "handrail1" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let h = p.nums[0].clamp(300.0, 1500.0);
            let t = p.nums[1].clamp(40.0, 400.0);
            for off in [0.0, h] {
                line(&mut out, layer, [a[0] + nx * off, a[1] + ny * off], [b[0] + nx * off, b[1] + ny * off]);
            }
            line(&mut out, layer, a, [a[0] + nx * h, a[1] + ny * h]);
            line(&mut out, layer, b, [b[0] + nx * h, b[1] + ny * h]);
            strip_hatch(&mut out, layer, a, (ux, uy), (nx, ny), len, h / 2.0, t * 1.6);
        }
        "TLStair" => {
            let (ux, uy, nx, ny, _len) = frame(a, b)?;
            let w = p.nums[0].clamp(600.0, 4000.0);
            let tread = p.nums[1].clamp(180.0, 400.0);
            let riser = p.nums[2].clamp(100.0, 300.0);
            let n = p.nums[3].round().clamp(2.0, 40.0) as usize;
            let run = tread * n as f64;
            let a0 = a;
            let a1 = [a[0] + ux * run, a[1] + uy * run];
            let b0 = [a[0] + nx * w, a[1] + ny * w];
            let b1 = [a1[0] + nx * w, a1[1] + ny * w];
            line(&mut out, layer, a0, a1);
            line(&mut out, layer, b0, b1);
            line(&mut out, layer, a0, b0);
            line(&mut out, layer, a1, b1);
            for i in 0..n {
                let s = i as f64 * tread;
                let p0 = [a[0] + ux * s, a[1] + uy * s];
                let p1 = [p0[0] + nx * w, p0[1] + ny * w];
                line(&mut out, layer, p0, p1);
            }
            // 上行方向箭头 + 文字
            let mid0 = [a[0] + ux * run * 0.2 + nx * w * 0.5, a[1] + uy * run * 0.2 + ny * w * 0.5];
            let mid1 = [a[0] + ux * run * 0.8 + nx * w * 0.5, a[1] + uy * run * 0.8 + ny * w * 0.5];
            line(&mut out, layer, mid0, mid1);
            let hk = (w * 0.12).max(80.0);
            line(&mut out, layer, mid1, [mid1[0] - ux * hk + nx * hk * 0.6, mid1[1] - uy * hk + ny * hk * 0.6]);
            line(&mut out, layer, mid1, [mid1[0] - ux * hk - nx * hk * 0.6, mid1[1] - uy * hk - ny * hk * 0.6]);
            let lbl = [a[0] + ux * run * 0.5 + nx * w * 0.72, a[1] + uy * run * 0.5 + ny * w * 0.72];
            text(&mut out, layer, lbl[0], lbl[1], 260.0, "上");
            let total_h = riser * n as f64;
            text(&mut out, layer, b0[0] + nx * 250.0, b0[1] + ny * 250.0, 220.0, &format!("{}级 {:.0}×{} 宽{:.0} 高{:.0}", n, tread, riser, w, total_h));
        }
        "TCurveText" => {
            let h = p.nums[0].clamp(80.0, 2000.0);
            let s = p.text.trim();
            if s.is_empty() {
                return Err("曲线文字内容为空".into());
            }
            let chars: Vec<char> = s.chars().collect();
            match arc3(a, b, c) {
                Some(([cx, cy], r, start, end)) => {
                    if r < 100.0 {
                        return Err("三点确定的圆弧半径过小".into());
                    }
                    let sweep = end - start;
                    let dir = if sweep >= 0.0 { 1.0 } else { -1.0 };
                    let span = sweep.abs();
                    let arc_len = r * span;
                    let need = chars.len() as f64 * h * 1.15;
                    if need > arc_len && arc_len > 1.0 {
                        return Err(format!("弧长 {:.0} mm 放不下 {} 个字（字高 {:.0}），请加大半径或减少文字", arc_len, chars.len(), h));
                    }
                    let step = h * 1.15 / r;
                    let mut ang = start + dir * (span - step * chars.len() as f64) / 2.0 + dir * step / 2.0;
                    for ch in &chars {
                        let x = cx + r * ang.cos();
                        let y = cy + r * ang.sin();
                        let rot = ang + dir * std::f64::consts::FRAC_PI_2;
                        // baseline-aligned rotated glyph: anchored at its bottom-left
                        let (bx, by) = (x - rot.cos() * h * 0.5, y - rot.sin() * h * 0.5);
                        out.push((
                            layer.to_string(),
                            Prim::RotText { x: bx, y: by, h, rot, value: ch.to_string() },
                        ));
                        ang += dir * step;
                    }
                }
                None => {
                    // collinear: place horizontally between the two extreme points
                    let minx = a[0].min(b[0]).min(c[0]);
                    let maxx = a[0].max(b[0]).max(c[0]);
                    let y = (a[1] + b[1] + c[1]) / 3.0;
                    let total = chars.len() as f64 * h * 1.15;
                    let x0 = (minx + maxx - total) / 2.0;
                    for (i, ch) in chars.iter().enumerate() {
                        text(&mut out, layer, x0 + i as f64 * h * 1.15, y, h, &ch.to_string());
                    }
                }
            }
        }
        "TDriftLabel" => {
            let r = p.nums[0].clamp(100.0, 3000.0);
            out.push((layer.to_string(), Prim::Circle(a[0], a[1], r)));
            line(&mut out, layer, [a[0] - r, a[1]], [a[0] - r * 4.0, a[1]]);
            let lbl = if p.text.trim().is_empty() { "1" } else { p.text.trim() };
            center_text(&mut out, layer, a[0], a[1], r * 0.9, lbl);
        }
        "DrawRedLine" => {
            if (b[0] - a[0]).abs() < 100.0 || (b[1] - a[1]).abs() < 100.0 {
                return Err("红线矩形范围过小".into());
            }
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            rect(&mut out, layer, lo, hi);
            // corner ticks
            let k = 600.0;
            for c0 in [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]] {
                out.push((layer.to_string(), Prim::Circle(c0[0], c0[1], k * 0.25)));
            }
            center_text(&mut out, layer, (lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (hi[1] - lo[1]).min(800.0) * 0.2, "用地红线");
        }
        "TRoad" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let w = p.nums[0].clamp(1500.0, 40000.0);
            let dash = p.nums[1].clamp(500.0, 4000.0);
            let half = w / 2.0;
            for side in [-half, half] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            // end caps (only at ends)
            line(&mut out, layer, [a[0] + nx * half, a[1] + ny * half], [a[0] - nx * half, a[1] - ny * half]);
            line(&mut out, layer, [b[0] + nx * half, b[1] + ny * half], [b[0] - nx * half, b[1] - ny * half]);
            let mut s = 0.0;
            while s < len {
                let e = (s + dash.min(1200.0)).min(len);
                line(&mut out, layer, [a[0] + ux * s, a[1] + uy * s], [a[0] + ux * e, a[1] + uy * e]);
                s += dash;
            }
        }
        "TRoadElev" | "tzele" => {
            let size = p.nums[1].clamp(100.0, 800.0);
            let sp = SymParams { val: p.nums[0], h: size, ..Default::default() };
            let (_, prims) = crate::symbols::generate(SymbolKind::Elevation, &sp, (a[0], a[1]), (a[0], a[1]))?;
            for (l, pr) in prims {
                out.push((if spec.alias == "tzele" && l == crate::symbols::LAYER_AXIS_LABEL { layer.to_string() } else { l }, pr));
            }
        }
        "TRoadGrade" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let grade = p.nums[0].clamp(0.1, 30.0);
            line(&mut out, layer, a, b);
            let head = (len * 0.04).clamp(150.0, 800.0);
            let tip = b;
            let l = [tip[0] - ux * head + nx * head * 0.5, tip[1] - uy * head + ny * head * 0.5];
            let r = [tip[0] - ux * head - nx * head * 0.5, tip[1] - uy * head - ny * head * 0.5];
            line(&mut out, layer, tip, l);
            line(&mut out, layer, tip, r);
            let mid = [a[0] + ux * len * 0.5 + nx * 350.0, a[1] + uy * len * 0.5 + ny * 350.0];
            text(&mut out, layer, mid[0], mid[1], 250.0, &format!("i={:.1}% L={:.1}m", grade, len / 1000.0));
        }
        "TRoadWideDim" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let off = 900.0;
            let p1 = [a[0] + nx * off, a[1] + ny * off];
            let p2 = [b[0] + nx * off, b[1] + ny * off];
            line(&mut out, layer, p1, p2);
            let tick = 200.0;
            line(&mut out, layer, [p1[0] - ux * tick + nx * tick, p1[1] - uy * tick + ny * tick], [p1[0] + ux * tick - nx * tick, p1[1] + uy * tick - ny * tick]);
            line(&mut out, layer, [p2[0] - ux * tick + nx * tick, p2[1] - uy * tick + ny * tick], [p2[0] + ux * tick - nx * tick, p2[1] + uy * tick - ny * tick]);
            line(&mut out, layer, a, [a[0] + nx * (off + 250.0), a[1] + ny * (off + 250.0)]);
            line(&mut out, layer, b, [b[0] + nx * (off + 250.0), b[1] + ny * (off + 250.0)]);
            center_text(&mut out, layer, (p1[0] + p2[0]) / 2.0, (p1[1] + p2[1]) / 2.0 + 180.0, 280.0, &fmt_mm(len));
            let _ = ux;
            let _ = uy;
        }
        "TArcRadDim" => {
            let Some(([cx, cy], r, start, end)) = arc3(a, b, c) else {
                return Err("三点共线，无法确定圆弧".into());
            };
            let n = 24;
            for i in 0..n {
                let t0 = start + (end - start) * i as f64 / n as f64;
                let t1 = start + (end - start) * (i as f64 + 1.0) / n as f64;
                line(&mut out, layer, [cx + r * t0.cos(), cy + r * t0.sin()], [cx + r * t1.cos(), cy + r * t1.sin()]);
            }
            // radius line from centre to midpoint of the arc (through b's angle)
            let mid = (start + end) / 2.0;
            line(&mut out, layer, [cx + r * 0.25 * mid.cos(), cy + r * 0.25 * mid.sin()], [cx + r * mid.cos(), cy + r * mid.sin()]);
            out.push((layer.to_string(), Prim::Circle(cx, cy, r * 0.02 + 30.0)));
            let lbl = [cx + r * 1.08 * mid.cos(), cy + r * 1.08 * mid.sin()];
            text(&mut out, layer, lbl[0], lbl[1], 280.0, &format!("R={:.0}", r));
        }
        "TUndergroundRamp" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let w = p.nums[0].clamp(1000.0, 20000.0);
            let half = w / 2.0;
            for side in [-half, half] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            line(&mut out, layer, [a[0] + nx * half, a[1] + ny * half], [a[0] - nx * half, a[1] - ny * half]);
            line(&mut out, layer, [b[0] + nx * half, b[1] + ny * half], [b[0] - nx * half, b[1] - ny * half]);
            let step = 1800.0_f64.min(len / 2.0).max(400.0);
            let mut s = step * 0.25;
            while s < len - 100.0 {
                let tip = [a[0] + ux * s, a[1] + uy * s];
                let w2 = half * 0.55;
                let hk = (w2 * 0.8).min(step * 0.35);
                let back = [tip[0] - ux * hk, tip[1] - uy * hk];
                line(&mut out, layer, tip, [back[0] + nx * w2, back[1] + ny * w2]);
                line(&mut out, layer, tip, [back[0] - nx * w2, back[1] - ny * w2]);
                s += step;
            }
            let mid = [a[0] + ux * len * 0.5, a[1] + uy * len * 0.5];
            center_text(&mut out, layer, mid[0], mid[1], 260.0, "地下坡道");
        }
        "TParkingSpace" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let w = p.nums[0].clamp(1800.0, 4000.0);
            let d = p.nums[1].clamp(3500.0, 7000.0);
            let count = (len / w).floor().max(1.0) as usize;
            let used = count as f64 * w;
            for i in 0..=count {
                let s = (i as f64 * w).min(used);
                line(
                    &mut out,
                    layer,
                    [a[0] + ux * s, a[1] + uy * s],
                    [a[0] + ux * s + nx * d, a[1] + uy * s + ny * d],
                );
            }
            line(&mut out, layer, a, [a[0] + nx * d, a[1] + ny * d]);
            let end = [a[0] + ux * used, a[1] + uy * used];
            line(&mut out, layer, end, [end[0] + nx * d, end[1] + ny * d]);
            for i in 0..count {
                let cx = a[0] + ux * (i as f64 + 0.5) * w + nx * d * 0.5;
                let cy = a[1] + uy * (i as f64 + 0.5) * w + ny * d * 0.5;
                center_text(&mut out, layer, cx, cy, 260.0, &format!("{}", i + 1));
            }
        }
        "TMultTree" => {
            if (b[0] - a[0]).abs() < 100.0 || (b[1] - a[1]).abs() < 100.0 {
                return Err("布树范围过小".into());
            }
            let sp = p.nums[0].clamp(1000.0, 12000.0);
            let r = p.nums[1].clamp(200.0, 2000.0);
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            let nx = ((hi[0] - lo[0]) / sp).floor() as usize + 1;
            let ny = ((hi[1] - lo[1]) / sp).floor() as usize + 1;
            if nx * ny > 4000 {
                return Err(format!("网格 {}×{} 超过 4000 株，请加大株距或缩小范围", nx, ny));
            }
            let ox = (hi[0] - lo[0] - (nx as f64 - 1.0) * sp) / 2.0;
            let oy = (hi[1] - lo[1] - (ny as f64 - 1.0) * sp) / 2.0;
            for ix in 0..nx {
                for iy in 0..ny {
                    tree_symbol(&mut out, layer, [lo[0] + ox + ix as f64 * sp, lo[1] + oy + iy as f64 * sp], r);
                }
            }
        }
        "TSingleTree" | "TTreeNameLable" => {
            let r = p.nums[0].clamp(200.0, 3000.0);
            if spec.alias == "TSingleTree" {
                tree_symbol(&mut out, layer, a, r);
            } else {
                let r0 = r.min(200.0);
                out.push((layer.to_string(), Prim::Circle(a[0], a[1], r0)));
                line(&mut out, layer, [a[0], a[1]], [a[0] + r0 * 3.0, a[1] + r0 * 3.0]);
                let name = if p.text.trim().is_empty() { "树" } else { p.text.trim() };
                text(&mut out, layer, a[0] + r0 * 3.2, a[1] + r0 * 3.1, 280.0, name);
            }
        }
        "tlandscape" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let w = p.nums[0].clamp(500.0, 10000.0);
            let half = w / 2.0;
            for side in [-half, half] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            let mut s = 2500.0;
            while s < len {
                line(
                    &mut out,
                    layer,
                    [a[0] + ux * s + nx * half, a[1] + uy * s + ny * half],
                    [a[0] + ux * s - nx * half, a[1] + uy * s - ny * half],
                );
                s += 2500.0;
            }
        }
        "TCOORDGRID" => {
            if (b[0] - a[0]).abs() < 100.0 || (b[1] - a[1]).abs() < 100.0 {
                return Err("坐标网格范围过小".into());
            }
            let sp = p.nums[0].clamp(1000.0, 50000.0);
            let th = p.nums[1].clamp(100.0, 1000.0);
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            let nx = ((hi[0] - lo[0]) / sp).floor() as usize;
            let ny = ((hi[1] - lo[1]) / sp).floor() as usize;
            if nx * ny > 20000 {
                return Err("网格过密（>20000 格），请加大间距".into());
            }
            for i in 0..=nx {
                let x = lo[0] + i as f64 * sp;
                line(&mut out, layer, [x, lo[1]], [x, hi[1]]);
                text(&mut out, layer, x + th * 0.2, lo[1] - th * 1.6, th, &format!("X={:.0}", x));
            }
            for j in 0..=ny {
                let y = lo[1] + j as f64 * sp;
                line(&mut out, layer, [lo[0], y], [hi[0], y]);
                text(&mut out, layer, lo[0] - th * 6.0, y + th * 0.2, th, &format!("Y={:.0}", y));
            }
        }
        "TWINDROSE" => {
            let rmax = p.nums[0].clamp(500.0, 10000.0);
            let th = p.nums[1].clamp(100.0, 1000.0);
            let nums: Vec<f64> = p
                .text
                .split(|c| c == ',' || c == '，' || c == ' ')
                .filter(|s| !s.trim().is_empty())
                .filter_map(|s| s.trim().parse::<f64>().ok())
                .collect();
            if nums.len() != 8 {
                return Err("风频需 8 个数：N,NE,E,SE,S,SW,W,NW（逗号分隔）".into());
            }
            let maxv = nums.iter().cloned().fold(0.0_f64, f64::max);
            if maxv <= 0.0 {
                return Err("风频全为 0".into());
            }
            let names = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
            let mut poly = Vec::new();
            for (i, v) in nums.iter().enumerate() {
                let ang = std::f64::consts::FRAC_PI_2 - i as f64 * std::f64::consts::FRAC_PI_4;
                let r = rmax * v / maxv;
                let pt = [a[0] + r * ang.cos(), a[1] + r * ang.sin()];
                poly.push(pt);
                // spoke
                line(&mut out, layer, a, [a[0] + rmax * ang.cos(), a[1] + rmax * ang.sin()]);
                text(
                    &mut out,
                    layer,
                    a[0] + (rmax + th * 1.5) * ang.cos() - th * 0.5,
                    a[1] + (rmax + th * 1.5) * ang.sin() - th * 0.5,
                    th,
                    names[i],
                );
            }
            for i in 0..8 {
                line(&mut out, layer, poly[i], poly[(i + 1) % 8]);
            }
            out.push((layer.to_string(), Prim::Circle(a[0], a[1], rmax)));
            out.push((layer.to_string(), Prim::Circle(a[0], a[1], rmax * 0.5)));
        }
        "TLayoutLegend" => {
            let w = 7000.0;
            let row = 900.0;
            let head = 1100.0;
            let rows = 4;
            let h = head + row * rows as f64;
            rect(&mut out, layer, a, [a[0] + w, a[1] - h]);
            line(&mut out, layer, [a[0], a[1] - head], [a[0] + w, a[1] - head]);
            center_text(&mut out, layer, a[0] + w / 2.0, a[1] - head * 0.5, 420.0, "总平面图例");
            for i in 0..rows {
                let y = a[1] - head - row * (i as f64 + 0.5);
                let sx = a[0] + 900.0;
                match i {
                    0 => line(&mut out, layer, [sx - 500.0, y], [sx + 500.0, y]),
                    1 => rect(&mut out, layer, [sx - 350.0, y - 400.0], [sx + 350.0, y + 400.0]),
                    2 => tree_symbol(&mut out, layer, [sx, y], 350.0),
                    _ => {
                        let sp = SymParams { val: 0.0, h: 180.0, ..Default::default() };
                        if let Ok((_, prims)) = crate::symbols::generate(SymbolKind::Elevation, &sp, (sx, y - 250.0), (sx, y - 250.0)) {
                            for (l, pr) in prims {
                                out.push((l, pr));
                            }
                        }
                    }
                }
                let labels = ["用地红线", "停车位", "乔木", "标高符号"];
                text(&mut out, layer, a[0] + 1800.0, y - 130.0, 320.0, &format!("{}. {}", i + 1, labels[i]));
            }
        }
        "TSECTINDEX" => {
            let r = p.nums[0].clamp(150.0, 2000.0);
            out.push((layer.to_string(), Prim::Circle(a[0], a[1], r)));
            line(&mut out, layer, [a[0] - r, a[1]], [a[0] + r, a[1]]);
            let txt = p.text.trim();
            let (top, bottom) = match txt.split_once('/') {
                Some((t, b)) => (t.trim(), b.trim()),
                None => (if txt.is_empty() { "1" } else { txt }, "01"),
            };
            center_text(&mut out, layer, a[0], a[1] + r * 0.30, r * 0.62, top);
            center_text(&mut out, layer, a[0], a[1] - r * 0.34, r * 0.55, bottom);
            line(&mut out, layer, [a[0] - r, a[1]], [a[0] - r * 3.2, a[1]]);
        }
        "TIndexDim" => {
            let r = p.nums[0].clamp(150.0, 2000.0);
            out.push((layer.to_string(), Prim::Circle(a[0], a[1], r)));
            line(&mut out, layer, [a[0] + r, a[1]], [a[0] + r * 6.0, a[1]]);
            line(&mut out, layer, [a[0] - r * 0.7, a[1] - r * 0.7], [a[0] + r * 0.7, a[1] + r * 0.7]);
            let title = if p.text.trim().is_empty() { "节点详图" } else { p.text.trim() };
            text(&mut out, layer, a[0] + r * 1.25, a[1] + r * 0.35, r * 0.85, title);
        }
        "TApart" => {
            if (b[0] - a[0]).abs() < 100.0 || (b[1] - a[1]).abs() < 100.0 {
                return Err("隔断范围过小".into());
            }
            let sp = p.nums[0].clamp(400.0, 3000.0);
            let th = p.nums[1].clamp(20.0, 200.0);
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            rect(&mut out, layer, lo, hi);
            let mut x = lo[0] + sp;
            while x < hi[0] - sp * 0.5 {
                line(&mut out, layer, [x - th / 2.0, lo[1]], [x - th / 2.0, hi[1]]);
                line(&mut out, layer, [x + th / 2.0, lo[1]], [x + th / 2.0, hi[1]]);
                x += sp;
            }
            center_text(&mut out, layer, (lo[0] + hi[0]) / 2.0, lo[1] - 320.0, 240.0, &format!("隔断 @{:.0} 厚{:.0}", sp, th));
        }
        "TClap" => {
            if (b[0] - a[0]).abs() < 100.0 || (b[1] - a[1]).abs() < 100.0 {
                return Err("隔板范围过小".into());
            }
            let sh = p.nums[0].clamp(150.0, 1500.0);
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            rect(&mut out, layer, lo, hi);
            let mut y = lo[1] + sh;
            while y < hi[1] - 1.0 {
                line(&mut out, layer, [lo[0], y], [hi[0], y]);
                y += sh;
            }
            center_text(&mut out, layer, (lo[0] + hi[0]) / 2.0, lo[1] - 320.0, 240.0, &format!("隔板 层高{:.0}", sh));
        }
        "TStrm" => {
            let r = p.nums[0].clamp(40.0, 400.0);
            out.push((layer.to_string(), Prim::Circle(a[0], a[1], r)));
            out.push((layer.to_string(), Prim::Circle(a[0], a[1], r * 0.55)));
            line(&mut out, layer, [a[0] + r * 0.7071, a[1] + r * 0.7071], [a[0] + r * 3.2, a[1] + r * 3.2]);
            line(&mut out, layer, [a[0] + r * 3.2, a[1] + r * 3.2], [a[0] + r * 8.0, a[1] + r * 3.2]);
            text(&mut out, layer, a[0] + r * 3.5, a[1] + r * 3.5, r * 1.3, "雨水管");
        }
        "TRoofOutLet" => {
            if (b[0] - a[0]).abs() < 200.0 || (b[1] - a[1]).abs() < 200.0 {
                return Err("屋面范围过小".into());
            }
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            rect(&mut out, layer, lo, hi);
            let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
            let cx = (lo[0] + hi[0]) / 2.0;
            let cy = (lo[1] + hi[1]) / 2.0;
            let chevron = |out: &mut Vec<(String, Prim)>, tip: [f64; 2], back: [f64; 2]| {
                let dx = back[0] - tip[0];
                let dy = back[1] - tip[1];
                let l = dx.hypot(dy).max(1.0);
                let nx = -dy / l;
                let ny = dx / l;
                let k = l * 0.18;
                let base = [tip[0] + dx * 0.3, tip[1] + dy * 0.3];
                line(out, layer, tip, [base[0] + nx * k, base[1] + ny * k]);
                line(out, layer, tip, [base[0] - nx * k, base[1] - ny * k]);
                line(out, layer, base, back);
            };
            if w >= h {
                line(&mut out, layer, [lo[0], cy], [hi[0], cy]);
                for fx in [0.25, 0.75] {
                    let x = lo[0] + w * fx;
                    chevron(&mut out, [x, cy + h * 0.36], [x, cy]);
                    chevron(&mut out, [x, cy - h * 0.36], [x, cy]);
                }
                text(&mut out, layer, lo[0] + 200.0, cy + 220.0, 240.0, "i=2%");
            } else {
                line(&mut out, layer, [cx, lo[1]], [cx, hi[1]]);
                for fy in [0.25, 0.75] {
                    let y = lo[1] + h * fy;
                    chevron(&mut out, [cx + w * 0.36, y], [cx, y]);
                    chevron(&mut out, [cx - w * 0.36, y], [cx, y]);
                }
                text(&mut out, layer, cx + 220.0, lo[1] + 200.0, 240.0, "i=2%");
            }
        }
        "TElevator" => {
            if (b[0] - a[0]).abs() < 300.0 || (b[1] - a[1]).abs() < 300.0 {
                return Err("电梯井范围过小".into());
            }
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            let door = p.nums[0].clamp(600.0, (hi[0] - lo[0]) * 0.8);
            let cx = (lo[0] + hi[0]) / 2.0;
            // outline with a door gap on the bottom edge
            line(&mut out, layer, [lo[0], lo[1]], [(cx - door / 2.0).max(lo[0]), lo[1]]);
            line(&mut out, layer, [(cx + door / 2.0).min(hi[0]), lo[1]], [hi[0], lo[1]]);
            line(&mut out, layer, [hi[0], lo[1]], [hi[0], hi[1]]);
            line(&mut out, layer, [hi[0], hi[1]], [lo[0], hi[1]]);
            line(&mut out, layer, [lo[0], hi[1]], [lo[0], lo[1]]);
            line(&mut out, layer, lo, hi);
            line(&mut out, layer, [lo[0], hi[1]], [hi[0], lo[1]]);
            center_text(&mut out, layer, cx, (lo[1] + hi[1]) / 2.0, 280.0, "电梯");
        }
        "TStep" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let w = p.nums[0].clamp(500.0, 8000.0);
            let tread = p.nums[1].clamp(150.0, 600.0);
            let n = (len / tread).round().clamp(1.0, 60.0) as usize;
            let a1 = [a[0] + nx * w, a[1] + ny * w];
            let b1 = [b[0] + nx * w, b[1] + ny * w];
            line(&mut out, layer, a, b);
            line(&mut out, layer, a1, b1);
            line(&mut out, layer, a, a1);
            line(&mut out, layer, b, b1);
            for i in 1..n {
                let s = len * i as f64 / n as f64;
                line(&mut out, layer, [a[0] + ux * s, a[1] + uy * s], [a[0] + ux * s + nx * w, a[1] + uy * s + ny * w]);
            }
            let mid0 = [a[0] + ux * len * 0.2 + nx * w * 0.5, a[1] + uy * len * 0.2 + ny * w * 0.5];
            let mid1 = [a[0] + ux * len * 0.8 + nx * w * 0.5, a[1] + uy * len * 0.8 + ny * w * 0.5];
            line(&mut out, layer, mid0, mid1);
            let hk = (w * 0.1).max(80.0);
            line(&mut out, layer, mid1, [mid1[0] - ux * hk + nx * hk * 0.6, mid1[1] - uy * hk + ny * hk * 0.6]);
            line(&mut out, layer, mid1, [mid1[0] - ux * hk - nx * hk * 0.6, mid1[1] - uy * hk - ny * hk * 0.6]);
            text(&mut out, layer, mid0[0] + nx * 120.0, mid0[1] + ny * 120.0, 240.0, &format!("{}级 踏步{:.0}", n, tread));
        }
        "TAscent" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let w = p.nums[0].clamp(1000.0, 12000.0);
            let slope = p.nums[1].clamp(0.5, 20.0);
            let half = w / 2.0;
            for side in [-half, half] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            line(&mut out, layer, [a[0] + nx * half, a[1] + ny * half], [a[0] - nx * half, a[1] - ny * half]);
            line(&mut out, layer, [b[0] + nx * half, b[1] + ny * half], [b[0] - nx * half, b[1] - ny * half]);
            let tip = [a[0] + ux * len * 0.85, a[1] + uy * len * 0.85];
            line(&mut out, layer, [a[0] + ux * len * 0.15, a[1] + uy * len * 0.15], tip);
            let hk = (w * 0.15).min(len * 0.08).max(80.0);
            line(&mut out, layer, tip, [tip[0] - ux * hk + nx * hk * 0.6, tip[1] - uy * hk + ny * hk * 0.6]);
            line(&mut out, layer, tip, [tip[0] - ux * hk - nx * hk * 0.6, tip[1] - uy * hk - ny * hk * 0.6]);
            let mid = [a[0] + ux * len * 0.5 + nx * 320.0, a[1] + uy * len * 0.5 + ny * 320.0];
            text(&mut out, layer, mid[0], mid[1], 250.0, &format!("坡道 i={:.1}%", slope));
        }
        "TBalcony" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let d = p.nums[0].clamp(500.0, 4000.0);
            let p1 = [a[0] + nx * d, a[1] + ny * d];
            let p2 = [b[0] + nx * d, b[1] + ny * d];
            line(&mut out, layer, a, b);
            line(&mut out, layer, a, p1);
            line(&mut out, layer, b, p2);
            line(&mut out, layer, p1, p2);
            let rail = 80.0;
            line(&mut out, layer, [p1[0] - nx * rail, p1[1] - ny * rail], [p2[0] - nx * rail, p2[1] - ny * rail]);
            line(&mut out, layer, a, [a[0] + nx * rail, a[1] + ny * rail]);
            line(&mut out, layer, b, [b[0] + nx * rail, b[1] + ny * rail]);
            center_text(&mut out, layer, (a[0] + b[0]) / 2.0 + nx * d * 0.5, (a[1] + b[1]) / 2.0 + ny * d * 0.5, 240.0, "阳台");
            let _ = (ux, uy, len);
        }
        "tdrawautostair" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let w = p.nums[0].clamp(600.0, 2400.0);
            let step = p.nums[1].clamp(200.0, 800.0);
            let half = w / 2.0;
            for side in [-half, half] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            line(&mut out, layer, [a[0] + nx * half, a[1] + ny * half], [a[0] - nx * half, a[1] - ny * half]);
            line(&mut out, layer, [b[0] + nx * half, b[1] + ny * half], [b[0] - nx * half, b[1] - ny * half]);
            let inner = half * 0.72;
            for side in [-inner, 0.0, inner] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            let mut s = step;
            while s < len - 1.0 {
                line(
                    &mut out,
                    layer,
                    [a[0] + ux * s + nx * inner, a[1] + uy * s + ny * inner],
                    [a[0] + ux * s - nx * inner, a[1] + uy * s - ny * inner],
                );
                s += step;
            }
            let mid0 = [a[0] + ux * len * 0.25 + nx * 250.0, a[1] + uy * len * 0.25 + ny * 250.0];
            let mid1 = [a[0] + ux * len * 0.75 + nx * 250.0, a[1] + uy * len * 0.75 + ny * 250.0];
            line(&mut out, layer, mid0, mid1);
            let hk = 180.0;
            line(&mut out, layer, mid1, [mid1[0] - ux * hk + nx * hk * 0.6, mid1[1] - uy * hk + ny * hk * 0.6]);
            line(&mut out, layer, mid1, [mid1[0] - ux * hk - nx * hk * 0.6, mid1[1] - uy * hk - ny * hk * 0.6]);
            text(&mut out, layer, a[0] + ux * len * 0.5 - nx * (half + 300.0), a[1] + uy * len * 0.5 - ny * (half + 300.0), 240.0, "自动扶梯");
        }
        "TDrawParallelStair" | "TDrawDoubleMulStair" | "TMultiStair" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let (w, gap, tread) = if spec.alias == "TMultiStair" {
                (p.nums[0], p.nums[2], p.nums[1])
            } else {
                (p.nums[0], p.nums[1], p.nums[2])
            };
            let w = w.clamp(800.0, 3000.0);
            let gap = gap.clamp(0.0, 600.0);
            let tread = tread.clamp(180.0, 400.0);
            let bands = match spec.alias {
                "TDrawParallelStair" => 2usize,
                "TDrawDoubleMulStair" => 3usize,
                _ => p.nums[3].round().clamp(2.0, 4.0) as usize,
            };
            for i in 0..bands {
                let o0 = i as f64 * (w + gap);
                let o1 = o0 + w;
                let s0 = [a[0] + nx * o0, a[1] + ny * o0];
                let s1 = [b[0] + nx * o0, b[1] + ny * o0];
                let t0 = [a[0] + nx * o1, a[1] + ny * o1];
                let t1 = [b[0] + nx * o1, b[1] + ny * o1];
                line(&mut out, layer, s0, s1);
                line(&mut out, layer, t0, t1);
                line(&mut out, layer, s0, t0);
                line(&mut out, layer, s1, t1);
                let mut s = tread;
                while s < len - 1.0 {
                    line(
                        &mut out,
                        layer,
                        [a[0] + ux * s + nx * o0, a[1] + uy * s + ny * o0],
                        [a[0] + ux * s + nx * o1, a[1] + uy * s + ny * o1],
                    );
                    s += tread;
                }
                // arrow direction alternates per flight
                let fwd = i % 2 == 0;
                let (p0, p1) = if fwd {
                    (0.2, 0.8)
                } else {
                    (0.8, 0.2)
                };
                let m0 = [a[0] + ux * len * p0 + nx * (o0 + w * 0.5), a[1] + uy * len * p0 + ny * (o0 + w * 0.5)];
                let m1 = [a[0] + ux * len * p1 + nx * (o0 + w * 0.5), a[1] + uy * len * p1 + ny * (o0 + w * 0.5)];
                line(&mut out, layer, m0, m1);
                let dir = if fwd { 1.0 } else { -1.0 };
                let hk = (w * 0.12).max(80.0);
                line(&mut out, layer, m1, [m1[0] - ux * hk * dir + nx * hk * 0.6, m1[1] - uy * hk * dir + ny * hk * 0.6]);
                line(&mut out, layer, m1, [m1[0] - ux * hk * dir - nx * hk * 0.6, m1[1] - uy * hk * dir - ny * hk * 0.6]);
            }
            text(
                &mut out,
                layer,
                a[0] + ux * len * 0.5 + nx * (bands as f64 * (w + gap) + 300.0),
                a[1] + uy * len * 0.5 + ny * (bands as f64 * (w + gap) + 300.0),
                240.0,
                &format!("{}跑 宽{:.0} 步宽{:.0}", bands, w, tread),
            );
        }
        "TDrawScissorsStair" | "TDrawCrossStair" => {
            if (b[0] - a[0]).abs() < 300.0 || (b[1] - a[1]).abs() < 300.0 {
                return Err("交叉/剪刀楼梯范围过小".into());
            }
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            let w = p.nums[0].clamp(600.0, 3000.0);
            let tread = p.nums[2].clamp(180.0, 400.0);
            rect(&mut out, layer, lo, hi);
            for (p0, p1) in [(lo, hi), ([lo[0], hi[1]], [hi[0], lo[1]])] {
                let dx = p1[0] - p0[0];
                let dy = p1[1] - p0[1];
                let l = dx.hypot(dy);
                let (nx, ny) = (-dy / l, dx / l);
                let half = w.min((hi[0] - lo[0]).min(hi[1] - lo[1]) * 0.18) / 2.0;
                let e0 = [p0[0] + nx * half, p0[1] + ny * half];
                let e1 = [p1[0] + nx * half, p1[1] + ny * half];
                let f0 = [p0[0] - nx * half, p0[1] - ny * half];
                let f1 = [p1[0] - nx * half, p1[1] - ny * half];
                line(&mut out, layer, e0, e1);
                line(&mut out, layer, f0, f1);
                line(&mut out, layer, e0, f0);
                line(&mut out, layer, e1, f1);
                let mut s = tread;
                while s < l - 1.0 {
                    let q = [p0[0] + dx * s / l, p0[1] + dy * s / l];
                    line(&mut out, layer, [q[0] + nx * half, q[1] + ny * half], [q[0] - nx * half, q[1] - ny * half]);
                    s += tread;
                }
            }
            let label = if spec.alias == "TDrawCrossStair" { "剪刀楼梯" } else { "交叉楼梯" };
            center_text(&mut out, layer, (lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, 260.0, label);
        }
        "TDrawCornerStair" => {
            let (ux, uy, nx, ny, len1) = frame(a, b)?;
            let (vx, vy, mx, my, len2) = frame(b, c)?;
            let w = p.nums[0].clamp(600.0, 3000.0);
            let tread = p.nums[2].clamp(180.0, 400.0);
            // flight 1 band a→b
            for side in [0.0, w] {
                line(&mut out, layer, [a[0] + nx * side, a[1] + ny * side], [b[0] + nx * side, b[1] + ny * side]);
            }
            line(&mut out, layer, a, [a[0] + nx * w, a[1] + ny * w]);
            let mut s = tread;
            while s < len1 - 1.0 {
                line(
                    &mut out,
                    layer,
                    [a[0] + ux * s, a[1] + uy * s],
                    [a[0] + ux * s + nx * w, a[1] + uy * s + ny * w],
                );
                s += tread;
            }
            // corner landing square
            let cs = 0.0..=0.0;
            let _ = cs;
            let land = [[b[0] + nx * w, b[1] + ny * w], [b[0] + mx * w, b[1] + my * w]];
            line(&mut out, layer, land[0], land[1]);
            line(&mut out, layer, b, land[0]);
            line(&mut out, layer, b, land[1]);
            // flight 2 band b→c
            for side in [0.0, w] {
                line(&mut out, layer, [b[0] + mx * side, b[1] + my * side], [c[0] + mx * side, c[1] + my * side]);
            }
            line(&mut out, layer, c, [c[0] + mx * w, c[1] + my * w]);
            let mut s = tread;
            while s < len2 - 1.0 {
                line(
                    &mut out,
                    layer,
                    [b[0] + vx * s, b[1] + vy * s],
                    [b[0] + vx * s + mx * w, b[1] + vy * s + my * w],
                );
                s += tread;
            }
            text(&mut out, layer, a[0], a[1] - 350.0, 240.0, &format!("转角楼梯 宽{:.0}", w));
        }
        "TDrawTriangleStair" => {
            let edges = [(a, b), (b, c), (c, a)];
            let w = p.nums[0].clamp(400.0, 2000.0);
            let tread = p.nums[2].clamp(180.0, 400.0);
            let gx = (a[0] + b[0] + c[0]) / 3.0;
            let gy = (a[1] + b[1] + c[1]) / 3.0;
            line(&mut out, layer, a, b);
            line(&mut out, layer, b, c);
            line(&mut out, layer, c, a);
            for (p0, p1) in edges {
                let dx = p1[0] - p0[0];
                let dy = p1[1] - p0[1];
                let l = dx.hypot(dy);
                if l < 200.0 {
                    continue;
                }
                // inward normal: towards centroid
                let (nx, ny) = (-dy / l, dx / l);
                let mx = (p0[0] + p1[0]) / 2.0;
                let my = (p0[1] + p1[1]) / 2.0;
                let sgn = if (gx - mx) * nx + (gy - my) * ny >= 0.0 { 1.0 } else { -1.0 };
                let (nx, ny) = (nx * sgn, ny * sgn);
                line(&mut out, layer, [p0[0] + nx * w, p0[1] + ny * w], [p1[0] + nx * w, p1[1] + ny * w]);
                let mut s = tread;
                while s < l - 1.0 {
                    let q = [p0[0] + dx * s / l, p0[1] + dy * s / l];
                    line(&mut out, layer, q, [q[0] + nx * w.min(l * 0.25), q[1] + ny * w.min(l * 0.25)]);
                    s += tread;
                }
            }
            center_text(&mut out, layer, gx, gy, 240.0, "三角楼梯");
        }
        "TOutlna" => {
            if (b[0] - a[0]).abs() < 300.0 || (b[1] - a[1]).abs() < 300.0 {
                return Err("散水范围过小".into());
            }
            let w = p.nums[0].clamp(300.0, 3000.0);
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            rect(&mut out, layer, lo, hi);
            let alo = [lo[0] - w, lo[1] - w];
            let ahi = [hi[0] + w, hi[1] + w];
            line(&mut out, layer, alo, [ahi[0], alo[1]]);
            line(&mut out, layer, [ahi[0], alo[1]], ahi);
            line(&mut out, layer, ahi, [alo[0], ahi[1]]);
            line(&mut out, layer, [alo[0], ahi[1]], alo);
            // corner diagonals
            line(&mut out, layer, lo, alo);
            line(&mut out, layer, [hi[0], lo[1]], [ahi[0], alo[1]]);
            line(&mut out, layer, hi, ahi);
            line(&mut out, layer, [lo[0], hi[1]], [alo[0], ahi[1]]);
            center_text(&mut out, layer, (lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, 240.0, &format!("散水 宽{:.0}", w));
        }
        "TLinePattern" => {
            let (ux, uy, _nx, _ny, len) = frame(a, b)?;
            let sp = p.nums[0].clamp(200.0, 4000.0);
            let r = p.nums[1].clamp(30.0, 600.0);
            line(&mut out, layer, a, b);
            let mut s = sp * 0.5;
            let mut guard = 0;
            while s < len && guard < 1000 {
                guard += 1;
                out.push((layer.to_string(), Prim::Circle(a[0] + ux * s, a[1] + uy * s, r)));
                s += sp;
            }
        }
        "THandRail" => {
            let (ux, uy, nx, ny, len) = frame(a, b)?;
            let h = p.nums[0].clamp(300.0, 1500.0);
            let sp = p.nums[1].clamp(200.0, 2000.0);
            let off = 80.0;
            line(&mut out, layer, [a[0] + nx * off, a[1] + ny * off], [b[0] + nx * off, b[1] + ny * off]);
            line(&mut out, layer, [a[0] + nx * off * 2.0, a[1] + ny * off * 2.0], [b[0] + nx * off * 2.0, b[1] + ny * off * 2.0]);
            let mut s = 0.0;
            while s <= len + 1.0 {
                let base = [a[0] + ux * s, a[1] + uy * s];
                line(&mut out, layer, base, [base[0] + nx * off * 2.0, base[1] + ny * off * 2.0]);
                s += sp;
            }
            let _ = h;
        }
        other => return Err(format!("未实现的工具生成器：{other}")),
    }
    Ok((anchor, out))
}

// ── Immediate site helpers (counts / renumber / outline) ───────────────────

use palpa_cad::doc::{EntityKind, Handle, Space};

pub const L_OUTLINE: &str = "SITE_OUTLINE";
pub const L_REDLINE_BACK: &str = "SITE_REDLINE_BACK";

/// Monotonic-chain convex hull of 2D points (CCW, no repeated end point).
pub fn convex_hull(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut lower: Vec<(f64, f64)> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(f64, f64)> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Handles of model-space entities on `layer` in the canvas drawing.
pub fn layer_entity_handles(drawing: &Drawing, layer: &str) -> Vec<u64> {
    let Some(store) = drawing.space(&Space::Model) else {
        return Vec::new();
    };
    store
        .iter()
        .filter(|e| e.common.layer == layer)
        .map(|e| e.handle.0)
        .collect()
}

/// 车位统计: number of numbered stall labels (numeric TEXT on `SITE_PARKING`).
pub fn parking_label_count(drawing: &Drawing) -> usize {
    layer_entity_handles(drawing, L_PARKING)
        .into_iter()
        .filter(|h| {
            let Some(store) = drawing.space(&Space::Model) else { return false };
            let Some(e) = store.get(Handle(*h)) else { return false };
            matches!(&e.kind, EntityKind::Text(t) if t.value.trim().parse::<i64>().is_ok())
        })
        .count()
}

/// 树木统计: number of tree crown circles on `SITE_TREE`.
pub fn tree_count(drawing: &Drawing) -> usize {
    layer_entity_handles(drawing, L_TREE)
        .into_iter()
        .filter(|h| {
            let Some(store) = drawing.space(&Space::Model) else { return false };
            let Some(e) = store.get(Handle(*h)) else { return false };
            matches!(e.kind, EntityKind::Circle(_))
        })
        .count()
}

/// 车位编号: renumber numeric stall labels top→bottom, left→right starting at 1.
/// Updates the canvas drawing and the native DWG TEXTs (matched by position).
pub fn renumber_parking(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
) -> Result<usize, String> {
    let mut items: Vec<(u64, f64, f64, String)> = Vec::new();
    if let Some(store) = drawing.space(&Space::Model) {
        for h in layer_entity_handles(drawing, L_PARKING) {
            if let Some(e) = store.get(Handle(h)) {
                if let EntityKind::Text(t) = &e.kind {
                    if t.value.trim().parse::<i64>().is_ok() {
                        items.push((h, t.insert.x, t.insert.y, t.value.clone()));
                    }
                }
            }
        }
    } else {
        return Err("模型空间不可用".into());
    }
    if items.is_empty() {
        return Err("SITE_PARKING 图层上没有编号文字（先执行车位布置）".into());
    }
    // top rows first (larger y), then left to right
    items.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.1.total_cmp(&b.1)));
    let n = items.len();
    if let Some(store) = drawing.space_mut(&Space::Model) {
        for (i, (h, _, _, _)) in items.iter().enumerate() {
            let newv = format!("{}", i + 1);
            store.modify(Handle(*h), |e| {
                if let EntityKind::Text(t) = &mut e.kind {
                    t.value = newv;
                }
            });
        }
    }
    if let Some(doc) = cad_doc {
        for (i, (_, x, y, _)) in items.iter().enumerate() {
            let newv = format!("{}", i + 1);
            writeback_update_near(doc, *x, *y, &newv);
        }
    }
    Ok(n)
}

fn writeback_update_near(doc: &mut acadrust::CadDocument, x: f64, y: f64, v: &str) {
    // Local variant because rotated tool text shares the plain TEXT type.
    let _ = writeback::update_texts_near(doc, x, y, v, 50.0);
}

/// 填充面积: `(hatch_count, total_area_m2)` for selected hatches (or all when
/// `handles` is None). Shoelace over boundary vertices; outer loops add, holes
/// subtract; arc segments are approximated by their chord (honest note in UI).
pub fn hatch_area_m2(drawing: &Drawing, handles: Option<&[u64]>) -> (usize, f64) {
    let Some(store) = drawing.space(&Space::Model) else {
        return (0, 0.0);
    };
    let shoelace = |pts: &[(f64, f64)]| -> f64 {
        let mut s = 0.0;
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            s += a.0 * b.1 - b.0 * a.1;
        }
        s / 2.0
    };
    let mut total = 0.0;
    let mut count = 0;
    let mut visit = |e: &palpa_cad::doc::Entity| {
        if let EntityKind::Hatch(h) = &e.kind {
            let mut area = 0.0;
            for lp in &h.loops {
                let pts: Vec<(f64, f64)> = lp.vertices.iter().map(|v| (v.p.x, v.p.y)).collect();
                if pts.len() < 3 {
                    continue;
                }
                let a = shoelace(&pts);
                if lp.outer || a > 0.0 {
                    area += a.abs();
                } else {
                    area -= a.abs();
                }
            }
            total += area.max(0.0);
            count += 1;
        }
    };
    match handles {
        Some(hs) => {
            for &h in hs {
                if let Some(e) = store.get(Handle(h)) {
                    visit(e);
                }
            }
        }
        None => {
            for e in store.iter() {
                visit(e);
            }
        }
    }
    (count, total / 1e6)
}

/// Bounding box of LINE entities on the red-line layer (our rectangle).
pub fn redline_bbox(drawing: &Drawing) -> Option<(f64, f64, f64, f64)> {
    let store = drawing.space(&Space::Model)?;
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for h in layer_entity_handles(drawing, L_REDLINE) {
        if let Some(e) = store.get(Handle(h)) {
            if let EntityKind::Line(l) = &e.kind {
                any = true;
                for p in [l.a, l.b] {
                    x0 = x0.min(p.x);
                    y0 = y0.min(p.y);
                    x1 = x1.max(p.x);
                    y1 = y1.max(p.y);
                }
            }
        }
    }
    if any { Some((x0, y0, x1, y1)) } else { None }
}

#[derive(Clone, Debug)]
pub struct ToolPlace {
    pub spec: &'static ToolSpec,
    pub params: ToolParams,
    pub pts: Vec<(f64, f64)>,
}

impl ToolPlace {
    pub fn prompt_text(&self) -> String {
        let n = self.spec.clicks as usize;
        if n == 1 || self.pts.is_empty() {
            format!("{}：{}（第 1/{n} 点，Esc/右键退出，可连续放置）", self.spec.title, self.spec.prompt)
        } else {
            format!(
                "{}：已取 {} 点，请点第 {}/{n} 点（Esc/右键退出）",
                self.spec.title,
                self.pts.len(),
                self.pts.len() + 1
            )
        }
    }

    pub fn preview(&self, cursor: (f64, f64)) -> (Vec<([f64; 2], [f64; 2])>, Vec<(f64, f64, f64)>) {
        let mut pts = self.pts.clone();
        if pts.len() < self.spec.clicks as usize {
            pts.push(cursor);
        }
        if pts.len() < self.spec.clicks as usize {
            return (Vec::new(), Vec::new());
        }
        match generate(self.spec, &self.params, &pts) {
            Ok((_, prims)) => {
                let mut segs = Vec::new();
                let mut circles = Vec::new();
                for (_, p) in prims {
                    match p {
                        Prim::Line(u, v) => segs.push((u, v)),
                        Prim::Circle(x, y, r) => circles.push((x, y, r)),
                        _ => {}
                    }
                }
                (segs, circles)
            }
            Err(_) => (Vec::new(), Vec::new()),
        }
    }

    pub fn click(
        &mut self,
        world: (f64, f64),
        drawing: &mut Drawing,
        cad_doc: Option<&mut acadrust::CadDocument>,
    ) -> crate::live::PlaceStep {
        let n = self.spec.clicks as usize;
        self.pts.push(world);
        if self.pts.len() < n {
            return crate::live::PlaceStep::Progress(format!(
                "{}：已取 ({:.0}, {:.0})，请继续点第 {}/{n} 点",
                self.spec.title,
                world.0,
                world.1,
                self.pts.len() + 1
            ));
        }
        let pts = std::mem::take(&mut self.pts);
        match generate(self.spec, &self.params, &pts) {
            Ok((anchor, prims)) => {
                let count = prims.len();
                let had_native = cad_doc.is_some();
                let inst: SymInstance = emit(drawing, cad_doc, self.spec.title, anchor, &prims);
                crate::live::PlaceStep::SymbolPlaced(
                    Box::new(inst),
                    format!(
                        "{}：已生成标准 CAD 图元 {count} 个（图层 {}；画布{}），可继续放置，Esc/右键退出",
                        self.spec.title,
                        self.spec.layer,
                        if had_native { "与待保存 DWG 同步" } else { "" }
                    ),
                )
            }
            Err(e) => crate::live::PlaceStep::Rejected(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(alias: &str) -> &'static ToolSpec {
        find(alias).unwrap_or_else(|| panic!("missing tool spec {alias}"))
    }

    #[test]
    fn every_tool_spec_generates_primitives_with_defaults() {
        for s in TOOLS {
            let p = s.params();
            let pts: Vec<(f64, f64)> = match s.clicks {
                1 => vec![(1000.0, 2000.0)],
                2 => vec![(0.0, 0.0), (6000.0, 4000.0)],
                _ => vec![(0.0, 0.0), (3000.0, 2000.0), (6000.0, 0.0)],
            };
            let res = generate(s, &p, &pts);
            assert!(res.is_ok(), "{} failed: {:?}", s.alias, res.err());
            let (_, prims) = res.unwrap();
            assert!(!prims.is_empty(), "{} generated no primitives", s.alias);
        }
        // unknown alias is rejected, not silently empty
        let mut bogus = *spec("sdwall");
        bogus.alias = "not-a-tool";
        assert!(generate(&bogus, &bogus.params(), &[(0.0, 0.0), (100.0, 0.0)]).is_err());
    }

    #[test]
    fn section_generators_have_expected_structure() {
        let s = spec("sdwall");
        let p = ToolParams { nums: [240.0, 0.0, 0.0, 0.0], text: String::new() };
        let (_, prims) = generate(s, &p, &[(0.0, 0.0), (4000.0, 0.0)]).unwrap();
        let lines: Vec<[f64; 2]> = prims
            .iter()
            .filter_map(|(l, pr)| match (l.as_str(), pr) {
                ("PALPA_SECT", Prim::Line(a, _)) => Some(*a),
                _ => None,
            })
            .collect();
        assert!(lines.len() >= 6, "double lines + caps + hatch");
        assert!(prims.iter().any(|(_, pr)| matches!(pr, Prim::Line(a, b) if (a[1] - 120.0).abs() < 1e-6 && b[1] == 120.0)));

        let s = spec("TSectStair");
        let p = ToolParams { nums: [150.0, 270.0, 120.0, 0.0], text: String::new() };
        let (_, prims) = generate(s, &p, &[(0.0, 0.0), (2700.0, 0.0)]).unwrap();
        assert!(prims.len() > 20, "10 steps -> ~21 lines + slab/hatch");

        let s = spec("TCurveText");
        let p = ToolParams { nums: [300.0, 0.0, 0.0, 0.0], text: "弧形文字".into() };
        let (_, prims) = generate(s, &p, &[(0.0, 0.0), (3000.0, 2000.0), (6000.0, 0.0)]).unwrap();
        assert_eq!(prims.len(), 4, "one rotated glyph per character");
        assert!(prims.iter().all(|(_, pr)| matches!(pr, Prim::RotText { .. })));
    }

    #[test]
    fn site_layer_helpers_count_renumber_and_hull() {
        use palpa_cad::doc::{Circle as DCircle, EntityKind, Text as DText};
        use palpa_cad::geom::Vec3;
        let mut d = palpa_cad::new_drawing();
        let add_text = |d: &mut Drawing, layer: &str, x: f64, y: f64, v: &str| {
            palpa_cad::add_model_entity(
                d,
                layer,
                EntityKind::Text(DText {
                    insert: Vec3::new(x, y, 0.0),
                    align_pt: None,
                    height: 260.0,
                    value: v.into(),
                    rotation: 0.0,
                    width_factor: 1.0,
                    oblique: 0.0,
                    style: "Standard".into(),
                    halign: Default::default(),
                    valign: Default::default(),
                }),
            )
            .unwrap()
        };
        add_text(&mut d, L_PARKING, 100.0, 500.0, "9");
        add_text(&mut d, L_PARKING, 100.0, 100.0, "3");
        add_text(&mut d, L_PARKING, 200.0, 300.0, "X");
        palpa_cad::add_model_entity(
            &mut d,
            L_TREE,
            EntityKind::Circle(DCircle { center: Vec3::new(0.0, 0.0, 0.0), radius: 600.0 }),
        )
        .unwrap();
        assert_eq!(parking_label_count(&d), 2, "only numeric labels count");
        assert_eq!(tree_count(&d), 1);
        let n = renumber_parking(&mut d, None).unwrap();
        assert_eq!(n, 2);
        let mut vals = Vec::new();
        for h in layer_entity_handles(&d, L_PARKING) {
            if let Some(e) = d.space(&Space::Model).unwrap().get(Handle(h)) {
                if let EntityKind::Text(t) = &e.kind {
                    if t.value.parse::<i64>().is_ok() {
                        vals.push((t.insert.y, t.value.clone()));
                    }
                }
            }
        }
        vals.sort_by(|a, b| b.0.total_cmp(&a.0));
        assert_eq!(vals[0].1, "1");
        assert_eq!(vals[1].1, "2");

        let hull = convex_hull(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0), (50.0, 50.0), (10.0, 90.0)]);
        assert_eq!(hull.len(), 4, "interior points dropped: {hull:?}");
        assert!(convex_hull(&[(0.0, 0.0), (1.0, 1.0)]).len() == 2);
    }

    #[test]
    fn site_generators_count_stalls_trees_and_validate_wind() {
        let s = spec("TParkingSpace");
        let p = ToolParams { nums: [2400.0, 5300.0, 0.0, 0.0], text: String::new() };
        let (_, prims) = generate(s, &p, &[(0.0, 0.0), (7200.0, 0.0)]).unwrap();
        // 3 stalls: 4 dividers + front line + 3 number labels
        assert_eq!(prims.iter().filter(|(_, pr)| matches!(pr, Prim::Line(..))).count(), 6);
        assert_eq!(prims.iter().filter(|(_, pr)| matches!(pr, Prim::CenterText { .. })).count(), 3);

        let s = spec("TMultTree");
        let p = ToolParams { nums: [3000.0, 600.0, 0.0, 0.0], text: String::new() };
        let (_, prims) = generate(s, &p, &[(0.0, 0.0), (6000.0, 3000.0)]).unwrap();
        // 3 x 2 = 6 trees, each 1 circle
        assert_eq!(prims.iter().filter(|(_, pr)| matches!(pr, Prim::Circle(..))).count(), 6);

        let s = spec("TWINDROSE");
        let mut p = s.params();
        p.text = "1,2,3".into();
        assert!(generate(s, &p, &[(0.0, 0.0)]).is_err(), "wrong count rejected");
        p.text = "16,12,9,6,8,10,14,18".into();
        p.nums[0] = 3000.0;
        let (_, prims) = generate(s, &p, &[(0.0, 0.0)]).unwrap();
        assert_eq!(prims.iter().filter(|(_, pr)| matches!(pr, Prim::Circle(..))).count(), 2);
        assert!(prims.iter().filter(|(_, pr)| matches!(pr, Prim::Line(..))).count() >= 16);
    }
}
