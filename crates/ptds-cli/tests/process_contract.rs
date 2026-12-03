use std::{path::Path, process::Command};
#[test]
fn pipes_cannot_create_open_or_restore() {
    let bin = env!("CARGO_BIN_EXE_ptds");
    let root =
        "/Users/osszhaoke/Downloads/PTDS-Rust-R01-Audit-Fix-Run-01/spaces/must-not-exist-pipe";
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
    assert!(!Path::new(root).exists());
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
