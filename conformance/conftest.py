"""Start one simllm server for the whole SDK conformance session.

SIMLLM_BIN points at the binary (default: target/debug/simllm, built by CI).
"""

import os
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent


def _free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


@pytest.fixture(scope="session")
def base_url():
    binary = os.environ.get("SIMLLM_BIN", str(ROOT / "target" / "debug" / "simllm"))
    port = _free_port()
    storage = tempfile.mkdtemp(prefix="simllm-conformance-")
    env = dict(os.environ)
    fixtures = Path(__file__).parent / "fixtures.yaml"
    config = Path(__file__).parent / "simllm.yaml"
    proc = subprocess.Popen(
        [binary, "serve", "--config", str(config), "--listen", f"127.0.0.1:{port}", "--storage", storage],
        env={**env, "SIMLLM_FIXTURES": str(fixtures)},
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    url = f"http://127.0.0.1:{port}"
    for _ in range(100):
        try:
            urllib.request.urlopen(url + "/health", timeout=0.5)
            break
        except Exception:
            time.sleep(0.1)
    else:
        proc.kill()
        raise RuntimeError("simllm did not start")
    yield url
    proc.terminate()
    proc.wait(timeout=10)
