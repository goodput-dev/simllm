"""OpenAI SDK against Google's OpenAI-compatible endpoints: the Gemini API
(`/v1beta/openai/`) and Vertex AI (`.../locations/{l}/endpoints/openapi`)."""

import pytest
from openai import OpenAI

VERTEX = "/v1/projects/my-project/locations/global/endpoints/openapi"
VERTEX_BETA = "/v1beta1/projects/my-project/locations/us-central1/endpoints/openapi"


@pytest.fixture(scope="module", params=["/v1beta/openai/", VERTEX, VERTEX_BETA])
def client(base_url, request):
    # Gemini takes the API key as a Bearer token; Vertex takes an OAuth access token the same way.
    return OpenAI(base_url=base_url + request.param, api_key="gemini-or-oauth-token", max_retries=0)


def test_chat(client):
    r = client.chat.completions.create(model="google/gemini-2.0-flash", max_tokens=8,
                                       messages=[{"role": "user", "content": "Hi"}])
    assert r.choices[0].message.content and r.model == "google/gemini-2.0-flash"
    assert r.usage.completion_tokens <= 8


def test_stream_with_usage(client):
    chunks = list(client.chat.completions.create(model="gemini-2.0-flash", stream=True,
                                                 stream_options={"include_usage": True},
                                                 messages=[{"role": "user", "content": "Hi"}]))
    assert "".join(c.choices[0].delta.content or "" for c in chunks if c.choices)
    assert chunks[-1].usage and chunks[-1].usage.total_tokens > 0


def test_tool_call(client):
    tools = [{"type": "function", "function": {"name": "get_weather", "parameters": {
        "type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]
    r = client.chat.completions.create(model="gemini-2.0-flash", tools=tools,
                                       tool_choice={"type": "function", "function": {"name": "get_weather"}},
                                       messages=[{"role": "user", "content": "Weather in Paris?"}])
    call = r.choices[0].message.tool_calls[0]
    assert call.function.name == "get_weather" and "city" in call.function.arguments


def test_embeddings_and_models(client):
    e = client.embeddings.create(model="gemini-embedding-001", input=["a", "b"], dimensions=64)
    assert len(e.data) == 2 and len(e.data[0].embedding) == 64
    assert any(m.id for m in client.models.list())
