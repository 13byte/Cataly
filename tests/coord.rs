//! Coordination acceptance checks through the real hub with fake OMP and `gh`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod support;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::TestHub;

const WAIT: Duration = Duration::from_secs(40);

/// A hub with the fake OMP, the fake `gh` on PATH and lane settings; `extra` adds config lines.
fn coord_hub(extra: &str) -> (TestHub, PathBuf) {
    let mut hub = TestHub::new("");
    let omp = hub.install_fake("omp");
    hub.install_fake("gh");
    for f in ["rpc", "turns"] {
        hub.fixture("omp", f, Some(""));
    }
    let bin = hub.root.join("bin");
    let mut path = bin.into_os_string();
    path.push(":");
    path.push(support::path_without_omp());
    hub.env.push(("PATH".into(), PathBuf::from(path)));
    let work = hub.root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    hub.write_config(&format!(
        "[omp]\npath = \"{}\"\n[lanes]\nmodel = \"fake/primary\"\ncwd = \"{}\"\nobjection = \"2s\"\n{extra}",
        omp.display(),
        work.display()
    ));
    (hub, work)
}

fn start(hub: &mut TestHub) -> Instant {
    let at = Instant::now();
    hub.start();
    hub.until(WAIT, || {
        hub.json(&["status", "--json"])["omp"]
            .is_object()
            .then_some(())
    });
    at
}

