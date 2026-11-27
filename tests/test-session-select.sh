#!/usr/bin/env bash
# Test suite for bin/aura-session-select, config/greetd/config.toml,
# configs/plasma-functional/, and install scripts.
set -uo pipefail

REPO="$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)"
SCRIPT="$REPO/bin/aura-session-select"
TEST_TMP="$(mktemp -d)"
trap 'rm -rf "$TEST_TMP"' EXIT

PASS=0
FAIL=0

pass() {
    printf 'PASS: %s\n' "$1"
    PASS=$((PASS + 1))
}

fail() {
    printf 'FAIL: %s\n' "$1"
    FAIL=$((FAIL + 1))
}

write_meminfo() {
    local path="$1"
    local avail_mb="$2"
    local avail_kb=$((avail_mb * 1024))
    cat > "$path" <<EOF
MemTotal:        8388608 kB
MemFree:         $((avail_kb / 2)) kB
MemAvailable:    ${avail_kb} kB
EOF
}

run_select() {
    local mem_mb="$1"
    local state_file="$2"
    local input="$3"
    shift 3
    local memfile="$TEST_TMP/meminfo"
    write_meminfo "$memfile" "$mem_mb"

    local out_file="$TEST_TMP/stdout"
    local err_file="$TEST_TMP/stderr"
    local rc=0
    printf '%b' "$input" | env \
        AURA_SESSION_MEMINFO="$memfile" \
        AURA_SESSION_STATE="$state_file" \
        AURA_SESSION_DISK_KB="${TEST_DISK_KB:-104857600}" \
        "$@" \
        sh "$SCRIPT" >"$out_file" 2>"$err_file" || rc=$?
    LAST_RC=$rc
    LAST_OUT="$(cat "$out_file")"
    LAST_ERR="$(cat "$err_file")"
}

# Create mock launcher scripts that record what launched.
MOCK_SWAY="$TEST_TMP/mock-sway"
MOCK_PLASMA="$TEST_TMP/mock-plasma"
MOCK_VT2="$TEST_TMP/mock-vt2"
cat > "$MOCK_SWAY" <<'EOF'
#!/bin/sh
echo "sway" >> "$AURA_TEST_LAUNCH_LOG"
EOF
cat > "$MOCK_PLASMA" <<'EOF'
#!/bin/sh
echo "plasma" >> "$AURA_TEST_LAUNCH_LOG"
EOF
cat > "$MOCK_VT2" <<'EOF'
#!/bin/sh
echo "vt2:$1" >> "$AURA_TEST_LAUNCH_LOG"
EOF
chmod +x "$MOCK_SWAY" "$MOCK_PLASMA" "$MOCK_VT2"

# ── 1. Resource gate tests ─────────────────────────────────────────────────

# 1a: 512 MB choice (sway) with 400 MB available warns; 'n' aborts with exit 2
run_select 400 "$TEST_TMP/state-1a" '1\nn\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 2 ]] && [[ $LAST_OUT == *400\ MB* ]] && [[ $LAST_OUT == *512\ MB* ]]; then
    pass "resource gate warns at 400 MB for 512 MB choice and exits 2 on 'n'"
else
    fail "resource gate 400 MB / 'n' (rc=$LAST_RC, out=$LAST_OUT)"
fi

# 1b: 512 MB choice (sway) with 400 MB available warns; 'y' proceeds (exit 0)
run_select 400 "$TEST_TMP/state-1b" '1\ny\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 0 ]] && [[ $LAST_OUT == *WARNING* ]] && [[ "$(cat "$TEST_TMP/state-1b" 2>/dev/null)" == "sway" ]]; then
    pass "resource gate warns at 400 MB and exits 0 on 'y'"
else
    fail "resource gate 400 MB / 'y' (rc=$LAST_RC)"
fi

