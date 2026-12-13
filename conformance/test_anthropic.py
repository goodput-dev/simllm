"""Anthropic Python SDK against simllm's Messages API."""

import json

import anthropic
import pytest

TOOL = {
    "name": "get_weather",
    "description": "Weather for a city",
    "input_schema": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
}


@pytest.fixture(scope="module")
def client(base_url):
    return anthropic.Anthropic(base_url=base_url, api_key="sk-ant-test", max_retries=0)


def test_message_basic(client):
    m = client.messages.create(model="claude-sonnet-4-5", max_tokens=200,
                               messages=[{"role": "user", "content": "Hello"}])
    assert m.type == "message" and m.role == "assistant" and m.model == "claude-sonnet-4-5"
    assert m.content[0].type == "text" and m.content[0].text
    assert m.stop_reason == "end_turn"
    assert m.usage.input_tokens > 0 and m.usage.output_tokens > 0


def test_max_tokens_and_stop_sequence(client):
    m = client.messages.create(model="claude-sonnet-4-5", max_tokens=3, messages=[{"role": "user", "content": "x"}])
    assert m.stop_reason == "max_tokens" and m.usage.output_tokens == 3
    full = client.messages.create(model="fast", max_tokens=100, messages=[{"role": "user", "content": "y"}],
                                  metadata={"user_id": "u"})
    word = full.content[0].text.split()[3]
    m = client.messages.create(model="fast", max_tokens=100, messages=[{"role": "user", "content": "y"}],
                               stop_sequences=[word])
    assert m.stop_reason in ("stop_sequence", "end_turn")


def test_streaming_events_and_text_stream(client):
    with client.messages.stream(model="claude-sonnet-4-5", max_tokens=100,
                                messages=[{"role": "user", "content": "Hi"}]) as stream:
        text = "".join(stream.text_stream)
        final = stream.get_final_message()
    assert text == final.content[0].text and final.stop_reason == "end_turn"
    raw = list(client.messages.create(model="claude-sonnet-4-5", max_tokens=100, stream=True,
                                      messages=[{"role": "user", "content": "Hi"}]))
    kinds = [e.type for e in raw]
    assert kinds[0] == "message_start" and kinds[-1] == "message_stop"
    assert kinds[1:3] == ["content_block_start", "content_block_delta"] or "ping" not in kinds
    assert "message_delta" in kinds


def test_tool_use_round_trip(client):
    m = client.messages.create(model="claude-sonnet-4-5", max_tokens=300, tools=[TOOL],
                               messages=[{"role": "user", "content": "Weather in Paris?"}])
    assert m.stop_reason == "tool_use"
    block = [b for b in m.content if b.type == "tool_use"][0]
    assert block.name == "get_weather" and block.input == {"city": "example city"}
    assert block.id.startswith("toolu_")
    follow = client.messages.create(
        model="claude-sonnet-4-5", max_tokens=300, tools=[TOOL],
        messages=[{"role": "user", "content": "Weather in Paris?"},
                  {"role": "assistant", "content": [b.model_dump() for b in m.content]},
                  {"role": "user", "content": [{"type": "tool_result", "tool_use_id": block.id, "content": "sunny"}]}])
    assert follow.stop_reason == "end_turn" and follow.content[0].type == "text"


def test_tool_use_streaming(client):
    with client.messages.stream(model="claude-sonnet-4-5", max_tokens=300, tools=[TOOL],
                                tool_choice={"type": "tool", "name": "get_weather"},
                                messages=[{"role": "user", "content": "x"}]) as stream:
        events = [e.type for e in stream]
        final = stream.get_final_message()
    assert "input_json" in events
    tool = [b for b in final.content if b.type == "tool_use"][0]
    assert tool.input == {"city": "example city"} and final.stop_reason == "tool_use"


def test_extended_thinking(client):
    m = client.messages.create(model="claude-opus-4-1", max_tokens=2000,
                               thinking={"type": "enabled", "budget_tokens": 1024},
                               messages=[{"role": "user", "content": "think"}])
    assert m.content[0].type == "thinking" and m.content[0].thinking and m.content[0].signature
    with client.messages.stream(model="claude-opus-4-1", max_tokens=2000,
                                thinking={"type": "enabled", "budget_tokens": 1024},
                                messages=[{"role": "user", "content": "think"}]) as stream:
        kinds = {e.type for e in stream}
        final = stream.get_final_message()
    assert {"thinking", "signature"} <= kinds
    assert final.content[0].type == "thinking" and final.content[1].type == "text"


def test_prompt_caching(client):
    system = [{"type": "text", "text": "Long reference document. " * 80, "cache_control": {"type": "ephemeral"}}]
    first = client.messages.create(model="claude-sonnet-4-5", max_tokens=50, system=system,
                                   messages=[{"role": "user", "content": "q1"}])
    assert first.usage.cache_creation_input_tokens > 0 and first.usage.cache_read_input_tokens == 0
    second = client.messages.create(model="claude-sonnet-4-5", max_tokens=50, system=system,
                                    messages=[{"role": "user", "content": "q2"}])
    assert second.usage.cache_read_input_tokens == first.usage.cache_creation_input_tokens
    assert second.usage.input_tokens < first.usage.cache_creation_input_tokens


def test_count_tokens(client):
    r = client.messages.count_tokens(model="claude-sonnet-4-5", messages=[{"role": "user", "content": "hello world"}])
    assert r.input_tokens > 0


def test_models_list(client):
    ids = [m.id for m in client.models.list()]
    assert "claude-sonnet-4-5" in ids


def test_errors(client):
    with pytest.raises(anthropic.RateLimitError) as e:
        client.messages.create(model="always-429", max_tokens=10, messages=[{"role": "user", "content": "x"}])
    assert e.value.body["error"]["type"] == "rate_limit_error"
    with pytest.raises(anthropic.BadRequestError) as e:
        client.messages.create(model="claude-sonnet-4-5", max_tokens=10, messages=[])
    assert e.value.body["type"] == "error" and e.value.body["error"]["type"] == "invalid_request_error"
    with pytest.raises(anthropic.InternalServerError) as e:
        client.messages.create(model="claude-sonnet-4-5", max_tokens=10, messages=[{"role": "user", "content": "x"}],
                               extra_headers={"x-simllm-fault": "529"})
    assert e.value.status_code == 529 and e.value.body["error"]["type"] == "overloaded_error"
    with pytest.raises(anthropic.AuthenticationError) as e:
        client.messages.create(model="claude-sonnet-4-5", max_tokens=10, messages=[{"role": "user", "content": "x"}],
                               extra_headers={"x-simllm-fault": "401"})
    assert e.value.body["error"]["type"] == "authentication_error"
    raw = client.messages.with_raw_response.create(model="claude-sonnet-4-5", max_tokens=10,
                                                   messages=[{"role": "user", "content": "x"}])
    assert raw.headers["request-id"] and int(raw.headers["anthropic-ratelimit-requests-limit"]) > 0


def test_stream_abort_sends_error_event(client):
    with pytest.raises(anthropic.APIStatusError):
        for _ in client.messages.create(model="aborts", max_tokens=100, stream=True,
                                        messages=[{"role": "user", "content": "x"}]):
            pass


def test_fixture_tool_use(client):
    m = client.messages.create(model="claude-sonnet-4-5", max_tokens=100,
                               tools=[{"name": "lookup", "input_schema": {"type": "object"}}],
                               messages=[{"role": "user", "content": "fixture: forced tool"}])
    assert m.content[-1].input == {"query": "simllm"}
    assert json.dumps(m.content[-1].input)
