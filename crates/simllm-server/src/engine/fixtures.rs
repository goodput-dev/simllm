//! Scripted responses: a YAML file of request matchers and canned answers.
//!
//! ```yaml
//! fixtures:
//!   - match: { contains: "weather", model: "gpt-4o*" }
//!     response:
//!       tool_calls: [{ name: get_weather, arguments: { city: Paris } }]
//!   - match: { provider: anthropic }
//!     responses:              # served in order; the last one repeats
//!       - content: "First answer."
//!       - error: { status: 529 }
//! ```

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use rand_chacha::ChaCha8Rng;
use serde::Deserialize;
use serde_json::Value;

use super::util::{tokenize, Fnv};
use super::{ChoicePlan, Finish, GenSpec, ToolCallPlan};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    fixtures: Vec<FixtureDef>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Matcher {
    /// Exact model name, or a glob with `*`.
    pub model: Option<String>,
    /// openai, azure, anthropic, gemini, bedrock, cohere, ollama.
    pub provider: Option<String>,
    /// Operation: chat, text_completion, generate_content, ...
    pub operation: Option<String>,
    /// Substring of the last user message (case-insensitive).
    pub contains: Option<String>,
    /// Regex on the last user message.
    pub regex: Option<String>,
    /// The last user message, exactly.
    pub prompt: Option<String>,
    /// Substring of the system prompt (case-insensitive).
    pub system_contains: Option<String>,
    /// Only when the request offers this tool.
    pub has_tool: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FixtureError {
    pub status: u16,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FixtureToolCall {
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FixtureResponse {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Vec<FixtureToolCall>,
    #[serde(default)]
    pub reasoning: Option<String>,
    /// stop | length | tool_calls (defaults from the content).
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub refusal: Option<String>,
    #[serde(default)]
    pub error: Option<FixtureError>,
}

#[derive(Debug, Deserialize)]
struct FixtureDef {
    #[serde(default, rename = "match")]
    matcher: Matcher,
    #[serde(default)]
    response: Option<FixtureResponse>,
    #[serde(default)]
    responses: Vec<FixtureResponse>,
}

pub struct Fixture {
    matcher: Matcher,
    regex: Option<regex::Regex>,
    responses: Vec<FixtureResponse>,
    served: AtomicUsize,
}

#[derive(Default)]
pub struct Fixtures {
    list: Vec<Fixture>,
}

impl Fixtures {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> anyhow::Result<Self> {
        // Two layouts are accepted: a `fixtures:` key holding the list (the
        // documented form) and a bare top-level list. Pick the layout from the
        // document's shape and report that layout's own error, so a typo inside
        // a `fixtures:` file isn't reported as "expected a sequence".
        let shape: serde_yaml::Value = serde_yaml::from_str(text)?;
        let defs: Vec<FixtureDef> = match shape {
            serde_yaml::Value::Null => Vec::new(),
            serde_yaml::Value::Sequence(_) => serde_yaml::from_str(text)?,
            serde_yaml::Value::Mapping(ref m) => {
                if !m.contains_key("fixtures") {
                    anyhow::bail!(
                        "expected a `fixtures:` key holding a list of fixtures, or a top-level list"
                    );
                }
                serde_yaml::from_str::<File>(text)?.fixtures
            }
            _ => anyhow::bail!(
                "expected a `fixtures:` key holding a list of fixtures, or a top-level list"
            ),
        };
        let file = File { fixtures: defs };
        let mut list = Vec::new();
        for (i, d) in file.fixtures.into_iter().enumerate() {
            let mut responses = d.responses;
            if let Some(r) = d.response {
                responses.insert(0, r);
            }
            if responses.is_empty() {
                anyhow::bail!("fixture {i} has no response");
            }
            let regex = match &d.matcher.regex {
                Some(r) => Some(regex::Regex::new(r)?),
                None => None,
            };
            list.push(Fixture {
                matcher: d.matcher,
                regex,
                responses,
                served: AtomicUsize::new(0),
            });
        }
        Ok(Self { list })
    }

    /// Append fixtures (recordings are loaded after the scripted file).
    pub fn extend(&mut self, other: Fixtures) {
        self.list.extend(other.list);
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The response for the first matching fixture, advancing its script.
    pub fn find(&self, spec: &GenSpec, _state: &AppState) -> Option<FixtureResponse> {
        let fx = self.list.iter().find(|f| f.matches(spec))?;
        let i = fx.served.fetch_add(1, Ordering::Relaxed);
        Some(fx.responses[i.min(fx.responses.len() - 1)].clone())
    }
}

fn glob(pattern: &str, s: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == s,
        Some((pre, post)) => {
            s.len() >= pre.len() + post.len()
                && s.starts_with(pre)
                && glob_rest(post, &s[pre.len()..])
        }
    }
}

fn glob_rest(pattern: &str, s: &str) -> bool {
    if !pattern.contains('*') {
        return s.ends_with(pattern);
    }
    let (pre, post) = pattern.split_once('*').unwrap();
    (0..=s.len()).any(|i| {
        s.is_char_boundary(i) && s[i..].starts_with(pre) && glob_rest(post, &s[i + pre.len()..])
    })
}

impl Fixture {
    fn matches(&self, spec: &GenSpec) -> bool {
        let m = &self.matcher;
        let user = spec.last_user_text();
        if let Some(p) = &m.model {
            if !glob(p, &spec.model) {
                return false;
            }
        }
        if let Some(p) = &m.provider {
            let name = format!("{:?}", spec.dialect).to_lowercase();
            if !p.eq_ignore_ascii_case(&name) && p != spec.dialect.provider() {
                return false;
            }
        }
        if let Some(op) = &m.operation {
            if op != spec.op {
                return false;
            }
        }
        if let Some(c) = &m.contains {
            if !user.to_lowercase().contains(&c.to_lowercase()) {
                return false;
            }
        }
        if let Some(r) = &self.regex {
            if !r.is_match(user) {
                return false;
            }
        }
        if let Some(p) = &m.prompt {
            if p.trim() != user.trim() {
                return false;
            }
        }
        if let Some(c) = &m.system_contains {
            let sys = spec
                .messages
                .iter()
                .filter(|m| m.role == "system" || m.role == "developer")
                .map(|m| m.text.to_lowercase())
                .collect::<String>();
            if !sys.contains(&c.to_lowercase()) {
                return false;
            }
        }
        if let Some(t) = &m.has_tool {
            if !spec.tools.iter().any(|x| &x.name == t) {
                return false;
            }
        }
        true
    }
}

impl FixtureResponse {
    pub fn error_status(&self) -> Option<&FixtureError> {
        self.error.as_ref()
    }

    pub fn plan(&self, spec: &GenSpec, _rng: &mut ChaCha8Rng) -> ChoicePlan {
        let mut text: Vec<String> = self
            .content
            .as_deref()
            .map(|c| tokenize(c).into_iter().map(String::from).collect())
            .unwrap_or_default();
        let mut finish = if self.tool_calls.is_empty() {
            Finish::Stop
        } else {
            Finish::ToolCalls
        };
        if let Some(max) = spec.max_tokens {
            if text.len() > max as usize {
                text.truncate(max as usize);
                finish = Finish::Length;
            }
        }
        match self.finish_reason.as_deref() {
            Some("length") | Some("max_tokens") => finish = Finish::Length,
            Some("tool_calls") | Some("tool_use") => finish = Finish::ToolCalls,
            Some("stop") | Some("end_turn") => finish = Finish::Stop,
            _ => {}
        }
        let tool_calls = self
            .tool_calls
            .iter()
            .enumerate()
            .map(|(i, t)| ToolCallPlan {
                id: format!(
                    "call_{:016x}",
                    Fnv::new()
                        .str(&t.name)
                        .u64(i as u64)
                        .str(spec.last_user_text())
                        .finish()
                ),
                name: t.name.clone(),
                arguments: match &t.arguments {
                    Value::String(s) => s.clone(),
                    Value::Null => "{}".to_string(),
                    v => v.to_string(),
                },
            })
            .collect();
        ChoicePlan {
            reasoning: self
                .reasoning
                .as_deref()
                .map(|r| tokenize(r).into_iter().map(String::from).collect())
                .unwrap_or_default(),
            text,
            logprobs: None,
            tool_calls,
            finish,
            stop_sequence: None,
            refusal: self.refusal.clone(),
            abort_after: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob("gpt-4o*", "gpt-4o-mini"));
        assert!(glob("*mini", "gpt-4o-mini"));
        assert!(glob("gpt*mini", "gpt-4o-mini"));
        assert!(!glob("gpt-4o", "gpt-4o-mini"));
    }

    #[test]
    fn parses_both_layouts() {
        let a = Fixtures::parse(
            "fixtures:\n  - match: {contains: hi}\n    response: {content: hello}\n",
        )
        .unwrap();
        assert_eq!(a.len(), 1);
        let b = Fixtures::parse(
            "- response: {content: hello}\n- responses: [{content: a}, {content: b}]\n",
        )
        .unwrap();
        assert_eq!(b.len(), 2);
    }

    /// The first ```yaml block of a markdown file.
    fn yaml_block(md: &str) -> &str {
        let start = md.find("```yaml\n").expect("no yaml block") + "```yaml\n".len();
        let len = md[start..].find("```").expect("unterminated yaml block");
        &md[start..start + len]
    }

    #[test]
    fn documented_examples_load() {
        for (name, md) in [
            (
                "docs/fixtures.md",
                include_str!("../../../../docs/fixtures.md"),
            ),
            (
                "documentation/docs/guides/fixtures.md",
                include_str!("../../../../documentation/docs/guides/fixtures.md"),
            ),
        ] {
            let f = Fixtures::parse(yaml_block(md))
                .unwrap_or_else(|e| panic!("{name} example does not load: {e}"));
            assert_eq!(f.len(), 3, "{name}");
        }
        let conformance = Fixtures::parse(include_str!("../../../../conformance/fixtures.yaml"))
            .expect("conformance/fixtures.yaml does not load");
        assert!(!conformance.is_empty());
    }

    #[test]
    fn empty_files_load() {
        assert!(Fixtures::parse("fixtures: []\n").unwrap().is_empty());
        assert!(Fixtures::parse("fixtures:\n").unwrap().is_empty());
        assert!(Fixtures::parse("").unwrap().is_empty());
        assert!(Fixtures::parse("# nothing yet\n").unwrap().is_empty());
    }

    #[test]
    fn wrapper_errors_name_the_real_problem() {
        // A bad entry inside `fixtures:` used to fall through to the bare-list
        // parser and come back as "expected a sequence".
        let err = Fixtures::parse(
            "fixtures:\n  - match: {contains: hi}\n    response: {error: {status: oops}}\n",
        )
        .err()
        .expect("bad status should fail")
        .to_string();
        assert!(!err.contains("expected a sequence"), "{err}");
        assert!(err.contains("status") || err.contains("u16"), "{err}");

        let err = Fixtures::parse("fixture:\n  - response: {content: hi}\n")
            .err()
            .expect("misspelt key should fail")
            .to_string();
        assert!(err.contains("`fixtures:`"), "{err}");
    }
}
