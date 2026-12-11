#!/usr/bin/env bash
# /metrics after a short burst of requests across the demo profiles,
# including the deliberately error-prone one.
source "$(dirname "$0")/lib.sh"

start_server "$WORK/server.log"
# one concurrent wave of 50 requests per model
PIDS=()
for i in $(seq 50); do
  for m in gpt-4o-mini claude-3-sonnet error-prone; do
    curl -s -o /dev/null --max-time 30 "http://127.0.0.1:$PORT/v1/chat/completions" -H 'Content-Type: application/json' \
      -d "{\"model\":\"$m\",\"max_tokens\":8,\"messages\":[{\"role\":\"user\",\"content\":\"ping $i\"}]}" &
    PIDS+=($!)
  done
done
wait "${PIDS[@]}"

cat > "$WORK/metrics.cmds" <<CMDS
curl -s localhost:$PORT/metrics | grep -E '^simllm_errors_total' | sort
curl -s localhost:$PORT/metrics | grep -E '^simllm_requests_total\{.*bot_type="developer"' | sort
curl -s localhost:$PORT/metrics | grep -E '^simllm_ttft_seconds\{.*bot_type="developer".*quantile="0.99"' | sort
CMDS
shot -o "$ASSETS/metrics.png" -t "simllm /metrics" --cols 140 --max-lines 30 --script "$WORK/metrics.cmds"
