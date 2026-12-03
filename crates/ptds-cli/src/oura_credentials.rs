//! Replaceable platform vault. No filesystem/argv/env plaintext fallback.
use ptds_app::{Error, Result};
use zeroize::Zeroizing;
pub struct Secret(pub Zeroizing<Vec<u8>>);
impl Secret {
    pub fn new(bytes: Vec<u8>) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > 65536 {
            return Err(Error::new("SECRET_FORMAT"));
        }
        Ok(Self(Zeroizing::new(bytes)))
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret([REDACTED])")
    }
}
pub trait Vault {
    fn load(&self, key: &str) -> Result<Secret>;
    fn save(&mut self, key: &str, value: &Secret) -> Result<()>;
    fn erase(&mut self, key: &str) -> Result<()>;
}
fn key_id(key: &str) -> Result<()> {
    if key.len() != 64
        || !key
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(Error::new("CREDENTIAL_KEY"));
    }
    Ok(())
}
pub struct PlatformVault;
pub struct ScopedVault {
    service: &'static str,
    process: Option<ProcessOwner>,
}
#[derive(Clone)]
struct ProcessOwner {
    executable: std::path::PathBuf,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    timeout: std::time::Duration,
}
impl ScopedVault {
    pub fn for_scope(scope: &ptds_sqlite::HostStorageScope) -> Self {
        Self {
            process: None,
            service: if scope.is_connect() && scope.is_production() {
                if scope.root().ends_with("OwnerAcceptance-0270") {"PTDS-OWNER-ACCEPTANCE-0270-v1"} else {"PTDS-CONNECT-PRODUCTION-v8"}
            } else if scope.is_connect() {
                "PTDS-CONNECT-SYNTHETIC-v8"
            } else if scope.is_production() {
                "PTDS-Rust-Oura-PERSONAL-v6"
            } else {
                "PTDS-Rust-Oura-O3-SYNTHETIC-20261112"
            },
        }
    }
    /// Native host only: fixed current executable, never selected by IPC/frontend.
    pub fn with_process_owner(
        mut self,
        executable: std::path::PathBuf,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        self.process = Some(ProcessOwner {
            executable,
            cancel,
            timeout: std::time::Duration::from_secs(30),
        });
        self
    }
    fn entry(&self, key: &str) -> Result<keyring::Entry> {
        key_id(key)?;
        keyring::Entry::new(self.service, key)
            .map_err(|_| Error::new("CREDENTIAL_STORE_UNAVAILABLE"))
    }
}
impl Vault for ScopedVault {
    fn load(&self, key: &str) -> Result<Secret> {
        if let Some(owner) = &self.process {
            return vault_process(owner, self.service, "LOAD", key, &[]).and_then(Secret::new);
        }
        let b = self.entry(key)?.get_secret().map_err(|e| {
            if matches!(e, keyring::Error::NoEntry) {
                Error::new("CREDENTIAL_MISSING")
            } else {
                Error::new("CREDENTIAL_STORE_UNAVAILABLE")
            }
        })?;
        Secret::new(b)
    }
    fn save(&mut self, key: &str, value: &Secret) -> Result<()> {
        if let Some(owner) = &self.process {
            return vault_process(owner, self.service, "SAVE", key, &value.0).map(|_| ());
        }
        self.entry(key)?
            .set_secret(&value.0)
            .map_err(|_| Error::new("CREDENTIAL_STORE_UNAVAILABLE"))
    }
    fn erase(&mut self, key: &str) -> Result<()> {
        if let Some(owner) = &self.process {
            return vault_process(owner, self.service, "ERASE", key, &[]).map(|_| ());
        }
        let entry = self.entry(key)?;
        entry
            .delete_credential()
            .map_err(|_| Error::new("CREDENTIAL_STORE_UNAVAILABLE"))?;
        match entry.get_secret() {
            Err(keyring::Error::NoEntry) => Ok(()),
            Ok(bytes) => {
                let _held = Zeroizing::new(bytes);
                Err(Error::new("CREDENTIAL_ERASE_NOT_CONFIRMED"))
            }
            Err(_) => Err(Error::new("CREDENTIAL_ERASE_UNKNOWN")),
        }
    }
}
impl Vault for PlatformVault {
    fn load(&self, key: &str) -> Result<Secret> {
        ScopedVault {
            service: "PTDS-Rust-Oura-O3-SYNTHETIC-20261112",
            process: None,
        }
        .load(key)
    }
    fn save(&mut self, key: &str, value: &Secret) -> Result<()> {
        ScopedVault {
            service: "PTDS-Rust-Oura-O3-SYNTHETIC-20261112",
            process: None,
        }
        .save(key, value)
    }
    fn erase(&mut self, key: &str) -> Result<()> {
        ScopedVault {
            service: "PTDS-Rust-Oura-O3-SYNTHETIC-20261112",
            process: None,
        }
        .erase(key)
    }
}
pub fn namespace(space: &str, connection: &str, purpose: &str) -> String {
    ptds_app::canonical::sha256(
        format!("PTDS-O3-SYNTHETIC\0{space}\0{connection}\0{purpose}").as_bytes(),
    )
}
/// Stable account authority, distinct from both a data key and a host session.
/// Construction is not authorization: consumers must compare the durable token
/// operation returned by Store's READ_WITH_AUDIT against this expected identity.
pub(crate) struct TokenBinding {
    authority: serde_json::Value,
    connection: String,
    generation: String,
}
impl TokenBinding {
    pub(crate) fn new(
        context: &ptds_app::commands::Context,
        connection: &str,
        generation: &str,
    ) -> Result<Self> {
        for id in [
            &context.space,
            &context.principal,
            &context.branch,
            connection,
        ] {
            ptds_app::grants::id(id)?;
        }
        if ptds_app::grants::uint(&context.epoch)? == 0 || ptds_app::grants::uint(generation)? == 0
        {
            return Err(Error::new("CREDENTIAL_BINDING"));
        }
        Ok(Self {
            authority: serde_json::json!({"space":context.space,"principal":context.principal,
                "branch":context.branch,"epoch":context.epoch}),
            connection: connection.into(),
            generation: generation.into(),
        })
    }
    pub(crate) fn key(&self) -> Result<String> {
        // One slot per stable branch/connection: a new connection generation
        // supersedes its previous credential. Generation is still checked in the
        // record AND durable operation, never taken from a historical slot.
        // Host-private derivation is not a new Core document hash purpose.
        let mut bytes = b"PTDS-OURA-TOKEN/2\0".to_vec();
        bytes.extend(ptds_app::canonical::bytes(&serde_json::json!({
            "authority":self.authority,"connection_id":self.connection}))?);
        Ok(ptds_app::canonical::sha256(&bytes))
    }
    pub(crate) fn check_status(&self, status: &serde_json::Value, state: &str) -> Result<()> {
        if status["kind"] != "PROVIDER_TOKEN"
            || status["state"] != state
            || status["durability"] != "PERSISTED"
            || status["authorization_context"] != self.authority
            || status["connection_id"] != self.connection
            || status["connection_generation"] != self.generation
            || (![Some("EXCHANGE"), Some("REFRESH")].contains(&status["operation"].as_str())
                && !(status["provider"] == "WHOOP" && status["operation"] == "REAUTHORIZE"))
        {
            return Err(Error::new("REAUTHORIZE_REQUIRED"));
        }
        Ok(())
    }
    pub(crate) fn check_record(&self, record: &serde_json::Value) -> Result<()> {
        if record.as_object().map(|v| v.len()) != Some(8)
            || record["format"] != "PTDS-OURA-CREDENTIAL/2"
            || record["authority"] != self.authority
            || record["connection_id"] != self.connection
            || record["generation"] != self.generation
            || ![Some("daily"), Some(ptds_app::connect_contract::OURA_API_SCOPE), Some("offline read:sleep"), Some(ptds_app::connect_contract::WHOOP_STANDING_SCOPE)].contains(&record["scope"].as_str())
            || !["access", "refresh"].iter().all(|k| {
                record[k]
                    .as_str()
                    .is_some_and(|v| !v.is_empty() && v.len() <= 65536)
            })
        {
            return Err(Error::new("REAUTHORIZE_REQUIRED"));
        }
        Ok(())
    }
}
pub fn local_data_key(
    vault: &mut dyn Vault,
    path: &std::path::Path,
    create: bool,
) -> Result<ptds_sqlite::encryption::DataKey> {
    let key = namespace(
        path.to_str()
            .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?,
        "LOCAL_SPACE",
        "DATA_KEY",
    );
    let secret = if create {
        match vault.load(&key) {
            Err(e) if e.code == "CREDENTIAL_MISSING" => (),
            Ok(_) => return Err(Error::new("CREDENTIAL_ALREADY_EXISTS")),
            Err(e) => return Err(e),
        }
        let mut bytes = vec![0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| Error::new("RANDOM_UNAVAILABLE"))?;
        let secret = Secret::new(bytes)?;
        vault.save(&key, &secret)?;
        let checked = vault.load(&key)?;
        if checked.0 != secret.0 {
            return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));
        }
        secret
    } else {
        vault.load(&key)?
    };
    ptds_sqlite::encryption::DataKey::local(secret.0.to_vec())
}
/// Separate explicit recovery media, usable on a different admitted desktop.
/// This deterministic phrase is ONLY the built-in fictional journey fixture.
pub fn synthetic_recovery_key() -> Result<ptds_sqlite::encryption::DataKey> {
    ptds_sqlite::encryption::DataKey::recovery_phrase(
        b"SYNTHETIC ONLY portable recovery fixture 2026-11-12".to_vec(),
    )
}

