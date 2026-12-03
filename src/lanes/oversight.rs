//! Reports, steps and the lane pass (EVR-01 to EVR-20; WS-10 to WS-21; COORD-06): report
//! acceptance with evidence novelty, the lead's wake line and the thread relay (each report at
//! once), the lane's last words of a turn without a report, step records, and the pass over every
//! open lane for claims, ceilings, dialog holds and held messages. The pass sleeps until the next
//! deadline (at most [`BACKSTOP`]) and wakes early on events.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;

use super::attach;
use super::evidence::{self, ReportInput};
use super::record::{Record, State};
use super::{Lanes, Posted};
use crate::host::dialogs::GoalStatus;
use crate::host::{Control, Runtime};
use crate::jobs::event::{Emit, EventKind, Severity};
use crate::log;
use crate::params as p;
use crate::store::lanes::{LaneDone, LaneWrite, ReportRow};
use crate::sys::now_ms;

/// The longest the lane pass sleeps; events and deadlines wake it sooner. It catches what changes
/// without either, such as spend in a long turn or a queued launch whose worker became ready.
const BACKSTOP: Duration = Duration::from_mins(1);

impl<R: Runtime> Lanes<R> {
    /// One report (EVR req. 1-8, 14-22): checked, evidence read, stored, then relayed.
    pub(super) async fn report(
        self: &Arc<Self>,
        rec: &Record,
        input: &Value,
    ) -> Result<String, String> {
        let r: ReportInput = p::parse::<ReportInput>(input).map_err(|e| format!("report: {e}"))?;
        evidence::check_report(&r)?;
        let mut items = Vec::new();
        for f in &r.files {
            items.push(evidence::place_file_item(&rec.place(), Path::new(&rec.cwd), f).await?);
        }
        items.extend(evidence::tool_items(&r.calls, r.facts.as_ref())?);
        let uploads = attach::of_report(rec, &r.attach)?;
        let total = items.len();
        let stored = if uploads.is_empty() {
            json!({ "files": r.files, "calls": r.calls })
        } else {
            json!({ "files": r.files, "calls": r.calls, "attach": uploads })
        }
        .to_string();
        let write = LaneWrite::Report {
            key: rec.key.clone(),
            run_id: rec.run_id.clone(),
            kind: r.kind.clone(),
            text: r.text.trim().to_string(),
            summary: r.summary.clone(),
            evidence: stored.clone(),
            items,
            relay: "not posted".into(),
        };
        let (number, new_items) = match self
            .env
            .store
            .lanes(write)
            .await
            .map_err(|e| e.to_string())?
        {
            LaneDone::Report { number, new_items } => (number, new_items),
            other => return Err(format!("report not stored: {other:?}")),
        };
        let id = format!("{}#{number}", rec.key);
        let shown = evidence::cut(&evidence::display(r.text.trim()), super::WAKE_TEXT);
        self.emit(
            Emit::new(
                EventKind::LaneReport,
                Severity::Info,
                r.kind != "progress",
                &rec.key,
            )
            .with("lane", &rec.key)
            .with("kind", &r.kind)
            .with("report", &id)
            .with("text", &shown),
        );
        let row = ReportRow {
            key: rec.key.clone(),
            number,
            run_id: rec.run_id.clone(),
            at_ms: now_ms(),
            kind: r.kind.clone(),
            text: r.text.trim().to_string(),
            summary: r.summary.clone(),
            new_items,
            relay: "not posted".into(),
            evidence: stored,
        };
        let at = row.at_ms;
        // The post can outlast the tool's answer deadline (Discord retries, uploads): it goes on its
        // own task after the lane's previous report post, and its outcome lands in the report's
        // relay state (EVR req. 66).
        let (done, posted) = tokio::sync::watch::channel(false);
        let before = self
            .posts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(rec.key.clone(), posted);
        let (lanes, rec) = (Arc::clone(self), rec.clone());
        tokio::spawn(async move {
            if let Some(mut before) = before {
                // A sender dropped without finishing (a panicked post) also lets the next one go.
                let _ = before.wait_for(|finished| *finished).await;
            }
            lanes.relay(&rec, &row).await;
            let _ = done.send(true);
        });
        let attached = match (total, new_items) {
            (0, _) => "nothing attached".to_string(),
            (_, 0) => "all attached items were seen before".to_string(),
            (m, n) => format!("{n} of {m} attached items count as new"),
        };
        let files = match uploads.len() {
            0 => String::new(),
            n => format!("; {n} file(s) attached for the thread post"),
        };
        Ok(format!(
            "report {id} recorded at {}; {attached}{files}",
            crate::jobs::instant_text(at)
        ))
    }

