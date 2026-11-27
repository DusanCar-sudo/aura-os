# 010 — Dual-interface: aura-session-select + functional Plasma

Written 2026-11-27 for execution by an external agent (Google Antigravity).
Grounded against the canonical repo by Claude Code the same day; every path
and name below was checked in the tree. Approved by Dusan: implement Phase 1
and Phase 2 as specified. Don't re-ask.

## Repo facts (read before anything else)

- Canonical Aura OS repo: `/mnt/bigdata/aura-os-work` (GitHub
  `DusanCar-sudo`, public since 2026-09-28). Never push from the divergent
  mirror `/mnt/data/aura-os`.
- Utilities live in `bin/` as POSIX shell. The names in earlier drafts of
  this brief were wrong; the real ones are `aura-os-audio`, `aura-os-power`,
  `aura-os-bluetooth`, `aura-os-persist-bluetooth` (66 binaries total).
  `aura-mic` is Dusan's personal `~/.local/bin/aura-mic`, NOT in this repo —
  do not reference it.
- Session handling: `config/greetd/config.toml` currently autologins the VM
  straight into `sway` (`[initial_session]`), and `tuigreet --cmd sway` is
  the fallback login. `install/03-sway.sh` installs it.
- There is NO `tests/` directory yet — you create it.
- There is no Plasma in the repo today. `install/01-packages.sh` is the
  package gate; check how it gates sway and follow the same pattern.
- Commit style: `<type>: <description>` (feat/fix/docs/test/chore), one
  commit per task, no co-author trailers.

## Phase 1 — aura-session-select

Create `bin/aura-session-select` (POSIX shell, no fzf/whiptail dependency —
greetd runs before a user session, so plain `read` on the TTY; tuigreet is
already available if a menu library is genuinely needed, but try plain first).

Menu at TTY login:

  [1] Aura Sway (Minimal Tiling)
  [2] Aura Plasma (Functional, zero-effects KDE Plasma Wayland)
  [3] Hybrid Mode (both, on separate TTYs)

Behaviour:

1. The default choice (bare Enter) persists in
   `/var/lib/aura-os/session-select` (one word: `sway`, `plasma`, `hybrid`).
   greetd's `config.toml` must call the script so the choice actually
   launches: sway on vt1 as today; Plasma via `startplasma-wayland` on vt2
   in hybrid. Keep the VM autologin block working (default to sway when no
   file exists).
2. Pre-flight resource gate, run before launching anything. Read
   `MemAvailable` from `/proc/meminfo` (kB) and free space on `/` via
   `df -k /` (btrfs root — report GB). Thresholds, configurable at the top
   of the script as variables:
     sway 512 MB, plasma 2200 MB (2.2 GB), hybrid 4500 MB (4.5 GB)
   Below the threshold for the chosen session: print a clear, plain-ASCII
   warning with the actual numbers and require explicit `y` (anything else
   aborts to the menu). Auto-abort (no prompt) when MemAvailable is under
   256 MB — the session cannot survive that.
3. Exit codes: 0 launched, 1 user aborted at the menu, 2 user declined the
   resource warning, 3 hard resource floor. greetd treats non-zero as
   session failure, so 0 must be the only code that launches.

## Phase 2 — Declarative Plasma, zero bloat

Create `configs/plasma-functional/` with:

- `kwinrc` — animations off (`[KDE] AnimationDurationFactor=0`), no blur,
  no wobbly windows, `Super+Return` launches `foot` (mirror the sway
  keybinding), Super-based window keys matching `config/sway/config.d/`
  (read it and mirror the repo's actual move/close/fullscreen keys).
- `baloofilerc` — indexing disabled (`[General] Enable Indexing=false`).
- Akonadi masks: declarative systemd user masks for the `akonadi*` units
  (full list from `systemctl --user list-unit-files 'akonadi*'` on a
  machine that has Plasma) — ship them as drop-in mask files under
  `configs/plasma-functional/systemd/user/` and have the install script
  symlink them into `~/.config/systemd/user/`; pick one mechanism and be
  consistent.
- Nothing else: do not add configuration for effects that are already off
  by default.

Update `install/03-sway.sh` or add `install/11-plasma.sh` following the
existing install-script pattern (idempotent, echo'd steps) that installs
the configs into `$XDG_CONFIG_HOME` and wires greetd to
`bin/aura-session-select`.

## Tests (new `tests/` directory)

Create `tests/test-session-select.sh` (run with `bash`, exit non-zero on
any failure, printable PASS/FAIL per check):

1. Resource gate: mock `/proc/meminfo` by making the script accept an
   override env var (e.g. `AURA_SESSION_MEMINFO=/tmp/fake-meminfo`) — this
   is the supported test seam; do not parse real /proc in tests. Cases:
   - 512 MB-class choice with 400 MB available warns; answer `n` aborts
     with exit 2; answer `y` proceeds.
   - 200 MB available hard-aborts with exit 3 even when `y` is piped.
   - 600 MB available launches with no prompt (exit 0, no warning on
     stdout).
2. Menu: piping empty input uses the persisted default; invalid input
   re-prompts (feed two lines: `x`, then `1`).
3. Config validation: assert `configs/plasma-functional/kwinrc` is valid
   INI (every non-empty, non-comment line is `[section]` or `key=value`
   within a section), `baloofilerc` contains `Enable Indexing=false`, and
   every shipped Akonadi mask file exists and is a complete systemd unit
   drop-in (`[Install]` with `WantedBy=` empty, masking mechanism as chosen
   above).
4. Shell hygiene: `bash -n bin/aura-session-select` and `shellcheck` when
   installed (print a PASS note and skip when not installed).

Run `bash tests/test-session-select.sh` and make every check pass before
finishing. Wire the same call into CI only if a CI workflow already exists
for this repo; do not create CI.

## Out of scope

- Do not install Plasma on this machine or in the VM as part of the task.
- Do not touch `/mnt/data/aura-os`, `~/aura-code`, `/mnt/bigdata/aura-harness`
  or any other repo.
- Do not rename existing binaries to match the earlier draft's names.