/// Owns only a freshly allocated, verified DATA_KEY for one absent target.
/// No destructor erases credentials. Unknown save/readback or target creation
/// preserves the slot. Assumes the existing single-writer, trusted local scope.
pub struct DataKeyAttempt<'a> {
    vault: &'a mut dyn Vault,
    scope: ptds_sqlite::HostStorageScope,
    target: std::path::PathBuf,
    parent_identity: (u64, u64),
    slot: String,
    owned: Option<Secret>,
    verified: bool,
    supplied: bool,
}
impl<'a> DataKeyAttempt<'a> {
    pub fn new(
        vault: &'a mut dyn Vault,
        scope: &ptds_sqlite::HostStorageScope,
        target: &std::path::Path,
    ) -> Result<Self> {
        use std::os::unix::fs::MetadataExt;
        scope.category(target, "spaces", true)?;
        let parent = std::fs::symlink_metadata(
            target
                .parent()
                .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?,
        )
        .map_err(|_| Error::new("STORAGE_IO"))?;
        let out = Self {
            vault,
            scope: scope.clone(),
            target: target.into(),
            parent_identity: (parent.dev(), parent.ino()),
            slot: namespace(
                target
                    .to_str()
                    .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?,
                "LOCAL_SPACE",
                "DATA_KEY",
            ),
            owned: None,
            verified: false,
            supplied: false,
        };
        out.absent_target()?;
        Ok(out)
    }
    fn absent_target(&self) -> Result<()> {
        use std::os::unix::fs::MetadataExt;
        self.scope.category(&self.target, "spaces", true)?;
        let m = std::fs::symlink_metadata(
            self.target
                .parent()
                .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?,
        )
        .map_err(|_| Error::new("STORAGE_IO"))?;
        if (m.dev(), m.ino()) != self.parent_identity {
            return Err(Error::new("TARGET_CHANGED"));
        }
        match std::fs::symlink_metadata(&self.target) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(Error::new("CREATE_INCOMPLETE_OR_EXISTS")),
        }
    }
    pub fn supply(&mut self) -> Result<ptds_sqlite::encryption::DataKey> {
        if self.supplied {
            return Err(Error::new("KEY_SUPPLIER_ALREADY_USED"));
        }
        self.supplied = true;
        self.absent_target()?;
        match self.vault.load(&self.slot) {
            Err(e) if e.code == "CREDENTIAL_MISSING" => (),
            Ok(_) => return Err(Error::new("CREDENTIAL_ALREADY_EXISTS")),
            Err(e) => return Err(e),
        }
        let mut b = vec![0u8; 32];
        getrandom::fill(&mut b).map_err(|_| Error::new("RANDOM_UNAVAILABLE"))?;
        self.owned = Some(Secret::new(b)?);
        let secret = self
            .owned
            .as_ref()
            .ok_or_else(|| Error::new("KEY_REQUIRED"))?;
        self.vault.save(&self.slot, secret)?;
        let check = self.vault.load(&self.slot)?;
        if check.0 != secret.0 {
            return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));
        }
        self.verified = true;
        ptds_sqlite::encryption::DataKey::local(secret.0.to_vec())
    }
    /// The supplied operation must only create this target, never remove it.
    /// Its failure may leave a partial target: that key is always preserved.
    pub fn finish<T>(&mut self, result: Result<T>) -> Result<T> {
        if result.is_ok()
            || !self.verified
            || result.as_ref().err().is_some_and(|e| e.code == "UNKNOWN")
        {
            return result;
        }
        if self.absent_target().is_err() {
            return result;
        }
        let owned = self
            .owned
            .as_ref()
            .ok_or_else(|| Error::new("KEY_REQUIRED"))?;
        let current = self
            .vault
            .load(&self.slot)
            .map_err(|_| Error::new("CREDENTIAL_RELEASE_UNKNOWN"))?;
        if current.0 != owned.0 {
            return Err(Error::new("CREDENTIAL_BINDING"));
        }
        self.vault
            .erase(&self.slot)
            .map_err(|_| Error::new("CREDENTIAL_RELEASE_UNKNOWN"))?;
        match self.vault.load(&self.slot) {
            Err(e) if e.code == "CREDENTIAL_MISSING" => {
                self.verified = false;
                result
            }
            _ => Err(Error::new("CREDENTIAL_RELEASE_UNKNOWN")),
        }
    }
}

