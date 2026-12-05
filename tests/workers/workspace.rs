use super::*;
use std::fs;
use std::os::unix::fs::{DirBuilderExt as _, symlink};
use support::model::{FakeModel, models_yml};

#[path = "workspace_recovery.rs"]
mod recovery;
#[path = "workspace_thread.rs"]
mod thread;

fn workspace_hub(omp: Option<&Path>) -> TestHub {
    let hub = hub();
    let omp = omp.map_or_else(
        || {
            let omp = hub.install_fake("omp");
            for fixture in ["rpc", "turns"] {
                hub.fixture("omp", fixture, Some(""));
            }
            omp
        },
        Path::to_path_buf,
    );
    hub.write_config(&format!(
        "[omp]\npath = \"{}\"\n[sessions]\nextra_flags = [\"--no-skills\", \"--no-rules\", \
         \"--no-context-files\"]\n[lanes]\nmodel = \"fake/primary\"\n",
        omp.display()
    ));
    hub
}

fn workspace_hub_with_runtime(omp: Option<&Path>, runtime: &str) -> TestHub {
    let uses_fake_omp = omp.is_none();
    let hub = workspace_hub(omp);
    let tern = hub.install_fake("tern");
    if uses_fake_omp {
        // A wrong turn toward the terminal runtime leaves a visible TUI record in the fake OMP.
        hub.fixture("omp", "tui", Some(""));
        hub.fixture(
            "omp",
            "usage.json",
            Some(
                &json!({
                    "generatedAt":1, "reports":[{"provider":"fake","limits":[{
                        "id":"fake:5h","label":"5h","scope":{"provider":"fake","windowId":"5h"},
                        "amount":{"used":1,"limit":100,"unit":"percent"}
                    }]}],"accountsWithoutUsage":[],"disabledCredentials":[],"capacity":{}
                })
                .to_string(),
            ),
        );
    }
    let config = fs::read_to_string(hub.config_path()).unwrap();
    let sessions = format!(
        "[sessions]\nruntime = \"{runtime}\"\ntern = \"{}\"\n",
        tern.display()
    );
    hub.write_config(&config.replacen("[sessions]\n", &sessions, 1));
    hub
}

fn set_sessions_runtime(hub: &TestHub, runtime: &str) {
    let config = fs::read_to_string(hub.config_path()).unwrap();
    let current = if config.contains("runtime = \"headless\"") {
        "headless"
    } else if config.contains("runtime = \"tern\"") {
        "tern"
    } else {
        panic!("sessions runtime missing from the test config")
    };
    let updated = config.replacen(
        &format!("runtime = \"{current}\""),
        &format!("runtime = \"{runtime}\""),
        1,
    );
    hub.write_config(&updated);
    let reload = hub.cli(&["config", "reload"]);
    assert!(reload.status.success(), "{reload:?}");
}

/// A global Tern setting never starts a worker lane in a hub-side terminal block.
fn assert_no_tern_block(hub: &TestHub) {
    let calls = fs::read_to_string(hub.root.join("bin/tern-data/calls.log")).unwrap_or_default();
    assert!(
        !calls.lines().any(|line| line.starts_with("new tab")),
        "{calls}"
    );
}

/// End with the global runtime on Tern, flipping away first when the case already started there.
/// The saved headless runtime of a worker lane must survive both edits.
fn flip_runtime_to_tern(hub: &TestHub, initial: &str) {
    if initial == "tern" {
        set_sessions_runtime(hub, "headless");
    }
    set_sessions_runtime(hub, "tern");
}

fn open_input(key: &str) -> Value {
    json!({
        "key": key, "title": "Work in an empty directory", "request": "Work.",
        "worker": "box", "workspace": "empty",
        "checks": [{ "kind": "command", "argv": ["true"] }],
    })
}

fn worker_lanes(worker: &WorkerBox, hub_id: &str) -> PathBuf {
    worker
        .root
        .join("state/cataly/worker")
        .join(hub_id)
        .join("lanes")
}

fn running(hub: &TestHub, key: &str) -> Value {
    hub.until(WAIT, || {
        let rec = record(hub, key);
        (rec["live"] == true && rec["state"] == "running").then_some(rec)
    })
}

