//! Palpa desktop window.
//!
//! Two halves in one window:
//! - the editor is CADCraft's egui front end (`cadcraft-ui-egui`) over its
//!   `cadcraft-engine::Session`: canvas, layers, properties, command line, undo;
//! - the "Tianzheng" panel is ours: the `TCH_*` objects decoded through their
//!   schemas, which no AutoCAD editor knows about.
//!
//! Palpa's job in front of both is the read: acadrust → `Drawing` bridge, and
//! acadrust → schema decode for the semantic layer.
//!
//! The canvas falls back to a CPU renderer when no `egui_wgpu::RenderState` is
//! registered, so this host does not need wgpu.

mod tianz;

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use eframe::egui;

struct PalpaWindow {
    editor: CadApp,
    objects: Vec<tianz::TchObject>,
    selected: Option<usize>,
    filter: String,
    show_panel: bool,
}

impl eframe::App for PalpaWindow {
    // eframe 0.36 hands the app a ready `Ui` (no margin, no background): the
    // editor draws its own toolbar, canvas, panels and status bar into it.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.editor.ui(ui);
        let ctx = ui.ctx().clone();
        self.tianz_panel(&ctx);
    }
}

impl PalpaWindow {
    fn tianz_panel(&mut self, ctx: &egui::Context) {
        if !self.show_panel {
            return;
        }
        let verified = self.objects.iter().filter(|o| o.verified).count();
        let mut selected = self.selected;
        let mut zoom_to = None;
        let close = false;

        egui::Window::new("Tianzheng objects")
            .default_pos([980.0, 300.0])
            .default_size([330.0, 430.0])
            .resizable(true)
            .open(&mut self.show_panel)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{} objects · {verified} verified",
                    self.objects.len()
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("filter by class or handle"),
                );
                ui.separator();

                let needle = self.filter.to_lowercase();
                let shown: Vec<usize> = self
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| {
                        needle.is_empty()
                            || o.class.to_lowercase().contains(&needle)
                            || o.handle.to_lowercase().contains(&needle)
                    })
                    .map(|(i, _)| i)
                    .collect();

                egui::ScrollArea::vertical()
                    .id_salt("tch_list")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for i in shown {
                            let o = &self.objects[i];
                            let label = format!("{}  {}", o.summary(), o.handle);
                            if ui.selectable_label(selected == Some(i), label).clicked() {
                                selected = Some(i);
                            }
                        }
                    });

                ui.separator();
                let Some(i) = selected else {
                    ui.label("select an object");
                    return;
                };
                let o = &self.objects[i];
                kv(ui, "class", &o.class);
                kv(ui, "handle", &o.handle);
                if let Some(layer) = &o.layer {
                    kv(ui, "layer", layer);
                }
                if let Some(variant) = &o.variant {
                    kv(ui, "variant", variant);
                }
                kv(ui, "verified", if o.verified { "true" } else { "false" });
                if let Some(w) = &o.wall {
                    kv(ui, "wall length", &format!("{:.1} mm", w.length()));
                    kv(ui, "wall height", &format!("{:.1} mm", w.height));
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("tch_fields")
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for key in o.fields.keys() {
                            if let Some(text) = o.field_text(key) {
                                kv(ui, key, &text);
                            }
                        }
                    });
                if ui
                    .button("Zoom to object")
                    .on_hover_text("centre the canvas here")
                    .clicked()
                {
                    zoom_to = o.anchor;
                }
            });

        if close {
            self.show_panel = false;
        }
        let _ = close;
        self.selected = selected;
        if let Some((x, y)) = zoom_to {
            let index = self.editor.session.active;
            if let Some(state) = self.editor.session.docs.get_mut(index) {
                state.set_view_quiet(cadcraft_engine::View {
                    center: palpa_cad::geom::Vec2::new(x, y),
                    height: 12_000.0,
                });
            }
        }
    }
}

/// One label/value row, indented like a property grid.
fn kv(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [120.0, 16.0],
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

    let editor = CadApp::new(
        session,
        Services {
            pick_open: None,
            pick_save: None,
        },
    );

    let window = PalpaWindow {
        editor,
        objects,
        selected: None,
        filter: String::new(),
        show_panel: true,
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
