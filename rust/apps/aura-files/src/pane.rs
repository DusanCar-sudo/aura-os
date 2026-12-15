//! One file pane: the listing, path bar, and the actions it can ask for.

use std::path::{Path, PathBuf};

use aura_ui::{icons, theme, widgets};
use egui::{vec2, Align2, FontId, Key, RichText, Sense, Ui};

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Name,
    Size,
    Changed,
}

pub struct Pane {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub selected: Option<PathBuf>,
    last_click: Option<(PathBuf, std::time::Instant)>,
    pub history: Vec<PathBuf>,
    pub future: Vec<PathBuf>,
    pub sort: Sort,
    pub reverse: bool,
    pub show_hidden: bool,
    pub filter: String,
    addr: String,
    editing_addr: bool,
    /// set by move_selection, cleared after the list draws once
    scroll_hint: bool,
}

/// What the pane wants done — the app shell turns these into real work.
pub enum Action {
    Open(PathBuf),
    OpenDefault(PathBuf),
    Wallpaper(PathBuf),
    Terminal,
    CopyPath(PathBuf),
    Copy(Vec<PathBuf>),
    Cut(Vec<PathBuf>),
    PasteInto,
    ToOther { cut: bool },
    Rename(PathBuf),
    Delete(Vec<PathBuf>),
    NewFolder,
    NewFile,
    SelectAll,
    ToggleHidden,
    Refresh,
    Properties(PathBuf),
    Drop { onto: PathBuf, paths: Vec<PathBuf>, cut: bool },
}

impl Pane {
    pub fn new(path: PathBuf) -> Self {
        let mut p = Self {
            path,
            entries: vec![],
            selected: None,
            last_click: None,
            history: vec![],
            future: vec![],
            sort: Sort::Name,
            reverse: false,
            show_hidden: false,
            filter: String::new(),
            addr: String::new(),
            editing_addr: false,
            scroll_hint: false,
        };
        p.read_dir();
        p
    }

    pub fn read_dir(&mut self) {
        self.entries = list(&self.path, self.sort, self.reverse, &self.filter, self.show_hidden);
    }

    pub fn go(&mut self, path: PathBuf) {
        if path == self.path {
            return;
        }
        self.history.push(std::mem::replace(&mut self.path, path));
        self.future.clear();
        self.selected = None;
        self.editing_addr = false;
        self.read_dir();
    }

    pub fn back(&mut self) -> bool {
        let Some(prev) = self.history.pop() else { return false };
        self.future.push(std::mem::replace(&mut self.path, prev));
        self.selected = None;
        self.read_dir();
        true
    }

    pub fn forward(&mut self) -> bool {
        let Some(next) = self.future.pop() else { return false };
        self.history.push(std::mem::replace(&mut self.path, next));
        self.selected = None;
        self.read_dir();
        true
    }

    pub fn up(&mut self) {
        if let Some(parent) = self.path.parent() {
            self.go(parent.to_path_buf());
        }
    }

    /// The selection, or everything in the pane when nothing is picked.
    pub fn targets(&self) -> Vec<PathBuf> {
        match &self.selected {
            Some(s) if self.entries.iter().any(|e| &e.path == s) => vec![s.clone()],
            _ => self.entries.iter().map(|e| e.path.clone()).collect(),
        }
    }

    /// Start editing the address bar with the current path pre-filled.
    pub fn edit_address(&mut self) {
        self.addr = self.path.display().to_string();
        self.editing_addr = true;
    }

    /// The file listing plus the path bar; anything the user asked for comes back.
    pub fn body(&mut self, ui: &mut Ui, idx: usize, active: bool) -> Vec<Action> {
        let mut acts = vec![];
        if let Some(a) = self.path_bar(ui) {
            acts.push(a);
        }
        ui.add_space(2.0);
        egui::ScrollArea::vertical()
            .id_salt(("pane", idx))
            .drag_to_scroll(false)
            .show(ui, |ui| {
                // dropping anywhere on the pane background moves the files here
                if let Some(d) = self.drop_zone(ui, &self.path.clone()) {
                    acts.push(d);
                }
                let mut i = 0;
                while i < self.entries.len() {
                    let (act, dropped) = self.item_row(ui, i, active);
                    if let Some(a) = act {
                        acts.push(a);
                    }
                    if dropped {
                        // a drag removed the row on release in the source pane; re-list next frame
                        self.read_dir();
                    }
                    i += 1;
                }
            });
        self.scroll_hint = false;
        acts
    }

