//! Native host inputs. Secret bytes never cross IPC or enter view snapshots.
use ptds_app::{Error, Result, ui_locale::{current, message, Language}};
use ptds_cli::oura_credentials::Secret;
use ptds_sqlite::{HostStorageScope, encryption::DataKey};
use std::path::PathBuf;

// A secret dialog reports its own terminal state. File pickers keep their original contract.
#[derive(Clone, Copy)]
enum PromptKind { Legacy, WhoopEntry }

#[cfg(target_os = "macos")]
fn run_prompt(script: &str, arguments: &[String], cancel: &dyn Fn() -> bool, kind: PromptKind) -> Result<Secret> {
    use std::{io::Read, process::{Command, Stdio}, time::{Duration, Instant}};
    if cancel() { return Err(Error::new("CANCELLED")); }
    let mut child = Command::new("/usr/bin/osascript")
        .arg("-e").arg(script).args(arguments)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_| Error::new("NATIVE_INPUT_UNAVAILABLE"))?;
    let pipe = child.stdout.take().ok_or_else(|| Error::new("NATIVE_INPUT_UNAVAILABLE"))?;
    // Read before waiting for exit. Multibyte text can exceed the OS pipe buffer.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(65_537).read_to_end(&mut bytes).map_err(|_| Error::new("NATIVE_INPUT_UNAVAILABLE"))?;
        if bytes.last() == Some(&b'\n') { bytes.pop(); }
        Secret::new(bytes)
    });
    let framed = matches!(kind, PromptKind::WhoopEntry);
    // Let the dialog deliver its own 120-second timeout before reaping a stuck process.
    let deadline = Instant::now() + Duration::from_secs(if framed { 125 } else { 120 });
    let result = loop {
        if cancel() { break Err("CANCELLED"); }
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break Ok(()),
            Ok(Some(_)) => break Err(if framed { "NATIVE_INPUT_UNAVAILABLE" } else { "CANCELLED" }),
            Err(_) => break Err("NATIVE_INPUT_UNAVAILABLE"),
            Ok(None) if Instant::now() >= deadline => {
                break Err(if framed { "NATIVE_INPUT_TIMEOUT" } else { "CANCELLED" });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
        }
    };
    if result.is_err() { let _ = child.kill(); let _ = child.wait(); }
    let output = reader.join().map_err(|_| Error::new("NATIVE_INPUT_UNAVAILABLE"))?;
    result.map_err(Error::new)?;
    if cancel() { return Err(Error::new("CANCELLED")); }
    if framed {
        decode_entry(output.map_err(|_| Error::new("NATIVE_INPUT_UNAVAILABLE"))?)
    } else {
        output
    }
}

#[cfg(not(target_os = "macos"))]
fn run_prompt(_: &str, _: &[String], _: &dyn Fn() -> bool, _: PromptKind) -> Result<Secret> {
    Err(Error::new("NATIVE_INPUT_PLATFORM_NOT_VALIDATED"))
}

fn prompt(script: &str, arguments: &[String], cancel: &dyn Fn() -> bool) -> Result<Secret> {
    run_prompt(script, arguments, cancel, PromptKind::Legacy)
}

fn decode_entry(mut reply: Secret) -> Result<Secret> {
    let code = match reply.0.as_slice() {
        b"cancel" => "CANCELLED",
        b"timeout" => "NATIVE_INPUT_TIMEOUT",
        b"empty" => "NATIVE_INPUT_EMPTY",
        b"format" => "CREDENTIAL_FORMAT",
        [b'+', _, ..] => {
            reply.0.remove(0);
            return Ok(reply);
        }
        _ => "NATIVE_INPUT_UNAVAILABLE",
    };
    Err(Error::new(code))
}

pub fn whoop_setup_secret(cancel: &dyn Fn() -> bool) -> Result<Secret> {
    framed_secret(label("native.whoop.setup.secret"),label("native.done"),cancel)
}
pub fn garmin_personal_key(span:u8,cancel:&dyn Fn()->bool)->Result<Secret>{
    let (prompt,accept)=if matches!(current(),Some(Language::English)){
        (format!("Enter your Garmin Connect mainland China personal key. Save your daily steps for the last {span} days to this space on this Mac and turn on automatic sync. You can stop syncing at any time."),"Connect and sync")
    }else{
        (format!("输入佳明中国个人密钥。将最近 {span} 天的每日步数保存到这台 Mac 的当前空间，并开启自动同步。你可以随时停止。"),"连接并同步")
    };
    framed_secret(prompt,accept.into(),cancel)
}
fn framed_secret(question:String,accept:String,cancel:&dyn Fn()->bool)->Result<Secret>{
    let script = r#"on run argv
activate
try
    set response to display dialog (item 1 of argv) default answer "" with hidden answer buttons {(item 2 of argv), (item 3 of argv)} default button (item 3 of argv) cancel button (item 2 of argv) giving up after 120
    if gave up of response then return "timeout"
    set entryText to text returned of response
    if entryText is "" then return "empty"
    if (length of entryText) > 4096 then return "format"
    return "+" & entryText
on error number -128
    return "cancel"
end try
end run"#;
    let args = [question, label("native.cancel"), accept];
    run_prompt(script, &args, cancel, PromptKind::WhoopEntry)
}

