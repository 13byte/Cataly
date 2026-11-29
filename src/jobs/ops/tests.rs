//! The ops room against a Discord stand-in that records every create, edit and pin.

use super::*;
use crate::store::tests::open_temp;

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<(String, String)>>,
    next: Mutex<u64>,
    /// Pins still to refuse for lack of the permission.
    refuse: Mutex<u32>,
    /// What Discord shows as pinned.
    shown: Mutex<Option<bool>>,
}

impl Fake {
    fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap().clone()
    }
    fn count(&self, what: &str) -> usize {
        self.calls()
            .iter()
            .filter(|(c, _)| c.starts_with(what))
            .count()
    }
}

impl Board for Fake {
    fn board_create<'a>(
        &'a self,
        _c: &'a str,
        text: &'a str,
        _n: &'a str,
    ) -> BoxFut<'a, Result<String, (bool, String)>> {
        let mut next = self.next.lock().unwrap();
        *next += 1;
        let id = format!("70000000000000{:04}", *next);
        self.calls
            .lock()
            .unwrap()
            .push((format!("create {id}"), text.into()));
        Box::pin(async move { Ok(id) })
    }
    fn board_edit<'a>(
        &'a self,
        _c: &'a str,
        m: &'a str,
        text: &'a str,
    ) -> BoxFut<'a, Result<(), String>> {
        self.calls
            .lock()
            .unwrap()
            .push((format!("edit {m}"), text.into()));
        Box::pin(async { Ok(()) })
    }
    fn board_pin<'a>(&'a self, _c: &'a str, m: &'a str) -> BoxFut<'a, Result<(), (bool, String)>> {
        self.calls
            .lock()
            .unwrap()
            .push((format!("pin {m}"), String::new()));
        let mut refuse = self.refuse.lock().unwrap();
        let result = if *refuse > 0 {
            *refuse -= 1;
            Err((true, "403 Missing Permissions (50013)".to_string()))
        } else {
            Ok(())
        };
        Box::pin(async move { result })
    }
    fn board_is_pinned<'a>(&'a self, _c: &'a str, m: &'a str) -> BoxFut<'a, Option<bool>> {
        self.calls
            .lock()
            .unwrap()
            .push((format!("check {m}"), String::new()));
        let shown = *self.shown.lock().unwrap();
        Box::pin(async move { shown })
    }
}

const MIN: i64 = 60_000;
const START: i64 = 1_800_000_000_000;

fn event(kind: &str, job: &str, at: i64, fields: Option<&str>) -> EventRecord {
    EventRecord {
        id: at,
        at_ms: at,
        job: job.into(),
        subject: job.into(),
        kind: kind.into(),
        severity: "warning".into(),
        text: format!("{job} {kind}"),
        body: None,
        body_path: None,
        lane: None,
        thread: None,
        urgent: false,
        dry: false,
        fields: fields.map(str::to_string),
    }
}

fn job(name: &str, failures: i64) -> JobView {
    JobView {
        name: name.into(),
        kind: "backup".into(),
        trigger: "every 30m".into(),
        enabled: true,
        dry_run: false,
        state: "waiting for trigger".into(),
        held: false,
        consumed: false,
        needs_ack: false,
        next_due_ms: None,
        skipped: 0,
        error_streak: failures,
        last_good_ms: None,
        last_error: Some("git push failed".into()),
        destinations: vec!["cataly-ops".into()],
        last_run: None,
    }
}

struct Room {
    store: Store,
    fake: Fake,
    settings: OpsSettings,
    pin: Mutex<PinTrack>,
    _keep: (crate::store::WriterHandle, crate::sys::fs::tests::Scratch),
}

impl Room {
    fn new(tag: &str) -> Self {
        let (store, handle, dir) = open_temp(tag);
        Self {
            store,
            fake: Fake::default(),
            settings: OpsSettings::default(),
            pin: Mutex::default(),
            _keep: (handle, dir),
        }
    }

    async fn at(
        &self,
        now: i64,
        panel: Panel,
        events: Vec<EventRecord>,
        jobs: &[JobView],
        lang: Language,
    ) -> Option<i64> {
        self.pass(now, panel, events, jobs, lang, false).await
    }