    /// Clickable full path, always visible, with a copy button; Ctrl+L (or the
    /// app shell) swaps it for an editable field.
    fn path_bar(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut act = None;
        ui.horizontal(|ui| {
            if self.editing_addr {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.addr)
                        .font(FontId::monospace(12.0))
                        .desired_width(ui.available_width() - 34.0),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let p = PathBuf::from(shellexpand_home(&self.addr));
                    if p.is_dir() {
                        act = Some(Action::Open(p));
                    } else {
                        self.addr = self.path.display().to_string();
                    }
                    self.editing_addr = false;
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.editing_addr = false;
                }
                return;
            }
            let mut room = ui.available_width() - 34.0;
            let parts: Vec<(String, PathBuf)> = {
                let mut v = vec![];
                let mut acc = PathBuf::new();
                for c in self.path.components() {
                    acc.push(c.as_os_str());
                    let name = match c {
                        std::path::Component::RootDir => "/".to_string(),
                        _ => c.as_os_str().to_string_lossy().to_string(),
                    };
                    v.push((name, acc.clone()));
                }
                v
            };
            // show the tail of a long path; the front collapses into "…"
            let mut start = 0;
            for (k, (name, _)) in parts.iter().enumerate() {
                let w = 20.0 + name.len() as f32 * 7.2;
                if room - w < 0.0 && k + 1 < parts.len() {
                    start = k;
                    room -= 18.0;
                }
                room -= w;
            }
            if start > 0 {
                ui.label(RichText::new("…").monospace().size(12.0).color(theme::overlay0()));
            }
            for (name, p) in parts.iter().skip(start) {
                if ui.button(RichText::new(name).monospace().size(12.0)).clicked() {
                    act = Some(Action::Open(p.clone()));
                }
            }
            if ui.button("⧉").on_hover_text("Copy path").clicked() {
                act = Some(Action::CopyPath(self.path.clone()));
            }
        });
        act
    }

    /// Keyboard list navigation: move the selection and scroll it into view.
    pub fn move_selection(&mut self, delta: isize) {
        if self.entries.is_empty() {
            return;
        }
        let cur = self
            .selected
            .as_ref()
            .and_then(|s| self.entries.iter().position(|e| &e.path == s))
            .map(|i| i as isize)
            .unwrap_or(-1);
        let next = (cur + delta).clamp(0, self.entries.len() as isize - 1) as usize;
        self.selected = Some(self.entries[next].path.clone());
        self.scroll_hint = true;
    }

    /// One entry row: select on click, open on double click, rich context
    /// menu, and a drag payload the other pane can drop.
    fn item_row(&mut self, ui: &mut Ui, i: usize, active: bool) -> (Option<Action>, bool) {
        // cloned so the menu closure can re-list the pane after a colour change
        let e = self.entries[i].clone();
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, widgets::ROW_H), Sense::click_and_drag());
        let here = self.selected.as_ref() == Some(&e.path);
        if here && self.scroll_hint {
            ui.scroll_to_rect(rect, None);
        }
        let p = ui.painter();
        if here && active {
            p.rect_filled(rect, theme::radius(), theme::surface1());
        } else if resp.hovered() {
            p.rect_filled(rect, theme::radius(), theme::surface0());
        }
        let meta = std::fs::symlink_metadata(&e.path).ok();
        let e_path = e.path.clone();
        let e_is_dir = e.is_dir;
        let fcolor = if e_is_dir { color_for(&e_path) } else { theme::text() };
        let name_color = fcolor;
        icons::paint(ui, icon_name(&e_path, meta.as_ref()), egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), vec2(14.0, 14.0)), if e_is_dir { fcolor } else { theme::subtext0() });
        p.text(egui::pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, &e.name, FontId::monospace(12.5), name_color);
        if !e.is_dir {
            p.text(egui::pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, crate::ops::human(e.size), FontId::monospace(11.0), theme::overlay0());
        }

        let mut act = None;
        if resp.clicked() {
            self.selected = Some(e.path.clone());
            let now = std::time::Instant::now();
            let double = self.last_click.as_ref().is_some_and(|(pth, t)| *pth == e.path && now.duration_since(*t).as_millis() < 400);
            self.last_click = Some((e.path.clone(), now));
            if double {
                act = Some(if e.is_dir { Action::Open(e.path.clone()) } else { Action::OpenDefault(e.path.clone()) });
            }
        }
        if resp.drag_started() {
            // dragging carries the selection (or the whole pane if nothing is picked)
            egui::DragAndDrop::set_payload(ui.ctx(), self.targets());
        }

        resp.context_menu(|ui| {
            let t = self.targets();
            if ui.button("Open").clicked() {
                act = Some(if e.is_dir { Action::Open(e.path.clone()) } else { Action::OpenDefault(e.path.clone()) });
                ui.close_menu();
            }
            if !e.is_dir && icon_name(&e.path, meta.as_ref()) == "file-image" && ui.button("Set as Wallpaper").clicked() {
                act = Some(Action::Wallpaper(e.path.clone()));
                ui.close_menu();
            }
            if ui.button("Open in terminal").clicked() {
                act = Some(Action::Terminal);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Copy path").clicked() {
                act = Some(Action::CopyPath(e.path.clone()));
                ui.close_menu();
            }
            if ui.button(format!("Copy{}", count_suffix(&t))).clicked() {
                act = Some(Action::Copy(t.clone()));
                ui.close_menu();
            }
            if ui.button(format!("Cut{}", count_suffix(&t))).clicked() {
                act = Some(Action::Cut(t.clone()));
                ui.close_menu();
            }
            if ui.button("Paste here").clicked() {
                act = Some(Action::PasteInto);
                ui.close_menu();
            }
            if ui.button("To other pane").clicked() {
                act = Some(Action::ToOther { cut: false });
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Refresh").clicked() {
                act = Some(Action::Refresh);
                ui.close_menu();
            }
            if ui.button(format!("Rename{}", one_only(&t))).clicked() && t.len() == 1 {
                act = Some(Action::Rename(t[0].clone()));
                ui.close_menu();
            }
            if ui.button(format!("Delete{}", count_suffix(&t))).clicked() {
                act = Some(Action::Delete(t.clone()));
                ui.close_menu();
            }
            if ui.button(format!("Properties{}", one_only(&t))).clicked() && t.len() == 1 {
                act = Some(Action::Properties(t[0].clone()));
                ui.close_menu();
            }
            ui.separator();
            if e.is_dir {
                ui.menu_button("Set colour", |ui| {
                    for (name, color) in PALETTE {
                        let _ = color;
                        if ui.button(name).clicked() {
                            set_color(&e.path, Some(name));
                            self.read_dir();
                            ui.close_menu();
                        }
                    }
                    if ui.button("default").clicked() {
                        set_color(&e.path, None);
                        self.read_dir();
                        ui.close_menu();
                    }
                });
            }
            if ui.button("New folder").clicked() {
                act = Some(Action::NewFolder);
                ui.close_menu();
            }
            if ui.button("New file").clicked() {
                act = Some(Action::NewFile);
                ui.close_menu();
            }
            if ui.button("Select all").clicked() {
                act = Some(Action::SelectAll);
                ui.close_menu();
            }
            if ui.button("Toggle hidden").clicked() {
                act = Some(Action::ToggleHidden);
                ui.close_menu();
            }
        });

        // the drop target for a drag from the other pane (or this one)
        let dropped = resp.dnd_hover_payload::<Vec<PathBuf>>().is_some();
        if let Some(paths) = resp.dnd_release_payload::<Vec<PathBuf>>() {
            if !paths.contains(&e.path) {
                let cut = ui.input(|i| i.modifiers.ctrl);
                act = Some(Action::Drop { onto: e.path.clone(), paths: paths.to_vec(), cut });
            }
        }
        (act, dropped)
    }

    /// Accept a drop on the pane background: move (Ctrl = copy) into this folder.
    fn drop_zone(&mut self, ui: &mut Ui, onto: &Path) -> Option<Action> {
        let (_, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 0.0), Sense::hover());
        if resp.dnd_hover_payload::<Vec<PathBuf>>().is_some() {
            let h = rect_of(ui);
            ui.painter().rect_stroke(h, theme::radius(), egui::Stroke::new(2.0_f32, theme::accent()), egui::StrokeKind::Inside);
        }
        if let Some(paths) = resp.dnd_release_payload::<Vec<PathBuf>>() {
            if paths.iter().all(|p| p.parent() != Some(onto)) {
                let cut = ui.input(|i| i.modifiers.ctrl);
                return Some(Action::Drop { onto: onto.to_path_buf(), paths: paths.to_vec(), cut });
            }
        }
        None
    }
}

