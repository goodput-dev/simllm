"""Cohere Python SDK against simllm: Chat v2 (and v1), Embed, Rerank."""

import json

import cohere
import pytest

TOOL = {"type": "function", "function": {"name": "get_weather", "parameters": {
    "type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}


@pytest.fixture(scope="module")
def v2(base_url):
    return cohere.ClientV2(api_key="test", base_url=base_url)


def test_chat(v2):
    r = v2.chat(model="command-r-plus", messages=[{"role": "user", "content": "Hello"}])
    assert r.finish_reason == "COMPLETE" and r.message.content[0].text
    assert r.usage.billed_units.output_tokens > 0
    r = v2.chat(model="command-r-plus", messages=[{"role": "user", "content": "Hi"}], max_tokens=3)
    assert r.finish_reason == "MAX_TOKENS" and r.usage.billed_units.output_tokens == 3


def test_chat_stream(v2):
    events = list(v2.chat_stream(model="command-r-plus", messages=[{"role": "user", "content": "Hi"}]))
    kinds = [e.type for e in events]
    assert kinds[0] == "message-start" and kinds[-1] == "message-end"
    text = "".join(e.delta.message.content.text for e in events if e.type == "content-delta")
    assert text and events[-1].delta.finish_reason == "COMPLETE"


def test_tool_calls(v2):
    r = v2.chat(model="command-r-plus", messages=[{"role": "user", "content": "weather?"}], tools=[TOOL])
    assert r.finish_reason == "TOOL_CALL"
    tc = r.message.tool_calls[0]
    assert tc.function.name == "get_weather" and json.loads(tc.function.arguments) == {"city": "example city"}
    events = list(v2.chat_stream(model="command-r-plus", messages=[{"role": "user", "content": "weather?"}], tools=[TOOL]))
    assert "tool-call-start" in [e.type for e in events]


def test_embed_and_rerank(v2):
    r = v2.embed(model="embed-english-v3.0", texts=["cat", "dog"], input_type="search_document",
                 embedding_types=["float", "int8"])
    assert len(r.embeddings.float_) == 2 and len(r.embeddings.int8[0]) == 1024
    r = v2.rerank(model="rerank-v3.5", query="cat food", documents=["dog toys", "food for a cat", "tax law"], top_n=2)
    assert [x.index for x in r.results] == [1, 0] or r.results[0].index == 1
    assert r.results[0].relevance_score >= r.results[1].relevance_score


def test_errors(v2):
    with pytest.raises(cohere.errors.TooManyRequestsError):
        v2.chat(model="always-429", messages=[{"role": "user", "content": "x"}])
    with pytest.raises(cohere.errors.BadRequestError):
        v2.chat(model="command-r-plus", messages=[])
