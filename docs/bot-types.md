# Bot types

Bot types describe request archetypes that drive prompt mix and behavior. They let you simulate different user populations and stress different gateway features without changing load tests.

## What a bot type controls

- prompt set and sampling weights
- system message and guardrails
- likelihood of tool calls
- expected output length
- multi-turn behavior and conversation length

## Example bot types

- helpdesk: short, high-frequency questions
- analyst: longer reasoning and structured summaries
- tool_user: function calls and JSON outputs
- retriever: large context windows and citations
- safety_edge: prompts near policy boundaries
- summarizer: long context, long outputs
- conversational: multi-turn chat with memory reuse

## Configuration example

```yaml
bots:
  - name: helpdesk
    weight: 0.35
    prompt_set: helpdesk
    turns:
      dist: negbin
      mean: 2
    output_len_tokens:
      dist: negbin
      mean: 120

  - name: tool_user
    weight: 0.25
    prompt_set: tool_calls
    tool_call_rate: 0.6
    structured_output_rate: 0.5

  - name: summarizer
    weight: 0.20
    prompt_set: long_context
    output_len_tokens:
      dist: negbin
      mean: 600

  - name: safety_edge
    weight: 0.20
    prompt_set: safety_edge
    refusal_bias: 1.5
```

## Using bot types

- Assign weights to match production traffic mixes
- Use separate runs for regression vs chaos behavior
- Keep bot types stable across CI runs for comparability
