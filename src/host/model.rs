//! Selection and live readback for OMP models. The extension resolves selectors and separates the
//! literal catalog ID, any upstream pin and the requested effort. The host verifies readback before
//! accepting the selection. A startup mismatch or missing proof leaves the session fenced.

use serde_json::{Map, Value, json};

use super::dialogs::same_model;
use crate::config::Language;

/// The `model.resolve` answer this hub reads; the hello announces it as `model_resolution_version`.
pub(crate) const VERSION: u64 = 1;
const MISMATCH: &str = "model mismatch";
const UNVERIFIED: &str = "model unverified";

#[derive(Clone, Copy)]
pub(crate) enum Selection<'a> {
    Resolve {
        selector: &'a str,
        thinking: Option<&'a str>,
    },
    Change {
        selector: &'a str,
        exact: bool,
    },
}

impl Selection<'_> {
    pub(crate) fn resolve_fields(self) -> Map<String, Value> {
        match self {
            Self::Resolve { selector, thinking } => Map::from_iter([
                ("selector".into(), json!(selector)),
                ("thinking".into(), json!(thinking)),
            ]),
            Self::Change { selector, exact } => Map::from_iter([
                ("selector".into(), json!(selector)),
                ("change".into(), json!(true)),
                ("exact".into(), json!(exact)),
            ]),
        }
    }

    pub(crate) fn check_bridge(self, supports_change_proof: bool) -> Result<(), String> {
        let Self::Change { selector, exact } = self else {
            return Ok(());
        };
        // Version 1 can still handle ordinary CLI selections. Extended proof is necessary where
        // it could discard part of an ID, silently unpin a route, or miss a configured auto mode.
        let colon_requires_proof = selector.rsplit_once(':').is_some_and(|(_, suffix)| {
            suffix == "auto" || !crate::config::session::THINKING.contains(&suffix)
        });
        if supports_change_proof
            || !(exact || selector.trim_start_matches('@').contains('@') || colon_requires_proof)
        {
            return Ok(());
        }
        Err("this Cataly extension cannot verify the requested model change; update the extension and restart the session".into())
    }
}

pub(crate) fn supports_change_proof(hello: &Value) -> bool {
    hello.get("model_change_proof").and_then(Value::as_bool) == Some(true)
}

/// The conversation selected on a panel and the check to run before sending a change.
#[derive(Clone, Copy)]
pub(crate) struct ChangeTarget<'a> {
    pub(crate) session_id: &'a str,
    pub(crate) authorized: &'a (dyn Fn() -> bool + Sync),
}

impl ChangeTarget<'_> {
    pub(crate) fn check_session(self, current: Option<&str>) -> Result<(), String> {
        if current == Some(self.session_id) {
            Ok(())
        } else {
            Err("the session changed".into())
        }
    }

    pub(crate) fn authorize(self) -> Result<(), String> {
        if (self.authorized)() {
            Ok(())
        } else {
            Err("the model change is no longer authorized".into())
        }
    }
}

/// The model OMP resolved a selector to, and the thinking levels it requests and runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolution {
    pub(crate) selector: String,
    pub(crate) provider: String,
    pub(crate) id: String,
    pub(crate) upstream: Option<String>,
    pub(crate) observed_upstream: Option<String>,
    /// Older bridge resolutions only proved the base model.
    routing_known: bool,
    /// The level the selector's suffix (or the explicit thinking setting) asks for.
    pub(crate) requested: Option<String>,
    /// The level OMP runs at when it answered.
    pub(crate) observed: Option<String>,
    /// The configured selector, which can remain auto at a concrete observed effort.
    pub(crate) configured: Option<String>,
}

/// Live OMP model identity and effort. Upstream is separate from an ID that contains a literal @.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ModelState<'a> {
    pub(crate) model: Option<&'a str>,
    pub(crate) upstream: Option<&'a str>,
    pub(crate) effective: Option<&'a str>,
    pub(crate) configured: Option<&'a str>,
}

impl<'a> ModelState<'a> {
    pub(crate) fn reported_effort(self, requested: &str) -> Option<&'a str> {
        match self.configured {
            configured if requested == "auto" => configured,
            Some(configured) if configured != requested => Some(configured),
            _ => self.effective,
        }
    }

    pub(crate) fn routed_model(self) -> Option<String> {
        let model = self.model?;
        Some(match self.upstream {
            Some(upstream) => format!("{model}@{upstream}"),
            None => model.to_owned(),
        })
    }
}

/// What the bridge proved about a selector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Proof {
    Resolved(Resolution),
    /// Why the model could not be checked.
    Unverified(String),
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

impl Resolution {
    /// A durable selector for the proved model, with its upstream pin if present.
    pub(crate) fn model(&self) -> String {
        let base = format!("{}/{}", self.provider, self.id);
        match self.upstream.as_deref() {
            Some(upstream) => format!("{base}@{upstream}"),
            None => base,
        }
    }

