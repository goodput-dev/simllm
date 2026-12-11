# Open-Source Security Credentials

Free, earned security credentials for SimLLM — the same posture as the companion gateway
([UltraLLM](https://github.com/goodput-dev/ultrallm)), so the trust story is independently
checkable. See [SECURITY.md](../SECURITY.md) and [PROVENANCE.md](PROVENANCE.md).

## Status

| Credential | What it shows | Status | Action needed |
|---|---|---|---|
| **OpenSSF Scorecard** | Supply-chain posture score | Workflow added (`.github/workflows/scorecard.yml`) | None — publishes on first run when repo is public; badge then live |
| **cargo-deny** | No known-vulnerable deps; license & source policy | Enforced in CI (`deny.toml`); single SCA gate — **green** | None |
| **CodeQL** | Static analysis (Rust, preview) | Workflow added | Enable code scanning in repo settings (free, public repos) |
| **Dependabot** | Dependency hygiene | Config added (`.github/dependabot.yml`) | None |
| **SLSA build provenance** | Signed, attested builds | Build L2 (see [PROVENANCE.md](PROVENANCE.md#slsa-level)) | None for L2 |
| **OpenSSF Best Practices** | OSS best-practices checklist | self-assessment below | Register (one form) for the badge ID |
| **Signed commits + branch protection** | Tamper-resistant history | — | Enable in repo settings (raises Scorecard) |
| **CNCF CLOMonitor health** | Project-health report/badge | — | Requires LF/CNCF landscape onboarding first |

## Dependency advisory triage

`cargo deny check` is green (advisories / bans / licenses / sources). Fixed where fixable, justified-and-tracked where not.

**Fixed by bumping:** `aws-lc-sys` (RUSTSEC-2026-0044…0048), `rustls-webpki` (RUSTSEC-2026-0104), `bytes` (RUSTSEC-2026-0007), `rand` (RUSTSEC-2026-0097 — both 0.9→0.9.3 and 0.8→0.8.6).

**Justified, tracked ignores** (unmaintained, transitive, no safe upgrade — in `deny.toml`):
- `RUSTSEC-2025-0141` (bincode) — maintainers declared 1.3.3 complete; internal serialization in simllm-ipc/store; migration to postcard tracked.
- `RUSTSEC-2025-0057` (fxhash) — transitive via sled.
- `RUSTSEC-2024-0384` (instant) — transitive via sled → parking_lot 0.11.
- `RUSTSEC-2024-0436` (paste) — transitive via ratatui.

## SLSA build level

Releases carry **SLSA Build Level 2** (hosted builder, signed + attested). Path to L3: isolated/hardened builder + SHA-pinned actions.

## OpenSSF Best Practices — self-assessment (passing tier)

Pre-filled for registration at <https://www.bestpractices.dev>: public README/homepage ✔; `CONTRIBUTING`/issues ✔; OSS license (MIT) ✔; versioned releases + changelog ✔; vulnerability reporting in `SECURITY.md` ✔; CI on every PR ✔; `fmt` + `clippy -D warnings` ✔; signed releases + SBOM ✔; dependency scanning (`cargo-deny`) ✔; memory-safe Rust ✔; static analysis (clippy, CodeQL) ✔.

## Repo settings to enable (free, one-time, raises Scorecard)

- Branch protection on `main` (require PR review + status checks; no force-push).
- Require signed commits; sign release tags.
- Enable code scanning + Dependabot alerts/security updates.

## CNCF CLOMonitor

Requires listing in a tracked foundation landscape (LF AI & Data / CNCF) first — a free YAML PR — after which CLOMonitor generates the health badge. Most checks already pass (README, LICENSE, CONTRIBUTING, SECURITY.md, CI, signed releases, SBOM).
