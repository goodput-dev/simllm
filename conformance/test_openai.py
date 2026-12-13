"""OpenAI Python SDK against simllm: every OpenAI endpoint simllm serves."""

import base64
import io
import json
import struct
import time

import openai
import pytest
from openai import OpenAI

WEATHER_TOOL = {
    "type": "function",
    "function": {
        "name": "get_weather",
        "description": "Weather for a city",
        "parameters": {
            "type": "object",
            "properties": {"city": {"type": "string"}, "unit": {"type": "string", "enum": ["c", "f"]}},
            "required": ["city", "unit"],
        },
    },
}


@pytest.fixture(scope="module")
def client(base_url):
    return OpenAI(base_url=base_url + "/v1", api_key="sk-test", max_retries=0)


def test_models_list_and_retrieve(client):
    ids = [m.id for m in client.models.list()]
    assert "fast" in ids and "gpt-4o-mini" in ids
    assert client.models.retrieve("gpt-4o-mini").id == "gpt-4o-mini"
    with pytest.raises(openai.NotFoundError):
        client.models.retrieve("no-such-model")


def test_chat_basic_usage_and_determinism(client):
    kw = dict(model="gpt-4o-mini", messages=[{"role": "user", "content": "Hello"}], seed=7)
    a = client.chat.completions.create(**kw)
    b = client.chat.completions.create(**kw)
    assert a.choices[0].message.content == b.choices[0].message.content
    assert a.object == "chat.completion" and a.model == "gpt-4o-mini"
    assert a.choices[0].finish_reason == "stop"
    u = a.usage
    assert u.total_tokens == u.prompt_tokens + u.completion_tokens
    assert u.prompt_tokens_details.cached_tokens >= 0
    assert u.completion_tokens_details.reasoning_tokens == 0


def test_chat_max_tokens_length(client):
    r = client.chat.completions.create(
        model="gpt-4o-mini", messages=[{"role": "user", "content": "Hi"}], max_completion_tokens=4
    )
    assert r.choices[0].finish_reason == "length"
    assert r.usage.completion_tokens == 4


def test_chat_n_choices(client):
    r = client.chat.completions.create(model="gpt-4o-mini", messages=[{"role": "user", "content": "Hi"}], n=3)
    assert [c.index for c in r.choices] == [0, 1, 2]


def test_chat_stream_with_usage(client):
    stream = client.chat.completions.create(
        model="gpt-4o-mini",
        messages=[{"role": "user", "content": "Hi"}],
        stream=True,
        stream_options={"include_usage": True},
    )
    chunks = list(stream)
    text = "".join(c.choices[0].delta.content or "" for c in chunks if c.choices)
    assert text
    finishes = [c.choices[0].finish_reason for c in chunks if c.choices and c.choices[0].finish_reason]
    assert finishes == ["stop"]
    assert chunks[-1].choices == [] and chunks[-1].usage.completion_tokens > 0


def test_chat_stream_helper_accumulates(client):
    with client.chat.completions.stream(
        model="gpt-4o-mini", messages=[{"role": "user", "content": "Hi"}], tools=[WEATHER_TOOL]
    ) as stream:
        final = stream.get_final_completion()
    call = final.choices[0].message.tool_calls[0]
    assert call.function.name == "get_weather"
    assert json.loads(call.function.arguments) == {"city": "example city", "unit": "c"}


def test_tool_call_non_streaming_and_follow_up(client):
    msgs = [{"role": "user", "content": "What is the weather in Paris?"}]
    r = client.chat.completions.create(model="gpt-4o-mini", messages=msgs, tools=[WEATHER_TOOL])
    choice = r.choices[0]
    assert choice.finish_reason == "tool_calls"
    call = choice.message.tool_calls[0]
    assert call.type == "function" and call.id.startswith("call_")
    args = json.loads(call.function.arguments)
    assert set(args) == {"city", "unit"}
    # After the tool result, the model answers in text.
    msgs += [choice.message.model_dump(exclude_none=True),
             {"role": "tool", "tool_call_id": call.id, "content": "18C, sunny"}]
    r2 = client.chat.completions.create(model="gpt-4o-mini", messages=msgs, tools=[WEATHER_TOOL])
    assert r2.choices[0].finish_reason == "stop" and r2.choices[0].message.content