fn lane(hub: &TestHub, op: &str, params: &Value) -> Result<Value, String> {
    let out = hub.cli(&["lane", op, "--json", "--params", &params.to_string()]);
    if out.status.success() {
        Ok(serde_json::from_slice(&out.stdout).unwrap())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn open_params(key: &str) -> Value {
    json!({
        "key": key,
        "title": format!("Work {key}"),
        "brief": "Do the work.",
        "checks": [{ "kind": "command", "argv": ["true"] }],
    })
}

fn record(hub: &TestHub, key: &str) -> Value {
    lane(hub, "list", &json!({ "all": true }))
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["key"] == key)
        .cloned()
        .unwrap_or(Value::Null)
}

/// Upgrading never drops dependencies from an already queued launch and runs it early.
#[test]
fn legacy_predecessor_launch_stays_held_and_can_be_cancelled() {
    let (mut hub, _) = coord_hub("");
    start(&mut hub);
    let mut input = open_params("old-queue");
    input["after"] = json!(["not-finished"]);
    assert!(lane(&hub, "open", &input).unwrap_err().contains("after"));
    input.as_object_mut().unwrap().remove("after");
    assert!(hub.stop().success());
    let db = rusqlite::Connection::open(hub.state().join("cataly.db")).unwrap();
    let doc = json!({
        "key": "old-queue", "input": input, "after": ["not-finished"], "priority": 5,
        "created_ms": 0, "expires_ms": i64::MAX, "state": "pending",
        "told": null, "note": null
    });
    db.execute(
        "INSERT INTO coord (kind,id,version,at_ms,doc) VALUES ('queued','old-queue',1,0,?1)",
        [doc.to_string()],
    )
    .unwrap();
    drop(db);
    start(&mut hub);
    let queued = lane(&hub, "queued", &json!({"key": "old-queue"})).unwrap();
    assert_eq!(queued["queued"][0]["ready"], false);
    assert!(
        queued["queued"][0]["held"]
            .as_str()
            .unwrap()
            .contains("predecessor launches were removed")
    );
    assert!(
        lane(&hub, "start", &json!({"key": "old-queue"}))
            .unwrap_err()
            .contains("predecessor launches were removed")
    );
    assert_eq!(record(&hub, "old-queue"), Value::Null);
    lane(&hub, "cancel", &json!({"key": "old-queue"})).unwrap();
    assert!(hub.stop().success());
}

/// A launch 0.2.10 queued with a `pr_policy` check is never started without it: it shows as
/// refused with the reason, the lead is told once to queue it again with a command check, and
/// starting it is refused.
#[test]
fn a_queued_launch_with_a_retired_check_is_refused_and_told_once() {
    let (mut hub, _) = coord_hub("");
    start(&mut hub);
    assert!(hub.stop().success());
    let mut input = open_params("old-policy");
    input["checks"] = json!([{ "kind": "pr_policy", "repo": "o/r", "number": 7 }]);
    let doc = json!({
        "key": "old-policy", "input": input, "after": [], "priority": 5,
        "created_ms": 0, "expires_ms": i64::MAX, "state": "pending",
        "told": null, "note": null
    });
    rusqlite::Connection::open(hub.state().join("cataly.db"))
        .unwrap()
        .execute(
            "INSERT INTO coord (kind,id,version,at_ms,doc) VALUES ('queued','old-policy',1,0,?1)",
            [doc.to_string()],
        )
        .unwrap();
    start(&mut hub);
    let queued = lane(&hub, "queued", &json!({"key": "old-policy"})).unwrap();
    assert_eq!(queued["queued"][0]["ready"], false);
    let held = queued["queued"][0]["held"].as_str().unwrap().to_string();
    assert!(
        held.starts_with("refused: ") && held.contains("pr_policy is no longer supported"),
        "{held}"
    );
    let told = |hub: &TestHub| {
        hub.events()
            .into_iter()
            .filter(|e| e["kind"] == "lane.queued" && e.to_string().contains("refused"))
            .count()
    };
    hub.until(WAIT, || (told(&hub) == 1).then_some(()));
    assert!(
        lane(&hub, "start", &json!({"key": "old-policy"}))
            .unwrap_err()
            .contains("pr_policy is no longer supported")
    );
    assert_eq!(record(&hub, "old-policy"), Value::Null);
    // The entry remembers it was told, so a later sweep (after a restart too) tells nothing new.
    assert!(hub.stop().success());
    let told_doc: String = rusqlite::Connection::open(hub.state().join("cataly.db"))
        .unwrap()
        .query_row(
            "SELECT json_extract(doc, '$.told') FROM coord WHERE kind = 'queued' AND id = 'old-policy'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(told_doc, held);
    start(&mut hub);
    assert_eq!(told(&hub), 1);
    lane(&hub, "cancel", &json!({"key": "old-policy"})).unwrap();
    assert!(hub.stop().success());
}

/// Review, merge, event commands, the planner, work items, published files, learned rules, slots,
/// transcription, the Slack member role, the load notices, lane oversight and retired lane limits
/// are gone: their ops are unknown, and their settings still pass `config check` with one warning each.
#[test]
fn removed_features_settings_are_accepted_and_ignored() {
    let (mut hub, _) = coord_hub(
        "max = 1\nstart_budget = \"180s\"\nceiling_minutes = 20\n\
         ceiling_tokens = 3000\nceiling_cost = 2.0\n\
         [coord]\nboard = [\"discord:600000000000000101\"]\n\
         [coord.review]\ncommand = [\"/bin/echo\", \"VERDICT: approve\"]\n\
         [coord.events]\nfinished = [\"/bin/echo\", \"{key}\"]\n\
         [coord.planner]\nenabled = true\nmax_open = 2\nnotes_hour = 8\ndecision_label = \"x\"\n\
         interval = \"10m\"\nmax_starts = 3\nimport_label = \"cataly\"\n\
         [coord.slots]\ncount = 2\nload = 80\nsizes = { build = 1 }\n\
         [[coord.publish]]\ndir = \"/srv/pub\"\nurl = \"https://x.test/p\"\n\
         [lanes.identities]\n\"o/r\" = \"owner@example.com\"\n\
         [lanes.shell]\ndeny = [\"(\"]\nallow = 3\n\
         [transcribe]\ncommand = [\"/bin/echo\"]\nmax_mib = 25\n\
         [slack]\nrole = \"member\"\n\
         [jobs.host]\nkind = \"pressure\"\nenabled = false\nalert_load = 150\nready_load = 80\n\
         max_sessions = 20\nmin_free_memory = 0\nmin_free_disk_gb = 0\n\
         [lanes.oversight]\nenabled = false\nfirst_reminder = \"10m\"\nsecond_reminder = \"20m\"\n\
         stall = \"40m\"\nbusy = \"20m\"\nquiet = 20\nsweep = \"5m\"\nthread_quiet = \"20m\"\n\
         [jobs.host.templates]\n\"pressure.alert\" = \"host {cause}\"\n\
         \"pressure.clear\" = \"host fine\"\n\"pressure.ready\" = \"ready\"\n\"pressure.busy\" = \"busy\"\n",
    );
    let check = hub.cli(&["config", "check"]);
    assert!(check.status.success(), "{check:?}");
    let said = String::from_utf8_lossy(&check.stdout);
    for key in [
        "coord.review",
        "coord.events",
        "coord.planner.enabled",
        "coord.planner.max_open",
        "coord.planner.decision_label",
        "coord.planner.interval",
        "coord.planner.max_starts",
        "coord.planner.import_label",
        "coord.slots",
        "coord.publish",
        "coord.board",
        "lanes.shell",
        "lanes.max",
        "lanes.start_budget",
        "lanes.ceiling_minutes",
        "lanes.ceiling_tokens",
        "lanes.ceiling_cost",
        "lanes.identities",
        "transcribe",
        "slack.role",
        "jobs.host.alert_load",
        "jobs.host.ready_load",
        "jobs.host.max_sessions",
        "lanes.oversight.enabled",
        "lanes.oversight.first_reminder",
        "lanes.oversight.second_reminder",
        "lanes.oversight.stall",
        "lanes.oversight.busy",
        "lanes.oversight.quiet",
        "lanes.oversight.sweep",
        "lanes.oversight.thread_quiet",
        "jobs.host.templates.pressure.alert",
        "jobs.host.templates.pressure.clear",
        "jobs.host.templates.pressure.ready",
        "jobs.host.templates.pressure.busy",
    ] {
        assert_eq!(
            said.matches(&format!("warning: {key} belongs to a removed feature"))
                .count(),
            1,
            "{said}"
        );
    }
    assert!(!said.contains("notes_hour"), "{said}");
    assert!(!said.contains("min_free"), "{said}");
    start(&mut hub);
    for op in [
        "review",
        "merge",
        "item-add",
        "items",
        "plan",
        "plan-status",
        "publish",
        "files",
        "rule-add",
        "rule-retire",
        "rules",
        "slots",
        "ceiling",
        "priority",
    ] {
        let refused = lane(&hub, op, &json!({ "pr": "o/r#7" })).unwrap_err();
        assert!(refused.contains("unknown lane op"), "{refused}");
    }
    assert!(hub.stop().success());
}

/// Check 5: the profile check fails on a lost decision, a future date or a token-shaped string;
/// revert saves a backup.
#[test]
fn profile_check_and_revert() {
    let (mut hub, _) = coord_hub("");
    start(&mut hub);
    assert!(
        lane(&hub, "profile-check", &json!({})).is_err(),
        "off until created"
    );
    lane(&hub, "profile-create", &json!({})).unwrap();
    assert!(lane(&hub, "profile-create", &json!({})).is_err());
    let today = jiff_today(&hub);
    let notes = |decision: &str, topic_date: &str| {
        format!(
            "# Owner notes\n\n## Likes and working style\n\n## Current topics\n- ({topic_date}) the release\n\n\
             ## Standing decisions\n{decision}\n## Dislikes\n\n## Change log\n"
        )
    };
    let file = hub.state().join("profile.md");
    let dir = hub.state().join("files/profile");
    let write = |path: &std::path::Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
    };
    for d in [dir.parent().unwrap(), dir.as_path()] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    }
    write(
        &dir.join(format!("{today}.md")),
        &notes(&format!("- ({today}) ship on Fridays\n"), &today),
    );
    write(
        &file,
        &notes(&format!("- ({today}) ship on Fridays\n"), &today),
    );
    assert_eq!(
        lane(&hub, "profile-check", &json!({})).unwrap(),
        "the check passes"
    );
    write(&file, &notes("", &today));
    assert!(
        lane(&hub, "profile-check", &json!({}))
            .unwrap_err()
            .contains("decision lost")
    );
    write(
        &file,
        &notes(&format!("- ({today}) ship on Fridays\n"), "2999-01-01"),
    );
    assert!(
        lane(&hub, "profile-check", &json!({}))
            .unwrap_err()
            .contains("future date")
    );
    let token = format!(
        "- ({today}) ship on Fridays\n- ({today}) key ghp_{}\n",
        "a1".repeat(18)
    );
    write(&file, &notes(&token, &today));
    assert!(
        lane(&hub, "profile-check", &json!({}))
            .unwrap_err()
            .contains("GitHub token")
    );
    let reverted = lane(&hub, "profile-revert", &json!({ "name": today })).unwrap();
    assert!(reverted.as_str().unwrap().contains("backup-"), "{reverted}");
    assert_eq!(
        lane(&hub, "profile-check", &json!({})).unwrap(),
        "the check passes"
    );
    let list = lane(&hub, "profile-list", &json!({})).unwrap();
    assert!(list.to_string().contains("backup-"), "{list}");
    assert!(hub.stop().success());
}

