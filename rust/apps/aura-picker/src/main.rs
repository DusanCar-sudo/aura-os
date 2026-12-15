//! Native application launcher and line picker for Aura system tools.
use aura_ui::{theme, widgets};
use egui::{Key, ViewportCommand};
use gio::{prelude::*, AppInfo};
use std::{collections::BTreeMap, env, fs, io, process::Command};

fn matches(text: &str, query: &str) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !c.is_whitespace())
        .all(|c| chars.any(|t| t == c))
}

fn counts() -> BTreeMap<String, u64> {
    let dir = gio::glib::user_cache_dir();
    let cache = fs::read_to_string(dir.join("aura-launches"))
        .or_else(|_| fs::read_to_string(dir.join("fuzzel")))
        .unwrap_or_default();
    cache
        .lines()
        .filter_map(|line| {
            let (id, n) = line.rsplit_once('|')?;
            Some((id.to_owned(), n.parse().ok()?))
        })
        .collect()
}

fn launch(app: &AppInfo) -> Result<(), gio::glib::Error> {
    app.launch(&[], None::<&gio::AppLaunchContext>)?;
    if let Some(id) = app.id() {
        let mut usage = counts();
        let n = usage.entry(id.to_string()).or_default();
        *n = n.saturating_add(1);
        let data = usage
            .iter()
            .map(|(k, v)| format!("{k}|{v}\n"))
            .collect::<String>();
        if let Err(e) = fs::write(gio::glib::user_cache_dir().join("aura-launches"), data) {
            eprintln!("{e}");
        }
        let _ = Command::new("aura-os-recent")
            .args(["log", "a", id.trim_end_matches(".desktop")])
            .status();
    }
    Ok(())
}

#[derive(Default)]
struct Picker {
    title: String,
    labels: Vec<String>,
    apps: Vec<AppInfo>,
    query: String,
    selected: usize,
    focused: bool,
    index: bool,
    entry: bool,
    error: String,
    done: bool,
}