def test_tool_choice_none_and_named(client):
    r = client.chat.completions.create(
        model="gpt-4o-mini", messages=[{"role": "user", "content": "x"}], tools=[WEATHER_TOOL], tool_choice="none"
    )
    assert r.choices[0].message.tool_calls is None
    r = client.chat.completions.create(
        model="gpt-4o-mini",
        messages=[{"role": "user", "content": "x"}],
        tools=[WEATHER_TOOL],
        tool_choice={"type": "function", "function": {"name": "get_weather"}},
    )
    assert r.choices[0].message.tool_calls[0].function.name == "get_weather"


def test_parallel_tool_calls_when_both_mentioned(client):
    other = json.loads(json.dumps(WEATHER_TOOL))
    other["function"]["name"] = "get_time"
    stream = client.chat.completions.create(
        model="gpt-4o-mini",
        messages=[{"role": "user", "content": "call get_weather and get_time"}],
        tools=[WEATHER_TOOL, other],
        stream=True,
    )
    names = {}
    for c in stream:
        for tc in (c.choices[0].delta.tool_calls or []) if c.choices else []:
            if tc.function and tc.function.name:
                names[tc.index] = tc.function.name
    assert names == {0: "get_weather", 1: "get_time"}


def test_structured_output_json_schema(client):
    schema = {"type": "object", "properties": {"name": {"type": "string"}, "age": {"type": "integer"}},
              "required": ["name", "age"], "additionalProperties": False}
    r = client.chat.completions.create(
        model="gpt-4o-mini",
        messages=[{"role": "user", "content": "person"}],
        response_format={"type": "json_schema", "json_schema": {"name": "p", "schema": schema, "strict": True}},
    )
    data = json.loads(r.choices[0].message.content)
    assert isinstance(data["name"], str) and isinstance(data["age"], int)


def test_chat_logprobs(client):
    r = client.chat.completions.create(
        model="gpt-4o-mini", messages=[{"role": "user", "content": "Hi"}], logprobs=True, top_logprobs=3,
        max_completion_tokens=5,
    )
    lp = r.choices[0].logprobs.content
    assert len(lp) == 5
    assert "".join(t.token for t in lp) == r.choices[0].message.content
    assert all(t.logprob < 0 and len(t.top_logprobs) == 3 for t in lp)


def test_reasoning_tokens(client):
    r = client.chat.completions.create(
        model="o4-mini", messages=[{"role": "user", "content": "think"}], reasoning_effort="high"
    )
    d = r.usage.completion_tokens_details
    assert d.reasoning_tokens == 40
    assert r.usage.completion_tokens > d.reasoning_tokens


def test_cached_tokens_on_repeated_prefix(client):
    system = {"role": "system", "content": "You are a helpful assistant. " * 50}
    kw = dict(model="gpt-4o-mini", messages=[system, {"role": "user", "content": "first question"}])
    client.chat.completions.create(**kw)
    r = client.chat.completions.create(model="gpt-4o-mini", messages=[system, {"role": "user", "content": "second"}])
    assert r.usage.prompt_tokens_details.cached_tokens > 200


def test_legacy_completion_echo_logprobs(client):
    prompt = "The quick brown fox"
    r = client.completions.create(model="gpt-35-turbo-instruct", prompt=prompt, echo=True, logprobs=2, max_tokens=4)
    c = r.choices[0]
    assert c.text.startswith(prompt)
    assert c.logprobs.token_logprobs[0] is None
    assert len(c.logprobs.tokens) == r.usage.prompt_tokens + 4
    # Scoring the generated text again with max_tokens=0 gives identical logprobs.
    rescored = client.completions.create(
        model="gpt-35-turbo-instruct", prompt=c.text, echo=True, logprobs=2, max_tokens=0
    ).choices[0]
    assert rescored.text == c.text
    assert rescored.logprobs.token_logprobs == c.logprobs.token_logprobs
    assert rescored.logprobs.text_offset == c.logprobs.text_offset


def test_legacy_completion_stream(client):
    chunks = list(client.completions.create(model="fast", prompt="Once", max_tokens=5, stream=True))
    assert "".join(c.choices[0].text for c in chunks) and chunks[-1].choices[0].finish_reason == "length"