    /// A pass; `force` as after the owner's 🔄.
    async fn pass(
        &self,
        now: i64,
        panel: Panel,
        events: Vec<EventRecord>,
        jobs: &[JobView],
        lang: Language,
        force: bool,
    ) -> Option<i64> {
        let turn = Turn {
            store: &self.store,
            board: &self.fake,
            settings: &self.settings,
            lang,
            dest: "cataly-ops",
            channel: "100000000000000012",
            now,
            version: "0.1.1",
            pin: &self.pin,
        };
        let extra = Extra {
            host: "부하 172%".into(),
        };
        turn.run(panel, events, jobs, &extra, force).await
    }

    /// The panel's board record version: one per stored change.
    async fn version(&self) -> i64 {
        docs::get::<Post>(&self.store, BOARD, "ops:100000000000000012")
            .await
            .unwrap()
            .map_or(0, |(_, v)| v)
    }
}

/// The panel with every moving number shifted by pass `i`: load, free memory and disk, a usage
/// share and its reset time.
fn drifting(i: i64) -> Panel {
    let mut p = render::tests::sample();
    let f = f64::from(i32::try_from(i).unwrap());
    p.host.load = Some(38.0 + f64::from(i32::try_from(i % 7).unwrap()) * 5.0);
    p.host.memory_free = Some(62.0 - f / 8.0);
    p.host.disk_free_gb = Some(210.4 - f / 2.0);
    let usage = &mut p.limits.as_mut().unwrap()[0];
    usage.percent = Some(40.0 + f / 4.0);
    usage.reset_ms = Some(START + HOUR_MS + i * 1000);
    p
}

/// A panel pass every 30 s for an hour (R2): numbers that move on their own edit the panel once a
/// quarter hour, while a count that changes is shown within the minute.
#[tokio::test]
async fn moving_numbers_edit_the_panel_once_a_quarter_hour() {
    let room = Room::new("ops-quiet");
    let ko = Language::Korean;
    let mut edits_at = Vec::new();
    for i in 0..120 {
        let now = START + i * MIN / 2;
        let mut p = drifting(i);
        if i >= 40 {
            p.people.running = 3;
        }
        let before = room.fake.count("edit");
        room.at(now, p, Vec::new(), &[], ko).await;
        if room.fake.count("edit") > before {
            edits_at.push((now - START) / MIN);
        }
    }
    let versions = room.version().await;
    eprintln!("board versions in the hour: {versions}, edits at minutes {edits_at:?}");
    assert_eq!(room.fake.count("create"), 1);
    assert_eq!(edits_at, [15, 20, 35, 50], "the count change at minute 20");
    // Created (pending, then posted) and four edits.
    assert_eq!(versions, 6);
    let last = room.fake.calls().last().unwrap().1.clone();
    assert!(last.contains("실행 3"), "{last}");
    assert!(last.contains("160 GB"), "the numbers of minute 50: {last}");
}

/// 🔄 shows numbers that alone would wait for the quarter hour, still at most once a minute.
#[tokio::test]
async fn refresh_shows_moving_numbers_within_the_minute() {
    let room = Room::new("ops-refresh");
    let ko = Language::Korean;
    room.at(START, drifting(0), Vec::new(), &[], ko).await;
    let due = room.at(START + MIN, drifting(2), Vec::new(), &[], ko).await;
    assert_eq!(due, Some(START + 15 * MIN), "numbers alone wait");
    assert_eq!(room.fake.count("edit"), 0);
    room.pass(START + MIN, drifting(2), Vec::new(), &[], ko, true)
        .await;
    assert_eq!(room.fake.count("edit"), 1);
    let due = room
        .pass(START + MIN + 1000, drifting(3), Vec::new(), &[], ko, true)
        .await;
    assert_eq!(
        due,
        Some(START + 2 * MIN),
        "a refresh within the minute waits"
    );
    assert_eq!(room.fake.count("edit"), 1);
}

fn panel_with(load: f64, state: HostState) -> Panel {
    let mut p = render::tests::sample();
    p.limits = Some(Vec::new());
    p.host.load = Some(load);
    p.host.state = state;
    p
}

