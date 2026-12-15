//! Aura files — a two-pane file manager that runs on any Linux desktop.

mod drives;
mod ops;
mod pane;
mod preview;

use std::path::PathBuf;

use aura_ui::{theme, widgets};
use egui::{FontId, Key, RichText};
use pane::{Action, Pane, Sort};

pub fn main() -> eframe::Result<()> {
    let start = std::env::args().nth(1).map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(ops::home);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1060.0, 660.0])
            .with_min_inner_size([560.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Aura files",
        options,
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx, &ThemeChoice::load().resolved());
            Ok(Box::new(App::new(start, cc.egui_ctx.clone())))
        }),
    )
}

/// Which colours to wear: follow the system (aura theme, else light/dark) or pin one.
#[derive(Clone, Copy, PartialEq)]
enum ThemeChoice {
    Auto,
    Light,
    Dark,
}

fn theme_file() -> PathBuf {
    let cfg = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", ops::home().display()));
    PathBuf::from(cfg).join("aura-files/theme")
}

impl ThemeChoice {
    fn load() -> Self {
        match std::fs::read_to_string(theme_file()).unwrap_or_default().trim() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::Auto,
        }
    }

    fn save(self) {
        if let Some(dir) = theme_file().parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let v = match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Auto => "auto",
        };
        let _ = std::fs::write(theme_file(), v);
    }

    fn resolved(self) -> theme::ThemeId {
        match self {
            Self::Auto => theme::ThemeId::detect(),
            Self::Light => theme::ThemeId::Scheme(theme::Scheme::Light),
            Self::Dark => theme::ThemeId::Scheme(theme::Scheme::Dark),
        }
    }
}

enum Dialog {
    Rename(PathBuf, String),
    NewFolder(String),
    NewFile(String),
    ConfirmDelete(Vec<PathBuf>),
    Properties(PathBuf),
}

struct App {
    panes: [Pane; 2],
    active: usize,
    split: bool,
    show_preview: bool,
    clipboard: (Vec<PathBuf>, bool), // paths, cut
    dialog: Option<Dialog>,
    status: String,
    jobs: std::sync::mpsc::Sender<ops::Job>,
    done: std::sync::mpsc::Receiver<String>,
    tree: drives::Tree,
    preview: preview::Preview,
    next_mount_check: std::time::Instant,
    theme_choice: ThemeChoice,
}

impl App {
    fn new(start: PathBuf, ctx: egui::Context) -> Self {
        let (jobs, done) = ops::worker(ctx);
        Self {
            panes: [Pane::new(start.clone()), Pane::new(start)],
            active: 0,
            split: false,
            show_preview: true,
            clipboard: (vec![], false),
            dialog: None,
            status: String::new(),
            jobs,
            done,
            tree: drives::Tree::new(),
            preview: preview::load(None),
            next_mount_check: std::time::Instant::now(),
            theme_choice: ThemeChoice::load(),
        }
    }

    fn pane(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }

    fn selection(&self) -> Option<PathBuf> {
        self.panes[self.active].selected.clone()
    }

    fn put_clipboard(&mut self, ctx: &egui::Context, cut: bool) {
        let paths = self.pane().targets();
        if paths.is_empty() {
            return;
        }
        let joined: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        ctx.copy_text(joined.join("\n")); // so Event::Paste fires even after a restart
        self.clipboard = (paths, cut);
        self.status = if cut { "Cut to clipboard".into() } else { "Copied to clipboard".into() };
    }

    fn paste_clipboard(&mut self) {
        let (paths, cut) = self.clipboard.clone();
        if paths.is_empty() {
            return;
        }
        let to = self.pane().path.clone();
        let _ = self.jobs.send(ops::Job::Paste { paths, to, cut });
        self.status = "Working…".into();
    }

