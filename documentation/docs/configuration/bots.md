# Bot Types

Bot types define request archetypes that shape the mix of requests SimLLM processes.

## Overview

Bots represent different types of users or applications calling your LLM:

- **Helpdesk**: Quick Q&A, short responses
- **Analyst**: Long reasoning, structured outputs
- **Tool User**: Function calling, structured JSON
- **Summarizer**: Long inputs and outputs

## Configuration

```yaml
bots:
  - name: helpdesk
    weight: 0.5              # 50% of requests
    prompt_set: helpdesk     # Optional prompt category

  - name: analyst
    weight: 0.3              # 30% of requests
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

Selection probability. Weights are normalized across all bots.

```yaml
bots:
  - name: helpdesk
    weight: 0.5    # 50%
  - name: analyst
    weight: 0.3    # 30%
  - name: tool_user
    weight: 0.2    # 20%
```

!!! note "Weight Normalization"
    Weights don't need to sum to 1. SimLLM normalizes them automatically.

### `prompt_set`

Optional category for request classification.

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

Multiplier for profile's refusal probability.

```yaml
- name: safety_edge
  refusal_bias: 5.0     # 5x more likely to refuse
```

## Built-in Bot Archetypes

| Bot Type | Description | Typical Config |
|----------|-------------|----------------|
| `helpdesk` | Customer support, quick answers | Short outputs, fast TTFT |
| `analyst` | Data analysis, reasoning | Long outputs, structured |
| `tool_user` | API calls, function execution | High tool_call_rate |
| `retriever` | RAG, document search | Large context, citations |
| `summarizer` | Long-form summarization | Long inputs and outputs |
| `safety_edge` | Edge cases for content policy | High refusal_bias |
| `conversational` | Multi-turn chat | High turn count |

## Example Configurations

### Support Chat Mix

```yaml
bots:
  - name: quick_question
    weight: 0.6
    output_len_tokens:
      dist: negbin
      mean: 50
      dispersion: 0.5

  - name: detailed_help
    weight: 0.3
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
    refusal_bias: 2.0
```

### Developer Tools Mix

```yaml
bots:
  - name: code_completion
    weight: 0.5
    output_len_tokens:
      dist: negbin
      mean: 100
      dispersion: 0.5

  - name: code_review
    weight: 0.25
    output_len_tokens:
      dist: negbin
      mean: 400
      dispersion: 0.3

  - name: api_integration
    weight: 0.25
    tool_call_rate: 0.9
    structured_output_rate: 0.8
```

### Enterprise Analytics

```yaml
bots:
  - name: report_generation
    weight: 0.4
    output_len_tokens:
      dist: negbin
      mean: 1000
      dispersion: 0.25

  - name: data_extraction
    weight: 0.35
    structured_output_rate: 0.95
    output_len_tokens:
      dist: negbin
      mean: 200
      dispersion: 0.4

  - name: q_and_a
    weight: 0.25
    turns:
      dist: negbin
      mean: 4
      dispersion: 0.5
```

## Selection Algorithm

1. Normalize all weights to probabilities
2. Generate random number based on seed
3. Select bot based on cumulative probability
4. Apply bot-specific overrides to profile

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
