# Fast-LiteLLM patched proxy server
# Run with: gunicorn fast_litellm_app:app --preload -w 4 -k uvicorn.workers.UvicornWorker -b 0.0.0.0:4000
#
# Config is loaded via LITELLM_CONFIG_FILE_PATH environment variable

import os
import asyncio

# Apply fast-litellm patches before importing litellm
import fast_litellm

from litellm.proxy.proxy_server import app, initialize

# Load config from environment variable
config_path = os.environ.get("LITELLM_CONFIG_FILE_PATH")
if config_path:
    asyncio.run(initialize(config=config_path))
