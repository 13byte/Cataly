//! The lane's operational status, including unresolved delivery outcomes.

use serde_json::{Value, json};

use super::record::Record;
use super::{Lanes, State, ThreadStatus, evidence, revision_text};
use crate::host::{Control, Runtime};
use crate::jobs::ops::render::work;

impl<R: Runtime> Lanes<R> {
    /// Stored and live status together, for an open list, all lanes, or an exact key.
    pub(crate) async fn status(&self, key: Option<&str>, all: bool) -> Result<Value, String> {
        let rows = match key {
            Some(k) => self.row(k).await?.into_iter().collect(),
            None => self
                .env
                .store
                .read(move |r| r.lanes(!all))
                .await
                .map_err(|e| e.to_string())?,
        };
        let language = self.cfg().hub.language;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let Ok(rec) = serde_json::from_str::<Record>(&row.record) else {
                out.push(json!({ "key": row.key, "state": "damaged" }));
                continue;
            };
            let snap = self.session(&rec.key).map(|s| s.snapshot());
            let agent = snap.as_ref().map_or("gone".to_string(), |s| {
                format!("{:?}", s.status).to_lowercase()
            });
            let goal = snap
                .as_ref()
                .and_then(|s| s.goal.as_ref())
                .map_or("unknown".into(), |g| {
                    format!("{:?}", g.status).to_lowercase()
                });
            let approvals = snap.as_ref().map_or(0, |s| s.dialogs.len());
            let dialogs: Vec<_> = snap
                .iter()
                .flat_map(|s| &s.dialogs)
                .map(|dialog| {
                    json!({
                        "id": dialog.id,
                        "kind": dialog.kind,
                        "title": dialog.title.as_deref().map(|title| evidence::cut(title, 120)),
                    })
                })
                .collect();
            let (k, run) = (rec.key.clone(), rec.run_id.clone());
            let last = self
                .env
                .store
                .read(move |r| r.reports(&k, Some(&run), 1))
                .await
                .ok()
                .and_then(|v| v.into_iter().next());
            let report = last.map(|r| {
                json!({
                    "at_ms": r.at_ms,
                    "text": evidence::cut(&evidence::display(&r.text), 120),
                })
            });
            let delivery = self.delivery_doubt(&rec).await;
            // A failed empty-workspace open is retried with its original open or queued start.
            let retry = if rec.retryable_empty_open() {
                self.empty_retry_action(&rec.key).await.map(Some)
            } else {
                Ok(None)
            };
            let next = match (&retry, &rec.intent) {
                (Ok(Some(action)), _) if rec.state == State::Held => Some(*action),
                (_, Some(_)) if rec.state == State::Held && rec.empty_workspace.is_some() => {
                    Some("close")
                }
                _ => continue_with(rec.state),
            };
            let mut entry = json!({
                "key": rec.key,
                "title": rec.title,
                "summary": work::summary(&rec.title, ThreadStatus::of(rec.state), language),
                "thread": rec.thread,
                "worker": rec.worker,
                "cwd": rec.cwd,
                "worktrees": rec.worktrees,
                "state": rec.state.name(),
                "status": rec.status(language),
                "outcome": rec.outcome,
                "opened_ms": rec.opened_ms,
                "closed_ms": rec.closed_ms,
                "revision": revision_text((row.opened_ms, row.revision)),
                "run_id": rec.run_id,
                "session_id": rec.session_id,
                "session_file": rec.session_file,
                "pid": rec.pid,
                "held_by": rec.held_by,
                "reason": rec.hold_reason.as_ref().or(rec.intent.as_ref().map(|i| &i.note)),
                "resume_condition": rec.intent.as_ref().and_then(|i| i.condition.as_ref()),
                "continue_with": next,
                "lost": rec.lost,
                "claim": rec.claim,
                "objection": rec.objection,
                "receipt": rec.receipt,
                "doubt": rec.doubt,
                "live": snap.is_some(),
                "agent": agent,
                "model_check": self.model_finding(&rec.key),
                "goal": goal,
                "approvals": approvals,
                "dialogs": dialogs,
                "last_report": report,
                "delivery_doubt": delivery,
            });
            if rec.empty_workspace.is_some() {
                crate::params::WORKSPACE
                    .set(&mut entry, json!(super::record::WorkspaceMode::Empty));
            }
            if let Err(error) = retry
                && let Some(object) = entry.as_object_mut()
            {
                object.insert("queue_error".into(), json!(error));
            }
            out.push(entry);
        }
        Ok(Value::Array(out))
    }

    /// One pending dialog, kept separate from list rows so large prompts cannot fill the list.
    pub(crate) fn dialog(&self, key: &str, id: &str) -> Result<String, String> {
        let session = self
            .session(key)
            .ok_or_else(|| format!("no live session for work session '{key}'"))?;
        let snapshot = session.snapshot();
        let dialog = snapshot
            .dialogs
            .iter()
            .find(|dialog| dialog.id == id)
            .ok_or_else(|| format!("no such pending dialog '{id}'"))?;
        serde_json::to_string(dialog).map_err(|e| e.to_string())
    }
}

/// How the owner continues a lane in `state`: a held or closed one is reopened (U09: stop and
/// reopen replaced pause and resume); a running one needs nothing.
fn continue_with(state: State) -> Option<&'static str> {
    matches!(state, State::Held | State::Closed).then_some("reopen")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_and_closed_lanes_continue_by_reopen_only() {
        assert_eq!(continue_with(State::Held), Some("reopen"));
        assert_eq!(continue_with(State::Closed), Some("reopen"));
        assert_eq!(continue_with(State::Running), None);
    }
}
