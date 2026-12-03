//! Exercise P0 draft transactions on the packaged SQLCipher backend and the Store's read-only header gate.
//! Deliberately bypasses the host confirmation UI; no installed node is opened.
use ptds_app::canonical;
use ptds_sqlite::{HostStorageScope, SCHEMA, Store, encryption::DataKey};
use rusqlite::{Connection, OpenFlags, Transaction, params};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const ORIGINAL: &[u8] = b"synthetic laboratory report for an isolated transaction";
const WHEN: &str = "2000-01-01T00:00:00Z";
const REPORT: &str = "p0-first";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "ptds-p0-cipher-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => return Self(dir),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => panic!("cannot create test directory: {err}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.0) {
            eprintln!("cannot release scratch directory: {err}");
        }
    }
}

fn open(path: &Path, key: &[u8; 32], create: bool) -> Connection {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(path, flags).unwrap();
    conn.key(None::<&str>, key.as_slice(), false).unwrap();
    conn.execute_batch("PRAGMA cipher_compatibility=4; PRAGMA cipher_log_level=NONE; PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;").unwrap();
    let version: String = conn
        .pragma_query_value(None, "cipher_version", |r| r.get(0))
        .unwrap();
    assert!(version.starts_with("4.20.0"));
    conn
}

fn confirmation(tx: &Transaction<'_>, request: &str) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO confirmation VALUES (?1,'{}',?2)",
        params![request, WHEN],
    )?;
    tx.execute(
        "INSERT INTO receipt VALUES (?1,?2,'{}')",
        params![request, canonical::sha256(request.as_bytes())],
    )?;
    Ok(())
}

fn first_save(conn: &mut Connection, manual_confirmation: &str) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    confirmation(&tx, REPORT)?;
    tx.execute(
        "INSERT INTO source VALUES (?1,'IMAGE_OCR',?2,?3,?4,'AVAILABLE','{}',0,NULL,?5)",
        params![
            REPORT,
            canonical::sha256(ORIGINAL),
            i64::try_from(ORIGINAL.len()).unwrap(),
            ORIGINAL,
            WHEN
        ],
    )?;
    tx.execute(
        "INSERT INTO clinical_report_revision VALUES (?1,?1)",
        [REPORT],
    )?;
    tx.execute(
        "INSERT INTO clinical_observation_version VALUES
         ('platelets',1,NULL,?1,'REPORT_ROW',?1,?1,'page-1-row-1','PLT',?2,'ACTIVE','{}'),
         ('fever',1,NULL,?3,'MANUAL',NULL,NULL,'condition-1','FEVER',?2,'ACTIVE','{}')",
        params![
            REPORT,
            canonical::sha256(b"synthetic fixture"),
            manual_confirmation
        ],
    )?;
    tx.execute(
        "INSERT INTO clinical_receipt_observation VALUES (?1,'platelets',1),(?1,'fever',1)",
        [REPORT],
    )?;
    tx.commit()
}

fn counts(conn: &Connection) -> [i64; 6] {
    conn.query_row(
        "SELECT (SELECT count(*) FROM source), (SELECT count(*) FROM confirmation),
                (SELECT count(*) FROM receipt), (SELECT count(*) FROM clinical_report_revision),
                (SELECT count(*) FROM clinical_observation_version),
                (SELECT count(*) FROM clinical_receipt_observation)",
        [],
        |r| {
            Ok([
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ])
        },
    )
    .unwrap()
}

#[test]
fn deferred_failure_is_atomic_and_original_evidence_reopens_by_request() {
    let scratch = Scratch::new();
    let path = scratch.0.join("synthetic.sqlite3");
    let key = [0x61; 32];
    {
        let mut db = open(&path, &key, true);
        db.execute_batch(include_str!("../src/schema_v8.sql"))
            .unwrap();
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            SCHEMA
        );
        let ddl = db.transaction().unwrap();
        ddl.execute_batch(include_str!("../src/schema_v13.sql"))
            .unwrap();
        ddl.commit().unwrap();
        // A missing confirmation is detected at COMMIT, after the other writes.
        let err = first_save(&mut db, "missing-confirmation").unwrap_err();
        assert_eq!(
            err.sqlite_extended_error_code(),
            Some(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY)
        );
        assert!(db.is_autocommit());
        assert_eq!(counts(&db), [0; 6]);
        first_save(&mut db, REPORT).unwrap();
        assert_eq!(counts(&db), [1, 1, 1, 1, 2, 2]);
    }
    let on_disk = fs::read(&path).unwrap();
    assert_ne!(on_disk.get(..16), Some(b"SQLite format 3\0".as_slice()));
    assert!(
        !on_disk
            .windows(ORIGINAL.len())
            .any(|bytes| bytes == ORIGINAL)
    );
    let reopened = open(&path, &key, false);
    assert!(
        !reopened
            .prepare("PRAGMA cipher_integrity_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert!(
        !reopened
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    let mut query = reopened
        .prepare(
            "SELECT o.observation_id,o.revision,o.confirmation_id,s.source_id,s.original
         FROM clinical_receipt_observation l JOIN receipt r ON r.request_id=l.request_id
         JOIN clinical_observation_version o USING (observation_id,revision)
         LEFT JOIN source s ON s.source_id=o.original_id
         WHERE r.request_id=?1 ORDER BY o.observation_id",
        )
        .unwrap();
    let mut rows = query.query([REPORT]).unwrap();
    let manual = rows.next().unwrap().unwrap();
    assert_eq!(manual.get::<_, String>(0).unwrap(), "fever");
    assert_eq!(manual.get::<_, i64>(1).unwrap(), 1);
    assert_eq!(manual.get::<_, String>(2).unwrap(), REPORT);
    assert_eq!(manual.get::<_, Option<String>>(3).unwrap(), None);
    let observed = rows.next().unwrap().unwrap();
    assert_eq!(observed.get::<_, String>(0).unwrap(), "platelets");
    assert_eq!(observed.get::<_, i64>(1).unwrap(), 1);
    assert_eq!(observed.get::<_, String>(2).unwrap(), REPORT);
    assert_eq!(observed.get::<_, String>(3).unwrap(), REPORT);
    assert_eq!(observed.get::<_, Vec<u8>>(4).unwrap(), ORIGINAL);
    assert!(rows.next().unwrap().is_none());
}

#[test]
fn unrelated_key_and_unknown_schema_cannot_open_as_version_eight() {
    let scratch = Scratch::new();
    let root = scratch.0.canonicalize().unwrap();
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    fs::create_dir(root.join("spaces")).unwrap();
    let space = scope.target("spaces", "synthetic").unwrap();
    fs::create_dir(&space).unwrap();
    fs::File::create_new(space.join("host.lock")).unwrap();
    let path = space.join("space.sqlite3");
    let key = [0x62; 32];
    {
        let db = open(&path, &key, true);
        db.execute_batch(include_str!("../src/schema_v8.sql"))
            .unwrap();
        db.pragma_update(None, "user_version", 32767).unwrap();
    }
    let unknown = Store::open_encrypted(
        scope.clone(),
        &space,
        &DataKey::local(key.to_vec()).unwrap(),
    );
    assert_eq!(unknown.err().unwrap().code, "UNSUPPORTED_SCHEMA");
    let rejected = Store::open_encrypted(scope, &space, &DataKey::local(vec![0x63; 32]).unwrap());
    assert_eq!(rejected.err().unwrap().code, "STORAGE_CORRUPT");
    let db = open(&path, &key, false);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        32767
    );
    let clinical_tables: i64 = db
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name GLOB 'clinical_*'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(clinical_tables, 0);
}