fn workspace_dir(record: &Value, lanes: &Path, key: &str) -> PathBuf {
    let expected = lanes.canonicalize().unwrap().join(key).join("work");
    assert_eq!(record["cwd"], json!(expected), "{record}");
    assert_eq!(record["worker"], "box", "{record}");
    assert_eq!(record["workspace"], "empty", "{record}");
    assert_eq!(record["worktrees"], json!([]), "{record}");
    expected
}

/// The runtime persisted with a lane record. Restart and reopen behavior is asserted separately;
/// this guards the durable choice itself, which older and newer hub builds both read.
fn stored_runtime(hub: &TestHub, key: &str) -> String {
    rusqlite::Connection::open(hub.state().join("cataly.db"))
        .unwrap()
        .query_row(
            "SELECT json_extract(record, '$.runtime') FROM lanes WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .unwrap()
}

fn stock_omp() -> Option<PathBuf> {
    if std::env::var("CATALY_CONTRACT_OMP").as_deref() != Ok("1") {
        return None;
    }
    let omp = std::env::var_os("CATALY_CONTRACT_OMP_PATH").map_or_else(
        || {
            std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .map(|dir| dir.join("omp"))
                .find(|p| p.is_file())
                .expect("stock omp on PATH")
        },
        PathBuf::from,
    );
    Some(omp.canonicalize().unwrap())
}

/// The stock-OMP contract path: the loopback model in the worker's profile, and stock OMP as the
/// worker's executable. Returns `None` for the fake-OMP fixture runs.
fn stock_model_on_worker(omp: Option<&Path>, worker: &WorkerBox) -> Option<FakeModel> {
    omp.map(|omp| {
        let model = FakeModel::start();
        fs::write(
            worker.root.join("home/.omp/agent/models.yml"),
            models_yml(model.port, &["primary"]),
        )
        .unwrap();
        let executable = worker.root.join("bin/omp");
        fs::remove_file(&executable).unwrap();
        symlink(omp, executable).unwrap();
        model
    })
}

/// The CLI opens a lane with neither a hub cwd nor a Git origin. Worker checks, close and
/// explicit reopen agree on the same working directory and OMP session.
#[test]
fn empty_workspace_checks_and_reopens_on_its_worker() {
    empty_workspace_checks_and_reopens_on_its_worker_with_runtime("headless");
}

/// The same worker lane under a global Tern runtime still starts and reopens headless.
#[test]
fn mixed_runtime_empty_workspace_checks_and_reopens_on_its_worker() {
    empty_workspace_checks_and_reopens_on_its_worker_with_runtime("tern");
}

fn empty_workspace_checks_and_reopens_on_its_worker_with_runtime(runtime: &str) {
    const ARTIFACT: &str = r#"{"ready":true}"#;
    let omp = stock_omp();
    let mut hub = workspace_hub_with_runtime(omp.as_deref(), runtime);
    let worker = WorkerBox::new(&hub, "box", 22);
    let home = worker.root.join("home");
    let model = stock_model_on_worker(omp.as_deref(), &worker);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    start(&mut hub);

    let key = "artifact";
    let mut input = open_input(key);
    input["checks"] = json!([
        { "kind": "command", "argv": ["sh", "-c", "test \"$HOME\" = \"$1\" && test ! -L artifact.json && grep -qx '{\"ready\":true}' artifact.json", "check", home] }
    ]);
    assert_eq!(lane(&hub, "open", &input).unwrap()["outcome"], "started");
    let before = running(&hub, key);
    let work = workspace_dir(&before, &worker_lanes(&worker, &hub_id), key);
    let transcript = remote_text(&before);
    let header = transcript
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|record| record["type"] == "session")
        .expect("session header");
    let session_cwd = Path::new(header["cwd"].as_str().unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(session_cwd, work);
    assert_eq!(header["id"], before["session_id"]);
    assert!(!work.join(".git").exists(), "{work:?}");
    assert_no_tern_block(&hub);
    assert_eq!(stored_runtime(&hub, key), "headless");

    // The fake SSH fixture shares a filesystem. The worker's proof command runs in the verified
    // workspace and refuses this link to a file outside it.
    let artifact = work.join("artifact.json");
    let decoy = home.join("decoy.json");
    fs::write(&decoy, ARTIFACT).unwrap();
    symlink(&decoy, &artifact).unwrap();

    let close = json!({ "key": key, "note": "artifact checked" });
    let failed = lane(&hub, "close", &close).unwrap_err();
    assert!(failed.contains("fail command sh (box)"), "{failed}");

    fs::remove_file(&artifact).unwrap();
    if model.is_some() {
        let call = json!({ "command": format!("printf '%s' '{ARTIFACT}' > artifact.json") });
        lane(
            &hub,
            "send",
            &json!({ "key": key, "text": format!("Write it.\nCALL bash {call}") }),
        )
        .unwrap();
        hub.until(WAIT, || {
            fs::read_to_string(&artifact)
                .is_ok_and(|text| text == ARTIFACT)
                .then_some(())
        });
    } else {
        fs::write(&artifact, ARTIFACT).unwrap();
    }
    // Even a repository created as part of the work remains ordinary workspace data.
    git(&work, &["init", "-q"]);
    git(&work, &["add", "artifact.json"]);
    hub.until(WAIT, || match lane(&hub, "close", &close) {
        Ok(result) => Some(result),
        Err(why) if why.contains("undelivered or the work session is busy") => None,
        Err(why) => panic!("close failed: {why}"),
    });
    let closed = record(&hub, key);
    assert_eq!(closed["outcome"], "completed", "{closed}");
    let receipt = closed["receipt"].to_string();
    assert!(receipt.contains("pass command sh (box):"), "{receipt}");
    assert_eq!(fs::read_to_string(&artifact).unwrap(), ARTIFACT);
    assert!(work.join(".git").is_dir());

    flip_runtime_to_tern(&hub, runtime);

    let reopened = lane(&hub, "reopen", &json!({ "key": key, "note": "continue" })).unwrap();
    assert!(
        reopened.as_str().unwrap().starts_with("resumed on session"),
        "{reopened}"
    );
    let after = running(&hub, key);
    for field in ["session_id", "session_file", "cwd"] {
        assert_eq!(after[field], before[field], "{after}");
    }
    assert_eq!(fs::read_to_string(&artifact).unwrap(), ARTIFACT);
    assert_eq!(stored_runtime(&hub, key), "headless");
    assert_no_tern_block(&hub);
    assert!(hub.stop().success());
}

#[test]
fn queued_empty_workspace_starts_when_the_worker_returns_after_hub_restart() {
    queued_empty_workspace_starts_when_the_worker_returns_after_hub_restart_with_runtime(
        "headless",
    );
}

/// A queued worker lane under a global Tern runtime starts headless and stays headless.
#[test]
fn mixed_runtime_queued_empty_workspace_starts_when_the_worker_returns_after_hub_restart() {
    queued_empty_workspace_starts_when_the_worker_returns_after_hub_restart_with_runtime("tern");
}

fn queued_empty_workspace_starts_when_the_worker_returns_after_hub_restart_with_runtime(
    runtime: &str,
) {
    let mut hub = workspace_hub_with_runtime(None, runtime);
    let worker = WorkerBox::new(&hub, "box", 22);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    hub.fixture("ssh", "down", Some(""));
    start(&mut hub);

    let key = "offline";
    let mut input = open_input(key);
    input["request_id"] = json!("offline-request");
    input["expires_hours"] = json!(1);
    let opened = lane(&hub, "open", &input).unwrap();
    assert!(
        opened["outcome"].as_str().unwrap().starts_with("queued:"),
        "{opened}"
    );
    assert!(record(&hub, key).is_null());
    let queued = lane(&hub, "queued", &json!({})).unwrap();
    assert_eq!(queued["queued"][0]["key"], key, "{queued}");
    let repeat = lane(&hub, "open", &input).unwrap();
    assert_eq!(repeat["repeat"], true, "{repeat}");
    let mut conflicting = input.clone();
    conflicting["expires_hours"] = json!(24);
    let why = lane(&hub, "open", &conflicting).unwrap_err();
    assert!(
        why.contains("request ID was used for an open with other inputs"),
        "{why}"
    );
    conflicting["expires_hours"] = input["expires_hours"].clone();
    conflicting["key"] = json!("other-key");
    let why = lane(&hub, "open", &conflicting).unwrap_err();
    assert!(
        why.contains("request ID was used for an open with other inputs"),
        "{why}"
    );
    assert!(hub.stop().success());
    hub.fixture("ssh", "down", None);
    start(&mut hub);

    let started = running(&hub, key);
    workspace_dir(&started, &worker_lanes(&worker, &hub_id), key);
    let launches = worker.tokens(&started["session_id"]);
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_no_tern_block(&hub);
    assert_eq!(stored_runtime(&hub, key), "headless");
    let repeated = hub.until(WAIT, || {
        lane(&hub, "open", &input)
            .ok()
            .filter(|r| r["outcome"] == "started")
    });
    assert_eq!(repeated["repeat"], true, "{repeated}");
    assert!(record(&hub, "other-key").is_null());

    flip_runtime_to_tern(&hub, runtime);
    assert!(hub.stop().success());
    if runtime == "tern" {
        // A lane record written before the runtime field existed keeps the legacy shape until
        // recovery reads it; its launch must still default to headless.
        let db = rusqlite::Connection::open(hub.state().join("cataly.db")).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE lanes SET record = json_remove(record, '$.runtime') WHERE key = ?1",
                [key],
            )
            .unwrap(),
            1
        );
    }
    start(&mut hub);
    let recovered = running(&hub, key);
    workspace_dir(&recovered, &worker_lanes(&worker, &hub_id), key);
    for field in ["session_id", "session_file", "cwd"] {
        assert_eq!(recovered[field], started[field], "{recovered}");
    }
    assert_eq!(
        worker.tokens(&started["session_id"]).len(),
        launches.len() + 1,
        "{launches:?}"
    );
    assert_eq!(stored_runtime(&hub, key), "headless");
    assert_no_tern_block(&hub);
    assert!(hub.stop().success());
}

