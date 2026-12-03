// Included only in the restored W1 observer. All keys are synthetic.
pub fn verify_reopen_keys() {
    let root = PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
    let admission = admission(&root);
    let scope = HostStorageScope::connect_synthetic(&root)
        .unwrap().with_runtime(&admission, &Time).unwrap();
    let path = scope.target("spaces", "w1-dec01").unwrap();
    let encrypted = fs::read(path.join("space.sqlite3")).unwrap();
    assert!(!encrypted.starts_with(b"SQLite format 3"));

    let missing = Store::open(scope.clone(), &path).err().expect("unkeyed open accepted");
    assert_eq!(missing.code, "ENCRYPTION_KEY_REQUIRED");
    let wrong = DataKey::local(vec![38; 32]).unwrap();
    assert!(Store::open_encrypted(scope, &path, &wrong).is_err());

    let (store, session, authority) = open_node("w1-dec01", false, &Sequence::start(700_000));
    let version: String = store.conn.query_row("PRAGMA cipher_version", [], |r| r.get(0)).unwrap();
    assert!(version.starts_with("4.20.0"));
    let actual = snapshot(&store, &session, &authority);
    assert_eq!(actual, prior("replay")["after"]);
    assert!(actual["latest"].as_str().is_some());
    store.close().unwrap();
    publish("reopen-keys", json!({"wrong_key_rejected":true, "missing_key":missing.code,
        "correct_key_reopened":true, "cipher_version":version, "latest_save_matches":true}));
}
