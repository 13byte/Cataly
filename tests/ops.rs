//! The ops room through the real hub and a fake Discord: the panel is one Components V2 message
//! created with its banner and pinned; its buttons answer the owner only; events routed to the
//! room are never posted as plain lines.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod support;

use std::time::Duration;

use serde_json::{Value, json};
use support::TestHub;
use support::discord::{BOT, FakeDiscord, Seen};

const OWNER: &str = "400000000000000001";
const OTHER: &str = "400000000000000002";
const CH: &str = "600000000000000001";
const OPS: &str = "600000000000000002";
const WAIT: Duration = Duration::from_secs(30);
/// The message flag of a Components V2 message.
const COMPONENTS_V2: u64 = 1 << 15;

fn hub(fake: &FakeDiscord, language: &str) -> TestHub {
    let hub = TestHub::new("");
    let omp = hub.install_fake("omp");
    let token = hub.private_file("token", "fake-token");
    fake.channel(CH, 0, None);
    fake.channel(OPS, 0, None);
    let probe = support::probe(
        "ping",
        r#"["printf", "pong"]"#,
        "destinations = [\"cataly-ops\"]\n",
    );
    hub.write_config(&format!(
        "[hub]\nlanguage = \"{language}\"\n[omp]\npath = \"{}\"\n{}\n\
         [destinations.cataly-ops]\nkind = \"discord\"\nchannel = \"{OPS}\"\n\n{probe}",
        omp.display(),
        fake.config(&token, OWNER, &[CH])
    ));
    hub
}

fn panel(fake: &FakeDiscord) -> Seen {
    fake.wait(WAIT, |f| {
        f.creates()
            .into_iter()
            .find(|c| c.path == format!("/channels/{OPS}/messages"))
    })
}

/// `n` workers in the hub's config, behind a fake `ssh` that reaches none of them.
fn with_workers(hub: &mut TestHub, n: usize) {
    hub.install_fake("ssh");
    let path = std::env::join_paths(
        std::iter::once(hub.root.join("bin"))
            .chain(std::env::split_paths(&support::path_without_omp())),
    )
    .unwrap();
    hub.env.push(("PATH".into(), path.into()));
    let config = std::fs::read_to_string(hub.config_path()).unwrap();
    let mut workers = String::new();
    for i in 1..=n {
        use std::fmt::Write as _;
        let _ = write!(workers, "\n[workers.w{i}]\ndestination = \"dev@w{i}\"\n");
    }
    hub.write_config(&format!("{config}{workers}"));
}

