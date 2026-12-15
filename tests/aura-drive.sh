#!/bin/bash
# Exercise write-back recovery without Google credentials or real user data.
set -eu
d=$(mktemp -d)
mkdir "$d"/{store,mount,cache}
cleanup() {
    if mountpoint -q "$d/mount"; then fusermount3 -u "$d/mount" || return; fi
    if [[ -n ${pid:-} ]]; then wait "$pid" || true; fi
    python3 -c 'import shutil,sys;shutil.rmtree(sys.argv[1])' "$d"
}
trap cleanup EXIT
start() {
    rclone mount --config /dev/null "$d/store" "$d/mount" --vfs-cache-mode writes --cache-dir "$d/cache" --vfs-write-back "$1" &
    pid=$!
    for i in {1..50}; do mountpoint -q "$d/mount" && return 0; sleep .1; done
    return 1
}
start 1m
printf 'Aura transfer check\n' > "$d/original"
cp "$d/original" "$d/mount/test file"
test ! -e "$d/store/test file"
fusermount3 -u "$d/mount"
wait "$pid"
pid=
start 1s
for i in {1..50}; do test -f "$d/store/test file" && break; sleep .2; done
cmp "$d/original" "$d/store/test file"
mkdir "$d/mount/new"
mv "$d/mount/test file" "$d/mount/new/renamed"
cmp "$d/original" "$d/store/new/renamed"
cp "$d/mount/new/renamed" "$d/download"
cmp "$d/original" "$d/download"