# 1c: 200 MB available hard-aborts with exit 3 even when 'y' is piped
run_select 200 "$TEST_TMP/state-1c" '1\ny\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 3 ]] && [[ $LAST_OUT == *256\ MB* ]] && [[ ! -e $TEST_TMP/state-1c ]]; then
    pass "resource gate hard-aborts with exit 3 at 200 MB even when 'y' is piped"
else
    fail "resource gate 200 MB hard floor (rc=$LAST_RC, out=$LAST_OUT)"
fi

# 1d: 600 MB available launches sway with no prompt and no warning on stdout
run_select 600 "$TEST_TMP/state-1d" '1\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 0 ]] && [[ $LAST_OUT != *WARNING* ]] && [[ $LAST_OUT != *Proceed* ]]; then
    pass "resource gate launches at 600 MB with exit 0 and no warning on stdout"
else
    fail "resource gate 600 MB clean launch (rc=$LAST_RC, out=$LAST_OUT)"
fi

# 1e: plasma (2200 MB) and hybrid (4500 MB) thresholds warn below threshold
run_select 1500 "$TEST_TMP/state-1e" '2\nn\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 2 ]] && [[ $LAST_OUT == *1500\ MB* ]] && [[ $LAST_OUT == *2200\ MB* ]]; then
    pass "resource gate enforces 2200 MB threshold for plasma"
else
    fail "resource gate plasma 2200 MB (rc=$LAST_RC)"
fi

run_select 3000 "$TEST_TMP/state-1f" '3\nn\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 2 ]] && [[ $LAST_OUT == *3000\ MB* ]] && [[ $LAST_OUT == *4500\ MB* ]]; then
    pass "resource gate enforces 4500 MB threshold for hybrid"
else
    fail "resource gate hybrid 4500 MB (rc=$LAST_RC)"
fi

# 1g: low disk free space on / triggers warning with GB numbers
TEST_DISK_KB=524288 run_select 600 "$TEST_TMP/state-1g" '1\nn\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 2 ]] && [[ $LAST_OUT == *0.5\ GB* ]]; then
    pass "resource gate warns when root disk free space is below threshold"
else
    fail "resource gate disk warning (rc=$LAST_RC, out=$LAST_OUT)"
fi

# ── 2. Menu, persistence, hybrid, and autologin tests ──────────────────────

# 2a: empty input uses persisted default
printf 'plasma\n' > "$TEST_TMP/state-2a"
: > "$TEST_TMP/launch-2a"
run_select 3000 "$TEST_TMP/state-2a" '\n' \
    AURA_SESSION_PLASMA_CMD="$MOCK_PLASMA" AURA_TEST_LAUNCH_LOG="$TEST_TMP/launch-2a"
if [[ $LAST_RC -eq 0 ]] && [[ "$(cat "$TEST_TMP/launch-2a")" == "plasma" ]]; then
    pass "menu bare Enter uses persisted default ('plasma')"
else
    fail "menu persisted default (rc=$LAST_RC, launched=$(cat "$TEST_TMP/launch-2a" 2>/dev/null))"
fi

# 2b: missing state file defaults to sway on bare Enter
: > "$TEST_TMP/launch-2b"
run_select 600 "$TEST_TMP/state-2b" '\n' \
    AURA_SESSION_SWAY_CMD="$MOCK_SWAY" AURA_TEST_LAUNCH_LOG="$TEST_TMP/launch-2b"
if [[ $LAST_RC -eq 0 ]] && [[ "$(cat "$TEST_TMP/launch-2b")" == "sway" ]] && [[ "$(cat "$TEST_TMP/state-2b")" == "sway" ]]; then
    pass "menu defaults to 'sway' when state file is absent and persists choice"
else
    fail "menu missing state default (rc=$LAST_RC)"
fi

# 2c: invalid input re-prompts (feed 'x', then '1')
: > "$TEST_TMP/launch-2c"
run_select 600 "$TEST_TMP/state-2c" 'x\n1\n' \
    AURA_SESSION_SWAY_CMD="$MOCK_SWAY" AURA_TEST_LAUNCH_LOG="$TEST_TMP/launch-2c"
