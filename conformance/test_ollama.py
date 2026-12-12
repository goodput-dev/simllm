"""ollama Python client against simllm's Ollama API."""

import ollama
import pytest


@pytest.fixture(scope="module")
def client(base_url):
    return ollama.Client(host=base_url)


def test_chat_and_stream(client):
    r = client.chat(model="llama3.2", messages=[{"role": "user", "content": "Hi"}], options={"num_predict": 4})
    assert r.message.content and r.done and r.done_reason == "length" and r.eval_count == 4
    parts = list(client.chat(model="llama3.2:latest", messages=[{"role": "user", "content": "Hi"}], stream=True))
    assert parts[-1].done and "".join(p.message.content for p in parts)


def test_tools(client):
    tool = {"type": "function", "function": {"name": "get_weather", "parameters": {
        "type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}
    r = client.chat(model="llama3.2", messages=[{"role": "user", "content": "weather?"}], tools=[tool], stream=False)
    assert r.message.tool_calls[0].function.arguments == {"city": "example city"}


def test_generate_embed_and_tags(client):
    r = client.generate(model="llama3.2", prompt="Once", options={"num_predict": 3})
    assert r.response and r.done
    e = client.embed(model="llama3.2", input=["a", "b"])
    assert len(e.embeddings) == 2
    assert any(m.model == "llama3.2:latest" for m in client.list().models)


def test_errors(client):
    with pytest.raises(ollama.ResponseError) as e:
        client.chat(model="always-429", messages=[{"role": "user", "content": "x"}])
    assert e.value.status_code == 429
