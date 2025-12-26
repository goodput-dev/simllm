To make **realistic provider profiles**, you want something that is:

1. **grounded in observed behavior** (from traces/metrics you already have),
2. **safe + cheap to derive** (no massive paid experiments), and
3. **expressive enough** to recreate the failure/latency/cost patterns that break gateways.

Here’s a practical spec for doing it.

---

## 1) What a “provider profile” must model

### Performance (streaming-native)

* **TTFT distribution** (time to first token)
* **TPOT / ITL distribution** (time per output token / inter-token latency)
* **Output length distribution** (tokens out)
* **Correlation**: long outputs usually have different token rates than short ones

### Reliability / throttling

* **429 behavior**: hard vs soft throttles, retry-after patterns
* **timeouts** and **connection resets**
* **partial streams** (drop mid-stream)

### Policy / quality behaviors

* **refusal rate** (base + increases under load)
* **structured-output failure rate** (invalid JSON / schema mismatch)
* **tool-call malformation rate**
* **“degraded answer” modes**: shorter, vaguer, more generic

### Economics

* **token accounting quirks** (e.g., overhead tokens, system prompt effect)
* **retry cost amplification**
* **fallback cost amplification** (if gateway routes to secondary)

---

## 2) Where do the numbers come from?

You have 4 data sources; you can combine them.

### A) Your production / staging traces (best)

If your gateway already logs:

* request start
* first token time
* tokens in/out
* end time
* status/error codes

…you can fit distributions without any new spend.

### B) Controlled “micro-probes” (cheap, repeatable)

Run small, capped experiments:

* 20–50 requests per scenario
* at low concurrency and medium concurrency
* across peak/off-peak hours

This gives you:

* baseline vs under-load shift
* tail behavior hints
* error mode frequency

### C) Serving-stack metrics (self-hosted)

If you run vLLM/TGI/etc., use their built-in metrics for TTFT/TPOT and queueing effects.

### D) Public benchmarks (last resort)

Only for initial defaults; real profiles should be fit to *your* providers and prompts.

---

## 3) The profile format: composable “behavior blocks”

Don’t encode profiles as one giant blob. Make them composable:

* `latency.ttft`
* `latency.itl`
* `tokens.out_len`
* `errors.http`
* `stream.abort`
* `quality.degrade`
* `pricing`

### Use distributions, not fixed numbers

At minimum support:

* lognormal (great for tail latency)
* gamma
* mixture models (two regimes: “normal” and “degraded”)

### Support load-dependent drift

This is crucial:

* p95 TTFT grows with concurrency / queue depth
* refusal rate increases during throttling windows
* JSON validity drops under stress

So make “parameters” functions of a load signal.

---

## 4) A concrete provider profile example

```yaml
provider_profile: openai_like_v1
protocol: openai
model_family: chat

latency:
  ttft_ms:
    dist: lognormal
    p50: 420
    p95: 2400
    # load-dependent shift
    drift:
      signal: rps
      points:
        - {at: 0,   add_ms: 0}
        - {at: 50,  add_ms: 200}
        - {at: 200, add_ms: 1200}
  itl_ms:               # inter-token latency
    dist: normal_pos
    mean: 28
    jitter_pct: 35

tokens:
  input_overhead_tokens: 12
  out_len_tokens:
    dist: negbin
    mean: 260
    dispersion: 0.35
    conditioned_on:
      - when: "prompt_tag == 'short_qa'"
        mean: 120
      - when: "prompt_tag == 'long_summary'"
        mean: 520

streaming:
  abort_midstream:
    probability: 0.004
    cutoff_dist:
      dist: beta
      alpha: 2
      beta: 8   # tends to cut early

errors:
  http:
    429:
      base_prob: 0.002
      drift:
        signal: rps
        points:
          - {at: 0,   prob_add: 0.0}
          - {at: 100, prob_add: 0.01}
          - {at: 200, prob_add: 0.05}
    500:
      base_prob: 0.001
    timeout:
      base_prob: 0.003
      when: "ttft_ms > 6000"

quality:
  refusal:
    base_prob: 0.003
    drift:
      signal: rps
      points:
        - {at: 0,   prob_add: 0.0}
        - {at: 200, prob_add: 0.01}
  structured_output_invalid_json:
    base_prob: 0.01
    drift:
      signal: rps
      points:
        - {at: 0,   prob_add: 0.0}
        - {at: 150, prob_add: 0.03}
  degrade_modes:
    - name: "generic_answer"
      prob: 0.02
    - name: "shorten"
      prob: 0.03

pricing:
  input_per_1k: 0.01
  output_per_1k: 0.03
```

This is already enough to recreate the main gateway-breaking behaviors.

---

## 5) How to fit profiles from real logs (method)

### Step 1 — Collect these fields

For each request:

* timestamp
* prompt tag / route / model
* TTFT (or estimate)
* total latency
* tokens_in, tokens_out
* streaming? y/n
* status / error type
* did retry happen? (from gateway)

### Step 2 — Fit distributions

* **TTFT**: lognormal or mixture of lognormals
* **ITL**: positive normal or lognormal
* **out_len**: negative binomial (handles long tail well)

### Step 3 — Fit load drift

Compute TTFT p95 as a function of RPS or concurrency and fit a piecewise linear curve (your YAML `points`).

### Step 4 — Fit error probabilities by regime

Estimate probabilities conditioned on load bucket:

* 0–50 rps
* 50–100
* 100–200
* 200+

### Step 5 — Validate

Replay profile in simulator, compare:

* p50/p95/p99 TTFT
* tokens-out distribution
* error rate by bucket
* partial-stream rate

---

## 6) Key trick: “prompt classes” (make it realistic without leaking prompts)

Instead of baking real prompts into profiles, define **prompt classes**:

* `short_qa`
* `customer_support`
* `codegen`
* `tool_calling`
* `long_summary`

Each class gets its own output-length and JSON validity rates.

This keeps profiles:

* portable
* privacy-safe
* still realistic

---

## 7) Shipping defaults as OSS (what to include)

Provide a set of **starter profiles**:

* `openai_fast_streaming.yaml`
* `anthropic_slow_ttft.yaml`
* `cheap_small_model.yaml`
* `rate_limited_enterprise.yaml`

But clearly label them:

> “Default synthetic profiles — calibrate with your traces for accuracy.”

---

## 8) The “killer feature” for adoption: profile compiler

Add a CLI that converts traces → profile:

```bash
simllm profile fit \
  --input otel-traces.jsonl \
  --group-by model,route,prompt_tag \
  --out profiles/
```

That’s what makes this tool feel *inevitable* for infra teams.

---

If you want, I’ll write:

* the **formal YAML schema** (including allowed distributions + constraints), and
* the **fit algorithm** (simple and robust) so the first OSS release already supports “generate realistic provider profiles from logs.”