    /// At hub start: the newest report of the lane's run, when it is a progress report not yet
    /// posted (0.2.10 held one back until the thread was quiet, or a post was cut short), goes to
    /// the thread once, under the post key it always had.
    pub(super) async fn unposted_progress(&self, key: &str) {
        let Ok((rec, _)) = self.load(key).await else {
            return;
        };
        if !rec.open() {
            return;
        }
        let (k, run) = (rec.key.clone(), rec.run_id.clone());
        let Ok(last) = self
            .env
            .store
            .read(move |r| r.reports(&k, Some(&run), 1))
            .await
        else {
            return;
        };
        if let Some(row) = last
            .into_iter()
            .find(|r| r.kind == "progress" && r.relay == "not posted")
        {
            self.relay(&rec, &row).await;
        }
    }

    /// Posts a report to the lane's thread by policy (EVR req. 19-24); each report at most once.
    async fn relay(&self, rec: &Record, row: &ReportRow) {
        let settings = self.cfg().lanes.clone();
        let held = if rec.thread.is_none() {
            Some("no thread")
        } else if !settings.post_kinds.contains(&row.kind) {
            Some("kind not posted automatically")
        } else if !settings.post_raw && row.summary.is_none() {
            Some("no owner summary")
        } else {
            None
        };
        let set = |relay: String| LaneWrite::Relay {
            key: row.key.clone(),
            number: row.number,
            relay,
        };
        if let Some(reason) = held {
            if rec.thread.is_some() {
                self.alert(
                    &rec.key,
                    "report held",
                    &format!("report {}#{}: {reason}", row.key, row.number),
                    false,
                )
                .await;
            }
            let _ = self.env.store.lanes(set(format!("held: {reason}"))).await;
            return;
        }
        let Some(thread) = rec
            .thread
            .as_deref()
            .and_then(|t| t.strip_prefix("discord:"))
        else {
            return;
        };
        let body = if settings.post_raw {
            row.summary.as_deref().unwrap_or(&row.text)
        } else {
            row.summary.as_deref().unwrap_or_default()
        };
        let (files, left_out) = attach::load(&attach::of_evidence(&row.evidence));
        let text = format!("Lane update: {}{left_out}", evidence::thread_text(body));
        let seed = format!("lane-report:{}:{}", row.key, row.number);
        let outcome = self.env.threads.post(thread, &text, &seed, &files).await;
        let relay = match &outcome {
            Posted::Confirmed => "posted".to_string(),
            Posted::Rejected(why) => format!("failed: {why}"),
            Posted::Uncertain(why) => format!("uncertain: {why}"),
        };
        let _ = self.env.store.lanes(set(relay)).await;
        if let Posted::Rejected(why) | Posted::Uncertain(why) = outcome {
            self.alert_home(
                &rec.key,
                "report not posted",
                &format!("report {}#{}: {why}", row.key, row.number),
                false,
            )
            .await;
        }
    }

    /// A turn of the lane ended without a report: its last words go to its thread once, masked as
    /// the hub's other posts. A report recorded in the turn already spoke for it; one of a later
    /// turn does not.
    pub(super) async fn turn_words(&self, key: &str, turn: super::life::Turn) {
        let Ok((rec, _)) = self.load(key).await else {
            return;
        };
        let Some(thread) = rec
            .thread
            .as_deref()
            .and_then(|t| t.strip_prefix("discord:"))
            .filter(|_| rec.open())
        else {
            return;
        };
        let (k, run) = (rec.key.clone(), rec.run_id.clone());
        let (after, until) = (turn.after, turn.until);
        // An unreadable ledger counts as a report: a post twice is worse than none.
        let reported = self
            .env
            .store
            .read(move |r| r.reported_between(&k, &run, after, until))
            .await
            .unwrap_or(true);
        if reported {
            return;
        }
        let text = crate::sys::secrets::mask(&turn.words);
        let seed = format!("lane-turn:{key}:{}:{until}", rec.run_id);
        if let Posted::Rejected(why) | Posted::Uncertain(why) =
            self.env.threads.post(thread, &text, &seed, &[]).await
        {
            self.alert_home(key, "last words not posted", &why, false)
                .await;
        }
    }