#[test]
fn empty_workspace_open_retries_after_a_proven_pre_spawn_failure() {
    let mut hub = workspace_hub(None);
    let worker = WorkerBox::new(&hub, "box", 22);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    let lanes = worker_lanes(&worker, &hub_id);
    let root = lanes.parent().unwrap();
    let blocked = root.join("settings");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)
        .unwrap();
    fs::write(&blocked, "preserve this file").unwrap();
    start(&mut hub);

    let key = "prepare-failure";
    let mut input = open_input(key);
    input["request_id"] = json!("original-preparation");
    let why = lane(&hub, "open", &input).unwrap_err();
    assert!(why.contains("retry the original open"), "{why}");
    let held = record(&hub, key);
    assert_eq!(held["state"], "held", "{held}");
    assert_eq!(held["continue_with"], "open", "{held}");
    assert!(held["session_id"].is_null(), "{held}");
    let mut changed = input.clone();
    changed["request_id"] = json!("different-id");
    let refused = lane(&hub, "open", &changed).unwrap_err();
    assert!(refused.contains("pending empty workspace"), "{refused}");
    let probe = workspace_dir(&held, &lanes, key).join("keep.txt");
    fs::write(&probe, b"before retry").unwrap();
    assert_eq!(fs::read_to_string(&blocked).unwrap(), "preserve this file");
    fs::rename(&blocked, root.join("retained-settings")).unwrap();

    let reply = lane(&hub, "open", &input).unwrap();
    assert_eq!(reply["outcome"], "started", "{reply}");
    let rec = running(&hub, key);
    assert_eq!(rec["cwd"], held["cwd"]);
    assert_ne!(rec["run_id"], held["run_id"]);
    assert_eq!(fs::read(probe).unwrap(), b"before retry");
    assert_eq!(lane(&hub, "open", &input).unwrap()["repeat"], true);
    assert!(hub.stop().success());
}