/// The panel is created once with its banner and pinned, then edited in place on change and at
/// most once a minute.
#[tokio::test]
async fn panel_created_once_then_edited_at_most_once_a_minute() {
    let room = Room::new("ops-panel");
    let ko = Language::Korean;
    let ready = || panel_with(40.0, HostState::Ready);
    room.at(START, ready(), Vec::new(), &[], ko).await;
    let calls = room.fake.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].0.starts_with("create"));
    assert!(calls[0].1.contains("attachment://panel-banner.jpg"));
    assert!(!calls[0].1.contains("attachment://panel-thumb.jpg"));
    assert!(calls[0].1.contains("Cataly 상황판"));
    assert!(calls[1].0.starts_with("pin"), "pinned after the create");
    let id = calls[0].0.trim_start_matches("create ").to_string();
    // Unchanged: nothing; changed within the minute: due later, nothing sent.
    room.at(START + 20_000, ready(), Vec::new(), &[], ko).await;
    let busy = || panel_with(80.0, HostState::Busy);
    let due = room.at(START + 30_000, busy(), Vec::new(), &[], ko).await;
    assert_eq!(due, Some(START + MIN));
    assert_eq!(room.fake.calls().len(), 2);
    room.at(START + MIN, busy(), Vec::new(), &[], ko).await;
    let calls = room.fake.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].0, format!("edit {id}"), "edited, not recreated");
    assert!(calls[2].1.contains("바쁨"));
    assert_eq!(room.fake.count("create"), 1);
}

/// A pin refused for lack of the permission is noted once in the last line and logged once, tried
/// again at most once an hour, and pinned once when the permission arrives.
#[tokio::test]
async fn refused_pin_is_retried_hourly_until_it_works() {
    let room = Room::new("ops-pin-refused");
    let ko = Language::Korean;
    let ready = || panel_with(40.0, HostState::Ready);
    *room.fake.refuse.lock().unwrap() = u32::MAX;
    room.at(START, ready(), Vec::new(), &[], ko).await;
    assert_eq!(room.fake.count("pin"), 1, "tried right after the create");
    // The next edit carries the note; no new try within the hour.
    room.at(START + MIN, ready(), Vec::new(), &[], ko).await;
    let calls = room.fake.calls();
    let edit = calls.last().unwrap();
    assert!(edit.0.starts_with("edit"), "{calls:?}");
    assert_eq!(
        edit.1
            .matches("고정 안 됨: 봇에 메시지 고정 권한이 없어요")
            .count(),
        1
    );
    for minute in 2..60 {
        room.at(START + minute * MIN, ready(), Vec::new(), &[], ko)
            .await;
    }
    assert_eq!(room.fake.count("pin"), 1);
    // Still refused an hour on: tried once more, logged no more.
    room.at(START + HOUR_MS, ready(), Vec::new(), &[], ko).await;
    assert_eq!(room.fake.count("pin"), 2);
    assert_eq!(room.pin.lock().unwrap().refusals_logged, 1);
    // The permission arrives: the next hourly try pins, and the note goes.
    *room.fake.refuse.lock().unwrap() = 0;
    room.at(START + HOUR_MS + 30 * MIN, ready(), Vec::new(), &[], ko)
        .await;
    assert_eq!(room.fake.count("pin"), 2, "not before the hour");
    room.at(START + 2 * HOUR_MS, ready(), Vec::new(), &[], ko)
        .await;
    assert_eq!(room.fake.count("pin"), 3);
    room.at(START + 2 * HOUR_MS + MIN, ready(), Vec::new(), &[], ko)
        .await;
    let calls = room.fake.calls();
    let edit = calls.last().unwrap();
    assert!(edit.0.starts_with("edit"), "{calls:?}");
    assert!(!edit.1.contains("고정 안 됨"));
    for hour in 3..6 {
        room.at(START + hour * HOUR_MS, ready(), Vec::new(), &[], ko)
            .await;
    }
    assert_eq!(room.fake.count("pin"), 3, "pinned once, then left alone");
    assert_eq!(room.pin.lock().unwrap().refusals_logged, 1);
}

/// After a pin works, an unpin by hand ends the tries for the hub run.
#[tokio::test]
async fn hand_unpin_stops_the_tries() {
    let room = Room::new("ops-pin-unpinned");
    let ko = Language::Korean;
    let ready = || panel_with(40.0, HostState::Ready);
    *room.fake.shown.lock().unwrap() = Some(true);
    room.at(START, ready(), Vec::new(), &[], ko).await;
    assert_eq!(room.fake.count("pin"), 1);
    room.at(START + HOUR_MS, ready(), Vec::new(), &[], ko).await;
    assert_eq!(room.fake.count("check"), 1, "still pinned");
    *room.fake.shown.lock().unwrap() = Some(false);
    room.at(START + 2 * HOUR_MS, ready(), Vec::new(), &[], ko)
        .await;
    assert_eq!(room.fake.count("check"), 2);
    for hour in 3..8 {
        room.at(START + hour * HOUR_MS, ready(), Vec::new(), &[], ko)
            .await;
    }
    assert_eq!(room.fake.count("pin"), 1, "never pinned again");
    assert_eq!(room.fake.count("check"), 2, "not watched any more");
    let calls = room.fake.calls();
    assert!(calls.iter().all(|(_, body)| !body.contains("고정 안 됨")));
}

