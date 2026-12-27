//! Palpa desktop window — Tianzheng-style interaction over the CADCraft canvas.
//!
//! Per the GUI REA (`docs/palpa-GUI.md`, `out/arx/gui/`):
//! - left: 天正建筑 tool panel — 21 categories, 428 commands (T20V8 `tchcmd.txt`);
//!   the four wired commands open their REA parameter windows;
//! - right: 特性 panel — AutoCAD-style Chinese field names (`左侧宽`/`右侧宽`/
//!   `墙高` …) read from the decoded `TCH_*` objects;
//! - centre: CADCraft's canvas (`cadcraft-ui-egui`), with its generic drafting
//!   tool palette hidden so the Tianzheng panel drives the interaction.
//!
//! Palpa is read-only here: parameter windows show REA defaults or the
//! selected object's fields; write-back is not implemented.

mod tianz;
mod tianz_ui;

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use eframe::egui;

const PANEL_BG: egui::Color32 = egui::Color32::from_rgb(32, 34, 38);

struct PalpaWindow {
    editor: CadApp,
    objects: Vec<tianz::TchObject>,
    categories: Vec<tianz_ui::Category>,
    /// Accordion: the one expanded Tianzheng category.
    open_category: Option<usize>,
    selected: Option<usize>,
    filter: String,
    dialog: Option<tianz_ui::ActiveDialog>,
    status: String,
    frames: u32,
}

impl eframe::App for PalpaWindow {
    // eframe 0.36 hands the app a ready `Ui` (no margin, no background): the
    // editor draws its own canvas, status bar and command line into it.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // CadApp re-installs its own font set on its first frame; on the next
        // frame we put a CJK-capable font in front so both the Chinese CADCraft
        // chrome and the Tianzheng panels render Chinese instead of tofu.
        if self.frames == 1 {
            install_cjk_fonts(&ctx);
            ctx.request_repaint();
        }
        self.frames = self.frames.saturating_add(1);
        self.left_panel(ui);
        self.right_panel(ui);
        self.editor.ui(ui);
        let selected = self.selected.and_then(|i| self.objects.get(i));
        tianz_ui::show_dialog(&ctx, &mut self.dialog, selected);
    }
}

