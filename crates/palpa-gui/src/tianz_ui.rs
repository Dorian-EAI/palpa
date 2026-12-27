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

/// Command aliases whose T20V8 parameter windows have a read-only dialog wired
/// to the decoded TCH_* fields.
pub fn implemented(command: &str) -> Option<DialogKind> {
    match command {
        "TgWall" => Some(DialogKind::Wall),
        "TOpening" => Some(DialogKind::Opening),
        "TGColumn" => Some(DialogKind::Column),
        "TRStair" => Some(DialogKind::Stair),
        _ => None,
    }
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

const DIALOG_BG: egui::Color32 = egui::Color32::from_rgb(43, 46, 52);

/// Draw the active parameter window; returns `true` when it should close.
pub fn show_dialog(
    ctx: &egui::Context,
    active: &mut Option<ActiveDialog>,
    selected: Option<&TchObject>,
) {
    let Some(dialog) = active.take() else { return };
    let mut dialog = dialog;
    let mut open = true;
    let title = match &dialog {
        ActiveDialog::Wall(_) => "绘制墙体 · 墙体 ｜ 玻璃幕",
        ActiveDialog::Opening(_) => "门窗 · TOpening",
        ActiveDialog::Column(_) => "标准柱 ｜ 异形柱",
        ActiveDialog::Stair(_) => "双跑楼梯",
    };
    egui::Window::new(title)
        .default_pos([276.0, 108.0])
        .default_width(380.0)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .frame(egui::Frame::NONE.fill(DIALOG_BG).inner_margin(10.0))
        .show(ctx, |ui| match &mut dialog {
            ActiveDialog::Wall(p) => wall_dialog(ui, p, selected),
            ActiveDialog::Opening(p) => opening_dialog(ui, p, selected),
            ActiveDialog::Column(p) => column_dialog(ui, p, selected),
            ActiveDialog::Stair(p) => stair_dialog(ui, p),
        });
    if open {
        *active = Some(dialog);
    }
}

fn footer(ui: &mut egui::Ui, source: &str, prefill: Option<&str>) {
    ui.separator();
    if let Some(note) = prefill {
        ui.label(egui::RichText::new(note).small());
    }
    ui.label(
        egui::RichText::new(format!("REA：{source}"))
            .small()
            .weak(),
    );
    ui.label(
        egui::RichText::new("Palpa 只读：参数框来自 T20V8 对话框反编译/截图；写回未实现")
            .small()
            .color(egui::Color32::from_rgb(200, 170, 90)),
    );
}

fn preset_column(ui: &mut egui::Ui, title: &str, current: f64, on_pick: &mut dyn FnMut(f64)) {
    ui.vertical(|ui| {
        ui.small(title);
        for preset in WALL_WIDTH_PRESETS {
            let selected = (current - preset).abs() < 1e-6;
            if ui
                .add(egui::Button::new(format!("{preset:.0}")).frame(selected).min_size(egui::vec2(30.0, 16.0)))
                .clicked()
            {
                on_pick(preset);
            }
        }
    });
}

fn wall_dialog(ui: &mut egui::Ui, p: &mut WallParams, selected: Option<&TchObject>) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut p.tab, 0, "墙体");
        ui.selectable_value(&mut p.tab, 1, "玻璃幕");
    });
    ui.separator();
    if p.tab == 1 {
        ui.label("玻璃幕（TCH_CURTAIN_WALL）：REA 已解 TDbCurtainWall = TDbWall + 扩展（cw_v/cw_s/6 doubles/3 pointer），参数页尚未映射到本对话框。");
        footer(ui, "05? 玻璃幕 tab（03-draw-wall-dialog.png）", p.prefill.as_deref());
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
                ui.label("墙宽");
                ui.strong(format!("{:.0}", left + right));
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
    if ui
        .add_enabled(
            selected.is_some_and(|o| matches!(o.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL")),
            egui::Button::new("从选中墙取值"),
        )
        .clicked()
    {
        p.set_from(selected);
    }
    footer(
        ui,
        "绘制墙体（03-draw-wall-dialog.png）：左宽/右宽/墙高 ↔ TDbWall.faces[0..1]/height",
        p.prefill.as_deref(),
    );
}

fn opening_dialog(ui: &mut egui::Ui, p: &mut OpeningParams, selected: Option<&TchObject>) {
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
                ui.add_enabled(false, egui::Button::new("查表"));
                ui.add_enabled(false, egui::Button::new("收藏"));
            });
            ui.end_row();
        });
    if ui
        .add_enabled(
            selected.is_some_and(|o| o.class == "TCH_OPENING"),
            egui::Button::new("从选中门窗取值"),
        )
        .clicked()
    {
        p.set_from(selected);
    }
    footer(
        ui,
        "插入门窗 TOpening（04-opening-dialog.png）：编号/类型/门宽/门高/门槛高/距/个数 ↔ TDbOpening width/height/insert_z/kind + TEntityFields 门窗用途",
        p.prefill.as_deref(),
    );
}

fn column_dialog(ui: &mut egui::Ui, p: &mut ColumnParams, selected: Option<&TchObject>) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut p.tab, 0, "标准柱");
        ui.selectable_value(&mut p.tab, 1, "异形柱");
    });
    ui.separator();
    if p.tab == 1 {
        ui.label("异形柱（TPolyColu）：REA 截图（05-column-dialog.png）有该页签，参数页尚未映射。");
        footer(ui, "标准柱（05-column-dialog.png）", p.prefill.as_deref());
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
    if ui
        .add_enabled(
            selected.is_some_and(|o| o.class == "TCH_COLUMN"),
            egui::Button::new("从选中柱取值"),
        )
        .clicked()
    {
        p.set_from(selected);
    }
    footer(
        ui,
        "标准柱（05-column-dialog.png）：横向/纵向/柱高 3000/材料 钢筋砼/转角 0 ↔ TDbColumn d1d0/d1d8/outline",
        p.prefill.as_deref(),
    );
}

fn stair_dialog(ui: &mut egui::Ui, p: &mut StairParams) {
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
    fn implemented_commands_map_to_their_rea_dialogs() {
        assert_eq!(implemented("TgWall"), Some(DialogKind::Wall));
        assert_eq!(implemented("TOpening"), Some(DialogKind::Opening));
        assert_eq!(implemented("TGColumn"), Some(DialogKind::Column));
        assert_eq!(implemented("TRStair"), Some(DialogKind::Stair));
        assert_eq!(implemented("TRectAxis"), None);
        let cats = catalog();
        let wired: usize = cats
            .iter()
            .flat_map(|c| c.commands.iter())
            .filter(|c| implemented(&c.command).is_some())
            .count();
        assert_eq!(wired, 4);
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
