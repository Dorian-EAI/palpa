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
pub enum WiredCommand {
    Dialog(DialogKind),
    ObjectInfo,
    ObjectEdit,
}

/// Map a T20V8 command alias to its wired handler. Parameter-window aliases
/// belong to the same REA dialog family (TgWall / 改高度 / 改墙厚 all edit the
/// wall parameter window, TOpening / 门窗参数 the opening window).
pub fn wired(command: &str) -> Option<WiredCommand> {
    match command {
        "TgWall" | "TChHeight" | "TWallThick" => {
            Some(WiredCommand::Dialog(DialogKind::Wall))
        }
        "TOpening" | "TEWPara" => Some(WiredCommand::Dialog(DialogKind::Opening)),
        "TGColumn" => Some(WiredCommand::Dialog(DialogKind::Column)),
        "TRStair" => Some(WiredCommand::Dialog(DialogKind::Stair)),
        "TObjinfo" => Some(WiredCommand::ObjectInfo),
        "TObjEdit" => Some(WiredCommand::ObjectEdit),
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
    let mut best: Option<(f64, usize)> = None;
    for (i, o) in objects.iter().enumerate() {
        let d = match o.class.as_str() {
            "TCH_WALL" | "TCH_CURTAIN_WALL" => o.wall.as_ref().map_or(f64::INFINITY, |w| {
                dist_to_segment(x, y, w.start[0], w.start[1], w.end[0], w.end[1])
            }),
            _ => o
                .anchor
                .map_or(f64::INFINITY, |(ax, ay)| ((x - ax).powi(2) + (y - ay).powi(2)).sqrt()),
        };
        if d <= tol && best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| i)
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
        self.left = w.faces[0];
        self.right = w.faces[1];
        self.height = w.height;
        self.prefill = Some(format!(
            "来自选中墙 {}：左侧宽 {:.3} · 右侧宽 {:.3} · 墙高 {:.0}",
            o.handle, w.faces[0], w.faces[1], w.height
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
        let width = field_f64(o, "width");
        let height = field_f64(o, "height");
        let sill = field_f64(o, "insert_z");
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
        self.kind = match field_f64(o, "kind") {
            Some(1.0) => 1,
            _ => 0,
        };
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
        self.shape = if field_f64(o, "d1d8") == Some(2.0) { 1 } else { 0 };
        self.prefill = Some(format!("来自选中柱 {}：柱高 {:.0}（{}）", o.handle, height, if self.shape == 1 { "圆形" } else { "多边形" }));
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
        }
    }
}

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
            DialogKind::Stair => ActiveDialog::Stair(StairParams::default()),
        }
    }
}

// ── Properties (AutoCAD 特性-style panel, Chinese labels from the REA) ──────

