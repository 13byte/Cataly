//! The Discord room of a run's dialog: the lane's thread or source room, or the room of the lane
//! events that woke the lead. Callers fall back to the home channel when none is known.

use serde_json::Value;

use super::Snowflake;
use crate::host::inbox::LEAD;
use crate::lanes::record::Record;
use crate::store::host::LATEST_PREFIX;
use crate::store::{Reads, Store};

/// A lane's room ([`Record::room`]).
pub(crate) fn of_record(rec: &Record) -> Option<Snowflake> {
    rec.room().and_then(Snowflake::parse)
}

fn lane(r: &Reads, key: &str) -> rusqlite::Result<Option<Snowflake>> {
    Ok(r.lane(key)?
        .and_then(|row| serde_json::from_str::<Record>(&row.record).ok())
        .as_ref()
        .and_then(of_record))
}

/// What one message handed to the lead is about.
enum About {
    /// No event: a hub note or a reminder.
    Note,
    /// A work event about this lane: its `lane` field, else its subject.
    Lane(String),
    /// An event of another kind.
    Other,
}

fn about(r: &Reads, identity: Option<&str>) -> rusqlite::Result<About> {
    let (kind, key) = match identity {
        Some(i) if i.starts_with("event:") => {
            let Some(e) = i["event:".len()..]
                .parse()
                .ok()
                .map(|id| r.event(id))
                .transpose()?
                .flatten()
            else {
                return Ok(About::Other);
            };
            let field = e
                .fields
                .as_deref()
                .and_then(|f| serde_json::from_str::<Value>(f).ok())
                .and_then(|f| f.get("lane").and_then(Value::as_str).map(str::to_string));
            (e.kind, field.unwrap_or(e.subject))
        }
        Some(i) if i.starts_with(LATEST_PREFIX) => match i[LATEST_PREFIX.len()..].split_once(':') {
            Some((kind, subject)) => (kind.to_string(), subject.to_string()),
            None => return Ok(About::Other),
        },
        _ => return Ok(About::Note),
    };
    Ok(
        if kind == crate::jobs::event::EventKind::HubResumed.name() {
            About::Note
        } else if kind.starts_with("work.") || kind.starts_with("lane.") {
            About::Lane(key)
        } else {
            About::Other
        },
    )
}

fn run(r: &Reads) -> rusqlite::Result<Option<Snowflake>> {
    let mut room = None;
    for row in r.newest_delivery_rows(LEAD)? {
        if row.owner {
            return Ok(None);
        }
        let here = match about(r, row.identity.as_deref())? {
            About::Note => continue,
            About::Lane(key) => lane(r, &key)?,
            About::Other => None,
        };
        match (here, room) {
            (Some(here), None) => room = Some(here),
            (Some(here), Some(was)) if here == was => {}
            _ => return Ok(None),
        }
    }
    Ok(room)
}

/// The room of the lead's run when hub events alone woke it: the newest batch delivered to the
/// lead holds no owner message, and every event in it is about a lane with a room, the same one.
/// Other hub notes in the batch name no room and are passed over; an event of
/// another kind, a lane without a room, or two rooms leave it unknown (`None`).
pub(crate) async fn of_run(store: &Store) -> Option<Snowflake> {
    store.read(run).await.ok().flatten()
}