/// Busy and ready flapping for an hour changes only the panel: no alert is ever posted.
#[tokio::test]
async fn flapping_load_posts_nothing() {
    let room = Room::new("ops-flap");
    for minute in 0..60 {
        let (kind, load, state) = if minute % 2 == 0 {
            ("pressure.busy", 91.0, HostState::Busy)
        } else {
            ("pressure.ready", 61.0, HostState::Ready)
        };
        let now = START + minute * MIN;
        let e = event(kind, "host", now, Some(&format!(r#"{{"load":"{load}"}}"#)));
        room.at(now, panel_with(load, state), vec![e], &[], Language::Korean)
            .await;
    }
    assert_eq!(room.fake.count("create"), 1, "only the panel itself");
    assert!(room.fake.count("edit") <= 60);
    assert!(
        room.fake
            .calls()
            .iter()
            .all(|(_, t)| !t.contains("host busy") && !t.contains("pressure.")),
        "no raw event lines"
    );
}

/// Five minutes over the alert level make one alert, edited to resolved when it clears; a second
/// one within the hour is not posted; muted alerts are not posted either.
#[tokio::test]
async fn pressure_alert_resolves_in_place() {
    let room = Room::new("ops-alert");
    let ko = Language::Korean;
    let hot = || {
        panel_with(
            172.0,
            HostState::Alert(pressure::Causes {
                load: true,
                ..Default::default()
            }),
        )
    };
    let alert = event(
        "pressure.alert",
        "host",
        START,
        Some(r#"{"reasons":"load 172% above 150%","cause":"load"}"#),
    );
    room.at(START, hot(), vec![alert.clone()], &[], ko).await;
    let calls = room.fake.calls();
    let posts: Vec<&(String, String)> = calls
        .iter()
        .filter(|(c, t)| c.starts_with("create") && !t.contains("Cataly 상황판"))
        .collect();
    assert_eq!(posts.len(), 1, "{calls:?}");
    let body: Value = serde_json::from_str(&posts[0].1).unwrap();
    let embed = &body["embeds"][0];
    assert_eq!(embed["title"], "🔥 서버 부하가 5분 넘게 높아요");
    assert_eq!(embed["description"], "부하 172%");
    assert_eq!(embed["thumbnail"]["url"], "attachment://panel-thumb.jpg");
    assert!(embed.get("image").is_none(), "alerts are small");
    let since = format!("<t:{}:t>", (START - ALERT_AFTER_MS) / 1000);
    assert!(
        embed["fields"][0]["value"]
            .as_str()
            .unwrap()
            .contains(&since)
    );
    let alert_id = posts[0].0.trim_start_matches("create ").to_string();
    // The same alert again changes nothing.
    room.at(START + MIN, hot(), vec![alert], &[], ko).await;
    let calm = || panel_with(40.0, HostState::Ready);
    let clear = event("pressure.clear", "host", START + 9 * MIN, None);
    room.at(START + 9 * MIN, calm(), vec![clear], &[], ko).await;
    let edits: Vec<(String, String)> = room
        .fake
        .calls()
        .into_iter()
        .filter(|(c, _)| *c == format!("edit {alert_id}"))
        .collect();
    assert_eq!(edits.len(), 1);
    let body: Value = serde_json::from_str(&edits[0].1).unwrap();
    let title = body["embeds"][0]["title"].as_str().unwrap();
    assert!(title.starts_with("✅ 해결됨 · 🔥"), "{title}");
    let resolved_at = format!("<t:{}:t>", (START + 9 * MIN) / 1000);
    assert!(body.to_string().contains(&resolved_at));
    let creates = room.fake.count("create");
    // Within the hour a new pressure alert is not posted.
    let again = event("pressure.alert", "host", START + 20 * MIN, None);
    room.at(START + 20 * MIN, hot(), vec![again], &[], ko).await;
    assert_eq!(room.fake.count("create"), creates);
    // Muted: a usage alert opens no post, but the panel still says so.
    let mute = Mute {
        until_ms: Some(START + 2 * HOUR_MS),
    };
    docs::put(&room.store, STATE, MUTE_ID, &mute, None)
        .await
        .unwrap();
    let level = event(
        "quota.level",
        "anthropic#1/five_hour",
        START + 90 * MIN,
        Some(r#"{"provider":"anthropic","percent":"85"}"#),
    );
    room.at(START + 90 * MIN, calm(), vec![level], &[], ko)
        .await;
    assert_eq!(room.fake.count("create"), creates);
    let last = room.fake.calls().last().cloned().unwrap();
    assert!(last.0.starts_with("edit") && last.1.contains("🔕 알림 꺼짐"));
    assert!(last.1.contains("🔋 anthropic 사용량 85%"));
}

/// The text display of a recorded panel body that starts with `head`.
fn part(panel: &str, head: &str) -> String {
    let body: Value = serde_json::from_str(panel).unwrap();
    body["components"][0]["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["content"].as_str())
        .find(|c| c.starts_with(head))
        .unwrap()
        .to_string()
}

/// The report: 20 % load and 3 GB of disk free. The alert, the recent line, the host label and the
/// summary all say disk, never overload; between the job's ticks a disk that has recovered shows as
/// recovering, and the panel is green once the job has cleared the alert.
#[tokio::test]
async fn a_disk_alert_says_disk_and_clears() {
    let room = Room::new("ops-disk");
    let ko = Language::Korean;
    let limits = crate::config::owner::Pressure::default();
    let sample = |disk: f64| pressure::Sample {
        load_percent: Some(20.0),
        memory_free_percent: Some(75.0),
        headroom: pressure::Headroom::NoLimit,
        disk_free_gb: Some(disk),
        sessions: Some(0),
    };
    let at = |s: &pressure::Sample, alert: bool, cause: Option<&str>| {
        let mut p = panel_with(20.0, host_state(alert, true, cause, s, &limits));
        p.host.memory_free = s.memory_free_percent;
        p.host.disk_free_gb = s.disk_free_gb;
        p
    };
    let low = sample(3.0);
    let alert = event(
        "pressure.alert",
        "host",
        START,
        Some(r#"{"reasons":"free disk 3 GB below 50 GB","cause":"disk"}"#),
    );
    room.at(START, at(&low, true, Some("disk")), vec![alert], &[], ko)
        .await;
    let calls = room.fake.calls();
    let post = calls
        .iter()
        .find(|(c, t)| c.starts_with("create") && !t.contains("Cataly 상황판"))
        .unwrap();
    let body: Value = serde_json::from_str(&post.1).unwrap();
    assert_eq!(
        body["embeds"][0]["title"],
        "💾 디스크 여유가 5분 넘게 부족해요"
    );
    let panel = calls
        .iter()
        .rfind(|(_, t)| t.contains("Cataly 상황판"))
        .unwrap();
    let header = part(&panel.1, "-# Cataly 상황판");
    assert!(
        header.contains("\n## 🔴 확인이 필요해요\n디스크 여유 3 GB"),
        "{header}"
    );
    let host = part(&panel.1, "### 🖥️");
    assert!(
        host.contains("20% · 디스크 부족") && !host.contains("과부하"),
        "{host}"
    );
    let recent = part(&panel.1, "### 📮");
    assert!(
        recent.contains("💾 디스크 여유가 5분 넘게 부족해요") && !recent.contains("서버 부하"),
        "{recent}"
    );
    // Disk freed, the job not yet ticked: recovering, not a stale "disk".
    let freed = sample(120.0);
    let between = at(&freed, true, Some("disk"));
    assert_eq!(between.host.state, HostState::Recovering);
    assert_eq!(between.level(), Level::Watch);
    // A cause that is still there stays named; one that has passed is dropped.
    let mixed = pressure::Sample {
        memory_free_percent: Some(5.0),
        ..freed.clone()
    };
    assert_eq!(
        host_state(true, true, Some("disk,memory"), &mixed, &limits),
        HostState::Alert(pressure::Causes {
            memory: true,
            ..Default::default()
        })
    );
    // The job's next tick clears the alert: green.
    let clear = event("pressure.clear", "host", START + 2 * MIN, None);
    room.at(
        START + 2 * MIN,
        at(&freed, false, None),
        vec![clear],
        &[],
        ko,
    )
    .await;
    let calls = room.fake.calls();
    let panel = calls
        .iter()
        .rfind(|(_, t)| t.contains("Cataly 상황판"))
        .unwrap();
    let body: Value = serde_json::from_str(&panel.1).unwrap();
    assert_eq!(body["components"][0]["accent_color"], 0x002E_CC71, "green");
    assert!(part(&panel.1, "-# Cataly 상황판").ends_with("\n## 🟢 모두 정상"));
    assert!(
        calls
            .iter()
            .any(|(c, t)| c.starts_with("edit") && t.contains("✅ 해결됨 · 💾"))
    );
}

/// A job routed here that fails twice opens one alert, resolved when it works again; the English
/// variant reads in English.
#[tokio::test]
async fn job_failing_twice_alerts_once_and_resolves() {
    let room = Room::new("ops-jobs");
    let en = Language::English;
    let quiet = || panel_with(40.0, HostState::Ready);
    room.at(START, quiet(), Vec::new(), &[job("home", 1)], en)
        .await;
    assert_eq!(room.fake.count("create"), 1, "one failure is no alert");
    room.at(START + MIN, quiet(), Vec::new(), &[job("home", 2)], en)
        .await;
    room.at(START + 2 * MIN, quiet(), Vec::new(), &[job("home", 3)], en)
        .await;
    let calls = room.fake.calls();
    let alert = calls
        .iter()
        .find(|(c, t)| c.starts_with("create") && t.contains("Job failing: home"))
        .cloned()
        .unwrap();
    assert!(alert.1.contains("Failed 2 times in a row."));
    assert_eq!(room.fake.count("create"), 2);
    room.at(START + 3 * MIN, quiet(), Vec::new(), &[job("home", 0)], en)
        .await;
    let id = alert.0.trim_start_matches("create ");
    assert!(
        room.fake
            .calls()
            .iter()
            .any(|(c, t)| *c == format!("edit {id}") && t.contains("✅ Resolved · "))
    );
    let panel = room
        .fake
        .calls()
        .into_iter()
        .rfind(|(_, t)| t.contains("Cataly status"));
    assert!(panel.is_some_and(|(_, t)| t.contains("🔋 Usage")));
}

/// One request to the HTTP stand-in: method, path, content type and body.
type Request = (String, String, String, Vec<u8>);

/// A Discord stand-in over HTTP for [`Messages`]: a read of a message answers with `flags`, an edit
/// with the edited message; every request is recorded.
async fn discord(flags: u64) -> (Arc<Rest>, Arc<Mutex<Vec<Request>>>) {
    use http_body_util::{BodyExt as _, Full};
    use hyper::body::{Bytes, Incoming};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let log = Arc::clone(&log);
            let service = hyper::service::service_fn(move |req: hyper::Request<Incoming>| {
                let log = Arc::clone(&log);
                async move {
                    let (method, path) = (req.method().to_string(), req.uri().path().to_string());
                    let kind = req
                        .headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default()
                        .to_string();
                    let body = req.into_body().collect().await?.to_bytes().to_vec();
                    log.lock().unwrap().push((method, path.clone(), kind, body));
                    let id = path.rsplit('/').next().unwrap_or_default();
                    let reply = json!({ "id": id, "channel_id": "600", "flags": flags });
                    Ok::<_, hyper::Error>(hyper::Response::new(Full::new(Bytes::from(
                        reply.to_string(),
                    ))))
                }
            });
            tokio::spawn(
                hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), service),
            );
        }
    });
    let base = crate::relay::http::Base::parse(&format!("http://127.0.0.1:{port}")).unwrap();
    (Arc::new(Rest::new(base, "token", None).unwrap()), seen)
}

/// A panel posted as an embed by an older Cataly becomes Components V2 on its first edit: content
/// and embeds emptied, the banner uploaded again. Later edits, and edits of a message already V2,
/// are plain; alerts stay embeds.
#[tokio::test]
async fn an_embed_panel_becomes_components_v2_in_place() {
    let panel = render::panel(&render::tests::sample(), Language::Korean, "x").to_string();
    let (rest, seen) = discord(0).await;
    let v2 = Mutex::new(None);
    let messages = Messages {
        rest,
        now: START,
        v2: &v2,
    };
    messages.board_edit("600", "700", &panel).await.unwrap();
    let calls = seen.lock().unwrap().clone();
    let shape: Vec<(&str, &str)> = calls
        .iter()
        .map(|(m, p, _, _)| (m.as_str(), p.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            ("GET", "/channels/600/messages/700"),
            ("PATCH", "/channels/600/messages/700")
        ]
    );
    let (_, _, kind, body) = &calls[1];
    assert!(kind.starts_with("multipart/form-data"), "{kind}");
    let body = String::from_utf8_lossy(body);
    assert!(body.contains("filename=\"panel-banner.jpg\""));
    assert!(!body.contains("panel-thumb.jpg"));
    let payload = body
        .lines()
        .find(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .unwrap();
    assert_eq!(payload["flags"], render::COMPONENTS_V2);
    assert_eq!(payload["content"], Value::Null);
    assert_eq!(payload["embeds"], json!([]));
    assert_eq!(payload["attachments"][0]["filename"], "panel-banner.jpg");
    assert!(
        payload["components"][0]["components"][1]["content"]
            .as_str()
            .unwrap()
            .starts_with("-# Cataly 상황판 · 🕒 갱신 <t:1800000000:R>\n"),
        "stamped: {payload}"
    );
    assert_eq!(*v2.lock().unwrap(), Snowflake::parse("700"));
    // Known V2 now: the next edit is one plain JSON request.
    messages.board_edit("600", "700", &panel).await.unwrap();
    let calls = seen.lock().unwrap().clone();
    assert_eq!(calls.len(), 3);
    let (method, _, kind, body) = &calls[2];
    assert_eq!(
        (method.as_str(), kind.as_str()),
        ("PATCH", "application/json")
    );
    let body: Value = serde_json::from_slice(body).unwrap();
    assert!(body.get("embeds").is_none() && body.get("attachments").is_none());
    // An alert edit is never read first.
    let alert = render::alert("t", "d", 0, Level::Watch, Language::Korean).to_string();
    messages.board_edit("600", "701", &alert).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 4);

    // A message Discord reports as V2 (posted by this version before a restart): plain edits.
    let (rest, seen) = discord(render::COMPONENTS_V2).await;
    let v2 = Mutex::new(None);
    let messages = Messages {
        rest,
        now: START,
        v2: &v2,
    };
    messages.board_edit("600", "700", &panel).await.unwrap();
    messages.board_edit("600", "700", &panel).await.unwrap();
    let calls = seen.lock().unwrap().clone();
    let shape: Vec<(&str, &str)> = calls
        .iter()
        .map(|(m, _, k, _)| (m.as_str(), k.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            ("GET", ""),
            ("PATCH", "application/json"),
            ("PATCH", "application/json")
        ],
        "read once per hub run"
    );
}

/// The shapes stock OMP 19.2.1 printed on the owner's machine (account fields left out): every
/// provider shows by the name OMP reports, the extension provider `devin` included.
const OMP_19_2_1: &str = r#"{"generatedAt":1795660240551,"reports":[
  {"provider":"openai-codex","fetchedAt":1795660096970,"limits":[{"id":"openai-codex:primary","label":"7 days",
    "scope":{"provider":"openai-codex","windowId":"7d","shared":true},
    "window":{"id":"7d","label":"7 days","durationMs":604800000,"resetsAt":1795757995000},
    "amount":{"used":100,"limit":100,"remaining":0,"usedFraction":1,"remainingFraction":0,"unit":"percent"},"status":"exhausted"}]},
  {"provider":"anthropic","fetchedAt":1795660229304,"limits":[
    {"id":"anthropic:5h","label":"Claude 5 Hour","scope":{"provider":"anthropic","windowId":"5h","shared":true},
      "window":{"id":"5h","label":"5 Hour","durationMs":18000000,"resetsAt":1795677600000},
      "amount":{"used":6,"limit":100,"remaining":94,"usedFraction":0.06,"remainingFraction":0.94,"unit":"percent"},"status":"ok"},
    {"id":"anthropic:7d","label":"Claude 7 Day","scope":{"provider":"anthropic","windowId":"7d","shared":true},
      "window":{"id":"7d","label":"7 Day","durationMs":604800000,"resetsAt":1795834800000},
      "amount":{"used":83,"limit":100,"remaining":17,"usedFraction":0.83,"remainingFraction":0.17,"unit":"percent"},"status":"ok"},
    {"id":"anthropic:7d:fable","label":"Claude 7 Day (Fable)","scope":{"provider":"anthropic","windowId":"7d","tier":"fable"},
      "window":{"id":"7d","label":"7 Day","durationMs":604800000,"resetsAt":1795834800000},
      "amount":{"used":20,"limit":100,"remaining":80,"usedFraction":0.2,"remainingFraction":0.8,"unit":"percent"},"status":"ok"}]},
  {"provider":"devin","limits":[{"id":"devin:quota:weekly","label":"Weekly Quota",
    "scope":{"provider":"devin","tier":"Max","windowId":"7d"},
    "window":{"id":"7d","label":"Weekly Quota","durationMs":604800000,"resetsAt":1795939200000},
    "amount":{"used":100,"limit":100,"remaining":0,"usedFraction":1,"remainingFraction":0,"unit":"percent"},"status":"exhausted"}]}],
  "accountsWithoutUsage":[],"disabledCredentials":[],"capacity":{}}"#;

