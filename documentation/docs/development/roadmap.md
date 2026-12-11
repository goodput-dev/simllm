# Roadmap

This roadmap mirrors [`docs/roadmap.md`](https://github.com/goodput-dev/simllm/blob/main/docs/roadmap.md)
in the repository. It is **gateway-first** and focused on maximum realism;
phases are ordered by dependency rather than by date.

## Phase 1: Core realism engine

- OpenAI-compatible chat/completions with streaming SSE
- Provider profile engine (latency, tokens, errors, pricing)
- Load-aware drift for TTFT, error rates, and refusals
- Deterministic mode with seeded randomness
- Single static binary build

## Phase 2: Gateway integration hardening

- Gateway presets for LiteLLM and Portkey
- Base-URL substitution docs and test harnesses
- Prometheus and OTel exporters with stable metric names
- CI-friendly JSON artifacts (summary, cost, errors)

## Phase 3: Bot types and prompt mixes

- Built-in bot types with configurable weights
- Multi-turn conversation simulation
- Tool-call and structured-output stress modes
- Prompt-set management and tagging

## Phase 4: Maximum realism features

- Partial streams and mid-stream abort profiles
- Retry and fallback cost-amplification models
- Quality degradation modes with load sensitivity
- Cross-metric correlations (length vs. token cadence)

## Phase 5: Profile fitting tools

- Import traces and fit profile parameters (`simllm fit`, capture via `simllm proxy`)
- Baseline vs. under-load regression detection
- Profile validation and calibration reports

## Phase 6: Protocol expansion

- Anthropic-style messages and streaming semantics
- Multi-provider profile composition per gateway policy

## Credibility & Supply-Chain Signals

Cheap, legitimate signals that make the trust narrative independently checkable.

**Implemented:** OpenSSF Scorecard, `cargo-deny`, CodeQL, Dependabot, and SLSA
Build L2 provenance (see
[`COMPLIANCE_OSSF.md`](https://github.com/goodput-dev/simllm/blob/main/docs/COMPLIANCE_OSSF.md)).

**Planned / manual:** OpenSSF Best Practices badge ([bestpractices.dev](https://www.bestpractices.dev)),
branch protection + signed commits + code scanning, and landscape/awesome-list
submissions.

**Guardrail:** never display a certification not held — every badge is earned,
automated, or a clearly-labelled self-assessment.

## Contributing to the Roadmap

- **Feature requests:** open a GitHub issue.
- **Use cases:** share your gateway-testing scenarios.
- **Implementation:** PRs against `main` are welcome — see [Contributing](contributing.md).
