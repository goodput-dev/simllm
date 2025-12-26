# Getting Started

Get up and running with SimLLM in minutes.

## Overview

SimLLM is a synthetic LLM provider that simulates realistic model behavior for testing LLM gateways and infrastructure. This guide will help you:

1. **Install** SimLLM on your system
2. **Configure** a basic profile and bot mix
3. **Run** your first synthetic load test

## Prerequisites

- A gateway or application that makes OpenAI-compatible API calls
- (Optional) A load testing tool like k6, Locust, or JMeter

## Sections

| Guide | Description |
|-------|-------------|
| [Installation](installation.md) | Install via binary, Docker, or build from source |
| [Quick Start](quickstart.md) | Run SimLLM in 5 minutes |
| [First Configuration](first-config.md) | Create a custom configuration file |

## Quick Example

```bash
# Download and run
./simllm --config simllm.yaml

# Test with curl
curl http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4o",
    "messages": [{"role": "user", "content": "Hello"}],
    "stream": true
  }'
```
