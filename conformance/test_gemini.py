"""google-genai SDK against simllm's Gemini API and Vertex AI routes."""

import pytest
from google import genai
from google.genai import errors, types

WEATHER = types.FunctionDeclaration(
    name="get_weather",
    description="Weather for a city",
    parameters_json_schema={"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
)


@pytest.fixture(scope="module")
def client(base_url):
    return genai.Client(api_key="test-key", http_options=types.HttpOptions(base_url=base_url))


@pytest.fixture(scope="module")
def vertex(base_url):
    return genai.Client(vertexai=True, project="p", location="us-central1",
                        credentials=_Anon(), http_options=types.HttpOptions(base_url=base_url))


class _Anon:
    """Minimal google-auth style credentials that never refresh."""

    token = "test-token"
    valid = True
    expired = False
    quota_project_id = None

    def refresh(self, request):
        pass

    def before_request(self, request, method, url, headers):
        headers["authorization"] = "Bearer test-token"

    def apply(self, headers, token=None):
        headers["authorization"] = "Bearer test-token"


def test_generate_content(client):
    r = client.models.generate_content(model="gemini-2.5-flash", contents="Hello")
    assert r.text
    assert r.candidates[0].finish_reason == types.FinishReason.STOP
    u = r.usage_metadata
    assert u.total_token_count == u.prompt_token_count + u.candidates_token_count


def test_max_tokens_system_and_candidates(client):
    r = client.models.generate_content(
        model="gemini-2.5-flash", contents="Hi",
        config=types.GenerateContentConfig(max_output_tokens=4, system_instruction="be brief", candidate_count=2, seed=3),
    )
    assert r.candidates[0].finish_reason == types.FinishReason.MAX_TOKENS
    assert len(r.candidates) == 2 and r.usage_metadata.candidates_token_count == 8


def test_stream(client):
    chunks = list(client.models.generate_content_stream(model="gemini-2.5-flash", contents="Hi"))
    text = "".join(c.text or "" for c in chunks)
    assert text and chunks[-1].candidates[0].finish_reason == types.FinishReason.STOP
    assert chunks[-1].usage_metadata.candidates_token_count > 0


def test_function_calling(client):
    cfg = types.GenerateContentConfig(
        tools=[types.Tool(function_declarations=[WEATHER])],
        automatic_function_calling=types.AutomaticFunctionCallingConfig(disable=True),
    )
    r = client.models.generate_content(model="gemini-2.5-flash", contents="weather in Paris?", config=cfg)
    call = r.function_calls[0]
    assert call.name == "get_weather" and call.args == {"city": "example city"}
    follow = client.models.generate_content(
        model="gemini-2.5-flash", config=cfg,
        contents=[
            types.Content(role="user", parts=[types.Part(text="weather in Paris?")]),
            r.candidates[0].content,
            types.Content(role="user", parts=[types.Part.from_function_response(name="get_weather", response={"t": 18})]),
        ],
    )
    assert follow.text and not follow.function_calls
    chunks = list(client.models.generate_content_stream(model="gemini-2.5-flash", contents="weather?", config=cfg))
    assert any(c.function_calls for c in chunks)


def test_json_schema_and_thinking(client):
    r = client.models.generate_content(
        model="gemini-2.5-flash", contents="person",
        config=types.GenerateContentConfig(
            response_mime_type="application/json",
            response_json_schema={"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]},
        ),
    )
    assert r.parsed == {"name": "example name"} or '"name"' in r.text
    r = client.models.generate_content(
        model="gemini-2.5-flash", contents="think",
        config=types.GenerateContentConfig(thinking_config=types.ThinkingConfig(thinking_budget=64, include_thoughts=True)),
    )
    assert r.usage_metadata.thoughts_token_count == 64
    assert r.candidates[0].content.parts[0].thought


def test_logprobs(client):
    r = client.models.generate_content(
        model="gemini-2.5-flash", contents="Hi",
        config=types.GenerateContentConfig(response_logprobs=True, logprobs=2, max_output_tokens=3),
    )
    res = r.candidates[0].logprobs_result
    assert len(res.chosen_candidates) == 3 and len(res.top_candidates[0].candidates) == 2


def test_count_tokens_and_embeddings(client):
    assert client.models.count_tokens(model="gemini-2.5-flash", contents="hello world").total_tokens > 0
    r = client.models.embed_content(model="gemini-embedding-001", contents=["cat", "dog"],
                                    config=types.EmbedContentConfig(output_dimensionality=32))
    assert len(r.embeddings) == 2 and len(r.embeddings[0].values) == 32


def test_models_list(client):
    names = [m.name for m in client.models.list()]
    assert "models/gemini-2.5-flash" in names


def test_errors(client):
    with pytest.raises(errors.ClientError) as e:
        client.models.generate_content(model="always-429", contents="x")
    assert e.value.code == 429 and e.value.status == "RESOURCE_EXHAUSTED"
    with pytest.raises(errors.ServerError) as e:
        client.models.generate_content(model="gemini-2.5-flash", contents="x",
                                       config=types.GenerateContentConfig(http_options=types.HttpOptions(headers={"x-simllm-fault": "503"})))
    assert e.value.code == 503 and e.value.status == "UNAVAILABLE"


def test_vertex_generate_and_stream(vertex):
    r = vertex.models.generate_content(model="gemini-2.5-flash", contents="Hello")
    assert r.text
    assert "".join(c.text or "" for c in vertex.models.generate_content_stream(model="gemini-2.5-flash", contents="Hi"))