pub fn type_label(o: &TchObject) -> String {
    match o.class.as_str() {
        "TCH_WALL" => "墙".to_string(),
        "TCH_CURTAIN_WALL" => "幕墙".to_string(),
        "TCH_OPENING" => match field_f64(o, "kind") {
            Some(1.0) => "窗".to_string(),
            _ => "门".to_string(),
        },
        "TCH_COLUMN" => "柱".to_string(),
        "TCH_TEXT" | "TCH_MTEXT" => "文字".to_string(),
        "TCH_DIMENSION2" => "尺寸标注".to_string(),
        "TCH_SPACE" => "房间".to_string(),
        "TCH_SLAB" => "板".to_string(),
        "TCH_RECTSTAIR" | "TCH_LINESTAIR" | "TCH_ARCSTAIR" => "楼梯".to_string(),
        "TCH_BLOCK_INSERT" => "图块".to_string(),
        "TCH_HANDRAIL" => "扶手".to_string(),
        "TCH_ELEVATION" | "TCH_ARROW" => "符号标注".to_string(),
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
        if o.verified {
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
            let kind = field_f64(o, "kind").unwrap_or(0.0);
            let is_window = kind == 1.0;
            data.push((
                "类型".to_string(),
                if is_window { "普通窗" } else { "普通门" }.to_string(),
            ));
            if let Some(w) = field_f64(o, "width") {
                data.push((if is_window { "窗宽" } else { "门宽" }.to_string(), mm(w)));
            }
            if let Some(h) = field_f64(o, "height") {
                data.push((if is_window { "窗高" } else { "门高" }.to_string(), mm(h)));
            }
            if let Some(s) = field_f64(o, "insert_z") {
                data.push(("门槛高".to_string(), mm(s)));
            }
            if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
                data.push(("插入点".to_string(), point(x, y)));
            }
            if let Some(r) = field_f64(o, "rotation") {
                data.push(("转角".to_string(), format!("{:.1}°", r.to_degrees())));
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
            if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
                data.push(("插入点".to_string(), point(x, y)));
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

fn field_f64(o: &TchObject, key: &str) -> Option<f64> {
    o.fields.get(key).and_then(Value::as_f64)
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
pub fn show_dialog(
    ctx: &egui::Context,
    active: &mut Option<ActiveDialog>,
    objects: &mut [TchObject],
    selected: Option<usize>,
    status: &mut String,
) -> Option<egui::Rect> {
    let mut dialog = active.take()?;
    let mut open = true;
    let mut apply = false;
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
                ActiveDialog::Wall(p) => wall_dialog(ui, p, objects, selected, &mut apply),
                ActiveDialog::Opening(p) => opening_dialog(ui, p, objects, selected, &mut apply),
                ActiveDialog::Column(p) => column_dialog(ui, p, objects, selected, &mut apply),
                ActiveDialog::Stair(p) => stair_dialog(ui, p, &mut apply),
            }
        });
    let rect = window.map(|w| w.response.rect);
    if apply {
        let result = match selected {
            Some(i) if i < objects.len() => apply_dialog(&dialog, &mut objects[i]),
            _ => Err("先选择对象（右侧「特性」列表或画布点选）再应用".to_string()),
        };
        match result {
            Ok(msg) => *status = msg,
            Err(err) => *status = format!("未应用：{err}"),
        }
    }
    if open {
        *active = Some(dialog);
    }
    rect
}

/// Apply a dialog's parameters to one decoded TCH object (session memory
/// only; binary DWG write-back is not implemented). Returns old→new evidence.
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
            o.modified = true;
            Ok(format!(
                "已应用（内存）：{} 左侧宽 {:.3}→{:.3}，右侧宽 {:.3}→{:.3}，墙高 {:.0}→{:.0}；材料/用途/防火/底高尚无对应解码字段，未落对象；尚未写回 DWG",
                o.handle, before.0[0], p.left, before.0[1], p.right, before.1, p.height
            ))
        }
        ActiveDialog::Opening(p) => {
            if o.class != "TCH_OPENING" {
                return Err(format!("选中对象 {} 不是门窗（TCH_OPENING）", o.class));
            }
            if p.kind > 1 {
                return Err("电梯门/墙洞尚未映射到 TDbOpening.kind（REA 仅闭合 0=门 / 1=窗）".into());
            }
            if p.width <= 0.0 || p.height <= 0.0 {
                return Err("门宽/门高必须大于 0".into());
            }
            if p.count < 1 {
                return Err("个数必须 ≥ 1".into());
            }
            let before_w = field_f64(o, "width");
            let before_h = field_f64(o, "height");
            let before_s = field_f64(o, "insert_z");
            let before_k = field_f64(o, "kind");
            o.fields.insert("width".into(), Value::from(p.width));
            o.fields.insert("height".into(), Value::from(p.height));
            o.fields.insert("insert_z".into(), Value::from(p.sill));
            o.fields.insert("kind".into(), Value::from(p.kind as f64));
            if let (Some(x), Some(y)) = (field_f64(o, "insert_x"), field_f64(o, "insert_y")) {
                o.anchor = Some((x, y));
            }
            o.modified = true;
            Ok(format!(
                "已应用（内存）：{} {} {:.0}×{:.0}→{:.0}×{:.0}，门槛高 {:.0}→{:.0}，类型 kind {}→{}；距/个数/编号是命令放置参数，不写对象；尚未写回 DWG",
                o.handle,
                OPENING_TYPES[p.kind],
                before_w.unwrap_or(0.0),
                before_h.unwrap_or(0.0),
                p.width,
                p.height,
                before_s.unwrap_or(0.0),
                p.sill,
                before_k.unwrap_or(0.0) as i64,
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
            let current_shape = if field_f64(o, "d1d8") == Some(2.0) { 1 } else { 0 };
            if p.shape != current_shape {
                return Err("截面形状/横向/纵向尚无直写字段：请保持原截面形状，只改柱高".into());
            }
            let before = field_f64(o, "d1d0");
            o.fields.insert("d1d0".into(), Value::from(p.height));
            o.modified = true;
            Ok(format!(
                "已应用（内存）：{} 柱高 {:.0}→{:.0}（截面形状/横向/纵向/材料只读）；尚未写回 DWG",
                o.handle,
                before.unwrap_or(0.0),
                p.height
            ))
        }
        ActiveDialog::Stair(_) => {
            Err("双跑楼梯尚未绑定 TCH_* 对象（TDbRectStair 字段未映射到本参数框），参数不落对象".into())
        }
    }
}

