use crate::{
    Error, Result, canonical,
    host_contract::{ReviewDto, ReviewResponse},
    ingest::{Candidate, ObservationData},
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_core::confirmation::{Binding, Confirmation};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub space: String,
    pub branch: String,
    pub principal: String,
    pub session: String,
    pub generation: String,
    pub epoch: String,
}
#[derive(Debug, Clone)]
pub struct Preview {
    pub id: String,
    pub source: String,
    pub request: String,
    pub revision: u64,
    pub created: u64,
    pub candidate: Candidate,
    pub selected: Vec<u64>,
    pub observation_ids: Vec<String>,
    pub digest: String,
}
pub struct Session {
    context: Context,
    release_channel: &'static str,
    active: bool,
    asset_policy: String,
    previews: BTreeMap<String, Preview>,
    challenges: BTreeMap<String, (ReviewResponse, String, u64)>,
}
pub struct PreparedSave {
    preview: Preview,
    binding: Binding,
    confirmation: Confirmation,
    origin: ReviewKind,
    branch: String,
    release_channel: &'static str,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ObservationRef {
    pub observation_id: String,
    pub revision: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub space: String,
    pub principal: String,
    pub request_id: String,
    pub command_digest: String,
    pub status: String,
    pub source_id: String,
    pub observations: Vec<ObservationRef>,
    pub data_revision: String,
    pub history_revision: String,
    pub audit_seq: String,
    pub branch_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StoredObservation {
    pub observation_id: String,
    pub revision: String,
    pub source_id: String,
    pub status: String,
    pub previous_revision: Option<String>,
    pub recorded_at: String,
    pub row: ObservationData,
}
impl Session {
    pub fn new(space: String, principal: String, epoch: u64, ids: &dyn Ids) -> Result<Self> {
        Ok(Self {
            context: Context {
                branch: space.clone(),
                space,
                principal,
                session: ids.next()?,
                generation: ids.next()?,
                epoch: epoch.to_string(),
            },
            release_channel: "LOCAL_TTY",
            active: true,
            asset_policy: "R02-SYNTHETIC/1".into(),
            previews: BTreeMap::new(),
            challenges: BTreeMap::new(),
        })
    }
    pub fn new_in_branch(
        space: String,
        principal: String,
        branch: String,
        epoch: u64,
        ids: &dyn Ids,
    ) -> Result<Self> {
        let mut s = Self::new(space, principal, epoch, ids)?;
        s.context.branch = branch;
        Ok(s)
    }
    /// New immutable channel and fresh session/generation, never retags an existing capability.
    pub fn into_local_host_ui(self, ids: &dyn Ids) -> Result<Self> {
        let c = self.context()?;
        let mut next = Self::new_in_branch(
            c.space.clone(),
            c.principal.clone(),
            c.branch.clone(),
            c.epoch.parse().map_err(|_| Error::new("POLICY_EPOCH"))?,
            ids,
        )?;
        next.release_channel = "LOCAL_HOST_UI";
        next.asset_policy = self.asset_policy.clone();
        Ok(next)
    }
    pub fn bind_asset_profile(
        &mut self,
        profile: &crate::provider_admission::AssetProfile,
    ) -> Result<()> {
        self.context()?;
        self.asset_policy = profile.policy()?;
        Ok(())
    }
    pub fn asset_policy(&self) -> Result<&str> {
        self.context()?;
        Ok(&self.asset_policy)
    }
    pub fn release_channel(&self) -> Result<&'static str> {
        self.context()?;
        Ok(self.release_channel)
    }
    pub fn context(&self) -> Result<&Context> {
        if self.active {
            Ok(&self.context)
        } else {
            Err(Error::new("SESSION_REVOKED"))
        }
    }
    pub fn has_volatile_request(&self, id: &str) -> bool {
        self.active && self.previews.values().any(|p| p.request == id)
    }
    pub fn revoke(&mut self) {
        self.active = false;
        self.previews.clear();
        self.challenges.clear();
    }
    pub fn preview(
        &mut self,
        bytes: Vec<u8>,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<String> {
        let candidate =
            crate::csv_input::parse(bytes, &crate::definitions()?, cancel)?.into_candidate();
        self.ingest(candidate, ids, clock)
    }
    pub fn ingest(
        &mut self,
        mut candidate: Candidate,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<String> {
        self.context()?;
        self.previews.retain(|_, p| {
            clock
                .millis()
                .checked_sub(p.created)
                .is_some_and(|n| n < 900_000)
        });
        if self.previews.len() >= 2 {
            return Err(Error::new("PREVIEW_LIMIT"));
        }
        if !candidate.edits.is_empty() {
            return Err(Error::new("ADAPTER_CANNOT_AUTHOR_EDITS"));
        }
        candidate.original.original_id = ids.next()?;
        candidate.locator_ids = (0..candidate.locations.len())
            .map(|_| ids.next())
            .collect::<Result<Vec<_>>>()?;
        for row in candidate
            .rows
            .iter_mut()
            .chain(candidate.base_rows.iter_mut())
        {
            let index = candidate
                .locations
                .iter()
                .position(|l| l == &row.location)
                .ok_or_else(|| Error::new("LOCATOR_MISSING"))?;
            row.locator_id = candidate.locator_ids[index].clone();
        }
        if let Some(e) = candidate.extraction.as_mut() {
            e.extraction_id = ids.next()?;
        }
        candidate.validate()?;
        let id = ids.next()?;
        let source = ids.next()?;
        let request = ids.next()?;
        let observation_ids = (0..candidate.rows.len())
            .map(|_| ids.next())
            .collect::<Result<Vec<_>>>()?;
        let mut p = Preview {
            id: id.clone(),
            source,
            request,
            revision: 1,
            created: clock.millis(),
            selected: (1..=candidate.rows.len() as u64).collect(),
            candidate,
            observation_ids,
            digest: String::new(),
        };
        p.digest = preview_digest(&p, &self.context)?;
        self.previews.insert(id.clone(), p);
        Ok(id)
    }
    pub fn get(&self, id: &str, clock: &dyn Clock) -> Result<&Preview> {
        self.context()?;
        let p = self
            .previews
            .get(id)
            .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?;
        if clock
            .millis()
            .checked_sub(p.created)
            .is_none_or(|n| n >= 900_000)
        {
            return Err(Error::new("CONFIRMATION_EXPIRED"));
        }
        Ok(p)
    }
    pub fn select(&mut self, id: &str, mut selected: Vec<u64>, clock: &dyn Clock) -> Result<()> {
        self.get(id, clock)?;
        selected.sort_unstable();
        if selected.is_empty() || selected[0] == 0 || selected.windows(2).any(|w| w[0] == w[1]) {
            return Err(Error::new("INVALID_SELECTION"));
        }
        let p = self
            .previews
            .get_mut(id)
            .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?;
        if selected.last().copied().unwrap_or(0) > p.candidate.rows.len() as u64 {
            return Err(Error::new("INVALID_SELECTION"));
        }
        p.selected = selected;
        p.revision = p
            .revision
            .checked_add(1)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
        p.digest = preview_digest(p, &self.context)?;
        Ok(())
    }
    pub fn cancel_preview(&mut self, id: &str) -> Result<()> {
        self.context()?;
        self.challenges.retain(|_, (_, preview, _)| preview != id);
        self.previews
            .remove(id)
            .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?;
        Ok(())
    }
    pub fn prepare_save(
        &self,
        id: &str,
        review: &mut dyn Review,
        clock: &dyn Clock,
    ) -> Result<PreparedSave> {
        let p = self.get(id, clock)?.clone();
        let b = binding(&p, &self.context)?;
        let summary = format!(
            "SYNTHETIC; selected {}; excluded {}; entire original retained; preview {}",
            p.selected.len(),
            p.candidate.rows.len() - p.selected.len(),
            p.digest
        );
        let origin = review.confirm("SAVE", &p.request, &summary)?;
        let confirmation = Confirmation::issue(b.clone(), p.created, clock.millis())?;
        Ok(PreparedSave {
            preview: p,
            binding: b,
            confirmation,
            origin,
            branch: self.context.branch.clone(),
            release_channel: self.release_channel,
        })
    }
    pub fn begin_review(
        &mut self,
        id: &str,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<ReviewDto> {
        let p = self.get(id, clock)?.clone();
        self.challenges.retain(|_, (_, _, created)| {
            clock
                .millis()
                .checked_sub(*created)
                .is_some_and(|n| n < 60_000)
        });
        if self.challenges.len() >= 2 {
            return Err(Error::new("REVIEW_LIMIT"));
        }
        let response = ReviewResponse {
            challenge: ids.next()?,
            candidate_revision: p.revision.to_string(),
            digest: p.digest.clone(),
            selection_digest: canonical::digest(
                "input/1",
                &serde_json::json!({"domain":"selection/1","selected":p.selected.iter().map(u64::to_string).collect::<Vec<_>>()}),
            )?,
            operation: "SAVE".into(),
            request_id: p.request.clone(),
            decision: "CONFIRM".into(),
        };
        self.challenges.insert(
            response.challenge.clone(),
            (response.clone(), id.into(), clock.millis()),
        );
        Ok(ReviewDto {
            protocol: "HOST/1".into(),
            response,
            candidate: canonical::value(&p.candidate)?,
            selected: p.selected.iter().map(u64::to_string).collect(),
            excluded: (1..=p.candidate.rows.len() as u64)
                .filter(|n| !p.selected.contains(n))
                .map(|n| n.to_string())
                .collect(),
            context: self.context()?.clone(),
            entire_original_retained: true,
        })
    }
    pub fn respond_review(
        &mut self,
        response: ReviewResponse,
        origin: ReviewKind,
        clock: &dyn Clock,
    ) -> Result<PreparedSave> {
        let (expected, id, created) = self
            .challenges
            .remove(&response.challenge)
            .ok_or_else(|| Error::new("REVIEW_UNKNOWN"))?;
        if response != expected {
            return Err(Error::new("REVIEW_MISMATCH"));
        }
        if clock
            .millis()
            .checked_sub(created)
            .is_none_or(|n| n >= 60_000)
        {
            return Err(Error::new("CONFIRMATION_EXPIRED"));
        }
        let p = self.get(&id, clock)?.clone();
        if p.digest != response.digest || p.revision.to_string() != response.candidate_revision {
            return Err(Error::new("REVIEW_STALE"));
        }
        let b = binding(&p, self.context()?)?;
        let confirmation = Confirmation::issue(b.clone(), p.created, clock.millis())?;
        Ok(PreparedSave {
            preview: p,
            binding: b,
            confirmation,
            origin,
            branch: self.context.branch.clone(),
            release_channel: self.release_channel,
        })
    }
    pub fn edit(
        &mut self,
        id: &str,
        ordinal: usize,
        field: &str,
        value: &str,
        reason: &str,
        clock: &dyn Clock,
    ) -> Result<()> {
        let old = self.get(id, clock)?.clone();
        if ordinal == 0
            || ordinal > old.candidate.rows.len()
            || reason.is_empty()
            || reason.len() > 256
            || value.len() > 4096
        {
            return Err(Error::new("INVALID_EDIT"));
        }
        let mut p = old.clone();
        let row = &mut p.candidate.rows[ordinal - 1];
        let before = canonical::value(row)?;
        match field {
            "value" => {
                row.value = value.into();
                row.canonical_value = ptds_core::numeric::Decimal::parse(value)
                    .ok()
                    .map(|v| v.canonical());
                row.value_state = if row.canonical_value.is_some() {
                    "EXACT"
                } else {
                    "UNRESOLVED"
                }
                .into();
            }
            "unit" => row.unit = value.into(),
            "metric_id" => row.metric_id = value.into(),
            _ => return Err(Error::new("EDIT_NOT_SUPPORTED")),
        }
        if row.canonical_value.is_some() {
            row.value_state = "EXACT".into();
        }
        if row.validate(&crate::definitions()?).is_err() {
            if p.candidate.source_kind != crate::source::SourceKind::ImageOcr {
                return Err(Error::new("INVALID_EDIT"));
            }
            row.value_state = "UNRESOLVED".into();
            row.canonical_value = None;
        }
        let after = canonical::value(row)?;
        p.candidate.edits.push(serde_json::json!({"edit_id":format!("{}:{}",p.id,p.revision),"from_revision":p.revision.to_string(),"ordinal":ordinal.to_string(),"field":field,"before":before,"after":after,"reason":reason,"actor":self.context.principal,"session":self.context.session}));
        p.revision = p
            .revision
            .checked_add(1)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
        p.candidate.validate()?;
        p.digest = preview_digest(&p, self.context()?)?;
        self.previews.insert(id.into(), p);
        Ok(())
    }
    pub fn validate(&self, save: &PreparedSave, clock: &dyn Clock) -> Result<()> {
        let current = binding(self.get(&save.preview.id, clock)?, self.context()?)?;
        save.confirmation.check(&current, clock.millis())?;
        Ok(())
    }
}
fn preview_digest(p: &Preview, c: &Context) -> Result<String> {
    canonical::digest(
        "preview/1",
        &serde_json::json!({"space":c.space,"branch":c.branch,"principal":c.principal,"source":p.source,"revision":p.revision.to_string(),"content":p.candidate.original.sha256,"candidate":p.candidate,"selected":p.selected.iter().map(u64::to_string).collect::<Vec<_>>(),"definitions":crate::definitions()?,"policy":"R02-SYNTHETIC/1"}),
    )
}
fn binding(p: &Preview, c: &Context) -> Result<Binding> {
    if p.selected
        .iter()
        .any(|n| p.candidate.rows[(*n - 1) as usize].value_state == "UNRESOLVED")
    {
        return Err(Error::new("UNRESOLVED_SELECTION"));
    }
    let definitions =
        canonical::digest("definition/1", &canonical::value(&crate::definitions()?)?)?;
    Ok(Binding {
        space: c.space.clone(),
        principal: c.principal.clone(),
        session: c.session.clone(),
        generation: c.generation.clone(),
        preview: p.id.clone(),
        preview_revision: p.revision,
        preview_digest: p.digest.clone(),
        selected: p.selected.clone(),
        policy: "R02-SYNTHETIC/1".into(),
        policy_epoch: c.epoch.parse().map_err(|_| Error::new("POLICY_EPOCH"))?,
        dictionary: definitions.clone(),
        rules: definitions,
        numeric: ptds_core::numeric::PROFILE.into(),
        time_profile: "TIME-FIXED-OFFSET/1".into(),
        selection_profile: "REQUIRE_SINGLE/1".into(),
        operation: "SAVE".into(),
        request: p.request.clone(),
        source: p.source.clone(),
        expected_revision: None,
        compute: false,
    })
}
impl PreparedSave {
    pub fn request(&self) -> &str {
        &self.preview.request
    }
    pub fn source(&self) -> &str {
        &self.preview.source
    }
    pub fn candidate(&self) -> &Candidate {
        &self.preview.candidate
    }
    pub fn selected(&self) -> &[u64] {
        &self.preview.selected
    }
    pub fn observation_ids(&self) -> &[String] {
        &self.preview.observation_ids
    }
    pub fn origin(&self) -> &str {
        self.origin.label()
    }
    pub fn command_digest(&self) -> Result<String> {
        canonical::digest(
            "command/1",
            &serde_json::json!({"request":self.request(),"source":self.source(),"preview":self.preview.digest,"operation":"SAVE","space":self.binding.space,"principal":self.binding.principal}),
        )
    }
    pub fn confirmation_record(&self) -> serde_json::Value {
        serde_json::json!({"space":self.binding.space,"branch":self.branch,"principal":self.binding.principal,"session":self.binding.session,"generation":self.binding.generation,"preview":self.binding.preview,"preview_revision":self.binding.preview_revision.to_string(),"preview_digest":self.binding.preview_digest,"selected":self.selected().iter().map(u64::to_string).collect::<Vec<_>>(),"policy":self.binding.policy,"policy_epoch":self.binding.policy_epoch.to_string(),"dictionary":self.binding.dictionary,"rules":self.binding.rules,"numeric":self.binding.numeric,"time_profile":self.binding.time_profile,"selection_profile":self.binding.selection_profile,"operation":self.binding.operation,"request":self.binding.request,"source":self.binding.source,"expected_revision":null,"compute":false,"origin":self.origin(),"release_channel":self.release_channel,"candidate":self.preview.candidate,"excluded":(1..=self.preview.candidate.rows.len() as u64).filter(|n|!self.selected().contains(n)).map(|n|n.to_string()).collect::<Vec<_>>()})
    }
    pub fn consume(&mut self, session: &Session, clock: &dyn Clock) -> Result<()> {
        session.validate(self, clock)?;
        self.confirmation.consume(&self.binding, clock.millis())?;
        Ok(())
    }
}
