//! Read the launcher's preallocated fixture only after the product admits its root.
use ptds_sqlite::HostStorageScope;
use std::{env, path::PathBuf};

pub fn test_scope() -> HostStorageScope {
    let root = env::var_os("PTDS_O3_TEST_ROOT")
        .map(PathBuf::from)
        .expect("set PTDS_O3_TEST_ROOT to a fresh, admitted O3 synthetic test directory");
    let scope = HostStorageScope::o3_synthetic(&root).expect("O3 synthetic fixture root rejected");
    for category in ["spaces", "fixtures", "exports", "backups"] {
        scope
            .directory(&root.join(category), false)
            .expect("preallocate the four fixture directories inside the admitted root");
    }
    scope
}
