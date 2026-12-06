//! What reaches the lead without the owner writing (DESIGN 6.1 routing, 12.2 C3): events of the
//! kinds the lead acts on, delivered through its inbox (urgent wakes, quiet waits).

use std::fmt::Write as _;
use std::sync::Arc;

use tokio::sync::watch;

use super::Hub;
use crate::host::inbox::{HUB_SENDER, Message};
use crate::jobs::event::{EventKind, field, submitted_proof};
use crate::log;
use crate::store::EventRecord;
use crate::store::lead::LeadWrite;

/// Event kinds the lead hears (WS req. 3, A24, OJ req. 7, 52). A held room is told to the lead once
/// (DESIGN 9.3, COORD-13), besides the reply the relay posts in the room; intake stops are the
/// owner's to fix and stay with him.
const TO_LEAD: [EventKind; 20] = [
    EventKind::ModelFallback,
    EventKind::ModelRestored,
    EventKind::ModelUnexpected,
    EventKind::SpendOffer,
    EventKind::Digest,
    EventKind::HubResumed,
    EventKind::StreamLine,
    EventKind::StreamEnded,
    EventKind::TimerFired,
    EventKind::PrFeedback,
    EventKind::PrCheckFailed,
    EventKind::PrMerged,
    EventKind::PrClosed,
    EventKind::RelayHeld,
    EventKind::WorkSubmitted,
    EventKind::WorkMessage,
    EventKind::WorkEnded,
    EventKind::WorkerOffline,
    EventKind::WorkerOnline,
    EventKind::LaneQueued,
];
/// A longer body is read separately from the store (WS req. 5, OJ req. 52).
const BODY_INLINE: usize = 64 * 1024;
/// How long the router waits before offering an event the lead's inbox did not take once more.
const DELIVER_RETRIES: [std::time::Duration; 3] = [
    std::time::Duration::from_secs(1),
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(4),
];
const PAGE: u32 = 256;

/// The lead's kinds, and a lane alert the owner was not told (`[lanes] owner_alerts = false`).
/// When work threads are Cataly's (`[cataly] work_threads = "cataly"`) every lane alert reaches
/// it, as it runs those threads.
fn routed(e: &EventRecord, cataly_threads: bool) -> bool {
    TO_LEAD.iter().any(|k| k.name() == e.kind)
        || (e.kind == EventKind::LaneAlert.name()
            && (cataly_threads || field(e.fields.as_deref(), "to").as_deref() == Some("lead")))
}

/// Whether an event wakes the lead. A held room does not: the owner was told in the room, only he
/// can release it, and a session that just left a hand-off unconfirmed should get no further prompt
/// on its own account; the notice goes out with the lead's next wake.
fn wakes_lead(e: &EventRecord) -> bool {
    e.urgent && e.kind != EventKind::RelayHeld.name()
}

/// The inbox identity of an event. The owner-return digest carries one replacing identity per
/// subject, so an undelivered earlier one is retired instead of piling up while no lead runs; every
/// other event is once-only by its ID.
fn identity_of(e: &EventRecord) -> String {
    if e.kind == EventKind::Digest.name() {
        format!(
            "{}{}:{}",
            crate::store::host::LATEST_PREFIX,
            e.kind,
            e.subject
        )
    } else {
        format!("event:{}", e.id)
    }
}

