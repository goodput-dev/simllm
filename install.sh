#!/bin/sh
# Install simllm and simllm-traffic from a GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/goodput-dev/simllm/main/install.sh | sh
#
# Environment:
#   SIMLLM_VERSION        release tag to install, e.g. v0.1.0 (default: latest)
#   INSTALL_DIR           where to put the binaries (default: ~/.local/bin)
#   SIMLLM_LIBC           Linux only: musl (default, static) or gnu
#   SIMLLM_DOWNLOAD_BASE  override the download URL prefix (mirrors, testing)
#
# Supported: Linux x86_64/aarch64, macOS x86_64/arm64. The archive's sha256 is
# checked against the .sha256 file published next to it before anything is installed.
set -eu

REPO="goodput-dev/simllm"
VERSION="${SIMLLM_VERSION:-latest}"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
LIBC="${SIMLLM_LIBC:-musl}"

say() { printf 'simllm-install: %s\n' "$*" >&2; }
die() { say "error: $*"; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "needs '$1' on PATH"; }

need curl
need tar
need uname
need mktemp

os=$(uname -s)
arch=$(uname -m)
case "$arch" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *) die "unsupported CPU architecture: $arch (build from source: cargo install --git https://github.com/$REPO simllm-server)" ;;
esac
case "$os" in
  Linux)
    case "$LIBC" in
      musl | gnu) ;;
      *) die "SIMLLM_LIBC must be musl or gnu, not '$LIBC'" ;;
    esac
    target="$arch-unknown-linux-$LIBC"
    ;;
  Darwin) target="$arch-apple-darwin" ;;
  *) die "unsupported OS: $os (build from source: cargo install --git https://github.com/$REPO simllm-server)" ;;
esac

if [ -n "${SIMLLM_DOWNLOAD_BASE:-}" ]; then
  base="$SIMLLM_DOWNLOAD_BASE"
elif [ "$VERSION" = latest ]; then
  base="https://github.com/$REPO/releases/latest/download"
else
  base="https://github.com/$REPO/releases/download/$VERSION"
fi

asset="simllm-$target.tar.gz"
tmp=$(mktemp -d 2>/dev/null || mktemp -d -t simllm)
trap 'rm -rf "$tmp"' EXIT INT TERM

say "downloading $asset ($VERSION)"
curl -fsSL "$base/$asset" -o "$tmp/$asset" || die "download failed: $base/$asset"
curl -fsSL "$base/$asset.sha256" -o "$tmp/$asset.sha256" || die "download failed: $base/$asset.sha256"

expected=$(awk '{print $1; exit}' "$tmp/$asset.sha256")
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$asset" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then
  actual=$(shasum -a 256 "$tmp/$asset" | awk '{print $1}')
else
  die "needs sha256sum or shasum to verify the download"
fi
if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
  die "checksum mismatch for $asset (expected $expected, got $actual)"
fi
say "sha256 verified: $actual"

tar xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$INSTALL_DIR"
for bin in simllm simllm-traffic; do
  src="$tmp/simllm-$target/$bin"
  [ -f "$src" ] || die "$bin missing from $asset"
  cp "$src" "$INSTALL_DIR/$bin.tmp.$$"
  chmod 755 "$INSTALL_DIR/$bin.tmp.$$"
  mv -f "$INSTALL_DIR/$bin.tmp.$$" "$INSTALL_DIR/$bin"
done

say "installed simllm and simllm-traffic to $INSTALL_DIR"
"$INSTALL_DIR/simllm" --version >&2 || true
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) say "add $INSTALL_DIR to your PATH, e.g. export PATH=\"$INSTALL_DIR:\$PATH\"" ;;
esac
say "example configs: https://github.com/$REPO/tree/main/examples (also inside the archive)"
