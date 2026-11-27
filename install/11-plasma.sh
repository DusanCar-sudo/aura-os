#!/usr/bin/env bash
# 11-plasma — deploy declarative zero-bloat KDE Plasma Wayland configs and
# wire greetd to bin/aura-session-select. Safe to re-run.
set -euo pipefail

if [[ $EUID -ne 0 ]]; then
    exec sudo -E "$(readlink -f "$0")" "$@"
fi

REPO="${REPO_DIR:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"
user="${AURA_USER:?AURA_USER is not set — run this through install.sh}"
home="$(getent passwd "$user" | cut -d: -f6)"
if [[ ! -d $home ]]; then
    echo "11-plasma: no home directory for $user" >&2
    exit 1
fi

cfg="${XDG_CONFIG_HOME:-$home/.config}"
src="$REPO/configs/plasma-functional"

if [[ ${AURA_SKIP_PACKAGES:-0} != 1 ]] && ! command -v startplasma-wayland >/dev/null 2>&1; then
    pacman -S --needed --noconfirm plasma-desktop
    echo "11-plasma: installed plasma-desktop"
else
    echo "11-plasma: plasma packages ready"
fi

install -d -o "$user" -g "$user" "$cfg" "$cfg/systemd" "$cfg/systemd/user"

put() {
    if cmp -s "$1" "$2" 2>/dev/null; then
        echo "11-plasma: up to date: $2"
    else
        install -m 644 -o "$user" -g "$user" "$1" "$2"
        echo "11-plasma: wrote $2"
    fi
}

put "$src/kwinrc" "$cfg/kwinrc"
put "$src/baloofilerc" "$cfg/baloofilerc"

for unit in "$src"/systemd/user/*; do
    [[ -f $unit ]] || continue
    dst="$cfg/systemd/user/$(basename "$unit")"
    if [[ -L $dst ]] && [[ "$(readlink "$dst")" == "$unit" ]]; then
        echo "11-plasma: up to date: $dst"
    else
        ln -sfn "$unit" "$dst"
        chown -h "$user:$user" "$dst"
        echo "11-plasma: linked $dst -> $unit"
    fi
done

if command -v kwriteconfig6 >/dev/null 2>&1; then
    run_user() {
        sudo -u "$user" env HOME="$home" XDG_CONFIG_HOME="$cfg" "$@"
    }
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window Close" "Meta+Q,Alt+F4,Close Window"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window Fullscreen" "Meta+F,none,Make Window Fullscreen"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window Pack Left" "Meta+Shift+Left,none,Move Window Left"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window Pack Right" "Meta+Shift+Right,none,Move Window Right"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window Pack Up" "Meta+Shift+Up,none,Move Window Up"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window Pack Down" "Meta+Shift+Down,none,Move Window Down"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Switch Window Left" "Meta+Left,Meta+Alt+Left,Switch to Window to the Left"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Switch Window Right" "Meta+Right,Meta+Alt+Right,Switch to Window to the Right"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Switch Window Up" "Meta+Up,Meta+Alt+Up,Switch to Window Above"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Switch Window Down" "Meta+Down,Meta+Alt+Down,Switch to Window Below"
    run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window to Next Screen" "Meta+/,none,Move Window to Next Screen"
    for n in 1 2 3 4 5 6 7 8 9; do
        run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Switch to Desktop $n" "Meta+$n,none,Switch to Desktop $n"
        run_user kwriteconfig6 --file kglobalshortcutsrc --group kwin --key "Window to Desktop $n" "Meta+Shift+$n,none,Window to Desktop $n"
    done
    if [[ -f /usr/share/applications/foot.desktop ]]; then
        run_user kwriteconfig6 --file kglobalshortcutsrc --group services --group foot.desktop --key _launch "Meta+Return,none,foot"
    fi
    echo "11-plasma: synced Super shortcuts in $cfg/kglobalshortcutsrc"
fi

if [[ ! -e /usr/local/bin/aura-session-select ]] || ! cmp -s "$REPO/bin/aura-session-select" /usr/local/bin/aura-session-select; then
    install -Dm755 "$REPO/bin/aura-session-select" /usr/local/bin/aura-session-select
    echo "11-plasma: installed /usr/local/bin/aura-session-select"
else
    echo "11-plasma: up to date: /usr/local/bin/aura-session-select"
fi

install -d -m 755 -o "$user" -g "$user" /var/lib/aura-os

if [[ -f /usr/lib/systemd/system/greetd.service ]]; then
    want="$(sed "s/@AURA_USER@/$user/" "$REPO/config/greetd/config.toml")"
    if [[ "$(cat /etc/greetd/config.toml 2>/dev/null || true)" != "$want" ]]; then
        printf '%s\n' "$want" > /etc/greetd/config.toml
        echo "11-plasma: wrote /etc/greetd/config.toml"
    else
        echo "11-plasma: up to date: /etc/greetd/config.toml"
    fi
fi

user_uid="$(id -u "$user")"
if [[ -S /run/user/$user_uid/bus ]]; then
    sudo -u "$user" env XDG_RUNTIME_DIR="/run/user/$user_uid" DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$user_uid/bus" \
        systemctl --user daemon-reload >/dev/null 2>&1 || true
    echo "11-plasma: reloaded user systemd daemon"
fi