fn rect_of(ui: &Ui) -> egui::Rect {
    egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 20.0))
}

fn count_suffix(t: &[PathBuf]) -> String {
    if t.len() > 1 { format!(" {} items", t.len()) } else { String::new() }
}

fn one_only(t: &[PathBuf]) -> String {
    if t.len() == 1 { String::new() } else { " (select one)".to_string() }
}

fn shellexpand_home(s: &str) -> String {
    s.trim().replacen('~', &crate::ops::home().display().to_string(), 1)
}

// ── folder colours ─────────────────────────────────────────────────────────
// The palette (name → color), a per-folder override file, and the built-in
// rules: Aura folders stand out, drives and personal folders get their own hue.

pub const PALETTE: [(&str, egui::Color32); 9] = [
    ("purple", egui::Color32::from_rgb(0xCB, 0xA6, 0xF7)),
    ("blue", egui::Color32::from_rgb(0x89, 0xB4, 0xFA)),
    ("cyan", egui::Color32::from_rgb(0x94, 0xE2, 0xD5)),
    ("green", egui::Color32::from_rgb(0xA6, 0xE3, 0xA1)),
    ("yellow", egui::Color32::from_rgb(0xF9, 0xE2, 0xAF)),
    ("orange", egui::Color32::from_rgb(0xFA, 0xB3, 0x87)),
    ("red", egui::Color32::from_rgb(0xF3, 0x8B, 0xA8)),
    ("pink", egui::Color32::from_rgb(0xF5, 0xC2, 0xE7)),
    ("slate", egui::Color32::from_rgb(0x93, 0x99, 0xB2)),
];

