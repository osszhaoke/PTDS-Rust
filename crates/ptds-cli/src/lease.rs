use ptds_app::{Error, Result};
use std::process::Command;
/// Admission is limited to the explicitly authorized root on a local APFS volume.
/// The Store owns the actual OS lock; this check never infers exclusivity from a PID.
pub fn admit(scope: &ptds_sqlite::HostStorageScope) -> Result<()> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err(Error::new("PLATFORM_NOT_ADMITTED"));
    }
    let root = scope.root();
    let df = Command::new("/bin/df")
        .args([
            "-P",
            root.to_str()
                .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?,
        ])
        .output()
        .map_err(|_| Error::new("FILESYSTEM_UNKNOWN"))?;
    if !df.status.success() {
        return Err(Error::new("FILESYSTEM_UNKNOWN"));
    }
    let out = std::str::from_utf8(&df.stdout).map_err(|_| Error::new("FILESYSTEM_UNKNOWN"))?;
    let device = out
        .lines()
        .nth(1)
        .and_then(|l| l.split_whitespace().next())
        .ok_or_else(|| Error::new("FILESYSTEM_UNKNOWN"))?;
    if !device.starts_with("/dev/disk") {
        return Err(Error::new("FILESYSTEM_NOT_ADMITTED"));
    }
    let info = Command::new("/usr/sbin/diskutil")
        .args(["info", "-plist", device])
        .output()
        .map_err(|_| Error::new("FILESYSTEM_UNKNOWN"))?;
    let info = std::str::from_utf8(&info.stdout).map_err(|_| Error::new("FILESYSTEM_UNKNOWN"))?;
    if !info
        .split_whitespace()
        .collect::<String>()
        .contains("<key>FilesystemType</key><string>apfs</string>")
    {
        return Err(Error::new("FILESYSTEM_NOT_ADMITTED"));
    }
    Ok(())
}
