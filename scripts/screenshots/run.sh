#!/usr/bin/env bash
# Regenerate every README capture in docs/assets/.
# Needs: release binaries (cargo build --release --bins), curl, script(1), tmux,
# python3 and a headless Chromium (see termshot.py). Uses port 19081 by default;
# override with SIMLLM_SHOT_PORT.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ -x target/release/simllm ] && [ -x target/release/simllm-traffic ] || cargo build --release --bins
bash scripts/screenshots/hero.sh
bash scripts/screenshots/tui.sh
bash scripts/screenshots/metrics.sh
