#!/usr/bin/env bash
# Measure a packaged macOS build: startup-to-attach and settled RSS.
#
#   scripts/benchmark-macos.sh                    # target/bundle/Min Next.app
#   scripts/benchmark-macos.sh --app path/to/App --settle 10
#
# Build the bundle first (scripts/build-macos-app.sh --cef --release). The app
# restores its saved workspace, so keep it comparable between runs. Numbers
# cover the main process plus CEF helper processes and are not a comparison
# with Min/Electron unless both are measured the same way.
set -euo pipefail

cd "$(dirname "$0")/.."

app="target/bundle/Min Next.app"
settle=6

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
        -h|--help)
            sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            exit 2
            ;;
    esac
done

binary="$app/Contents/MacOS/min-next-app"
if [ ! -x "$binary" ]; then
    echo "app binary not found: $binary" >&2
    echo "run scripts/build-macos-app.sh --cef --release first" >&2
    exit 1
fi

log=$(mktemp "${TMPDIR:-/tmp}/min-next-bench.XXXXXX")
trap 'rm -f "$log"' EXIT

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

rss=$(ps -axo rss=,command= | awk '
    /min-next-app Helper/ || /Min Next\.app\/Contents\/MacOS\/min-next-app/ {
        sum += $1
        count += 1
    }
    END { printf "%d %d", sum, count }
')
rss_kb=${rss% *}
processes=${rss#* }

kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

echo "app:                 $app"
echo "startup-to-attach:   $((attached - start)) ms"
echo "rss (${processes} procs):  $((rss_kb / 1024)) MB"
echo "settle:              ${settle}s"