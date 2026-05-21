# Roadmap

This roadmap is gateway-first and focused on maximum realism. Phases are ordered by dependency rather than dates.

## Phase 1: Core realism engine

- OpenAI-compatible chat/completions with streaming SSE
- Provider profile engine (latency, tokens, errors, pricing)
- Load-aware drift for TTFT, error rates, and refusals
- Deterministic mode with seeded randomness
- Single static binary build

## Phase 2: Gateway integration hardening

- Gateway presets for LiteLLM and Portkey
- Base URL substitution docs and test harnesses
- Prometheus and OTel exporters with stable metric names
- CI-friendly JSON artifacts (summary, cost, errors)

## Phase 3: Bot types and prompt mixes

- Built-in bot types with configurable weights
- Multi-turn conversation simulation
- Tool-call and structured-output stress modes
- Prompt set management and tagging

## Phase 4: Maximum realism features

- Partial streams and mid-stream abort profiles
- Retry and fallback cost amplification models
- Quality degradation modes with load sensitivity
- Cross-metric correlations (length vs token cadence)

## Phase 5: Profile fitting tools

- Import traces and fit profile parameters
- Baseline vs under-load regression detection
- Profile validation and calibration reports

## Phase 6: Protocol expansion

- Anthropic-style messages and streaming semantics
- Multi-provider profile composition per gateway policy

## Credibility & endorsements (free, earned)

Cheap, legitimate signals that make the trust narrative independently checkable. **Implemented:** OpenSSF Scorecard, cargo-deny, CodeQL, Dependabot, SLSA Build L2 provenance (see [COMPLIANCE_OSSF.md](COMPLIANCE_OSSF.md)).

- **Manual one-time (free):** register at [bestpractices.dev](https://www.bestpractices.dev) for the OpenSSF Best Practices badge; enable branch protection + signed commits + code scanning in repo settings (raises Scorecard).
- **Listings:** submit to LF AI & Data / CNCF Landscape (unlocks the CLOMonitor health badge); relevant `awesome-*` lists.
- **Guardrail:** never display a certification not held — every badge here is earned/automated or a clearly-labelled self-assessment.
