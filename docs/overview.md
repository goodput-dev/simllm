# Overview

SimLLM is a synthetic upstream LLM provider designed for gateways. It behaves like real providers under load so you can test latency, streaming, failure, and cost behavior without spending on tokens.

## Goals

- Gateway-first integration via base_url substitution
- Maximum realism for streaming latency and token cadence
- Accurate failure and quality degradation patterns under load
- Single static binary for Docker and Kubernetes
- Deterministic runs for CI and repeatable performance analysis

## Non-goals

- Replacing load generators like k6 or Locust
- Providing a new scripting language for traffic generation
- Competing with real providers on performance

## Primary users

- Gateway operators validating routing and retry policies
- Infra teams testing queueing and rate limiting
- QA teams simulating cost regression scenarios

## Design principles

- Protocol compatibility first (OpenAI-style APIs)
- Separation of concerns (load generation stays external)
- Profile-driven behavior (no hard-coded provider quirks)
- Observability as a first-class output

## What realism means here

- Time to first token and inter-token latency are modeled as distributions
- Output length depends on prompt mix and bot type
- Errors and refusals drift with load and queue depth
- Streaming can abort mid-response
- Structured output can fail at realistic rates
- Costs reflect token accounting and retry amplification
