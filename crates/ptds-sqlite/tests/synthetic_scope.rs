use ptds_app::Result;
use ptds_sqlite::{HostStorageScope, SyntheticSlice};
use std::path::{Path, PathBuf};

fn assert_not_admitted(result: Result<HostStorageScope>) {
    assert_eq!(
        result.err().expect("scope was admitted").code,
        "PATH_NOT_ADMITTED"
    );
}

#[test]
fn frozen_slices_have_no_storage_scope() {
    for slice in [
        SyntheticSlice::A,
        SyntheticSlice::B0,
        SyntheticSlice::B1,
        SyntheticSlice::C,
    ] {
        assert_not_admitted(HostStorageScope::synthetic(slice));
    }
}

#[test]
fn only_the_compiled_fixture_parent_can_admit_oura_and_o3() {
    let requested = std::env::var_os("PTDS_O3_TEST_ROOT").map(PathBuf::from);
    let Some(parent) = option_env!("PTDS_R02_SYNTHETIC_PARENT") else {
        assert_not_admitted(HostStorageScope::synthetic(SyntheticSlice::Oura));
        assert_not_admitted(HostStorageScope::o3_synthetic(
            requested.as_deref().unwrap_or(Path::new("outside")),
        ));
        return;
    };
    let legacy_root = Path::new(parent).join("PTDS-Rust-R02-Oura-Synthetic-Run-01");
    let legacy = HostStorageScope::launch(&legacy_root).expect("preallocate the Oura fixture");
    assert_eq!(legacy.root(), legacy_root);
    assert!(!legacy.is_o3());
    let root = requested.expect("set PTDS_O3_TEST_ROOT to the preallocated O3 child");
    let o3 = HostStorageScope::o3_synthetic(&root).expect("preallocate the O3 fixture");
    assert_eq!(o3.root(), root);
    assert!(o3.is_o3() && !o3.is_production() && !o3.is_connect());
    assert_not_admitted(HostStorageScope::launch(&root));
    assert_not_admitted(HostStorageScope::o3_synthetic(&legacy_root.join("case")));
    assert_not_admitted(HostStorageScope::o3_synthetic(&root.join("nested")));
    assert_not_admitted(HostStorageScope::o3_synthetic(
        &root.with_file_name("invalid.name"),
    ));
}