if [[ $LAST_RC -eq 0 ]] && [[ $LAST_OUT == *Invalid\ choice* ]] && [[ "$(cat "$TEST_TMP/launch-2c")" == "sway" ]]; then
    pass "menu re-prompts on invalid input ('x' then '1')"
else
    fail "menu invalid input reprompt (rc=$LAST_RC, out=$LAST_OUT)"
fi

# 2d: abort at menu exits 1
run_select 600 "$TEST_TMP/state-2d" 'q\n' AURA_SESSION_DRY_RUN=1
if [[ $LAST_RC -eq 1 ]]; then
    pass "menu 'q' aborts with exit 1"
else
    fail "menu abort exit code (expected 1, got $LAST_RC)"
fi

# 2e: hybrid launches plasma on vt2 and sway on vt1
: > "$TEST_TMP/launch-2e"
run_select 5000 "$TEST_TMP/state-2e" '3\n' \
    AURA_SESSION_SWAY_CMD="$MOCK_SWAY" \
    AURA_SESSION_PLASMA_CMD="$MOCK_PLASMA" \
    AURA_SESSION_HYBRID_PLASMA_RUNNER="$MOCK_VT2" \
    AURA_TEST_LAUNCH_LOG="$TEST_TMP/launch-2e"
sleep 0.1
if [[ $LAST_RC -eq 0 ]] && grep -qx 'sway' "$TEST_TMP/launch-2e" && grep -q '^vt2:' "$TEST_TMP/launch-2e"; then
    pass "hybrid mode launches both vt2 Plasma and vt1 Sway"
else
    fail "hybrid launch (rc=$LAST_RC, log=$(cat "$TEST_TMP/launch-2e" 2>/dev/null))"
fi

# 2f: --auto autologin mode (VM default) skips menu and respects persisted state
: > "$TEST_TMP/launch-2f"
write_meminfo "$TEST_TMP/mem-2f" 600
rc_auto=0
env AURA_SESSION_MEMINFO="$TEST_TMP/mem-2f" \
    AURA_SESSION_STATE="$TEST_TMP/state-2f-missing" \
    AURA_SESSION_DISK_KB=104857600 \
    AURA_SESSION_SWAY_CMD="$MOCK_SWAY" \
    AURA_TEST_LAUNCH_LOG="$TEST_TMP/launch-2f" \
    sh "$SCRIPT" --auto </dev/null >"$TEST_TMP/out-2f" 2>&1 || rc_auto=$?
if [[ $rc_auto -eq 0 ]] && [[ "$(cat "$TEST_TMP/launch-2f")" == "sway" ]] && [[ ! -s $TEST_TMP/out-2f ]]; then
    pass "--auto launches default sway silently without a menu prompt"
else
    fail "--auto default sway (rc=$rc_auto, out=$(cat "$TEST_TMP/out-2f"))"
fi

# ── 3. Config validation ───────────────────────────────────────────────────

KWINRC="$REPO/configs/plasma-functional/kwinrc"
BALOORC="$REPO/configs/plasma-functional/baloofilerc"
SYSTEMD_DIR="$REPO/configs/plasma-functional/systemd/user"
GREETD_CFG="$REPO/config/greetd/config.toml"

