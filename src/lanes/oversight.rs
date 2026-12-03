//! Reports, steps and the lane pass (EVR-01 to EVR-20; WS-10 to WS-21; COORD-06): report
//! acceptance with evidence novelty, the lead's wake line and the thread relay (each report at
//! once), the lane's last words of a turn without a report, step records, and the pass over every
//! open lane for claims, dialog holds and held messages. The pass sleeps until the next deadline
//! (at most [`BACKSTOP`]) and wakes early on events.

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
/// without either, such as a queued launch whose worker became ready.
const BACKSTOP: Duration = Duration::from_mins(1);

impl<R: Runtime> Lanes<R> {
    /// Stores a lane's message, then tells the lead and posts it to the thread.
    pub(super) async fn report(
        self: &Arc<Self>,
        rec: &Record,
        input: &Value,
    ) -> Result<String, String> {
        let r: ReportInput = p::parse::<ReportInput>(input).map_err(|e| format!("report: {e}"))?;
        evidence::check_report(&r)?;
        let uploads = attach::of_report(rec, &r.attach)?;
        let needs = r.needs.map(evidence::Needs::as_str);
        let text = r.text.trim();
        let stored =
            json!({ "files": [], "calls": [], "attach": uploads, "needs": needs }).to_string();
        // Keep the old report row readable after a rollback. Its kind is no longer a policy input.
        let kind = "progress".to_string();
        let write = LaneWrite::Report {
            key: rec.key.clone(),
            run_id: rec.run_id.clone(),
            kind: kind.clone(),
            text: text.to_string(),
            summary: None,
            evidence: stored.clone(),
            items: Vec::new(),
            relay: "not posted".into(),
        };
        let number = match self
            .env
            .store
            .lanes(write)
            .await
            .map_err(|e| e.to_string())?
        {
            LaneDone::Report { number, .. } => number,
            other => return Err(format!("report not stored: {other:?}")),
        };
        let id = format!("{}#{number}", rec.key);
        let shown = evidence::cut(
            &evidence::display(&crate::sys::secrets::mask(text)),
            super::WAKE_TEXT,
        );
        let event = Emit::new(
            EventKind::WorkMessage,
            Severity::Info,
            needs.is_some(),
            &rec.key,
        )
        .with("lane", &rec.key)
        .with("text", shown);
        self.emit(match needs {
            Some(who) => event.with("needs", who),
            None => event,
        });
        let row = ReportRow {
            key: rec.key.clone(),
            number,
            run_id: rec.run_id.clone(),
            at_ms: now_ms(),
            kind,
            text: text.to_string(),
            summary: None,
            new_items: 0,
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
        let (lanes, rec, needs) = (Arc::clone(self), rec.clone(), needs.map(str::to_string));
        tokio::spawn(async move {
            if let Some(mut before) = before {
                // A sender dropped without finishing (a panicked post) also lets the next one go.
                let _ = before.wait_for(|finished| *finished).await;
            }
            lanes.relay(&rec, &row, needs.as_deref()).await;
            let _ = done.send(true);
        });
        let files = match uploads.len() {
            0 => String::new(),
            n => format!("; {n} file(s) attached for the thread post"),
        };
        Ok(format!(
            "report {id} recorded at {}{files}",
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
            self.relay(&rec, &row, None).await;
        }
    }

    /// Posts a stored message to its thread at most once.
    async fn relay(&self, rec: &Record, row: &ReportRow, needs: Option<&str>) {
        let set = |relay: String| LaneWrite::Relay {
            key: row.key.clone(),
            number: row.number,
            relay,
        };
        let Some(thread) = rec
            .thread
            .as_deref()
            .and_then(|t| t.strip_prefix("discord:"))
        else {
            let _ = self.env.store.lanes(set("held: no thread".into())).await;
            return;
        };
        // The lead heard the report already (`work.message`); the thread gets nothing.
        if !self.cfg().lanes.thread_posts {
            let _ = self
                .env
                .store
                .lanes(set("held: thread posts off".into()))
                .await;
            return;
        }
        let mark = needs.map_or_else(String::new, |who| format!("[needs: {who}] "));
        let (files, left_out) = attach::load(&attach::of_evidence(&row.evidence));
        let text = format!(
            "Lane update: {mark}{}{left_out}",
            evidence::thread_text(&row.text)
        );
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
    /// turn does not. With `[lanes] thread_posts = false` they go to the lead instead.
    pub(super) async fn turn_words(&self, key: &str, turn: super::life::Turn) {
        let Ok((rec, _)) = self.load(key).await else {
            return;
        };
        let posts = self.cfg().lanes.thread_posts;
        let thread = rec
            .thread
            .as_deref()
            .and_then(|t| t.strip_prefix("discord:"));
        if !rec.open() || (posts && thread.is_none()) {
            return;
        }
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
        let Some(thread) = thread.filter(|_| posts) else {
            let shown = evidence::cut(&evidence::display(&text), super::WAKE_TEXT);
            self.emit(
                Emit::new(EventKind::WorkMessage, Severity::Info, false, key)
                    .with("lane", key)
                    .with("text", shown),
            );
            return;
        };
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

    /// The lane pass task: proof settlement, dialog notices, held
    /// messages, lost worker lanes and queued launches.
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
            self.pass().await;
            self.reattach().await;
            self.queue_sweep().await;
            let sleep = BACKSTOP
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

    /// Supervise each open lane; changes wake this pass without waiting for the backstop.
    async fn pass(self: &Arc<Self>) {
        let rows = match self.env.store.read(|r| r.lanes(true)).await {
            Ok(rows) => rows,
            Err(e) => {
                log::warn("oversight pass skipped", &[("error", &e)]);
                return;
            }
        };
        for row in rows {
            let Ok(rec) = serde_json::from_str::<Record>(&row.record) else {
                continue;
            };
            self.oversee(&rec).await;
        }
    }

    /// Resume a submitted close as soon as its session is idle and its inbox is clear.
    async fn oversee(self: &Arc<Self>, rec: &Record) {
        if rec.state == State::Claimed {
            self.start_proof(rec);
            return;
        }
        let Some(session) = self.session(&rec.key) else {
            return;
        };
        if rec.lost.is_some() || rec.intent.is_some() {
            return;
        }
        let snap = session.snapshot();
        self.dialogs(rec, &snap.dialogs).await;
        if !matches!(rec.state, State::Running | State::Rejected) {
            return;
        }
        self.held_back(rec, &session).await;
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
