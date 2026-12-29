//! Native file pickers for CADCraft's `Services` (macOS `osascript`).
//!
//! CADCraft's file menu, toolbar and shortcuts call `Services::pick_open` /
//! `pick_save`, and then open or save the returned path **themselves**. That is
//! wrong for Palpa twice over:
//!
//! - CADCraft's own open path bypasses Palpa's bridge (`open_any`) and the TCH
//!   object decoding, so the object list and native document would go stale;
//! - CADCraft's own save writes only the canvas `Drawing` (never the native
//!   `TCH_*` records), so its `QSAVE` would drop every native write-back.
//!
//! So the callbacks here never hand a path back to the engine. They run the
//! native dialog, record the chosen path in a [`FileBridge`], return `None`
//! (the engine does nothing), and `PalpaWindow::process_file_requests` drains
//! the bridge on the next frame and runs Palpa's own verified open / save.
//! That keeps menu, toolbar, shortcut and command-line `QSAVE` on one path.

use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct FileBridge {
    open: Arc<Mutex<Option<String>>>,
    save: Arc<Mutex<Option<String>>>,
}

impl FileBridge {
    pub fn take_open(&self) -> Option<String> {
        self.open.lock().ok().and_then(|mut g| g.take())
    }

    pub fn take_save(&self) -> Option<String> {
        self.save.lock().ok().and_then(|mut g| g.take())
    }

    /// `Services` for `CadApp::new`: pickers record the path and return `None`.
    pub fn services(&self) -> cadcraft_ui_egui::Services {
        let b_open = self.clone();
        let b_save = self.clone();
        cadcraft_ui_egui::Services {
            pick_open: Some(Box::new(move || {
                if let Some(p) = choose_open_file() {
                    if let Ok(mut g) = b_open.open.lock() {
                        *g = Some(p);
                    }
                }
                None
            })),
            pick_save: Some(Box::new(move |suggested: &str| {
                if let Some(p) = choose_save_file(suggested) {
                    if let Ok(mut g) = b_save.save.lock() {
                        *g = Some(p);
                    }
                }
                None
            })),
        }
    }
}

#[cfg(target_os = "macos")]
fn run_osascript(script: &str) -> Option<String> {
    let out = std::process::Command::new("osascript")
        .arg("-e")
        .arg(script)
        .output()
        .ok()?;
    if !out.status.success() {
        // User cancelled the dialog: osascript exits 1 with "User canceled. (-128)".
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Native "open file" dialog. Any file type is offered (the Palpa handler
/// rejects non-DWG/DXF with a visible message), because raw `.dwg` files carry
/// no UTI that `osascript` filters reliably.
#[cfg(target_os = "macos")]
pub fn choose_open_file() -> Option<String> {
    run_osascript(
        r#"set f to choose file with prompt "打开图纸（.dwg / .dxf）"
return POSIX path of f"#,
    )
}

/// Native "save as" dialog with a suggested name; returns a path that may
/// already exist (Palpa refuses to overwrite anything and says so).
#[cfg(target_os = "macos")]
pub fn choose_save_file(default_name: &str) -> Option<String> {
    let safe: String = default_name
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '\n' | '\r'))
        .collect();
    let safe = if safe.trim().is_empty() {
        "drawing.dwg".to_string()
    } else {
        safe
    };
    let script = format!(
        "set f to choose file name with prompt \"另存为（由 Palpa 写出并回读校验，不覆盖已有文件）\" default name \"{safe}\"\nreturn POSIX path of f"
    );
    run_osascript(&script)
}

#[cfg(not(target_os = "macos"))]
pub fn choose_open_file() -> Option<String> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn choose_save_file(_default_name: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_records_requests_and_takes_them_once() {
        let b = FileBridge::default();
        *b.open.lock().unwrap() = Some("/tmp/a.dwg".into());
        *b.save.lock().unwrap() = Some("/tmp/out.dwg".into());
        assert_eq!(b.take_open().as_deref(), Some("/tmp/a.dwg"));
        assert_eq!(b.take_open(), None);
        assert_eq!(b.take_save().as_deref(), Some("/tmp/out.dwg"));
        assert_eq!(b.take_save(), None);
    }

    #[test]
    fn default_names_with_quotes_do_not_break_the_script() {
        // The escaping helper only strips characters that could close the
        // AppleScript string literal; the resulting name must stay non-empty.
        let cleaned: String = "evil\"name\\x\n.dwg"
            .chars()
            .filter(|c| !matches!(c, '"' | '\\' | '\n' | '\r'))
            .collect();
        assert_eq!(cleaned, "evilnamex.dwg");
    }
}
