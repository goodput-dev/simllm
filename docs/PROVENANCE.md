# Supply-Chain Provenance

Every SimLLM release is signed, recorded in a public transparency log, shipped with an SBOM, and carries a SLSA build-provenance attestation — so you can prove a binary came from this repo's CI before installing it into your test/CI infrastructure.

## What ships with a release

| Artifact | Purpose |
|---|---|
| `simllm-<tag>-<target>.tar.gz` | the binaries (`simllm`, `simllm-proxy`, `simllm-traffic`) |
| `SHA256SUMS.txt` | checksums |
| `*.sig` + `*.pem` | cosign keyless signature + certificate |
| `*.cdx.json` | CycloneDX SBOM |
| SLSA attestation | build provenance (GitHub attestations) |

## Verify

```bash
sha256sum --check SHA256SUMS.txt

cosign verify-blob \
  --certificate simllm-<tag>-<target>.tar.gz.pem \
  --signature   simllm-<tag>-<target>.tar.gz.sig \
  --certificate-identity-regexp 'https://github.com/.*/.github/workflows/release.yml@.*' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  simllm-<tag>-<target>.tar.gz

gh attestation verify simllm-<tag>-<target>.tar.gz --owner goodput-dev
```

## SLSA level

Releases carry **SLSA Build Level 2** provenance (hosted build service, signed/attested). Path to L3: isolated/hardened builder + SHA-pinned actions.

## CI

See `.github/workflows/release.yml`. Supply-chain posture is additionally scored by OpenSSF Scorecard (`scorecard.yml`) and gated by `cargo-deny` (`ci.yml`).
