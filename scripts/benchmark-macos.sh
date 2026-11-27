#!/usr/bin/env bash
# Measure a packaged macOS build: startup-to-attach, settled RSS and CPU.
#
#   scripts/benchmark-macos.sh                    # target/bundle/Min Next.app
#   scripts/benchmark-macos.sh --settle 10 --sample 30
#   HOME=$(mktemp -d) scripts/benchmark-macos.sh --settle 60   # fresh profile
#
# Build the bundle first (scripts/build-macos-app.sh --cef --release). The app
# restores its saved workspace, so keep runs comparable: pass `--home` (or a
# fresh HOME) to measure the single blank tab. Numbers cover the main process
# plus CEF helper processes and are not a comparison with Min/Electron unless
# both are measured the same way.
set -euo pipefail

cd "$(dirname "$0")/.."

app="target/bundle/Min Next.app"
settle=6
sample=5
home=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --app)
            app="$2"
            shift 2
            ;;
        --settle)
            settle="$2"
            shift 2
            ;;
        --sample)
            sample="$2"
            shift 2
            ;;
        --home)
            home="$2"
            shift 2
            ;;
        -h|--help)
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            exit 2
            ;;
    esac
done

binary="$app/Contents/MacOS/Min Next"
if [ ! -x "$binary" ]; then
    echo "app binary not found: $binary" >&2
    echo "run scripts/build-macos-app.sh --cef --release first" >&2
    exit 1
fi

# A second instance doubles every number (12 processes, 8.3% CPU in a measured
# run); refuse instead of silently mixing two browsers.
leftover=$(pgrep -f "Min Next.app/Contents/MacOS/Min Next" 2>/dev/null || true)
if [ -n "$leftover" ]; then
    echo "another Min Next is running (pids: $(echo "$leftover" | tr '\n' ' ')); quit it first" >&2
    exit 1
fi

if [ -n "$home" ]; then
    mkdir -p "$home"
    export HOME="$home"
fi

log=$(mktemp "${TMPDIR:-/tmp}/min-next-bench.XXXXXX")
before=$(mktemp "${TMPDIR:-/tmp}/min-next-cpu-before.XXXXXX")
after=$(mktemp "${TMPDIR:-/tmp}/min-next-cpu-after.XXXXXX")
trap 'rm -f "$log" "$before" "$after"' EXIT

now_ms() {
    python3 -c 'import time; print(time.time_ns() // 1000000)'
}

start=$(now_ms)
RUST_LOG=info "$binary" >"$log" 2>&1 &
pid=$!
attached=""

for _ in $(seq 1 600); do
    if grep -q "view attached" "$log" 2>/dev/null; then
        attached=$(now_ms)
        break
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
        break
    fi
    sleep 0.05
done

if [ -z "$attached" ]; then
    echo "app did not attach a browser view; log follows" >&2
    tail -20 "$log" >&2
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    exit 1
fi

sleep "$settle"

# `cputime` deltas give per-process CPU; top truncates the command column so it
# cannot identify the main binary, and rounds idle to 0.0%.
snapshot() {
    local out
    out=$(ps -axo pid=,cputime=,rss=,command= | LC_ALL=C awk '
        /\.app\/Contents\/MacOS\/Min Next Helper/ ||
        /\.app\/Contents\/MacOS\/Min Next( |$)/ { print }')
    if [ -z "$out" ]; then
        # ps occasionally returns an empty table for a live process; retry once,
        # then enumerate the pids directly instead of reporting 0 processes.
        sleep 0.2
        out=$(ps -axo pid=,cputime=,rss=,command= | LC_ALL=C awk '
            /\.app\/Contents\/MacOS\/Min Next Helper/ ||
            /\.app\/Contents\/MacOS\/Min Next( |$)/ { print }')
    fi
    if [ -z "$out" ]; then
        for p in $(pgrep -f 'Min Next Helper|Min Next\.app/Contents/MacOS/Min Next' 2>/dev/null); do
            ps -o pid=,cputime=,rss=,command= -p "$p" 2>/dev/null
        done
    else
        printf '%s\n' "$out"
    fi
}

snapshot >"$before"
sleep "$sample"
snapshot >"$after"
if [ ! -s "$before" ] || [ ! -s "$after" ]; then
    echo "no Min Next processes to sample; aborting instead of reporting 0" >&2
    kill "$pid" 2>/dev/null || true
    exit 1
fi

report=$(python3 - "$before" "$after" "$sample" <<'PY'
import sys


def seconds(stamp):
    days = 0
    if "-" in stamp:
        days, stamp = stamp.split("-", 1)
        days = int(days)
    parts = [float(part) for part in stamp.split(":")]
    if len(parts) == 3:
        total = parts[0] * 3600 + parts[1] * 60 + parts[2]
    elif len(parts) == 2:
        total = parts[0] * 60 + parts[1]
    else:
        total = parts[0]
    return days * 86400 + total


def load(path):
    rows = {}
    with open(path) as handle:
        for line in handle:
            fields = line.split(None, 3)
            if len(fields) < 4:
                continue
            pid, cputime, rss, command = fields
            rows[int(pid)] = (seconds(cputime), int(rss), command.strip())
    return rows


before, after, window = load(sys.argv[1]), load(sys.argv[2]), float(sys.argv[3])
total = 0.0
for pid, (cputime, rss, command) in sorted(after.items()):
    delta = max(0.0, cputime - before.get(pid, (cputime, 0, ""))[0])
    percent = delta / window * 100.0
    total += percent
    print("  %-7s %6.1f%%  %5d MB  %s" % (pid, percent, rss / 1024, command))
print("TOTAL %.1f" % total)
PY
)

rss_kb=$(LC_ALL=C awk '{ sum += $3; count += 1 } END { printf "%d %d", sum, count }' "$after")
processes=${rss_kb#* }
rss_kb=${rss_kb% *}
cpu_total=${report##*TOTAL }
cpu_rows=${report%TOTAL *}

kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

echo "app:                 $app"
echo "startup-to-attach:   $((attached - start)) ms"
echo "rss (${processes} procs):  $((rss_kb / 1024)) MB"
echo "cpu (${sample}s sample):   ${cpu_total}% of one core"
[ -n "$cpu_rows" ] && echo "$cpu_rows"
echo "settle:              ${settle}s"