    pub(crate) fn matches_model(&self, live: ModelState<'_>) -> bool {
        live.model.is_some_and(|model| {
            same_model(model, &format!("{}/{}", self.provider, self.id))
                && (!self.routing_known || live.upstream == self.upstream.as_deref())
        })
    }

    pub(crate) fn bridge_state<'a>(&'a self, model: Option<&'a str>) -> ModelState<'a> {
        ModelState {
            model,
            upstream: self.observed_upstream.as_deref(),
            effective: self.observed.as_deref(),
            configured: self.configured.as_deref(),
        }
    }

    pub(crate) fn record_readback(&mut self, live: ModelState<'_>) {
        self.observed_upstream = live.upstream.map(str::to_owned);
        self.observed = live.effective.map(str::to_owned);
        self.configured = live.configured.map(str::to_owned);
    }

    pub(crate) fn judge(&self, live: ModelState<'_>) -> Option<String> {
        if !self.matches_model(live) {
            let running = live.routed_model().unwrap_or_else(|| "none".into());
            return Some(format!(
                "{MISMATCH}: {} resolves to {}, OMP reports {running}",
                self.selector,
                self.model()
            ));
        }
        let requested = self.requested.as_deref()?;
        if requested == "auto" && live.configured.is_none() {
            return Some(format!(
                "{UNVERIFIED}: OMP did not report its configured thinking setting"
            ));
        }
        let effort = live.reported_effort(requested);
        (effort != Some(requested)).then(|| {
            format!(
                "{MISMATCH}: thinking {requested} requested, OMP reports {}",
                effort.unwrap_or("none")
            )
        })
    }
}

impl Proof {
    /// Reads a bridge's answer to `model.resolve` or to the `model` command.
    pub(crate) fn from_reply(reply: &Value) -> Result<Self, String> {
        if let Some(r) = reply.get("model_resolution") {
            let version = r.get("version").and_then(Value::as_u64).unwrap_or(0);
            if version != VERSION {
                return Ok(Self::Unverified(format!(
                    "the bridge answered model resolution version {version}, this hub reads {VERSION}"
                )));
            }
            let thinking = r.get("thinking").unwrap_or(&Value::Null);
            return match (text(r, "provider"), text(r, "id")) {
                (Some(provider), Some(id)) => Ok(Self::Resolved(Resolution {
                    selector: text(r, "selector").unwrap_or_default(),
                    provider,
                    id,
                    upstream: text(r, "upstream"),
                    observed_upstream: text(r, "observed_upstream"),
                    routing_known: r.get("upstream").is_some(),
                    requested: text(thinking, "requested"),
                    observed: text(thinking, "observed"),
                    configured: text(thinking, "configured"),
                })),
                _ => Err("the bridge's model resolution names no provider/id".into()),
            };
        }
        if let Some(why) = text(reply, "model_unverified") {
            return Ok(Self::Unverified(why));
        }
        Err(text(reply, "refused").unwrap_or_else(|| "the bridge sent no model resolution".into()))
    }

    pub(crate) fn require(self) -> Result<Resolution, String> {
        match self {
            Self::Resolved(r) => Ok(r),
            Self::Unverified(why) => Err(format!("{UNVERIFIED}: {why}")),
        }
    }

    pub(crate) fn hold(&self, live: ModelState<'_>) -> Option<String> {
        match self {
            Self::Resolved(r) => r.judge(live),
            Self::Unverified(why) => Some(format!("{UNVERIFIED}: {why}")),
        }
    }
}

/// Why a bridge whose hello lacks the capability cannot prove the model; `version` is the
/// extension's own.
pub(crate) fn old_bridge(version: &str) -> String {
    let version = if version.is_empty() {
        String::new()
    } else {
        format!(" ({version})")
    };
    format!(
        "the Cataly extension{version} in this session is older than the hub, so the model OMP runs could not be checked"
    )
}

/// Why a session whose bridge never said hello within the startup deadline is unverified.
pub(crate) const NO_BRIDGE: &str =
    "the Cataly extension didn't connect, so the model OMP runs could not be checked";

/// Whether the owner may accept the model OMP reports for a hold with this reason.
pub(crate) fn accepts(reason: &str) -> bool {
    reason.starts_with(MISMATCH) || reason.starts_with(UNVERIFIED)
}

/// Whether a hold is an unverified model (told to the owner once, not on every start).
pub(crate) fn unverified(reason: &str) -> bool {
    reason.starts_with(UNVERIFIED)
}

