use std::{path::PathBuf, process::Command};
#[test]
fn both_nonmedical_examples_share_ephemeral_mechanism() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, expected) in [("duration", "1.5"), ("length", "1.2345")] {
        let o = Command::new(env!("CARGO_BIN_EXE_ptds"))
            .args(["compute-ephemeral"])
            .arg(root.join(format!("tests/fixtures/r01/valid-{name}.csv")))
            .output()
            .unwrap();
        assert!(o.status.success());
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["results"][0]["value"], expected);
        assert_eq!(v["nature"], "SYNTHETIC");
    }
}
