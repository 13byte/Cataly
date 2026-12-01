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

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use serde_json::{Value, json};
use support::TestHub;
use support::discord::{APP, BOT, FakeDiscord, GUILD, Gw, Seen};

const OWNER: &str = "400000000000000001";
const OTHER: &str = "400000000000000002";
const CH: &str = "600000000000000001";
const OPS: &str = "600000000000000002";
const LANE: &str = "model-lane";
const PRIMARY: &str = "fake/primary";
const RECOMMENDED: &str = "fake/second:high";
const LITERAL: &str = "ollama/qwen:14b";
const WAIT: Duration = Duration::from_secs(30);
const EPHEMERAL: u64 = 1 << 6;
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
        "[hub]\nlanguage = \"{language}\"\n[omp]\npath = \"{}\"\n{}guild = \"{GUILD}\"\n\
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

fn callback(fake: &FakeDiscord, send: impl FnOnce()) -> Seen {
    let before = fake.calls("POST", "/callback").len();
    send();
    fake.wait(WAIT, |f| {
        f.calls("POST", "/callback").into_iter().nth(before)
    })
}

fn press(fake: &FakeDiscord, user: &str, message: &str, id: &str) -> Value {
    callback(fake, || fake.press(user, OPS, message, id)).body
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
            ("Watched channels", "ops:watch"),
            ("Models", "ops:model")
        ]
    );
    assert!(hub.stop().success());
}

fn model_hub(fake: &FakeDiscord) -> TestHub {
    let mut hub = hub(fake, "en");
    for fixture in ["rpc", "turns"] {
        hub.fixture("omp", fixture, Some(""));
    }
    hub.fixture("omp", "literal", Some(LITERAL));
    let roles = json!({"key": "modelRoles", "value": {"default": RECOMMENDED}});
    hub.fixture("omp", "model-roles.json", Some(&roles.to_string()));
    let work = hub.root.join("work");
    std::fs::create_dir(&work).unwrap();
    let config = std::fs::read_to_string(hub.config_path()).unwrap();
    let cwd = work.display();
    hub.write_config(&format!(
        "{config}\n[lead]\nmodel = \"{PRIMARY}\"\ncwd = \"{cwd}\"\nidle_sleep = \"0s\"\n\
         [lanes]\nmodel = \"{PRIMARY}\"\ncwd = \"{cwd}\"\n"
    ));
    std::fs::set_permissions(
        hub.config_path().parent().unwrap(),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    hub.start();
    hub.until(WAIT, || {
        (hub.json(&["lead", "status", "--json"])["phase"] == "live").then_some(())
    });
    let params = json!({
        "key": LANE, "title": "Model controls", "brief": "Do the work.",
        "checks": [{"kind": "command", "argv": ["true"]}]
    });
    hub.json(&["lane", "open", "--json", "--params", &params.to_string()]);
    hub
}

fn live_model_panel(hub: &TestHub, fake: &FakeDiscord) -> String {
    hub.until(WAIT, || {
        let lead = hub.json(&["lead", "status", "--json"]);
        let lanes = hub.json(&["lane", "list", "--json"]);
        let discord = hub.json(&["discord", "status", "--json"]);
        (lead["phase"] == "live"
            && discord["healthy"] == true
            && lanes.as_array().unwrap().iter().any(|lane| {
                lane["key"] == LANE && lane["live"] == true && lane["session_id"].is_string()
            }))
        .then_some(())
    });
    fake.wait(WAIT, |f| {
        f.bot_messages(OPS)
            .into_iter()
            .find(|message| message["flags"] == COMPONENTS_V2)
            .and_then(|message| message["id"].as_str().map(str::to_owned))
    })
}

fn stored_lane(hub: &TestHub) -> Value {
    let db = rusqlite::Connection::open_with_flags(
        hub.state().join("cataly.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let record: String = db
        .query_row("SELECT record FROM lanes WHERE key = ?1", [LANE], |row| {
            row.get(0)
        })
        .unwrap();
    serde_json::from_str(&record).unwrap()
}

fn component<'a>(message: &'a Value, custom_id: &str) -> &'a Value {
    message["components"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row["components"].as_array().into_iter().flatten())
        .find(|part| part["custom_id"] == custom_id)
        .unwrap_or_else(|| panic!("missing {custom_id} in {message}"))
}

fn interaction_token(answer: &Seen) -> &str {
    answer.path.rsplit('/').nth(1).unwrap()
}

fn assert_private(message: &Value) {
    let flags = message["flags"].as_u64().unwrap_or_default();
    assert_ne!(flags & EPHEMERAL, 0, "message is not private: {message}");
}

fn targets(fake: &FakeDiscord, panel: &str) -> Value {
    let opened = callback(fake, || fake.press(OWNER, OPS, panel, "ops:model"));
    assert_eq!(opened.body["type"], 4, "{opened:?}");
    assert_private(&opened.body["data"]);
    let menu = fake.original(interaction_token(&opened)).unwrap();
    assert_eq!(component(&menu, "ops:model:target")["type"], 3);
    menu
}

fn target_handle<'a>(menu: &'a Value, label: &str) -> &'a str {
    component(menu, "ops:model:target")["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["label"] == label)
        .unwrap_or_else(|| panic!("missing session {label}: {menu}"))["value"]
        .as_str()
        .unwrap()
}

