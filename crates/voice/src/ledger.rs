//! The usage ledger and caps (VOICE-19, VOICE req. 81-82). The host stores one row per day in the
//! configured zone; this module holds the arithmetic and the cap rule, so both sides agree.

use std::time::Duration;

use crate::settings::{LivePrices, Prices};

/// One day's usage.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Day {
    /// `YYYY-MM-DD` in the configured zone.
    pub day: String,
    /// Billed speech seconds.
    pub speech_seconds: f64,
    /// Sessions started.
    pub sessions: u32,
    /// Estimated backend and summary spending in USD.
    pub spend_usd: f64,
}

impl Day {
    /// A stored row is sound only with finite, non-negative values. Anything else is corruption:
    /// voice stops and the row is never rewritten (VOICE req. 82).
    #[must_use]
    pub fn sound(&self) -> bool {
        self.speech_seconds.is_finite()
            && self.speech_seconds >= 0.0
            && self.spend_usd.is_finite()
            && self.spend_usd >= 0.0
    }
}

/// The three caps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caps {
    /// Speech per day.
    pub daily: Duration,
    /// Zero means off.
    pub total: Duration,
    /// Estimated spending per day in USD.
    pub spending_usd: f64,
}

/// Which cap is reached, if any. `total_seconds` is the sum over every stored day.
#[must_use]
pub fn reached(today: &Day, total_seconds: f64, caps: &Caps) -> Option<&'static str> {
    if today.speech_seconds >= caps.daily.as_secs_f64() {
        return Some("daily speech cap");
    }
    if !caps.total.is_zero() && total_seconds >= caps.total.as_secs_f64() {
        return Some("total speech cap");
    }
    if today.spend_usd >= caps.spending_usd {
        return Some("spending cap");
    }
    None
}

/// Token counts of one backend or summary response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Spend {
    /// All input tokens.
    pub input: u64,
    /// Input tokens read from the cache.
    pub cached: u64,
    /// Input tokens written to the cache.
    pub written: u64,
    /// Output tokens.
    pub output: u64,
}

/// Cached plus written tokens above the input count: the usage report is not trustworthy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidUsage;

impl Spend {
    /// Reads a Responses `usage` object; missing counts are zero.
    #[must_use]
    pub fn from_usage(usage: &serde_json::Value) -> Self {
        let n = |v: Option<&serde_json::Value>| v.and_then(serde_json::Value::as_u64).unwrap_or(0);
        let details = usage.get("input_tokens_details");
        Self {
            input: n(usage.get("input_tokens")),
            cached: n(details.and_then(|d| d.get("cached_tokens"))),
            written: n(details.and_then(|d| {
                d.get("cache_write_tokens")
                    .or_else(|| d.get("cache_creation_tokens"))
            })),
            output: n(usage.get("output_tokens")),
        }
    }

    /// USD: (uncached input x input + cached x cached + written x write + output x output) / 1e6.
    ///
    /// # Errors
    /// Cached plus written tokens exceed the input count.
    pub fn cost(&self, p: &Prices) -> Result<f64, InvalidUsage> {
        let reused = self.cached.checked_add(self.written).ok_or(InvalidUsage)?;
        if reused > self.input {
            return Err(InvalidUsage);
        }
        #[allow(clippy::cast_precision_loss)]
        let f = |n: u64| n as f64;
        Ok((f(self.input - reused) * p.input
            + f(self.cached) * p.cached_input
            + f(self.written) * p.cache_write
            + f(self.output) * p.output)
            / 1_000_000.0)
    }

