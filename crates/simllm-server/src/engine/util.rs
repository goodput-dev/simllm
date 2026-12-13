//! Small deterministic helpers shared by every endpoint: a stable hash, the
//! tokenizer used for all token counts, and id/time helpers.

/// 64-bit FNV-1a. Stable across platforms and Rust versions (unlike
/// `DefaultHasher`), so seeds and synthetic values never change between builds.
#[derive(Clone, Copy)]
pub struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv {
    pub fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    pub fn write(&mut self, bytes: &[u8]) -> &mut Self {
        for b in bytes {
            self.0 ^= *b as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self
    }
    pub fn str(&mut self, s: &str) -> &mut Self {
        self.write(s.as_bytes()).write(&[0xff])
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.write(&v.to_le_bytes())
    }
    pub fn finish(&self) -> u64 {
        // Final avalanche (splitmix64) so nearby inputs give unrelated outputs.
        let mut z = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

pub fn hash_str(s: &str) -> u64 {
    Fnv::new().str(s).finish()
}

/// Uniform float in [0, 1) from a hash.
pub fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Split text into tokens. Every token keeps its leading whitespace, so the
/// tokens concatenate back to the exact input. A run of letters/digits is one
/// token per 8 characters; every other visible character is its own token.
/// This is the only tokenizer simllm uses: prompt counts, output budgets,
/// logprobs and `echo` all agree with each other.
pub fn tokenize(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < bytes.len() {
        let start = bytes[i].0;
        while i < bytes.len() && bytes[i].1.is_whitespace() {
            i += 1;
        }
        if i < bytes.len() {
            if bytes[i].1.is_alphanumeric() {
                let mut n = 0;
                while i < bytes.len() && bytes[i].1.is_alphanumeric() && n < 8 {
                    i += 1;
                    n += 1;
                }
            } else {
                i += 1;
            }
        }
        let end = if i < bytes.len() {
            bytes[i].0
        } else {
            text.len()
        };
        out.push(&text[start..end]);
    }
    out
}

pub fn count_tokens(text: &str) -> u32 {
    tokenize(text).len() as u32
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A random-looking id with a provider prefix (`chatcmpl-`, `msg_`, ...).
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}{}", uuid::Uuid::new_v4().simple())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_round_trips_and_splits() {
        let t = "Hello, world.  Internationalization rocks\n";
        let toks = tokenize(t);
        assert_eq!(toks.concat(), t);
        assert_eq!(
            toks,
            vec![
                "Hello",
                ",",
                " world",
                ".",
                "  Internat",
                "ionaliza",
                "tion",
                " rocks",
                "\n"
            ]
        );
        assert_eq!(count_tokens(""), 0);
    }

    #[test]
    fn hash_is_stable() {
        assert_eq!(hash_str("simllm"), hash_str("simllm"));
        assert_ne!(hash_str("a"), hash_str("b"));
    }
}