    /// A step record (EVR req. 30-32).
    pub(super) async fn step(
        &self,
        rec: &Record,
        run: Option<String>,
        input: &Value,
    ) -> Result<String, String> {
        let field = |param: &crate::params::Param, max: usize| -> Result<String, String> {
            let t = param.text(input).unwrap_or_default();
            if t.is_empty() || t.chars().count() > max {
                return Err(format!("{} must hold 1 to {max} characters", param.name()));
            }
            Ok(t.to_string())
        };
        let name = field(&p::NAME, 200)?;
        let result = field(&p::RESULT, 1000)?;
        let evidence_ref = field(&p::EVIDENCE, 1000)?;
        let receipts = p::RECEIPTS.list(input);
        if receipts
            .iter()
            .any(|r| r.is_empty() || r.chars().count() > 500)
        {
            return Err("each receipt holds 1 to 500 characters".into());
        }
        let key = rec.key.clone();
        let step_name = name.clone();
        if let Some(earlier) = self
            .env
            .store
            .read(move |r| r.step(&key, &step_name))
            .await
            .map_err(|e| e.to_string())?
        {
            // Repeated steps do not read evidence again (EVR req. 31). The writer still checks
            // atomically in case another call records this name after the read.
            return if earlier.result == result
                && earlier.evidence == evidence_ref
                && earlier.receipts == receipts
            {
                Ok(format!("step '{name}' unchanged (recorded before)"))
            } else {
                Err(format!("step '{name}' is recorded with other content"))
            };
        }
        let mut items = Vec::new();
        for f in p::FILES.list(input) {
            items.push(evidence::place_file_item(&rec.place(), Path::new(&rec.cwd), &f).await?);
        }
        let calls = p::CALLS.list(input);
        items.extend(evidence::tool_items(&calls, p::FACTS.raw(input))?);
        let unverified = run.is_none();
        let write = LaneWrite::Step {
            key: rec.key.clone(),
            name: name.clone(),
            run_id: run,
            result,
            evidence: evidence_ref,
            receipts,
            items,
        };
        match self
            .env
            .store
            .lanes(write)
            .await
            .map_err(|e| e.to_string())?
        {
            LaneDone::Step { stored: true, .. } => Ok(format!(
                "step '{name}' recorded{}",
                if unverified { " (run unverified)" } else { "" }
            )),
            LaneDone::Step { stored: false, .. } => {
                Ok(format!("step '{name}' unchanged (recorded before)"))
            }
            LaneDone::Refused(why) => Err(why),
            other => Err(format!("step not stored: {other:?}")),
        }
    }

    /// The lane pass task (COORD-06): closing after the objection window, dialog notices,
    /// ceilings, held messages, lost worker lanes and queued launches.
    pub(crate) async fn run(
        self: Arc<Self>,
        mut stop: watch::Receiver<bool>,
    ) -> Result<(), String> {
        // Restarts need the OMP probe (DESIGN 3.4); wait for it as the lead does.
        let mut probed = self.env.omp.report_changes();
        while self.env.omp.report().is_none() {
            tokio::select! {
                _ = probed.changed() => {}
                () = tokio::time::sleep(Duration::from_secs(30)) => {}
                _ = stop.changed() => return Ok(()),
            }
        }
        self.recover().await;
        // A worker that connects or drops wakes the sweep: a lost lane reattaches, a queued one
        // starts (docs/design/workers.md 2.4, 2.6).
        let mut workers = crate::worker::link::registry().map(|w| w.changes());
        loop {
            if *stop.borrow() {
                return Ok(());
            }
            let next = self.pass().await;
            self.reattach().await;
            self.queue_sweep().await;
            let now = now_ms();
            let sleep = next
                .map_or(BACKSTOP, |at| {
                    Duration::from_millis(u64::try_from(at - now).unwrap_or(0))
                })
                .min(BACKSTOP)
                // A lane waiting for a worker that failed is tried again when its minute is over.
                .min(
                    crate::worker::link::registry()
                        .and_then(|w| w.next_retry())
                        .unwrap_or(Duration::MAX),
                )
                .max(Duration::from_millis(200));
            tokio::select! {
                () = self.nudge.notified() => {}
                () = tokio::time::sleep(sleep) => {}
                () = worker_change(&mut workers) => {}
                _ = stop.changed() => {}
            }
        }
    }

