# Bot Types

Bot types define request archetypes that shape the mix of requests SimLLM processes.

## Overview

Bots are entirely user-defined request archetypes. Each bot models a different type of
user or application calling your LLM. There are no hard-coded bot "types" in SimLLM — the
`name` and `prompt_set` are arbitrary strings you choose. Common patterns include:

- **Helpdesk**: Quick Q&A, short responses
- **Tool user**: Function calling, structured JSON
- **Summarizer**: Long inputs and outputs
- **Safety edge**: Refusal-prone edge cases

!!! warning "Bot weights must sum to 1.0"
    SimLLM validates that the `weight` of all bots sums to `1.0` (within ±0.01) at startup.
    Weights are **not** auto-normalized; a config whose weights do not sum to 1.0 fails to load.

## Configuration

```yaml
bots:
  - name: helpdesk
    weight: 0.5              # 50% of requests
    prompt_set: helpdesk     # Required: prompt-set identifier

  - name: summarizer
    weight: 0.3              # 30% of requests
    prompt_set: long_context
    turns:
      dist: negbin
      mean: 3
      dispersion: 0.8
    output_len_tokens:
      dist: negbin
      mean: 500
      dispersion: 0.3

  - name: tool_user
    weight: 0.2              # 20% of requests
    prompt_set: tool_calls
    tool_call_rate: 0.8
    structured_output_rate: 0.6
```

## Bot Properties

### `name`

Identifier for the bot type. Used in metrics and logging.

```yaml
- name: support_chat
```

### `weight`

Selection probability. The weights of all bots **must sum to 1.0** (validated within ±0.01
at startup) and must each be in the range `0.0`–`1.0`. They are not normalized for you.

```yaml
bots:
  - name: helpdesk
    weight: 0.5    # 50%
  - name: summarizer
    weight: 0.3    # 30%
  - name: tool_user
    weight: 0.2    # 20%
```

### `prompt_set`

**Required.** Prompt-set identifier used to classify the request and select prompts. The value
is a free-form string (e.g. `helpdesk`, `tool_calls`, `long_context`, `safety_edge`).

```yaml
- name: code_assistant
  prompt_set: coding
```

### `turns`

Multi-turn conversation distribution.

```yaml
- name: conversational
  turns:
    dist: negbin
    mean: 5              # Average 5 turns per conversation
    dispersion: 0.6
```

### `output_len_tokens`

Override profile's default output length.

```yaml
- name: summarizer
  output_len_tokens:
    dist: negbin
    mean: 800           # Longer outputs
    dispersion: 0.25
```

### `tool_call_rate`

Probability of including tool/function calls.

```yaml
- name: tool_user
  tool_call_rate: 0.8   # 80% of requests include tool calls
```

### `structured_output_rate`

Probability of requesting structured (JSON) output.

```yaml
- name: data_extractor
  structured_output_rate: 0.9   # 90% request JSON output
```

### `refusal_bias`

Multiplier applied to the profile's `quality.refusal.base_prob` for this bot. Defaults to
`1.0` (no change) when omitted; has no effect unless the matched profile defines a refusal
probability.

```yaml
- name: safety_edge
  prompt_set: safety_edge
  refusal_bias: 5.0     # 5x the profile's base refusal probability
```

## Common Archetype Patterns

SimLLM ships no predefined bot types — these are examples of how teams typically configure
bots. Adapt `name` and `prompt_set` to your own prompt corpus.

| Pattern | Description | Typical Config |
|---------|-------------|----------------|
| `helpdesk` | Customer support, quick answers | Short outputs, few turns |
| `tool_user` | API calls, function execution | High `tool_call_rate` |
| `summarizer` | Long-form summarization | Long `output_len_tokens` |
| `safety_edge` | Edge cases for content policy | High `refusal_bias` |

## Example Configurations

(Weights in each example sum to 1.0, and every bot sets the required `prompt_set`.)

### Support Chat Mix

```yaml
bots:
  - name: quick_question
    weight: 0.6
    prompt_set: helpdesk
    output_len_tokens:
      dist: negbin
      mean: 50
      dispersion: 0.5

  - name: detailed_help
    weight: 0.3
    prompt_set: helpdesk
    output_len_tokens:
      dist: negbin
      mean: 200
      dispersion: 0.4
    turns:
      dist: negbin
      mean: 3
      dispersion: 0.6

  - name: escalation
    weight: 0.1
    prompt_set: safety_edge
    refusal_bias: 2.0
```

### Developer Tools Mix

```yaml
bots:
  - name: code_completion
    weight: 0.5
    prompt_set: coding
    output_len_tokens:
      dist: negbin
      mean: 100
      dispersion: 0.5

  - name: code_review
    weight: 0.25
    prompt_set: coding
    output_len_tokens:
      dist: negbin
      mean: 400
      dispersion: 0.3

  - name: api_integration
    weight: 0.25
    prompt_set: tool_calls
    tool_call_rate: 0.9
    structured_output_rate: 0.8
```

### Enterprise Analytics

```yaml
bots:
  - name: report_generation
    weight: 0.4
    prompt_set: long_context
    output_len_tokens:
      dist: negbin
      mean: 1000
      dispersion: 0.25

  - name: data_extraction
    weight: 0.35
    prompt_set: tool_calls
    structured_output_rate: 0.95
    output_len_tokens:
      dist: negbin
      mean: 200
      dispersion: 0.4

  - name: q_and_a
    weight: 0.25
    prompt_set: helpdesk
    turns:
      dist: negbin
      mean: 4
      dispersion: 0.5
```

## Selection Algorithm

1. Build cumulative weight thresholds from the (sum-to-1.0) bot weights
2. Draw a random number in `[0, 1)` from the seeded RNG
3. Select the first bot whose cumulative threshold exceeds the draw
4. Apply bot-specific overrides (`output_len_tokens`, `refusal_bias`, etc.)

```
Request arrives
     │
     ▼
┌─────────────────┐
│ Random Selection│ ← Based on weights
└────────┬────────┘
         │
         ▼
┌─────────────────┐
│ Apply Overrides │ ← output_len, refusal_bias, etc.
└────────┬────────┘
         │
         ▼
  Process Request
```

## Metrics

Bot selection is tracked in metrics:

```
simllm_requests_total{profile="gpt-4o", bot_type="helpdesk"}
simllm_requests_total{profile="gpt-4o", bot_type="analyst"}
```

This helps analyze request mix and performance by bot type.
