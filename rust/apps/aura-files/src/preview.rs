//! The right panel: what the selected file is, at a glance.

use std::path::{Path, PathBuf};

use aura_ui::{icons, theme, widgets};
use egui::{vec2, FontId, Widget};

/// Anything bigger than this never decodes into a preview — the file loader
/// works on the UI thread.
const MAX_IMAGE: u64 = 40 * 1024 * 1024;
const HEAD_BYTES: usize = 64 * 1024;
const MAX_LINES: usize = 200;

pub enum Body {
    None,
    Image(String),
    Text(String, bool),
    Folder(usize),
    Binary,
}

pub struct Preview {
    pub path: PathBuf,
    pub body: Body,
}

pub fn is_image(name: &str) -> bool {
    matches!(
        name.rsplit('.').next().map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp")
    )
}

/// The first lines of a text file; `None` when it isn't text.
fn head(path: &Path) -> Option<(String, bool)> {
    let mut f = std::fs::File::open(path).ok()?;
    use std::io::Read;
    let mut buf = vec![0u8; HEAD_BYTES];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    if buf.get(..4096).unwrap_or(&[]).contains(&0) {
        return None; // a NUL this early means binary
    }
    let cut_off = n == buf.len();
    let text = match String::from_utf8(buf) {
        Ok(t) => t,
        // a partial read can split the last character; only whole-file UTF-8 wins
        Err(e) if e.utf8_error().error_len().is_none() && !cut_off => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        Err(_) => return None,
    };
    let mut lines: Vec<&str> = text.lines().take(MAX_LINES + 1).collect();
    let truncated = lines.len() > MAX_LINES || (cut_off && lines.len() >= MAX_LINES);
    lines.truncate(MAX_LINES);
    Some((lines.join("\n"), truncated))
}

fn count_items(path: &Path) -> usize {
    std::fs::read_dir(path).map(|rd| rd.flatten().count()).unwrap_or(0)
}

fn kind_name(meta: &std::fs::Metadata, path: &Path) -> String {
    if meta.is_symlink() {
        match std::fs::read_link(path) {
            Ok(t) => format!("link → {}", t.display()),
            Err(_) => "link".into(),
        }
    } else if meta.is_dir() {
        "folder".into()
    } else {
        "file".into()
    }
}

fn octal(mode: u32) -> String {
    let mut s = String::new();
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    s
}

/// Load what the panel should say about `path`; empty selection → `Body::None`.
pub fn load(path: Option<&Path>) -> Preview {
    let Some(path) = path else { return Preview { path: PathBuf::new(), body: Body::None } };
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Preview { path: path.to_path_buf(), body: Body::None };
    };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let body = if meta.is_dir() && !meta.is_symlink() {
        Body::Folder(count_items(path))
    } else if is_image(&name) && meta.len() <= MAX_IMAGE {
        Body::Image(format!("file://{}", path.display()))
    } else if let Some((text, truncated)) = head(path) {
        Body::Text(text, truncated)
    } else if meta.is_file() {
        Body::Binary
    } else {
        Body::None
    };
    Preview { path: path.to_path_buf(), body }
}

impl Preview {
    pub fn same_as(&self, path: Option<&Path>) -> bool {
        match path {
            Some(p) => self.path == p,
            None => self.path.as_os_str().is_empty(),
        }
    }
}

fn meta_row(ui: &mut egui::Ui, label: &str, value: String) {
    widgets::row(ui, "", label, &value);
}

/// The whole panel content below the title.
fn details(ui: &mut egui::Ui, pv: &Preview, _ctx: &egui::Context) {
    let name = pv.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let Ok(meta) = std::fs::symlink_metadata(&pv.path) else { return };
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let icon = crate::pane::icon_name(&pv.path, Some(&meta));
        let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
        icons::paint(ui, icon, rect, theme::accent());
        ui.add(egui::Label::new(egui::RichText::new(&name).font(FontId::monospace(13.0)).strong()).wrap());
    });
    ui.add_space(8.0);
    match &pv.body {
        Body::None => {}
        Body::Image(uri) => {
            let avail = ui.available_width();
            egui::Image::new(uri)
                .max_size(vec2(avail, 260.0))
                .maintain_aspect_ratio(true)
                .show_loading_spinner(true)
                .ui(ui);
        }
        Body::Text(text, truncated) => {
            egui::ScrollArea::vertical().id_salt("preview-text").max_height(240.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(text).font(FontId::monospace(11.0)).color(theme::subtext0())).wrap());
            });
            if *truncated {
                widgets::caption(ui, "showing the first lines");
            }
        }
        Body::Folder(n) => {
            widgets::caption(ui, &format!("{n} item{}", crate::ops::plural(*n)));
        }
        Body::Binary => {
            widgets::caption(ui, "no preview");
        }
    }
    ui.add_space(10.0);
    widgets::hairline(ui);
    ui.add_space(4.0);
    meta_row(ui, "kind", kind_name(&meta, &pv.path));
    if meta.is_file() {
        meta_row(ui, "size", crate::ops::human(meta.len()));
    }
    meta_row(ui, "changed", crate::ops::when(meta.modified().ok()));
    let mode = std::os::unix::fs::MetadataExt::mode(&meta);
    meta_row(ui, "mode", format!("{:o} {}", mode & 0o777, octal(mode >> 16)));
    if let Some(dir) = pv.path.parent() {
        ui.add(
            egui::Label::new(egui::RichText::new(dir.display().to_string()).font(FontId::monospace(10.5)).color(theme::overlay0()))
                .wrap(),
        );
    }
}

/// The right side panel. `selected` is the pane's current selection.
pub fn show(ctx: &egui::Context, pv: &Preview) {
    egui::SidePanel::right("aura-files-preview")
        .resizable(true)
        .default_width(260.0)
        .min_width(180.0)
        .show(ctx, |ui| {
            ui.add_space(6.0);
            widgets::header(ui, "preview", "");
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("preview-panel").show(ui, |ui| details(ui, pv, ctx));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aura-files-pv-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn text_heads_stay_bounded_and_binary_is_spotted() {
        let dir = scratch("head");
        let many: String = (0..500).map(|i| format!("line {i}\n")).collect();
        std::fs::write(dir.join("big.txt"), &many).unwrap();
        let (text, truncated) = head(&dir.join("big.txt")).unwrap();
        assert!(truncated && text.lines().count() == MAX_LINES);
        let bytes: Vec<u8> = b"ok".iter().copied().chain(std::iter::repeat(0).take(5000)).collect();
        std::fs::write(dir.join("bin.dat"), &bytes).unwrap();
        assert!(head(&dir.join("bin.dat")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folders_count_and_selection_tracks() {
        let dir = scratch("folder");
        std::fs::create_dir_all(dir.join("box")).unwrap();
        std::fs::write(dir.join("box/a"), "").unwrap();
        let pv = load(Some(&dir.join("box")));
        assert!(matches!(pv.body, Body::Folder(1)));
        assert!(pv.same_as(Some(&dir.join("box"))) && !pv.same_as(None));
        assert!(load(None).same_as(None));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
