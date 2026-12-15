//! The left sidebar: places, then every mounted drive as a folder tree.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use aura_ui::{icons, theme, widgets};
use egui::{vec2, FontId, Sense, Ui};

#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    pub path: PathBuf,
    pub label: String,
}

/// `/proc/mounts` writes a space in a path as `\040` (octal).
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let octal = b.get(i + 1..i + 4).filter(|d| d.iter().all(|c| (b'0'..=b'7').contains(c)));
        match (b[i], octal) {
            (b'\\', Some(d)) => {
                out.push((d[0] - b'0') * 64 + (d[1] - b'0') * 8 + (d[2] - b'0'));
                i += 4;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Drives a person would call a drive: the system, home, and anything under
/// /mnt, /media or /run/media. Boot partitions, snapshots and the btrfs
/// subvolumes mounted around /var stay out.
pub fn parse(mounts: &str) -> Vec<Mount> {
    const VIRTUAL: [&str; 9] = ["tmpfs", "ramfs", "proc", "sysfs", "devtmpfs", "devpts", "cgroup2", "squashfs", "overlay"];
    let mut out: Vec<Mount> = Vec::new();
    for line in mounts.lines() {
        let mut f = line.split_whitespace();
        let (Some(src), Some(mp), Some(fs)) = (f.next(), f.next(), f.next()) else { continue };
        let mp = unescape(mp);
        let wanted_place = mp == "/" || mp == "/home"
            || ["/mnt/", "/media/", "/run/media/"].iter().any(|p| mp.starts_with(p));
        let real = src.starts_with("/dev/") || fs == "autofs" || fs.starts_with("fuse") || fs == "nfs" || fs == "cifs";
        if !wanted_place || !real || VIRTUAL.contains(&fs) || out.iter().any(|m| m.path == Path::new(&mp)) {
            continue;
        }
        let label = match mp.as_str() {
            "/" => "system".to_string(),
            "/mnt/aura-drive/gdrive" => "Google Drive".to_string(),
            "/mnt/aura-drive/gdrive-leanproiq" => "LeanProIQ (read only)".to_string(),
            _ => Path::new(&mp).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(mp.clone()),
        };
        out.push(Mount { path: PathBuf::from(mp), label });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

pub fn mounts() -> Vec<Mount> {
    parse(&std::fs::read_to_string("/proc/mounts").unwrap_or_default())
}

fn places() -> Vec<(String, PathBuf)> {
    let home = crate::ops::home();
    let mut v = vec![("Home".to_string(), home.clone())];
    for d in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"] {
        if home.join(d).is_dir() {
            v.push((d.to_string(), home.join(d)));
        }
    }
    v
}

fn subdirs(path: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(path) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    v
}

#[derive(Default)]
pub struct Tree {
    pub mounts: Vec<Mount>,
    open: HashSet<PathBuf>,
    kids: HashMap<PathBuf, Vec<PathBuf>>,
}

impl Tree {
    pub fn new() -> Self {
        Self { mounts: mounts(), ..Default::default() }
    }

    /// Re-read the drives and forget cached folder lists, so new folders show.
    pub fn refresh(&mut self) {
        self.mounts = mounts();
        self.kids.clear();
    }

    /// Draw the sidebar; returns the folder the user clicked.
    pub fn show(&mut self, ui: &mut Ui, current: &Path) -> Option<PathBuf> {
        let mut go = None;
        widgets::caption(ui, "places");
        for (label, path) in places() {
            if row(ui, &label, "files", 0, None, path == current, crate::pane::color_for(&path)).clicked() {
                go = Some(path);
            }
        }
        ui.add_space(8.0);
        widgets::caption(ui, "drives");
        for m in self.mounts.clone() {
            if let Some(p) = self.node(ui, &m.path, &m.label, 0, current) {
                go = Some(p);
            }
        }
        go
    }

    fn node(&mut self, ui: &mut Ui, path: &Path, label: &str, depth: usize, current: &Path) -> Option<PathBuf> {
        let icon = if depth == 0 { "system" } else { "files" };
        let resp = row(ui, label, icon, depth, Some(self.open.contains(path)), path == current, crate::pane::color_for(path));
        let mut go = None;
        let arrow_edge = resp.rect.left() + 18.0 + depth as f32 * 12.0;
        let on_arrow = resp.interact_pointer_pos().is_some_and(|p| p.x < arrow_edge);
        if resp.clicked() && on_arrow {
            self.toggle(path);
        } else if resp.clicked() {
            go = Some(path.to_path_buf());
        }
        if resp.double_clicked() && !on_arrow {
            self.toggle(path);
        }
        if !self.open.contains(path) {
            return go;
        }
        let kids = self.kids.entry(path.to_path_buf()).or_insert_with(|| subdirs(path)).clone();
        // shortcut: only the first 300 subfolders show, upgrade to virtual scrolling if a real folder needs more
        for kid in kids.iter().take(300) {
            let name = kid.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if let Some(p) = self.node(ui, kid, &name, depth + 1, current) {
                go = Some(p);
            }
        }
        go
    }

    fn toggle(&mut self, path: &Path) {
        if !self.open.remove(path) {
            self.open.insert(path.to_path_buf());
        }
    }

    /// Open the tree down to `path`, so the sidebar follows where you are.
    pub fn reveal(&mut self, path: &Path) {
        let Some(m) = self.mounts.iter().filter(|m| path.starts_with(&m.path)).max_by_key(|m| m.path.as_os_str().len()) else { return };
        let root = m.path.clone();
        for a in path.ancestors().skip(1) {
            if !a.starts_with(&root) {
                break;
            }
            self.open.insert(a.to_path_buf());
        }
    }
}

/// One sidebar row; `open` is Some for tree nodes (draws ▸/▾).
fn row(ui: &mut Ui, label: &str, icon: &str, depth: usize, open: Option<bool>, here: bool, color: egui::Color32) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let p = ui.painter();
    if here {
        p.rect_filled(rect, theme::radius(), theme::surface1());
    } else if resp.hovered() {
        p.rect_filled(rect, theme::radius(), theme::surface0());
    }
    let mut x = rect.left() + 6.0 + depth as f32 * 12.0;
    if let Some(open) = open {
        let arrow = if open { "▾" } else { "▸" };
        p.text(egui::pos2(x + 4.0, rect.center().y), egui::Align2::CENTER_CENTER, arrow, FontId::monospace(11.0), theme::overlay0());
    }
    x += 12.0;
    icons::paint(ui, icon, egui::Rect::from_center_size(egui::pos2(x + 6.0, rect.center().y), vec2(13.0, 13.0)), color);
    let color = if here { theme::accent() } else { theme::text() };
    p.text(egui::pos2(x + 17.0, rect.center().y), egui::Align2::LEFT_CENTER, label, FontId::monospace(12.5), color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_drives_only_with_spaces_unescaped() {
        let sample = "\
/dev/nvme0n1p6 / btrfs rw,subvol=/@ 0 0
/dev/nvme0n1p6 /home btrfs rw,subvol=/@home 0 0
/dev/nvme0n1p6 /.snapshots btrfs rw 0 0
/dev/nvme0n1p6 /var/log btrfs rw 0 0
/dev/nvme0n1p1 /boot vfat rw 0 0
tmpfs /tmp tmpfs rw 0 0
tmpfs /mnt/ram tmpfs rw 0 0
/dev/sda1 /mnt/bigdata ext4 rw 0 0
systemd-1 /mnt/usb-win11 autofs rw 0 0
/dev/sdb1 /run/media/user/My\\040Stick vfat rw 0 0
gvfsd-fuse /run/user/1000/gvfs fuse.gvfsd-fuse rw 0 0
";
        let got = parse(sample);
        let paths: Vec<String> = got.iter().map(|m| m.path.display().to_string()).collect();
        assert_eq!(paths, ["/", "/home", "/mnt/bigdata", "/mnt/usb-win11", "/run/media/user/My Stick"]);
        assert_eq!(got[0].label, "system");
        assert_eq!(got[4].label, "My Stick");
    }

    #[test]
    fn drive_mount_labels() {
        let drives = parse("a /mnt/aura-drive/gdrive fuse.rclone rw 0 0\nb /mnt/aura-drive/gdrive-leanproiq fuse.rclone ro 0 0");
        assert_eq!(drives[0].label, "Google Drive");
        assert_eq!(drives[1].label, "LeanProIQ (read only)");
    }

    #[test]
    fn unescape_leaves_plain_backslashes() {
        assert_eq!(unescape(r"a\040b"), "a b");
        assert_eq!(unescape(r"a\b"), r"a\b");
        assert_eq!(unescape(r"end\04"), r"end\04");
    }
}