impl PalpaWindow {
    /// 天正建筑 tool panel (left): categories from the T20V8 capture.
    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let mut toggle: Option<usize> = None;
        let mut clicked: Option<(String, String)> = None;
        let total: usize = self.categories.iter().map(|c| c.commands.len()).sum();
        egui::Panel::left("palpa_tianz_tools")
            .resizable(false)
            .exact_size(236.0)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("天正建筑").size(16.0));
                    ui.label(egui::RichText::new("T20V8 · REA").weak().small());
                });
                ui.label(
                    egui::RichText::new(format!(
                        "面板 21 类 · 命令 {total} 条 · 已接入 4",
                    ))
                    .weak()
                    .small(),
                );
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_categories")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (ci, category) in self.categories.iter().enumerate() {
                            let open = self.open_category == Some(ci);
                            let head = format!(
                                "{} {}",
                                if open { "▾" } else { "▸" },
                                category.name
                            );
                            let resp = ui.add(
                                egui::Button::new(egui::RichText::new(head).strong())
                                    .frame(false),
                            );
                            if resp.clicked() {
                                toggle = Some(ci);
                            }
                            if open {
                                ui.indent(("palpa_tz_cat", ci), |ui| {
                                    for cmd in &category.commands {
                                        let wired =
                                            tianz_ui::implemented(&cmd.command).is_some();
                                        let text = if wired {
                                            egui::RichText::new(format!("▌ {}", cmd.label))
                                                .strong()
                                        } else {
                                            egui::RichText::new(format!("   {}", cmd.label))
                                                .weak()
                                        };
                                        let resp = ui
                                            .add(egui::Button::new(text).frame(false))
                                            .on_hover_text(format!(
                                                "{}  [{}]",
                                                cmd.label, cmd.command
                                            ));
                                        if resp.clicked() {
                                            clicked =
                                                Some((cmd.label.clone(), cmd.command.clone()));
                                        }
                                    }
                                });
                            }
                            ui.add_space(1.0);
                        }
                    });
                ui.separator();
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&self.status)
                            .small()
                            .color(egui::Color32::from_rgb(206, 178, 102)),
                    )
                    .wrap(),
                );
            });

        if let Some(ci) = toggle {
            self.open_category = if self.open_category == Some(ci) {
                None
            } else {
                Some(ci)
            };
        }
        if let Some((label, command)) = clicked {
            match tianz_ui::implemented(&command) {
                Some(kind) => {
                    let selected = self.selected.and_then(|i| self.objects.get(i));
                    self.dialog = Some(tianz_ui::ActiveDialog::for_kind(kind, selected));
                    self.status = format!(
                        "{}（{}）：参数框来自 T20V8 对话框 REA（只读）",
                        label, command
                    );
                }
                None => {
                    self.status = format!(
                        "{}（{}）：已登记于 REA 命令表，Palpa 只读未接入",
                        label, command
                    );
                }
            }
        }
    }

    /// 特性 panel (right): object picker + AutoCAD-style property groups.
    fn right_panel(&mut self, ui: &mut egui::Ui) {
        let mut clicked_object: Option<usize> = None;
        let mut zoom_to: Option<(f64, f64)> = None;
        let mut open_command: Option<tianz_ui::DialogKind> = None;
        let objects = &self.objects;
        let selected = self.selected;
        let filter = &mut self.filter;
        let verified = objects.iter().filter(|o| o.verified).count();

        egui::Panel::right("palpa_tianz_properties")
            .default_size(318.0)
            .resizable(true)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.heading(egui::RichText::new("特性").size(16.0));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("天正对象").weak());
                    ui.strong(format!("{} · {verified} verified", objects.len()));
                });
                ui.add(
                    egui::TextEdit::singleline(filter).hint_text("过滤 类名 / 句柄"),
                );
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_object_list")
                    .max_height(150.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let needle = filter.to_lowercase();
                        for (i, o) in objects.iter().enumerate() {
                            if !needle.is_empty()
                                && !o.class.to_lowercase().contains(&needle)
                                && !o.handle.to_lowercase().contains(&needle)
                            {
                                continue;
                            }
                            let label = format!("{}  {}", tianz_ui::type_label(o), o.handle);
                            if ui
                                .selectable_label(selected == Some(i), label)
                                .on_hover_text(format!(
                                    "{} · {}{}",
                                    o.class,
                                    o.handle,
                                    if o.verified { "" } else { " · 未验证" }
                                ))
                                .clicked()
                            {
                                clicked_object = Some(i);
                            }
                        }
                    });
                ui.separator();

                let Some(i) = selected else {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "在列表选择 TCH_* 对象。属性按 REA 的天正字段名显示：类型（墙/门窗/柱…）与数据（左侧宽、右侧宽、墙高、门宽、门高、门槛高…）。",
                            )
                            .weak(),
                        )
                        .wrap(),
                    );
                    return;
                };
                let Some(o) = objects.get(i) else {
                    ui.label("对象不存在");
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("类型").weak());
                    ui.heading(egui::RichText::new(tianz_ui::type_label(o)).size(19.0));
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {} · {}",
                        o.class,
                        o.handle,
                        if o.verified { "已验证" } else { "未验证" }
                    ))
                    .weak()
                    .small(),
                );
                ui.horizontal(|ui| {
                    if ui.button("定位到对象").clicked() {
                        zoom_to = o.anchor;
                    }
                    if let Some(kind) = tianz_ui::command_for_class(&o.class) {
                        if ui
                            .button(format!("打开「{}」参数框", kind.label()))
                            .clicked()
                        {
                            open_command = Some(kind);
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_properties")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (group, rows) in tianz_ui::property_groups(o) {
                            egui::CollapsingHeader::new(group)
                                .default_open(true)
                                .show(ui, |ui| {
                                    for (key, value) in rows {
                                        kv(ui, &key, &value);
                                    }
                                });
                        }
                        egui::CollapsingHeader::new("解码字段（Palpa schema）")
                            .default_open(false)
                            .show(ui, |ui| {
                                for key in o.fields.keys() {
                                    if let Some(text) = o.field_text(key) {
                                        kv(ui, key, &text);
                                    }
                                }
                            });
                    });
            });

        if let Some(i) = clicked_object {
            self.selected = Some(i);
        }
        if let Some(kind) = open_command {
            let selected = self.selected.and_then(|i| self.objects.get(i));
            self.dialog = Some(tianz_ui::ActiveDialog::for_kind(kind, selected));
            self.status = format!("已打开「{}」参数框（只读，REA）", kind.label());
        }
        if let Some((x, y)) = zoom_to {
            self.zoom_to(x, y);
        }
    }

    fn zoom_to(&mut self, x: f64, y: f64) {
        let index = self.editor.session.active;
        if let Some(state) = self.editor.session.docs.get_mut(index) {
            state.set_view_quiet(cadcraft_engine::View {
                center: palpa_cad::geom::Vec2::new(x, y),
                height: 12_000.0,
            });
        }
    }
}

/// One label/value row, indented like a property grid.
fn kv(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [128.0, 16.0],
            egui::Label::new(egui::RichText::new(key).weak()).truncate(),
        );
        ui.label(value);
    });
}

