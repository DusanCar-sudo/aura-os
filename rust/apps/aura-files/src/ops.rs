//! File work off the UI thread, and the bits that start other programs.
//!
//! Nothing here assumes Aura OS: the terminal, opener and editor are looked up
//! on PATH, so the same binary runs on any Linux desktop.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

pub enum Job {
    Paste { paths: Vec<PathBuf>, to: PathBuf, cut: bool },
    Delete { paths: Vec<PathBuf> },
}

pub fn human(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{n} B") } else { format!("{v:.1} {}", UNITS[u]) }
}

pub fn when(t: Option<std::time::SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // date maths without a calendar crate: days since epoch → y/m/d
    let days = secs / 86_400;
    let (mut y, mut d) = (1970i64, days as i64);
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let len = if leap { 366 } else { 365 };
        if d < len {
            break;
        }
        d -= len;
        y += 1;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let lens = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut m = 0;
    while m < 12 && d >= lens[m] {
        d -= lens[m];
        m += 1;
    }
    let (h, min) = ((secs % 86_400) / 3600, (secs % 3600) / 60);
    format!("{:02} {} {} {:02}:{:02}", d + 1, names[m.min(11)], y, h, min)
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

pub fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dst = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dst)?;
        } else {
            std::fs::copy(entry.path(), dst)?;
        }
    }
    Ok(())
}

/// A free name when the target exists: "notes (copy).txt", then " (copy 2)".
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let mut target = dir.join(name);
    if !target.exists() {
        return target;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for n in 1..1000 {
        let suffix = if n == 1 { " (copy)".to_string() } else { format!(" (copy {n})") };
        target = dir.join(format!("{stem}{suffix}{ext}"));
        if !target.exists() {
            return target;
        }
    }
    target
}

pub fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn paste_one(p: &Path, to: &Path, cut: bool) -> std::io::Result<()> {
    if p.is_dir() && to.starts_with(p) {
        // copying a folder into itself would recurse until the disk is full
        return Err(std::io::Error::other("can't put a folder inside itself"));
    }
    if cut && p.parent() == Some(to) {
        return Ok(()); // moving into the folder it is already in
    }
    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let dst = free_name(to, &name);
    if cut {
        if std::fs::rename(p, &dst).is_ok() {
            return Ok(());
        }
        // A successful cached write is not confirmation of a cloud upload.
        if p.canonicalize()?.starts_with("/mnt/aura-drive") || to.canonicalize()?.starts_with("/mnt/aura-drive") {
            return Err(std::io::Error::other("Drive move failed. Copy instead and verify before deleting the original."));
        }
    }
    if p.is_dir() && !p.is_symlink() {
        copy_dir(p, &dst)?;
        if cut { std::fs::remove_dir_all(p)?; }
    } else {
        std::fs::copy(p, &dst)?;
        if cut { std::fs::remove_file(p)?; }
    }
    Ok(())
}

/// Do one job and say how it went, in a line for the status bar.
pub fn run(job: Job) -> String {
    match job {
        Job::Paste { paths, to, cut } => {
            let mut n = 0;
            for p in &paths {
                if let Err(e) = paste_one(p, &to, cut) {
                    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    return format!("{name}: {e}");
                }
                n += 1;
            }
            format!("{} {n} item{}", if cut { "Moved" } else { "Copied" }, plural(n))
        }
        Job::Delete { paths } => {
            let mut n = 0;
            for p in &paths {
                let res = if p.is_dir() && !p.is_symlink() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
                if let Err(e) = res {
                    return format!("{}: {e}", p.display());
                }
                n += 1;
            }
            format!("Deleted {n} item{}", plural(n))
        }
    }
}

/// One worker thread so a big copy never freezes the window.
pub fn worker(ctx: egui::Context) -> (Sender<Job>, Receiver<String>) {
    let (jobs, rx) = channel::<Job>();
    let (tx_done, done) = channel::<String>();
    std::thread::spawn(move || {
        for job in rx {
            let _ = tx_done.send(run(job));
            ctx.request_repaint();
        }
    });
    (jobs, done)
}

pub fn on_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let p = PathBuf::from(name);
        return p.is_file().then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