/// The custom IDs of the panel's section buttons, top to bottom.
fn accessories(created: &Seen) -> Vec<&str> {
    created.body["components"][0]["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["type"] == 9)
        .map(|p| p["accessory"]["custom_id"].as_str().unwrap())
        .collect()
}

/// The panel's message once the hub has pinned it, which it does only after recording it.
fn pinned(fake: &FakeDiscord) -> String {
    let message = fake
        .bot_messages(OPS)
        .first()
        .and_then(|m| m["id"].as_str().map(str::to_string))
        .unwrap();
    fake.wait(WAIT, |f| {
        f.calls("PUT", &format!("/channels/{OPS}/messages/pins/{message}"))
            .into_iter()
            .next()
    });
    message
}

/// The interaction answers so far.
fn answers(fake: &FakeDiscord) -> Vec<Value> {
    fake.calls("POST", "/callback")
        .into_iter()
        .map(|s| s.body)
        .collect()
}

fn press(fake: &FakeDiscord, user: &str, message: &str, id: &str) -> Value {
    let before = answers(fake).len();
    fake.press(user, OPS, message, id);
    fake.wait(WAIT, |f| answers(f).get(before).cloned())
}

#[test]
fn the_panel_is_one_pinned_message_with_owner_only_buttons() {
    let fake = FakeDiscord::start();
    let mut hub = hub(&fake, "ko");
    hub.start();
    let created = panel(&fake);
    let names: Vec<&str> = created.files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["panel-banner.jpg"]);
    assert!(created.files.iter().all(|(_, size)| *size > 1000));
    assert_eq!(created.body["flags"], COMPONENTS_V2);
    assert!(created.body["embeds"].is_null() && created.body["content"].is_null());
    let container = &created.body["components"][0];
    assert_eq!(container["type"], 17);
    assert_eq!(
        container["components"][0]["items"][0]["media"]["url"],
        "attachment://panel-banner.jpg"
    );
    let header = container["components"][1]["content"].as_str().unwrap();
    assert!(
        header.starts_with("-# Cataly 상황판 · 🕒 갱신 <t:"),
        "the update time: {header}"
    );
    assert_eq!(
        created.body["attachments"][0]["filename"],
        "panel-banner.jpg"
    );
    assert_eq!(created.body["enforce_nonce"], true);
    let message = pinned(&fake);
    fake.wait_connections(1, WAIT);
    hub.until(WAIT, || {
        (hub.json(&["discord", "status", "--json"])["healthy"] == true).then_some(())
    });
    // Someone else's press gets the ephemeral refusal and changes nothing.
    let refused = press(&fake, OTHER, &message, "ops:mute");
    assert_eq!(refused["type"], 4);
    assert_eq!(refused["data"]["flags"], 64);
    assert_eq!(
        refused["data"]["content"],
        "이 버튼은 주인님만 누를 수 있어요."
    );
    // The owner's presses: the usage table, a refresh too soon, the mute.
    let usage = press(&fake, OWNER, &message, "ops:usage");
    assert_eq!(usage["data"]["flags"], 64 | COMPONENTS_V2);
    assert!(
        usage["data"]["components"][0]["components"][0]["content"]
            .as_str()
            .unwrap()
            .starts_with("## 📊 사용량 자세히")
    );
    let soon = press(&fake, OWNER, &message, "ops:refresh");
    assert!(
        soon["data"]["content"]
            .as_str()
            .unwrap()
            .starts_with("⏳ 방금 갱신했어요."),
        "{soon}"
    );
    let mute = press(&fake, OWNER, &message, "ops:mute");
    assert!(
        mute["data"]["content"]
            .as_str()
            .unwrap()
            .starts_with("🔕 1시간 동안 알림을 끌게요"),
        "{mute}"
    );
    // The probe's events went to the panel, not into the room as lines.
    hub.until(WAIT, || {
        hub.events()
            .iter()
            .any(|e| e["kind"] == "probe.fired")
            .then_some(())
    });
    let room: Vec<Seen> = fake
        .creates()
        .into_iter()
        .filter(|c| c.path == format!("/channels/{OPS}/messages"))
        .collect();
    assert!(room.iter().all(|c| c.body["content"].is_null()), "{room:?}");
    assert_eq!(room.len(), 1, "one panel, no alert for a probe");
    assert!(hub.stop().success());
}

