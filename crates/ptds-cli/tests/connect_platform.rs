#![cfg(feature = "live-oura")]
#[test]
fn dedicated_synthetic_platform_vault_roundtrip() {
    use ptds_cli::oura_credentials::{ScopedVault, Secret, Vault, namespace};
    let root = std::path::PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
    assert!(root.starts_with("/Users/osszhaoke/Downloads/PTDS-Rust-Connect-Synthetic-Run-01"));
    let scope = ptds_sqlite::HostStorageScope::connect_synthetic(&root).unwrap();
    let slot = namespace(root.to_str().unwrap(), "PLATFORM_TEST", "FAKE_SENTINEL");
    // Only this freshly allocated synthetic selector is queried; no vault enumeration.
    let entry = keyring::Entry::new("PTDS-CONNECT-SYNTHETIC-v7", &slot).unwrap();
    match entry.get_secret() {
        Err(keyring::Error::NoEntry) => (),
        Err(e) => panic!("DEDICATED_SLOT_LOOKUP: {e:?}"),
        Ok(_) => panic!("TEST_SLOT_EXISTS"),
    }
    let mut vault = ScopedVault::for_scope(&scope);
    let secret = Secret::new(b"SELF_AUTHORED_NON_ACCOUNT_SENTINEL".to_vec()).unwrap();
    vault.save(&slot, &secret).unwrap();
    assert_eq!(vault.load(&slot).unwrap().0, secret.0);
    vault.erase(&slot).unwrap();
    assert_eq!(vault.load(&slot).unwrap_err().code, "CREDENTIAL_MISSING");
}
