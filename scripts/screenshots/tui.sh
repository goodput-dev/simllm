#!/usr/bin/env bash
# The simllm-traffic ratatui dashboard, driving simllm directly for ~20s.
# Runs the TUI inside a detached tmux pane and captures the screen with colours.
source "$(dirname "$0")/lib.sh"
command -v tmux >/dev/null || { echo "tmux is required for this capture" >&2; exit 1; }

start_server "$WORK/server.log"
SESSION="simllm-shot-$$"
# watch the simllm process itself in the "Gateway" panel (CPU, memory, threads, FDs)
SIMLLM_PID="$(pgrep -n -f "simllm serve .*127.0.0.1:$PORT" | head -1)"
tmux new-session -d -s "$SESSION" -x 120 -y 28 \
  "cd '$ROOT' && RUST_LOG=error '$BIN/simllm-traffic' -c scripts/screenshots/traffic-direct.yaml --tui --duration 2m --gateway-pid $SIMLLM_PID --prometheus-port $((PORT + 10)) 2>/dev/null"
trap 'tmux kill-session -t "$SESSION" 2>/dev/null || true; cleanup' EXIT
sleep "${TUI_WAIT:-40}"
tmux capture-pane -e -p -t "$SESSION" > "$WORK/tui.ansi"
shot -o "$ASSETS/traffic-tui.png" -t "simllm-traffic --tui" --cols 120 --max-lines 28 --ansi "$WORK/tui.ansi"