#[test]
fn an_admitted_queued_workspace_can_retry_after_expiry() {
    let mut hub = workspace_hub(None);
    let worker = WorkerBox::new(&hub, "box", 22);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    let lanes = worker_lanes(&worker, &hub_id);
    let root = lanes.parent().unwrap();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)
        .unwrap();
    let blocked = root.join("settings");
    fs::write(&blocked, "preserve this file").unwrap();
    hub.fixture("ssh", "down", Some(""));
    start(&mut hub);
    let key = "expires-after-admission";
    let open = lane(&hub, "open", &open_input(key)).unwrap();
    assert!(
        open["outcome"].as_str().unwrap().starts_with("queued:"),
        "{open}"
    );
    assert!(hub.stop().success());
    hub.fixture("ssh", "down", None);
    start(&mut hub);
    let held = hub.until(WAIT, || {
        let rec = record(&hub, key);
        (rec["state"] == "held").then_some(rec)
    });
    assert_eq!(held["continue_with"], "start", "{held}");
    hub.until(WAIT, || {
        let q = lane(&hub, "queued", &json!({ "key": key })).ok()?;
        q["queued"][0]["note"]
            .as_str()
            .filter(|note| note.contains("retry the original open"))
            .map(|_| ())
    });
    let db = rusqlite::Connection::open(hub.state().join("cataly.db")).unwrap();
    assert_eq!(db.execute("UPDATE coord SET doc = json_set(doc, '$.expires_ms', 0) WHERE kind = 'queued' AND id = ?1 AND json_extract(doc, '$.state') = 'starting'", [key]).unwrap(), 1);
    fs::rename(blocked, root.join("retained-settings")).unwrap();
    let done = lane(&hub, "start", &json!({ "key": key })).unwrap();
    assert_eq!(done["outcome"], "started", "{done}");
    assert_eq!(running(&hub, key)["cwd"], held["cwd"]);
    assert!(hub.stop().success());
}

