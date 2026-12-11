#!/usr/bin/env bash
# Hero: start simllm, then stream a chat completion from it with curl.
source "$(dirname "$0")/lib.sh"

start_server "$WORK/server.log"
OUT="$WORK/hero.ansi"
{
  prompt "simllm serve --config examples/demo/simllm.yaml --listen 127.0.0.1:$PORT"
  # keep the startup banner up to the "listening" line plus the endpoints list
  server_log "$WORK/server.log" | sed -n '1,7p'
  echo
  prompt "curl -sN localhost:$PORT/v1/chat/completions -H 'Content-Type: application/json' \\"
  printf '\033[1m%s\033[0m\n' "    -d '{\"model\":\"gpt-4o-mini\",\"stream\":true,\"max_tokens\":6,\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}'"
  curl -sN "http://127.0.0.1:$PORT/v1/chat/completions" -H 'Content-Type: application/json' \
    -d '{"model":"gpt-4o-mini","stream":true,"max_tokens":6,"messages":[{"role":"user","content":"Hi"}]}' \
    | grep -v '^$' \
    | sed -E 's/"id":"chatcmpl-[^"]*",//; s/"created":[0-9]+,//; s/,"system_fingerprint":"simllm-v1"//'
} > "$OUT"
shot -o "$ASSETS/hero.png" -t "simllm" --cols 132 --max-lines 40 --ansi "$OUT"
