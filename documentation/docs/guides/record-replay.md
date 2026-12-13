# Record and replay

`simllm proxy` sits in front of a real provider and forwards traffic unchanged. With `--record`, it also writes every exchange to a JSON Lines file. `simllm serve --replay` then answers the same requests from that file, offline, byte for byte. Use this to turn a real session into a deterministic test fixture.

```bash
# 1. Record: point your client at the proxy instead of the provider.
simllm proxy --upstream https://api.openai.com --listen 127.0.0.1:8081 --record session.jsonl

# 2. Replay: serve the recording; anything not in it is simulated as usual.
simllm serve --config simllm.yaml --replay session.jsonl   # or SIMLLM_REPLAY, or server.replay
```

## What is recorded

Each line has:

- the method, path and query
- the request body: JSON when it parses, otherwise a string
- the response status, content type and body (base64 for binary bodies such as audio)
- the time to first byte and the total duration

Request headers are never written, so API keys stay out of the file.

The proxy forwards every path and streams response bodies through as they arrive. SSE `event:` lines, NDJSON and binary bodies reach the client unchanged. For model calls it also keeps timing traces (TTFT and inter-token latency of streamed responses) for `simllm fit`. These are available at `GET /proxy/traces` and in the `--output` file.

## How replay matches

A request matches a recorded exchange when the method, path and JSON body are equal. Object key order is ignored, and `stream` is part of the body, so streamed and unstreamed calls are separate entries.

A match returns the recorded status, content type and body, with an `x-simllm-replay: hit` header. If the same request was recorded several times, the responses come back in recorded order, and the last one repeats. Requests with no match go to the simulator.

Replay returns the recorded body at once; it does not reproduce the recorded pacing. To get timing like the real provider, fit a profile from the same traffic with `simllm fit`.
