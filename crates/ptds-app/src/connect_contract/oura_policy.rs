//! Issuer attestation concerns the application and allowed processing. A derived
//! node record is admitted only by the existing confirmed Store transition.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    format: String,
    base_file_sha256: String,
    decision: StandingDecision,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedPolicy {
    policy: Policy,
    signature: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeRecord {
    policy: SignedPolicy,
    binding: StandingDeviceBinding,
    grant: Health7Grant,
}

/// This view is for historical queries. Authority for a new read or change
/// always comes from VerifiedHealth7Grant and the local Store.
pub struct RecordedFields { pub grant: Health7Grant }

pub fn record_fields(raw: &str) -> std::result::Result<RecordedFields, serde_json::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Record { Node(NodeRecord), Legacy(SignedHealth7Grant) }
    let grant = match serde_json::from_str(raw)? {
        Record::Node(node) => node.grant,
        Record::Legacy(legacy) => legacy.grant,
    };
    Ok(RecordedFields { grant })
}

impl SignedPolicy {
    fn derive(&self, base: &RuntimeAdmission, binding: &StandingDeviceBinding, at: u64) -> Result<Health7Grant> {
        if self.policy.format != "PTDS-OURA-PERSONAL-NODE/1"
            || self.policy.base_file_sha256 != base.file_digest()
            || self.policy.decision.application != "PTDS Connect" {
            return Err(Error::new("HEALTH7_BINDING"));
        }
        let payload = canonical::bytes(&canonical::value(&self.policy)?)?;
        UnparsedPublicKey::new(&ED25519, &base.verification_key)
            .verify(&payload, &unhex(&self.signature)?)
            .map_err(|_| Error::new("HEALTH7_SIGNATURE"))?;
        Health7Grant::from_standing_decision(binding, &self.policy.decision, base, at)
    }
}

pub fn bind(raw: &[u8], base: &RuntimeAdmission, binding: StandingDeviceBinding, now: u64) -> Result<Vec<u8>> {
    if raw.len() > 16384 { return Err(Error::new("HEALTH7_SIZE")); }
    let policy: SignedPolicy = serde_json::from_slice(raw).map_err(|_| Error::new("HEALTH7_FORMAT"))?;
    let grant = policy.derive(base, &binding, now)?;
    // The pre-existing on-device binding includes an integer schema version.
    // Only the signed policy uses canonical protocol JSON; the stored envelope
    // is hashed byte-for-byte and revalidated on every new use.
    serde_json::to_vec(&NodeRecord { policy, binding, grant }).map_err(|_| Error::new("HEALTH7_FORMAT"))
}

pub(super) fn verify_node_record(raw: &[u8], base: &RuntimeAdmission) -> Result<VerifiedHealth7Grant> {
    let record: NodeRecord = serde_json::from_slice(raw).map_err(|_| Error::new("HEALTH7_FORMAT"))?;
    // Historical verification must remain possible after expiry. New access
    // separately checks the current clock, connection generation and consent.
    let issued = crate::grants::uint(&record.policy.policy.decision.issued_unix)?;
    let expected = record.policy.derive(base, &record.binding, issued)?;
    if record.grant != expected { return Err(Error::new("HEALTH7_BINDING")); }
    Ok(VerifiedHealth7Grant { grant: expected, file_digest: canonical::sha256(raw) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn independently_signed_clients_use_their_own_redirect_and_local_permission() {
        let key = Ed25519KeyPair::generate().unwrap();
        let mut release: SignedRelease = serde_json::from_str(include_str!(
            "../../../../resources/connect/production-profile-template-v4.json")).unwrap();
        let r = &mut release.release;
        r.format = OURA_MOI_PROFILE.into();
        r.auth_origin = "http://127.0.0.1:17890".into();
        r.vendor_origin = r.oura_profile().unwrap().origin.into();
        r.app_policy.app.app_id = "ptds.personal.rehearsal".into();
        r.app_policy.app.providers[0].client_id = "other-authorised-application".into();
        r.app_policy.app.providers[1].status = "UNCONFIGURED".into();
        r.app_policy.app.providers[1].client_id.clear();
        let scope = r.app_policy.policy.connection_scope.as_mut().unwrap();
        scope.service_origin = r.auth_origin.clone();
        scope.basis_sha256 = "cd".repeat(32);
        r.issued_unix = "1000".into();
        r.expires_unix = "2000".into();
        r.new_access_enabled = true;
        release.signature = hex(key.sign(&canonical::bytes(&canonical::value(r).unwrap()).unwrap()).as_ref());
        let raw = serde_json::to_vec(&release).unwrap();
        let admission = |id:&str| RuntimeAdmission::production(&raw, key.public_key().as_ref(), id, 1500).unwrap();
        let a = admission(&"a".repeat(32));
        let b = admission(&"b".repeat(32));
        a.check_health_base(&raw,1500).unwrap();
        b.check_local_whoop_upgrade().unwrap();
        let policy = Policy {format:"PTDS-OURA-PERSONAL-NODE/1".into(),base_file_sha256:a.file_digest().into(),
            decision:StandingDecision {decision_id:"1".repeat(32),application:"PTDS Connect".into(),
                purpose:"OURA_OWNER_SELECTED_HISTORY_STEPS_SLEEP_UNTIL_STOPPED".into(),
                source_sha256:"ca".repeat(32),continuous_reading:"local test scope".into(),
                retained_values:"local retained values".into(),withdrawal_and_erasure:"local control".into(),
                date_boundaries:"vendor dates".into(),issued_unix:"1100".into(),expires_unix:"1900".into()} };
        let signature = hex(key.sign(&canonical::bytes(&canonical::value(&policy).unwrap()).unwrap()).as_ref());
        let template = serde_json::to_vec(&SignedPolicy{policy,signature}).unwrap();
        let binding = |base:&RuntimeAdmission, id:&str| StandingDeviceBinding{
            device:Health7DeviceBinding {schema:8,base_file_sha256:base.file_digest().into(),base_release_digest:base.digest().into(),
                asset_profile_digest:base.profile().digest().unwrap(),issuer_key_sha256:base.issuer_key_digest(),
                installation:base.installation().into(),space:id.repeat(32),principal:id.repeat(32),branch:"c".repeat(32),
                epoch:"1".into(),revision:"1".into(),previous:None},
            connection:StandingConnection {connection_id:id.repeat(32),generation:"1".into(),token_request:"d".repeat(32)}};
        let one = bind(&template,&a,binding(&a,"3"),1500).unwrap();
        let two = bind(&template,&b,binding(&b,"4"),1500).unwrap();
        assert_ne!(one,two);
        let accepted = VerifiedHealth7Grant::verify(&one,&a).unwrap();
        accepted.current(&a,1500).unwrap();
        assert!(accepted.current(&a,1900).is_err());
        assert!(VerifiedHealth7Grant::verify(&one,&b).is_err());
        VerifiedHealth7Grant::verify(&two,&b).unwrap();
        let mut altered:serde_json::Value = serde_json::from_slice(&one).unwrap();
        altered["grant"]["principal"]="5".repeat(32).into();
        assert!(VerifiedHealth7Grant::verify(&serde_json::to_vec(&altered).unwrap(),&a).is_err());
        altered["policy"]["signature"]="00".repeat(64).into();
        assert!(VerifiedHealth7Grant::verify(&serde_json::to_vec(&altered).unwrap(),&a).is_err());
    }
}
