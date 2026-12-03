//! Mac personal entry: fixed private scope, shared foreground services.
pub fn run(mode: &str, governance: &std::path::Path, label: &str) -> ptds_app::Result<()> {
    crate::oura_o3_host::personal(mode, governance, label)
}

pub fn retirement(label: &str, request: &str) -> ptds_app::Result<()> {
    crate::oura_o3_host::personal_retirement(label, request)
}