/// The 0.1.3 panel on the owner's machine: the lead live on anthropic, `openai-codex` and `devin`
/// spent.
#[test]
fn the_live_omp_usage_renders_named_providers_and_green() {
    let usage = crate::omp::usage::parse_usage(OMP_19_2_1.as_bytes()).unwrap();
    let limits = worst_per_provider(&usage.limits);
    let shown: Vec<(&str, Option<f64>)> = limits
        .iter()
        .map(|l| (l.provider.as_str(), l.percent))
        .collect();
    assert_eq!(
        shown,
        [
            ("openai-codex", Some(100.0)),
            ("anthropic", Some(83.0)),
            ("devin", Some(100.0)),
        ]
    );
    let mut p = render::tests::sample();
    p.limits = Some(limits);
    p.people = People {
        lead: render::LeadState::Idle,
        model: Some("anthropic/claude-opus-5-5".into()),
        running: 0,
        waiting: 0,
        models: vec!["anthropic/claude-opus-5-5".into()],
        workers: Vec::new(),
    };
    p.host.sessions = p.people.models.len();
    for (lang, words) in [
        (
            Language::Korean,
            [
                "🟢 모두 정상",
                "세션 1/20",
                "**devin** `▰▰▰▰▰▰▰▰` 100% · 리셋 <t:1795939200:R>",
            ],
        ),
        (
            Language::English,
            [
                "🟢 All fine",
                "Sessions 1/20",
                "**devin** `▰▰▰▰▰▰▰▰` 100% · resets <t:1795939200:R>",
            ],
        ),
    ] {
        let body = render::panel(&p, lang, "0.1.4");
        assert_eq!(body["components"][0]["accent_color"], 0x002E_CC71, "green");
        let text = body.to_string();
        for want in words {
            assert!(text.contains(want), "{want} in {text}");
        }
        assert!(!text.contains("unknown"), "{text}");
    }
}