    /// Reads a Gemini `generateContent` `usageMetadata` object; missing counts are zero. Thinking
    /// and tool-use prompt tokens are billed as output and input.
    #[must_use]
    pub fn from_gemini(usage: &serde_json::Value) -> Self {
        let n = |k: &str| {
            usage
                .get(k)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        Self {
            input: n("promptTokenCount").saturating_add(n("toolUsePromptTokenCount")),
            cached: n("cachedContentTokenCount"),
            written: 0,
            output: n("candidatesTokenCount").saturating_add(n("thoughtsTokenCount")),
        }
    }
}

/// What one Gemini Live `usageMetadata` report costs in USD. Gemini sends one report per model
/// turn and bills each in full, since every turn reads the session's whole context again, so the
/// reports add up rather than replace each other. Audio and the other modalities are priced apart;
/// tokens no modality row accounts for are priced as audio, the dearer kind.
#[must_use]
pub fn live_cost(usage: &serde_json::Value, p: &LivePrices) -> f64 {
    let n = |k: &str| {
        usage
            .get(k)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    };
    let (audio_in, text_in) = by_modality(n("promptTokenCount"), usage.get("promptTokensDetails"));
    let (audio_out, text_out) =
        by_modality(n("responseTokenCount"), usage.get("responseTokensDetails"));
    let text_in = text_in.saturating_add(n("toolUsePromptTokenCount"));
    let text_out = text_out.saturating_add(n("thoughtsTokenCount"));
    #[allow(clippy::cast_precision_loss)]
    let f = |n: u64| n as f64;
    (f(audio_in) * p.audio_input
        + f(text_in) * p.text_input
        + f(audio_out) * p.audio_output
        + f(text_out) * p.text_output)
        / 1_000_000.0
}

/// Splits a token count into audio and everything else by its `ModalityTokenCount` rows. A lone
/// row without a count holds the whole count; what no row accounts for counts as audio.
fn by_modality(total: u64, rows: Option<&serde_json::Value>) -> (u64, u64) {
    let rows = rows
        .and_then(serde_json::Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let (mut audio, mut other) = (0u64, 0u64);
    for row in rows {
        let count = match row.get("tokenCount").and_then(serde_json::Value::as_u64) {
            Some(c) => c,
            None if rows.len() == 1 => total,
            None => 0,
        };
        if row.get("modality").and_then(serde_json::Value::as_str) == Some("AUDIO") {
            audio = audio.saturating_add(count);
        } else {
            other = other.saturating_add(count);
        }
    }
    let unassigned = total.saturating_sub(audio.saturating_add(other));
    (audio.saturating_add(unassigned), other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spending_formula_and_invalid_usage() {
        let p = Prices {
            input: 1.0,
            cached_input: 0.1,
            cache_write: 1.25,
            output: 4.0,
        };
        let s = Spend {
            input: 1_000_000,
            cached: 200_000,
            written: 100_000,
            output: 500_000,
        };
        let c = s.cost(&p).unwrap();
        assert!((c - (0.7 + 0.02 + 0.125 + 2.0)).abs() < 1e-9);
        let bad = Spend {
            input: 10,
            cached: 8,
            written: 3,
            output: 0,
        };
        assert_eq!(bad.cost(&p), Err(InvalidUsage));
        let u = serde_json::json!({"input_tokens": 10, "input_tokens_details": {"cached_tokens": 4},
            "output_tokens": 7});
        assert_eq!(
            Spend::from_usage(&u),
            Spend {
                input: 10,
                cached: 4,
                written: 0,
                output: 7
            }
        );
    }

    #[test]
    fn gemini_usage_is_priced_by_modality() {
        let p = LivePrices {
            text_input: 1.0,
            audio_input: 3.0,
            text_output: 4.0,
            audio_output: 12.0,
        };
        let u = serde_json::json!({
            "promptTokenCount": 1_000_000,
            "promptTokensDetails": [{"modality": "AUDIO", "tokenCount": 600_000},
                {"modality": "TEXT", "tokenCount": 400_000}],
            "responseTokenCount": 100_000,
            "responseTokensDetails": [{"modality": "AUDIO"}],
            "toolUsePromptTokenCount": 50_000,
            "thoughtsTokenCount": 10_000,
        });
        // 0.6 M audio in, 0.45 M text in, 0.1 M audio out (the lone row), 0.01 M thinking.
        let c = live_cost(&u, &p);
        assert!((c - (1.8 + 0.45 + 1.2 + 0.04)).abs() < 1e-9, "{c}");
        // No breakdown: everything is priced as audio.
        let bare = serde_json::json!({"promptTokenCount": 1_000_000, "responseTokenCount": 0});
        assert!((live_cost(&bare, &p) - 3.0).abs() < 1e-9);
        assert!(live_cost(&serde_json::json!({}), &p).abs() < 1e-12);
        let s = serde_json::json!({"promptTokenCount": 100, "cachedContentTokenCount": 20,
            "candidatesTokenCount": 30, "thoughtsTokenCount": 5});
        assert_eq!(
            Spend::from_gemini(&s),
            Spend {
                input: 100,
                cached: 20,
                written: 0,
                output: 35
            }
        );
    }

    #[test]
    fn caps() {
        let caps = Caps {
            daily: Duration::from_mins(30),
            total: Duration::ZERO,
            spending_usd: 3.0,
        };
        let mut d = Day::default();
        assert_eq!(reached(&d, 1e9, &caps), None);
        d.spend_usd = 3.0;
        assert_eq!(reached(&d, 0.0, &caps), Some("spending cap"));
        d.speech_seconds = 1800.0;
        assert_eq!(reached(&d, 0.0, &caps), Some("daily speech cap"));
        let caps = Caps {
            total: Duration::from_mins(10),
            ..caps
        };
        assert_eq!(
            reached(&Day::default(), 600.0, &caps),
            Some("total speech cap")
        );
        assert!(
            !Day {
                spend_usd: f64::NAN,
                ..Day::default()
            }
            .sound()
        );
    }
}