const TERMINALS: [&str; 10] = [
    "aura-term", "foot", "kitty", "alacritty", "wezterm", "ghostty",
    "gnome-terminal", "konsole", "xfce4-terminal", "xterm",
];

/// `$TERMINAL` if set, else the first known terminal that is installed.
pub fn pick_terminal(env: Option<String>, found: impl Fn(&str) -> bool) -> Option<String> {
    env.map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && found(t))
        .or_else(|| TERMINALS.iter().find(|t| found(t)).map(|t| t.to_string()))
}

/// Start a program detached from this window, so closing the file manager
/// doesn't take it down too.
pub fn launch(program: &str, args: &[String], cwd: Option<&Path>) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Can't start {program}: {e}"))?;
    // reap it when it exits, or it lingers as a zombie until we quit
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

pub fn open_default(path: &Path) -> Result<(), String> {
    launch("xdg-open", &[path.display().to_string()], path.parent())
}

pub fn open_terminal(dir: &Path) -> Result<(), String> {
    let term = pick_terminal(std::env::var("TERMINAL").ok(), |t| on_path(t).is_some())
        .ok_or("No terminal found — set $TERMINAL")?;
    let name = Path::new(&term).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // most terminals start in their own working directory; these few need telling
    let args = match name.as_str() {
        "gnome-terminal" | "xfce4-terminal" => vec![format!("--working-directory={}", dir.display())],
        "konsole" => vec!["--workdir".into(), dir.display().to_string()],
        _ => vec![],
    };
    launch(&term, &args, Some(dir))
}

/// Text goes to Aura's editor when it is installed, else to the desktop's choice.
pub fn open_text(path: &Path) -> Result<(), String> {
    match (on_path("aura-edit"), on_path("aura-term")) {
        (Some(editor), Some(term)) => {
            let args = vec!["--app-id=aura-edit".into(), "-e".into(), editor.display().to_string(), path.display().to_string()];
            launch(&term.display().to_string(), &args, path.parent())
        }
        _ => open_default(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aura-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sizes_read_like_sizes() {
        assert_eq!(human(999), "999 B");
        assert_eq!(human(1024), "1.0 KB");
        assert_eq!(human(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn copies_get_a_free_name() {
        let dir = scratch("name");
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        assert_eq!(free_name(&dir, "notes.txt"), dir.join("notes (copy).txt"));
        std::fs::write(dir.join("notes (copy).txt"), "x").unwrap();
        assert_eq!(free_name(&dir, "notes.txt"), dir.join("notes (copy 2).txt"));
        assert_eq!(free_name(&dir, "fresh.txt"), dir.join("fresh.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folders_copy_with_everything_inside() {
        let base = scratch("copy");
        let (from, to) = (base.join("from/deep"), base.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a.txt"), "hello").unwrap();
        copy_dir(&base.join("from"), &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("deep/a.txt")).unwrap(), "hello");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn dates_are_readable() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        assert_eq!(when(Some(t)), "14 Nov 2023 22:13");
    }

    #[test]
    fn moves_between_folders_and_refuses_to_nest_into_itself() {
        let base = scratch("move");
        let (left, right) = (base.join("left"), base.join("right"));
        std::fs::create_dir_all(left.join("box")).unwrap();
        std::fs::create_dir_all(&right).unwrap();
        std::fs::write(left.join("a.txt"), "a").unwrap();
        let msg = run(Job::Paste { paths: vec![left.join("a.txt")], to: right.clone(), cut: true });
        assert_eq!(msg, "Moved 1 item");
        assert!(right.join("a.txt").exists() && !left.join("a.txt").exists());
        let msg = run(Job::Paste { paths: vec![left.join("box")], to: left.join("box"), cut: false });
        assert!(msg.contains("inside itself"), "{msg}");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn terminal_prefers_env_then_known_list() {
        let have = |t: &str| t == "foot" || t == "xterm";
        assert_eq!(pick_terminal(Some("xterm".into()), have).as_deref(), Some("xterm"));
        assert_eq!(pick_terminal(Some("missing".into()), have).as_deref(), Some("foot"));
        assert_eq!(pick_terminal(None, |_| false), None);
    }
}