fn footer(ui: &mut egui::Ui, source: &str, prefill: Option<&str>) {
    ui.separator();
    if let Some(note) = prefill {
        ui.label(egui::RichText::new(note).small().color(TEXT));
    }
    ui.label(
        egui::RichText::new(format!("REA：{source}"))
            .small()
            .color(TEXT_WEAK),
    );
    ui.label(
        egui::RichText::new("内存编辑：确定写入本会话 TCH 对象并标 ● 已改；尚未写回 DWG")
            .small()
            .color(ACCENT),
    );
}

fn primary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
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
        if primary_button(ui, "确定（应用到内存）", is_wall) {
            *apply = true;
        }
    });
    footer(
        ui,
        "绘制墙体（03-draw-wall-dialog.png）：左宽/右宽/墙高 ↔ TDbWall.faces[0..1]/height；底高/材料/用途/防火无对应解码字段",
        p.prefill.as_deref(),
    );
}

fn opening_dialog(
    ui: &mut egui::Ui,
    p: &mut OpeningParams,
    objects: &[TchObject],
    selected: Option<usize>,
    apply: &mut bool,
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
        if primary_button(ui, "确定（应用到内存）", is_opening) {
            *apply = true;
        }
    });
    footer(
        ui,
        "插入门窗 TOpening（04-opening-dialog.png）：编号/类型/门宽/门高/门槛高/距/个数 ↔ TDbOpening width/height/insert_z/kind；距/个数不落对象",
        p.prefill.as_deref(),
    );
}

fn column_dialog(
    ui: &mut egui::Ui,
    p: &mut ColumnParams,
    objects: &[TchObject],
    selected: Option<usize>,
    apply: &mut bool,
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
            ui.label("横向");
            ui.add(egui::DragValue::new(&mut p.width).speed(10.0).range(0.0..=10_000.0));
            ui.label("纵向");
            ui.add(egui::DragValue::new(&mut p.depth).speed(10.0).range(0.0..=10_000.0));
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
    let is_column = sel.is_some_and(|o| o.class == "TCH_COLUMN");
    ui.horizontal(|ui| {
        if ui
            .add_enabled(is_column, egui::Button::new("从选中柱取值"))
            .clicked()
        {
            p.set_from(sel);
        }
        if primary_button(ui, "确定（应用到内存）", is_column) {
            *apply = true;
        }
    });
    footer(
        ui,
        "标准柱（05-column-dialog.png）：横向/纵向/柱高 3000/材料 钢筋砼/转角 0 ↔ TDbColumn d1d0/d1d8/outline；只直写柱高",
        p.prefill.as_deref(),
    );
}

fn stair_dialog(ui: &mut egui::Ui, p: &mut StairParams, apply: &mut bool) {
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
                .selected_text(STAIR_PLATFORMS[p.platform])
                .show_ui(ui, |ui| {
                    for (i, m) in STAIR_PLATFORMS.iter().enumerate() {
                        ui.selectable_value(&mut p.platform, i, *m);
                    }
                });
            ui.end_row();
        });
    ui.horizontal(|ui| {
        ui.label("上楼位置");
        for (i, pos) in STAIR_POSITIONS.iter().enumerate() {
            ui.radio_value(&mut p.up, i, *pos);
        }
    });
    ui.horizontal(|ui| {
        let enabled = false;
        if primary_button(ui, "确定（未绑定对象）", enabled) {
            *apply = true;
        }
        ui.label(
            egui::RichText::new("TDbRectStair 字段尚未映射到本参数框")
                .small()
                .color(TEXT_WEAK),
        );
    });
    footer(
        ui,
        "双跑楼梯 TRStair（05-stair-dialog.png）：楼梯高度 3000/踏步总数 20/一跑 10/二跑 10/踏步高 150/踏步宽 270/梯间宽 2560/梯段宽 1230/井宽 100",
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
        assert_eq!(implemented("TRectAxis"), None);
        assert_eq!(wired("TRectAxis"), None);
        let cats = catalog();
        let count: usize = cats
            .iter()
            .flat_map(|c| c.commands.iter())
            .filter(|c| wired(&c.command).is_some())
            .count();
        assert_eq!(count, 9, "9 条命令接入：7 条参数框别名 + 对象查询/对象编辑");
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
        assert!(msg.contains("左侧宽 0.000→50.000") && msg.contains("尚未写回 DWG"), "{msg}");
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
        let mut cp = ColumnParams::from_selection(Some(&column));
        cp.height = 4200.0;
        apply_dialog(&ActiveDialog::Column(cp), &mut column).unwrap();
        assert_eq!(field_f64(&column, "d1d0"), Some(4200.0));
        assert!(column.modified);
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

        let mut p = WallParams::from_selection(Some(&o));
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
}
