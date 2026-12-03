//! Offline synthetic P0 candidate preview. The caller owns review, adoption and persistence.
mod catalog;
mod matching;
mod number;
mod time;

use ptds_medical_contract::{
    ClinicalValue, Error, Metric, PREVIEW_SCHEMA, PreviewRequest, PreviewResponse, ResourceSet,
    Result, TypedValue, UnknownFlagReason, VALUE_SCHEMA,
};

/// Exact content identities for the directory, unit table and their provenance shipped in this crate.
pub fn resource_set() -> Result<ResourceSet> {
    Ok(catalog::tables()?.identity.clone())
}

pub fn preview(request: &PreviewRequest, resources: &ResourceSet) -> Result<PreviewResponse> {
    preview_with_cancel(request, resources, || false)
}

/// Checks cancellation at entry, between rows and immediately before returning a complete result.
pub fn preview_with_cancel(
    request: &PreviewRequest,
    resources: &ResourceSet,
    mut cancelled: impl FnMut() -> bool,
) -> Result<PreviewResponse> {
    let mut checkpoint = || {
        if cancelled() {
            Err(Error::new("CANCELLED"))
        } else {
            Ok(())
        }
    };
    checkpoint()?;
    if let Err(e) = request.validate(resources) {
        if e.code == "LOCATION_INVALID"
            && request
                .rows
                .iter()
                .flat_map(|r| std::iter::once(&r.location).chain(&r.other_locations))
                .any(|l| l.page.parse::<u32>().is_ok_and(|page| page > 32))
        {
            return Err(Error::new("PAGE_LIMIT"));
        }
        return Err(e);
    }
    let tables = catalog::tables()?;
    if resources != &tables.identity {
        return Err(Error::new("RESOURCE_SET_UNSUPPORTED"));
    }
    let mut rows = Vec::with_capacity(request.rows.len());
    for row in &request.rows {
        checkpoint()?;
        // Request validation has already checked the numeric page representation.
        let page = row
            .location
            .page
            .parse::<u32>()
            .map_err(|_| Error::new("LOCATION_INVALID"))?;
        rows.push((page, matching::match_row(request, row, tables)?));
    }
    rows.sort_unstable_by(|(ap, a), (bp, b)| (ap, &a.row_key).cmp(&(bp, &b.row_key)));
    checkpoint()?;
    Ok(PreviewResponse {
        schema: PREVIEW_SCHEMA.into(),
        resource_set_digest: request.resource_set_digest.clone(),
        rows: rows.into_iter().map(|(_, row)| row).collect(),
    })
}

/// Constructs a proposed typed value only from an explicit manual choice. The host binds its
/// author, clinical day, confirmation and entry key when adopting it.
pub fn manual_flag(
    metric_id: Metric,
    state: Option<bool>,
    reason: Option<UnknownFlagReason>,
) -> Result<TypedValue> {
    let proposed = TypedValue {
        schema: VALUE_SCHEMA.into(),
        metric_id,
        value: ClinicalValue::Flag { state, reason },
    };
    proposed.validate()?;
    Ok(proposed)
}