/// The ops panel can still recover an uncertain create after the lane board was removed.
#[test]
fn board_found_recovers_the_ops_panel_without_recreating_it() {
    let (mut hub, _) = coord_hub("");
    start(&mut hub);
    assert!(hub.stop().success());
    let db = rusqlite::Connection::open(hub.state().join("cataly.db")).unwrap();
    let destination = "panel:600000000000000101";
    let doc = json!({
        "message": null, "state": "doubt", "body": "earlier panel", "at_ms": 1,
        "attempts": 1
    });
    db.execute(
        "INSERT INTO coord (kind,id,version,at_ms,doc) VALUES ('board',?1,1,1,?2)",
        [destination, &doc.to_string()],
    )
    .unwrap();
    start(&mut hub);
    let params = json!({"destination": destination, "message": "700000000000000001"});
    lane(&hub, "board-found", &params).unwrap();
    assert!(
        lane(&hub, "board-found", &params)
            .unwrap_err()
            .contains("not in doubt")
    );
    let saved: String = db
        .query_row(
            "SELECT doc FROM coord WHERE kind = 'board' AND id = ?1",
            [destination],
            |row| row.get(0),
        )
        .unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["message"], params["message"]);
    assert_eq!(saved["state"], Value::Null);
    assert_eq!(saved["attempts"], 1);
    assert!(hub.stop().success());
}

/// Today's local date as the hub sees it (the snapshot name).
fn jiff_today(hub: &TestHub) -> String {
    let out = hub.command(&["status", "--json"]).output().unwrap();
    assert!(out.status.success());
    let date = std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .unwrap();
    String::from_utf8_lossy(&date.stdout).trim().to_string()
}
