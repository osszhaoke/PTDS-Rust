//! Offline administrator tool. No networking, Store, platform vault, or user consent.
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use ptds_app::{
    Error, Result, canonical,
    connect_contract::{Release, RuntimeAdmission, SignedRelease, hex, unhex},
};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;
fn path_check(p: &Path) -> Result<()> {
    if !p.is_absolute()
        || p.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(Error::new("INPUT_PATH"));
    }
    for a in p.ancestors() {
        if let Ok(m) = fs::symlink_metadata(a)
            && m.file_type().is_symlink()
        {
            return Err(Error::new("INPUT_PATH"));
        }
    }
    Ok(())
}
fn read(p: &Path, secret: bool) -> Result<Zeroizing<Vec<u8>>> {
    path_check(p)?;
    let m = fs::symlink_metadata(p).map_err(|_| Error::new("INPUT_UNAVAILABLE"))?;
    if !m.is_file() || m.len() > 16384 {
        return Err(Error::new("INPUT_LIMIT"));
    }
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::MetadataExt;
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        if m.uid() != unsafe { geteuid() } || m.nlink() != 1 || m.mode() & 0o077 != 0 {
            return Err(Error::new("PRIVATE_KEY_PROTECTION"));
        }
    }
    #[cfg(not(unix))]
    if secret {
        return Err(Error::new("PRIVATE_KEY_PLATFORM_NOT_VALIDATED"));
    }
    let mut bytes = Zeroizing::new(Vec::new());
    fs::File::open(p)
        .map_err(|_| Error::new("INPUT_UNAVAILABLE"))?
        .take(16385)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::new("INPUT_UNAVAILABLE"))?;
    if bytes.len() > 16384 {
        return Err(Error::new("INPUT_LIMIT"));
    }
    Ok(bytes)
}
fn create(p: &Path, bytes: &[u8]) -> Result<()> {
    path_check(p)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options
        .open(p)
        .map_err(|_| Error::new("OUTPUT_EXISTS_OR_UNAVAILABLE"))?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| Error::new("OUTPUT_INCOMPLETE"))
}
fn validate(raw: &[u8], key: &[u8], now: u64) -> Result<()> {
    if ptds_app::connect_contract::engineering_release_key(&hex(key)) {
        return Err(Error::new("ENGINEERING_KEY_REJECTED"));
    }
    let a = RuntimeAdmission::historical_configuration(raw, key, &"0".repeat(32))?;
    if !a.is_production() {
        return Err(Error::new("PRODUCTION_RELEASE_REQUIRED"));
    }
    let start = ptds_app::grants::uint(&a.release().issued_unix)?;
    let end = ptds_app::grants::uint(&a.release().expires_unix)?;
    if now < start || now >= end || end.checked_sub(start).is_none_or(|x| x > 366 * 86400) {
        return Err(Error::new("RELEASE_TIME"));
    }
    Ok(())
}
fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::new("CLOCK"))?
        .as_secs();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [mode @ ("prepare-check-only" | "sign-check-only" | "prepare-standing" | "sign-standing"), key_path, base, binding, decision, basis_record, output] => {
            use ptds_app::connect_contract::{Health7CheckDecision,Health7DeviceBinding,Health7Grant,SignedHealth7Grant,StandingDecision,StandingDeviceBinding};
            let bind=read(Path::new(binding),false)?;
            let decision=read(Path::new(decision),false)?;
            let source=read(Path::new(basis_record),false)?;
            if source.is_empty(){return Err(Error::new("HEALTH7_BASIS_SOURCE"));}
            let raw=read(Path::new(base),false)?;
            let signing=mode.starts_with("sign-");
            let supplied=read(Path::new(key_path),signing)?;
            let pair=if signing {Some(Ed25519KeyPair::from_pkcs8(&supplied).map_err(|_|Error::new("PRIVATE_KEY"))?)}else{None};
            let public=match &pair {
                Some(key)=>key.public_key().as_ref().to_vec(),
                None=>unhex(std::str::from_utf8(&supplied).map_err(|_|Error::new("PUBLIC_KEY"))?.trim())?,
            };
            let grant=if mode.ends_with("-standing") {
                let b:StandingDeviceBinding=serde_json::from_slice(&bind).map_err(|_|Error::new("HEALTH7_BINDING"))?;
                let d:StandingDecision=serde_json::from_slice(&decision).map_err(|_|Error::new("HEALTH7_BASIS"))?;
                if canonical::sha256(&source)!=d.source_sha256{return Err(Error::new("HEALTH7_BASIS_SOURCE"));}
                let base=RuntimeAdmission::historical_configuration(&raw,&public,&b.device.installation)?;
                Health7Grant::from_standing_decision(&b,&d,&base,now)?
            }else{
                let b:Health7DeviceBinding=serde_json::from_slice(&bind).map_err(|_|Error::new("HEALTH7_BINDING"))?;
                let d:Health7CheckDecision=serde_json::from_slice(&decision).map_err(|_|Error::new("HEALTH7_BASIS"))?;
                d.basis()?;
                if canonical::sha256(&source)!=d.basis_source_sha256{return Err(Error::new("HEALTH7_BASIS_SOURCE"));}
                let base=RuntimeAdmission::historical_configuration(&raw,&public,&b.installation)?;
                Health7Grant::from_device_check(&b,&d,&base,now)?
            };
            let bytes=canonical::bytes(&canonical::value(&grant)?)?;
            let result=if let Some(key)=pair {
                let signed=SignedHealth7Grant{grant,signature:hex(key.sign(&bytes).as_ref())};
                let envelope=canonical::bytes(&canonical::value(&signed)?)?;
                health7_validate(&envelope,&raw,&public,now)?;
                envelope
            }else{bytes};
            create(Path::new(output),&result)?;
        }
        ["sign-health7", private, base, input, output] => {
            let secret=read(Path::new(private),true)?;
            let key=Ed25519KeyPair::from_pkcs8(&secret).map_err(|_|Error::new("PRIVATE_KEY"))?;
            let grant:ptds_app::connect_contract::Health7Grant=serde_json::from_slice(&read(Path::new(input),false)?).map_err(|_|Error::new("HEALTH7_FORMAT"))?;
            if grant.environment=="PRODUCTION" || grant.once_only() {return Err(Error::new("HEALTH7_DECISION_REQUIRED"));}
            grant.validate()?;
            let signed=ptds_app::connect_contract::SignedHealth7Grant{signature:hex(key.sign(&canonical::bytes(&canonical::value(&grant)?)?).as_ref()),grant};
            let out=canonical::bytes(&canonical::value(&signed)?)?;
            health7_validate(&out,&read(Path::new(base),false)?,key.public_key().as_ref(),now)?;
            create(Path::new(output),&out)?;
        }
        [mode @ ("prepare-whoop-local" | "sign-whoop-local"), key_path, base, binding, start, end, output] => {
            use ptds_app::connect_contract::whoop_local::{LocalWhoopBinding, LocalWhoopGrant, SignedLocalWhoop};
            let binding: LocalWhoopBinding = serde_json::from_slice(&read(Path::new(binding), false)?)
                .map_err(|_| Error::new("WHOOP_SUPPLEMENT_BINDING"))?;
            let secret_input = *mode == "sign-whoop-local";
            let supplied = read(Path::new(key_path), secret_input)?;
            let key = if secret_input { Some(Ed25519KeyPair::from_pkcs8(&supplied)
                .map_err(|_| Error::new("PRIVATE_KEY"))?) } else { None };
            let public = match &key {
                Some(k) => k.public_key().as_ref().to_vec(),
                None => unhex(std::str::from_utf8(&supplied).map_err(|_| Error::new("PUBLIC_KEY"))?.trim())?,
            };
            let base_path = Path::new(base);
            let raw = read(base_path, false)?;
            let base = RuntimeAdmission::historical_configuration(&raw, &public, &binding.installation)?;
            let settings = base_path.with_file_name("whoop-application.json");
            let grant = match fs::symlink_metadata(&settings) {
                Ok(_) => LocalWhoopGrant::prepare_from_application(
                    &read(&settings, false)?, &base, &binding, start, end, now,
                )?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound =>
                    LocalWhoopGrant::prepare(&base, &binding, start, end, now)?,
                Err(_) => return Err(Error::new("INPUT_UNAVAILABLE")),
            };
            let canonical = canonical::bytes(&canonical::value(&grant)?)?;
            let output_bytes = if let Some(key) = key {
                let signed = SignedLocalWhoop { signature: hex(key.sign(&canonical).as_ref()), grant };
                let encoded = canonical::bytes(&canonical::value(&signed)?)?;
                LocalWhoopGrant::verify(&encoded, &base, &binding, now)?;
                encoded
            } else { canonical };
            create(Path::new(output), &output_bytes)?;
        }
        ["verify-whoop-local", public, base, binding, input] => {
            use ptds_app::connect_contract::whoop_local::{LocalWhoopBinding, LocalWhoopGrant};
            let binding: LocalWhoopBinding = serde_json::from_slice(&read(Path::new(binding), false)?)
                .map_err(|_| Error::new("WHOOP_SUPPLEMENT_BINDING"))?;
            let public = read(Path::new(public), false)?;
            let key = unhex(std::str::from_utf8(&public).map_err(|_| Error::new("PUBLIC_KEY"))?.trim())?;
            let base = RuntimeAdmission::historical_configuration(&read(Path::new(base), false)?, &key, &binding.installation)?;
            LocalWhoopGrant::verify(&read(Path::new(input), false)?, &base, &binding, now)?;
        }
        ["verify-health7", public, base, input] => {
            let public=read(Path::new(public),false)?;
            let key=unhex(std::str::from_utf8(&public).map_err(|_|Error::new("PUBLIC_KEY"))?.trim())?;
            health7_validate(&read(Path::new(input),false)?,&read(Path::new(base),false)?,&key,now)?;
        }
        ["generate-test-key", private, public] => generate(Path::new(private),Path::new(public))?,
        #[cfg(unix)]
        ["generate-owner-key", destination] => {
            use std::os::unix::fs::DirBuilderExt;
            let dir=Path::new(destination);path_check(dir)?;
            // Exclusive directory, no overwrites. Only the custodian invokes this offline tool.
            fs::DirBuilder::new().mode(0o700).create(dir).map_err(|_|Error::new("OWNER_DIRECTORY_EXISTS_OR_UNAVAILABLE"))?;
            generate(&dir.join("release-private.pk8"),&dir.join("release-public.hex"))?;
        }
        ["sign", private, input, output] => {
            let secret = read(Path::new(private), true)?;
            let key = Ed25519KeyPair::from_pkcs8(&secret).map_err(|_| Error::new("PRIVATE_KEY"))?;
            let raw = read(Path::new(input), false)?;
            let release: Release =
                serde_json::from_slice(&raw).map_err(|_| Error::new("RELEASE_FORMAT"))?;
            let bytes = canonical::bytes(&canonical::value(&release)?)?;
            let envelope = SignedRelease {
                release,
                signature: hex(key.sign(&bytes).as_ref()),
            };
            let out = canonical::bytes(&canonical::value(&envelope)?)?;
            validate(&out, key.public_key().as_ref(), now)?;
            create(Path::new(output), &out)?;
        }
        ["verify", public, input] => {
            let key = read(Path::new(public), false)?;
            let key = unhex(
                std::str::from_utf8(&key)
                    .map_err(|_| Error::new("PUBLIC_KEY"))?
                    .trim(),
            )?;
            validate(&read(Path::new(input), false)?, &key, now)?;
        }
        _ => {
            return Err(Error::new(
                "USAGE: generate-owner-key NEW_PRIVATE_DIRECTORY | generate-test-key PRIVATE_PATH PUBLIC_PATH | sign PRIVATE_PATH RELEASE_PATH OUTPUT_PATH | verify PUBLIC_PATH ENVELOPE_PATH",
            ));
        }
    }
    println!("RELEASE_TOOL_OK: configuration integrity only; no CHECK/SAVE permission");
    Ok(())
}
fn health7_validate(raw:&[u8],base:&[u8],key:&[u8],now:u64)->Result<()> {
    use ptds_app::connect_contract::{SignedHealth7Grant,VerifiedHealth7Grant};
    let signed:SignedHealth7Grant=serde_json::from_slice(raw).map_err(|_|Error::new("HEALTH7_FORMAT"))?;
    let admission=RuntimeAdmission::historical_configuration(base,key,&signed.grant.installation)?;
    if admission.is_production() && ptds_app::connect_contract::engineering_release_key(&hex(key)){return Err(Error::new("ENGINEERING_KEY_REJECTED"));}
    VerifiedHealth7Grant::verify(raw,&admission)?.current(&admission,now)
}
fn generate(private:&Path,public:&Path)->Result<()> {
    let pkcs8=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).map_err(|_|Error::new("KEY_GENERATION"))?;
    let secret=Zeroizing::new(pkcs8.as_ref().to_vec());
    let key=Ed25519KeyPair::from_pkcs8(&secret).map_err(|_|Error::new("PRIVATE_KEY"))?;
    create(private,&secret)?;create(public,hex(key.public_key().as_ref()).as_bytes())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{}", e.code);
        std::process::exit(2);
    }
}
