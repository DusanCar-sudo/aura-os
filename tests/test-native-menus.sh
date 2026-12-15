#!/usr/bin/env bash
# Run after cargo build --release. Xvfb keeps test keystrokes off the desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/rust/target/release:$PWD/bin:$PATH"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_DATA_HOME="$tmp" XDG_CACHE_HOME="$tmp" XDG_CONFIG_HOME="$tmp"
unset SWAYSOCK WAYLAND_DISPLAY
timeout 25s xvfb-run -a bash -eu <<'TEST'
focus_picker(){
    local id
    id=$(xdotool search --sync --onlyvisible --pid "$1" | tail -1)
    xdotool windowfocus "$id"
    sleep .3
}
mkdir -p "$XDG_DATA_HOME/applications"
cat >"$XDG_DATA_HOME/applications/aura-ui-test.desktop" <<END
[Desktop Entry]
Type=Application
Name=Aura Test Zebra
Exec=/usr/bin/touch $XDG_DATA_HOME/launched
END
aura-picker --apps alphabet &
pid=$!
focus_picker "$pid"
xdotool type 'Aura Test Zebra'
sleep .2
xdotool key Return
wait "$pid"
sleep .2
test -f "$XDG_DATA_HOME/launched"
grep -q 'aura-ui-test.desktop|1' "$XDG_CACHE_HOME/aura-launches"
result="$XDG_DATA_HOME/result"
printf 'first\nsecond\nthird\n' | aura-choose --dmenu --index --prompt Test > "$result" &
pid=$!
focus_picker "$pid"
xdotool type sec
sleep .2
xdotool key Return
wait "$pid"
grep -qx 1 "$result"
printf 'one\ntwo\n' | aura-choose --dmenu --prompt Cancel > "$result" &
pid=$!
focus_picker "$pid"
xdotool key Escape
if wait "$pid"; then exit 1; fi
test ! -s "$result"
TEST