    /// One evaluation of every open lane; returns the earliest next deadline.
    async fn pass(self: &Arc<Self>) -> Option<i64> {
        let rows = match self.env.store.read(|r| r.lanes(true)).await {
            Ok(rows) => rows,
            Err(e) => {
                log::warn("oversight pass skipped", &[("error", &e)]);
                return None;
            }
        };
        let mut next: Option<i64> = None;
        let mut soonest = |at: Option<i64>| {
            if let Some(at) = at {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
        };
        for row in rows {
            let Ok(rec) = serde_json::from_str::<Record>(&row.record) else {
                continue;
            };
            soonest(self.oversee(&rec).await);
        }
        next
    }

    /// One lane: a claim past its window settles, a dialog set is told, a reached ceiling holds,
    /// held messages are handled. Returns the lane's next deadline.
    async fn oversee(self: &Arc<Self>, rec: &Record) -> Option<i64> {
        let now = now_ms();
        if rec.state == State::Claimed {
            let at = rec.claim.as_ref()?.close_at_ms;
            if now >= at {
                self.settle(&rec.key).await;
                // A postponed settle is retried every 30 s (LANE req. 56).
                return Some(now + 30_000);
            }
            return Some(at);
        }
        let session = self.session(&rec.key)?;
        if rec.lost.is_some() || rec.intent.is_some() {
            return None;
        }
        let snap = session.snapshot();
        self.dialogs(rec, &snap.dialogs).await;
        if !matches!(rec.state, State::Running | State::Rejected) {
            return None;
        }
        if !self.ceilings(rec, now).await {
            self.held_back(rec, &session).await;
        }
        None
    }

    /// Dialog hold notices (WS req. 18): one per distinct set, cleared silently.
    async fn dialogs(&self, rec: &Record, dialogs: &[crate::host::Dialog]) {
        let mut set: Vec<String> = dialogs
            .iter()
            .map(|d| format!("{:?} {}", d.kind, d.id).to_lowercase())
            .collect();
        set.sort();
        if set == rec.watch.dialogs {
            return;
        }
        if !set.is_empty() {
            self.alert(&rec.key, "held by a dialog", &set.join(", "), true)
                .await;
        }
        self.keep(&rec.key, |r| r.watch.dialogs = set).await;
    }

    /// Messages from the owner or the lead that the lane's goal keeps out (HOST req. 50). A goal
    /// the lane paused itself is resumed for them and they are delivered ([`Lanes::flush_inbox`]);
    /// when the goal still refuses (blocked by its budget, or the resume failed) the lead hears
    /// the real reason once, and again only when it changes (LANE req. 47).
    async fn held_back(&self, rec: &Record, session: &R::Session) {
        let goal = || session.snapshot().goal.as_ref().map(|g| g.status);
        if matches!(goal(), Some(GoalStatus::Paused)) {
            self.flush_inbox(&rec.key, session, false).await;
        }
        let why = match goal() {
            Some(GoalStatus::Paused)
                if rec.runtime == crate::config::session::RuntimeKind::Tern =>
            {
                Some("the goal is paused in its terminal; pause provenance is unknown")
            }
            Some(GoalStatus::Paused) => Some("the goal is paused"),
            Some(GoalStatus::Blocked) => Some("the goal is blocked by its budget"),
            _ => None,
        };
        let waiting = match why {
            Some(_) => self.mailbox(&rec.key).list().await.map_or(0, |rows| {
                rows.iter()
                    .filter(|(_, row)| super::life::answers(row))
                    .count()
            }),
            None => 0,
        };
        let why = why.filter(|_| waiting > 0);
        if rec.watch.held_back.as_deref() == why {
            return;
        }
        if let Some(why) = why {
            self.alert(
                &rec.key,
                "messages undelivered",
                &format!(
                    "{waiting} message(s) from the owner or the lead wait undelivered: {why}. \
                     Run cataly lane pause --params '{{\"key\":\"{key}\",\"reason\":\"resume terminal goal\"}}', then cataly lane resume --params '{{\"key\":\"{key}\"}}' to resume explicitly; a budget stop needs the owner.",
                    key = rec.key
                ),
                true,
            )
            .await;
        }
        let why = why.map(str::to_string);
        self.keep(&rec.key, |r| r.watch.held_back = why).await;
    }

    /// Raise or remove the cost cap on the owner's word. OMP receives its cap at launch, so the
    /// existing session is reopened with the new cap instead of only changing Cataly's ledger.
    pub(super) async fn raise_cost(self: &Arc<Self>, input: &Value) -> Result<String, String> {
        let word = crate::hub::owner::word(&self.env.store, input).await?;
        let key = p::KEY.some(input)?;
        let value = p::CEILINGS
            .raw(input)
            .ok_or("ceilings: {cost: number or \"off\"} is required")?;
        if !value
            .as_object()
            .is_some_and(|m| m.len() == 1 && m.contains_key("cost"))
        {
            return Err("lane.ceiling changes only ceilings.cost".into());
        }
        let cost =
            super::record::ceilings(Some(value), &crate::config::lanes::Ceilings::default())?.cost;
        self.reopen(
            key,
            Some("continue with the owner's new cost ceiling"),
            Some(super::reopen::Override::Ceiling(word, cost)),
        )
        .await
    }

    /// Ceilings (WS req. 24-27): reached ones hold the lane; unknown totals warn once per kind.
    async fn ceilings(&self, rec: &Record, now: i64) -> bool {
        let c = rec.ceilings;
        let mut reached = Vec::new();
        #[allow(clippy::cast_precision_loss)]
        let minutes = (now - rec.opened_ms) as f64 / 60_000.0;
        if let Some(limit) = c.minutes
            && minutes >= limit
        {
            reached.push(format!("wall {minutes:.0} of {limit} minutes"));
        }
        if c.tokens.is_some() || c.cost.is_some() {
            match self.read_spend(rec) {
                Ok((tokens, cost)) => {
                    if let Some(limit) = c.tokens
                        && tokens >= limit
                    {
                        reached.push(format!("{tokens} of {limit} tokens"));
                    }
                    if let Some(limit) = c.cost
                        && cost >= limit
                    {
                        reached.push(format!("{cost:.4} of {limit} USD (estimate)"));
                    }
                }
                Err(issue) => {
                    let kinds: Vec<&str> = [("tokens", c.tokens), ("cost", c.cost)]
                        .iter()
                        .filter(|(_, v)| v.is_some())
                        .map(|(k, _)| *k)
                        .filter(|k| !rec.watch.ceiling_warned.iter().any(|w| w == k))
                        .collect();
                    if !kinds.is_empty() {
                        self.alert(
                            &rec.key,
                            "ceiling unchecked",
                            &format!("{} total unknown: {issue}", kinds.join(" and ")),
                            false,
                        )
                        .await;
                        let kinds: Vec<String> = kinds.iter().map(|k| (*k).to_string()).collect();
                        self.keep(&rec.key, |r| r.watch.ceiling_warned.extend(kinds))
                            .await;
                    }
                }
            }
        }
        if reached.is_empty() {
            return false;
        }
        let text = format!("ceiling reached: {}", reached.join(", "));
        if rec.watch.ceiling.as_deref() != Some(text.as_str()) {
            let _ = self
                .env
                .store
                .lanes(LaneWrite::Report {
                    key: rec.key.clone(),
                    run_id: rec.run_id.clone(),
                    kind: "stuck".into(),
                    text: text.clone(),
                    summary: None,
                    evidence: "{}".into(),
                    items: Vec::new(),
                    relay: "held: hub report".into(),
                })
                .await;
            self.alert(
                &rec.key,
                "ceiling",
                &format!("{text}; the lane is held. Raise or remove the ceiling and continue it."),
                true,
            )
            .await;
            let t = text.clone();
            self.keep(&rec.key, |r| r.watch.ceiling = Some(t)).await;
        }
        if let Err(e) = self.pause(&rec.key, "oversight", &text).await {
            log::warn("ceiling hold failed", &[("lane", &rec.key), ("error", &e)]);
        }
        true
    }
}

/// The next change of the workers' connections; never, without a worker table.
async fn worker_change(rx: &mut Option<watch::Receiver<u64>>) {
    if let Some(rx) = rx
        && rx.changed().await.is_ok()
    {
        return;
    }
    std::future::pending::<()>().await;
}