fn label(key: &str) -> String {
    message(current().unwrap_or(Language::Chinese),key).to_owned()
}

// Only display strings cross argv. The typed value stays on the private stdout pipe.
fn secure_dialog(question:String, accept:&str, max:usize, cancel:&dyn Fn()->bool) -> Result<Secret> {
    let script=r#"on run argv
activate
set r to display dialog (item 1 of argv) default answer "" with hidden answer buttons {(item 2 of argv),(item 3 of argv)} default button (item 3 of argv) cancel button (item 2 of argv) giving up after 120
if gave up of r then error number -128
if length of text returned of r > (item 4 of argv as integer) then error number -128
return text returned of r
end run"#;
    prompt(script,&[question,label("native.cancel"),label(accept),max.to_string()],cancel)
}

pub fn eight_account_login(cancel:&dyn Fn()->bool)->Result<Secret>{
    let en=matches!(current(),Some(Language::English));
    let email=secure_dialog(if en{"Eight Sleep account email"}else{"Eight Sleep 个人账号邮箱"}.into(),"native.store",320,cancel)?;
    let password=secure_dialog(if en{"Eight Sleep account password"}else{"Eight Sleep 个人账号密码"}.into(),"native.store",4096,cancel)?;
    let email_text=std::str::from_utf8(&email.0).map_err(|_|Error::new("EIGHT_LOCAL_INPUT"))?;
    let password_text=std::str::from_utf8(&password.0).map_err(|_|Error::new("EIGHT_LOCAL_INPUT"))?;
    let data=serde_json::to_vec(&[email_text,password_text]).map_err(|_|Error::new("EIGHT_LOCAL_INPUT"))?;
    Secret::new(data)
}

fn credential_question(provider: &str, language: Language) -> Result<String> {
    let name = match provider {
        "OURA" => "Oura",
        "WHOOP" => "WHOOP",
        _ => return Err(Error::new("PROVIDER_BINDING")),
    };
    Ok(message(language, "native.credential").replace("{provider}", name))
}

/// Owner installs a personally held application credential locally. No secret crosses IPC.
pub fn application_secret(provider: &str, cancel: &dyn Fn() -> bool) -> Result<Secret> {
    let question = credential_question(provider, current().unwrap_or(Language::Chinese))?;
    secure_dialog(question, "native.store", 4096, cancel)
}

pub fn recovery(confirm: bool, cancel: &dyn Fn() -> bool) -> Result<DataKey> {
    let first = secure_dialog(label("native.passphrase"),"native.continue",1024,cancel)?;
    if confirm {
        let second = secure_dialog(label("native.passphrase.again"),"native.continue",1024,cancel)?;
        if first.0 != second.0 {
            return Err(Error::new("RECOVERY_CONFIRMATION_MISMATCH"));
        }
    }
    DataKey::recovery_phrase(first.0.to_vec())
}
pub fn backup(scope: &HostStorageScope, cancel: &dyn Fn() -> bool) -> Result<PathBuf> {
    let directory = scope.root().join("backups");
    scope.directory(&directory, false)?;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&directory).map_err(|_| Error::new("BACKUP_LIST_UNAVAILABLE"))? {
        let entry = entry.map_err(|_| Error::new("BACKUP_LIST_UNAVAILABLE"))?;
        let name = entry
            .file_name()
            .to_str()
            .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?
            .to_owned();
        if !name.is_empty()
            && name.len() <= 128
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            && scope.category(&entry.path(), "backups", false).is_ok()
        {
            names.push(name);
        }
        if names.len() > 128 {
            return Err(Error::new("BACKUP_SELECTION_LIMIT"));
        }
    }
    names.sort();
    if names.is_empty() {
        return Err(Error::new("SELECT_BACKUP_FIRST"));
    }
    let script = r#"on run argv
activate
set choice to choose from list (items 3 thru -1 of argv) with title (item 1 of argv) with prompt (item 2 of argv) without multiple selections allowed
if choice is false then error number -128
return item 1 of choice
end run"#;
    let mut display=vec![label("native.choose.backup"),label("native.restore.scope")];
    display.extend(names.iter().cloned());
    let selected = prompt(script, &display, cancel)?;
    let name = std::str::from_utf8(&selected.0).map_err(|_| Error::new("PATH_NOT_ADMITTED"))?;
    if !names.iter().any(|n| n == name) {
        return Err(Error::new("PATH_NOT_ADMITTED"));
    }
    let path = directory.join(name);
    scope.category(&path, "backups", false)?;
    Ok(path)
}