validate_ini() {
    local file="$1"
    local in_section=0 line_no=0 line
    while IFS= read -r line || [[ -n $line ]]; do
        line_no=$((line_no + 1))
        [[ -z ${line//[[:space:]]/} ]] && continue
        [[ $line =~ ^[[:space:]]*[#\;] ]] && continue
        if [[ $line =~ ^\[[^]]+\]$ ]]; then
            in_section=1
        elif [[ $in_section -eq 1 && $line =~ ^[A-Za-z0-9_.\ -]+=.*$ ]]; then
            continue
        else
            echo "invalid INI at $file:$line_no: $line" >&2
            return 1
        fi
    done < "$file"
    [[ $in_section -eq 1 ]]
}

if [[ -f $KWINRC ]] && validate_ini "$KWINRC"; then
    pass "kwinrc exists and is valid INI"
else
    fail "kwinrc missing or invalid INI"
fi

if grep -qx 'AnimationDurationFactor=0' "$KWINRC" && \
   grep -qx 'blurEnabled=false' "$KWINRC" && \
   grep -qx 'wobblywindowsEnabled=false' "$KWINRC" && \
   grep -q 'Meta+Return' "$KWINRC" && grep -q 'foot' "$KWINRC" && \
   grep -q 'Meta+Q' "$KWINRC" && grep -q 'Meta+F' "$KWINRC" && \
   grep -q 'Meta+Shift+Left' "$KWINRC"; then
    pass "kwinrc disables animations/blur/wobbly and mirrors sway Super bindings"
else
    fail "kwinrc missing expected animation/effect/keybinding settings"
fi

if [[ -f $BALOORC ]] && validate_ini "$BALOORC" && grep -qx 'Enable Indexing=false' "$BALOORC"; then
    pass "baloofilerc exists, is valid INI, and contains Enable Indexing=false"
else
    fail "baloofilerc missing, invalid INI, or missing Enable Indexing=false"
fi

mask_files=()
while IFS= read -r -d '' f; do
    mask_files+=("$f")
done < <(find "$SYSTEMD_DIR" -maxdepth 1 -type f -name 'akonadi*' -print0 2>/dev/null)

if [[ ${#mask_files[@]} -gt 0 ]]; then
    mask_ok=1
    for mf in "${mask_files[@]}"; do
        if ! validate_ini "$mf"; then
            mask_ok=0
        fi
        if ! grep -qx '\[Unit\]' "$mf" || ! grep -qx '\[Service\]' "$mf" || \
           ! grep -qx '\[Install\]' "$mf" || ! grep -qx 'WantedBy=' "$mf"; then
            echo "incomplete systemd unit mask in $mf" >&2
            mask_ok=0
        fi
        if command -v systemd-analyze >/dev/null 2>&1; then
            if ! systemd-analyze verify "$mf" >/dev/null 2>&1; then
                echo "systemd-analyze verify failed on $mf" >&2
                mask_ok=0
            fi
        fi
    done
    if [[ $mask_ok -eq 1 ]]; then
        pass "Akonadi mask unit file(s) complete and valid (${#mask_files[@]} shipped)"
    else
        fail "Akonadi mask unit validation failed"
    fi
else
    fail "no Akonadi mask files found under $SYSTEMD_DIR"
fi

if grep -q 'aura-session-select --auto' "$GREETD_CFG" && \
   grep -q 'tuigreet .*--cmd /usr/local/bin/aura-session-select' "$GREETD_CFG"; then
    pass "greetd config.toml wires initial_session and default_session to aura-session-select"
else
    fail "greetd config.toml missing expected aura-session-select commands"
fi

# ── 4. Shell hygiene ───────────────────────────────────────────────────────

if bash -n "$SCRIPT" && sh -n "$SCRIPT" && \
   bash -n "$REPO/install/03-sway.sh" && bash -n "$REPO/install/11-plasma.sh" && \
   bash -n "$REPO/tests/test-session-select.sh"; then
    pass "shell syntax checks pass (bash -n / sh -n)"
else
    fail "shell syntax check failed"
fi

if command -v shellcheck >/dev/null 2>&1; then
    if shellcheck -S error "$SCRIPT" "$REPO/install/03-sway.sh" "$REPO/install/11-plasma.sh" "$REPO/tests/test-session-select.sh"; then
        pass "shellcheck passes with zero errors"
    else
        fail "shellcheck reported errors"
    fi
else
    pass "shellcheck skipped (not installed)"
fi

printf '\nSummary: %d passed, %d failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 ]]
