use super::*;

fn identity(key: &str) -> WorkspaceIdentity {
    WorkspaceIdentity {
        key: key.into(),
        token: "0123456789abcdef0123456789abcdef".into(),
    }
}

#[test]
fn launch_refuses_remapped_cwd_with_a_valid_receipt() {
    let scratch = crate::sys::fs::tests::scratch("workspace-remapped-cwd");
    let root = scratch.canonicalize().unwrap();
    let identity = identity("lane");
    let id = root_id(&root).unwrap();
    let cwd = resolve(&root, &identity, Some(&id)).unwrap().cwd;
    let alias = root.join("alias");
    std::os::unix::fs::symlink(&cwd, &alias).unwrap();
    assert!(open_verified(&root, &identity, &cwd).is_ok());

    let launch = Launch {
        root,
        identity,
        cwd: alias,
    };
    let failure = launch.exec(std::iter::empty()).unwrap_err();
    assert!(failure.contains("cwd does not match"), "{failure}");
}

#[test]
fn launch_refuses_a_replacement_at_the_recorded_cwd() {
    let scratch = crate::sys::fs::tests::scratch("workspace-replaced-cwd");
    let root = scratch.canonicalize().unwrap();
    let identity = identity("lane");
    let id = root_id(&root).unwrap();
    let cwd = resolve(&root, &identity, Some(&id)).unwrap().cwd;
    std::fs::rename(&cwd, cwd.with_file_name("original")).unwrap();
    std::fs::create_dir(&cwd).unwrap();

    let launch = Launch {
        root,
        identity,
        cwd,
    };
    let failure = launch.exec(std::iter::empty()).unwrap_err();
    assert!(
        failure.contains("workspace ownership mismatch"),
        "{failure}"
    );
}

#[test]
fn verified_read_uses_its_directory_descriptor_after_the_path_is_replaced() {
    let scratch = crate::sys::fs::tests::scratch("workspace-replaced-read");
    let root = scratch.canonicalize().unwrap();
    let identity = identity("lane");
    let id = root_id(&root).unwrap();
    let cwd = resolve(&root, &identity, Some(&id)).unwrap().cwd;
    let file = cwd.join("logs/check.txt");
    std::fs::create_dir(cwd.join("logs")).unwrap();
    std::fs::write(&file, "from the verified workspace").unwrap();
    let directory = open_verified(&root, &identity, &cwd).unwrap();
    std::fs::rename(&cwd, cwd.with_file_name("original")).unwrap();
    std::fs::create_dir_all(cwd.join("logs")).unwrap();
    std::fs::write(&file, "from a replacement").unwrap();

    let (mut opened, _) = directory.open_file(&file).unwrap();
    let mut text = String::new();
    opened.read_to_string(&mut text).unwrap();
    assert_eq!(text, "from the verified workspace");
}

#[test]
fn publication_preserves_the_destination_and_reuses_its_own_stage() {
    let scratch = crate::sys::fs::tests::scratch("workspace-collision");
    let identity = identity("taken");
    let root = open_dir(CWD, scratch.as_ref()).unwrap();
    let lanes = ensure_dir(&root, LANES).unwrap();
    let destination = scratch.join(LANES).join(&identity.key);
    std::fs::create_dir(&destination).unwrap();
    let original = File::open(&destination).unwrap();

    // A normal rename could replace the empty destination that won the race.
    assert!(!publish(&root, &lanes, &identity).unwrap());
    let stage = scratch.join(STAGING).join(&identity.token);
    let staged_work = File::open(stage.join(WORK)).unwrap();
    let sentinel = destination.join("sentinel");
    std::fs::write(&sentinel, "retained").unwrap();
    assert!(!publish(&root, &lanes, &identity).unwrap());
    assert_eq!(
        destination.metadata().unwrap().ino(),
        original.metadata().unwrap().ino()
    );
    assert_eq!(std::fs::read(sentinel).unwrap(), b"retained");

    std::fs::rename(&destination, scratch.join("saved")).unwrap();
    assert!(publish(&root, &lanes, &identity).unwrap());
    assert_eq!(
        destination.join(WORK).metadata().unwrap().ino(),
        staged_work.metadata().unwrap().ino()
    );
    assert!(!stage.exists());
}

#[test]
fn publication_preserves_an_unverified_stage_and_refuses_retry() {
    let scratch = crate::sys::fs::tests::scratch("workspace-incomplete-stage");
    let identity = identity("incomplete");
    let root = open_dir(CWD, scratch.as_ref()).unwrap();
    let lanes = ensure_dir(&root, LANES).unwrap();
    ensure_dir(&root, STAGING).unwrap();
    let stage = scratch.join(STAGING).join(&identity.token);
    let work = stage.join(WORK);
    std::fs::create_dir_all(&work).unwrap();
    let sentinel = work.join("sentinel");
    std::fs::write(&sentinel, "unverified").unwrap();
    assert!(publish(&root, &lanes, &identity).is_err());
    assert_eq!(std::fs::read(sentinel).unwrap(), b"unverified");
    assert!(!scratch.join(LANES).join(&identity.key).exists());
}
