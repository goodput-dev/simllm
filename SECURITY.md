# Security

SimLLM is test infrastructure — but test infrastructure is still infrastructure. It gets installed into CI pipelines and developer machines, so it is a supply-chain entry point like any other dependency. SimLLM is built to be one you can verify.

## Why this matters for a testing tool

In March 2026, a compromised release of a widely-used LLM proxy was published to a package registry and used to harvest credentials from CI and developer environments. Anything you install into those environments — including your *test* doubles — is part of your attack surface. SimLLM is a **single, signed, dependency-light Rust binary** with no telemetry and no network dependencies (it is a *synthetic* provider — it never calls out), so it is safe to drop into CI and air-gapped test environments.

## Supply-chain provenance

Every SimLLM release is:

- **Signed** with [cosign](https://github.com/sigstore/cosign) (keyless, OIDC) — binaries and checksums.
- **Recorded** in the [Rekor](https://docs.sigstore.dev/rekor/overview/) transparency log.
- **Accompanied by a CycloneDX SBOM**.
- **Attested** with [SLSA build provenance](https://slsa.dev/).

See [docs/PROVENANCE.md](docs/PROVENANCE.md) to verify a download.

## No phone-home / offline by design

SimLLM is a synthetic upstream: it generates responses locally and deterministically and does **not** contact any external LLM provider or telemetry endpoint. It runs fully offline and in air-gapped environments out of the box. Supply-chain posture is gated in CI by `cargo-deny` (RUSTSEC advisories + license allow-list + source provenance) and OpenSSF Scorecard.

## Reporting a vulnerability

Please report security issues privately via GitHub's "Report a vulnerability" (Security Advisories) on the repository — do not open a public issue. We aim to acknowledge within 72 hours and publish signed, fixed releases with provenance as above.
