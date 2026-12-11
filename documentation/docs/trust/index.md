# Trust & Supply Chain

SimLLM is test infrastructure — but test infrastructure is still infrastructure. It gets installed into CI pipelines, developer laptops, and air-gapped test environments, so it is a supply-chain entry point like any other dependency. SimLLM is built to be one you can **verify**, not just trust.

This is the same trust posture as its companion gateway, [UltraLLM](https://github.com/goodput-dev/ultrallm), so the story is independently checkable on both sides.

## Why a test tool's supply chain matters

In March 2026, a compromised release of a widely-used LLM proxy was published to a package registry and used to harvest credentials from CI and developer environments. Anything you install into those environments — including your *test* doubles — is part of your attack surface.

A synthetic provider is exactly the kind of thing that gets dropped into a pipeline with little scrutiny ("it's just a mock"). SimLLM treats that responsibility seriously.

| Property | How SimLLM delivers it |
|---|---|
| **Signed, attested releases** | cosign-signed binaries + checksums, CycloneDX SBOM, SLSA build provenance, Rekor transparency log — verify before installing |
| **Single, dependency-light binary** | one signed Rust binary; no interpreted dependency tree to compromise at install time |
| **No phone-home, offline by design** | responses are generated locally and deterministically — SimLLM never calls an external LLM provider or telemetry endpoint, and runs air-gapped out of the box |
| **Supply-chain gating in CI** | `cargo-deny` (RUSTSEC advisories + license allow-list + source provenance) and OpenSSF Scorecard |

> **Zero real tokens spent. Full realism achieved.** And nothing leaves your network to achieve it.

## Offline by design (no phone-home)

SimLLM is a *synthetic* upstream. It does not proxy to a real provider — it generates token content, timing, errors, and cost accounting entirely in-process from a seeded RNG (see [Determinism](../concepts/determinism.md)). Consequently:

- It makes **no outbound network calls** to LLM providers, license servers, update checkers, or telemetry endpoints.
- It runs unchanged in **air-gapped** test environments.
- The only network listeners it opens are the ones you configure: the API listener (default `0.0.0.0:8080`) and, optionally, the Prometheus scrape endpoint and OTLP exporter you point at *your own* collector.

OpenTelemetry export is **opt-in** and targets a collector you control — it is not a vendor callback.

## Signed releases, SBOM & SLSA provenance

Every SimLLM release ships:

| Artifact | Purpose |
|---|---|
| `simllm-<tag>-<target>.tar.gz` | the binaries (`simllm`, `simllm-proxy`, `simllm-traffic`) |
| `SHA256SUMS.txt` | checksums |
| `*.sig` + `*.pem` | cosign keyless (OIDC) signature + certificate |
| `*.cdx.json` | CycloneDX SBOM |
| SLSA attestation | build provenance (GitHub attestations) |

Releases carry **SLSA Build Level 2** provenance (hosted build service, signed + attested). The path to L3 is an isolated/hardened builder with SHA-pinned actions.

### Verify a download

```bash
# 1. Checksums
sha256sum --check SHA256SUMS.txt

# 2. Signature (keyless cosign + Rekor transparency log)
cosign verify-blob \
  --certificate simllm-<tag>-<target>.tar.gz.pem \
  --signature   simllm-<tag>-<target>.tar.gz.sig \
  --certificate-identity-regexp 'https://github.com/.*/.github/workflows/release.yml@.*' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  simllm-<tag>-<target>.tar.gz

# 3. SLSA build provenance
gh attestation verify simllm-<tag>-<target>.tar.gz --owner goodput-dev
```

See `docs/PROVENANCE.md` in the repository for the authoritative verification steps.

## Open-source security credentials

SimLLM's supply-chain posture is earned through public, checkable credentials rather than claims:

| Credential | What it shows | Status |
|---|---|---|
| **cargo-deny** | No known-vulnerable deps; license & source policy enforced | Green in CI (`deny.toml`) |
| **OpenSSF Scorecard** | Supply-chain posture score | Workflow added (`scorecard.yml`) |
| **CodeQL** | Static analysis (Rust) | Workflow added |
| **Dependabot** | Dependency hygiene | Config added |
| **SLSA build provenance** | Signed, attested builds | Build L2 |
| **OpenSSF Best Practices** | OSS best-practices checklist | Passing-tier self-assessment |

`cargo deny check` is green across advisories, bans, licenses, and sources — fixed where fixable, justified-and-tracked where not. See `docs/COMPLIANCE_OSSF.md` for the full credential matrix and advisory triage.

## Reporting a vulnerability

Report security issues privately via GitHub's **"Report a vulnerability"** (Security Advisories) on the repository — please do not open a public issue. We aim to acknowledge within 72 hours and publish signed, fixed releases with provenance as above. See `SECURITY.md`.

!!! note "What does *not* apply here"
    SimLLM intentionally does **not** claim FIPS-validated cryptography or audit-lineage guarantees — those belong to UltraLLM, the production gateway that handles real credentials and traffic. SimLLM's trust scope is narrower and appropriate to a synthetic test provider: verifiable provenance, a small dependency surface, and provably no external calls.
