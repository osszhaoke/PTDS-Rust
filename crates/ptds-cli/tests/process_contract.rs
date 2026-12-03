use std::process::Command;
#[test]
fn pipes_cannot_create_open_or_restore() {
    let bin = env!("CARGO_BIN_EXE_ptds");
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).unwrap();
    let parent = std::env::temp_dir().join(format!("ptds-pipe-{:032x}", u128::from_ne_bytes(nonce)));
    std::fs::create_dir(&parent).unwrap();
    let target = parent.join("must-not-exist");
    let root = target.to_str().unwrap();
    for args in [
        vec!["create", root],
        vec!["open-existing", root],
        vec!["restore", root, root],
    ] {
        let o = Command::new(bin).args(args).output().unwrap();
        assert_eq!(o.status.code(), Some(2));
        assert_eq!(String::from_utf8(o.stderr).unwrap().trim(), "TTY_REQUIRED");
        assert!(o.stdout.is_empty());
    }
    assert!(!target.try_exists().unwrap());
    std::fs::remove_dir(parent).unwrap();
}
#[test]
fn no_yes_or_engineering_bypass_and_errors_do_not_echo_sentinels() {
    let o = Command::new(env!("CARGO_BIN_EXE_ptds"))
        .args(["--yes", "TOKEN_SENTINEL_123456789", "/private/SENTINEL"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let text = String::from_utf8(o.stderr).unwrap();
    assert_eq!(text.trim(), "INVALID_COMMAND");
    assert!(!text.contains("SENTINEL"));
}