fn original_path(token: &str) -> String {
    format!("/webhooks/{APP}/{token}/messages/@original")
}

fn original_edit(fake: &FakeDiscord, source: &Value, answer: &Seen) -> Value {
    let token = interaction_token(answer);
    let path = original_path(token);
    let edit = fake.wait(WAIT, |f| {
        f.calls("PATCH", &path).into_iter().find(|request| request.path == path)
    });
    assert!(edit.authorization.is_none(), "webhook uses its interaction token");
    let original = fake.original(token).unwrap();
    assert_eq!(original["id"], source["id"]);
    assert_private(&original);
    original
}

fn choices(fake: &FakeDiscord, menu: &Value, handle: &str) -> Value {
    let message = menu["id"].as_str().unwrap();
    let data = json!({"component_type": 3, "custom_id": "ops:model:target", "values": [handle]});
    let deferred = callback(fake, || fake.interact(OWNER, OPS, message, 3, &data));
    assert_eq!(deferred.body["type"], 6, "{deferred:?}");
    let choices = original_edit(fake, menu, &deferred);
    assert_eq!(
        component(&choices, &format!("ops:model:type:{handle}"))["type"],
        2
    );
    choices
}

fn manual_model(fake: &FakeDiscord, choices: &Value, handle: &str, selector: &str) -> Value {
    let message = choices["id"].as_str().unwrap();
    let modal = press(fake, OWNER, message, &format!("ops:model:type:{handle}"));
    assert_eq!(modal["type"], 9, "{modal}");
    let data = &modal["data"];
    assert_eq!(data["custom_id"], format!("ops:model:submit:{handle}"));
    let label = &data["components"][0];
    assert_eq!(label["type"], 18);
    let input = &label["component"];
    assert_eq!(input["type"], 4);
    assert_eq!(input["custom_id"], "model");
    json!({"custom_id": data["custom_id"], "components": [{"type": 18,
        "component": {"type": 4, "custom_id": input["custom_id"], "value": selector}}]})
}

fn applied(fake: &FakeDiscord, menu: &Value, answer: &Seen, model: &str) {
    assert_eq!(answer.body["type"], 7, "{answer:?}");
    assert_eq!(answer.body["data"]["components"], json!([]), "{answer:?}");
    let result = original_edit(fake, menu, answer);
    let text = result["content"].as_str().unwrap();
    assert!(text.contains(&format!("now uses {model}")), "{result}");
    assert_eq!(result["components"], json!([]));
}

