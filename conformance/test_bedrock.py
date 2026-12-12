"""boto3 bedrock-runtime against simllm: Converse, ConverseStream, InvokeModel
and InvokeModelWithResponseStream (AWS event-stream framing, SigV4 accepted)."""

import json

import boto3
import pytest
from botocore.config import Config

MODEL = "anthropic.claude-3-5-sonnet-20241022-v2:0"
TOOLS = {"tools": [{"toolSpec": {"name": "get_weather", "inputSchema": {"json": {
    "type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}}]}


@pytest.fixture(scope="module")
def client(base_url):
    return boto3.client(
        "bedrock-runtime", endpoint_url=base_url, region_name="us-east-1",
        aws_access_key_id="AKIDEXAMPLE", aws_secret_access_key="secret",
        config=Config(retries={"max_attempts": 1}),
    )


def msg(text):
    return [{"role": "user", "content": [{"text": text}]}]


def test_converse(client):
    r = client.converse(modelId=MODEL, messages=msg("Hello"), system=[{"text": "be brief"}],
                        inferenceConfig={"maxTokens": 200})
    assert r["output"]["message"]["content"][0]["text"]
    assert r["stopReason"] == "end_turn"
    u = r["usage"]
    assert u["totalTokens"] == u["inputTokens"] + u["outputTokens"] and r["metrics"]["latencyMs"] >= 0
    r = client.converse(modelId=MODEL, messages=msg("Hi"), inferenceConfig={"maxTokens": 3})
    assert r["stopReason"] == "max_tokens" and r["usage"]["outputTokens"] == 3


def test_converse_tool_use(client):
    r = client.converse(modelId=MODEL, messages=msg("weather in Paris?"), toolConfig=TOOLS)
    assert r["stopReason"] == "tool_use"
    tu = r["output"]["message"]["content"][0]["toolUse"]
    assert tu["name"] == "get_weather" and tu["input"] == {"city": "example city"}
    follow = client.converse(modelId=MODEL, toolConfig=TOOLS, messages=msg("weather in Paris?") + [
        r["output"]["message"],
        {"role": "user", "content": [{"toolResult": {"toolUseId": tu["toolUseId"], "content": [{"json": {"t": 18}}]}}]},
    ])
    assert follow["stopReason"] == "end_turn"


def test_converse_stream(client):
    r = client.converse_stream(modelId=MODEL, messages=msg("Hi"))
    events = list(r["stream"])
    kinds = [next(iter(e)) for e in events]
    assert kinds[0] == "messageStart" and kinds[-2:] == ["messageStop", "metadata"]
    text = "".join(e["contentBlockDelta"]["delta"].get("text", "") for e in events if "contentBlockDelta" in e)
    assert text and events[-1]["metadata"]["usage"]["outputTokens"] > 0


def test_converse_stream_tool_use(client):
    events = list(client.converse_stream(modelId=MODEL, messages=msg("weather?"), toolConfig=TOOLS)["stream"])
    start = [e["contentBlockStart"] for e in events if "contentBlockStart" in e][0]
    assert start["start"]["toolUse"]["name"] == "get_weather"
    args = "".join(e["contentBlockDelta"]["delta"]["toolUse"]["input"] for e in events
                   if "contentBlockDelta" in e and "toolUse" in e["contentBlockDelta"]["delta"])
    assert json.loads(args) == {"city": "example city"}
    assert [e for e in events if "messageStop" in e][0]["messageStop"]["stopReason"] == "tool_use"


def test_invoke_anthropic_body(client):
    body = {"anthropic_version": "bedrock-2023-05-31", "max_tokens": 50, "messages": [{"role": "user", "content": "Hi"}]}
    r = client.invoke_model(modelId=MODEL, body=json.dumps(body))
    out = json.loads(r["body"].read())
    assert out["type"] == "message" and out["content"][0]["text"]
    s = client.invoke_model_with_response_stream(modelId=MODEL, body=json.dumps(body))
    chunks = [json.loads(e["chunk"]["bytes"]) for e in s["body"]]
    assert chunks[0]["type"] == "message_start" and chunks[-1]["type"] == "message_stop"
    assert "amazon-bedrock-invocationMetrics" in chunks[-1]


def test_invoke_embeddings_and_llama(client):
    r = json.loads(client.invoke_model(modelId="amazon.titan-embed-text-v2:0",
                                       body=json.dumps({"inputText": "hello", "dimensions": 256}))["body"].read())
    assert len(r["embedding"]) == 256 and r["inputTextTokenCount"] == 1
    r = json.loads(client.invoke_model(modelId="meta.llama3-8b-instruct-v1:0",
                                       body=json.dumps({"prompt": "Hello", "max_gen_len": 5}))["body"].read())
    assert r["generation_token_count"] == 5 and r["stop_reason"] == "length"


def test_errors(client):
    with pytest.raises(client.exceptions.ThrottlingException):
        client.converse(modelId="always-429", messages=msg("x"))
    with pytest.raises(client.exceptions.ValidationException):
        client.converse(modelId=MODEL, messages=[])
    with pytest.raises(client.exceptions.ServiceUnavailableException):
        client.meta.events.register_first("before-sign.bedrock-runtime.Converse", _fault_503)
        try:
            client.converse(modelId=MODEL, messages=msg("x"))
        finally:
            client.meta.events.unregister("before-sign.bedrock-runtime.Converse", _fault_503)


def _fault_503(request, **kwargs):
    request.headers["x-simllm-fault"] = "503"


def test_stream_abort_raises(client):
    from botocore.exceptions import EventStreamError
    with pytest.raises(EventStreamError):
        list(client.converse_stream(modelId="aborts", messages=msg("x"))["stream"])