#[test]
fn a_damaged_queue_does_not_hide_healthy_lanes() {
    let mut hub = workspace_hub(None);
    let worker = WorkerBox::new(&hub, "box", 22);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    let lanes = worker_lanes(&worker, &hub_id);
    let root = lanes.parent().unwrap();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)
        .unwrap();
    fs::write(root.join("settings"), "fixture blocks the worker startup").unwrap();
    start(&mut hub);
    let mut local = json!({ "key": "healthy", "title": "Local lane", "request": "Work.", "checks": [{"kind":"command", "argv":["true"]}] });
    local["cwd"] = json!(hub.root.join("home"));
    lane(&hub, "open", &local).unwrap();
    let why = lane(&hub, "open", &open_input("damaged-queue")).unwrap_err();
    assert!(why.contains("retry the original open"), "{why}");
    let db = rusqlite::Connection::open(hub.state().join("cataly.db")).unwrap();
    db.execute("INSERT INTO coord (kind, id, version, at_ms, doc) VALUES ('queued', 'damaged-queue', 1, 0, '{}')", []).unwrap();
    let healthy = record(&hub, "healthy");
    assert_eq!(healthy["state"], "running", "{healthy}");
    let held = record(&hub, "damaged-queue");
    assert_eq!(held["state"], "held", "{held}");
    assert!(held["continue_with"].is_null(), "{held}");
    assert!(
        held["queue_error"].as_str().unwrap().contains("damaged"),
        "{held}"
    );
    assert!(hub.stop().success());
}

#[test]
fn empty_workspace_refuses_preexisting_directories_and_symlinks() {
    let mut hub = workspace_hub(None);
    let worker = WorkerBox::new(&hub, "box", 22);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    let lanes = worker_lanes(&worker, &hub_id);
    let directory = lanes.join("existing");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory.join("work"))
        .unwrap();
    let sentinel = directory.join("work/user-file");
    fs::write(&sentinel, "existing data").unwrap();
    let link = lanes.join("linked");
    symlink(&directory, &link).unwrap();
    start(&mut hub);

    for key in ["linked", "existing"] {
        let why = lane(&hub, "open", &open_input(key)).unwrap_err();
        assert!(why.contains(key) && why.contains("workspace"), "{why}");
        assert!(record(&hub, key).is_null());
    }
    assert_eq!(fs::read_link(&link).unwrap(), directory);
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "existing data");
    assert!(hub.stop().success());
}