impl eframe::App for Picker {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.done {
            return;
        }
        let focus = ctx.input(|i| i.viewport().focused);
        if ctx.input(|i| i.key_pressed(Key::Escape) || i.viewport().close_requested())
            || (self.focused && focus == Some(false))
        {
            std::process::exit(1);
        }
        self.focused |= focus == Some(true);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::base()).inner_margin(12))
            .show(ctx, |ui| {
                widgets::header(ui, &self.title, "");
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(if self.entry { "Type a name" } else { "Search" })
                        .desired_width(f32::INFINITY),
                );
                field.request_focus();
                if self.entry {
                    if ui.button("Save").clicked() || ctx.input(|i| i.key_pressed(Key::Enter)) {
                        println!("{}", self.query.trim());
                        self.done = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    return;
                }
                let ids: Vec<_> = self
                    .labels
                    .iter()
                    .enumerate()
                    .filter_map(|(i, label)| matches(label, &self.query).then_some(i))
                    .collect();
                let down = ctx.input(|i| i.key_pressed(Key::ArrowDown));
                let up = ctx.input(|i| i.key_pressed(Key::ArrowUp));
                if field.changed() {
                    self.selected = 0;
                }
                if down {
                    self.selected = (self.selected + 1).min(ids.len().saturating_sub(1));
                }
                if up {
                    self.selected = self.selected.saturating_sub(1);
                }
                if !self.error.is_empty() {
                    ui.colored_label(theme::bad(), &self.error);
                }
                if ids.is_empty() {
                    ui.label("No matches");
                    return;
                }
                let mut choice = None;
                if ctx.input(|i| i.key_pressed(Key::Enter)) {
                    choice = ids.get(self.selected).copied();
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (pos, &id) in ids.iter().enumerate() {
                        let label = &self.labels[id];
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 28.),
                            egui::Sense::click(),
                        );
                        let active = pos == self.selected;
                        if active && (field.changed() || up || down) {
                            response.scroll_to_me(None);
                        }
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        if active || response.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                4.,
                                if active {
                                    theme::surface1()
                                } else {
                                    theme::surface0()
                                },
                            );
                        }
                        let color = widgets::spectrum(id);
                        let at = rect.left_center() + egui::vec2(13., 0.);
                        if self.apps.is_empty() {
                            ui.painter().circle_filled(at, 3., color);
                        } else {
                            let categories = self.apps[id]
                                .downcast_ref::<gio::DesktopAppInfo>()
                                .and_then(|app| app.categories())
                                .unwrap_or_default();
                            let icon = match label.to_lowercase().as_str() {
                                s if s.contains("terminal") => "terminal",
                                s if s.contains("files") || s == "dolphin" => "files",
                                s if s.contains("settings") => "settings",
                                s if s.contains("aura") => "aura",
                                s if s.contains("code") => "code",
                                s if s.contains("audio") => "audio",
                                s if s.contains("video") => "media",
                                _ if categories.contains("Network") => "network",
                                _ if categories.contains("Graphics") => "file-image",
                                _ if categories.contains("Development") => "code",
                                _ if categories.contains("Office") => "file-text",
                                _ if categories.contains("AudioVideo") => "media",
                                _ if categories.contains("System") => "system",
                                _ => "package",
                            };
                            aura_ui::icons::paint(
                                ui,
                                icon,
                                egui::Rect::from_center_size(at, egui::vec2(16., 16.)),
                                color,
                            );
                        }
                        let area = egui::Rect::from_min_max(
                            rect.min + egui::vec2(29., 0.),
                            rect.max - egui::vec2(6., 0.),
                        );
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(area)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        child.add(
                            egui::Label::new(label)
                                .truncate()
                                .sense(egui::Sense::hover()),
                        );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            choice = Some(id);
                        }
                    }
                });
                if let Some(id) = choice {
                    if let Some(app) = self.apps.get(id) {
                        if let Err(err) = launch(app) {
                            self.error = err.to_string();
                            return;
                        }
                    } else if self.index {
                        println!("{id}");
                    } else {
                        println!("{}", self.labels[id]);
                    }
                    self.done = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let mut picker = Picker::default();
    let apps = args.first().is_some_and(|s| s == "--apps");
    if apps {
        let usage = counts();
        picker.title = "Applications".into();
        picker.apps = AppInfo::all()
            .into_iter()
            .filter(|a| a.should_show())
            .collect();
        picker
            .apps
            .sort_by_cached_key(|a| a.display_name().to_lowercase());
        if args.get(1).map(String::as_str) != Some("alphabet") {
            picker.apps.sort_by_cached_key(|a| {
                std::cmp::Reverse(
                    usage
                        .get(a.id().as_deref().unwrap_or(""))
                        .copied()
                        .unwrap_or(0),
                )
            });
        }
        picker.labels = picker
            .apps
            .iter()
            .map(|a| a.display_name().to_string())
            .collect();
    } else {
        picker.entry = args.first().is_some_and(|s| s == "--entry");
        picker.index = args.iter().any(|a| a == "--index");
        picker.title = args
            .windows(2)
            .find(|w| w[0] == "--prompt")
            .map(|w| w[1].trim_end_matches([' ', '>', ':']).to_owned())
            .unwrap_or("Aura".into());
        picker.labels = io::stdin()
            .lines()
            .collect::<Result<_, _>>()
            .unwrap_or_default();
    }
    if picker.entry {
        picker.query = picker.labels.pop().unwrap_or_default();
    } else if picker.labels.is_empty() {
        std::process::exit(1);
    }
    let height = 76. + 32. * picker.labels.len().clamp(1, 12) as f32;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(if apps { "aura-apps" } else { "aura-picker" })
            .with_title(&picker.title)
            .with_inner_size([if apps { 360. } else { 390. }, height])
            .with_min_inner_size([280., 108.]),
        ..Default::default()
    };
    eframe::run_native(
        "Aura",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx, &theme::ThemeId::detect());
            Ok(Box::new(picker))
        }),
    )
}

#[test]
fn fuzzy_search() {
    assert!(matches("Aura Settings", "Au Set"));
    assert!(matches("Život", "ži"));
    assert!(!matches("Power", "rew"));
}