#[test]
fn models_picker_changes_only_the_lead_and_persists_the_selection() {
    let fake = FakeDiscord::start();
    let mut hub = model_hub(&fake);
    let panel = live_model_panel(&hub, &fake);
    let targets = targets(&fake, &panel);
    let lead = target_handle(&targets, "Lead");
    let lane = target_handle(&targets, &format!("Lane {LANE}"));
    let original_lead = hub.json(&["lead", "status", "--json"]);
    assert_eq!(lead, original_lead["session"]["handle"].as_str().unwrap());
    assert_eq!(lane, stored_lane(&hub)["handle"].as_str().unwrap());
    assert_ne!(lead, lane);

    let choices = choices(&fake, &targets, lead);
    let picker = component(&choices, &format!("ops:model:pick:{lead}"));
    assert_eq!(picker["type"], 3);
    assert_eq!(picker["max_values"], 1);
    let recommended = picker["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["value"] == RECOMMENDED)
        .unwrap_or_else(|| panic!("configured OMP role missing: {picker}"));
    let data = json!({"component_type": 3, "custom_id": picker["custom_id"],
        "values": [recommended["value"]]});
    let message = choices["id"].as_str().unwrap();
    let before = std::fs::read_to_string(hub.config_path()).unwrap();
    let pick = |id: &str, token: &str, (user, application, room, guild): (&str, &str, &str, &str)| {
        callback(&fake, || {
            fake.gw(Gw::Dispatch("INTERACTION_CREATE", json!({
                "id": id, "token": token, "application_id": application, "channel_id": room,
                "guild_id": guild, "type": 3, "data": data, "message": {"id": message},
                "member": {"user": {"id": user}}
            })));
        })
    };
    for (n, (guard, actor)) in [
        ("owner", (OTHER, APP, OPS, GUILD)),
        ("application", (OWNER, "500000000000000099", OPS, GUILD)),
        ("room", (OWNER, APP, CH, GUILD)),
        ("guild", (OWNER, APP, OPS, "500000000000000098")),
    ]
    .into_iter()
    .enumerate()
    {
        let refused = pick(&format!("73000000000000000{n}"), &format!("denied-{n}"), actor);
        assert_eq!(refused.body["type"], 4, "{guard}: {refused:?}");
        assert_private(&refused.body["data"]);
        assert!(
            refused.body["data"]["components"].is_null(),
            "{guard}: {refused:?}"
        );
    }

    let id = "730000000000000004";
    let token = "apply-lead";
    let ack = fake.hold("POST", &format!("/interactions/{id}/{token}/callback"));
    let patch = fake.hold("PATCH", &original_path(token));
    let answer = pick(id, token, (OWNER, APP, OPS, GUILD));
    let cleared = fake.original(token).unwrap();
    assert_eq!(cleared["id"], message);
    assert_eq!(cleared["components"], json!([]));
    assert_eq!(std::fs::read_to_string(hub.config_path()).unwrap(), before);
    assert_eq!(
        hub.json(&["lead", "status", "--json"])["session"]["model"],
        PRIMARY
    );
    drop(ack);
    applied(&fake, &choices, &answer, RECOMMENDED);
    let changed = hub.json(&["lead", "status", "--json"]);
    assert_eq!(changed["session"]["handle"], lead);
    assert_eq!(changed["session"]["model"], "fake/second");
    let config = std::fs::read_to_string(hub.config_path()).unwrap();
    let config: toml::Value = toml::from_str(&config).unwrap();
    assert_eq!(config["lead"]["model"].as_str(), Some("fake/second"));
    assert_eq!(config["lead"]["thinking"].as_str(), Some("high"));
    assert_eq!(stored_lane(&hub)["model"], PRIMARY);
    drop(patch);
    assert!(hub.stop().success());
}

#[test]
fn models_modal_pins_the_lane_and_refuses_its_pre_restart_handle() {
    let fake = FakeDiscord::start();
    let mut hub = model_hub(&fake);
    let panel = live_model_panel(&hub, &fake);
    let label = format!("Lane {LANE}");
    let menu = targets(&fake, &panel);
    let handle = target_handle(&menu, &label);
    let chosen = choices(&fake, &menu, handle);
    let data = manual_model(&fake, &chosen, handle, LITERAL);
    let message = chosen["id"].as_str().unwrap();
    let answer = callback(&fake, || fake.interact(OWNER, OPS, message, 5, &data));
    applied(&fake, &chosen, &answer, LITERAL);
    let pinned = stored_lane(&hub);
    assert_eq!(pinned["model"], LITERAL);
    assert!(
        pinned["thinking"].is_null(),
        "a literal colon remains part of the model ID"
    );
    assert_eq!(pinned["handle"], handle);
    assert_eq!(
        hub.json(&["lead", "status", "--json"])["session"]["model"],
        PRIMARY
    );

    // Leave a fresh modal open while the hub restarts and restores the lane on its existing file.
    let menu = targets(&fake, &panel);
    let old_handle = target_handle(&menu, &label);
    let chosen = choices(&fake, &menu, old_handle);
    assert!(chosen["content"].as_str().unwrap().contains(LITERAL), "{chosen}");
    let stale = manual_model(&fake, &chosen, old_handle, RECOMMENDED);
    let stale_message = chosen["id"].as_str().unwrap();
    assert!(hub.stop().success());
    hub.start();
    let panel = live_model_panel(&hub, &fake);
    let menu = targets(&fake, &panel);
    let replacement = target_handle(&menu, &label);
    assert_ne!(replacement, old_handle);
    let resumed = hub.until(WAIT, || {
        let record = stored_lane(&hub);
        (record["handle"] == replacement).then_some(record)
    });
    assert_eq!(resumed["session_file"], pinned["session_file"]);

    let refused = callback(&fake, || fake.interact(OWNER, OPS, stale_message, 5, &stale));
    assert_eq!(refused.body["type"], 4, "{refused:?}");
    assert_private(&refused.body["data"]);
    let refusal = refused.body["data"]["content"].as_str().unwrap();
    assert!(refusal.contains("restarted"), "{refused:?}");
    let readback = choices(&fake, &menu, replacement);
    assert!(readback["content"].as_str().unwrap().contains(LITERAL), "{readback}");
    assert_eq!(stored_lane(&hub)["model"], LITERAL);
    assert_eq!(
        hub.json(&["lead", "status", "--json"])["session"]["model"],
        PRIMARY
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
/// choice is answered, from what the hub already knows: no worker is contacted for it.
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
        facts.starts_with("상태: ⚪ 쉬는 중\nCataly: 모름\n"),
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
    assert!(!hub.root.join("bin/ssh-data/log").exists());
    assert!(hub.stop().success());
}