def test_embeddings_float_base64_dimensions(client):
    r = client.embeddings.create(model="text-embedding-3-small", input=["cat sat", "cat sat", "tax law"])
    v = [d.embedding for d in r.data]
    assert len(v[0]) == 1536 and v[0] == v[1] and v[0] != v[2]
    assert r.usage.prompt_tokens > 0
    r = client.embeddings.create(model="text-embedding-3-small", input="hello", dimensions=64)
    assert len(r.data[0].embedding) == 64
    raw = client.embeddings.with_raw_response.create(
        model="text-embedding-3-small", input="hello", dimensions=8, encoding_format="base64"
    )
    b64 = json.loads(raw.text)["data"][0]["embedding"]
    floats = struct.unpack("<8f", base64.b64decode(b64))
    assert abs(sum(f * f for f in floats) - 1.0) < 1e-3


def test_responses_basic_stream_and_chain(client):
    r = client.responses.create(model="gpt-4o-mini", input="Hello", instructions="Be brief")
    assert r.status == "completed" and r.output_text
    assert r.usage.total_tokens == r.usage.input_tokens + r.usage.output_tokens
    assert client.responses.retrieve(r.id).id == r.id
    r2 = client.responses.create(model="gpt-4o-mini", input="And then?", previous_response_id=r.id)
    assert r2.usage.input_tokens > r.usage.input_tokens
    with client.responses.stream(model="gpt-4o-mini", input="Hi") as stream:
        types = [e.type for e in stream]
        final = stream.get_final_response()
    assert types[0] == "response.created" and types[-1] == "response.completed"
    assert "response.output_text.delta" in types and final.output_text
    client.responses.delete(r.id)
    with pytest.raises(openai.NotFoundError):
        client.responses.retrieve(r.id)


def test_responses_function_call(client):
    tool = {"type": "function", "name": "get_weather", "parameters": WEATHER_TOOL["function"]["parameters"]}
    r = client.responses.create(model="gpt-4o-mini", input="weather?", tools=[tool])
    calls = [o for o in r.output if o.type == "function_call"]
    assert calls and calls[0].name == "get_weather"
    events = list(client.responses.create(model="gpt-4o-mini", input="weather?", tools=[tool], stream=True))
    done = [e for e in events if e.type == "response.function_call_arguments.done"]
    assert json.loads(done[0].arguments)["city"] == "example city"


def test_responses_reasoning_and_incomplete(client):
    r = client.responses.create(model="o4-mini", input="x", reasoning={"effort": "low", "summary": "auto"})
    assert r.usage.output_tokens_details.reasoning_tokens == 40
    assert r.output[0].type == "reasoning"
    r = client.responses.create(model="gpt-4o-mini", input="x", max_output_tokens=3)
    assert r.status == "incomplete" and r.incomplete_details.reason == "max_output_tokens"


def test_images(client):
    r = client.images.generate(model="dall-e-3", prompt="a red fox", size="64x32", response_format="b64_json")
    png = base64.b64decode(r.data[0].b64_json)
    assert png[:8] == b"\x89PNG\r\n\x1a\n"
    assert struct.unpack(">II", png[16:24]) == (64, 32)
    r = client.images.generate(model="dall-e-3", prompt="a red fox", size="64x64")
    import urllib.request
    assert urllib.request.urlopen(r.data[0].url).read()[:4] == b"\x89PNG"
    r = client.images.edit(model="dall-e-2", image=("in.png", png, "image/png"), prompt="add a hat", size="16x16",
                           response_format="b64_json")
    assert base64.b64decode(r.data[0].b64_json)[:4] == b"\x89PNG"


def test_audio_speech_and_transcription(client):
    wav = client.audio.speech.create(model="tts-1", voice="alloy", input="hello there world", response_format="wav")
    data = wav.read()
    assert data[:4] == b"RIFF" and data[8:12] == b"WAVE"
    mp3 = client.audio.speech.create(model="tts-1", voice="alloy", input="hello").read()
    assert mp3[:2] == b"\xff\xfb"
    t = client.audio.transcriptions.create(model="whisper-1", file=("a.wav", data, "audio/wav"))
    assert t.text
    again = client.audio.transcriptions.create(model="whisper-1", file=("a.wav", data, "audio/wav"))
    assert again.text == t.text
    v = client.audio.transcriptions.create(model="whisper-1", file=("a.wav", data, "audio/wav"),
                                           response_format="verbose_json")
    assert v.duration > 0 and v.segments
    srt = client.audio.transcriptions.create(model="whisper-1", file=("a.wav", data, "audio/wav"),
                                             response_format="srt")
    assert "-->" in srt
    tr = client.audio.translations.create(model="whisper-1", file=("a.wav", data, "audio/wav"))
    assert tr.text


