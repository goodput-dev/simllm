"""OpenAI SDK's AzureOpenAI client against simllm's Azure deployment routes."""

import openai
import pytest
from openai import AzureOpenAI


@pytest.fixture(scope="module")
def client(base_url):
    return AzureOpenAI(azure_endpoint=base_url, api_key="azure-key", api_version="2024-10-21", max_retries=0)


def test_chat_and_filters(client):
    r = client.chat.completions.create(model="gpt-4o-mini", messages=[{"role": "user", "content": "Hi"}])
    assert r.choices[0].message.content and r.model == "gpt-4o-mini"
    raw = r.model_dump()
    assert raw["prompt_filter_results"][0]["content_filter_results"]["hate"]["filtered"] is False
    chunks = list(client.chat.completions.create(model="gpt-4o-mini", messages=[{"role": "user", "content": "Hi"}],
                                                 stream=True))
    assert chunks[0].choices == []
    assert "".join(c.choices[0].delta.content or "" for c in chunks if c.choices)


def test_embeddings_and_completions(client):
    assert len(client.embeddings.create(model="text-embedding-3-small", input="x").data[0].embedding) == 1536
    assert client.completions.create(model="gpt-35-turbo-instruct", prompt="Hi", max_tokens=3).choices[0].text


def test_errors(client):
    with pytest.raises(openai.RateLimitError) as e:
        client.chat.completions.create(model="always-429", messages=[{"role": "user", "content": "x"}])
    assert e.value.body["code"] == "429"


def test_missing_api_version_is_404(base_url):
    import httpx
    r = httpx.post(base_url + "/openai/deployments/gpt-4o-mini/chat/completions",
                   json={"messages": [{"role": "user", "content": "x"}]}, headers={"api-key": "k"})
    assert r.status_code == 404 and r.json()["error"]["code"] == "404"
