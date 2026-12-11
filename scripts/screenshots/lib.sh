# Shared helpers for the screenshot scripts. Sourced, not executed.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="$ROOT/target/release"
ASSETS="$ROOT/docs/assets"
WORK="$(mktemp -d)"
PORT="${SIMLLM_SHOT_PORT:-19081}"
SERVER_PID=""
mkdir -p "$ASSETS"

cleanup() {
  if [ -n "$SERVER_PID" ]; then
    pkill -P "$SERVER_PID" 2>/dev/null || true   # simllm under script(1)
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT

# prompt "cmd" -> a coloured "$ cmd" line, matching termshot's own prompt style
prompt() { printf '\033[92m$ \033[0m\033[1m%s\033[0m\n' "$*"; }

# start_server LOGFILE: runs simllm under a pty (so its log keeps colours)
start_server() {
  local log="$1"
  if curl -fs "http://127.0.0.1:$PORT/health" >/dev/null 2>&1; then
    echo "port $PORT is already serving; set SIMLLM_SHOT_PORT" >&2
    exit 1
  fi
  (cd "$ROOT" && exec script -qefc "$BIN/simllm serve --config examples/demo/simllm.yaml --listen 127.0.0.1:$PORT --storage $WORK/data" "$log") >/dev/null 2>&1 &
  SERVER_PID=$!
  for _ in $(seq 50); do
    curl -fs "http://127.0.0.1:$PORT/health" >/dev/null 2>&1 && return 0
    sleep 0.1
  done
  echo "simllm did not come up on port $PORT" >&2
  exit 1
}

# server_log LOGFILE: the server output without script(1) framing or temp paths
server_log() { sed -e 's/\r$//' "$1" | grep -v -e '^Script ' -e 'Opened store'; }

shot() { python3 "$ROOT/scripts/screenshots/termshot.py" "$@"; }
