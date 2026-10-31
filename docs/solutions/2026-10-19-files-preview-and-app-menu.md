# 2026-10-19 — aura-files-rs rewrite (preview, split, tree, address bar) + bar app menu

## What shipped

**File manager** (`rust/apps/aura-files`, binary `aura-files-rs`) — rewritten from one
1021-line main.rs into four modules:

- `ops.rs` — copy/move/delete on a worker thread, terminal/opener lookup, human sizes
- `drives.rs` — left sidebar: places + every mounted drive (`/proc/mounts`, octal-escape
  aware) as an expandable folder tree; follows navigation via `reveal()`
- `pane.rs` — one pane: listing, wrapped clickable full-path address bar with ⧉ copy
  button (Ctrl+L edits), rich right-click menu (open, terminal, copy path, copy, cut,
  paste, to other pane, **refresh**, rename, delete, properties, new folder/file, select
  all, toggle hidden), drag-and-drop between panes (Ctrl = copy on drop)
- `preview.rs` — right panel: images (≤40 MB, `file://` URIs), first 200 lines of text,
  item count for folders, kind/size/changed/mode rows for everything

Keys: Tab panes · F3 split · F5/F6 copy/move across panes (F5 = refresh when single) ·
Backspace/Alt+↑ up · Alt+←/→ history · Ctrl+C/X/V via `raw_input_hook` (egui-winit turns
those keys into events, `key_pressed` never sees them) · Del delete · F2 rename ·
Ctrl+Shift+N new folder.

Standalone: no Aura runtime deps — terminals found on PATH (`aura-term, foot, kitty…`),
opens via xdg-open, text via aura-edit when present else xdg-open.

**Portable build:** `cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.28`
(zig from pacman, cargo-zigbuild in ~/.cargo/bin). Verified max GLIBC symbol = 2.28.
Tarball: `dist/aura-files-linux-x64/aura-files-linux-x64.tar.gz` (binary, install.sh →
`~/.local` or `/usr/local` with sudo, .desktop, icon, README).

Desktop entries fixed (`Exec=/home/dusan/.local/bin/aura-files-rs %f`, no `$HOME`
literal — desktop-file-validate passes). Icon at
`~/.local/share/icons/hicolor/scalable/apps/aura-files.svg`.

## Bar application menu (start-menu style)

- `aura-os-apps drop` — fuzzel with `~/.config/fuzzel/drop.ini`
  (`anchor=top-left, margin=38,10,10,44, lines=16`), so the menu drops from under the
  bar level with workspace tab 1. Search bar is fuzzel itself.
- waybar `custom/apps` (☰) module inserted between `custom/tab1` and `custom/tab2` in
  **both** output blocks of `~/.config/waybar/config.jsonc`; on-click runs
  `aura-os-apps drop`. Config is valid JSON; waybar reloaded twice via SIGHUP.

## Gotchas for next time

- fuzzel 1.15 has **no per-side `--margin-*` CLI flags** — per-side margins only via an
  ini config; `--anchor` is CLI. `drop.ini` includes `theme.ini` so it follows the theme.
- `widgets::row(ui, icon, label, value)` takes `&str` values; `Arc<Vec<PathBuf>>` comes
  back from `dnd_release_payload` — `.to_vec()` it.
- eframe 0.31 `run_native` app constructor returns `Result<Box<dyn App>, _>`; pass
  `cc.egui_ctx.clone()`.
- Copy/paste: set `ctx.copy_text(paths)` on copy so egui's `Event::Paste` fires even
  after an app restart; guard file paste behind `!ctx.wants_keyboard_input()`.

## Not done / risks

- The 2026-10-17 dedupe job trashed files from other repos besides this one (567 files
  here were restored); trash purge is 2026-11-16 — other repos unchecked.
- Folder item counts in preview and tree subfolder reads run on the UI thread (fine up
  to a few thousand entries).
- Fuzzel drop menu is offset (44px left, 38px down) for the current bar geometry, not
  pixel-snapped to tab 1's right edge.