def test_moderations(client):
    r = client.moderations.create(model="omni-moderation-latest", input=["I will kill it", "hello"])
    assert r.results[0].flagged and r.results[0].categories.violence
    assert not r.results[1].flagged


def test_files_and_batches(client):
    lines = [
        {"custom_id": f"r{i}", "method": "POST", "url": "/v1/chat/completions",
         "body": {"model": "gpt-4o-mini", "messages": [{"role": "user", "content": f"q{i}"}]}}
        for i in range(3)
    ]
    jsonl = "\n".join(json.dumps(l) for l in lines).encode()
    f = client.files.create(file=("in.jsonl", io.BytesIO(jsonl)), purpose="batch")
    assert f.purpose == "batch" and f.bytes == len(jsonl)
    assert client.files.content(f.id).read() == jsonl
    b = client.batches.create(input_file_id=f.id, endpoint="/v1/chat/completions", completion_window="24h")
    for _ in range(100):
        b = client.batches.retrieve(b.id)
        if b.status == "completed":
            break
        time.sleep(0.05)
    assert b.status == "completed" and b.request_counts.completed == 3
    out = [json.loads(l) for l in client.files.content(b.output_file_id).text.splitlines()]
    assert sorted(o["custom_id"] for o in out) == ["r0", "r1", "r2"]
    assert all(o["response"]["status_code"] == 200 for o in out)
    assert any(x.id == b.id for x in client.batches.list())
    assert client.files.delete(f.id).deleted


def test_errors_and_headers(client):
    with pytest.raises(openai.RateLimitError) as e:
        client.chat.completions.create(model="always-429", messages=[{"role": "user", "content": "x"}])
    assert e.value.response.headers["retry-after"] == "1"
    assert e.value.body["code"] == "rate_limit_exceeded"
    with pytest.raises(openai.BadRequestError) as e:
        client.chat.completions.create(model="gpt-4o-mini", messages=[])
    assert e.value.body["param"] == "messages"
    with pytest.raises(openai.BadRequestError) as e:
        client.chat.completions.create(model="limited", messages=[{"role": "user", "content": "x " * 80}])
    assert e.value.code == "context_length_exceeded"
    raw = client.chat.completions.with_raw_response.create(model="gpt-4o-mini", messages=[{"role": "user", "content": "x"}])
    assert int(raw.headers["x-ratelimit-limit-requests"]) > 0 and raw.headers["x-request-id"]
    for status, exc in [(401, openai.AuthenticationError), (500, openai.InternalServerError),
                        (503, openai.InternalServerError)]:
        with pytest.raises(exc):
            client.chat.completions.create(model="gpt-4o-mini", messages=[{"role": "user", "content": "x"}],
                                           extra_headers={"x-simllm-fault": str(status)})


def test_enforced_rate_limit(client):
    seen = []
    for _ in range(4):
        try:
            client.chat.completions.create(model="limited", messages=[{"role": "user", "content": "x"}])
            seen.append(200)
        except openai.RateLimitError:
            seen.append(429)
    assert 429 in seen


def test_stream_abort(client):
    chunks = list(client.chat.completions.create(
        model="aborts", messages=[{"role": "user", "content": "x"}], stream=True))
    assert not any(c.choices and c.choices[0].finish_reason for c in chunks)


def test_fixtures(client):
    r = client.chat.completions.create(model="gpt-4o-mini",
                                       messages=[{"role": "user", "content": "fixture: capital of France?"}])
    assert r.choices[0].message.content == "The capital of France is Paris."
    a = client.chat.completions.create(model="fast", messages=[{"role": "user", "content": "fixture: script"}])
    b = client.chat.completions.create(model="fast", messages=[{"role": "user", "content": "fixture: script"}])
    assert (a.choices[0].message.content, b.choices[0].message.content) == ("first", "second")
    tool = {"type": "function", "function": {"name": "lookup", "parameters": {"type": "object"}}}
    r = client.chat.completions.create(model="fast", messages=[{"role": "user", "content": "fixture: forced tool"}],
                                       tools=[tool])
    assert json.loads(r.choices[0].message.tool_calls[0].function.arguments) == {"query": "simllm"}
    with pytest.raises(openai.APIStatusError) as e:
        client.chat.completions.create(model="fast", messages=[{"role": "user", "content": "fixture: overloaded"}])
    assert e.value.status_code == 529 and "scripted overload" in str(e.value)
