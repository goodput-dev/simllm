//! Deterministic token log-probabilities.
//!
//! The log-probability of a token is a pure function of the model, the tokens
//! before it and the token itself. So scoring a text with `echo` returns exactly
//! the logprobs that were reported when the same text was generated, which is
//! what teacher-scoring and on-policy distillation tests need.

use super::util::{unit, Fnv};

/// Filler tokens used as top-logprob alternatives.
const ALTERNATIVES: &[&str] = &[
    " the", " a", " and", " to", " of", " is", " in", " that", " it", " for", " on", " with",
    " as", " this", " be", " are", " was", " or", " by", ".", ",", " can", " will", " we",
];

#[derive(Debug, Clone, serde::Serialize)]
pub struct TokenLogprob {
    pub token: String,
    pub logprob: f64,
    /// Most likely tokens at this position, best first (includes `token` when it
    /// ranks in the top k).
    pub top: Vec<(String, f64)>,
}

/// Rolling context: start one per prompt, then `push` each token.
#[derive(Clone, Copy)]
pub struct LogprobContext {
    h: u64,
}

impl LogprobContext {
    pub fn new(model: &str, context: &str) -> Self {
        Self {
            h: Fnv::new().str("simllm-lp").str(model).str(context).finish(),
        }
    }

    /// Context for raw text completion, where the prompt tokens themselves are
    /// pushed (so `echo` and generation share one context).
    pub fn for_text(model: &str) -> Self {
        Self::new(model, "")
    }

    pub fn push(&mut self, token: &str) {
        self.h = Fnv::new().u64(self.h).str(token).finish();
    }

    /// Probability of `token` here, and the `k` most likely alternatives.
    pub fn score(&self, token: &str, k: usize) -> TokenLogprob {
        let hu = Fnv::new().u64(self.h).str(token).finish();
        // Skewed toward confident predictions: p in roughly [0.05, 1).
        let p = 1.0 - 0.95 * unit(hu).powi(3);
        let logprob = round(p.ln().min(-1e-6));
        let mut top: Vec<(String, f64)> = vec![(token.to_string(), logprob)];
        let rest = 1.0 - p;
        let mut share = 0.55;
        let mut j = 0u64;
        while top.len() < k.max(1) + 1 && j < 64 {
            let pick = Fnv::new().u64(self.h).u64(j).finish();
            let alt = ALTERNATIVES[(pick % ALTERNATIVES.len() as u64) as usize];
            j += 1;
            if top.iter().any(|(t, _)| t == alt) {
                continue;
            }
            let ap = (rest * share).max(1e-9);
            share *= 0.5;
            top.push((alt.to_string(), round(ap.ln())));
        }
        top.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        top.truncate(k);
        TokenLogprob {
            token: token.to_string(),
            logprob,
            top,
        }
    }

    /// Score `token`, then advance past it.
    pub fn next(&mut self, token: &str, k: usize) -> TokenLogprob {
        let lp = self.score(token, k);
        self.push(token);
        lp
    }
}

fn round(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_are_pure_and_valid() {
        let mut a = LogprobContext::for_text("m");
        let mut b = LogprobContext::for_text("m");
        for t in ["Hello", " world", "."] {
            let x = a.next(t, 3);
            let y = b.next(t, 3);
            assert_eq!(x.logprob, y.logprob);
            assert!(x.logprob < 0.0);
            assert_eq!(x.top.len(), 3);
            let total: f64 = x.top.iter().map(|(_, l)| l.exp()).sum();
            assert!(total <= 1.0 + 1e-6);
            assert!(x.top.windows(2).all(|w| w[0].1 >= w[1].1));
        }
        let other = LogprobContext::for_text("other").score("Hello", 0);
        assert_ne!(
            other.logprob,
            LogprobContext::for_text("m").score("Hello", 0).logprob
        );
    }
}
