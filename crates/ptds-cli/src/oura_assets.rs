//! Audited asset delivery shared by all hosts. Caller owns the foreground Store.
use crate::files::Staging;
use ptds_app::{
    Error, Result, canonical,
    commands::Session,
    ports::{Clock, Ids, PackageSink, Review},
};
use ptds_sqlite::{Store, encryption::DataKey, export::ExportRead};
use serde_json::{Value, json};
use std::path::Path;

/// Read a package manifest under the current launch scope, not a historical host root.
pub fn read_manifest(
    scope: &ptds_sqlite::HostStorageScope,
    package: &Path,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    use std::{io::Read, os::unix::fs::MetadataExt};
    if package.parent() != Some(scope.root().join("exports").as_path())
        && package.parent() != Some(scope.root().join("backups").as_path())
    {
        return Err(Error::new("PATH_NOT_ADMITTED"));
    }
    let path = package.join("manifest.json");
    scope.file(&path)?;
    let file = std::fs::File::open(&path).map_err(|_| Error::new("EXPORT_IO"))?;
    let before = file.metadata().map_err(|_| Error::new("EXPORT_IO"))?;
    if before.len() > 16 * 1024 * 1024 || cancel() {
        return Err(Error::new("MANIFEST_LIMIT_OR_CANCELLED"));
    }
    let mut bytes = Vec::new();
    file.take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::new("EXPORT_IO"))?;
    scope.file(&path)?;
    let after = std::fs::symlink_metadata(path).map_err(|_| Error::new("EXPORT_IO"))?;
    if bytes.len() > 16 * 1024 * 1024
        || before.dev() != after.dev()
        || before.ino() != after.ino()
        || before.len() != after.len()
        || cancel()
    {
        return Err(Error::new("MANIFEST_CHANGED_OR_CANCELLED"));
    }
    Ok(bytes)
}

#[allow(clippy::too_many_arguments)]
pub fn deliver(
    store: &mut Store,
    session: &Session,
    operation: &str,
    target: &Path,
    backup_key: Option<&DataKey>,
    review: &mut dyn Review,
    ids: &dyn Ids,
    clock: &dyn Clock,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    if !matches!(operation, "EXPORT_JSON" | "BACKUP") {
        return Err(Error::new("UNSUPPORTED_OPERATION"));
    }
    deliver_inner(
        store, session, operation, target, backup_key, None, review, ids, clock, cancel,
    )
}
#[allow(clippy::too_many_arguments)]
pub fn deliver_csv(
    store: &mut Store,
    session: &Session,
    target: &Path,
    json_package: &Path,
    review: &mut dyn Review,
    ids: &dyn Ids,
    clock: &dyn Clock,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    store.scope().category(json_package, "exports", false)?;
    let raw = read_manifest(store.scope(), json_package, cancel)?;
    let m = canonical::parse(&raw)?;
    let digest = canonical::digest("export/1", &m)?;
    if m["format"] != "JSON-PACKAGE/8"
        || m["space_id"] != store.identity().0
        || m["data_revision"] != store.revision_for_confirmation()?
        || m["integrity"] != "COMPLETE_WITH_ORIGINALS"
    {
        return Err(Error::new("PACKAGE_SCOPE_MISMATCH"));
    }
    let receipt = store.request_status(
        session,
        m["package_id"]
            .as_str()
            .ok_or_else(|| Error::new("INVALID_MANIFEST"))?,
        &clock.utc(),
    )?;
    if receipt["state"] != "PUBLISHED" || receipt["manifest_digest"] != digest {
        return Err(Error::new("PACKAGE_SCOPE_MISMATCH"));
    }
    deliver_inner(
        store,
        session,
        "EXPORT_CSV",
        target,
        None,
        Some(&digest),
        review,
        ids,
        clock,
        cancel,
    )
}
#[allow(clippy::too_many_arguments)]
fn deliver_inner(
    store: &mut Store,
    session: &Session,
    operation: &str,
    target: &Path,
    backup_key: Option<&DataKey>,
    related: Option<&str>,
    review: &mut dyn Review,
    ids: &dyn Ids,
    clock: &dyn Clock,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    if operation == "BACKUP" && backup_key.is_none() {
        return Err(Error::new("RECOVERY_KEY_REQUIRED"));
    }
    let mut action=session.prepare_action(operation,json!({"scope":"COMPLETE_SPACE","target":target.to_str().ok_or_else(||Error::new("PATH_NOT_ADMITTED"))?,"data_revision":store.revision_for_confirmation()?,"history_revision":store.history_for_confirmation()?}),review,ids,clock)?;
    let m = store.begin_maintenance(session, &mut action, clock)?;
    let request = m.id().to_owned();
    let outcome: Result<String> = (|| {
        let mut sink = Staging::new(store.scope().clone(), target, m.id())?;
        let manifest = if operation == "BACKUP" {
            let v = store.backup_encrypted(
                &m,
                &sink.directory,
                cancel,
                backup_key.ok_or_else(|| Error::new("RECOVERY_KEY_REQUIRED"))?,
            )?;
            sink.start("manifest.json")?;
            sink.write(&canonical::bytes(&v)?)?;
            sink.finish()?;
            v
        } else {
            ptds_app::export::package(
                &mut ExportRead {
                    store,
                    maintenance: &m,
                },
                &mut sink,
                m.id(),
                operation,
                related,
                cancel,
            )?
        };
        let hash = canonical::digest("export/1", &manifest)?;
        sink.publish(&manifest, cancel, &mut |publish| {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            store.maintenance_metadata(&m)?;
            publish()
        })?;
        Ok(hash)
    })();
    match outcome {
        Ok(hash) => {
            store
                .finish_maintenance(m, "PUBLISHED", Some(&hash))
                .map_err(|_| Error::new("DELIVERY_UNKNOWN"))?;
            Ok(json!({"request_id":request,"state":"PUBLISHED","manifest_digest":hash}))
        }
        Err(e) => {
            let state = if e.code == "DELIVERY_UNKNOWN" {
                "DELIVERY_UNKNOWN"
            } else if e.code == "CANCELLED" {
                "INTERRUPTED"
            } else {
                "FAILED"
            };
            store
                .finish_maintenance(m, state, None)
                .map_err(|_| Error::new("DELIVERY_UNKNOWN"))?;
            Err(e)
        }
    }
}