const AURA_COLOR: egui::Color32 = egui::Color32::from_rgb(0xFA, 0xB3, 0x87); // orange
const DRIVE_COLOR: egui::Color32 = egui::Color32::from_rgb(0x89, 0xB4, 0xFA); // blue
const PLACES_COLOR: egui::Color32 = egui::Color32::from_rgb(0x94, 0xE2, 0xD5); // cyan

fn colors_file() -> PathBuf {
    PathBuf::from(std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", crate::ops::home().display())))
        .join("aura-files/folder-colors")
}

/// `name <path>` lines; the map is cached until the file changes.
fn custom_map() -> std::collections::HashMap<PathBuf, egui::Color32> {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(PathBuf, std::time::SystemTime, std::collections::HashMap<PathBuf, egui::Color32>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap();
    let mtime = std::fs::metadata(colors_file()).and_then(|m| m.modified()).ok();
    if let (Some(when), Some((seen_path, seen, map))) = (mtime, cache.as_ref()) {
        if *seen_path == colors_file() && when == *seen {
            return map.clone();
        }
    }
    let mut map = std::collections::HashMap::new();
    if let Ok(text) = std::fs::read_to_string(colors_file()) {
        for line in text.lines() {
            if let Some((name, p)) = line.split_once(' ') {
                if let Some((_, color)) = PALETTE.iter().find(|(n, _)| *n == name) {
                    map.insert(PathBuf::from(p), *color);
                }
            }
        }
    }
    if let Some(when) = mtime {
        *cache = Some((colors_file(), when, map.clone()));
    }
    map
}

fn write_colors(entries: &[(String, PathBuf)]) {
    if let Some(dir) = colors_file().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text: String = entries.iter().map(|(n, p)| format!("{n} {}\n", p.display())).collect();
    let _ = std::fs::write(colors_file(), text);
}

/// Remember (or clear, with `None`) the colour of one folder.
pub fn set_color(path: &Path, name: Option<&str>) {
    let mut entries: Vec<(String, PathBuf)> = std::fs::read_to_string(colors_file())
        .map(|t| {
            t.lines()
                .filter_map(|l| l.split_once(' ').map(|(n, p)| (n.to_string(), PathBuf::from(p))))
                .filter(|(_, p)| p != path)
                .collect()
        })
        .unwrap_or_default();
    if let Some(n) = name {
        entries.push((n.to_string(), path.to_path_buf()));
    }
    write_colors(&entries);
}

/// The colour a folder's icon and name should wear.
pub fn color_for(path: &Path) -> egui::Color32 {
    if let Some(c) = custom_map().get(path) {
        return *c;
    }
    let s = path.display().to_string();
    if path.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().contains("aura")) {
        return AURA_COLOR;
    }
    if ["/mnt/", "/media/", "/run/media/"].iter().any(|p| s.starts_with(p)) {
        return DRIVE_COLOR;
    }
    if let Some(rest) = s.strip_prefix(format!("{}/", crate::ops::home().display()).as_str()) {
        let first = rest.split('/').next().unwrap_or("");
        if ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"].contains(&first) {
            return PLACES_COLOR;
        }
    }
    theme::accent()
}