    /// File work the pane asked for.
    fn act(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::Open(p) => {
                self.pane().go(p);
                self.after_nav();
            }
            Action::Wallpaper(p) => {
                self.status = ops::launch("aura-set-wallpaper", &[p.display().to_string()], None)
                    .err().unwrap_or_else(|| "Setting wallpaper…".into());
            }
            Action::OpenDefault(p) => {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let text_ext = matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("txt" | "md" | "log" | "conf" | "toml" | "json" | "sh" | "rs" | "py" | "yml" | "yaml"));
                let res = if text_ext { ops::open_text(&p) } else { ops::open_default(&p) };
                self.status = res.err().map(|e| format!("{name}: {e}")).unwrap_or_else(|| format!("Opening {name}"));
            }
            Action::Terminal => {
                let dir = self.pane().path.clone();
                self.status = ops::open_terminal(&dir).err().unwrap_or_else(|| "Terminal opened".into());
            }
            Action::CopyPath(p) => {
                ctx.copy_text(p.display().to_string());
                self.status = format!("Path copied: {}", p.display());
            }
            Action::Copy(_) => self.put_clipboard(ctx, false),
            Action::Cut(_) => self.put_clipboard(ctx, true),
            Action::PasteInto => self.paste_clipboard(),
            Action::ToOther { cut } => {
                let paths = self.pane().targets();
                let to = self.panes[1 - self.active].path.clone();
                if !paths.is_empty() {
                    let _ = self.jobs.send(ops::Job::Paste { paths, to, cut });
                    self.status = if cut { "Moving…".into() } else { "Copying…".into() };
                }
            }
            Action::Rename(p) => {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                self.dialog = Some(Dialog::Rename(p, name));
            }
            Action::Delete(paths) => self.dialog = Some(Dialog::ConfirmDelete(paths)),
            Action::NewFolder => self.dialog = Some(Dialog::NewFolder(String::new())),
            Action::NewFile => self.dialog = Some(Dialog::NewFile(String::new())),
            Action::SelectAll => {
                // the whole pane counts as the target when nothing is picked
                self.pane().selected = self.pane().entries.last().map(|e| e.path.clone());
            }
            Action::ToggleHidden => {
                let p = self.pane();
                p.show_hidden = !p.show_hidden;
                p.read_dir();
                self.status = if p.show_hidden { "Hidden files shown".into() } else { "Hidden files hidden".into() };
            }
            Action::Refresh => {
                self.pane().read_dir();
                self.status = "Refreshed".into();
            }
            Action::Properties(p) => self.dialog = Some(Dialog::Properties(p)),
            Action::Drop { onto, paths, cut } => {
                let _ = self.jobs.send(ops::Job::Paste { paths, to: onto, cut });
                self.status = if cut { "Moving…".into() } else { "Copying…".into() };
            }
        }
    }

    fn after_nav(&mut self) {
        let cur = self.pane().path.clone();
        self.tree.reveal(&cur);
        self.preview = preview::load(None);
    }

    /// Ctrl+C/X/V arrive here as events, not key presses.
    fn copy_cut_paste(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let wants_keys = ctx.wants_keyboard_input();
        for ev in &raw.events {
            match ev {
                egui::Event::Copy if !wants_keys => self.put_clipboard(ctx, false),
                egui::Event::Cut if !wants_keys => self.put_clipboard(ctx, true),
                egui::Event::Paste(_) if !wants_keys && !self.clipboard.0.is_empty() => self.paste_clipboard(),
                _ => {}
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let (tab, alt_left, alt_right, alt_up, backspace, ctrl_r, ctrl_l, ctrl_a, f2, del, enter, esc, f3, f5, f6, ctrl_shift_n, up, down, pageup, pagedown) =
            ctx.input(|i| {
                (
                    i.key_pressed(Key::Tab),
                    i.key_pressed(Key::ArrowLeft) && i.modifiers.alt,
                    i.key_pressed(Key::ArrowRight) && i.modifiers.alt,
                    i.key_pressed(Key::ArrowUp) && i.modifiers.alt,
                    i.key_pressed(Key::Backspace) && !i.modifiers.any(),
                    i.key_pressed(Key::R) && i.modifiers.ctrl,
                    i.key_pressed(Key::L) && i.modifiers.ctrl,
                    i.key_pressed(Key::A) && i.modifiers.ctrl,
                    i.key_pressed(Key::F2),
                    i.key_pressed(Key::Delete),
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::F3),
                    i.key_pressed(Key::F5),
                    i.key_pressed(Key::F6),
                    i.key_pressed(Key::N) && i.modifiers.ctrl && i.modifiers.shift,
                    i.key_pressed(Key::ArrowUp) && !i.modifiers.any(),
                    i.key_pressed(Key::ArrowDown) && !i.modifiers.any(),
                    i.key_pressed(Key::PageUp),
                    i.key_pressed(Key::PageDown),
                )
            });
        if esc {
            self.dialog = None;
            return;
        }
        if self.dialog.is_some() || ctx.wants_keyboard_input() {
            return; // the dialog or a text field owns the keys
        }
        if tab {
            self.active = 1 - self.active;
        }
        if backspace {
            self.pane().up();
            self.after_nav();
        } else if alt_left {
            self.pane().back();
            self.after_nav();
        } else if alt_right {
            self.pane().forward();
            self.after_nav();
        } else if alt_up {
            self.pane().up();
            self.after_nav();
        }
        if up || pageup {
            self.pane().move_selection(if pageup { -15 } else { -1 });
        }
        if down || pagedown {
            self.pane().move_selection(if pagedown { 15 } else { 1 });
        }
        if ctrl_r || (f5 && !self.split) {
            self.pane().read_dir();
            self.status = "Refreshed".into();
        }
        if f5 && self.split {
            self.act(ctx, Action::ToOther { cut: false });
        }
        if f6 && self.split {
            self.act(ctx, Action::ToOther { cut: true });
        }
        if f3 {
            self.split = !self.split;
        }
        if ctrl_l {
            self.pane().edit_address();
        }
        if ctrl_a {
            self.pane().selected = self.pane().entries.last().map(|e| e.path.clone());
        }
        if f2 {
            if let Some(p) = self.selection() {
                self.act(ctx, Action::Rename(p));
            }
        }
        if del {
            let targets = self.pane().targets();
            self.act(ctx, Action::Delete(targets));
        }
        if enter {
            if let Some(p) = self.selection() {
                let is_dir = p.is_dir();
                self.act(ctx, if is_dir { Action::Open(p) } else { Action::OpenDefault(p) });
            }
        }
        if ctrl_shift_n {
            self.act(ctx, Action::NewFolder);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let btn = |ui: &mut egui::Ui, label: &str, tip: &str| ui.button(label).on_hover_text(tip);
            if btn(ui, "←", "Back (Alt+←)").clicked() {
                self.pane().back();
                self.after_nav();
            }
            if btn(ui, "→", "Forward (Alt+→)").clicked() {
                self.pane().forward();
                self.after_nav();
            }
            if btn(ui, "↑", "Up (Alt+↑)").clicked() {
                self.pane().up();
                self.after_nav();
            }
            if btn(ui, "⟳", "Refresh (Ctrl+R)").clicked() {
                self.pane().read_dir();
            }
            ui.separator();
            if btn(ui, "⧉ Copy", "Copy (Ctrl+C)").clicked() {
                self.put_clipboard(ctx, false);
            }
            if btn(ui, "✂ Cut", "Cut (Ctrl+X)").clicked() {
                self.put_clipboard(ctx, true);
            }
            if btn(ui, "Paste", "Paste (Ctrl+V)").clicked() {
                self.paste_clipboard();
            }
            if btn(ui, "✎ Rename", "Rename (F2)").clicked() {
                if let Some(p) = self.selection() {
                    self.act(ctx, Action::Rename(p));
                }
            }
            if btn(ui, "🗑", "Delete (Del)").clicked() {
                let targets = self.pane().targets();
                self.act(ctx, Action::Delete(targets));
            }
            ui.separator();
            if self.split && btn(ui, "Copy →", "Copy selection to the other pane (F5)").clicked() {
                self.act(ctx, Action::ToOther { cut: false });
            }
            if self.split && btn(ui, "Move →", "Move selection to the other pane (F6)").clicked() {
                self.act(ctx, Action::ToOther { cut: true });
            }
            if btn(ui, if self.split { "⊟ Single" } else { "⊞ Split" }, "Split view (F3)").clicked() {
                self.split = !self.split;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("◐", |ui| {
                    for (label, choice) in [("auto", ThemeChoice::Auto), ("light", ThemeChoice::Light), ("dark", ThemeChoice::Dark)] {
                        let mark = if self.theme_choice == choice { "● " } else { "  " };
                        if ui.button(format!("{mark}{label}")).clicked() {
                            self.theme_choice = choice;
                            choice.save();
                            theme::apply(ctx, &choice.resolved());
                            self.status = format!("Theme: {label}");
                            ui.close_menu();
                        }
                    }
                });
                if btn(ui, "👁", "Preview panel").clicked() {
                    self.show_preview = !self.show_preview;
                }
                let sort_label = match self.pane().sort {
                    Sort::Name => "name",
                    Sort::Size => "size",
                    Sort::Changed => "changed",
                };
                ui.menu_button(format!("▼ {sort_label}"), |ui| {
                    for (label, s) in [("name", Sort::Name), ("size", Sort::Size), ("changed", Sort::Changed)] {
                        if ui.button(label).clicked() {
                            self.pane().sort = s;
                            self.pane().read_dir();
                            ui.close_menu();
                        }
                    }
                });
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        if self.next_mount_check.elapsed().as_secs() >= 3 {
            self.tree.refresh();
            self.next_mount_check = std::time::Instant::now();
        }
        let current = self.pane().path.clone();
        if let Some(p) = self.tree.show(ui, &current) {
            self.pane().go(p);
            self.after_nav();
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.horizontal(|ui| {
            let n = self.pane().entries.len();
            widgets::caption(ui, &format!("{} item{}", n, ops::plural(n)));
            if !self.clipboard.0.is_empty() {
                widgets::caption(ui, &format!("· {} in clipboard{}", self.clipboard.0.len(), if self.clipboard.1 { " (cut)" } else { "" }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(&self.status).font(FontId::monospace(11.0)).color(theme::subtext0())).wrap());
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let cwd = self.pane().path.clone();
        let Some(d) = &mut self.dialog else { return };
        let mut close = false;
        let kind_is_folder = matches!(d, Dialog::NewFolder(_));
        egui::Window::new("Aura files").collapsible(false).resizable(false).show(ctx, |ui| match d {
            Dialog::Rename(p, name) => {
                widgets::header(ui, "rename", "");
                ui.add(egui::TextEdit::singleline(name).font(FontId::monospace(13.0)));
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() {
                        let to = p.parent().unwrap_or(&ops::home()).join(name.trim());
                        if !name.trim().is_empty() && std::fs::rename(p, &to).is_ok() {
                            self.status = "Renamed".into();
                        } else {
                            self.status = format!("Can't rename to {}", name.trim());
                        }
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            }
            Dialog::NewFolder(name) | Dialog::NewFile(name) => {
                widgets::header(ui, if kind_is_folder { "new folder" } else { "new file" }, "");
                ui.add(egui::TextEdit::singleline(name).font(FontId::monospace(13.0)));
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() && !name.trim().is_empty() {
                        let target = ops::free_name(&cwd, name.trim());
                        let res = if kind_is_folder { std::fs::create_dir(&target) } else { std::fs::write(&target, b"") };
                        self.status = match res {
                            Ok(()) => "Created".into(),
                            Err(e) => format!("{e}"),
                        };
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            }
            Dialog::ConfirmDelete(paths) => {
                widgets::header(ui, "delete?", &format!("{} item{}, for good", paths.len(), ops::plural(paths.len())));
                for p in paths.iter().take(8) {
                    widgets::caption(ui, &p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                }
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        let _ = self.jobs.send(ops::Job::Delete { paths: paths.clone() });
                        self.status = "Deleting…".into();
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            }
            Dialog::Properties(p) => {
                widgets::header(ui, "properties", "");
                let pv = preview::load(Some(p));
                match pv.body {
                    preview::Body::Folder(n) => { widgets::row(ui, "", "contains", &format!("{n} item{}", ops::plural(n))); }
                    preview::Body::Text(ref t, _) => { widgets::row(ui, "", "first line", t.lines().next().unwrap_or("")); }
                    preview::Body::Image(_) => { widgets::row(ui, "", "kind", "image"); }
                    preview::Body::Binary | preview::Body::None => {}
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            }
        });
        if close {
            self.dialog = None;
            self.panes[0].read_dir();
            self.panes[1].read_dir();
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.copy_cut_paste(ctx, raw_input);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Ok(msg) = self.done.try_recv() {
            self.status = msg;
            self.panes[0].read_dir();
            self.panes[1].read_dir();
            self.tree.refresh();
            self.preview = preview::load(self.selection().as_deref());
        }

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            self.toolbar(ui, ctx);
            ui.add_space(2.0);
        });

        egui::SidePanel::left("drives").exact_width(150.0).show(ctx, |ui| {
            ui.add_space(6.0);
            self.sidebar(ui);
        });

        if self.show_preview {
            preview::show(ctx, &self.preview);
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.split {
                let mut acts: [Vec<Action>; 2] = [vec![], vec![]];
                ui.columns(2, |cols| {
                    for (i, col) in cols.iter_mut().enumerate() {
                        let idx = if i == 0 { self.active } else { 1 - self.active };
                        let active = i == 0;
                        acts[i] = self.panes[idx].body(col, idx, active);
                    }
                });
                for (i, list) in acts.into_iter().enumerate() {
                    for a in list {
                        let was = self.active;
                        self.active = i;
                        self.act(ctx, a);
                        self.active = was;
                    }
                }
            } else {
                let idx = self.active;
                for a in self.pane().body(ui, idx, true) {
                    self.act(ctx, a);
                }
            }
            self.status_bar(ui);
        });

        // selection changed → new preview
        let sel = self.selection();
        if !self.preview.same_as(sel.as_deref()) {
            self.preview = preview::load(sel.as_deref());
        }

        self.keys(ctx);
        self.dialogs(ctx);
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}
