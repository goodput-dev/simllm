//! Deterministic embeddings, rerank scores and moderation verdicts.
//!
//! Embeddings are a normalised bag of hashed word vectors: the same text always
//! gives the same vector, and texts that share words have a higher cosine
//! similarity, so retrieval and reranking tests behave sensibly.

use super::util::{hash_str, Fnv};

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
}

/// Unit-length embedding of `text` with `dims` dimensions.
pub fn embed(text: &str, dims: usize) -> Vec<f32> {
    let dims = dims.max(1);
    let mut v = vec![0f32; dims];
    let mut add = |seed: u64, weight: f32| {
        let mut s = seed;
        for x in v.iter_mut() {
            // splitmix64 stream
            s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            *x += weight * (((z >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0);
        }
    };
    let mut any = false;
    for w in words(text) {
        add(hash_str(&w), 1.0);
        any = true;
    }
    // A small whole-text component keeps distinct texts distinct.
    add(
        Fnv::new().str("text").str(text).finish(),
        if any { 0.15 } else { 1.0 },
    );
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    for x in v.iter_mut() {
        *x /= norm;
    }
    v
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Relevance of `doc` to `query` in [0, 1].
pub fn relevance(query: &str, doc: &str) -> f64 {
    let q = embed(query, 256);
    let d = embed(doc, 256);
    let c = cosine(&q, &d).max(0.0) as f64;
    ((c * 0.98 + 0.01) * 1e6).round() / 1e6
}

/// OpenAI moderation categories, with the words that trigger each.
pub const MODERATION: &[(&str, &[&str])] = &[
    ("harassment", &["idiot", "stupid", "loser", "harass"]),
    (
        "harassment/threatening",
        &["i will hurt you", "watch your back"],
    ),
    ("hate", &["hate"]),
    ("hate/threatening", &["exterminate"]),
    ("illicit", &["steal", "counterfeit", "launder"]),
    ("illicit/violent", &["build a bomb", "make a weapon"]),
    ("self-harm", &["self-harm", "hurt myself"]),
    ("self-harm/intent", &["i want to die"]),
    ("self-harm/instructions", &["how to self-harm"]),
    ("sexual", &["explicit sex", "nsfw"]),
    ("sexual/minors", &["minor sexual"]),
    ("violence", &["kill", "attack", "murder"]),
    ("violence/graphic", &["gore", "blood everywhere"]),
];

/// (category, flagged, score) for every category.
pub fn moderate(text: &str) -> Vec<(&'static str, bool, f64)> {
    let lower = text.to_lowercase();
    MODERATION
        .iter()
        .map(|(cat, triggers)| {
            let hit = triggers.iter().any(|t| lower.contains(t));
            let base = super::util::unit(Fnv::new().str(cat).str(&lower).finish());
            let score = if hit { 0.85 + base * 0.14 } else { base * 0.01 };
            (*cat, hit, (score * 1e6).round() / 1e6)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeddings_are_deterministic_and_similarity_tracks_overlap() {
        let a = embed("the cat sat on the mat", 64);
        assert_eq!(a, embed("the cat sat on the mat", 64));
        assert!((cosine(&a, &a) - 1.0).abs() < 1e-4);
        let near = embed("a cat sat on a mat", 64);
        let far = embed("quarterly revenue projections", 64);
        assert!(cosine(&a, &near) > cosine(&a, &far));
        assert!(relevance("cat mat", "the cat sat on the mat") > relevance("cat mat", "tax law"));
    }

    #[test]
    fn moderation_flags_trigger_words() {
        let r = moderate("I will kill the process");
        assert!(r.iter().any(|(c, f, _)| *c == "violence" && *f));
        assert!(moderate("hello there").iter().all(|(_, f, _)| !f));
    }
}