/// Icon pack name for a path, by what it looks like.
pub fn icon_name(path: &Path, meta: Option<&std::fs::Metadata>) -> &'static str {
    let Some(meta) = meta else { return "file-plain" };
    if meta.is_dir() {
        return "files";
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "txt" | "md" | "log" | "rst" => "file-text",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif" | "heic" | "heif" | "tiff" | "tif" | "jxl" | "jfif" => "file-image",
        "pdf" => "file-pdf",
        "sh" | "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "go" | "toml" | "json" | "yaml" | "yml" => "code",
        "mp4" | "mkv" | "webm" | "avi" | "mov" => "media",
        "mp3" | "flac" | "ogg" | "wav" | "opus" => "audio",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rpm" | "deb" => "package",
        "exe" | "bin" | "so" | "o" => "file-exec",
        "desktop" | "service" | "conf" => "system",
        _ => "file-plain",
    }
}

pub fn list(dir: &Path, sort: Sort, reverse: bool, filter: &str, hidden: bool) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let f = filter.to_lowercase();
    let mut v: Vec<Entry> = rd
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            (hidden || !name.starts_with('.')) && (f.is_empty() || name.to_lowercase().contains(&f))
        })
        .map(|e| {
            let meta = e.metadata().ok();
            Entry {
                path: e.path(),
                name: e.file_name().to_string_lossy().to_string(),
                is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                modified: meta.and_then(|m| m.modified().ok()),
            }
        })
        .collect();
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| match sort {
        Sort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        Sort::Size => a.size.cmp(&b.size),
        Sort::Changed => a.modified.cmp(&b.modified),
    }));
    if reverse {
        // folders still lead; only the file tail flips
        let split = v.partition_point(|e| e.is_dir);
        v[split..].reverse();
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aura-files-pane-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_first_then_names() {
        let dir = scratch("sort");
        std::fs::write(dir.join("b.txt"), "xx").unwrap();
        std::fs::write(dir.join("a.txt"), "").unwrap();
        std::fs::create_dir_all(dir.join("zdir")).unwrap();
        let got = list(&dir, Sort::Name, false, "", false);
        let names: Vec<&str> = got.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["zdir", "a.txt", "b.txt"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reverse_keeps_folders_first() {
        let dir = scratch("rev");
        std::fs::write(dir.join("a.txt"), "").unwrap();
        std::fs::write(dir.join("z.txt"), "").unwrap();
        let got = list(&dir, Sort::Name, true, "", false);
        let names: Vec<&str> = got.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["z.txt", "a.txt"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn filter_and_hidden() {
        let dir = scratch("filter");
        std::fs::write(dir.join(".secret"), "").unwrap();
        std::fs::write(dir.join("report.txt"), "").unwrap();
        assert_eq!(list(&dir, Sort::Name, false, "", false).len(), 1);
        assert_eq!(list(&dir, Sort::Name, false, "", true).len(), 2);
        assert_eq!(list(&dir, Sort::Name, false, "rep", false)[0].name, "report.txt");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn icons_land_on_a_pack_name() {
        assert_eq!(icon_name(Path::new("/x/a.png"), None), "file-plain");
        let dir = scratch("icon");
        std::fs::write(dir.join("a.png"), "").unwrap();
        let meta = std::fs::metadata(dir.join("a.png")).ok();
        assert_eq!(icon_name(&dir.join("a.png"), meta.as_ref()), "file-image");
        std::fs::create_dir_all(dir.join("d")).unwrap();
        let dmeta = std::fs::metadata(dir.join("d")).ok();
        assert_eq!(icon_name(&dir.join("d"), dmeta.as_ref()), "files");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn address_bar_understands_home() {
        assert!(shellexpand_home("~/docs").starts_with('/'));
        assert_eq!(shellexpand_home(" /tmp "), "/tmp");
    }

    #[test]
    fn folder_colors_save_load_and_apply() {
        let dir = scratch("colors");
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        set_color(&dir.join("box"), Some("red"));
        set_color(&dir.join("other"), Some("green"));
        set_color(&dir.join("box"), None); // replaced by later write for same path
        set_color(&dir.join("box"), Some("cyan"));
        let got = custom_map();
        assert_eq!(got.len(), 2);
        assert_eq!(got[&dir.join("box")], PALETTE[2].1); // cyan
        assert_eq!(color_for(&dir.join("box")), PALETTE[2].1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn builtin_rules_color_aura_drives_places() {
        let dir = scratch("rules");
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg")); // no overrides
        let aura = dir.join("aura");
        std::fs::create_dir_all(&aura).unwrap();
        assert_eq!(color_for(&aura), AURA_COLOR);
        assert_eq!(color_for(Path::new("/mnt/stick/films")), DRIVE_COLOR);
        assert_eq!(color_for(&crate::ops::home().join("Downloads")), PLACES_COLOR);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