#[test]
fn the_panel_speaks_english_when_asked() {
    let fake = FakeDiscord::start();
    let mut hub = hub(&fake, "en");
    hub.start();
    let created = panel(&fake);
    let parts = created.body["components"][0]["components"]
        .as_array()
        .unwrap();
    assert!(
        parts[1]["content"]
            .as_str()
            .unwrap()
            .starts_with("-# Cataly status · 🕒 updated ")
    );
    // The details button beside the usage, then the row of actions.
    let usage = parts.iter().find(|p| p["type"] == 9).unwrap();
    assert_eq!(usage["accessory"]["label"], "Details");
    assert_eq!(usage["accessory"]["custom_id"], "ops:usage");
    let row = parts.iter().find(|p| p["type"] == 1).unwrap();
    let labels: Vec<(&str, &str)> = row["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["label"].as_str().unwrap(),
                b["custom_id"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        labels,
        [
            ("Refresh", "ops:refresh"),
            ("Mute 1 hour", "ops:mute"),
            ("Watched channels", "ops:watch")
        ]
    );
    assert!(hub.stop().success());
}

/// A reload that moves the room posts the panel there right away, not at the panel's next 30 s
/// tick. No job runs, so no event wakes the panel instead.
#[test]
fn a_reload_that_moves_the_room_posts_the_panel_at_once() {
    const MOVED: &str = "600000000000000003";
    let fake = FakeDiscord::start();
    let mut hub = hub(&fake, "ko");
    fake.channel(MOVED, 0, None);
    let config = std::fs::read_to_string(hub.config_path()).unwrap();
    let (config, _probe) = config.split_once("[jobs.ping]").unwrap();
    hub.write_config(config);
    hub.start();
    panel(&fake);
    hub.write_config(&config.replace(
        &format!("channel = \"{OPS}\""),
        &format!("channel = \"{MOVED}\""),
    ));
    assert!(hub.cli(&["config", "reload"]).status.success());
    fake.wait(Duration::from_secs(10), |f| {
        f.creates()
            .into_iter()
            .find(|c| c.path == format!("/channels/{MOVED}/messages"))
    });
    assert!(hub.stop().success());
}

/// The embed panel of a Cataly before 0.2.9 is deleted, with its record, once the Components V2
/// panel is up: a rolled-back hub then posts its own panel instead of editing the V2 one.
#[test]
fn the_embed_panel_of_an_older_hub_is_deleted() {
    const OLD: &str = "700000000000000077";
    let fake = FakeDiscord::start();
    let mut hub = hub(&fake, "ko");
    hub.start();
    panel(&fake);
    // A hub stopped before it recorded the panel would leave the create uncertain, never posted
    // again: the next hub then keeps no panel and so deletes no embed.
    pinned(&fake);
    assert!(hub.stop().success());
    fake.put(FakeDiscord::message(OPS, 700_000_000_000_000_077, BOT, ""));
    let db = rusqlite::Connection::open(hub.state().join("cataly.db")).unwrap();
    let old = format!("ops:{OPS}");
    let doc = json!({
        "message": OLD, "state": null, "body": "{\"embeds\":[]}", "at_ms": 1, "attempts": 1
    });
    db.execute(
        "INSERT INTO coord (kind,id,version,at_ms,doc) VALUES ('board',?1,1,1,?2)",
        [&old, &doc.to_string()],
    )
    .unwrap();
    hub.start();
    fake.wait(WAIT, |f| {
        f.calls("DELETE", &format!("/messages/{OLD}")).pop()
    });
    assert!(fake.bot_messages(OPS).iter().all(|m| m["id"] != OLD));
    // The old record goes with it.
    let left = || -> i64 {
        db.query_row(
            "SELECT count(*) FROM coord WHERE kind = 'board' AND id = ?1",
            [&old],
            |row| row.get(0),
        )
        .unwrap()
    };
    fake.wait(WAIT, |_| (left() == 0).then_some(()));
    assert!(hub.stop().success());
    let panels = fake
        .creates()
        .into_iter()
        .filter(|c| c.body["flags"] == COMPONENTS_V2)
        .count();
    assert_eq!(panels, 1, "the V2 panel is kept, not posted again");
}

/// The first panel already shows the lead, the lanes and every worker when the hub wires them only
/// once the panel task waits for them, as on a loaded host.
#[test]
fn the_first_panel_shows_the_people_the_hub_wires_late() {
    let fake = FakeDiscord::start();
    let mut hub = hub(&fake, "en");
    with_workers(&mut hub, 2);
    hub.env.push(("CATALY_FAULT".into(), "people_late".into()));
    hub.start();
    let created = panel(&fake);
    assert_eq!(
        accessories(&created),
        ["ops:worker:w1", "ops:worker:w2", "ops:usage"]
    );
    let texts: Vec<&str> = created.body["components"][0]["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["content"].as_str())
        .collect();
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("### 👥 Lead and lanes\nLead: ")),
        "{texts:?}"
    );
    assert!(hub.stop().success());
}

