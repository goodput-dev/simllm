# Fixtures: scripted responses

By default simllm writes synthetic text. When a test needs a specific answer, such as a tool call, a refusal, an exact sentence or an error on the third try, give simllm a fixtures file. A fixture pairs a request matcher with a canned response.

```bash
simllm serve --config simllm.yaml --fixtures fixtures.yaml   # or SIMLLM_FIXTURES, or server.fixtures
```

```yaml
fixtures:
  - match: { contains: "capital of France" }
    response: { content: "The capital of France is Paris." }

  - match: { contains: "weather", model: "gpt-4o*", has_tool: get_weather }
    response:
      tool_calls: [{ name: get_weather, arguments: { city: Paris } }]

  - match: { provider: anthropic, contains: "retry me" }
    responses:              # served in order; the last one repeats
      - error: { status: 529 }
      - error: { status: 529 }
      - content: "Third time lucky."
```

The list can also sit at the top level of the file, without the `fixtures:` key. An empty file, or `fixtures: []`, loads no fixtures.

Fixtures apply to every text-generation endpoint and dialect: OpenAI chat, completions and responses, Anthropic messages, Gemini, Bedrock, Cohere, Azure and Ollama. Each dialect renders the canned answer in its own format, with its own streaming events. The latency profile still paces the answer, and usage is counted from the canned text.

## Matchers

All the fields you give must match. The first matching fixture in file order wins.

| Field | Matches |
|---|---|
| `model` | The requested model name; `*` is a wildcard |
| `provider` | The dialect: `openai`, `azure`, `anthropic`, `gemini`, `bedrock`, `cohere`, `ollama` |
| `operation` | `chat`, `text_completion`, `generate_content`, ... |
| `contains` | Case-insensitive substring of the last user message |
| `regex` | Regular expression on the last user message |
| `prompt` | The last user message, exactly |
| `system_contains` | Case-insensitive substring of the system prompt |
| `has_tool` | The request offers a tool with this name |

## Responses

| Field | Meaning |
|---|---|
| `content` | The assistant text |
| `tool_calls` | A list of `{ name, arguments }`; `arguments` is any JSON value |
| `reasoning` | Reasoning or thinking text, where the dialect supports it |
| `refusal` | A refusal, in the dialect's refusal shape |
| `finish_reason` | `stop`, `length` or `tool_calls`; derived from the content when omitted |
| `error` | `{ status, message }`: answer with that HTTP error, in the dialect's error format |

`response` is a single answer. `responses` is a script: each matching request takes the next entry, and the last entry repeats.

The conformance suite's [`conformance/fixtures.yaml`](https://github.com/goodput-dev/simllm/blob/main/conformance/fixtures.yaml) is a working example.
