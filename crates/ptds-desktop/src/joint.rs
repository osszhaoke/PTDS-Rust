use std::path::PathBuf;

#[tauri::command]
pub fn joint_mode() -> &'static str {
    if cfg!(all(feature = "owner-acceptance", feature = "engineering")) {
        "SAMPLE"
    } else if cfg!(feature = "owner-acceptance") {
        "OWNER"
    } else {
        "OFF"
    }
}

#[tauri::command]
pub fn joint_sample(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "main" || joint_mode() != "OWNER" {
        return Err("ACTION_NOT_AVAILABLE".into());
    }
    let exe = std::env::current_exe().map_err(|_| "HOST_EXECUTABLE_UNAVAILABLE")?;
    let contents = exe
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or("HOST_EXECUTABLE_UNAVAILABLE")?;
    let helper = contents.join("Helpers/PTDS Sample.app");
    if helper.canonicalize().ok().as_ref() != Some(&helper) {
        return Err("SAMPLE_UNAVAILABLE".into());
    }
    let status = std::process::Command::new("/usr/bin/open")
        .arg(&helper)
        .status()
        .map_err(|_| "SAMPLE_UNAVAILABLE")?;
    if status.success() {
        Ok(())
    } else {
        Err("SAMPLE_UNAVAILABLE".into())
    }
}

#[cfg(all(feature = "owner-acceptance", feature = "engineering"))]
pub fn sample_root() -> Option<&'static std::path::Path> {
    static ROOT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| match std::env::var_os("PTDS_CONNECT_RUNTIME_ROOT") {
        Some(raw) => {
            let root = PathBuf::from(raw);
            let allowed = [
                option_env!("PTDS_JOINT_QA_ROOT"),
                option_env!("PTDS_JOINT_AUDIT_ROOT"),
            ]
            .into_iter()
            .flatten()
            .any(|s| {
                let base = std::path::Path::new(s);
                root == base
                    || (root.parent() == Some(base)
                        && root
                            .file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(|name| {
                                name.strip_prefix("run-").is_some_and(|id| {
                                    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
                                })
                            }))
            });
            allowed.then_some(root)
        }
        None => Some(
            PathBuf::from(std::env::var_os("HOME")?)
                .join("Library/Application Support/PTDS/JointSamples-0270"),
        ),
    })
    .as_deref()
}

#[cfg(all(feature = "owner-acceptance", feature = "engineering"))]
pub fn prepare_sample() -> ptds_app::Result<()> {
    use ptds_app::Error;
    use std::os::unix::fs::DirBuilderExt;
    use std::path::Path;
    fn prepare(dir: &Path) -> ptds_app::Result<()> {
        let invalid = || Error::new("ENGINEERING_FIXTURE_REQUIRED");
        match std::fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() && dir.canonicalize().ok().as_deref() == Some(dir) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                prepare(dir.parent().ok_or_else(invalid)?)?;
                match std::fs::DirBuilder::new().mode(0o700).create(dir) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => prepare(dir),
                    Err(_) => Err(invalid()),
                }
            }
            _ => Err(invalid()),
        }
    }
    let root = sample_root().ok_or_else(|| Error::new("ENGINEERING_FIXTURE_REQUIRED"))?;
    prepare(&root.join("fixtures/demo-slots"))
}

#[cfg(all(feature = "owner-acceptance", feature = "engineering"))]
pub fn sample_report() -> Result<String, String> {
    sample_resource("Resources/Synthetic clinical panel.pdf", "5877fcfb184717290ce30c9ca43f4ae75c499af8929c349151a69376ec9e4d87", None)
}

#[cfg(all(feature = "owner-acceptance", feature = "engineering"))]
pub(crate) fn sample_csv() -> Result<String, String> {
    sample_resource(
        "Resources/preview-steps.csv",
        "c78ea8356e922be0285fe17367a7ca20d486addc21bac36d20f095c8f6b07d8e",
        Some(104),
    )
}

#[cfg(all(feature = "owner-acceptance", feature = "engineering"))]
fn sample_resource(relative: &str, expected_sha256: &str, expected_len: Option<u64>) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|_| "HOST_EXECUTABLE_UNAVAILABLE")?;
    let report = exe
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or("HOST_EXECUTABLE_UNAVAILABLE")?
        .join(relative);
    let metadata = std::fs::symlink_metadata(&report).map_err(|_| "SAMPLE_UNAVAILABLE")?;
    if !metadata.is_file() || expected_len.is_some_and(|size| size != metadata.len()) {
        return Err("SAMPLE_UNAVAILABLE".into());
    }
    let data = std::fs::read(&report).map_err(|_| "SAMPLE_UNAVAILABLE")?;
    if ptds_app::canonical::sha256(&data)
        != expected_sha256
    {
        return Err("SAMPLE_UNAVAILABLE".into());
    }
    report
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "SAMPLE_UNAVAILABLE".into())
}