#[test]
fn picked_keeps_hidden_channels_a_watched_home_and_watched_others() {
    let id = |n: u64| Snowflake::parse(&(600 + n).to_string()).unwrap();
    let settings = |channels: &[u64], home: Option<u64>| DiscordSettings {
        channels: channels.iter().map(|n| id(*n)).collect(),
        home: home.map(id),
        ..DiscordSettings::default()
    };
    let pick = |channels: &[u64], home: Option<u64>, kept: usize| Picked {
        channels: channels.iter().map(|n| id(*n)).collect(),
        home: home.map(id),
        others: None,
        kept,
    };
    // One channel, home unset: two chosen make the current home explicit.
    assert_eq!(
        picked(&settings(&[1], None), &[id(1), id(2)]),
        pick(&[1, 2], Some(1), 0)
    );
    // The current home dropped: the first chosen channel; duplicates are dropped.
    assert_eq!(
        picked(&settings(&[1, 2], Some(1)), &[id(3), id(2), id(3)]),
        pick(&[3, 2], Some(3), 0)
    );
    // A home still watched stays; one channel left needs no home.
    assert_eq!(
        picked(&settings(&[1, 2], Some(2)), &[id(2)]),
        pick(&[2], None, 0)
    );
    assert_eq!(picked(&settings(&[1], None), &[id(2)]), pick(&[2], None, 0));
    // Channels past the picker's 25 are kept after the chosen ones.
    let many: Vec<u64> = (0..27).collect();
    assert_eq!(
        picked(&settings(&many, Some(0)), &[id(5)]),
        pick(&[5, 25, 26], Some(5), 2)
    );
    // A dropped channel leaves `others`; a watched one stays; untouched `others` is not written.
    let mut now = settings(&[1, 2, 3], Some(1));
    now.others = vec![id(2), id(3)];
    assert_eq!(picked(&now, &[id(1), id(3)]).others, Some(vec![id(3)]));
    assert_eq!(picked(&now, &[id(1), id(2), id(3)]).others, None);
}