fn main() -> eframe::Result<()> {
    let path = std::env::args().nth(1).map(std::path::PathBuf::from);

    let mut session = Session::empty();
    let mut objects = Vec::new();
    if let Some(path) = &path {
        match open(path) {
            Ok(drawing) => {
                let title = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "drawing".to_string());
                let framed = palpa_cad::preview::model_extents(&drawing);
                let index =
                    session.open_drawing(drawing, &title, Some(path.display().to_string()));
                // `open_drawing` frames the document extents, which here include a
                // block reference parked 13.5 km away whose content we never
                // bridged — the plan would be a speck. Frame what actually draws.
                if !framed.is_empty() {
                    session.docs[index].set_view_quiet(cadcraft_engine::View {
                        center: framed.center(),
                        height: (framed.height() * 1.1).max(1.0),
                    });
                }
                match tianz::load(path) {
                    Ok(list) => {
                        eprintln!("palpa-gui: {} Tianzheng objects", list.len());
                        objects = list;
                    }
                    Err(e) => eprintln!("palpa-gui: Tianzheng decode failed: {e}"),
                }
            }
            Err(e) => {
                eprintln!("palpa-gui: {}: {e}", path.display());
                std::process::exit(1);
            }
        }
    }

    let mut editor = CadApp::new(
        session,
        Services {
            pick_open: None,
            pick_save: None,
        },
    );
    // The Tianzheng panel replaces CADCraft's generic Drafting/Modeling tool
    // palette; the canvas, status bar and command line stay (Tianzheng itself
    // lives inside an AutoCAD-like host with a command line).
    editor.ui.show_toolsets = false;
    editor.ui.show_palettes = false;
    editor.ui.show_toolbar = false;
    // Chinese host UI (like AutoCAD 中文 + 天正): also makes CadApp install a
    // system CJK font for egui, which our Tianzheng panels need as well.
    editor.ui.interface_language = cadcraft_ui_egui::i18n::Preference::Chinese;

    let categories = tianz_ui::catalog();
    let open_category = categories.iter().position(|c| c.name == "墙体");
    // Dev/demo switches for screenshots and the REA regression captures:
    // PALPA_GUI_SELECT=TCH_WALL picks the first object of that class (or handle),
    // PALPA_GUI_DIALOG=wall|opening|column|stair opens its parameter window.
    let mut selected = std::env::var("PALPA_GUI_SELECT").ok().and_then(|want| {
        objects
            .iter()
            .position(|o| o.class == want || o.handle.eq_ignore_ascii_case(&want))
    });
    let dialog = std::env::var("PALPA_GUI_DIALOG").ok().and_then(|name| {
        let kind = match name.as_str() {
            "wall" => tianz_ui::DialogKind::Wall,
            "opening" => tianz_ui::DialogKind::Opening,
            "column" => tianz_ui::DialogKind::Column,
            "stair" => tianz_ui::DialogKind::Stair,
            _ => return None,
        };
        let selected_obj = selected.and_then(|i| objects.get(i));
        Some(tianz_ui::ActiveDialog::for_kind(kind, selected_obj))
    });
    if selected.is_none() && std::env::var("PALPA_GUI_SELECT").is_ok() {
        selected = None;
    }
    let window = PalpaWindow {
        editor,
        objects,
        categories,
        open_category,
        selected,
        filter: String::new(),
        dialog,
        status: "就绪：左侧 428 条天正命令，▌ 标记的 4 条有参数框；右侧「特性」按 REA 字段名显示选中对象。".to_string(),
        frames: 0,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("Palpa")
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native("Palpa", options, Box::new(|_cc| Ok(Box::new(window))))
}

/// The logo as the window/dock icon. `docs/assets/palpa-logo.svg` stays the
/// source of truth; `assets/palpa-icon.png` is that file rendered at 512².
fn window_icon() -> egui::IconData {
    let png = include_bytes!("../assets/palpa-icon.png");
    let image = image::load_from_memory(png)
        .expect("palpa-icon.png is rendered from docs/assets/palpa-logo.svg")
        .into_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }
}

/// Install a system CJK font into egui (the same approach CADCraft uses, but
/// preferring a single-face TTF: macOS `PingFang.ttc` is a collection that egui
/// renders as tofu).
fn install_cjk_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/Library/Fonts/Arial Unicode.ttf",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else if cfg!(windows) {
        &[
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\simhei.ttf",
            "C:\\Windows\\Fonts\\simsun.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        ]
    };
    let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "palpa-cjk".to_string(),
        std::sync::Arc::new(egui::FontData::from_owned(bytes)),
    );
    for family in [
        egui::FontFamily::Proportional,
        egui::FontFamily::Monospace,
    ] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.push("palpa-cjk".to_string());
        }
    }
    ctx.set_fonts(fonts);
}

/// DWG → `Drawing`, with the same bridge the CLI uses.
fn open(path: &std::path::Path) -> Result<palpa_cad::doc::Drawing, String> {
    let mut reader = acadrust::DwgReader::from_file(path).map_err(|e| e.to_string())?;
    let doc: acadrust::CadDocument = reader.read().map_err(|e| e.to_string())?;
    let mut bridge = palpa_cad::bridge::from_acadrust(&doc);
    bridge
        .drawing
        .header
        .set_str("ACADVER", doc.version.as_str());
    Ok(bridge.drawing)
}