/// Establish the first cursor before session recovery can emit events. Existing installations
/// retain their cursor; a new installation skips only events that predate this startup.
pub(super) async fn prepare(store: &crate::store::Store) -> Result<(), String> {
    let (cursor, last) = store
        .read(|r| Ok((r.meta("lead_cursor")?, r.last_event_id()?)))
        .await
        .map_err(|e| e.to_string())?;
    if cursor.is_none() {
        store
            .lead(LeadWrite::Meta {
                key: "lead_cursor".into(),
                value: last.to_string(),
            })
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

async fn cursor(hub: &Hub) -> Result<i64, String> {
    let stored = hub
        .store
        .read(|r| r.meta("lead_cursor"))
        .await
        .map_err(|e| e.to_string())?;
    match stored.and_then(|v| v.parse().ok()) {
        Some(at) => Ok(at),
        // First run: history stays where it is.
        None => hub
            .store
            .read(crate::store::Reads::last_event_id)
            .await
            .map_err(|e| e.to_string()),
    }
}

/// The text the lead receives for one event, including the proof rather than just its preview, and
/// the body of a restart notice (the open 0.2.10 requests it hands over once).
fn text_of(e: &EventRecord, executable: &std::path::Path) -> String {
    let proof = submitted_proof(e);
    let mut text = if e.kind == EventKind::HubResumed.name() {
        format!("[event] {}", e.text)
    } else if proof.is_some() {
        format!("[event {}] work session {} submitted", e.kind, e.subject)
    } else {
        format!("[event {}] {}", e.kind, e.text)
    };
    if e.kind == EventKind::WorkMessage.name()
        && let Some(needs) = field(e.fields.as_deref(), "needs")
    {
        let needs = if needs == "lead" {
            "Cataly".into()
        } else {
            needs
        };
        let _ = write!(text, "\nNeeds: {needs}");
    }
    if e.kind == EventKind::WorkMessage.name()
        && field(e.fields.as_deref(), "thread").as_deref() == Some("cataly")
    {
        let what = if field(e.fields.as_deref(), "turn").as_deref() == Some("ended") {
            "Its last words of a turn that made no report"
        } else {
            "This report"
        };
        let _ = write!(
            text,
            "\n{what}, not posted: its thread is yours (`work_threads = \"cataly\"`); post there \
             what the owner should read."
        );
    }
    // A timer's answer goes on its own line from the event's fields, so the event line's length
    // never cuts the ID the answer must carry.
    if e.kind == EventKind::TimerFired.name()
        && let Some(on) = field(e.fields.as_deref(), "answers").filter(|m| !m.is_empty())
        && let Some(id) = field(e.fields.as_deref(), "id").filter(|id| !id.is_empty())
    {
        let _ = write!(text, "\nAnswer the owner with op answer on {on}, id {id}");
    }
    let body = proof.as_deref().or(e.body.as_deref());
    if let Some(body) = body.filter(|b| !b.trim().is_empty()) {
        if body.len() <= BODY_INLINE {
            text.push('\n');
            text.push_str(body);
        } else {
            let executable = executable.display().to_string().replace('\'', "'\\''");
            let _ = write!(
                text,
                "\n(body of {} bytes: run `'{executable}' events --body {}`)",
                body.len(),
                e.id
            );
        }
    } else if let Some(path) = &e.body_path {
        let _ = write!(text, "\n(body in {path})");
    }
    text
}

/// Follows the event stream and hands the lead's kinds to its inbox, once each, in order.
pub(crate) async fn route(hub: Arc<Hub>, mut stop: watch::Receiver<bool>) -> Result<(), String> {
    let mut live = hub.jobs.stream().subscribe();
    let mut at = cursor(&hub).await?;
    let executable = std::env::current_exe().map_err(|e| format!("this binary's path: {e}"))?;
    loop {
        let page = hub
            .store
            .read(move |r| r.events_after(at, PAGE))
            .await
            .map_err(|e| e.to_string())?;
        let moved = page.last().map(|e| e.id);
        let cataly_threads = hub.config().lead_takes_lane_threads();
        for e in page.iter().filter(|e| routed(e, cataly_threads) && !e.dry) {
            let message = || Message {
                sender: HUB_SENDER.into(),
                text: text_of(e, &executable),
                urgent: wakes_lead(e),
                owner: false,
                identity: Some(identity_of(e)),
                request_id: None,
            };
            // A store write that failed may pass: the event is offered again, under its once-only
            // identity, before the cursor moves past it.
            for wait in DELIVER_RETRIES.iter().map(Some).chain([None]) {
                match hub.lead.deliver(message()).await {
                    Ok(_) => break,
                    Err(why) => {
                        log::warn(
                            "event not handed to the lead",
                            &[
                                ("event", &e.id),
                                ("error", &why),
                                ("again", &wait.is_some()),
                            ],
                        );
                        let Some(wait) = wait else { break };
                        tokio::select! {
                            () = tokio::time::sleep(*wait) => {}
                            _ = stop.changed() => return Ok(()),
                        }
                    }
                }
            }
        }
        if let Some(last) = moved {
            at = last;
            let write = LeadWrite::Meta {
                key: "lead_cursor".into(),
                value: at.to_string(),
            };
            hub.store.lead(write).await.map_err(|e| e.to_string())?;
            continue;
        }
        tokio::select! {
            got = live.changed() => if got.is_err() { return Ok(()); },
            _ = stop.changed() => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{event, open_temp};

    #[tokio::test]
    async fn oversized_submission_proof_points_to_the_stored_event() {
        let (store, _writer, _dir) = open_temp("lead-event-proof");
        let mut submission = event("hub", EventKind::WorkSubmitted.name(), &[]);
        let proof = "submission evidence\n".repeat(4096);
        submission.fields = Some(serde_json::json!({ "proof": proof }).to_string());
        let records = store.append_events(vec![submission]).await.unwrap();
        let record = &records[0];

        let message = text_of(record, std::path::Path::new("/tmp/Cataly's bin/cataly"));

        assert!(message.contains(&format!(
            "`'/tmp/Cataly'\\''s bin/cataly' events --body {}`",
            record.id
        )));
        assert!(!message.contains("submission evidence"));
    }

    fn record(kind: EventKind, fields: Option<&str>) -> EventRecord {
        EventRecord {
            id: 1,
            at_ms: 1,
            job: "lanes".into(),
            subject: "a-1".into(),
            kind: kind.name().into(),
            severity: "warning".into(),
            text: "a-1: words".into(),
            body: None,
            body_path: None,
            urgent: false,
            dry: false,
            fields: fields.map(str::to_string),
        }
    }

    /// A timer's answer line comes whole from the event's fields, however long the event line;
    /// a timer with no message to answer gets none.
    #[test]
    fn a_timer_names_its_answer_on_a_line_of_its_own() {
        let id = format!("{}-1700000000000#12", "n".repeat(64));
        let fired = record(
            EventKind::TimerFired,
            Some(&serde_json::json!({ "answers": "discord:1/2", "id": id }).to_string()),
        );
        let text = text_of(&fired, std::path::Path::new("cataly"));
        assert!(
            text.ends_with(&format!(
                "\nAnswer the owner with op answer on discord:1/2, id {id}"
            )),
            "{text}"
        );
        let plain = record(EventKind::TimerFired, Some(r#"{"answers":"","id":""}"#));
        assert!(!text_of(&plain, std::path::Path::new("cataly")).contains("Answer"));
    }

    /// A lane alert reaches the lead only when the owner was not told, or every one when work
    /// threads are Cataly's; queued launches always do.
    #[test]
    fn the_lead_hears_alerts_the_owner_was_not_told() {
        let to_lead = record(EventKind::LaneAlert, Some(r#"{"to":"lead"}"#));
        let to_owner = record(EventKind::LaneAlert, Some(r#"{"to":"owner"}"#));
        let untold = record(EventKind::LaneAlert, None);
        assert!(routed(&to_lead, false));
        assert!(!routed(&to_owner, false));
        assert!(!routed(&untold, false));
        assert!(routed(&record(EventKind::LaneQueued, None), false));
        for alert in [&to_lead, &to_owner, &untold] {
            assert!(routed(alert, true), "{:?}", alert.fields);
        }
    }
}