/// What the owner hears once about an unverified lead model: what happened (an extension older
/// than the hub, or none that connected) in plain words, the fix, the accept command. The raw
/// reason stays in the log, the event's `reason` and `cataly lead status --json`.
pub(crate) fn unverified_text(language: Language, reason: &str) -> String {
    let silent = reason.contains(NO_BRIDGE);
    match language {
        Language::Korean => format!(
            "Cataly: OMP가 쓰는 lead 모델을 확인할 수 없습니다. 세션은 열려 있지만 더 이상 아무것도 전달하지 않습니다.\n\
             원인: {}\n\
             해결: `cataly update`를 실행하거나 lead를 다시 시작하세요(`cataly lead stop` 후 `cataly lead start`). \
             OMP가 보고하는 모델을 그대로 쓰려면 `cataly lead accept-model`을 실행하세요.",
            if silent {
                "lead 세션의 Cataly 확장이 연결되지 않았어요."
            } else {
                "lead 세션의 Cataly 확장이 허브보다 오래되었어요."
            }
        ),
        Language::English => format!(
            "Cataly: the model OMP runs for the lead could not be checked. The session stays open, but nothing more is delivered to it.\n\
             Reason: {}\n\
             Fix: run `cataly update`, or restart the lead (`cataly lead stop`, then `cataly lead start`). \
             To keep the model OMP reports, run `cataly lead accept-model`.",
            if silent {
                "The Cataly extension in the lead's session didn't connect."
            } else {
                "The Cataly extension in the lead's session is older than the hub."
            }
        ),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn resolved(reply: &Value) -> Resolution {
        match Proof::from_reply(reply).unwrap() {
            Proof::Resolved(r) => r,
            other @ Proof::Unverified(_) => panic!("{other:?}"),
        }
    }

    fn answer(selector: &str, model: (&str, &str), thinking: (Option<&str>, &str)) -> Value {
        json!({ "model_resolution": { "version": 1, "selector": selector, "provider": model.0,
            "id": model.1, "thinking": { "requested": thinking.0, "observed": thinking.1 } } })
    }

    fn live<'a>(model: Option<&'a str>, effective: &'a str) -> ModelState<'a> {
        ModelState {
            model,
            effective: Some(effective),
            ..ModelState::default()
        }
    }

    /// `x:high` is the base model at high; a clamped level, another model or a missing report
    /// is a mismatch; literal colon IDs match literally; an unreadable answer is no proof.
    #[test]
    fn selectors_are_judged_by_what_omp_resolved() {
        let high = resolved(&answer(
            "anthropic/claude-opus-5-5:high",
            ("anthropic", "claude-opus-5-5"),
            (Some("high"), "high"),
        ));
        assert_eq!(high.model(), "anthropic/claude-opus-5-5");
        assert_eq!(
            high.judge(live(Some("anthropic/Claude-Opus-5-5"), "high")),
            None
        );
        let clamped = high
            .judge(live(Some("anthropic/Claude-Opus-5-5"), "medium"))
            .unwrap();
        assert!(
            accepts(&clamped) && clamped.contains("thinking high requested, OMP reports medium"),
            "{clamped}"
        );
        let other = high.judge(live(Some("anthropic/other"), "high")).unwrap();
        assert!(other.starts_with("model mismatch") && other.contains("anthropic/other"));
        assert!(high.judge(live(None, "high")).unwrap().contains("none"));
        for (selector, provider, id) in [
            ("ollama/qwen:14b", "ollama", "qwen:14b"),
            ("fake/glm:high", "fake", "glm:high"),
        ] {
            let literal = resolved(&answer(selector, (provider, id), (None, "high")));
            assert_eq!(literal.model(), selector);
            assert_eq!(literal.judge(live(Some(selector), "high")), None);
            assert_eq!(literal.judge(live(Some(selector), "off")), None);
        }
        let unverified = Proof::from_reply(&json!({ "model_unverified": "OMP does not know x/y" }))
            .unwrap()
            .hold(ModelState::default())
            .unwrap();
        assert!(
            super::unverified(&unverified) && accepts(&unverified),
            "{unverified}"
        );
        let newer = Proof::from_reply(&json!({ "model_resolution": { "version": 2 } })).unwrap();
        assert!(matches!(newer, Proof::Unverified(_)), "{newer:?}");
        assert!(Proof::from_reply(&json!({ "refused": "not current" })).is_err());
        assert!(!accepts("OMP switched transcripts"));
    }

    #[test]
    fn the_unverified_notice_names_cause_fix_and_accept() {
        let reason = format!("{UNVERIFIED}: {}", old_bridge("0.2.6"));
        assert!(reason.contains("(0.2.6)"), "{reason}");
        for language in [Language::English, Language::Korean] {
            let text = unverified_text(language, &reason);
            for needle in [
                "`cataly update`",
                "`cataly lead accept-model`",
                "`cataly lead start`",
            ] {
                assert!(text.contains(needle), "{needle}: {text}");
            }
            // The raw reason is not quoted: it stays in the log and `lead status --json`.
            assert!(
                !text.contains(UNVERIFIED) && !text.contains("(0.2.6)"),
                "{text}"
            );
        }
        let en = unverified_text(Language::English, &reason);
        assert!(
            en.contains(
                "\nReason: The Cataly extension in the lead's session is older than the hub.\n"
            ),
            "{en}"
        );
        let ko = unverified_text(Language::Korean, &format!("{UNVERIFIED}: {NO_BRIDGE}"));
        assert!(
            ko.contains("\n원인: lead 세션의 Cataly 확장이 연결되지 않았어요.\n"),
            "{ko}"
        );
    }
}