#[cfg(debug_assertions)]
#[test]
fn older_worker_refuses_empty_mode_before_reserving_the_lane_key() {
    let (mut hub, repo) = lane_hub("");
    let worker = WorkerBox::new(&hub, "box", 22);
    enrol(&hub, &worker, "dev@box", &[]);
    let worker_env = fs::read_to_string(worker.data_file("")).unwrap();
    fs::write(
        worker.data_file(""),
        format!("{worker_env}CATALY_WORKER_AS=2 0.2.9\n"),
    )
    .unwrap();
    start(&mut hub);

    let mut input = open_input("older-worker");
    let why = lane(&hub, "open", &input).unwrap_err();
    assert!(why.contains("does not support empty workspaces"), "{why}");
    input.as_object_mut().unwrap().remove("workspace");
    input["cwd"] = json!(repo);
    let ordinary = lane(&hub, "open", &input).unwrap();
    assert_eq!(ordinary["outcome"], "started", "{ordinary}");
    assert!(hub.stop().success());
}

#[cfg(debug_assertions)]
#[test]
fn incompatible_worker_is_refused_instead_of_queued() {
    let mut hub = workspace_hub(None);
    let worker = WorkerBox::new(&hub, "box", 22);
    enrol(&hub, &worker, "dev@box", &[]);
    let env = fs::read_to_string(worker.data_file("")).unwrap();
    fs::write(
        worker.data_file(""),
        format!("{env}CATALY_WORKER_AS=1 0.2.8\n"),
    )
    .unwrap();
    start(&mut hub);
    let why = lane(&hub, "open", &open_input("incompatible")).unwrap_err();
    assert!(why.contains("incompatible"), "{why}");
    let queued = lane(&hub, "queued", &json!({ "key": "incompatible" })).unwrap();
    assert_eq!(queued["queued"], json!([]), "{queued}");
    assert!(hub.stop().success());
}

#[cfg(debug_assertions)]
#[test]
fn a_queued_empty_workspace_waits_for_a_worker_with_support() {
    let mut hub = workspace_hub(None);
    let worker = WorkerBox::new(&hub, "box", 22);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    hub.fixture("ssh", "down", Some(""));
    start(&mut hub);
    let key = "queued-upgrade";
    let opened = lane(&hub, "open", &open_input(key)).unwrap();
    assert!(
        opened["outcome"].as_str().unwrap().starts_with("queued:"),
        "{opened}"
    );
    assert!(hub.stop().success());
    let env = fs::read_to_string(worker.data_file("")).unwrap();
    fs::write(
        worker.data_file(""),
        format!("{env}CATALY_WORKER_AS=2 0.2.9\n"),
    )
    .unwrap();
    hub.fixture("ssh", "down", None);
    start(&mut hub);
    let queued = lane(&hub, "queued", &json!({ "key": key })).unwrap();
    assert_eq!(queued["queued"][0]["ready"], false, "{queued}");
    assert!(
        queued["queued"][0]["held"]
            .as_str()
            .unwrap()
            .contains("does not support empty workspaces"),
        "{queued}"
    );
    assert!(record(&hub, key).is_null());
    assert!(hub.stop().success());
    fs::write(worker.data_file(""), env).unwrap();
    start(&mut hub);
    workspace_dir(&running(&hub, key), &worker_lanes(&worker, &hub_id), key);
    assert!(hub.stop().success());
}

#[test]
fn empty_workspace_rejects_incompatible_open_fields_before_allocation() {
    let mut hub = workspace_hub(None);
    let worker = WorkerBox::new(&hub, "box", 22);
    let hub_id = enrol(&hub, &worker, "dev@box", &[]);
    start(&mut hub);

    let cases = [
        ("worker", Value::Null, "requires a named worker"),
        ("cwd", json!(hub.root), "cannot be combined"),
        ("worktree", Value::Null, "cannot be combined"),
        ("workspace", json!("arbitrary"), "unknown variant"),
        ("thread_from", json!(42), "thread_from must be discord"),
        ("kickoff", json!(42), "kickoff must be a string"),
    ];
    for (field, value, reason) in cases {
        let mut input = open_input("invalid");
        input[field] = value;
        let why = lane(&hub, "open", &input).unwrap_err();
        assert!(why.contains(reason), "{field}: {why}");
    }
    assert!(record(&hub, "invalid").is_null());
    assert!(!worker_lanes(&worker, &hub_id).exists());
    assert!(hub.stop().success());
}