// Finite native-keychain worker. Secrets travel only in owned anonymous pipes;
// never argv, environment, disk or diagnostic output. A killed SAVE/ERASE is
// UNKNOWN, not an assertion that no credential was written/deleted.
type VaultRequest = (String, String, String, Vec<u8>);
type VaultReply = (String, Vec<u8>);
const VAULT_WIRE_LIMIT: u64 = 300_000;
pub const VAULT_WORKER_ARGUMENT: &str = "--ptds-owned-vault-worker-v1";
fn worker_service(s: &str) -> Result<&'static str> {
    match s {
        #[cfg(feature="owner-acceptance")]
        "PTDS-OWNER-ACCEPTANCE-0270-v1" => Ok("PTDS-OWNER-ACCEPTANCE-0270-v1"),
        "PTDS-CONNECT-PRODUCTION-v8" => Ok("PTDS-CONNECT-PRODUCTION-v8"),
        "PTDS-CONNECT-SYNTHETIC-v8" => Ok("PTDS-CONNECT-SYNTHETIC-v8"),
        _ => Err(Error::new("CREDENTIAL_NAMESPACE_DENIED")),
    }
}
pub fn run_owned_vault_worker() -> i32 {
    use std::io::{IsTerminal, Read, Write};
    if std::io::stdin().is_terminal() || std::io::stdout().is_terminal() {
        return 2;
    }
    let input = (|| -> Result<Zeroizing<Vec<u8>>> {
        let mut b = Zeroizing::new(Vec::new());
        std::io::stdin()
            .take(VAULT_WIRE_LIMIT + 1)
            .read_to_end(&mut b)
            .map_err(|_| Error::new("CREDENTIAL_PROTOCOL"))?;
        if b.len() as u64 > VAULT_WIRE_LIMIT {
            return Err(Error::new("CREDENTIAL_PROTOCOL"));
        }
        Ok(b)
    })();
    let result = input.and_then(|input| {
        let mut q: VaultRequest =
            serde_json::from_slice(&input).map_err(|_| Error::new("CREDENTIAL_PROTOCOL"))?;
        let value = Zeroizing::new(std::mem::take(&mut q.3));
        key_id(&q.2)?;
        let mut vault = ScopedVault {
            service: worker_service(&q.0)?,
            process: None,
        };
        match q.1.as_str() {
            "LOAD" if value.is_empty() => vault.load(&q.2).map(|v| v.0),
            "SAVE" => {
                vault.save(&q.2, &Secret::new(value.to_vec())?)?;
                Ok(Zeroizing::new(Vec::new()))
            }
            "ERASE" if value.is_empty() => {
                vault.erase(&q.2)?;
                Ok(Zeroizing::new(Vec::new()))
            }
            _ => Err(Error::new("CREDENTIAL_PROTOCOL")),
        }
    });
    let mut reply: VaultReply = match result {
        Ok(v) => ("OK".into(), v.to_vec()),
        Err(e) => (e.code.to_string(), Vec::new()),
    };
    let bytes = serde_json::to_vec(&reply).map(Zeroizing::new);
    use zeroize::Zeroize;
    reply.1.zeroize();
    match bytes {
        Ok(b) if std::io::stdout().write_all(&b).is_ok() => 0,
        _ => 2,
    }
}
fn vault_process(
    owner: &ProcessOwner,
    service: &str,
    operation: &str,
    key: &str,
    value: &[u8],
) -> Result<Vec<u8>> {
    use std::{
        io::{Read, Write},
        process::{Command, Stdio},
        sync::atomic::Ordering,
        time::Instant,
    };
    key_id(key)?;
    worker_service(service)?;
    if owner.cancel.load(Ordering::SeqCst) {
        return Err(Error::new("CANCELLED"));
    }
    let mut request = (
        service.to_string(),
        operation.to_string(),
        key.to_string(),
        value.to_vec(),
    );
    let encoded = serde_json::to_vec(&request)
        .map(Zeroizing::new)
        .map_err(|_| Error::new("CREDENTIAL_PROTOCOL"))?;
    use zeroize::Zeroize;
    request.3.zeroize();
    if encoded.len() as u64 > VAULT_WIRE_LIMIT {
        return Err(Error::new("SECRET_FORMAT"));
    }
    let mut cmd = Command::new(&owner.executable);
    cmd.arg(VAULT_WORKER_ARGUMENT)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = std::env::var_os("HOME") {
        cmd.env("HOME", home);
    }
    let mut child = cmd
        .spawn()
        .map_err(|_| Error::new("CREDENTIAL_STORE_UNAVAILABLE"))?;
    // Opt-in diagnostics for the isolated engineering vault. Never log slot IDs or pipe contents.
    let trace = service == "PTDS-CONNECT-SYNTHETIC-v8"
        && std::env::var("PTDS_SYNTHETIC_VAULT_LIFECYCLE").as_deref() == Ok("1");
    if trace {
        eprintln!("CONNECT_VAULT_START {} {} {}", std::process::id(), child.id(), operation);
    }
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| Error::new("CREDENTIAL_PROTOCOL"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| Error::new("CREDENTIAL_PROTOCOL"))?;
    let writer = std::thread::spawn(move || stdin.write_all(&encoded));
    let reader = std::thread::spawn(move || {
        let mut bytes = Zeroizing::new(Vec::new());
        stdout
            .take(VAULT_WIRE_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let started = Instant::now();
    let mut interrupted = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => (),
            Err(_) => {
                interrupted = Some("CREDENTIAL_RESULT_UNKNOWN");
                break None;
            }
        }
        if owner.cancel.load(Ordering::SeqCst) {
            interrupted = Some("CANCELLED");
            break None;
        }
        if started.elapsed() >= owner.timeout {
            interrupted = Some("CREDENTIAL_TIMEOUT");
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    if status.is_none() {
        let _ = child.kill();
        match child.wait() {
            Ok(s) => {
                if trace { eprintln!("CONNECT_VAULT_REAP {} {} FORCED {:?}", std::process::id(), child.id(), s.code()); }
            }
            Err(_) => return Err(Error::new("CREDENTIAL_WORKER_TERMINATION_UNKNOWN")),
        }
    } else if trace {
        eprintln!("CONNECT_VAULT_REAP {} {} EXIT {:?}", std::process::id(), child.id(), status.and_then(|s| s.code()));
    }
    let written = writer.join();
    let read = reader.join();
    if let Some(code) = interrupted {
        return Err(Error::new(match operation {
            "SAVE" => "CREDENTIAL_SAVE_UNKNOWN",
            "ERASE" => "CREDENTIAL_ERASE_UNKNOWN",
            _ => code,
        }));
    }
    if !status.is_some_and(|s| s.success()) || !matches!(written, Ok(Ok(()))) {
        return Err(Error::new("CREDENTIAL_RESULT_UNKNOWN"));
    }
    let bytes = read
        .map_err(|_| Error::new("CREDENTIAL_RESULT_UNKNOWN"))?
        .map_err(|_| Error::new("CREDENTIAL_RESULT_UNKNOWN"))?;
    if bytes.len() as u64 > VAULT_WIRE_LIMIT {
        return Err(Error::new("CREDENTIAL_PROTOCOL"));
    }
    let mut reply: VaultReply =
        serde_json::from_slice(&bytes).map_err(|_| Error::new("CREDENTIAL_PROTOCOL"))?;
    if reply.0 == "OK" {
        return Ok(std::mem::take(&mut reply.1));
    }
    reply.1.zeroize();
    Err(Error::new(match reply.0.as_str() {
        "CREDENTIAL_MISSING" => "CREDENTIAL_MISSING",
        "CREDENTIAL_ERASE_UNKNOWN" => "CREDENTIAL_ERASE_UNKNOWN",
        "CREDENTIAL_ERASE_NOT_CONFIRMED" => "CREDENTIAL_ERASE_NOT_CONFIRMED",
        "CREDENTIAL_SAVE_UNKNOWN" => "CREDENTIAL_SAVE_UNKNOWN",
        _ => "CREDENTIAL_STORE_UNAVAILABLE",
    }))
}

#[cfg(all(test, unix))]
mod finite_vault_tests {
    use super::*;
    use std::{
        os::unix::fs::PermissionsExt,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };
    fn sentinel(label: &str, body: &str) -> std::path::PathBuf {
        let root = std::path::PathBuf::from(
            std::env::var("PTDS_VAULT_TEST_ROOT").expect("registered isolated root"),
        );
        let file = root.join(label);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        file
    }
    #[test]
    fn owned_vault_timeout_cancel_and_unknown_mutations_are_finite() {
        let exe = sentinel("blocked", "exec /bin/sleep 20");
        let cancel = Arc::new(AtomicBool::new(false));
        let mut owner = ProcessOwner {
            executable: exe,
            cancel: cancel.clone(),
            timeout: Duration::from_millis(80),
        };
        for (op, expected) in [
            ("LOAD", "CREDENTIAL_TIMEOUT"),
            ("SAVE", "CREDENTIAL_SAVE_UNKNOWN"),
            ("ERASE", "CREDENTIAL_ERASE_UNKNOWN"),
        ] {
            let start = Instant::now();
            assert_eq!(
                vault_process(
                    &owner,
                    "PTDS-CONNECT-SYNTHETIC-v8",
                    op,
                    &"a".repeat(64),
                    &[]
                )
                .unwrap_err()
                .code,
                expected
            );
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        owner.timeout = Duration::from_secs(10);
        let flag = cancel.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            flag.store(true, Ordering::SeqCst);
        });
        assert_eq!(
            vault_process(
                &owner,
                "PTDS-CONNECT-SYNTHETIC-v8",
                "LOAD",
                &"a".repeat(64),
                &[]
            )
            .unwrap_err()
            .code,
            "CANCELLED"
        );
        trigger.join().unwrap();
        owner.executable = std::path::PathBuf::from("/definitely/not/an/executable");
        assert_eq!(
            vault_process(
                &owner,
                "PTDS-CONNECT-SYNTHETIC-v8",
                "LOAD",
                &"a".repeat(64),
                &[]
            )
            .unwrap_err()
            .code,
            "CANCELLED"
        );
    }
    #[test]
    fn owned_vault_protocol_and_namespace_fail_closed() {
        let exe = sentinel("reply", r#"cat >/dev/null; printf '["OK",[83,89,78]]'"#);
        let mut owner = ProcessOwner {
            executable: exe,
            cancel: Arc::new(AtomicBool::new(false)),
            timeout: Duration::from_secs(1),
        };
        assert_eq!(
            vault_process(
                &owner,
                "PTDS-CONNECT-SYNTHETIC-v8",
                "LOAD",
                &"a".repeat(64),
                &[]
            )
            .unwrap(),
            b"SYN"
        );
        assert_eq!(
            vault_process(&owner, "OTHER", "LOAD", &"a".repeat(64), &[])
                .unwrap_err()
                .code,
            "CREDENTIAL_NAMESPACE_DENIED"
        );
        owner.executable = sentinel("bad", "cat >/dev/null; printf 'not-json'");
        assert_eq!(
            vault_process(
                &owner,
                "PTDS-CONNECT-SYNTHETIC-v8",
                "LOAD",
                &"a".repeat(64),
                &[]
            )
            .unwrap_err()
            .code,
            "CREDENTIAL_PROTOCOL"
        );
    }
}