/// Only a Retirement inventory constructed by the Store is supplied to this port.
pub fn execute_retirement(
    retirement: &mut ptds_sqlite::Retirement,
    vault: &mut dyn crate::oura_credentials::Vault,
    clock: &dyn Clock,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    use crate::oura_credentials::{TokenBinding, namespace};
    // Already committed: only audited status, never reload or erase new slots.
    if retirement.status(&clock.utc())?["state"] == "COMMITTED" {
        return retirement.status(&clock.utc());
    }
    let bindings = retirement.credential_bindings(&mut |inventory| {
        let mut keys = std::collections::BTreeSet::new();
        for hint in inventory["credential_contexts"]
            .as_array()
            .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?
        {
            let context: ptds_app::commands::Context =
                serde_json::from_value(hint["context"].clone())
                    .map_err(|_| Error::new("RETIREMENT_INTEGRITY"))?;
            if inventory["space"] != context.space
                || inventory["principal"] != context.principal
                || inventory["branch"] != context.branch
            {
                return Err(Error::new("CREDENTIAL_BINDING"));
            }
            keys.insert(
                TokenBinding::new(
                    &context,
                    hint["connection_id"]
                        .as_str()
                        .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?,
                    hint["generation"]
                        .as_str()
                        .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?,
                )?
                .key()?,
            );
        }
        keys.insert(namespace(
            inventory["root"]
                .as_str()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?,
            "LOCAL_SPACE",
            "DATA_KEY",
        ));
        let mut records = Vec::new();
        for key in keys {
            let hash = match vault.load(&key) {
                Err(e) if e.code == "CREDENTIAL_MISSING" => None,
                Err(e) => return Err(e),
                Ok(secret) => Some(canonical::sha256(&secret.0)),
            };
            records.push(json!({"slot":key,"sha256":hash}));
        }
        Ok(json!(records))
    })?;
    retirement.execute(
        &mut |_| {
            for binding in bindings
                .as_array()
                .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?
            {
                let key = binding["slot"]
                    .as_str()
                    .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?;
                match vault.load(key) {
                    Err(e) if e.code == "CREDENTIAL_MISSING" => continue,
                    Err(e) => return Err(e),
                    Ok(secret) => {
                        if binding["sha256"] != canonical::sha256(&secret.0) {
                            return Err(Error::new("CREDENTIAL_BINDING"));
                        }
                    }
                }
                vault.erase(key)?;
                match vault.load(key) {
                    Err(e) if e.code == "CREDENTIAL_MISSING" => (),
                    _ => return Err(Error::new("CREDENTIAL_ERASE_UNKNOWN")),
                }
            }
            Ok(())
        },
        clock,
        cancel,
    )
}
