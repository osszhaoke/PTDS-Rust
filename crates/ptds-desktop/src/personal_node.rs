//! Select only established local product locations before accessing any credentials.
use ptds_app::{Error, Result};
use std::{fs, io::ErrorKind, path::{Path, PathBuf}};

const LEGACY: &str = "OwnerAcceptance-0270";
// A relative link is an atomic name-only preference; never follow it to open the database.
const PRIMARY: &str = "personal-primary-v1";

fn populated(root: &Path) -> Result<bool> {
    let spaces = root.join("spaces");
    for path in [root, spaces.as_path(), &spaces.join("local-assets")] {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() && path.canonicalize().ok().as_deref() == Some(path) => (),
            Ok(_) => return Err(Error::new("PERSONAL_NODE_PATH_INVALID")),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(Error::new("PERSONAL_NODE_UNAVAILABLE")),
        }
    }
    Ok(true)
}

fn resolve(base: &Path, selected: Option<&str>) -> Result<PathBuf> {
    if let Some(name) = selected {
        if !matches!(name, "Connect" | LEGACY) { return Err(Error::new("PERSONAL_NODE_PATH_INVALID")); }
        let root = base.join(name);
        return if populated(&root)? { Ok(root) } else { Err(Error::new("PERSONAL_NODE_UNAVAILABLE")) };
    }
    let standard = base.join("Connect");
    let previous = base.join(LEGACY);
    let has_standard = populated(&standard)?;
    let has_previous = populated(&previous)?;
    match (has_standard, has_previous) {
        (true, true) => Err(Error::new("PERSONAL_NODE_CHOICE")),
        (false, true) => Ok(previous),
        (_, false) => Ok(standard),
    }
}

fn chosen(base: &Path) -> Result<Option<&'static str>> {
    match fs::read_link(base.join(PRIMARY)) {
        Ok(target) if target.as_os_str() == "Connect" => Ok(Some("Connect")),
        Ok(target) if target.as_os_str() == LEGACY => Ok(Some(LEGACY)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err(Error::new("PERSONAL_NODE_PATH_INVALID")),
    }
}

#[cfg(all(target_os="macos",not(feature="engineering")))]
pub fn other_root(base:&Path,active:&Path)->Result<PathBuf>{
    let name=if active==base.join("Connect"){LEGACY}
        else if active==base.join(LEGACY){"Connect"}
        else{return Err(Error::new("PERSONAL_NODE_PATH_INVALID"));};
    resolve(base,Some(name))
}

pub fn root(base: &Path) -> Result<PathBuf> {
    resolve(base, chosen(base)?)
}

#[cfg(target_os="macos")]
pub fn remember(root: &Path) -> Result<()> {
    let base = root.parent().ok_or_else(|| Error::new("PERSONAL_NODE_PATH_INVALID"))?;
    let name = root.file_name().filter(|n| *n == "Connect" || *n == LEGACY)
        .ok_or_else(|| Error::new("PERSONAL_NODE_PATH_INVALID"))?;
    if !populated(root)? { return Err(Error::new("PERSONAL_NODE_UNAVAILABLE")); }
    match std::os::unix::fs::symlink(name,base.join(PRIMARY)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists
            && chosen(base)?.is_some_and(|choice| name == choice) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(Error::new("PERSONAL_NODE_ALREADY_SELECTED")),
        Err(_) => Err(Error::new("PERSONAL_NODE_UNAVAILABLE")),
    }
}

#[cfg(target_os="macos")]
pub fn select(base: &Path, action: &str) -> Result<()> {
    let name = match action {
        "OPEN_STANDARD_NODE" => "Connect",
        "OPEN_070_NODE" => LEGACY,
        _ => return Err(Error::new("INVALID_ACTION")),
    };
    remember(&resolve(base, Some(name))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn node_selection_preserves_both_roots_and_refuses_an_alias() {
        let seed = std::env::var_os("PTDS_TEST_ROOT").unwrap();
        let base = PathBuf::from(seed).join("upgrade-locations");
        fs::create_dir(&base).unwrap();
        let old = base.join(LEGACY);
        let main = base.join("Connect");
        assert_eq!(resolve(&base, None).unwrap(), main);
        fs::create_dir_all(old.join("spaces/local-assets")).unwrap();
        assert_eq!(resolve(&base, None).unwrap(), old);
        fs::create_dir_all(main.join("spaces/local-assets")).unwrap();
        assert_eq!(resolve(&base, None).unwrap_err().code, "PERSONAL_NODE_CHOICE");
        assert_eq!(resolve(&base, Some("Connect")).unwrap(), main);
        assert_eq!(resolve(&base, Some(LEGACY)).unwrap(), old);
        #[cfg(target_os="macos")]
        {
            select(&base, "OPEN_070_NODE").unwrap();
            assert_eq!(root(&base).unwrap(), old);
            assert_eq!(select(&base, "OPEN_STANDARD_NODE").unwrap_err().code, "PERSONAL_NODE_ALREADY_SELECTED");
            assert_eq!(root(&base).unwrap(), old);
            fs::remove_dir(old.join("spaces/local-assets")).unwrap();
            assert_eq!(root(&base).unwrap_err().code, "PERSONAL_NODE_UNAVAILABLE");
        }
        let parent = base.join("foreign");
        fs::create_dir(&parent).unwrap();
        std::os::unix::fs::symlink(&main, parent.join("Connect")).unwrap();
        assert_eq!(resolve(&parent,None).unwrap_err().code, "PERSONAL_NODE_PATH_INVALID");
    }
}