/// Each shown worker has its own details button, the rest one select. Only the owner's press or
/// choice is answered, from what the hub knows; the owner's also starts the worker's check.
#[test]
fn worker_details_answer_the_owner_only() {
    let fake = FakeDiscord::start();
    let mut hub = hub(&fake, "ko");
    with_workers(&mut hub, 6);
    hub.start();
    let created = panel(&fake);
    assert_eq!(
        accessories(&created),
        [
            "ops:worker:w1",
            "ops:worker:w2",
            "ops:worker:w3",
            "ops:worker:w4",
            "ops:workers",
            "ops:usage"
        ]
    );
    let message = fake
        .bot_messages(OPS)
        .first()
        .and_then(|m| m["id"].as_str().map(str::to_string))
        .unwrap();
    fake.wait_connections(1, WAIT);
    hub.until(WAIT, || {
        (hub.json(&["discord", "status", "--json"])["healthy"] == true).then_some(())
    });
    let pick = |user: &str, values: &[&str]| {
        let before = answers(&fake).len();
        let data = json!({"component_type": 3, "custom_id": "ops:worker-pick", "values": values});
        fake.interact(user, OPS, &message, 3, &data);
        fake.wait(WAIT, |f| answers(f).get(before).cloned())
    };
    let heading = |answer: &Value| {
        answer["data"]["components"][0]["components"][0]["content"]
            .as_str()
            .unwrap()
            .to_string()
    };
    // Someone else's press and choice get the refusal.
    for refused in [
        press(&fake, OTHER, &message, "ops:worker:w1"),
        press(&fake, OTHER, &message, "ops:workers"),
        pick(OTHER, &["w6"]),
    ] {
        assert_eq!(refused["data"]["flags"], 64);
        assert_eq!(
            refused["data"]["content"],
            "이 버튼은 주인님만 누를 수 있어요."
        );
    }
    let details = press(&fake, OWNER, &message, "ops:worker:w1");
    assert_eq!(details["data"]["flags"], 64 | COMPONENTS_V2);
    assert_eq!(heading(&details), "## 🛰️ w1");
    let facts = details["data"]["components"][0]["components"][2]["content"]
        .as_str()
        .unwrap();
    assert!(
        facts.starts_with("상태: ") && facts.contains("\nCataly: 모름\n"),
        "{facts}"
    );
    let picker = press(&fake, OWNER, &message, "ops:workers");
    let values: Vec<&str> = picker["data"]["components"][0]["components"][0]["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["value"].as_str().unwrap())
        .collect();
    assert_eq!(values, ["w5", "w6"]);
    assert_eq!(heading(&pick(OWNER, &["w6"])), "## 🛰️ w6");
    // The owner's press checked w1: the fake `ssh` was asked to reach it.
    hub.until(WAIT, || {
        std::fs::read_to_string(hub.root.join("bin/ssh-data/log"))
            .unwrap_or_default()
            .contains("dev@w1:22")
            .then_some(())
    });
    assert!(hub.stop().success());
}

/// While the lead runs on a fallback, the panel's lead line names the configured model, then the
/// fallback and why.
#[test]
fn the_panel_names_the_lead_fallback_and_why() {
    let fake = FakeDiscord::start();
    let mut hub = hub(&fake, "ko");
    for f in ["rpc", "turns"] {
        hub.fixture("omp", f, Some(""));
    }
    hub.fixture(
        "omp",
        "fallback",
        Some("Refusal (cyber): Cyber safeguards flagged this message."),
    );
    let work = hub.root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let config = std::fs::read_to_string(hub.config_path()).unwrap();
    hub.write_config(&format!(
        "{config}\n[lead]\nmodel = \"fake/primary\"\ncwd = \"{}\"\n",
        work.display()
    ));
    hub.start();
    hub.until(WAIT, || {
        let v = hub.json(&["lead", "status", "--json"]);
        (v["phase"] == "live" && v["session"]["status"] == "idle").then_some(())
    });
    assert!(
        hub.cli(&["lead", "send", "FALLBACK please"])
            .status
            .success()
    );
    // The panel is checked every 30 s and edited at most once a minute.
    let want = "리드: 대기 · primary (대체 중: backup, Refusal (cyber))\\n";
    fake.wait(Duration::from_secs(120), |f| {
        f.seen().into_iter().find(|s| {
            s.path.starts_with(&format!("/channels/{OPS}/messages"))
                && s.body.to_string().contains(want)
        })
    });
    assert!(hub.stop().success());
}
