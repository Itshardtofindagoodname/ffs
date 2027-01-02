#!/usr/bin/env bash
# Opens a real window, waits for a frame and a shell prompt, opens, drags, splits and detaches tabs, changes a setting
# and quits.
set -uo pipefail
exe=$1
dir=$(mktemp -d)
export FFS_TRACE=1 FFS_INSTANCE=smoke FFS_CONFIG=$dir/ffs.toml
printf 'background = false\nnotifications = false\n' > "$FFS_CONFIG"
"$exe" "$dir" 2> "$dir/log" &
pid=$!

fail() {
    echo "$1"
    grep -v "ffs: frame" "$dir/log"
    kill $pid 2> /dev/null
    exit 1
}
wait_for() {
    for _ in $(seq 120); do
        grep -q "$1" "$dir/log" && return
        kill -0 $pid 2> /dev/null || break
        sleep 0.5
    done
    fail "no \"$1\" in the log:"
}
# Does something and waits until everything is where it should be. The first shell is a, the next one b.
expect() {
    local want=$1 now
    shift
    # A slow computer may not have drawn yet what is dragged.
    for _ in $(seq 20); do
        now=$("$exe" sessions poke "$@" 2>&1)
        [[ $now == *'is not there'* ]] || break
        sleep 0.5
    done
    for _ in $(seq 40); do
        [ "${now%$'\r'}" = "$want" ] && { echo "ok: $* gives $want"; return; }
        sleep 0.25
        now=$("$exe" sessions poke state 2>&1)
    done
    fail "$* gives $now, not $want"
}

wait_for 'before its first frame'
wait_for 'ffs: prompt'
expect '[a] at 0 detached []' state
expect '[a b] at 1 detached []' run new-tab
expect '[a b c] at 2 detached []' run new-tab
sleep 1 # A frame has to show where the tabs are.
expect '[c a b] at 0 detached []' drag tab2 tab0-left
sleep 1
expect '[c+a b] at 0 detached []' drag tab1 pane0-right
sleep 1
expect '[c+a b d] at 2 detached []' run new-tab
expect '[c+a b] at 1 detached [d]' run detach
"$exe" attach 1 || fail 'the detached tab does not come back'
expect '[c+a b d] at 2 detached []' state
expect '[c+a b] at 1 detached []' run close

"$exe" theme nord || exit 1
grep -q 'theme = "nord"' "$FFS_CONFIG" || exit 1
"$exe" pin-to-top on || exit 1
grep -q 'pin_to_top = true' "$FFS_CONFIG" || exit 1
"$exe" quit
wait $pid || { echo "exit code $?"; cat "$dir/log"; exit 1; }
if grep -E 'panicked|GPU lost' "$dir/log"; then exit 1; fi
[ ! -e "$dir/crash.txt" ] || { cat "$dir/crash.txt"; exit 1; }
grep -E 'first frame|prompt' "$dir/log"