/// Native selection returns only a non-secret signed release path, never its contents to JS.
#[cfg(not(feature = "engineering"))]
pub fn release_file(cancel: &dyn Fn() -> bool) -> Result<PathBuf> {
    public_file("native.choose.release",cancel)
}

#[cfg(not(feature = "engineering"))]
pub fn supplement_file(cancel:&dyn Fn()->bool)->Result<PathBuf> {
    public_file("native.choose.supplement",cancel)
}

fn choose_file(title:&str,cancel:&dyn Fn()->bool)->Result<Secret>{
    prompt(r#"on run argv
activate
set selected to choose file with prompt (item 1 of argv)
return POSIX path of selected
end run"#,&[label(title)],cancel)
}
#[cfg(not(feature = "engineering"))]
fn public_file(title:&str,cancel:&dyn Fn()->bool)->Result<PathBuf>{
    let selected=choose_file(title,cancel)?;
    let path = std::str::from_utf8(&selected.0).map_err(|_| Error::new("CONFIGURATION_PATH"))?;
    Ok(PathBuf::from(path))
}

/// The native picker accepts only a bounded public client descriptor. A client key,
/// when required, is entered separately without passing through the WebView.
#[cfg(not(feature = "engineering"))]
pub fn eight_node_profile(cancel: &dyn Fn() -> bool) -> Result<(ptds_cli::eight_sleep::personal::node_profile::NodeProfile, Option<Secret>)> {
    use ptds_cli::eight_sleep::personal::node_profile::NodeProfile;
    use std::io::Read;
    let invalid = || Error::new("EIGHT_PROFILE_INVALID");
    let path = public_file("native.eight.node_profile", cancel)?;
    let meta = std::fs::symlink_metadata(&path).map_err(|_| invalid())?;
    if !meta.is_file() || meta.len() > 4096 || !path.is_absolute()
        || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) { return Err(invalid()); }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os="macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Darwin fcntl.h: O_NOFOLLOW | O_NONBLOCK; never follow a swapped link or block on a FIFO.
        options.custom_flags(0x0100 | 0x0004);
    }
    let file = options.open(path).map_err(|_| invalid())?;
    let actual = file.metadata().map_err(|_| invalid())?;
    if !actual.is_file() || actual.len() > 4096 { return Err(invalid()); }
    let mut bytes = Vec::new();
    file.take(4097).read_to_end(&mut bytes).map_err(|_| invalid())?;
    let selected = Secret::new(bytes).map_err(|_|invalid())?;
    let config = NodeProfile::parse(&selected.0)?;
    let key = if config.needs_key() {
        Some(secure_dialog(label("native.eight.client_key"), "native.store", 4096, cancel)?)
    } else { None };
    Ok((config, key))
}

pub fn member_csv(cancel:&dyn Fn()->bool)->Result<Vec<u8>>{
    use std::io::Read;
    let selected=choose_file("native.choose.export",cancel)?;
    let p=PathBuf::from(std::str::from_utf8(&selected.0).map_err(|_|Error::new("OURA_EXPORT_SHAPE"))?);
    if !p.extension().is_some_and(|x|x.eq_ignore_ascii_case("csv")) || !p.is_absolute() || p.canonicalize().ok().as_ref()!=Some(&p){return Err(Error::new("OURA_EXPORT_SHAPE"));}
    let f=std::fs::File::open(&p).map_err(|_|Error::new("IMPORT_READ"))?;
    if !f.metadata().is_ok_and(|m|m.is_file() && m.len()<=ptds_app::csv_input::MAX_BYTES as u64){return Err(Error::new("IMPORT_READ"));}
    let mut bytes=Vec::new();f.take(ptds_app::csv_input::MAX_BYTES as u64+1).read_to_end(&mut bytes).map_err(|_|Error::new("IMPORT_READ"))?;
    Ok(bytes)
}

#[cfg(test)]
mod credential_wording {
    use super::*;

    #[test]
    fn names_in_native_questions_leave_provider_identity_exact() {
        for lang in [Language::Chinese, Language::English] {
            for (id, name) in [("OURA", "Oura"), ("WHOOP", "WHOOP")] {
                let question = credential_question(id, lang).unwrap();
                assert_eq!(question, message(lang, "native.credential").replace("{provider}", name));
                assert!(!question.contains("OURA"));
            }
            for invalid in ["Oura", "OTHER", ""] {
                assert_eq!(credential_question(invalid, lang).unwrap_err().code, "PROVIDER_BINDING");
            }
        }
    }
}
