use crate::domain::effective_authority::AuthorizedWorkContext;
use crate::domain::permission_catalog::{PermissionAvailability, PermissionCatalog};
use crate::domain::workflow_access::WorkflowOfflineGrant;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct InstallationId(String);

impl InstallationId {
    pub fn new(value: impl Into<String>) -> Result<Self, BusinessError> {
        let value = value.into();
        if !valid_text(&value) {
            return Err(pair_request_invalid());
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for InstallationId {
    type Error = BusinessError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<InstallationId> for String {
    fn from(value: InstallationId) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PairState {
    #[serde(alias = "pending")]
    Proposed,
    Active,
    Suspended,
    Revoked,
    Detached,
}

impl PairState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Active => "active",
            Self::Suspended => "suspended",
            Self::Revoked => "revoked",
            Self::Detached => "detached",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "proposed" | "pending" => Some(Self::Proposed),
            "active" => Some(Self::Active),
            "suspended" => Some(Self::Suspended),
            "revoked" => Some(Self::Revoked),
            "detached" => Some(Self::Detached),
            _ => None,
        }
    }

    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Proposed)
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Revoked | Self::Detached)
    }

    pub fn can_transition_to(&self, next: Self) -> bool {
        match self {
            Self::Proposed => matches!(next, Self::Active | Self::Revoked),
            Self::Active => matches!(next, Self::Suspended | Self::Revoked | Self::Detached),
            Self::Suspended => matches!(next, Self::Active | Self::Revoked | Self::Detached),
            Self::Revoked | Self::Detached => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SharingDisposition {
    Shareable,
    ShareableMasked,
    NotShareable,
}

impl SharingDisposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Shareable => "shareable",
            Self::ShareableMasked => "shareable_masked",
            Self::NotShareable => "not_shareable",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "shareable" => Some(Self::Shareable),
            "shareable_masked" => Some(Self::ShareableMasked),
            "not_shareable" => Some(Self::NotShareable),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSharingKey {
    pub app_id: String,
    pub module_id: String,
    pub record_type: String,
    pub field_id: String,
}

pub const DEFAULT_FIELD_ID: &str = "*";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSharingPolicy {
    pub pair_id: RecordId,
    pub app_id: String,
    pub module_id: String,
    pub record_type: String,
    pub field_id: String,
    pub sharing: SharingDisposition,
    pub purpose: String,
    pub approver_person_id: String,
    pub effective_at: i64,
    pub grant_revision: String,
    pub version: i64,
    pub field_class: Option<FieldClass>,
    pub fresh_until: Option<i64>,
}

impl FieldSharingPolicy {
    pub fn key(&self) -> FieldSharingKey {
        FieldSharingKey {
            app_id: self.app_id.clone(),
            module_id: self.module_id.clone(),
            record_type: self.record_type.clone(),
            field_id: self.field_id.clone(),
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.app_id)
            || self.module_id.chars().count() > 200
            || self.module_id.chars().any(char::is_control)
            || !valid_text(&self.record_type)
            || !valid_text(&self.field_id)
            || !valid_text(&self.approver_person_id)
            || !hex64(&self.grant_revision)
            || self.effective_at <= 0
            || self.version <= 0
            || self.fresh_until.is_none_or(|until| until <= self.effective_at)
            || (self.sharing != SharingDisposition::NotShareable && !valid_text(&self.purpose))
        {
            return Err(field_policy_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharingDecision {
    Share,
    ShareMasked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldDisposition {
    Locked,
    Ranged { min: i64, max: i64 },
    Delegated { min: i64, max: i64 },
}

impl FieldDisposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Locked => "locked",
            Self::Ranged { .. } => "ranged",
            Self::Delegated { .. } => "delegated",
        }
    }

    pub fn contains(&self, value: i64) -> bool {
        match self {
            Self::Locked => false,
            Self::Ranged { min, max } | Self::Delegated { min, max } => {
                *min <= value && value <= *max
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldAccess {
    pub disposition: FieldDisposition,
    pub can_read: bool,
    pub can_write: bool,
    pub can_export: bool,
}

impl FieldAccess {
    pub const DENY_ALL: Self = Self {
        disposition: FieldDisposition::Locked,
        can_read: false,
        can_write: false,
        can_export: false,
    };

    pub fn validate(&self) -> Result<(), BusinessError> {
        match self.disposition {
            FieldDisposition::Locked => Ok(()),
            FieldDisposition::Ranged { min, max } | FieldDisposition::Delegated { min, max } => {
                if min <= max {
                    Ok(())
                } else {
                    Err(field_disposition_invalid())
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldAccessGrant {
    pub key: FieldSharingKey,
    pub access: FieldAccess,
}

#[derive(Clone, Debug)]
pub struct ProposePair {
    pub id: RecordId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub initiator_company_id: CompanyId,
    pub peer_company_id: CompanyId,
    pub initiator_installation_id: InstallationId,
    pub peer_installation_id: InstallationId,
    pub peer_fingerprint: String,
    pub confirmed_fingerprint: String,
    pub agreement_ref: String,
    pub grant_revision: String,
    pub initiator_person_id: String,
    pub initiator_user_id: UserId,
    pub proposed_at: i64,
    pub effective_at: Option<i64>,
    pub expires_at: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct DecidePair {
    pub approver_person_id: String,
    pub approver_user_id: UserId,
    pub peer_fingerprint: String,
    pub peer_grant_revision: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallationPair {
    pub id: RecordId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub initiator_company_id: CompanyId,
    pub peer_company_id: CompanyId,
    pub initiator_installation_id: InstallationId,
    pub peer_installation_id: InstallationId,
    pub peer_fingerprint: String,
    pub agreement_ref: String,
    pub grant_revision: String,
    pub state: PairState,
    pub version: i64,
    pub initiator_person_id: String,
    pub initiator_user_id: UserId,
    pub peer_approver_person_id: Option<String>,
    pub peer_approver_user_id: Option<UserId>,
    pub proposed_at: i64,
    pub effective_at: Option<i64>,
    pub expires_at: Option<i64>,
    pub decided_at: Option<i64>,
    pub terminal_at: Option<i64>,
}

impl InstallationPair {
    pub fn require_active(&self) -> Result<(), BusinessError> {
        match self.state {
            PairState::Active => Ok(()),
            PairState::Proposed => Err(pair_not_active()),
            PairState::Suspended => Err(pair_suspended()),
            PairState::Revoked => Err(pair_revoked()),
            PairState::Detached => Err(pair_detached()),
        }
    }

    pub fn activate(&mut self, decide: &DecidePair, now: i64) -> Result<(), BusinessError> {
        if self.state.is_terminal() {
            return Err(pair_terminal());
        }
        if self.state != PairState::Proposed {
            return Err(pair_state_invalid());
        }
        if decide.expected_version != self.version {
            return Err(pair_revision_stale());
        }
        if self.expires_at.is_some_and(|expiry| now >= expiry) {
            return Err(pair_proposal_expired());
        }
        if decide.approver_person_id == self.initiator_person_id
            || decide.approver_user_id == self.initiator_user_id
        {
            return Err(self_approval_forbidden());
        }
        if decide.peer_fingerprint != self.peer_fingerprint {
            return Err(fingerprint_mismatch());
        }
        if decide.peer_grant_revision != self.grant_revision {
            return Err(grant_revision_mismatch());
        }
        self.state = PairState::Active;
        self.version += 1;
        self.peer_approver_person_id = Some(decide.approver_person_id.clone());
        self.peer_approver_user_id = Some(decide.approver_user_id.clone());
        self.decided_at = Some(now);
        if self.effective_at.is_none() {
            self.effective_at = Some(now);
        }
        Ok(())
    }

    pub fn suspend(&mut self, expected_version: i64) -> Result<(), BusinessError> {
        self.transition(PairState::Suspended, expected_version, None)
    }

    pub fn resume(&mut self, expected_version: i64, now: i64) -> Result<(), BusinessError> {
        if self.state.is_terminal() {
            return Err(pair_terminal());
        }
        if expected_version != self.version {
            return Err(pair_revision_stale());
        }
        if self.state != PairState::Suspended {
            return Err(pair_state_invalid());
        }
        require_pair_unexpired(self, now)?;
        self.transition(PairState::Active, expected_version, None)
    }

    pub fn revoke(&mut self, expected_version: i64, now: i64) -> Result<(), BusinessError> {
        self.transition(PairState::Revoked, expected_version, Some(now))
    }

    pub fn detach(&mut self, expected_version: i64, now: i64) -> Result<(), BusinessError> {
        self.transition(PairState::Detached, expected_version, Some(now))
    }

    pub fn detach_with_clearance(
        &mut self,
        expected_version: i64,
        work_items: &[DetachWorkItem],
        approval: &DetachApproval,
        now: i64,
    ) -> Result<DetachClearance, BusinessError> {
        let clearance = require_detach_ready(self, work_items, approval, now)?;
        self.detach(expected_version, now)?;
        Ok(clearance)
    }

    fn transition(
        &mut self,
        next: PairState,
        expected_version: i64,
        now: Option<i64>,
    ) -> Result<(), BusinessError> {
        if self.state.is_terminal() {
            return Err(pair_terminal());
        }
        if expected_version != self.version {
            return Err(pair_revision_stale());
        }
        let allowed = match next {
            PairState::Suspended => self.state == PairState::Active,
            PairState::Active => self.state == PairState::Suspended,
            PairState::Revoked => matches!(
                self.state,
                PairState::Proposed | PairState::Active | PairState::Suspended
            ),
            PairState::Detached => {
                matches!(self.state, PairState::Active | PairState::Suspended)
            }
            PairState::Proposed => false,
        };
        if !allowed || !self.state.can_transition_to(next) {
            return Err(pair_state_invalid());
        }
        self.state = next;
        self.version += 1;
        if next.is_terminal() {
            self.terminal_at = now;
        }
        Ok(())
    }
}

pub fn propose_pair(input: ProposePair) -> Result<InstallationPair, BusinessError> {
    if !valid_text(&input.agreement_ref)
        || input.agreement_ref.chars().count() > 500
        || !hex64(&input.peer_fingerprint)
        || !hex64(&input.grant_revision)
        || !valid_text(&input.initiator_person_id)
        || input.proposed_at <= 0
        || input
            .expires_at
            .is_some_and(|expiry| expiry <= input.proposed_at)
        || input.effective_at.is_some_and(|effective| effective <= 0)
    {
        return Err(pair_request_invalid());
    }
    if input.initiator_installation_id == input.peer_installation_id {
        return Err(pair_request_invalid());
    }
    if input.initiator_company_id != input.company_id || input.peer_company_id != input.company_id {
        return Err(cross_company_forbidden());
    }
    if input.confirmed_fingerprint != input.peer_fingerprint {
        return Err(fingerprint_mismatch());
    }
    Ok(InstallationPair {
        id: input.id,
        holding_id: input.holding_id,
        company_id: input.company_id.clone(),
        initiator_company_id: input.initiator_company_id,
        peer_company_id: input.peer_company_id,
        initiator_installation_id: input.initiator_installation_id,
        peer_installation_id: input.peer_installation_id,
        peer_fingerprint: input.peer_fingerprint,
        agreement_ref: input.agreement_ref,
        grant_revision: input.grant_revision,
        state: PairState::Proposed,
        version: 1,
        initiator_person_id: input.initiator_person_id,
        initiator_user_id: input.initiator_user_id,
        peer_approver_person_id: None,
        peer_approver_user_id: None,
        proposed_at: input.proposed_at,
        effective_at: input.effective_at,
        expires_at: input.expires_at,
        decided_at: None,
        terminal_at: None,
    })
}

pub fn validate_field_sharing_register(
    policies: &[FieldSharingPolicy],
) -> Result<(), BusinessError> {
    let mut seen: Vec<&FieldSharingPolicy> = Vec::with_capacity(policies.len());
    for policy in policies {
        policy.validate()?;
        if let Some(existing) = seen.iter().find(|prior| {
            prior.pair_id == policy.pair_id && prior.key() == policy.key()
        }) {
            if existing.sharing != policy.sharing
                || existing.purpose != policy.purpose
                || existing.approver_person_id != policy.approver_person_id
                || existing.effective_at != policy.effective_at
                || existing.grant_revision != policy.grant_revision
                || existing.version != policy.version
                || existing.field_class != policy.field_class
                || existing.fresh_until != policy.fresh_until
            {
                return Err(field_policy_ambiguous());
            }
            return Err(field_policy_invalid());
        }
        seen.push(policy);
    }
    Ok(())
}

pub fn resolve_field_policy<'a>(
    policies: &'a [FieldSharingPolicy],
    pair_id: &RecordId,
    key: &FieldSharingKey,
) -> Result<Option<&'a FieldSharingPolicy>, BusinessError> {
    let mut exact: Option<&FieldSharingPolicy> = None;
    let mut fallback: Option<&FieldSharingPolicy> = None;
    let mut ambiguous = false;
    let mut fallback_ambiguous = false;
    for policy in policies {
        if policy.pair_id != *pair_id {
            continue;
        }
        if policy.key() == *key {
            if exact.is_some() {
                ambiguous = true;
            }
            exact = Some(policy);
        } else if policy.field_id == DEFAULT_FIELD_ID
            && policy.app_id == key.app_id
            && policy.module_id == key.module_id
            && policy.record_type == key.record_type
        {
            if fallback.is_some() {
                fallback_ambiguous = true;
            }
            fallback = Some(policy);
        }
    }
    if ambiguous || (exact.is_none() && fallback_ambiguous) {
        return Err(field_policy_ambiguous());
    }
    Ok(exact.or(fallback))
}

fn require_pair_unexpired(pair: &InstallationPair, now: i64) -> Result<(), BusinessError> {
    if pair.expires_at.is_some_and(|expiry| now >= expiry) {
        return Err(pair_expired());
    }
    Ok(())
}

fn require_publishable(policy: &FieldSharingPolicy) -> Result<(), BusinessError> {
    match policy.field_class {
        Some(kind) if kind.is_publishable() => Ok(()),
        _ => Err(field_not_shareable()),
    }
}

pub fn decide_field_sharing(
    pair: &InstallationPair,
    policies: &[FieldSharingPolicy],
    key: &FieldSharingKey,
    purpose: &str,
    grant_revision: &str,
    now: i64,
) -> Result<SharingDecision, BusinessError> {
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    if pair.initiator_company_id != pair.company_id || pair.peer_company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    let policy = resolve_field_policy(policies, &pair.id, key)?.ok_or_else(field_not_registered)?;
    policy.validate()?;
    require_publishable(policy)?;
    if policy.grant_revision != pair.grant_revision || policy.grant_revision != grant_revision {
        return Err(field_policy_stale());
    }
    if policy.effective_at > now {
        return Err(field_policy_not_effective());
    }
    if policy.fresh_until.is_none_or(|until| now >= until) {
        return Err(field_policy_expired());
    }
    match policy.sharing {
        SharingDisposition::Shareable => {
            if purpose != policy.purpose {
                return Err(field_purpose_denied());
            }
            Ok(SharingDecision::Share)
        }
        SharingDisposition::ShareableMasked => {
            if purpose != policy.purpose {
                return Err(field_purpose_denied());
            }
            Ok(SharingDecision::ShareMasked)
        }
        SharingDisposition::NotShareable => Err(field_not_shareable()),
    }
}

pub fn decide_field_sharing_with_tombstones(
    pair: &InstallationPair,
    policies: &[FieldSharingPolicy],
    tombstones: &[FieldRevocationTombstone],
    key: &FieldSharingKey,
    purpose: &str,
    grant_revision: &str,
    now: i64,
) -> Result<SharingDecision, BusinessError> {
    let decision = decide_field_sharing(pair, policies, key, purpose, grant_revision, now)?;
    let policy = resolve_field_policy(policies, &pair.id, key)?.ok_or_else(field_not_registered)?;
    require_field_not_revoked_for_key(tombstones, policy, key)?;
    Ok(decision)
}

fn field_access_gate(
    pair: &InstallationPair,
    policy: &FieldSharingPolicy,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    if pair.initiator_company_id != pair.company_id || pair.peer_company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    if policy.pair_id != pair.id {
        return Err(field_not_registered());
    }
    policy.validate()?;
    require_publishable(policy)?;
    if policy.grant_revision != pair.grant_revision || policy.grant_revision != grant_revision {
        return Err(field_policy_stale());
    }
    if policy.effective_at > now {
        return Err(field_policy_not_effective());
    }
    if policy.fresh_until.is_none_or(|until| now >= until) {
        return Err(field_policy_expired());
    }
    Ok(())
}

pub fn admit_field_write(
    pair: &InstallationPair,
    policy: &FieldSharingPolicy,
    access: &FieldAccess,
    value: i64,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    access.validate()?;
    field_access_gate(pair, policy, grant_revision, now)?;
    if !access.can_write {
        return Err(field_write_denied());
    }
    match access.disposition {
        FieldDisposition::Locked => Err(field_locked()),
        disposition if disposition.contains(value) => Ok(()),
        _ => Err(field_value_out_of_range()),
    }
}

pub fn admit_field_read(
    pair: &InstallationPair,
    policy: &FieldSharingPolicy,
    access: &FieldAccess,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    field_access_gate(pair, policy, grant_revision, now)?;
    if !access.can_read {
        return Err(field_read_denied());
    }
    Ok(())
}

pub fn admit_field_export(
    pair: &InstallationPair,
    policy: &FieldSharingPolicy,
    access: &FieldAccess,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    field_access_gate(pair, policy, grant_revision, now)?;
    if !access.can_export {
        return Err(field_export_denied());
    }
    Ok(())
}

pub fn admit_field_write_with_tombstones(
    pair: &InstallationPair,
    policy: &FieldSharingPolicy,
    tombstones: &[FieldRevocationTombstone],
    access: &FieldAccess,
    value: i64,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    admit_field_write(pair, policy, access, value, grant_revision, now)?;
    require_field_not_revoked(tombstones, policy)
}

pub fn admit_field_read_with_tombstones(
    pair: &InstallationPair,
    policy: &FieldSharingPolicy,
    tombstones: &[FieldRevocationTombstone],
    access: &FieldAccess,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    admit_field_read(pair, policy, access, grant_revision, now)?;
    require_field_not_revoked(tombstones, policy)
}

pub fn admit_field_export_with_tombstones(
    pair: &InstallationPair,
    policy: &FieldSharingPolicy,
    tombstones: &[FieldRevocationTombstone],
    access: &FieldAccess,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    admit_field_export(pair, policy, access, grant_revision, now)?;
    require_field_not_revoked(tombstones, policy)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DelegatedAccess {
    pub policy: FieldSharingPolicy,
    pub access: FieldAccess,
}

fn freshest_fresh_candidate<'a>(
    pool: &[&'a DelegatedAccess],
    now: i64,
) -> Result<Option<&'a DelegatedAccess>, BusinessError> {
    let mut freshest: Option<&DelegatedAccess> = None;
    for candidate in pool.iter().copied() {
        if candidate.policy.effective_at > now
            || candidate.policy.fresh_until.is_none_or(|until| now >= until)
        {
            continue;
        }
        match freshest {
            None => freshest = Some(candidate),
            Some(current) => {
                let rank = (candidate.policy.version, candidate.policy.effective_at);
                let held = (current.policy.version, current.policy.effective_at);
                if rank > held {
                    freshest = Some(candidate);
                } else if rank == held && candidate.access != current.access {
                    return Err(field_policy_ambiguous());
                }
            }
        }
    }
    Ok(freshest)
}

pub fn admit_field_write_most_recent_fresh(
    pair: &InstallationPair,
    candidates: &[DelegatedAccess],
    tombstones: &[FieldRevocationTombstone],
    key: &FieldSharingKey,
    value: i64,
    grant_revision: &str,
    now: i64,
) -> Result<(), BusinessError> {
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    if pair.initiator_company_id != pair.company_id || pair.peer_company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    validate_revocation_tombstones(tombstones)?;
    let mut exact: Vec<&DelegatedAccess> = Vec::new();
    let mut fallback: Vec<&DelegatedAccess> = Vec::new();
    for candidate in candidates {
        if candidate.policy.pair_id != pair.id {
            continue;
        }
        let pool = if candidate.policy.key() == *key {
            &mut exact
        } else if candidate.policy.field_id == DEFAULT_FIELD_ID
            && candidate.policy.app_id == key.app_id
            && candidate.policy.module_id == key.module_id
            && candidate.policy.record_type == key.record_type
        {
            &mut fallback
        } else {
            continue;
        };
        candidate.policy.validate()?;
        candidate.access.validate()?;
        pool.push(candidate);
    }
    let selected_is_exact = !exact.is_empty();
    let pool: &[&DelegatedAccess] = if exact.is_empty() {
        &fallback
    } else {
        &exact
    };
    if pool.is_empty() {
        return Err(field_not_registered());
    }
    let selected = freshest_fresh_candidate(pool, now)?.ok_or_else(field_policy_expired)?;
    let ceiling = if selected_is_exact {
        freshest_fresh_candidate(&fallback, now)?
    } else {
        None
    };
    if selected.policy.grant_revision != pair.grant_revision
        || selected.policy.grant_revision != grant_revision
    {
        return Err(field_policy_stale());
    }
    if tombstones
        .iter()
        .any(|tombstone| tombstone.blocks_replay_for_key(&selected.policy, key))
    {
        return Err(field_locked());
    }
    if let Some(ceiling) = ceiling {
        require_publishable(&ceiling.policy)?;
        if ceiling.policy.sharing == SharingDisposition::NotShareable {
            return Err(field_not_shareable());
        }
        if ceiling.policy.grant_revision != pair.grant_revision
            || ceiling.policy.grant_revision != grant_revision
        {
            return Err(field_policy_stale());
        }
        if tombstones
            .iter()
            .any(|tombstone| tombstone.blocks_replay_for_key(&ceiling.policy, key))
        {
            return Err(field_locked());
        }
        if !ceiling.access.can_write {
            return Err(field_write_denied());
        }
        if !ceiling.access.disposition.contains(value) {
            return Err(field_value_out_of_range());
        }
    }
    admit_field_write(
        pair,
        &selected.policy,
        &selected.access,
        value,
        grant_revision,
        now,
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevocationScope {
    Pair,
    App { app_id: String },
    Field { key: FieldSharingKey },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CentralCopyRetention {
    Retain,
    RevokeCentralCopy,
    TakeToBranch,
}

impl CentralCopyRetention {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Retain => "retain",
            Self::RevokeCentralCopy => "revoke_central_copy",
            Self::TakeToBranch => "take_to_branch",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "retain" => Some(Self::Retain),
            "revoke_central_copy" => Some(Self::RevokeCentralCopy),
            "take_to_branch" => Some(Self::TakeToBranch),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldRevocationTombstone {
    pub pair_id: RecordId,
    pub scope: RevocationScope,
    pub grant_revision: String,
    pub field_version: Option<i64>,
    pub revoked_at: i64,
    pub approver_person_id: String,
    pub reason: String,
    pub retention: CentralCopyRetention,
    pub evidence_under_hold: bool,
}

impl FieldRevocationTombstone {
    pub fn for_pair(
        pair: &InstallationPair,
        approver_person_id: &str,
        reason: &str,
        revoked_at: i64,
        retention: CentralCopyRetention,
        evidence_under_hold: bool,
    ) -> Result<Self, BusinessError> {
        if !pair.state.is_terminal() {
            return Err(revocation_tombstone_invalid());
        }
        let tombstone = Self {
            pair_id: pair.id.clone(),
            scope: RevocationScope::Pair,
            grant_revision: pair.grant_revision.clone(),
            field_version: None,
            revoked_at,
            approver_person_id: approver_person_id.to_owned(),
            reason: reason.to_owned(),
            retention,
            evidence_under_hold,
        };
        tombstone.validate()?;
        Ok(tombstone)
    }

    pub fn for_app(
        pair_id: RecordId,
        app_id: &str,
        grant_revision: &str,
        field_version: i64,
        approver_person_id: &str,
        reason: &str,
        revoked_at: i64,
        retention: CentralCopyRetention,
        evidence_under_hold: bool,
    ) -> Result<Self, BusinessError> {
        let tombstone = Self {
            pair_id,
            scope: RevocationScope::App {
                app_id: app_id.to_owned(),
            },
            grant_revision: grant_revision.to_owned(),
            field_version: Some(field_version),
            revoked_at,
            approver_person_id: approver_person_id.to_owned(),
            reason: reason.to_owned(),
            retention,
            evidence_under_hold,
        };
        tombstone.validate()?;
        Ok(tombstone)
    }

    pub fn for_field(
        policy: &FieldSharingPolicy,
        approver_person_id: &str,
        reason: &str,
        revoked_at: i64,
        retention: CentralCopyRetention,
        evidence_under_hold: bool,
    ) -> Result<Self, BusinessError> {
        let tombstone = Self {
            pair_id: policy.pair_id.clone(),
            scope: RevocationScope::Field { key: policy.key() },
            grant_revision: policy.grant_revision.clone(),
            field_version: Some(policy.version),
            revoked_at,
            approver_person_id: approver_person_id.to_owned(),
            reason: reason.to_owned(),
            retention,
            evidence_under_hold,
        };
        tombstone.validate()?;
        Ok(tombstone)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let scope_valid = match &self.scope {
            RevocationScope::Pair => self.field_version.is_none(),
            RevocationScope::App { app_id } => {
                valid_text(app_id) && self.field_version.is_some_and(|version| version > 0)
            }
            RevocationScope::Field { key } => {
                valid_text(&key.app_id)
                    && key.module_id.chars().count() <= 200
                    && !key.module_id.chars().any(char::is_control)
                    && valid_text(&key.record_type)
                    && valid_text(&key.field_id)
                    && self.field_version.is_some_and(|version| version > 0)
            }
        };
        if !scope_valid
            || !hex64(&self.grant_revision)
            || self.revoked_at <= 0
            || !valid_text(&self.approver_person_id)
            || !valid_text(&self.reason)
        {
            return Err(revocation_tombstone_invalid());
        }
        Ok(())
    }

    pub fn scope_matches(&self, candidate: &FieldSharingPolicy) -> bool {
        if self.pair_id != candidate.pair_id {
            return false;
        }
        match &self.scope {
            RevocationScope::Pair => true,
            RevocationScope::App { app_id } => *app_id == candidate.app_id,
            RevocationScope::Field { key } => *key == candidate.key(),
        }
    }

    pub fn blocks_replay(&self, candidate: &FieldSharingPolicy) -> bool {
        if let RevocationScope::Field { key } = &self.scope {
            if self.pair_id == candidate.pair_id
                && candidate.field_id == DEFAULT_FIELD_ID
                && *key != candidate.key()
                && key.app_id == candidate.app_id
                && key.module_id == candidate.module_id
                && key.record_type == candidate.record_type
            {
                return true;
            }
        }
        if !self.scope_matches(candidate) {
            return false;
        }
        match &self.scope {
            RevocationScope::Pair => true,
            _ => {
                candidate.version <= self.field_version.unwrap_or(0)
                    || candidate.effective_at <= self.revoked_at
            }
        }
    }

    pub fn blocks_replay_for_key(
        &self,
        candidate: &FieldSharingPolicy,
        requested_key: &FieldSharingKey,
    ) -> bool {
        if self.pair_id != candidate.pair_id {
            return false;
        }
        let scoped = match &self.scope {
            RevocationScope::Pair => true,
            RevocationScope::App { app_id } => *app_id == candidate.app_id,
            RevocationScope::Field { key } => {
                *key == *requested_key || *key == candidate.key()
            }
        };
        if !scoped {
            return false;
        }
        match &self.scope {
            RevocationScope::Pair => true,
            RevocationScope::Field { key }
                if *key == *requested_key && *key != candidate.key() =>
            {
                true
            }
            _ => {
                candidate.version <= self.field_version.unwrap_or(0)
                    || candidate.effective_at <= self.revoked_at
            }
        }
    }

    pub fn requires_central_copy_removal(&self) -> bool {
        self.retention == CentralCopyRetention::RevokeCentralCopy
    }

    pub fn allows_central_copy_removal(&self) -> bool {
        self.requires_central_copy_removal() && !self.evidence_under_hold
    }
}

pub fn validate_revocation_tombstones(
    tombstones: &[FieldRevocationTombstone],
) -> Result<(), BusinessError> {
    let mut seen = Vec::with_capacity(tombstones.len());
    for tombstone in tombstones {
        tombstone.validate()?;
        let marker = (
            tombstone.pair_id.clone(),
            tombstone.scope.clone(),
            tombstone.field_version,
        );
        if seen.contains(&marker) {
            return Err(revocation_tombstone_invalid());
        }
        seen.push(marker);
    }
    Ok(())
}

pub fn require_field_not_revoked(
    tombstones: &[FieldRevocationTombstone],
    candidate: &FieldSharingPolicy,
) -> Result<(), BusinessError> {
    validate_revocation_tombstones(tombstones)?;
    candidate.validate()?;
    if tombstones
        .iter()
        .any(|tombstone| tombstone.blocks_replay(candidate))
    {
        return Err(field_revoked());
    }
    Ok(())
}

pub fn require_field_not_revoked_for_key(
    tombstones: &[FieldRevocationTombstone],
    candidate: &FieldSharingPolicy,
    requested_key: &FieldSharingKey,
) -> Result<(), BusinessError> {
    validate_revocation_tombstones(tombstones)?;
    candidate.validate()?;
    if tombstones
        .iter()
        .any(|tombstone| tombstone.blocks_replay_for_key(candidate, requested_key))
    {
        return Err(field_revoked());
    }
    Ok(())
}

fn scope_specificity(scope: &RevocationScope) -> u8 {
    match scope {
        RevocationScope::Pair => 1,
        RevocationScope::App { .. } => 2,
        RevocationScope::Field { .. } => 3,
    }
}

pub fn central_copy_removal_allowed(
    tombstones: &[FieldRevocationTombstone],
    candidate: &FieldSharingPolicy,
) -> Result<bool, BusinessError> {
    validate_revocation_tombstones(tombstones)?;
    candidate.validate()?;
    let mut governing: Option<&FieldRevocationTombstone> = None;
    for tombstone in tombstones.iter().filter(|t| t.blocks_replay(candidate)) {
        match governing {
            None => governing = Some(tombstone),
            Some(current) => {
                let rank = scope_specificity(&tombstone.scope);
                let held = scope_specificity(&current.scope);
                if rank > held {
                    governing = Some(tombstone);
                } else if rank == held
                    && (tombstone.retention != current.retention
                        || tombstone.evidence_under_hold != current.evidence_under_hold)
                {
                    return Err(revocation_tombstone_invalid());
                }
            }
        }
    }
    Ok(governing.is_some_and(|tombstone| tombstone.allows_central_copy_removal()))
}

pub fn pending_tombstones_since(
    tombstones: &[FieldRevocationTombstone],
    since_at: i64,
) -> Result<Vec<FieldRevocationTombstone>, BusinessError> {
    validate_revocation_tombstones(tombstones)?;
    let mut pending: Vec<FieldRevocationTombstone> = tombstones
        .iter()
        .filter(|tombstone| tombstone.revoked_at > since_at)
        .cloned()
        .collect();
    pending.sort_by_key(|tombstone| (tombstone.revoked_at, tombstone.field_version.unwrap_or(0)));
    Ok(pending)
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DetachWorkKind {
    UnreconciledInventory,
    OpenPurchaseOrder,
    OpenSalesOrder,
    UnpaidInvoice,
    UnconfirmedTransaction,
}

impl DetachWorkKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UnreconciledInventory => "unreconciled_inventory",
            Self::OpenPurchaseOrder => "open_purchase_order",
            Self::OpenSalesOrder => "open_sales_order",
            Self::UnpaidInvoice => "unpaid_invoice",
            Self::UnconfirmedTransaction => "unconfirmed_transaction",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "unreconciled_inventory" => Some(Self::UnreconciledInventory),
            "open_purchase_order" => Some(Self::OpenPurchaseOrder),
            "open_sales_order" => Some(Self::OpenSalesOrder),
            "unpaid_invoice" => Some(Self::UnpaidInvoice),
            "unconfirmed_transaction" => Some(Self::UnconfirmedTransaction),
            _ => None,
        }
    }

    pub fn allows_carry_over(&self) -> bool {
        matches!(
            self,
            Self::OpenPurchaseOrder | Self::OpenSalesOrder | Self::UnpaidInvoice
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DetachWorkDisposition {
    Closed,
    Reconciled,
    CarriedOver,
}

impl DetachWorkDisposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Reconciled => "reconciled",
            Self::CarriedOver => "carried_over",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "closed" => Some(Self::Closed),
            "reconciled" => Some(Self::Reconciled),
            "carried_over" => Some(Self::CarriedOver),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachWorkItem {
    pub item_id: String,
    pub kind: DetachWorkKind,
    pub disposition: DetachWorkDisposition,
    pub owner_person_id: String,
    pub carried_amount: Option<i64>,
    pub branch_approver_person_id: Option<String>,
    pub centre_approver_person_id: Option<String>,
    pub closure_at: Option<i64>,
}

impl DetachWorkItem {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.item_id) || !valid_text(&self.owner_person_id) {
            return Err(detach_work_invalid());
        }
        match self.disposition {
            DetachWorkDisposition::Closed | DetachWorkDisposition::Reconciled => {
                if self.carried_amount.is_some()
                    || self.branch_approver_person_id.is_some()
                    || self.centre_approver_person_id.is_some()
                    || self.closure_at.is_some()
                {
                    return Err(detach_work_invalid());
                }
            }
            DetachWorkDisposition::CarriedOver => {
                let branch = self.branch_approver_person_id.as_deref().unwrap_or("");
                let centre = self.centre_approver_person_id.as_deref().unwrap_or("");
                if self.carried_amount.is_none_or(|amount| amount < 0)
                    || !valid_text(branch)
                    || !valid_text(centre)
                    || branch == centre
                    || branch == self.owner_person_id
                    || centre == self.owner_person_id
                    || self.closure_at.is_none_or(|closure| closure <= 0)
                {
                    return Err(detach_work_invalid());
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachApproval {
    pub branch_approver_person_id: String,
    pub branch_approver_user_id: UserId,
    pub centre_approver_person_id: String,
    pub centre_approver_user_id: UserId,
    pub grant_revision: String,
    pub manifest_ref: String,
    pub rollback_plan_ref: String,
    pub replacement_sign_in_approved: bool,
}

impl DetachApproval {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.branch_approver_person_id)
            || !valid_text(&self.centre_approver_person_id)
            || self.branch_approver_person_id == self.centre_approver_person_id
            || self.branch_approver_user_id == self.centre_approver_user_id
            || !hex64(&self.grant_revision)
            || !valid_text(&self.manifest_ref)
            || !valid_text(&self.rollback_plan_ref)
            || self.manifest_ref == self.rollback_plan_ref
            || !self.replacement_sign_in_approved
        {
            return Err(detach_approval_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachClearance {
    pub pair_id: RecordId,
    pub grant_revision: String,
    pub manifest_ref: String,
    pub rollback_plan_ref: String,
    pub closed_count: usize,
    pub reconciled_count: usize,
    pub carried_count: usize,
    pub decided_at: i64,
}

pub fn require_detach_ready(
    pair: &InstallationPair,
    work_items: &[DetachWorkItem],
    approval: &DetachApproval,
    now: i64,
) -> Result<DetachClearance, BusinessError> {
    if pair.state.is_terminal() {
        return Err(pair_terminal());
    }
    if !matches!(pair.state, PairState::Active | PairState::Suspended) {
        return Err(pair_state_invalid());
    }
    if pair.initiator_company_id != pair.company_id || pair.peer_company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    if now <= 0 || work_items.len() > 500 {
        return Err(detach_work_invalid());
    }
    approval.validate()?;
    if approval.grant_revision != pair.grant_revision {
        return Err(detach_revision_stale());
    }
    if approval.branch_approver_person_id == pair.initiator_person_id
        || approval.centre_approver_person_id == pair.initiator_person_id
        || approval.branch_approver_user_id == pair.initiator_user_id
        || approval.centre_approver_user_id == pair.initiator_user_id
    {
        return Err(detach_self_approval_forbidden());
    }
    let mut seen: Vec<&str> = Vec::with_capacity(work_items.len());
    let mut closed_count = 0usize;
    let mut reconciled_count = 0usize;
    let mut carried_count = 0usize;
    for item in work_items {
        item.validate()?;
        if seen.contains(&item.item_id.as_str()) {
            return Err(detach_work_invalid());
        }
        seen.push(item.item_id.as_str());
        if item.disposition == DetachWorkDisposition::CarriedOver
            && (item.closure_at.is_none_or(|closure| closure <= now)
                || item.branch_approver_person_id.as_deref()
                    != Some(approval.branch_approver_person_id.as_str())
                || item.centre_approver_person_id.as_deref()
                    != Some(approval.centre_approver_person_id.as_str()))
        {
            return Err(detach_work_invalid());
        }
        match item.kind {
            DetachWorkKind::UnreconciledInventory => {
                if item.disposition != DetachWorkDisposition::Reconciled {
                    return Err(detach_work_unresolved());
                }
            }
            DetachWorkKind::UnconfirmedTransaction => {
                if item.disposition == DetachWorkDisposition::CarriedOver {
                    return Err(detach_work_unresolved());
                }
            }
            _ => {
                if item.disposition == DetachWorkDisposition::CarriedOver
                    && !item.kind.allows_carry_over()
                {
                    return Err(detach_work_unresolved());
                }
            }
        }
        match item.disposition {
            DetachWorkDisposition::Closed => closed_count += 1,
            DetachWorkDisposition::Reconciled => reconciled_count += 1,
            DetachWorkDisposition::CarriedOver => carried_count += 1,
        }
    }
    Ok(DetachClearance {
        pair_id: pair.id.clone(),
        grant_revision: pair.grant_revision.clone(),
        manifest_ref: approval.manifest_ref.clone(),
        rollback_plan_ref: approval.rollback_plan_ref.clone(),
        closed_count,
        reconciled_count,
        carried_count,
        decided_at: now,
    })
}

pub fn detach_work_invalid() -> BusinessError {
    BusinessError::invalid(
        "DETACH_WORK_INVALID",
        "Review the open work recorded for detachment and try again.",
    )
}

pub fn detach_work_unresolved() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DETACH_WORK_UNRESOLVED",
        "Open work must be closed, reconciled, or approved for carry-over by both sides before detachment.",
    )
}

pub fn detach_approval_invalid() -> BusinessError {
    BusinessError::invalid(
        "DETACH_APPROVAL_INVALID",
        "Review the detachment approval and try again.",
    )
}

pub fn detach_revision_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DETACH_APPROVAL_STALE",
        "This detachment approval is not at the current grant revision.",
    )
}

pub fn detach_self_approval_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DETACH_SELF_APPROVAL_FORBIDDEN",
        "Approvers from both sides, different from the proposer, must approve this detachment.",
    )
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FieldClass {
    Normal,
    Core,
    Private,
}

impl FieldClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Core => "core",
            Self::Private => "private",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(Self::Normal),
            "core" => Some(Self::Core),
            "private" => Some(Self::Private),
            _ => None,
        }
    }

    pub fn is_publishable(&self) -> bool {
        matches!(self, Self::Normal)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotFreshness {
    pub source_installation_id: InstallationId,
    pub version: i64,
    pub captured_at: i64,
    pub fresh_until: i64,
    pub digest: String,
}

impl SnapshotFreshness {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.version <= 0
            || self.captured_at <= 0
            || self.fresh_until <= self.captured_at
            || !hex64(&self.digest)
        {
            return Err(snapshot_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FreshnessDecision {
    Accept,
    AcceptDuplicate,
}

pub fn assess_freshness(
    pair: &InstallationPair,
    current: Option<&SnapshotFreshness>,
    incoming: &SnapshotFreshness,
    now: i64,
) -> Result<FreshnessDecision, BusinessError> {
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    incoming.validate()?;
    if incoming.source_installation_id != pair.initiator_installation_id
        && incoming.source_installation_id != pair.peer_installation_id
    {
        return Err(snapshot_source_mismatch());
    }
    if now >= incoming.fresh_until {
        return Err(snapshot_stale());
    }
    if incoming.captured_at > now {
        return Err(snapshot_invalid());
    }
    let Some(current) = current else {
        return Ok(FreshnessDecision::Accept);
    };
    current.validate()?;
    if current.source_installation_id != incoming.source_installation_id {
        return Err(snapshot_source_mismatch());
    }
    if incoming.version < current.version || incoming.captured_at < current.captured_at {
        return Err(snapshot_regressed());
    }
    if incoming.version == current.version {
        if incoming.digest == current.digest
            && incoming.captured_at == current.captured_at
            && incoming.fresh_until == current.fresh_until
        {
            return Ok(FreshnessDecision::AcceptDuplicate);
        }
        return Err(snapshot_conflict());
    }
    Ok(FreshnessDecision::Accept)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldPublication {
    pub key: FieldSharingKey,
    pub kind: FieldClass,
}

impl FieldPublication {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.key.app_id)
            || self.key.module_id.chars().count() > 200
            || self.key.module_id.chars().any(char::is_control)
            || !valid_text(&self.key.record_type)
            || !valid_text(&self.key.field_id)
        {
            return Err(field_publication_invalid());
        }
        Ok(())
    }

    pub fn register(
        &self,
        registration: FieldRegistration,
    ) -> Result<FieldSharingPolicy, BusinessError> {
        let policy = FieldSharingPolicy {
            pair_id: registration.pair_id,
            app_id: self.key.app_id.clone(),
            module_id: self.key.module_id.clone(),
            record_type: self.key.record_type.clone(),
            field_id: self.key.field_id.clone(),
            sharing: registration.sharing,
            purpose: registration.purpose,
            approver_person_id: registration.approver_person_id,
            effective_at: registration.effective_at,
            grant_revision: registration.grant_revision,
            version: registration.version,
            field_class: Some(self.kind),
            fresh_until: registration.fresh_until,
        };
        policy.validate()?;
        Ok(policy)
    }
}

#[derive(Clone, Debug)]
pub struct FieldRegistration {
    pub pair_id: RecordId,
    pub sharing: SharingDisposition,
    pub purpose: String,
    pub approver_person_id: String,
    pub effective_at: i64,
    pub grant_revision: String,
    pub version: i64,
    pub fresh_until: Option<i64>,
}

pub fn validate_field_publications(publications: &[FieldPublication]) -> Result<(), BusinessError> {
    let mut seen = Vec::with_capacity(publications.len());
    for publication in publications {
        publication.validate()?;
        if seen.contains(&publication.key) {
            return Err(field_publication_invalid());
        }
        seen.push(publication.key.clone());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedField {
    pub key: FieldSharingKey,
    pub sharing: SharingDisposition,
    pub purpose: String,
    pub kind: FieldClass,
    pub effective_at: i64,
}

impl PublishedField {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.key.app_id)
            || self.key.module_id.chars().count() > 200
            || self.key.module_id.chars().any(char::is_control)
            || !valid_text(&self.key.record_type)
            || !valid_text(&self.key.field_id)
            || !valid_text(&self.purpose)
            || self.effective_at <= 0
            || !self.kind.is_publishable()
            || self.sharing == SharingDisposition::NotShareable
        {
            return Err(field_publication_invalid());
        }
        Ok(())
    }

    fn is_forbidden(&self) -> bool {
        !self.kind.is_publishable() || self.sharing == SharingDisposition::NotShareable
    }

    fn validate_registry_entry(&self) -> Result<(), BusinessError> {
        if self.is_forbidden() {
            if !valid_text(&self.key.app_id)
                || self.key.module_id.chars().count() > 200
                || self.key.module_id.chars().any(char::is_control)
                || !valid_text(&self.key.record_type)
                || !valid_text(&self.key.field_id)
                || self.effective_at <= 0
            {
                return Err(field_publication_invalid());
            }
            return Ok(());
        }
        self.validate()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicationRegistry {
    pub pair_id: RecordId,
    pub company_id: CompanyId,
    pub source_installation_id: InstallationId,
    pub target_installation_id: InstallationId,
    pub grant_revision: String,
    pub freshness: SnapshotFreshness,
    pub fields: Vec<PublishedField>,
}

impl PublicationRegistry {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !hex64(&self.grant_revision)
            || self.source_installation_id == self.target_installation_id
        {
            return Err(field_publication_invalid());
        }
        self.freshness.validate()?;
        if self.freshness.source_installation_id != self.source_installation_id {
            return Err(publication_binding_invalid());
        }
        let mut seen = Vec::with_capacity(self.fields.len());
        for field in &self.fields {
            field.validate_registry_entry()?;
            if seen.contains(&field.key) {
                return Err(field_publication_invalid());
            }
            seen.push(field.key.clone());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedField<V> {
    pub key: FieldSharingKey,
    pub value: V,
    pub masked: bool,
}

pub fn project_publication<V: Clone>(
    pair: &InstallationPair,
    registry: &PublicationRegistry,
    purpose: &str,
    now: i64,
    fields: &[(FieldSharingKey, V)],
) -> Result<Vec<ProjectedField<V>>, BusinessError> {
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    if pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
        || registry.company_id != pair.company_id
    {
        return Err(cross_company_forbidden());
    }
    let forward = registry.source_installation_id == pair.initiator_installation_id
        && registry.target_installation_id == pair.peer_installation_id;
    let reverse = registry.source_installation_id == pair.peer_installation_id
        && registry.target_installation_id == pair.initiator_installation_id;
    if registry.pair_id != pair.id || !(forward || reverse) {
        return Err(publication_binding_invalid());
    }
    if registry.grant_revision != pair.grant_revision {
        return Err(field_policy_stale());
    }
    registry.freshness.validate()?;
    if registry.freshness.source_installation_id != registry.source_installation_id {
        return Err(publication_binding_invalid());
    }
    if now >= registry.freshness.fresh_until {
        return Err(snapshot_stale());
    }
    if registry.freshness.captured_at > now {
        return Err(snapshot_invalid());
    }
    let mut projected = Vec::new();
    for (key, value) in fields {
        let mut matched: Option<&PublishedField> = None;
        let mut fallback: Option<&PublishedField> = None;
        let mut ambiguous = false;
        let mut fallback_ambiguous = false;
        for entry in &registry.fields {
            if entry.key == *key {
                if matched.is_some() {
                    ambiguous = true;
                }
                matched = Some(entry);
            } else if entry.key.field_id == DEFAULT_FIELD_ID
                && entry.key.app_id == key.app_id
                && entry.key.module_id == key.module_id
                && entry.key.record_type == key.record_type
            {
                if fallback.is_some() {
                    fallback_ambiguous = true;
                }
                fallback = Some(entry);
            }
        }
        if ambiguous || (matched.is_none() && fallback_ambiguous) {
            continue;
        }
        let Some(entry) = matched.or(fallback) else {
            continue;
        };
        if entry.is_forbidden()
            || entry.validate().is_err()
            || entry.purpose != purpose
            || entry.effective_at > now
        {
            continue;
        }
        projected.push(ProjectedField {
            key: key.clone(),
            value: value.clone(),
            masked: entry.sharing == SharingDisposition::ShareableMasked,
        });
    }
    Ok(projected)
}

fn valid_text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn hex64(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn pair_request_invalid() -> BusinessError {
    BusinessError::invalid(
        "INSTALLATION_PAIR_REQUEST_INVALID",
        "Review the installation pairing request and try again.",
    )
}

pub fn cross_company_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CROSS_COMPANY_PAIRING_FORBIDDEN",
        "Installation pairing is only available between installations of the same company.",
    )
}

pub fn fingerprint_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INSTALLATION_FINGERPRINT_MISMATCH",
        "The confirmed installation fingerprint does not match the proposed fingerprint.",
    )
}

pub fn self_approval_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INSTALLATION_PAIR_SELF_APPROVAL_FORBIDDEN",
        "A different person must approve this installation pair.",
    )
}

pub fn grant_revision_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_GRANT_REVISION_MISMATCH",
        "Both installations must record the same grant revision before activation.",
    )
}

pub fn pair_revision_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_REVISION_STALE",
        "This installation pair changed. Reload before retrying.",
    )
}

pub fn pair_state_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_STATE_INVALID",
        "This installation pair cannot make that change from its current state.",
    )
}

pub fn pair_proposal_expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_PROPOSAL_EXPIRED",
        "This installation pair proposal expired. Propose a new pair.",
    )
}

pub fn pair_expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_EXPIRED",
        "This installation pair expired. Reconnect and request a new agreement.",
    )
}

pub fn pair_not_active() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_NOT_ACTIVE",
        "This installation pair is not active.",
    )
}

pub fn pair_suspended() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_SUSPENDED",
        "This installation pair is suspended.",
    )
}

pub fn pair_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_REVOKED",
        "This installation pair was revoked. A new agreement and handshake are required.",
    )
}

pub fn pair_detached() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_DETACHED",
        "This installation pair is permanently detached. A new agreement and handshake are required.",
    )
}

pub fn pair_terminal() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_TERMINAL",
        "This installation pair is closed and cannot change.",
    )
}

pub fn field_not_registered() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_NOT_REGISTERED",
        "This field is not registered for sharing on this pair.",
    )
}

pub fn field_not_shareable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_NOT_SHAREABLE",
        "This field is not shareable on this pair.",
    )
}

pub fn field_purpose_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_PURPOSE_DENIED",
        "This field may only be shared for its registered purpose.",
    )
}

pub fn field_policy_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_STALE",
        "This field sharing policy is not at the current grant revision.",
    )
}

pub fn field_policy_not_effective() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_NOT_EFFECTIVE",
        "This field sharing policy is not yet effective.",
    )
}

pub fn field_policy_ambiguous() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_AMBIGUOUS",
        "More than one field sharing policy matches this field.",
    )
}

pub fn field_policy_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SHARING_POLICY_INVALID",
        "Review the field sharing policy and try again.",
    )
}

pub fn field_disposition_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_DISPOSITION_INVALID",
        "Review the field disposition and try again.",
    )
}

pub fn field_policy_expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_EXPIRED",
        "This field permission expired. Reconnect to request fresh permission.",
    )
}

pub fn field_locked() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_LOCKED",
        "This field is locked and rejects every write.",
    )
}

pub fn field_value_out_of_range() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_VALUE_OUT_OF_RANGE",
        "This value is outside the most recent fresh permission range for this field.",
    )
}

pub fn field_read_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_READ_DENIED",
        "This field may not be read under its current permission.",
    )
}

pub fn field_write_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_WRITE_DENIED",
        "This field may not be written under its current permission.",
    )
}

pub fn field_export_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_EXPORT_DENIED",
        "This field may not be exported under its current permission.",
    )
}

pub fn field_publication_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_PUBLICATION_INVALID",
        "Review the field publication registry and try again.",
    )
}

pub fn publication_binding_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_PUBLICATION_BINDING_INVALID",
        "This field publication is not bound to the installation pair.",
    )
}

pub fn snapshot_invalid() -> BusinessError {
    BusinessError::invalid(
        "SNAPSHOT_FRESHNESS_INVALID",
        "Review the snapshot freshness value and try again.",
    )
}

pub fn snapshot_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SNAPSHOT_STALE",
        "This snapshot is no longer fresh. Request a newer snapshot.",
    )
}

pub fn snapshot_regressed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SNAPSHOT_REGRESSED",
        "This snapshot regresses behind the current snapshot.",
    )
}

pub fn snapshot_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SNAPSHOT_CONFLICT",
        "This snapshot version already exists with different content.",
    )
}

pub fn snapshot_source_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SNAPSHOT_SOURCE_MISMATCH",
        "This snapshot did not come from the paired installation.",
    )
}

pub fn field_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_REVOKED",
        "This field sharing permission was revoked. A successor grant at a higher field version is required.",
    )
}

pub fn revocation_tombstone_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_REVOCATION_INVALID",
        "Review the field revocation record and try again.",
    )
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum PairDirection {
    Send,
    ReceiveReport,
    Transact,
}

impl PairDirection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::ReceiveReport => "receive_report",
            Self::Transact => "transact",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "send" => Some(Self::Send),
            "receive_report" => Some(Self::ReceiveReport),
            "transact" => Some(Self::Transact),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PairAppGrantState {
    Active,
    Revoked,
}

impl PairAppGrantState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Revoked => "revoked",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "revoked" => Some(Self::Revoked),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PairAppGrant {
    pub pair_id: RecordId,
    pub package_id: String,
    pub directions: Vec<PairDirection>,
    pub permission_ids: Vec<String>,
    pub grant_revision: String,
    pub state: PairAppGrantState,
    pub version: i64,
}

impl PairAppGrant {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let mut directions = BTreeSet::new();
        let mut permissions = BTreeSet::new();
        if !valid_text(&self.package_id)
            || self.directions.is_empty()
            || !hex64(&self.grant_revision)
            || self.version <= 0
            || self.directions.iter().any(|d| !directions.insert(*d))
            || self
                .permission_ids
                .iter()
                .any(|id| !valid_text(id) || !permissions.insert(id.as_str()))
        {
            return Err(app_grant_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum AppGrantChange {
    Upsert {
        package_id: String,
        directions: Vec<PairDirection>,
        permission_ids: Vec<String>,
        expected_version: i64,
    },
    Revoke {
        package_id: String,
        expected_version: i64,
    },
}

impl AppGrantChange {
    pub fn package_id(&self) -> &str {
        match self {
            Self::Upsert { package_id, .. } | Self::Revoke { package_id, .. } => package_id,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Upsert {
                expected_version, ..
            }
            | Self::Revoke {
                expected_version, ..
            } => *expected_version,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AppGrantBatch {
    pub pair_id: RecordId,
    pub expected_revision: String,
    pub changes: Vec<AppGrantChange>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppGrantBatchOutcome {
    pub revision: String,
    pub grants: Vec<PairAppGrant>,
}

pub fn validate_permission_refs(
    catalog: &PermissionCatalog,
    permission_ids: &[String],
) -> Result<(), BusinessError> {
    for id in permission_ids {
        if !valid_text(id) {
            return Err(app_grant_invalid());
        }
        match catalog.definition(id) {
            Some(definition) if definition.availability == PermissionAvailability::Live => {}
            _ => return Err(app_permission_unknown()),
        }
    }
    Ok(())
}

pub fn validate_app_grant_batch(batch: &AppGrantBatch) -> Result<(), BusinessError> {
    if !hex64(&batch.expected_revision)
        || !(16..=128).contains(&batch.idempotency_key.len())
        || !batch
            .idempotency_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        || batch.changes.is_empty()
        || batch.changes.len() > 100
    {
        return Err(app_grant_invalid());
    }
    let mut seen = BTreeSet::new();
    for change in &batch.changes {
        if !valid_text(change.package_id())
            || change.expected_version() < 0
            || !seen.insert(change.package_id())
        {
            return Err(app_grant_invalid());
        }
        if let AppGrantChange::Upsert {
            directions,
            permission_ids,
            ..
        } = change
        {
            if directions.is_empty() || permission_ids.iter().any(|id| !valid_text(id)) {
                return Err(app_grant_invalid());
            }
        }
    }
    Ok(())
}

pub fn app_grant_batch_digest(batch: &AppGrantBatch) -> Result<String, BusinessError> {
    #[derive(Serialize)]
    struct Digest<'a> {
        pair_id: &'a str,
        expected_revision: &'a str,
        changes: &'a [AppGrantChange],
    }
    digest(&Digest {
        pair_id: batch.pair_id.as_str(),
        expected_revision: &batch.expected_revision,
        changes: &batch.changes,
    })
}

fn digest(value: &impl Serialize) -> Result<String, BusinessError> {
    Ok(hex::encode(Sha256::digest(
        serde_json::to_vec(value).map_err(|_| app_grant_invalid())?,
    )))
}

pub fn pair_app_grant_revision(
    pair_id: &RecordId,
    grants: &[PairAppGrant],
) -> Result<String, BusinessError> {
    #[derive(Serialize)]
    struct Grant<'a> {
        package_id: &'a str,
        directions: Vec<&'static str>,
        permission_ids: Vec<&'a str>,
        state: &'static str,
        version: i64,
    }
    #[derive(Serialize)]
    struct Revision<'a> {
        pair_id: &'a str,
        grants: Vec<Grant<'a>>,
    }
    let mut scoped: Vec<&PairAppGrant> = grants
        .iter()
        .filter(|grant| grant.pair_id == *pair_id)
        .collect();
    scoped.sort_by(|a, b| a.package_id.cmp(&b.package_id));
    let mut projected = Vec::with_capacity(scoped.len());
    for grant in scoped {
        let mut directions = grant.directions.clone();
        directions.sort();
        directions.dedup();
        let mut permission_ids: Vec<&str> =
            grant.permission_ids.iter().map(String::as_str).collect();
        permission_ids.sort_unstable();
        permission_ids.dedup();
        projected.push(Grant {
            package_id: &grant.package_id,
            directions: directions.iter().map(|d| d.as_str()).collect(),
            permission_ids,
            state: grant.state.as_str(),
            version: grant.version,
        });
    }
    digest(&Revision {
        pair_id: pair_id.as_str(),
        grants: projected,
    })
}

pub fn admits(
    pair: &InstallationPair,
    grants: &[PairAppGrant],
    package_id: &str,
    direction: PairDirection,
    now: i64,
) -> Result<(), BusinessError> {
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    if pair.initiator_company_id != pair.company_id || pair.peer_company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    let mut matched: Option<&PairAppGrant> = None;
    for grant in grants {
        if grant.pair_id == pair.id && grant.package_id == package_id {
            if matched.is_some() {
                return Err(app_grant_ambiguous());
            }
            matched = Some(grant);
        }
    }
    let grant = matched.ok_or_else(app_grant_not_found)?;
    if grant.state == PairAppGrantState::Revoked {
        return Err(app_grant_revoked());
    }
    if !grant.directions.contains(&direction) {
        return Err(app_grant_direction_denied());
    }
    let defined = pair_app_permission_ids(package_id).ok_or_else(app_permission_unknown)?;
    if grant
        .permission_ids
        .iter()
        .any(|id| !defined.iter().any(|known| *known == id.as_str()))
    {
        return Err(app_permission_unknown());
    }
    Ok(())
}

pub fn apply_app_grant_batch(
    pair: &InstallationPair,
    current: &[PairAppGrant],
    batch: &AppGrantBatch,
    catalog: &PermissionCatalog,
    now: i64,
) -> Result<AppGrantBatchOutcome, BusinessError> {
    validate_app_grant_batch(batch)?;
    if batch.pair_id != pair.id {
        return Err(app_grant_invalid());
    }
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    if pair.initiator_company_id != pair.company_id || pair.peer_company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    let mut after: Vec<PairAppGrant> = Vec::new();
    for grant in current.iter().filter(|grant| grant.pair_id == pair.id) {
        if after
            .iter()
            .any(|row: &PairAppGrant| row.package_id == grant.package_id)
        {
            return Err(app_grant_ambiguous());
        }
        after.push(grant.clone());
    }
    if pair_app_grant_revision(&pair.id, current)? != batch.expected_revision {
        return Err(app_grant_revision_stale());
    }
    for change in &batch.changes {
        if let AppGrantChange::Upsert {
            package_id,
            permission_ids,
            ..
        } = change
        {
            validate_pair_app_permissions(catalog, package_id, permission_ids)?;
        }
    }
    let mut changed: Vec<String> = Vec::new();
    for change in &batch.changes {
        let existing = after
            .iter()
            .position(|grant| grant.package_id == change.package_id());
        let current_version = existing.map_or(0, |index| after[index].version);
        if change.expected_version() != current_version {
            return Err(app_grant_version_stale());
        }
        match change {
            AppGrantChange::Upsert {
                package_id,
                directions,
                permission_ids,
                ..
            } => {
                let mut directions = directions.clone();
                directions.sort();
                directions.dedup();
                let mut permission_ids = permission_ids.clone();
                permission_ids.sort();
                permission_ids.dedup();
                let row = PairAppGrant {
                    pair_id: pair.id.clone(),
                    package_id: package_id.clone(),
                    directions,
                    permission_ids,
                    grant_revision: "0".repeat(64),
                    state: PairAppGrantState::Active,
                    version: current_version + 1,
                };
                match existing {
                    Some(index) => after[index] = row,
                    None => after.push(row),
                }
                changed.push(package_id.clone());
            }
            AppGrantChange::Revoke { package_id, .. } => {
                let Some(index) = existing else {
                    return Err(app_grant_not_found());
                };
                if after[index].state == PairAppGrantState::Revoked {
                    return Err(app_grant_revoked());
                }
                after[index].state = PairAppGrantState::Revoked;
                after[index].version += 1;
                after[index].grant_revision = "0".repeat(64);
                changed.push(package_id.clone());
            }
        }
    }
    after.sort_by(|a, b| a.package_id.cmp(&b.package_id));
    let revision = pair_app_grant_revision(&pair.id, &after)?;
    for grant in &mut after {
        if changed.contains(&grant.package_id) {
            grant.grant_revision = revision.clone();
        }
        grant.validate()?;
    }
    Ok(AppGrantBatchOutcome {
        revision,
        grants: after,
    })
}

pub const PAIR_MANAGE_PERMISSION: &str = "pair.manage";
pub const PAIR_APP_GRANT_MANAGE_PERMISSION: &str = "pair.app_grant.manage";
pub const PAIR_FIELD_SHARING_MANAGE_PERMISSION: &str = "pair.field_sharing.manage";

pub fn pair_management_permission_ids() -> [&'static str; 3] {
    [
        PAIR_MANAGE_PERMISSION,
        PAIR_APP_GRANT_MANAGE_PERMISSION,
        PAIR_FIELD_SHARING_MANAGE_PERMISSION,
    ]
}

pub fn installation_public_key(seed: &[u8; 32]) -> Option<[u8; 32]> {
    use ring::signature::KeyPair;
    let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed).ok()?;
    let bytes = key_pair.public_key().as_ref();
    let mut public_key = [0u8; 32];
    public_key.copy_from_slice(bytes);
    Some(public_key)
}

pub fn installation_fingerprint(public_key: &[u8; 32]) -> String {
    Sha256::digest(public_key)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn sign_installation_payload(seed: &[u8; 32], payload: &[u8]) -> Option<Vec<u8>> {
    let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed).ok()?;
    Some(key_pair.sign(payload).as_ref().to_vec())
}

pub fn verify_installation_signature(
    public_key: &[u8; 32],
    payload: &[u8],
    signature: &[u8],
) -> bool {
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
        .verify(payload, signature)
        .is_ok()
}

pub fn require_pair_manage(context: &AuthorizedWorkContext) -> Result<(), BusinessError> {
    context.require_permission(PAIR_MANAGE_PERMISSION)
}

pub fn offline_grant_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "OFFLINE_GRANT_REQUIRED",
        "Your user needs an approved offline grant before queueing for this pair.",
    )
}

pub fn require_offline_grant(
    pair: &InstallationPair,
    grant: Option<&WorkflowOfflineGrant>,
    context: &AuthorizedWorkContext,
    now: i64,
) -> Result<(), BusinessError> {
    let grant = grant.ok_or_else(offline_grant_required)?;
    pair.require_active()?;
    require_pair_unexpired(pair, now)?;
    if grant.holding_id != pair.holding_id {
        return Err(offline_grant_required());
    }
    if grant.company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    grant.require_fresh(context, now)
}

pub fn pair_app_permission_ids(package_id: &str) -> Option<&'static [&'static str]> {
    match package_id {
        "crm" => Some(&["module.crm.read"]),
        "pms" => Some(&["pms.cashier"]),
        "pos" => Some(&["pos.sell"]),
        _ => None,
    }
}

pub fn validate_pair_app_permissions(
    catalog: &PermissionCatalog,
    package_id: &str,
    permission_ids: &[String],
) -> Result<(), BusinessError> {
    let defined = pair_app_permission_ids(package_id).ok_or_else(app_permission_unknown)?;
    validate_permission_refs(catalog, permission_ids)?;
    if permission_ids
        .iter()
        .any(|id| !defined.iter().any(|known| *known == id.as_str()))
    {
        return Err(app_permission_unknown());
    }
    Ok(())
}

pub fn app_grant_invalid() -> BusinessError {
    BusinessError::invalid(
        "PAIR_APP_GRANT_INVALID",
        "Review the pair app grant and try again.",
    )
}

pub fn app_permission_unknown() -> BusinessError {
    BusinessError::invalid(
        "PAIR_APP_PERMISSION_UNKNOWN",
        "This pair app grant references a permission that is not live in the current catalog.",
    )
}

pub fn app_grant_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAIR_APP_GRANT_NOT_FOUND",
        "No app grant on this pair covers this app.",
    )
}

pub fn app_grant_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_APP_GRANT_REVOKED",
        "This app grant on the pair was revoked.",
    )
}

pub fn app_grant_direction_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_APP_DIRECTION_DENIED",
        "This pair app grant does not allow that direction.",
    )
}

pub fn app_grant_revision_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_APP_GRANT_REVISION_STALE",
        "These pair app grants changed. Reload before retrying.",
    )
}

pub fn app_grant_version_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_APP_GRANT_VERSION_STALE",
        "This pair app grant changed. Reload before retrying.",
    )
}

pub fn app_grant_ambiguous() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_APP_GRANT_AMBIGUOUS",
        "More than one pair app grant matches this app.",
    )
}

pub fn app_grant_idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_APP_GRANT_IDEMPOTENCY_CONFLICT",
        "This idempotency key was already used with a different pair app grant change.",
    )
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommandStatus {
    NotYetSent,
    AwaitingOutcome,
    Denied,
    Partial,
    Confirmed,
    Conflicted,
}

impl CommandStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotYetSent => "not_yet_sent",
            Self::AwaitingOutcome => "awaiting_outcome",
            Self::Denied => "denied",
            Self::Partial => "partial",
            Self::Confirmed => "confirmed",
            Self::Conflicted => "conflicted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "not_yet_sent" => Some(Self::NotYetSent),
            "awaiting_outcome" => Some(Self::AwaitingOutcome),
            "denied" => Some(Self::Denied),
            "partial" => Some(Self::Partial),
            "confirmed" => Some(Self::Confirmed),
            "conflicted" => Some(Self::Conflicted),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ReceiptOutcome {
    Confirmed,
    Denied,
    Partial,
    Conflicted,
}

impl ReceiptOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Denied => "denied",
            Self::Partial => "partial",
            Self::Conflicted => "conflicted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "confirmed" => Some(Self::Confirmed),
            "denied" => Some(Self::Denied),
            "partial" => Some(Self::Partial),
            "conflicted" => Some(Self::Conflicted),
            _ => None,
        }
    }

    pub fn status(&self) -> CommandStatus {
        match self {
            Self::Confirmed => CommandStatus::Confirmed,
            Self::Denied => CommandStatus::Denied,
            Self::Partial => CommandStatus::Partial,
            Self::Conflicted => CommandStatus::Conflicted,
        }
    }
}

fn valid_field_key(key: &FieldSharingKey) -> bool {
    valid_text(&key.app_id)
        && key.module_id.chars().count() <= 200
        && !key.module_id.chars().any(char::is_control)
        && valid_text(&key.record_type)
        && valid_text(&key.field_id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandTarget {
    pub property_id: String,
    pub account_id: String,
    pub stay_id: String,
}

impl CommandTarget {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_text(&self.property_id)
            && valid_text(&self.account_id)
            && valid_text(&self.stay_id)
        {
            Ok(())
        } else {
            Err(transport_invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandInput {
    pub command_id: String,
    pub pair_id: RecordId,
    pub package_id: String,
    pub kind: String,
    pub purpose: String,
    pub fields: Vec<(FieldSharingKey, i64)>,
    pub target: Option<CommandTarget>,
}

impl CommandInput {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.command_id)
            || !valid_text(&self.package_id)
            || !valid_text(&self.kind)
            || !valid_text(&self.purpose)
            || self.fields.is_empty()
            || self.fields.len() > 100
            || self
                .target
                .as_ref()
                .map(|target| target.validate().is_err())
                .unwrap_or(false)
            || self.fields.iter().any(|(key, _)| !valid_field_key(key))
        {
            return Err(transport_invalid());
        }
        let mut seen = Vec::with_capacity(self.fields.len());
        for (key, _) in &self.fields {
            if seen.contains(key) {
                return Err(transport_invalid());
            }
            seen.push(key.clone());
        }
        Ok(())
    }
}

fn valid_command_fields(fields: &[ProjectedField<i64>]) -> bool {
    !fields.is_empty()
        && fields.len() <= 100
        && fields.iter().all(|field| valid_field_key(&field.key))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEnvelope {
    pub command_id: String,
    pub pair_id: RecordId,
    pub company_id: CompanyId,
    pub package_id: String,
    pub kind: String,
    pub purpose: String,
    pub payload_hash: String,
    pub grant_revision: String,
    pub prepared_at: i64,
    pub fields: Vec<ProjectedField<i64>>,
    pub target: Option<CommandTarget>,
}

impl CommandEnvelope {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.command_id)
            || !valid_text(&self.package_id)
            || !valid_text(&self.kind)
            || !valid_text(&self.purpose)
            || !hex64(&self.payload_hash)
            || !hex64(&self.grant_revision)
            || self.prepared_at <= 0
            || self
                .target
                .as_ref()
                .map(|target| target.validate().is_err())
                .unwrap_or(false)
            || !valid_command_fields(&self.fields)
        {
            return Err(transport_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandIntent {
    pub command_id: String,
    pub pair_id: RecordId,
    pub company_id: CompanyId,
    pub package_id: String,
    pub kind: String,
    pub purpose: String,
    pub payload_hash: String,
    pub grant_revision: String,
    pub prepared_at: i64,
    pub sent_at: Option<i64>,
    pub fields: Vec<ProjectedField<i64>>,
    pub target: Option<CommandTarget>,
}

impl CommandIntent {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.command_id)
            || !valid_text(&self.package_id)
            || !valid_text(&self.kind)
            || !valid_text(&self.purpose)
            || !hex64(&self.payload_hash)
            || !hex64(&self.grant_revision)
            || self.prepared_at <= 0
            || self.sent_at.is_some_and(|sent| sent <= 0)
            || self
                .target
                .as_ref()
                .map(|target| target.validate().is_err())
                .unwrap_or(false)
            || !valid_command_fields(&self.fields)
        {
            return Err(transport_invalid());
        }
        Ok(())
    }

    pub fn envelope(&self) -> CommandEnvelope {
        CommandEnvelope {
            command_id: self.command_id.clone(),
            pair_id: self.pair_id.clone(),
            company_id: self.company_id.clone(),
            package_id: self.package_id.clone(),
            kind: self.kind.clone(),
            purpose: self.purpose.clone(),
            payload_hash: self.payload_hash.clone(),
            grant_revision: self.grant_revision.clone(),
            prepared_at: self.prepared_at,
            fields: self.fields.clone(),
            target: self.target.clone(),
        }
    }

    pub fn status_without_receipt(&self) -> CommandStatus {
        if self.sent_at.is_none() {
            CommandStatus::NotYetSent
        } else {
            CommandStatus::AwaitingOutcome
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandCallerBinding {
    pub command_id: String,
    pub pair_id: RecordId,
    pub company_id: CompanyId,
    pub holding_id: HoldingId,
    pub branch_id: RecordId,
    pub user_id: UserId,
    pub submitted_at: i64,
}

impl CommandCallerBinding {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.command_id) || self.submitted_at <= 0 {
            return Err(transport_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandReceipt {
    pub command_id: String,
    pub pair_id: RecordId,
    pub package_id: String,
    pub kind: String,
    pub payload_hash: String,
    pub outcome: ReceiptOutcome,
    pub reason: Option<String>,
    pub recorded_at: i64,
    pub checked_at: i64,
}

impl CommandReceipt {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.command_id)
            || !valid_text(&self.package_id)
            || !valid_text(&self.kind)
            || !hex64(&self.payload_hash)
            || self.recorded_at <= 0
            || self.checked_at < self.recorded_at
            || self
                .reason
                .as_deref()
                .is_some_and(|reason| !valid_text(reason))
        {
            return Err(transport_invalid());
        }
        Ok(())
    }

    pub fn status(&self) -> CommandStatus {
        self.outcome.status()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportReply {
    Receipt(CommandReceipt),
    Unknown,
}

pub fn command_payload_hash(
    pair_id: &RecordId,
    package_id: &str,
    kind: &str,
    purpose: &str,
    fields: &[ProjectedField<i64>],
) -> Result<String, BusinessError> {
    if !valid_command_fields(fields) {
        return Err(transport_invalid());
    }
    #[derive(Serialize)]
    struct CanonField<'a> {
        app_id: &'a str,
        module_id: &'a str,
        record_type: &'a str,
        field_id: &'a str,
        value: i64,
        masked: bool,
    }
    #[derive(Serialize)]
    struct Canon<'a> {
        pair_id: &'a str,
        package_id: &'a str,
        kind: &'a str,
        purpose: &'a str,
        fields: Vec<CanonField<'a>>,
    }
    let mut sorted: Vec<&ProjectedField<i64>> = fields.iter().collect();
    sorted.sort_by(|a, b| {
        a.key
            .app_id
            .cmp(&b.key.app_id)
            .then(a.key.module_id.cmp(&b.key.module_id))
            .then(a.key.record_type.cmp(&b.key.record_type))
            .then(a.key.field_id.cmp(&b.key.field_id))
    });
    let canon = Canon {
        pair_id: pair_id.as_str(),
        package_id,
        kind,
        purpose,
        fields: sorted
            .into_iter()
            .map(|field| CanonField {
                app_id: &field.key.app_id,
                module_id: &field.key.module_id,
                record_type: &field.key.record_type,
                field_id: &field.key.field_id,
                value: field.value,
                masked: field.masked,
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&canon).map_err(|_| transport_invalid())?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

pub fn command_payload_hash_targeted(
    pair_id: &RecordId,
    package_id: &str,
    kind: &str,
    purpose: &str,
    fields: &[ProjectedField<i64>],
    target: Option<&CommandTarget>,
) -> Result<String, BusinessError> {
    let base_hash = command_payload_hash(pair_id, package_id, kind, purpose, fields)?;
    let Some(target) = target else {
        return Ok(base_hash);
    };
    target.validate()?;
    let bytes = serde_json::to_vec(&(
        base_hash,
        &target.property_id,
        &target.account_id,
        &target.stay_id,
    ))
    .map_err(|_| transport_invalid())?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

pub fn transport_invalid() -> BusinessError {
    BusinessError::invalid(
        "PAIR_COMMAND_INVALID",
        "Review the pair command and try again.",
    )
}

pub fn caller_binding_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_CALLER_BINDING_REQUIRED",
        "This queued command has no verified caller for resend on this pair.",
    )
}

pub fn transport_command_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAIR_COMMAND_NOT_FOUND",
        "No pair command with this ID was prepared on this installation.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::permission_catalog::{
        PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
        PermissionNamespace,
    };

    fn revision() -> String {
        "a".repeat(64)
    }

    fn fingerprint() -> String {
        "b".repeat(64)
    }

    fn propose() -> ProposePair {
        ProposePair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint: fingerprint(),
            confirmed_fingerprint: fingerprint(),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            proposed_at: 100,
            effective_at: None,
            expires_at: Some(2_000_000),
        }
    }

    fn proposed() -> InstallationPair {
        propose_pair(propose()).unwrap()
    }

    fn decide() -> DecidePair {
        DecidePair {
            approver_person_id: "person-peer".to_owned(),
            approver_user_id: UserId::new("user-peer").unwrap(),
            peer_fingerprint: fingerprint(),
            peer_grant_revision: revision(),
            expected_version: 1,
        }
    }

    fn active() -> InstallationPair {
        let mut pair = proposed();
        pair.activate(&decide(), 200).unwrap();
        pair
    }

    fn policy(sharing: SharingDisposition, field_id: &str) -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: field_id.to_owned(),
            sharing,
            purpose: "contact".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(2_000_000),
        }
    }

    fn key(field_id: &str) -> FieldSharingKey {
        FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: field_id.to_owned(),
        }
    }

    fn code(error: &BusinessError) -> &str {
        error.code
    }

    #[test]
    fn proposed_pair_starts_proposed_at_version_one() {
        let pair = proposed();
        assert_eq!(pair.state, PairState::Proposed);
        assert_eq!(pair.version, 1);
        assert_eq!(pair.decided_at, None);
        assert!(pair.peer_approver_person_id.is_none());
    }

    #[test]
    fn same_company_pair_activates_for_a_distinct_peer_approver() {
        let pair = active();
        assert_eq!(pair.state, PairState::Active);
        assert_eq!(pair.version, 2);
        assert_eq!(pair.decided_at, Some(200));
        assert_eq!(pair.peer_approver_person_id.as_deref(), Some("person-peer"));
        pair.require_active().unwrap();
    }

    #[test]
    fn cross_company_pair_is_refused() {
        let mut input = propose();
        input.peer_company_id = CompanyId::new("company-2").unwrap();
        let error = propose_pair(input).unwrap_err();
        assert_eq!(code(&error), "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);

        let mut input = propose();
        input.initiator_company_id = CompanyId::new("company-2").unwrap();
        let error = propose_pair(input).unwrap_err();
        assert_eq!(code(&error), "CROSS_COMPANY_PAIRING_FORBIDDEN");
    }

    #[test]
    fn same_person_second_account_cannot_approve() {
        let mut pair = proposed();
        let mut attempt = decide();
        attempt.approver_person_id = "person-initiator".to_owned();
        let error = pair.activate(&attempt, 200).unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_SELF_APPROVAL_FORBIDDEN");
        assert_eq!(pair.state, PairState::Proposed);

        let mut attempt = decide();
        attempt.approver_user_id = UserId::new("user-initiator").unwrap();
        let error = pair.activate(&attempt, 200).unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_SELF_APPROVAL_FORBIDDEN");
    }

    #[test]
    fn fingerprint_mismatch_is_refused_at_propose_and_decide() {
        let mut input = propose();
        input.confirmed_fingerprint = "c".repeat(64);
        assert_eq!(
            code(&propose_pair(input).unwrap_err()),
            "INSTALLATION_FINGERPRINT_MISMATCH"
        );

        let mut pair = proposed();
        let mut attempt = decide();
        attempt.peer_fingerprint = "c".repeat(64);
        assert_eq!(
            code(&pair.activate(&attempt, 200).unwrap_err()),
            "INSTALLATION_FINGERPRINT_MISMATCH"
        );
        assert_eq!(pair.state, PairState::Proposed);
    }

    #[test]
    fn grant_revision_mismatch_and_stale_version_are_refused() {
        let mut pair = proposed();
        let mut attempt = decide();
        attempt.peer_grant_revision = "d".repeat(64);
        assert_eq!(
            code(&pair.activate(&attempt, 200).unwrap_err()),
            "INSTALLATION_PAIR_GRANT_REVISION_MISMATCH"
        );

        let mut attempt = decide();
        attempt.expected_version = 99;
        assert_eq!(
            code(&pair.activate(&attempt, 200).unwrap_err()),
            "INSTALLATION_PAIR_REVISION_STALE"
        );
        assert_eq!(pair.state, PairState::Proposed);
        assert_eq!(pair.version, 1);
    }

    #[test]
    fn replayed_activation_does_not_apply_twice() {
        let mut pair = active();
        let error = pair.activate(&decide(), 300).unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_STATE_INVALID");
        assert_eq!(pair.state, PairState::Active);
        assert_eq!(pair.version, 2);
        assert_eq!(pair.decided_at, Some(200));
    }

    #[test]
    fn expired_proposal_is_refused() {
        let mut pair = proposed();
        let error = pair.activate(&decide(), 2_000_000).unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_PROPOSAL_EXPIRED");
    }

    #[test]
    fn suspended_pair_blocks_traffic_and_resumes() {
        let mut pair = active();
        pair.suspend(2).unwrap();
        assert_eq!(pair.state, PairState::Suspended);
        assert_eq!(
            code(&pair.require_active().unwrap_err()),
            "INSTALLATION_PAIR_SUSPENDED"
        );
        pair.resume(3, 300).unwrap();
        assert_eq!(pair.state, PairState::Active);
        pair.require_active().unwrap();
    }

    #[test]
    fn expired_suspended_pair_resume_is_refused() {
        let mut pair = active();
        pair.suspend(2).unwrap();
        assert_eq!(
            code(&pair.resume(3, 2_000_000).unwrap_err()),
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(pair.state, PairState::Suspended);
        assert_eq!(pair.version, 3);
        pair.resume(3, 1_999_999).unwrap();
        assert_eq!(pair.state, PairState::Active);
        assert_eq!(pair.version, 4);
    }

    #[test]
    fn detached_pair_is_terminal() {
        let mut pair = active();
        pair.detach(2, 500).unwrap();
        assert_eq!(pair.state, PairState::Detached);
        assert_eq!(pair.terminal_at, Some(500));
        assert_eq!(
            code(&pair.require_active().unwrap_err()),
            "INSTALLATION_PAIR_DETACHED"
        );
        assert_eq!(
            code(&pair.resume(3, 600).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
        assert_eq!(
            code(&pair.revoke(3, 600).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
        assert_eq!(
            code(&pair.detach(3, 600).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
        assert_eq!(
            code(&pair.suspend(3).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
        assert_eq!(
            code(&pair.activate(&decide(), 600).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
        assert_eq!(pair.version, 3);
    }

    #[test]
    fn revoked_pair_is_terminal() {
        let mut pair = active();
        pair.revoke(2, 500).unwrap();
        assert_eq!(pair.state, PairState::Revoked);
        assert_eq!(pair.terminal_at, Some(500));
        assert_eq!(
            code(&pair.require_active().unwrap_err()),
            "INSTALLATION_PAIR_REVOKED"
        );
        assert_eq!(
            code(&pair.resume(3, 600).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
    }

    #[test]
    fn illegal_transitions_are_refused() {
        let mut pair = proposed();
        assert_eq!(
            code(&pair.resume(1, 200).unwrap_err()),
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        assert_eq!(
            code(&pair.detach(1, 200).unwrap_err()),
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        assert_eq!(
            code(&pair.suspend(1).unwrap_err()),
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        assert_eq!(pair.state, PairState::Proposed);
    }

    #[test]
    fn registered_field_shares_and_masked_field_shares_masked() {
        let pair = active();
        let policies = vec![
            policy(SharingDisposition::Shareable, "customer.phone"),
            policy(
                SharingDisposition::ShareableMasked,
                "customer.date_of_birth",
            ),
        ];
        assert_eq!(
            decide_field_sharing(
                &pair,
                &policies,
                &key("customer.phone"),
                "contact",
                &revision(),
                200
            )
            .unwrap(),
            SharingDecision::Share
        );
        assert_eq!(
            decide_field_sharing(
                &pair,
                &policies,
                &key("customer.date_of_birth"),
                "contact",
                &revision(),
                200
            )
            .unwrap(),
            SharingDecision::ShareMasked
        );
    }

    #[test]
    fn non_publishable_or_unclassified_policy_never_shares_or_admits() {
        let pair = active();
        let rule = ranged(2_000, 3_000);
        for class in [None, Some(FieldClass::Core), Some(FieldClass::Private)] {
            for sharing in [
                SharingDisposition::Shareable,
                SharingDisposition::ShareableMasked,
            ] {
                let mut row = policy(sharing, "customer.phone");
                row.field_class = class;
                row.validate().unwrap();
                assert_eq!(
                    code(
                        &decide_field_sharing(
                            &pair,
                            &[row.clone()],
                            &key("customer.phone"),
                            "contact",
                            &revision(),
                            200,
                        )
                        .unwrap_err()
                    ),
                    "FIELD_SHARING_NOT_SHAREABLE"
                );
                assert_eq!(
                    code(&admit_field_write(&pair, &row, &rule, 2_500, &revision(), 200).unwrap_err()),
                    "FIELD_SHARING_NOT_SHAREABLE"
                );
                assert_eq!(
                    code(&admit_field_read(&pair, &row, &rule, &revision(), 200).unwrap_err()),
                    "FIELD_SHARING_NOT_SHAREABLE"
                );
                assert_eq!(
                    code(&admit_field_export(&pair, &row, &rule, &revision(), 200).unwrap_err()),
                    "FIELD_SHARING_NOT_SHAREABLE"
                );
            }
        }
        let mut normal = policy(SharingDisposition::ShareableMasked, "customer.phone");
        normal.field_class = Some(FieldClass::Normal);
        assert_eq!(
            decide_field_sharing(
                &pair,
                &[normal.clone()],
                &key("customer.phone"),
                "contact",
                &revision(),
                200,
            )
            .unwrap(),
            SharingDecision::ShareMasked
        );
        admit_field_write(&pair, &normal, &rule, 2_500, &revision(), 200).unwrap();
    }

    #[test]
    fn unknown_field_is_refused_by_default() {
        let pair = active();
        let policies = vec![policy(SharingDisposition::Shareable, "customer.phone")];
        let error = decide_field_sharing(
            &pair,
            &policies,
            &key("customer.email"),
            "contact",
            &revision(),
            200,
        )
        .unwrap_err();
        assert_eq!(code(&error), "FIELD_SHARING_NOT_REGISTERED");
        let error = decide_field_sharing(
            &pair,
            &[],
            &key("customer.phone"),
            "contact",
            &revision(),
            200,
        )
        .unwrap_err();
        assert_eq!(code(&error), "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn default_policy_applies_to_unmentioned_fields_and_exact_rule_wins() {
        let pair = active();
        let default = policy(SharingDisposition::ShareableMasked, DEFAULT_FIELD_ID);
        let exact = policy(SharingDisposition::Shareable, "customer.phone");
        let policies = vec![default.clone(), exact];
        assert_eq!(
            decide_field_sharing(
                &pair,
                &policies,
                &key("customer.email"),
                "contact",
                &revision(),
                200
            )
            .unwrap(),
            SharingDecision::ShareMasked
        );
        assert_eq!(
            decide_field_sharing(
                &pair,
                &policies,
                &key("customer.phone"),
                "contact",
                &revision(),
                200
            )
            .unwrap(),
            SharingDecision::Share
        );
        assert_eq!(
            code(
                &decide_field_sharing(
                    &pair,
                    &policies,
                    &key("customer.email"),
                    "marketing",
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_PURPOSE_DENIED"
        );
        let denied = vec![policy(SharingDisposition::NotShareable, DEFAULT_FIELD_ID)];
        assert_eq!(
            code(
                &decide_field_sharing(
                    &pair,
                    &denied,
                    &key("customer.email"),
                    "contact",
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_NOT_SHAREABLE"
        );
        let mut other_default = default.clone();
        other_default.approver_person_id = "person-other".to_owned();
        let ambiguous = vec![default.clone(), other_default];
        assert_eq!(
            code(
                &decide_field_sharing(
                    &pair,
                    &ambiguous,
                    &key("customer.email"),
                    "contact",
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_POLICY_AMBIGUOUS"
        );
        let mut foreign_module = default;
        foreign_module.module_id = "other".to_owned();
        assert_eq!(
            code(
                &decide_field_sharing(
                    &pair,
                    &[foreign_module],
                    &key("customer.email"),
                    "contact",
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_NOT_REGISTERED"
        );
    }

    #[test]
    fn duplicate_default_policies_do_not_mask_exact_policy() {
        let pair = active();
        let exact = policy(SharingDisposition::Shareable, "customer.phone");
        let mut other = policy(SharingDisposition::ShareableMasked, DEFAULT_FIELD_ID);
        other.approver_person_id = "person-other".to_owned();
        let policies = vec![
            policy(SharingDisposition::ShareableMasked, DEFAULT_FIELD_ID),
            other,
            exact.clone(),
        ];
        assert_eq!(
            resolve_field_policy(&policies, &pair.id, &key("customer.phone"))
                .unwrap()
                .unwrap(),
            &exact
        );
        assert_eq!(
            decide_field_sharing(
                &pair,
                &policies,
                &key("customer.phone"),
                "contact",
                &revision(),
                200
            )
            .unwrap(),
            SharingDecision::Share
        );
        assert_eq!(
            code(
                &decide_field_sharing(
                    &pair,
                    &policies,
                    &key("customer.email"),
                    "contact",
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_POLICY_AMBIGUOUS"
        );
    }

    #[test]
    fn not_shareable_wrong_purpose_and_stale_revision_are_refused() {
        let pair = active();
        let policies = vec![policy(SharingDisposition::NotShareable, "customer.phone")];
        let error = decide_field_sharing(
            &pair,
            &policies,
            &key("customer.phone"),
            "contact",
            &revision(),
            200,
        )
        .unwrap_err();
        assert_eq!(code(&error), "FIELD_SHARING_NOT_SHAREABLE");

        let policies = vec![policy(SharingDisposition::Shareable, "customer.phone")];
        let error = decide_field_sharing(
            &pair,
            &policies,
            &key("customer.phone"),
            "marketing",
            &revision(),
            200,
        )
        .unwrap_err();
        assert_eq!(code(&error), "FIELD_SHARING_PURPOSE_DENIED");

        let error = decide_field_sharing(
            &pair,
            &policies,
            &key("customer.phone"),
            "contact",
            &"d".repeat(64),
            200,
        )
        .unwrap_err();
        assert_eq!(code(&error), "FIELD_SHARING_POLICY_STALE");

        let mut future = policy(SharingDisposition::Shareable, "customer.phone");
        future.effective_at = 300;
        let error = decide_field_sharing(
            &pair,
            &[future],
            &key("customer.phone"),
            "contact",
            &revision(),
            200,
        )
        .unwrap_err();
        assert_eq!(code(&error), "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
    }

    #[test]
    fn sharing_requires_an_active_pair() {
        let policies = vec![policy(SharingDisposition::Shareable, "customer.phone")];
        let pair = proposed();
        let error = decide_field_sharing(
            &pair,
            &policies,
            &key("customer.phone"),
            "contact",
            &revision(),
            200,
        )
        .unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_NOT_ACTIVE");

        let mut pair = active();
        pair.detach(2, 500).unwrap();
        let error = decide_field_sharing(
            &pair,
            &policies,
            &key("customer.phone"),
            "contact",
            &revision(),
            600,
        )
        .unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_DETACHED");
    }

    #[test]
    fn duplicate_policy_keys_are_rejected() {
        let one = policy(SharingDisposition::Shareable, "customer.phone");
        let two = policy(SharingDisposition::ShareableMasked, "customer.phone");
        assert_eq!(
            code(&validate_field_sharing_register(&[one.clone(), two]).unwrap_err()),
            "FIELD_SHARING_POLICY_AMBIGUOUS"
        );
        assert_eq!(
            code(&validate_field_sharing_register(&[one.clone(), one.clone()]).unwrap_err()),
            "FIELD_SHARING_POLICY_INVALID"
        );
        let mut bad = policy(SharingDisposition::Shareable, "customer.phone");
        bad.grant_revision = "not-hex".to_owned();
        assert_eq!(
            code(&bad.validate().unwrap_err()),
            "FIELD_SHARING_POLICY_INVALID"
        );
    }

    #[test]
    fn registration_requires_fresh_until_after_effective_at() {
        let mut row = policy(SharingDisposition::Shareable, "customer.phone");
        row.fresh_until = None;
        assert_eq!(
            code(&row.validate().unwrap_err()),
            "FIELD_SHARING_POLICY_INVALID"
        );
        assert_eq!(
            code(&validate_field_sharing_register(&[row.clone()]).unwrap_err()),
            "FIELD_SHARING_POLICY_INVALID"
        );
        for until in [150, 149, 0, -1] {
            let mut row = policy(SharingDisposition::Shareable, "customer.phone");
            row.fresh_until = Some(until);
            assert_eq!(
                code(&row.validate().unwrap_err()),
                "FIELD_SHARING_POLICY_INVALID"
            );
            assert_eq!(
                code(&validate_field_sharing_register(&[row]).unwrap_err()),
                "FIELD_SHARING_POLICY_INVALID"
            );
        }
        let mut row = policy(SharingDisposition::Shareable, "customer.phone");
        row.fresh_until = Some(151);
        row.validate().unwrap();
        validate_field_sharing_register(&[row]).unwrap();
    }

    #[test]
    fn state_and_disposition_round_trip_db_strings() {
        for state in [
            PairState::Proposed,
            PairState::Active,
            PairState::Suspended,
            PairState::Revoked,
            PairState::Detached,
        ] {
            assert_eq!(PairState::parse(state.as_str()), Some(state));
        }
        assert_eq!(PairState::parse("pending"), Some(PairState::Proposed));
        assert_eq!(
            serde_json::from_str::<PairState>("\"pending\"").unwrap(),
            PairState::Proposed
        );
        assert!(PairState::Proposed.is_pending());
        assert!(!PairState::Active.is_pending());
        for disposition in [
            SharingDisposition::Shareable,
            SharingDisposition::ShareableMasked,
            SharingDisposition::NotShareable,
        ] {
            assert_eq!(
                SharingDisposition::parse(disposition.as_str()),
                Some(disposition)
            );
        }
    }

    fn snap(
        source: &str,
        version: i64,
        captured_at: i64,
        fresh_until: i64,
        digest: char,
    ) -> SnapshotFreshness {
        SnapshotFreshness {
            source_installation_id: InstallationId::new(source).unwrap(),
            version,
            captured_at,
            fresh_until,
            digest: digest.to_string().repeat(64),
        }
    }

    fn entry(field_id: &str, sharing: SharingDisposition, kind: FieldClass) -> PublishedField {
        PublishedField {
            key: key(field_id),
            sharing,
            purpose: "contact".to_owned(),
            kind,
            effective_at: 150,
        }
    }

    fn publication(fields: Vec<PublishedField>) -> PublicationRegistry {
        PublicationRegistry {
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            source_installation_id: InstallationId::new("install-a").unwrap(),
            target_installation_id: InstallationId::new("install-b").unwrap(),
            grant_revision: revision(),
            freshness: snap("install-a", 1, 100, 1_000, 'a'),
            fields,
        }
    }

    fn record() -> Vec<(FieldSharingKey, &'static str)> {
        vec![
            (key("customer.phone"), "555-0100"),
            (key("customer.email"), "a@example.com"),
            (key("customer.date_of_birth"), "1990-01-01"),
        ]
    }

    fn ids<'a>(projected: &'a [ProjectedField<&str>]) -> Vec<&'a str> {
        projected
            .iter()
            .map(|field| field.key.field_id.as_str())
            .collect()
    }

    #[test]
    fn empty_registry_publishes_nothing() {
        let pair = active();
        let registry = publication(vec![]);
        registry.validate().unwrap();
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert!(projected.is_empty());
    }

    #[test]
    fn projection_passes_only_published_fields_and_drops_the_rest_silently() {
        let pair = active();
        let registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        registry.validate().unwrap();
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.phone"]);
        assert_eq!(projected[0].value, "555-0100");
        assert!(!projected[0].masked);
    }

    #[test]
    fn masked_publication_is_flagged() {
        let pair = active();
        let registry = publication(vec![entry(
            "customer.date_of_birth",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        )]);
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.date_of_birth"]);
        assert!(projected[0].masked);
    }

    #[test]
    fn publication_default_entry_covers_unmentioned_fields() {
        let pair = active();
        let registry = publication(vec![
            entry(
                DEFAULT_FIELD_ID,
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "customer.phone",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert_eq!(
            ids(&projected),
            ["customer.phone", "customer.email", "customer.date_of_birth"]
        );
        assert_eq!(
            projected.iter().map(|field| field.masked).collect::<Vec<_>>(),
            [false, true, true]
        );
    }

    #[test]
    fn core_and_private_publications_are_retained_denies_that_never_project() {
        let pair = active();
        for kind in [FieldClass::Core, FieldClass::Private] {
            let forbidden = entry("customer.email", SharingDisposition::Shareable, kind);
            assert_eq!(
                code(&forbidden.validate().unwrap_err()),
                "FIELD_PUBLICATION_INVALID"
            );
            let registry = publication(vec![
                entry(
                    "customer.phone",
                    SharingDisposition::Shareable,
                    FieldClass::Normal,
                ),
                forbidden,
            ]);
            registry.validate().unwrap();
            let projected =
                project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
            assert_eq!(ids(&projected), ["customer.phone"]);
        }
        assert!(!FieldClass::Core.is_publishable());
        assert!(!FieldClass::Private.is_publishable());
        assert!(FieldClass::Normal.is_publishable());
        assert_eq!(FieldClass::parse("normal"), Some(FieldClass::Normal));
        assert_eq!(
            FieldClass::parse(FieldClass::Core.as_str()),
            Some(FieldClass::Core)
        );
        assert_eq!(FieldClass::parse("unknown"), None);
    }

    #[test]
    fn not_shareable_publications_are_retained_denies_and_duplicates_fail_closed() {
        let pair = active();
        let forbidden = entry(
            "customer.phone",
            SharingDisposition::NotShareable,
            FieldClass::Normal,
        );
        assert_eq!(
            code(&forbidden.validate().unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
        let registry = publication(vec![forbidden]);
        registry.validate().unwrap();
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert!(projected.is_empty());

        let registry = publication(vec![
            entry(
                "customer.phone",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "customer.phone",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "customer.email",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.email"]);

        let mut registry = publication(vec![]);
        registry.target_installation_id = InstallationId::new("install-a").unwrap();
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
    }

    #[test]
    fn cross_company_publication_and_pair_are_refused() {
        let pair = active();
        let mut registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        registry.company_id = CompanyId::new("company-2").unwrap();
        let error = project_publication(&pair, &registry, "contact", 200, &record()).unwrap_err();
        assert_eq!(code(&error), "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);

        let mut pair = active();
        pair.peer_company_id = CompanyId::new("company-2").unwrap();
        let registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let error = project_publication(&pair, &registry, "contact", 200, &record()).unwrap_err();
        assert_eq!(code(&error), "CROSS_COMPANY_PAIRING_FORBIDDEN");
    }

    #[test]
    fn publication_bound_to_another_pair_or_installations_is_refused() {
        let pair = active();
        let fields = || {
            vec![entry(
                "customer.phone",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            )]
        };
        let mut registry = publication(fields());
        registry.pair_id = RecordId::new("pair-2").unwrap();
        let error = project_publication(&pair, &registry, "contact", 200, &record()).unwrap_err();
        assert_eq!(code(&error), "FIELD_PUBLICATION_BINDING_INVALID");

        let mut registry = publication(fields());
        registry.target_installation_id = InstallationId::new("install-c").unwrap();
        let error = project_publication(&pair, &registry, "contact", 200, &record()).unwrap_err();
        assert_eq!(code(&error), "FIELD_PUBLICATION_BINDING_INVALID");

        let mut registry = publication(fields());
        registry.freshness.source_installation_id = InstallationId::new("install-b").unwrap();
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_BINDING_INVALID"
        );
        let error = project_publication(&pair, &registry, "contact", 200, &record()).unwrap_err();
        assert_eq!(code(&error), "FIELD_PUBLICATION_BINDING_INVALID");

        let mut registry = publication(fields());
        registry.source_installation_id = InstallationId::new("install-b").unwrap();
        registry.target_installation_id = InstallationId::new("install-a").unwrap();
        registry.freshness.source_installation_id = InstallationId::new("install-b").unwrap();
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.phone"]);
    }

    #[test]
    fn stale_revision_and_expired_freshness_are_refused_in_projection() {
        let pair = active();
        let mut registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        registry.grant_revision = "d".repeat(64);
        let error = project_publication(&pair, &registry, "contact", 200, &record()).unwrap_err();
        assert_eq!(code(&error), "FIELD_SHARING_POLICY_STALE");

        let registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let error = project_publication(&pair, &registry, "contact", 1_000, &record()).unwrap_err();
        assert_eq!(code(&error), "SNAPSHOT_STALE");
        let projected = project_publication(&pair, &registry, "contact", 999, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.phone"]);
    }

    #[test]
    fn purpose_mismatch_and_future_publication_drop_silently() {
        let pair = active();
        let registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let projected = project_publication(&pair, &registry, "marketing", 200, &record()).unwrap();
        assert!(projected.is_empty());

        let mut future = entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        );
        future.effective_at = 300;
        let registry = publication(vec![future]);
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert!(projected.is_empty());
        let projected = project_publication(&pair, &registry, "contact", 300, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.phone"]);
    }

    #[test]
    fn projection_requires_an_active_pair() {
        let registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let error =
            project_publication(&proposed(), &registry, "contact", 200, &record()).unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_NOT_ACTIVE");

        let mut pair = active();
        pair.detach(2, 500).unwrap();
        let error = project_publication(&pair, &registry, "contact", 600, &record()).unwrap_err();
        assert_eq!(code(&error), "INSTALLATION_PAIR_DETACHED");
    }

    #[test]
    fn explicit_deny_beats_allowed_wildcard_and_forbidden_wildcard_never_publishes() {
        let pair = active();
        let registry = publication(vec![
            entry(
                DEFAULT_FIELD_ID,
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "customer.phone",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
            entry("customer.email", SharingDisposition::Shareable, FieldClass::Core),
        ]);
        registry.validate().unwrap();
        let projected =
            project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.date_of_birth"]);
        assert!(projected[0].masked);
        for forbidden in [
            entry(
                DEFAULT_FIELD_ID,
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
            entry(
                DEFAULT_FIELD_ID,
                SharingDisposition::Shareable,
                FieldClass::Private,
            ),
        ] {
            let registry = publication(vec![forbidden]);
            registry.validate().unwrap();
            let projected =
                project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
            assert!(projected.is_empty());
        }
    }

    #[test]
    fn retained_forbidden_rows_keep_binding_freshness_and_publishable_validation() {
        let pair = active();
        let mut bad_publishable = entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        );
        bad_publishable.purpose = String::new();
        let registry = publication(vec![
            bad_publishable,
            entry(
                "customer.email",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
        let mut bad_forbidden = entry(
            "customer.phone",
            SharingDisposition::NotShareable,
            FieldClass::Normal,
        );
        bad_forbidden.effective_at = 0;
        let registry = publication(vec![bad_forbidden]);
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
        let registry = publication(vec![
            entry(
                "customer.phone",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "customer.phone",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ]);
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
        let mut deny = entry(
            "customer.phone",
            SharingDisposition::NotShareable,
            FieldClass::Normal,
        );
        deny.purpose = String::new();
        let mut registry = publication(vec![
            deny,
            entry(
                "customer.email",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        registry.validate().unwrap();
        let projected =
            project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert_eq!(ids(&projected), ["customer.email"]);
        registry.freshness.source_installation_id =
            InstallationId::new("install-b").unwrap();
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_BINDING_INVALID"
        );
        let registry = publication(vec![
            entry(
                "customer.phone",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
            entry(
                "customer.email",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let error = project_publication(&pair, &registry, "contact", 1_000, &record()).unwrap_err();
        assert_eq!(code(&error), "SNAPSHOT_STALE");
    }

    fn declaration(field_id: &str, kind: FieldClass) -> FieldPublication {
        FieldPublication {
            key: key(field_id),
            kind,
        }
    }

    #[test]
    fn declarations_accept_every_class_and_register_carries_class_and_fresh_until() {
        let declarations = vec![
            declaration("customer.phone", FieldClass::Normal),
            declaration("customer.email", FieldClass::Core),
            declaration("customer.date_of_birth", FieldClass::Private),
        ];
        validate_field_publications(&declarations).unwrap();
        for declaration in &declarations {
            declaration.validate().unwrap();
        }
        let registered = declarations[1].register(FieldRegistration {
            pair_id: RecordId::new("pair-1").unwrap(),
            sharing: SharingDisposition::Shareable,
            purpose: "contact".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            fresh_until: Some(2_000_000),
        })
        .unwrap();
        assert_eq!(registered.field_class, Some(FieldClass::Core));
        assert_eq!(registered.fresh_until, Some(2_000_000));
        assert_eq!(registered.key(), key("customer.email"));
        registered.validate().unwrap();
        validate_field_sharing_register(&[registered]).unwrap();
    }

    #[test]
    fn register_rejects_missing_or_stale_fresh_until() {
        let declaration = declaration("customer.email", FieldClass::Core);
        for fresh_until in [None, Some(150), Some(149)] {
            let error = declaration
                .register(FieldRegistration {
                    pair_id: RecordId::new("pair-1").unwrap(),
                    sharing: SharingDisposition::Shareable,
                    purpose: "contact".to_owned(),
                    approver_person_id: "person-peer".to_owned(),
                    effective_at: 150,
                    grant_revision: revision(),
                    version: 1,
                    fresh_until,
                })
                .unwrap_err();
            assert_eq!(code(&error), "FIELD_SHARING_POLICY_INVALID");
        }
    }

    #[test]
    fn declaration_validation_rejects_duplicates_and_malformed_keys() {
        let duplicates = vec![
            declaration("customer.phone", FieldClass::Normal),
            declaration("customer.phone", FieldClass::Private),
        ];
        assert_eq!(
            code(&validate_field_publications(&duplicates).unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
        for malformed in [
            FieldPublication {
                key: FieldSharingKey {
                    app_id: "".to_owned(),
                    ..key("customer.phone")
                },
                kind: FieldClass::Normal,
            },
            FieldPublication {
                key: FieldSharingKey {
                    module_id: "crm\nmodule".to_owned(),
                    ..key("customer.phone")
                },
                kind: FieldClass::Normal,
            },
            FieldPublication {
                key: FieldSharingKey {
                    record_type: "customer\n".to_owned(),
                    ..key("customer.phone")
                },
                kind: FieldClass::Normal,
            },
            FieldPublication {
                key: FieldSharingKey {
                    field_id: "customer.phone ".to_owned(),
                    ..key("customer.phone")
                },
                kind: FieldClass::Normal,
            },
        ] {
            assert_eq!(
                code(&malformed.validate().unwrap_err()),
                "FIELD_PUBLICATION_INVALID"
            );
        }
    }

    #[test]
    fn fresh_snapshot_without_current_is_accepted_until_fresh_until() {
        let pair = active();
        let incoming = snap("install-b", 1, 100, 1_000, 'a');
        assert_eq!(
            assess_freshness(&pair, None, &incoming, 999).unwrap(),
            FreshnessDecision::Accept
        );
        assert_eq!(
            code(&assess_freshness(&pair, None, &incoming, 1_000).unwrap_err()),
            "SNAPSHOT_STALE"
        );
    }

    #[test]
    fn newer_snapshot_is_accepted_and_regressed_snapshot_is_refused() {
        let pair = active();
        let current = snap("install-b", 2, 500, 2_000, 'a');
        let newer = snap("install-b", 3, 600, 2_000, 'b');
        assert_eq!(
            assess_freshness(&pair, Some(&current), &newer, 700).unwrap(),
            FreshnessDecision::Accept
        );
        let regressed_version = snap("install-b", 1, 600, 2_000, 'b');
        assert_eq!(
            code(&assess_freshness(&pair, Some(&current), &regressed_version, 700).unwrap_err()),
            "SNAPSHOT_REGRESSED"
        );
        let regressed_capture = snap("install-b", 3, 400, 2_000, 'b');
        assert_eq!(
            code(&assess_freshness(&pair, Some(&current), &regressed_capture, 700).unwrap_err()),
            "SNAPSHOT_REGRESSED"
        );
    }

    #[test]
    fn equal_version_duplicate_is_accepted_and_conflicting_digest_is_refused() {
        let pair = active();
        let current = snap("install-b", 2, 500, 2_000, 'a');
        let duplicate = snap("install-b", 2, 500, 2_000, 'a');
        assert_eq!(
            assess_freshness(&pair, Some(&current), &duplicate, 700).unwrap(),
            FreshnessDecision::AcceptDuplicate
        );
        let conflict = snap("install-b", 2, 500, 2_000, 'b');
        assert_eq!(
            code(&assess_freshness(&pair, Some(&current), &conflict, 700).unwrap_err()),
            "SNAPSHOT_CONFLICT"
        );
    }

    #[test]
    fn mismatched_snapshot_source_is_refused() {
        let pair = active();
        let foreign = snap("install-c", 1, 100, 1_000, 'a');
        assert_eq!(
            code(&assess_freshness(&pair, None, &foreign, 200).unwrap_err()),
            "SNAPSHOT_SOURCE_MISMATCH"
        );
        let current = snap("install-a", 1, 100, 1_000, 'a');
        let incoming = snap("install-b", 2, 200, 1_000, 'b');
        assert_eq!(
            code(&assess_freshness(&pair, Some(&current), &incoming, 300).unwrap_err()),
            "SNAPSHOT_SOURCE_MISMATCH"
        );
    }

    #[test]
    fn invalid_snapshot_is_refused() {
        let pair = active();
        for incoming in [
            snap("install-b", 0, 100, 1_000, 'a'),
            snap("install-b", 1, 1_000, 1_000, 'a'),
            SnapshotFreshness {
                digest: "not-hex".to_owned(),
                ..snap("install-b", 1, 100, 1_000, 'a')
            },
        ] {
            assert_eq!(
                code(&assess_freshness(&pair, None, &incoming, 200).unwrap_err()),
                "SNAPSHOT_FRESHNESS_INVALID"
            );
        }
    }

    #[test]
    fn terminal_pair_rejects_every_snapshot() {
        let incoming = snap("install-b", 1, 100, 1_000, 'a');
        let mut pair = active();
        pair.detach(2, 500).unwrap();
        assert_eq!(
            code(&assess_freshness(&pair, None, &incoming, 600).unwrap_err()),
            "INSTALLATION_PAIR_DETACHED"
        );

        let mut pair = active();
        pair.revoke(2, 500).unwrap();
        assert_eq!(
            code(&assess_freshness(&pair, None, &incoming, 600).unwrap_err()),
            "INSTALLATION_PAIR_REVOKED"
        );

        let mut pair = active();
        pair.suspend(2).unwrap();
        assert_eq!(
            code(&assess_freshness(&pair, None, &incoming, 600).unwrap_err()),
            "INSTALLATION_PAIR_SUSPENDED"
        );

        assert_eq!(
            code(&assess_freshness(&proposed(), None, &incoming, 200).unwrap_err()),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
    }

    fn permission(id: &str, availability: PermissionAvailability) -> PermissionMetadata {
        PermissionMetadata {
            id: id.to_owned(),
            label: id.to_owned(),
            module: "crm".to_owned(),
            roles: Vec::new(),
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: None,
            identity_based: false,
            edition: PermissionEdition::Community,
        }
    }

    fn catalog() -> PermissionCatalog {
        PermissionCatalog::new(vec![
            permission("module.crm.read", PermissionAvailability::Live),
            permission("pms.cashier", PermissionAvailability::Live),
            permission("pos.sell", PermissionAvailability::Live),
            permission("pos.charge", PermissionAvailability::Live),
            permission("crm.preview", PermissionAvailability::Preview),
        ])
        .unwrap()
    }

    fn pilot_permission_ids(package_id: &str) -> Vec<String> {
        pair_app_permission_ids(package_id)
            .map(|ids| ids.iter().map(|id| id.to_string()).collect())
            .unwrap_or_else(|| vec!["module.crm.read".to_owned()])
    }

    fn app_grant(
        package_id: &str,
        directions: &[PairDirection],
        version: i64,
        state: PairAppGrantState,
    ) -> PairAppGrant {
        PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: package_id.to_owned(),
            directions: directions.to_vec(),
            permission_ids: pilot_permission_ids(package_id),
            grant_revision: revision(),
            state,
            version,
        }
    }

    fn upsert(
        package_id: &str,
        directions: &[PairDirection],
        expected_version: i64,
    ) -> AppGrantChange {
        AppGrantChange::Upsert {
            package_id: package_id.to_owned(),
            directions: directions.to_vec(),
            permission_ids: pilot_permission_ids(package_id),
            expected_version,
        }
    }

    fn batch(changes: Vec<AppGrantChange>, expected_revision: String) -> AppGrantBatch {
        AppGrantBatch {
            pair_id: RecordId::new("pair-1").unwrap(),
            expected_revision,
            changes,
            idempotency_key: "app-grant-key-0001".to_owned(),
        }
    }

    fn empty_revision(pair: &InstallationPair) -> String {
        pair_app_grant_revision(&pair.id, &[]).unwrap()
    }

    #[test]
    fn pairing_without_app_grant_admits_no_traffic() {
        let pair = active();
        assert_eq!(
            code(&admits(&pair, &[], "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_GRANT_NOT_FOUND"
        );
        let grants = vec![app_grant(
            "pos",
            &[PairDirection::Transact],
            1,
            PairAppGrantState::Active,
        )];
        assert_eq!(
            code(&admits(&pair, &grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_GRANT_NOT_FOUND"
        );
        admits(&pair, &grants, "pos", PairDirection::Transact, 300).unwrap();
    }

    #[test]
    fn grant_admits_only_its_directions() {
        let pair = active();
        let grants = vec![app_grant(
            "crm",
            &[PairDirection::Send],
            1,
            PairAppGrantState::Active,
        )];
        admits(&pair, &grants, "crm", PairDirection::Send, 300).unwrap();
        for direction in [PairDirection::ReceiveReport, PairDirection::Transact] {
            assert_eq!(
                code(&admits(&pair, &grants, "crm", direction, 300).unwrap_err()),
                "PAIR_APP_DIRECTION_DENIED"
            );
        }
    }

    #[test]
    fn reporting_only_grant_cannot_transact() {
        let pair = active();
        let grants = vec![app_grant(
            "crm",
            &[PairDirection::ReceiveReport],
            1,
            PairAppGrantState::Active,
        )];
        admits(&pair, &grants, "crm", PairDirection::ReceiveReport, 300).unwrap();
        assert_eq!(
            code(&admits(&pair, &grants, "crm", PairDirection::Transact, 300).unwrap_err()),
            "PAIR_APP_DIRECTION_DENIED"
        );
        assert_eq!(
            code(&admits(&pair, &grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_DIRECTION_DENIED"
        );
    }

    #[test]
    fn admits_rejects_grant_with_permissions_outside_the_pilot_registry() {
        let pair = active();
        for (package_id, permission_id) in [
            ("crm", "crm.read"),
            ("crm", "pos.sell"),
            ("pos", "pos.charge"),
            ("pos", "pos.read"),
        ] {
            let mut grant = app_grant(
                package_id,
                &[PairDirection::Transact],
                1,
                PairAppGrantState::Active,
            );
            grant.permission_ids = vec![permission_id.to_owned()];
            assert_eq!(
                code(
                    &admits(&pair, &[grant], package_id, PairDirection::Transact, 300).unwrap_err()
                ),
                "PAIR_APP_PERMISSION_UNKNOWN"
            );
        }
        let mut mixed = app_grant(
            "pos",
            &[PairDirection::Transact],
            1,
            PairAppGrantState::Active,
        );
        mixed.permission_ids = vec!["pos.sell".to_owned(), "pos.charge".to_owned()];
        assert_eq!(
            code(&admits(&pair, &[mixed], "pos", PairDirection::Transact, 300).unwrap_err()),
            "PAIR_APP_PERMISSION_UNKNOWN"
        );
        let unknown_package = app_grant(
            "finance",
            &[PairDirection::Transact],
            1,
            PairAppGrantState::Active,
        );
        assert_eq!(
            code(
                &admits(
                    &pair,
                    &[unknown_package],
                    "finance",
                    PairDirection::Transact,
                    300
                )
                .unwrap_err()
            ),
            "PAIR_APP_PERMISSION_UNKNOWN"
        );
        let mut empty_registered =
            app_grant("crm", &[PairDirection::Send], 1, PairAppGrantState::Active);
        empty_registered.permission_ids = Vec::new();
        admits(&pair, &[empty_registered], "crm", PairDirection::Send, 300).unwrap();
        let mut empty_unknown = app_grant(
            "finance",
            &[PairDirection::Transact],
            1,
            PairAppGrantState::Active,
        );
        empty_unknown.permission_ids = Vec::new();
        assert_eq!(
            code(
                &admits(
                    &pair,
                    &[empty_unknown],
                    "finance",
                    PairDirection::Transact,
                    300
                )
                .unwrap_err()
            ),
            "PAIR_APP_PERMISSION_UNKNOWN"
        );
        let pilot = app_grant(
            "pos",
            &[PairDirection::Transact],
            1,
            PairAppGrantState::Active,
        );
        admits(&pair, &[pilot], "pos", PairDirection::Transact, 300).unwrap();
    }

    #[test]
    fn pair_management_permissions_resolve_live() {
        let catalog = PermissionCatalog::new(
            pair_management_permission_ids()
                .iter()
                .map(|id| permission(id, PermissionAvailability::Live))
                .collect(),
        )
        .unwrap();
        let ids: Vec<String> = pair_management_permission_ids()
            .iter()
            .map(|id| id.to_string())
            .collect();
        validate_permission_refs(&catalog, &ids).unwrap();
        assert_eq!(
            code(&validate_permission_refs(&catalog, &["pair.unknown".to_owned()]).unwrap_err()),
            "PAIR_APP_PERMISSION_UNKNOWN"
        );
    }

    fn pair_manage_context(permissions: &[&str]) -> AuthorizedWorkContext {
        use crate::domain::{
            effective_authority::{
                CommandIamMetadata, WorkAuthorizationRequest, WorkPermissionRequirement,
            },
            work_context::{
                CurrentWorkSelection, WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact,
            },
        };
        use erpx_platform_shared_server::public::AssignmentId;
        use std::collections::BTreeSet;

        const NOW: i64 = 1_800_000_000_000;
        let user = UserId::new("user-1").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: None,
            admitted_access: WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact(PAIR_MANAGE_PERMISSION.into()),
                module: Some("identity_access".into()),
                destination: "installation-pairs/decide".into(),
                api: true,
            },
            selected_unit: None,
            selected_request: None,
            #[cfg(feature = "directory-ldaps")]
            directory_administration: None,
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: user.clone(),
            session_id: RecordId::new("session-1").unwrap(),
            selection: CurrentWorkSelection {
                workspace: WorkspaceLineageFact {
                    company_id: CompanyId::new("company-1").unwrap(),
                    branch_id: None,
                    department_id: None,
                    branch_slug: None,
                    department_slug: None,
                },
                assignment: WorkAssignmentFact {
                    id: AssignmentId::new("assignment-1").unwrap(),
                    user_id: user.clone(),
                    company_id: CompanyId::new("company-1").unwrap(),
                    role: "counter".into(),
                    modules: vec!["identity_access".into()],
                    scope_kind: WorkScopeKind::Holding,
                    scope_node_id: None,
                    version: 2,
                    valid_from: NOW - 1_000,
                    valid_until: NOW + 3_600_000,
                    revoked: false,
                },
                revision: 5,
                role_revision: 2,
                expires_at: NOW + 60_000,
            },
            beta: false,
            edition: PermissionEdition::Community,
            permissions: permissions.iter().map(|id| (*id).to_owned()).collect(),
            grantable_permissions: vec![],
            modules: vec!["identity_access".to_owned()],
            person_user_ids: BTreeSet::from([user]),
            person_id: None,
            principal_id: "principal-1".into(),
            identity_version: 3,
            hr_appointment_version: Some(2),
            emergency_until: None,
            expires_at: NOW + 60_000,
            command_iam: CommandIamMetadata {
                person_user_ids: vec![],
                emergency_until: None,
                role_revision: 2,
                identity_version: 3,
                permissions: permissions.iter().map(|id| (*id).to_owned()).collect(),
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".into(),
                person_id: None,
                fresh_until: None,
            },
        }
    }

    #[test]
    fn require_pair_manage_allows_only_pair_manage_holders() {
        let allowed = pair_manage_context(&[PAIR_MANAGE_PERMISSION]);
        require_pair_manage(&allowed).unwrap();
        let denied = pair_manage_context(&["pair.read"]);
        assert_eq!(
            code(&require_pair_manage(&denied).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn offline_grant_allows_only_fresh_granted_user_on_pair() {
        const NOW: i64 = 1_800_000_000_000;
        let mut pair = active();
        pair.expires_at = Some(NOW + 3_600_000);
        let context = pair_manage_context(&[PAIR_MANAGE_PERMISSION]);
        let grant = WorkflowOfflineGrant::issue(&context);
        require_offline_grant(&pair, Some(&grant), &context, NOW).unwrap();
        assert_eq!(
            code(&require_offline_grant(&pair, None, &context, NOW).unwrap_err()),
            "OFFLINE_GRANT_REQUIRED"
        );
        assert_eq!(
            code(
                &require_offline_grant(&pair, Some(&grant), &context, grant.expires_at)
                    .unwrap_err()
            ),
            "WORKFLOW_GRANT_EXPIRED"
        );
        let mut other = pair_manage_context(&[PAIR_MANAGE_PERMISSION]);
        other.user_id = UserId::new("user-2").unwrap();
        assert_eq!(
            code(&require_offline_grant(&pair, Some(&grant), &other, NOW).unwrap_err()),
            "WORKFLOW_AUTHORITY_CHANGED"
        );
        let mut foreign = grant.clone();
        foreign.company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(&require_offline_grant(&pair, Some(&foreign), &context, NOW).unwrap_err()),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
    }

    #[test]
    fn installation_signing_round_trip_and_denials() {
        let seed = [7u8; 32];
        let public_key = installation_public_key(&seed).unwrap();
        let payload = b"erpx-pair-handshake-propose-v1:pair-1";
        let signature = sign_installation_payload(&seed, payload).unwrap();
        assert!(verify_installation_signature(&public_key, payload, &signature));
        assert!(!verify_installation_signature(&public_key, b"tampered", &signature));
        let other_public_key = installation_public_key(&[9u8; 32]).unwrap();
        assert!(!verify_installation_signature(
            &other_public_key,
            payload,
            &signature
        ));
        let mut tampered = signature.clone();
        tampered[0] ^= 1;
        assert!(!verify_installation_signature(
            &public_key,
            payload,
            &tampered
        ));
        let skeleton_public = Sha256::digest(seed);
        assert_ne!(public_key.as_slice(), skeleton_public.as_slice());
        let expected_fingerprint = Sha256::digest(public_key)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(installation_fingerprint(&public_key), expected_fingerprint);
    }

    #[test]
    fn pair_app_permissions_are_defined_per_package() {
        assert_eq!(pair_app_permission_ids("pos"), Some(&["pos.sell"][..]));
        assert_eq!(pair_app_permission_ids("pms"), Some(&["pms.cashier"][..]));
        assert_eq!(
            pair_app_permission_ids("crm"),
            Some(&["module.crm.read"][..])
        );
        assert_eq!(pair_app_permission_ids("unknown"), None);
        let catalog = catalog();
        validate_pair_app_permissions(&catalog, "pos", &["pos.sell".to_owned()]).unwrap();
        validate_pair_app_permissions(&catalog, "pms", &["pms.cashier".to_owned()]).unwrap();
        validate_pair_app_permissions(&catalog, "crm", &["module.crm.read".to_owned()]).unwrap();
        assert_eq!(
            code(
                &validate_pair_app_permissions(&catalog, "pos", &["pms.cashier".to_owned()])
                    .unwrap_err()
            ),
            "PAIR_APP_PERMISSION_UNKNOWN"
        );
        assert_eq!(
            code(
                &validate_pair_app_permissions(&catalog, "unknown", &["pos.sell".to_owned()])
                    .unwrap_err()
            ),
            "PAIR_APP_PERMISSION_UNKNOWN"
        );
        assert_eq!(
            code(
                &validate_pair_app_permissions(&catalog, "pos", &["pos.charge".to_owned()])
                    .unwrap_err()
            ),
            "PAIR_APP_PERMISSION_UNKNOWN"
        );
    }

    #[test]
    fn revoked_and_foreign_and_duplicate_grants_admit_nothing() {
        let pair = active();
        let grants = vec![app_grant(
            "crm",
            &[PairDirection::Send],
            2,
            PairAppGrantState::Revoked,
        )];
        assert_eq!(
            code(&admits(&pair, &grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_GRANT_REVOKED"
        );
        let mut foreign = app_grant("crm", &[PairDirection::Send], 1, PairAppGrantState::Active);
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        assert_eq!(
            code(&admits(&pair, &[foreign], "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_GRANT_NOT_FOUND"
        );
        let duplicate = vec![
            app_grant("crm", &[PairDirection::Send], 1, PairAppGrantState::Active),
            app_grant("crm", &[PairDirection::Send], 1, PairAppGrantState::Active),
        ];
        assert_eq!(
            code(&admits(&pair, &duplicate, "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_GRANT_AMBIGUOUS"
        );
    }

    #[test]
    fn admits_requires_an_active_same_company_pair() {
        let grants = vec![app_grant(
            "crm",
            &[PairDirection::Send],
            1,
            PairAppGrantState::Active,
        )];
        assert_eq!(
            code(&admits(&proposed(), &grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
        let mut pair = active();
        pair.suspend(2).unwrap();
        assert_eq!(
            code(&admits(&pair, &grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "INSTALLATION_PAIR_SUSPENDED"
        );
        let mut pair = active();
        pair.detach(2, 500).unwrap();
        assert_eq!(
            code(&admits(&pair, &grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "INSTALLATION_PAIR_DETACHED"
        );
        let mut pair = active();
        pair.peer_company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(&admits(&pair, &grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
    }

    #[test]
    fn batch_upsert_creates_active_grants_that_admit() {
        let pair = active();
        let input = batch(
            vec![upsert(
                "crm",
                &[PairDirection::ReceiveReport, PairDirection::Send],
                0,
            )],
            empty_revision(&pair),
        );
        let outcome = apply_app_grant_batch(&pair, &[], &input, &catalog(), 300).unwrap();
        assert_eq!(outcome.grants.len(), 1);
        let grant = &outcome.grants[0];
        assert_eq!(grant.package_id, "crm");
        assert_eq!(grant.state, PairAppGrantState::Active);
        assert_eq!(grant.version, 1);
        assert_eq!(
            grant.directions,
            [PairDirection::Send, PairDirection::ReceiveReport]
        );
        assert_eq!(grant.grant_revision, outcome.revision);
        assert_eq!(outcome.revision.len(), 64);
        assert_ne!(outcome.revision, empty_revision(&pair));
        assert_eq!(
            pair_app_grant_revision(&pair.id, &outcome.grants).unwrap(),
            outcome.revision
        );
        admits(&pair, &outcome.grants, "crm", PairDirection::Send, 300).unwrap();
        admits(
            &pair,
            &outcome.grants,
            "crm",
            PairDirection::ReceiveReport,
            300,
        )
        .unwrap();
        assert_eq!(
            code(&admits(&pair, &outcome.grants, "crm", PairDirection::Transact, 300).unwrap_err()),
            "PAIR_APP_DIRECTION_DENIED"
        );
    }

    #[test]
    fn batch_stale_revision_is_denied() {
        let pair = active();
        let input = batch(
            vec![upsert("crm", &[PairDirection::Send], 0)],
            "d".repeat(64),
        );
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &input, &catalog(), 300).unwrap_err()),
            "PAIR_APP_GRANT_REVISION_STALE"
        );
    }

    #[test]
    fn batch_binds_only_to_an_active_pair() {
        let catalog = catalog();
        let input = batch(
            vec![upsert("crm", &[PairDirection::Send], 0)],
            empty_revision(&active()),
        );
        assert_eq!(
            code(&apply_app_grant_batch(&proposed(), &[], &input, &catalog, 300).unwrap_err()),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
        let mut pair = active();
        pair.suspend(2).unwrap();
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &input, &catalog, 300).unwrap_err()),
            "INSTALLATION_PAIR_SUSPENDED"
        );
        let mut pair = active();
        pair.revoke(2, 500).unwrap();
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &input, &catalog, 300).unwrap_err()),
            "INSTALLATION_PAIR_REVOKED"
        );
    }

    #[test]
    fn batch_revoke_leaves_sibling_grant_untouched() {
        let pair = active();
        let mut current = vec![
            app_grant("crm", &[PairDirection::Send], 1, PairAppGrantState::Active),
            app_grant(
                "pos",
                &[PairDirection::Transact],
                1,
                PairAppGrantState::Active,
            ),
        ];
        let stamped = pair_app_grant_revision(&pair.id, &current).unwrap();
        for grant in &mut current {
            grant.grant_revision = stamped.clone();
        }
        assert_eq!(
            pair_app_grant_revision(&pair.id, &current).unwrap(),
            stamped
        );
        let sibling = current[1].clone();
        let input = batch(
            vec![AppGrantChange::Revoke {
                package_id: "crm".to_owned(),
                expected_version: 1,
            }],
            stamped,
        );
        let outcome = apply_app_grant_batch(&pair, &current, &input, &catalog(), 300).unwrap();
        assert_eq!(outcome.grants.len(), 2);
        let revoked = &outcome.grants[0];
        assert_eq!(revoked.package_id, "crm");
        assert_eq!(revoked.state, PairAppGrantState::Revoked);
        assert_eq!(revoked.version, 2);
        assert_eq!(revoked.directions, [PairDirection::Send]);
        assert_eq!(revoked.grant_revision, outcome.revision);
        assert_eq!(outcome.grants[1], sibling);
        admits(&pair, &outcome.grants, "pos", PairDirection::Transact, 300).unwrap();
        assert_eq!(
            code(&admits(&pair, &outcome.grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_GRANT_REVOKED"
        );
    }

    #[test]
    fn pair_lifecycle_invariants() {
        let mut foreign = propose();
        foreign.peer_company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(&propose_pair(foreign).unwrap_err()),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );

        let mut pair = proposed();
        assert!(pair.state.is_pending());
        assert_eq!(PairState::parse("pending"), Some(pair.state));

        let mut self_decide = decide();
        self_decide.approver_person_id = "person-initiator".to_owned();
        assert_eq!(
            code(&pair.activate(&self_decide, 200).unwrap_err()),
            "INSTALLATION_PAIR_SELF_APPROVAL_FORBIDDEN"
        );
        assert!(pair.state.is_pending());

        let mut stale_decide = decide();
        stale_decide.peer_grant_revision = "d".repeat(64);
        assert_eq!(
            code(&pair.activate(&stale_decide, 200).unwrap_err()),
            "INSTALLATION_PAIR_GRANT_REVISION_MISMATCH"
        );

        let mut stale_version = decide();
        stale_version.expected_version = 99;
        assert_eq!(
            code(&pair.activate(&stale_version, 200).unwrap_err()),
            "INSTALLATION_PAIR_REVISION_STALE"
        );
        assert!(pair.state.is_pending());

        pair.activate(&decide(), 200).unwrap();
        assert_eq!(pair.state, PairState::Active);

        let mut current = vec![
            app_grant("crm", &[PairDirection::Send], 1, PairAppGrantState::Active),
            app_grant(
                "pos",
                &[PairDirection::Transact],
                1,
                PairAppGrantState::Active,
            ),
        ];
        let stamped = pair_app_grant_revision(&pair.id, &current).unwrap();
        for grant in &mut current {
            grant.grant_revision = stamped.clone();
        }
        let sibling = current[1].clone();

        let stale_batch = batch(
            vec![AppGrantChange::Revoke {
                package_id: "crm".to_owned(),
                expected_version: 1,
            }],
            "d".repeat(64),
        );
        assert_eq!(
            code(
                &apply_app_grant_batch(&pair, &current, &stale_batch, &catalog(), 300).unwrap_err()
            ),
            "PAIR_APP_GRANT_REVISION_STALE"
        );

        let revoke_batch = batch(
            vec![AppGrantChange::Revoke {
                package_id: "crm".to_owned(),
                expected_version: 1,
            }],
            stamped,
        );
        let outcome =
            apply_app_grant_batch(&pair, &current, &revoke_batch, &catalog(), 300).unwrap();
        assert_eq!(outcome.grants[0].state, PairAppGrantState::Revoked);
        assert_eq!(outcome.grants[1], sibling);
        admits(&pair, &outcome.grants, "pos", PairDirection::Transact, 300).unwrap();
        assert_eq!(
            code(&admits(&pair, &outcome.grants, "crm", PairDirection::Send, 300).unwrap_err()),
            "PAIR_APP_GRANT_REVOKED"
        );

        pair.revoke(2, 500).unwrap();
        assert_eq!(pair.state, PairState::Revoked);
        assert!(pair.state.is_terminal());
        assert_eq!(
            code(&pair.require_active().unwrap_err()),
            "INSTALLATION_PAIR_REVOKED"
        );

        let mut detached = active();
        detached.detach(2, 500).unwrap();
        assert_eq!(detached.state, PairState::Detached);
        assert!(detached.state.is_terminal());
        assert_eq!(
            code(&detached.require_active().unwrap_err()),
            "INSTALLATION_PAIR_DETACHED"
        );
    }

    #[test]
    fn batch_checks_versions_and_revoke_targets() {
        let pair = active();
        let current = vec![app_grant(
            "crm",
            &[PairDirection::Send],
            1,
            PairAppGrantState::Active,
        )];
        let revision_now = pair_app_grant_revision(&pair.id, &current).unwrap();
        let catalog = catalog();
        let stale = batch(
            vec![upsert("crm", &[PairDirection::Transact], 0)],
            revision_now.clone(),
        );
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &current, &stale, &catalog, 300).unwrap_err()),
            "PAIR_APP_GRANT_VERSION_STALE"
        );
        let updated = batch(
            vec![upsert("crm", &[PairDirection::Transact], 1)],
            revision_now.clone(),
        );
        let outcome = apply_app_grant_batch(&pair, &current, &updated, &catalog, 300).unwrap();
        assert_eq!(outcome.grants[0].version, 2);
        assert_eq!(outcome.grants[0].directions, [PairDirection::Transact]);
        let missing = batch(
            vec![AppGrantChange::Revoke {
                package_id: "pos".to_owned(),
                expected_version: 0,
            }],
            revision_now.clone(),
        );
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &current, &missing, &catalog, 300).unwrap_err()),
            "PAIR_APP_GRANT_NOT_FOUND"
        );
        let revoked_current = vec![app_grant(
            "crm",
            &[PairDirection::Send],
            2,
            PairAppGrantState::Revoked,
        )];
        let revoked_revision = pair_app_grant_revision(&pair.id, &revoked_current).unwrap();
        let again = batch(
            vec![AppGrantChange::Revoke {
                package_id: "crm".to_owned(),
                expected_version: 2,
            }],
            revoked_revision,
        );
        assert_eq!(
            code(
                &apply_app_grant_batch(&pair, &revoked_current, &again, &catalog, 300).unwrap_err()
            ),
            "PAIR_APP_GRANT_REVOKED"
        );
    }

    #[test]
    fn batch_rejects_unknown_and_preview_permission_refs() {
        let pair = active();
        let catalog = catalog();
        for permission_id in ["crm.unknown", "crm.preview"] {
            let input = batch(
                vec![AppGrantChange::Upsert {
                    package_id: "crm".to_owned(),
                    directions: vec![PairDirection::Send],
                    permission_ids: vec![permission_id.to_owned()],
                    expected_version: 0,
                }],
                empty_revision(&pair),
            );
            assert_eq!(
                code(&apply_app_grant_batch(&pair, &[], &input, &catalog, 300).unwrap_err()),
                "PAIR_APP_PERMISSION_UNKNOWN"
            );
        }
        validate_permission_refs(&catalog, &["module.crm.read".to_owned()]).unwrap();
        validate_permission_refs(&catalog, &[]).unwrap();
    }

    #[test]
    fn batch_rejects_permissions_outside_the_pilot_registry() {
        let pair = active();
        let catalog = catalog();
        for (package_id, permission_id) in [
            ("pos", "pos.charge"),
            ("crm", "pos.sell"),
            ("finance", "pos.sell"),
        ] {
            let input = batch(
                vec![AppGrantChange::Upsert {
                    package_id: package_id.to_owned(),
                    directions: vec![PairDirection::Send],
                    permission_ids: vec![permission_id.to_owned()],
                    expected_version: 0,
                }],
                empty_revision(&pair),
            );
            assert_eq!(
                code(&apply_app_grant_batch(&pair, &[], &input, &catalog, 300).unwrap_err()),
                "PAIR_APP_PERMISSION_UNKNOWN"
            );
        }
        let input = batch(
            vec![upsert("pos", &[PairDirection::Transact], 0)],
            empty_revision(&pair),
        );
        let outcome = apply_app_grant_batch(&pair, &[], &input, &catalog, 300).unwrap();
        assert_eq!(outcome.grants[0].permission_ids, ["pos.sell"]);
        let mut legacy = app_grant("crm", &[PairDirection::Send], 1, PairAppGrantState::Active);
        legacy.permission_ids = vec!["crm.read".to_owned()];
        let stamped = pair_app_grant_revision(&pair.id, &[legacy.clone()]).unwrap();
        legacy.grant_revision = stamped.clone();
        let revoke = batch(
            vec![AppGrantChange::Revoke {
                package_id: "crm".to_owned(),
                expected_version: 1,
            }],
            stamped,
        );
        let outcome = apply_app_grant_batch(&pair, &[legacy], &revoke, &catalog, 300).unwrap();
        assert_eq!(outcome.grants[0].state, PairAppGrantState::Revoked);
    }

    #[test]
    fn batch_without_permission_refs_admits_by_direction() {
        let pair = active();
        let input = batch(
            vec![AppGrantChange::Upsert {
                package_id: "crm".to_owned(),
                directions: vec![PairDirection::Send],
                permission_ids: Vec::new(),
                expected_version: 0,
            }],
            empty_revision(&pair),
        );
        let outcome = apply_app_grant_batch(&pair, &[], &input, &catalog(), 300).unwrap();
        assert!(outcome.grants[0].permission_ids.is_empty());
        admits(&pair, &outcome.grants, "crm", PairDirection::Send, 300).unwrap();
    }

    #[test]
    fn malformed_batches_and_grants_are_invalid() {
        let pair = active();
        let catalog = catalog();
        let empty = batch(vec![upsert("crm", &[], 0)], empty_revision(&pair));
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &empty, &catalog, 300).unwrap_err()),
            "PAIR_APP_GRANT_INVALID"
        );
        let duplicate = batch(
            vec![
                upsert("crm", &[PairDirection::Send], 0),
                upsert("crm", &[PairDirection::Transact], 0),
            ],
            empty_revision(&pair),
        );
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &duplicate, &catalog, 300).unwrap_err()),
            "PAIR_APP_GRANT_INVALID"
        );
        let mut bad_key = batch(
            vec![upsert("crm", &[PairDirection::Send], 0)],
            empty_revision(&pair),
        );
        bad_key.idempotency_key = "short".to_owned();
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &bad_key, &catalog, 300).unwrap_err()),
            "PAIR_APP_GRANT_INVALID"
        );
        let mut bad_revision = batch(
            vec![upsert("crm", &[PairDirection::Send], 0)],
            empty_revision(&pair),
        );
        bad_revision.expected_revision = "not-hex".to_owned();
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &bad_revision, &catalog, 300).unwrap_err()),
            "PAIR_APP_GRANT_INVALID"
        );
        let mut wrong_pair = batch(
            vec![upsert("crm", &[PairDirection::Send], 0)],
            empty_revision(&pair),
        );
        wrong_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert_eq!(
            code(&apply_app_grant_batch(&pair, &[], &wrong_pair, &catalog, 300).unwrap_err()),
            "PAIR_APP_GRANT_INVALID"
        );
        let mut row = app_grant("crm", &[], 1, PairAppGrantState::Active);
        assert_eq!(code(&row.validate().unwrap_err()), "PAIR_APP_GRANT_INVALID");
        row.directions = vec![PairDirection::Send, PairDirection::Send];
        assert_eq!(code(&row.validate().unwrap_err()), "PAIR_APP_GRANT_INVALID");
        row.directions = vec![PairDirection::Send];
        row.grant_revision = "not-hex".to_owned();
        assert_eq!(code(&row.validate().unwrap_err()), "PAIR_APP_GRANT_INVALID");
    }

    #[test]
    fn revision_ignores_grants_of_other_pairs() {
        let pair = active();
        let mut foreign = app_grant(
            "pos",
            &[PairDirection::Transact],
            1,
            PairAppGrantState::Active,
        );
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        assert_eq!(
            pair_app_grant_revision(&pair.id, &[foreign]).unwrap(),
            empty_revision(&pair)
        );
        let outcome = apply_app_grant_batch(
            &pair,
            &[app_grant(
                "pos",
                &[PairDirection::Transact],
                1,
                PairAppGrantState::Active,
            )],
            &batch(
                vec![upsert("crm", &[PairDirection::Send], 0)],
                pair_app_grant_revision(
                    &pair.id,
                    &[app_grant(
                        "pos",
                        &[PairDirection::Transact],
                        1,
                        PairAppGrantState::Active,
                    )],
                )
                .unwrap(),
            ),
            &catalog(),
            300,
        )
        .unwrap();
        assert_eq!(outcome.grants.len(), 2);
        assert!(outcome.grants.iter().all(|grant| grant.pair_id == pair.id));
    }

    #[test]
    fn direction_and_grant_state_round_trip_db_strings() {
        for direction in [
            PairDirection::Send,
            PairDirection::ReceiveReport,
            PairDirection::Transact,
        ] {
            assert_eq!(PairDirection::parse(direction.as_str()), Some(direction));
        }
        assert_eq!(PairDirection::parse("receive-report"), None);
        assert_eq!(PairDirection::parse("read"), None);
        for state in [PairAppGrantState::Active, PairAppGrantState::Revoked] {
            assert_eq!(PairAppGrantState::parse(state.as_str()), Some(state));
        }
        assert_eq!(PairAppGrantState::parse("inactive"), None);
    }

    #[test]
    fn batch_digest_is_stable_for_the_same_payload() {
        let input = batch(
            vec![upsert("crm", &[PairDirection::Send], 0)],
            "e".repeat(64),
        );
        let digest = app_grant_batch_digest(&input).unwrap();
        assert_eq!(digest.len(), 64);
        assert_eq!(app_grant_batch_digest(&input).unwrap(), digest);
        let mut changed = input.clone();
        changed.changes[0] = upsert("crm", &[PairDirection::Transact], 0);
        assert_ne!(app_grant_batch_digest(&changed).unwrap(), digest);
    }

    fn fresh_policy(until: i64) -> FieldSharingPolicy {
        let mut row = policy(SharingDisposition::Shareable, "customer.phone");
        row.fresh_until = Some(until);
        row
    }

    fn access(
        disposition: FieldDisposition,
        can_read: bool,
        can_write: bool,
        can_export: bool,
    ) -> FieldAccess {
        FieldAccess {
            disposition,
            can_read,
            can_write,
            can_export,
        }
    }

    fn ranged(min: i64, max: i64) -> FieldAccess {
        access(FieldDisposition::Ranged { min, max }, true, true, true)
    }

    #[test]
    fn locked_field_rejects_every_write() {
        let pair = active();
        let row = fresh_policy(2_000);
        let locked = access(FieldDisposition::Locked, true, true, true);
        for value in [2_100, 2_500, 0, -1] {
            assert_eq!(
                code(
                    &admit_field_write(&pair, &row, &locked, value, &revision(), 200).unwrap_err()
                ),
                "FIELD_SHARING_LOCKED"
            );
        }
        admit_field_read(&pair, &row, &locked, &revision(), 200).unwrap();
        admit_field_export(&pair, &row, &locked, &revision(), 200).unwrap();
    }

    #[test]
    fn ranged_field_admits_only_in_range_values() {
        let pair = active();
        let row = fresh_policy(2_000);
        let rule = ranged(2_000, 3_000);
        for value in [2_000, 2_500, 3_000] {
            admit_field_write(&pair, &row, &rule, value, &revision(), 200).unwrap();
        }
        for value in [1_999, 3_001, 3_500] {
            assert_eq!(
                code(&admit_field_write(&pair, &row, &rule, value, &revision(), 200).unwrap_err()),
                "FIELD_SHARING_VALUE_OUT_OF_RANGE"
            );
        }
    }

    #[test]
    fn delegated_field_admits_only_in_range_at_the_current_revision() {
        let pair = active();
        let row = fresh_policy(2_000);
        let rule = access(
            FieldDisposition::Delegated {
                min: 2_000,
                max: 3_000,
            },
            true,
            true,
            true,
        );
        admit_field_write(&pair, &row, &rule, 2_500, &revision(), 200).unwrap();
        assert_eq!(
            code(&admit_field_write(&pair, &row, &rule, 2_500, &"d".repeat(64), 200).unwrap_err()),
            "FIELD_SHARING_POLICY_STALE"
        );
        let mut superseded = fresh_policy(2_000);
        superseded.grant_revision = "d".repeat(64);
        assert_eq!(
            code(
                &admit_field_write(&pair, &superseded, &rule, 2_500, &"d".repeat(64), 200)
                    .unwrap_err()
            ),
            "FIELD_SHARING_POLICY_STALE"
        );
        assert_eq!(
            code(&admit_field_write(&pair, &row, &rule, 3_500, &revision(), 200).unwrap_err()),
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
    }

    #[test]
    fn inverted_range_is_an_invalid_disposition() {
        let pair = active();
        let row = fresh_policy(2_000);
        for rule in [
            ranged(3_000, 2_000),
            access(
                FieldDisposition::Delegated {
                    min: 3_000,
                    max: 2_000,
                },
                true,
                true,
                true,
            ),
        ] {
            assert_eq!(
                code(&rule.validate().unwrap_err()),
                "FIELD_DISPOSITION_INVALID"
            );
            assert_eq!(
                code(&admit_field_write(&pair, &row, &rule, 2_500, &revision(), 200).unwrap_err()),
                "FIELD_DISPOSITION_INVALID"
            );
        }
        assert_eq!(FieldDisposition::Locked.as_str(), "locked");
        assert_eq!(
            FieldDisposition::Ranged { min: 0, max: 1 }.as_str(),
            "ranged"
        );
        assert_eq!(
            FieldDisposition::Delegated { min: 0, max: 1 }.as_str(),
            "delegated"
        );
    }

    #[test]
    fn read_write_export_flags_are_never_inferred_from_each_other() {
        let pair = active();
        let row = fresh_policy(2_000);
        for can_read in [false, true] {
            for can_write in [false, true] {
                for can_export in [false, true] {
                    let rule = access(
                        FieldDisposition::Ranged {
                            min: 2_000,
                            max: 3_000,
                        },
                        can_read,
                        can_write,
                        can_export,
                    );
                    let read = admit_field_read(&pair, &row, &rule, &revision(), 200);
                    assert_eq!(read.is_ok(), can_read);
                    if !can_read {
                        assert_eq!(code(&read.unwrap_err()), "FIELD_SHARING_READ_DENIED");
                    }
                    let write = admit_field_write(&pair, &row, &rule, 2_500, &revision(), 200);
                    assert_eq!(write.is_ok(), can_write);
                    if !can_write {
                        assert_eq!(code(&write.unwrap_err()), "FIELD_SHARING_WRITE_DENIED");
                    }
                    let export = admit_field_export(&pair, &row, &rule, &revision(), 200);
                    assert_eq!(export.is_ok(), can_export);
                    if !can_export {
                        assert_eq!(code(&export.unwrap_err()), "FIELD_SHARING_EXPORT_DENIED");
                    }
                }
            }
        }
    }

    #[test]
    fn t1_write_in_range_under_the_then_fresh_range_stands() {
        let pair = active();
        let row = fresh_policy(2_000);
        admit_field_write(
            &pair,
            &row,
            &ranged(2_000, 3_000),
            2_100,
            &revision(),
            1_010,
        )
        .unwrap();
    }

    #[test]
    fn t2_known_out_of_range_write_is_rejected_immediately() {
        let pair = active();
        let row = fresh_policy(2_000);
        assert_eq!(
            code(
                &admit_field_write(
                    &pair,
                    &row,
                    &ranged(2_300, 3_000),
                    2_100,
                    &revision(),
                    1_030
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
    }

    #[test]
    fn t2_unknown_new_range_is_decided_on_the_most_recent_fresh_range() {
        let pair = active();
        let row = fresh_policy(2_000);
        admit_field_write(
            &pair,
            &row,
            &ranged(2_000, 3_000),
            2_100,
            &revision(),
            1_030,
        )
        .unwrap();
    }

    fn delegated(policy: FieldSharingPolicy, access: FieldAccess) -> DelegatedAccess {
        DelegatedAccess { policy, access }
    }

    fn admit_freshest(
        pair: &InstallationPair,
        candidates: &[DelegatedAccess],
        tombstones: &[FieldRevocationTombstone],
        value: i64,
        now: i64,
    ) -> Result<(), BusinessError> {
        admit_field_write_most_recent_fresh(
            pair,
            candidates,
            tombstones,
            &key("customer.phone"),
            value,
            &revision(),
            now,
        )
    }

    #[test]
    fn most_recent_fresh_range_decides_over_older_range() {
        let pair = active();
        let mut newer = fresh_policy(2_000);
        newer.version = 2;
        newer.effective_at = 300;
        let candidates = vec![
            delegated(fresh_policy(2_000), ranged(2_000, 3_000)),
            delegated(newer, ranged(2_300, 3_000)),
        ];
        assert_eq!(
            code(&admit_freshest(&pair, &candidates, &[], 2_100, 1_030).unwrap_err()),
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
        admit_freshest(&pair, &candidates, &[], 2_500, 1_030).unwrap();
        let mut reversed = candidates;
        reversed.reverse();
        assert_eq!(
            code(&admit_freshest(&pair, &reversed, &[], 2_100, 1_030).unwrap_err()),
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
    }

    #[test]
    fn known_out_of_range_delegated_value_is_rejected_immediately() {
        let pair = active();
        let mut newer = fresh_policy(2_000);
        newer.version = 2;
        newer.effective_at = 300;
        let candidates = vec![delegated(
            newer,
            access(
                FieldDisposition::Delegated {
                    min: 2_300,
                    max: 3_000,
                },
                true,
                true,
                true,
            ),
        )];
        for value in [2_100, 3_500] {
            assert_eq!(
                code(&admit_freshest(&pair, &candidates, &[], value, 1_030).unwrap_err()),
                "FIELD_SHARING_VALUE_OUT_OF_RANGE"
            );
        }
        admit_freshest(&pair, &candidates, &[], 2_300, 1_030).unwrap();
        admit_freshest(&pair, &candidates, &[], 3_000, 1_030).unwrap();
    }

    #[test]
    fn revocation_reverts_to_locked_on_next_contact() {
        let pair = active();
        let base = fresh_policy(2_000);
        let tombstone = tombstone_for(&base);
        let candidates = vec![delegated(base.clone(), ranged(2_000, 3_000))];
        assert_eq!(
            code(
                &admit_freshest(&pair, &candidates, &[tombstone.clone()], 2_500, 499)
                    .unwrap_err()
            ),
            "FIELD_SHARING_LOCKED"
        );
        let mut successor = base;
        successor.version = 2;
        successor.effective_at = 400;
        let candidates = vec![delegated(successor, ranged(2_000, 3_000))];
        admit_freshest(&pair, &candidates, &[tombstone], 2_500, 499).unwrap();
    }

    #[test]
    fn expired_or_unbounded_range_is_not_the_most_recent_fresh_range() {
        let pair = active();
        let mut newer = fresh_policy(400);
        newer.version = 2;
        newer.effective_at = 300;
        let candidates = vec![
            delegated(fresh_policy(2_000), ranged(2_000, 3_000)),
            delegated(newer, ranged(2_300, 3_000)),
        ];
        admit_freshest(&pair, &candidates, &[], 2_100, 500).unwrap();
        let expired = vec![delegated(fresh_policy(400), ranged(2_000, 3_000))];
        assert_eq!(
            code(&admit_freshest(&pair, &expired, &[], 2_100, 500).unwrap_err()),
            "FIELD_SHARING_POLICY_EXPIRED"
        );
        let mut unbounded_row = policy(SharingDisposition::Shareable, "customer.phone");
        unbounded_row.fresh_until = None;
        let unbounded = vec![delegated(unbounded_row, ranged(2_000, 3_000))];
        assert_eq!(
            code(&admit_freshest(&pair, &unbounded, &[], 2_100, 500).unwrap_err()),
            "FIELD_SHARING_POLICY_INVALID"
        );
        assert_eq!(
            code(
                &admit_field_write_most_recent_fresh(
                    &pair,
                    &unbounded,
                    &[],
                    &key("customer.email"),
                    2_100,
                    &revision(),
                    500,
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_NOT_REGISTERED"
        );
    }

    #[test]
    fn newer_fresh_range_at_stale_revision_is_not_skipped() {
        let pair = active();
        let mut newer = fresh_policy(2_000);
        newer.version = 2;
        newer.effective_at = 300;
        newer.grant_revision = "c".repeat(64);
        let candidates = vec![
            delegated(fresh_policy(2_000), ranged(2_000, 3_000)),
            delegated(newer, ranged(2_300, 3_000)),
        ];
        assert_eq!(
            code(&admit_freshest(&pair, &candidates, &[], 2_100, 1_030).unwrap_err()),
            "FIELD_SHARING_POLICY_STALE"
        );
    }

    #[test]
    fn expired_fresh_until_stops_writes_reads_and_exports() {
        let pair = active();
        let row = fresh_policy(500);
        let rule = ranged(2_000, 3_000);
        admit_field_write(&pair, &row, &rule, 2_500, &revision(), 499).unwrap();
        admit_field_read(&pair, &row, &rule, &revision(), 499).unwrap();
        admit_field_export(&pair, &row, &rule, &revision(), 499).unwrap();
        for now in [500, 501] {
            assert_eq!(
                code(&admit_field_write(&pair, &row, &rule, 2_500, &revision(), now).unwrap_err()),
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                code(&admit_field_read(&pair, &row, &rule, &revision(), now).unwrap_err()),
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                code(&admit_field_export(&pair, &row, &rule, &revision(), now).unwrap_err()),
                "FIELD_SHARING_POLICY_EXPIRED"
            );
        }
    }

    #[test]
    fn expired_fresh_until_stops_sharing_decisions() {
        let pair = active();
        let mut masked = fresh_policy(500);
        masked.sharing = SharingDisposition::ShareableMasked;
        for (row, expected) in [
            (fresh_policy(500), SharingDecision::Share),
            (masked, SharingDecision::ShareMasked),
        ] {
            assert_eq!(
                decide_field_sharing(
                    &pair,
                    &[row.clone()],
                    &key("customer.phone"),
                    "contact",
                    &revision(),
                    499
                )
                .unwrap(),
                expected
            );
            for now in [500, 501] {
                assert_eq!(
                    code(
                        &decide_field_sharing(
                            &pair,
                            &[row.clone()],
                            &key("customer.phone"),
                            "contact",
                            &revision(),
                            now
                        )
                        .unwrap_err()
                    ),
                    "FIELD_SHARING_POLICY_EXPIRED"
                );
            }
        }
        let mut pair = active();
        pair.expires_at = None;
        let mut open = fresh_policy(500);
        open.fresh_until = None;
        for now in [499, 999_999] {
            assert_eq!(
                code(
                    &decide_field_sharing(
                        &pair,
                        &[open.clone()],
                        &key("customer.phone"),
                        "contact",
                        &revision(),
                        now
                    )
                    .unwrap_err()
                ),
                "FIELD_SHARING_POLICY_INVALID"
            );
            assert_eq!(
                code(
                    &admit_field_write(
                        &pair,
                        &open,
                        &ranged(2_000, 3_000),
                        2_500,
                        &revision(),
                        now
                    )
                    .unwrap_err()
                ),
                "FIELD_SHARING_POLICY_INVALID"
            );
        }
    }

    #[test]
    fn expired_pair_stops_share_write_read_and_export() {
        let mut pair = active();
        pair.expires_at = Some(1_000);
        let row = fresh_policy(2_000);
        let rule = ranged(2_000, 3_000);
        decide_field_sharing(
            &pair,
            &[row.clone()],
            &key("customer.phone"),
            "contact",
            &revision(),
            999,
        )
        .unwrap();
        admit_field_write(&pair, &row, &rule, 2_500, &revision(), 999).unwrap();
        admit_field_read(&pair, &row, &rule, &revision(), 999).unwrap();
        admit_field_export(&pair, &row, &rule, &revision(), 999).unwrap();
        for now in [1_000, 1_001] {
            assert_eq!(
                code(
                    &decide_field_sharing(
                        &pair,
                        &[row.clone()],
                        &key("customer.phone"),
                        "contact",
                        &revision(),
                        now
                    )
                    .unwrap_err()
                ),
                "INSTALLATION_PAIR_EXPIRED"
            );
            assert_eq!(
                code(
                    &admit_field_write(&pair, &row, &rule, 2_500, &revision(), now)
                        .unwrap_err()
                ),
                "INSTALLATION_PAIR_EXPIRED"
            );
            assert_eq!(
                code(&admit_field_read(&pair, &row, &rule, &revision(), now).unwrap_err()),
                "INSTALLATION_PAIR_EXPIRED"
            );
            assert_eq!(
                code(&admit_field_export(&pair, &row, &rule, &revision(), now).unwrap_err()),
                "INSTALLATION_PAIR_EXPIRED"
            );
        }
        let grants = vec![app_grant(
            "crm",
            &[PairDirection::Send],
            1,
            PairAppGrantState::Active,
        )];
        admits(&pair, &grants, "crm", PairDirection::Send, 999).unwrap();
        let input = batch(
            vec![upsert("crm", &[PairDirection::Send], 0)],
            empty_revision(&pair),
        );
        apply_app_grant_batch(&pair, &[], &input, &catalog(), 999).unwrap();
        for now in [1_000, 1_001] {
            assert_eq!(
                code(&admits(&pair, &grants, "crm", PairDirection::Send, now).unwrap_err()),
                "INSTALLATION_PAIR_EXPIRED"
            );
            assert_eq!(
                code(&apply_app_grant_batch(&pair, &[], &input, &catalog(), now).unwrap_err()),
                "INSTALLATION_PAIR_EXPIRED"
            );
        }
    }

    #[test]
    fn evaluators_inherit_active_and_same_company_pair_checks() {
        let row = fresh_policy(2_000);
        let rule = ranged(2_000, 3_000);
        assert_eq!(
            code(
                &admit_field_write(&proposed(), &row, &rule, 2_500, &revision(), 200).unwrap_err()
            ),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
        let mut pair = active();
        pair.suspend(2).unwrap();
        assert_eq!(
            code(&admit_field_read(&pair, &row, &rule, &revision(), 200).unwrap_err()),
            "INSTALLATION_PAIR_SUSPENDED"
        );
        let mut pair = active();
        pair.peer_company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(&admit_field_write(&pair, &row, &rule, 2_500, &revision(), 200).unwrap_err()),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        assert_eq!(
            code(&admit_field_read(&pair, &row, &rule, &revision(), 200).unwrap_err()),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        assert_eq!(
            code(&admit_field_export(&pair, &row, &rule, &revision(), 200).unwrap_err()),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
    }

    #[test]
    fn evaluators_refuse_policies_of_another_pair() {
        let pair = active();
        let mut foreign = fresh_policy(2_000);
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        let rule = ranged(2_000, 3_000);
        assert_eq!(
            code(&admit_field_write(&pair, &foreign, &rule, 2_500, &revision(), 200).unwrap_err()),
            "FIELD_SHARING_NOT_REGISTERED"
        );
        assert_eq!(
            code(&admit_field_read(&pair, &foreign, &rule, &revision(), 200).unwrap_err()),
            "FIELD_SHARING_NOT_REGISTERED"
        );
    }

    fn cmd_field(field_id: &str, value: i64, masked: bool) -> ProjectedField<i64> {
        ProjectedField {
            key: key(field_id),
            value,
            masked,
        }
    }

    fn envelope() -> CommandEnvelope {
        CommandEnvelope {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: "e".repeat(64),
            grant_revision: revision(),
            prepared_at: 200,
            fields: vec![cmd_field("customer.phone", 1500, false)],
            target: None,
        }
    }

    fn intent() -> CommandIntent {
        CommandIntent {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: "e".repeat(64),
            grant_revision: revision(),
            prepared_at: 200,
            sent_at: None,
            fields: vec![cmd_field("customer.phone", 1500, false)],
            target: None,
        }
    }

    fn receipt() -> CommandReceipt {
        CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: "e".repeat(64),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        }
    }

    #[test]
    fn six_command_statuses_are_distinct_and_round_trip() {
        for status in [
            CommandStatus::NotYetSent,
            CommandStatus::AwaitingOutcome,
            CommandStatus::Denied,
            CommandStatus::Partial,
            CommandStatus::Confirmed,
            CommandStatus::Conflicted,
        ] {
            assert_eq!(CommandStatus::parse(status.as_str()), Some(status));
        }
        assert_eq!(CommandStatus::parse("awaiting-outcome"), None);
        let mut strings = Vec::new();
        for status in [
            CommandStatus::NotYetSent,
            CommandStatus::AwaitingOutcome,
            CommandStatus::Denied,
            CommandStatus::Partial,
            CommandStatus::Confirmed,
            CommandStatus::Conflicted,
        ] {
            strings.push(status.as_str());
        }
        strings.sort_unstable();
        strings.dedup();
        assert_eq!(strings.len(), 6);
        assert_eq!(CommandStatus::AwaitingOutcome.as_str(), "awaiting_outcome");
        assert_eq!(CommandStatus::NotYetSent.as_str(), "not_yet_sent");
    }

    #[test]
    fn receipt_outcomes_map_to_the_same_named_status() {
        for (outcome, status) in [
            (ReceiptOutcome::Confirmed, CommandStatus::Confirmed),
            (ReceiptOutcome::Denied, CommandStatus::Denied),
            (ReceiptOutcome::Partial, CommandStatus::Partial),
            (ReceiptOutcome::Conflicted, CommandStatus::Conflicted),
        ] {
            assert_eq!(ReceiptOutcome::parse(outcome.as_str()), Some(outcome));
            assert_eq!(outcome.status(), status);
            let mut row = receipt();
            row.outcome = outcome;
            assert_eq!(row.status(), status);
        }
        assert_eq!(ReceiptOutcome::parse("awaiting_outcome"), None);
        assert_eq!(ReceiptOutcome::parse("not_yet_sent"), None);
    }

    #[test]
    fn payload_hash_is_stable_order_insensitive_and_payload_sensitive() {
        let pair_id = RecordId::new("pair-1").unwrap();
        let fields = vec![
            cmd_field("customer.phone", 1500, false),
            cmd_field("customer.email", 2, false),
        ];
        let hash =
            command_payload_hash(&pair_id, "pos", "charge_to_room", "charge", &fields).unwrap();
        assert_eq!(hash.len(), 64);
        let reordered = vec![fields[1].clone(), fields[0].clone()];
        assert_eq!(
            command_payload_hash(&pair_id, "pos", "charge_to_room", "charge", &reordered).unwrap(),
            hash
        );
        let changed_value = vec![
            cmd_field("customer.phone", 1400, false),
            cmd_field("customer.email", 2, false),
        ];
        assert_ne!(
            command_payload_hash(&pair_id, "pos", "charge_to_room", "charge", &changed_value)
                .unwrap(),
            hash
        );
        let masked = vec![
            cmd_field("customer.phone", 1500, true),
            cmd_field("customer.email", 2, false),
        ];
        assert_ne!(
            command_payload_hash(&pair_id, "pos", "charge_to_room", "charge", &masked).unwrap(),
            hash
        );
        assert_eq!(
            code(
                &command_payload_hash(&pair_id, "pos", "charge_to_room", "charge", &[])
                    .unwrap_err()
            ),
            "PAIR_COMMAND_INVALID"
        );
    }

    #[test]
    fn envelope_intent_and_receipt_validation_rejects_malformed_identity() {
        envelope().validate().unwrap();
        intent().validate().unwrap();
        receipt().validate().unwrap();
        let mut bad = envelope();
        bad.payload_hash = "not-hex".to_owned();
        assert_eq!(code(&bad.validate().unwrap_err()), "PAIR_COMMAND_INVALID");
        let mut bad = envelope();
        bad.command_id = "cmd 0001".to_owned();
        assert_eq!(code(&bad.validate().unwrap_err()), "PAIR_COMMAND_INVALID");
        let mut bad = envelope();
        bad.fields = Vec::new();
        assert_eq!(code(&bad.validate().unwrap_err()), "PAIR_COMMAND_INVALID");
        let mut bad_intent = intent();
        bad_intent.sent_at = Some(0);
        assert_eq!(
            code(&bad_intent.validate().unwrap_err()),
            "PAIR_COMMAND_INVALID"
        );
        let mut bad_receipt = receipt();
        bad_receipt.checked_at = 249;
        assert_eq!(
            code(&bad_receipt.validate().unwrap_err()),
            "PAIR_COMMAND_INVALID"
        );
        let mut bad_receipt = receipt();
        bad_receipt.reason = Some("two words".to_owned());
        assert_eq!(
            code(&bad_receipt.validate().unwrap_err()),
            "PAIR_COMMAND_INVALID"
        );
        let mut bad_input = CommandInput {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            fields: vec![(key("customer.phone"), 1500)],
            target: None,
        };
        bad_input.validate().unwrap();
        bad_input.fields.push((key("customer.phone"), 1));
        assert_eq!(
            code(&bad_input.validate().unwrap_err()),
            "PAIR_COMMAND_INVALID"
        );
    }

    #[test]
    fn intent_without_a_send_attempt_is_not_yet_sent_and_with_one_awaits_outcome() {
        let mut row = intent();
        assert_eq!(row.status_without_receipt(), CommandStatus::NotYetSent);
        row.sent_at = Some(210);
        assert_eq!(row.status_without_receipt(), CommandStatus::AwaitingOutcome);
        assert_eq!(row.envelope().command_id, "cmd-0001");
        row.envelope().validate().unwrap();
    }

    fn tombstone_for(candidate: &FieldSharingPolicy) -> FieldRevocationTombstone {
        FieldRevocationTombstone::for_field(
            candidate,
            "person-peer",
            "withdrawn",
            300,
            CentralCopyRetention::RevokeCentralCopy,
            false,
        )
        .unwrap()
    }

    #[test]
    fn most_recent_fresh_default_applies_only_without_exact_candidate() {
        let pair = active();
        let mut default = fresh_policy(2_000);
        default.field_id = DEFAULT_FIELD_ID.to_owned();
        let fallback = DelegatedAccess {
            policy: default,
            access: ranged(2_000, 3_000),
        };
        admit_field_write_most_recent_fresh(
            &pair,
            &[fallback.clone()],
            &[],
            &key("customer.email"),
            2_500,
            &revision(),
            200,
        )
        .unwrap();
        let exact = DelegatedAccess {
            policy: fresh_policy(2_000),
            access: ranged(3_000, 4_000),
        };
        assert_eq!(
            code(
                &admit_field_write_most_recent_fresh(
                    &pair,
                    &[fallback, exact.clone()],
                    &[],
                    &key("customer.phone"),
                    2_500,
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
        admit_field_write_most_recent_fresh(
            &pair,
            &[exact],
            &[],
            &key("customer.phone"),
            3_500,
            &revision(),
            200,
        )
        .unwrap();
    }

    #[test]
    fn exact_field_exception_cannot_widen_the_default_module_range() {
        let pair = active();
        let mut default = fresh_policy(2_000);
        default.field_id = DEFAULT_FIELD_ID.to_owned();
        let candidates = vec![
            DelegatedAccess {
                policy: default,
                access: ranged(2_000, 3_000),
            },
            DelegatedAccess {
                policy: fresh_policy(2_000),
                access: ranged(3_000, 4_000),
            },
        ];
        assert_eq!(
            code(&admit_freshest(&pair, &candidates, &[], 3_500, 200).unwrap_err()),
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
        admit_freshest(&pair, &candidates, &[], 3_000, 200).unwrap();
    }

    #[test]
    fn non_publishable_ceiling_never_bounds_exact_write() {
        let pair = active();
        let mut default = fresh_policy(2_000);
        default.field_id = DEFAULT_FIELD_ID.to_owned();
        default.field_class = Some(FieldClass::Private);
        let candidates = vec![
            DelegatedAccess {
                policy: default,
                access: ranged(2_000, 3_000),
            },
            DelegatedAccess {
                policy: fresh_policy(2_000),
                access: ranged(3_000, 4_000),
            },
        ];
        assert_eq!(
            code(&admit_freshest(&pair, &candidates, &[], 3_000, 200).unwrap_err()),
            "FIELD_SHARING_NOT_SHAREABLE"
        );
    }

    #[test]
    fn not_shareable_ceiling_never_bounds_exact_write() {
        let pair = active();
        let mut default = fresh_policy(2_000);
        default.field_id = DEFAULT_FIELD_ID.to_owned();
        default.sharing = SharingDisposition::NotShareable;
        let candidates = vec![
            DelegatedAccess {
                policy: default,
                access: ranged(2_000, 3_000),
            },
            DelegatedAccess {
                policy: fresh_policy(2_000),
                access: ranged(3_000, 4_000),
            },
        ];
        assert_eq!(
            code(&admit_freshest(&pair, &candidates, &[], 3_000, 200).unwrap_err()),
            "FIELD_SHARING_NOT_SHAREABLE"
        );
    }

    #[test]
    fn revoked_ceiling_never_bounds_exact_write() {
        let pair = active();
        let mut default = fresh_policy(2_000);
        default.field_id = DEFAULT_FIELD_ID.to_owned();
        let tombstone = tombstone_for(&default);
        let candidates = vec![
            DelegatedAccess {
                policy: default,
                access: ranged(2_000, 3_000),
            },
            DelegatedAccess {
                policy: fresh_policy(2_000),
                access: ranged(3_000, 4_000),
            },
        ];
        assert_eq!(
            code(&admit_freshest(&pair, &candidates, &[tombstone], 3_000, 200).unwrap_err()),
            "FIELD_SHARING_LOCKED"
        );
    }

    #[test]
    fn field_tombstone_blocks_default_covered_field_only() {
        let pair = active();
        let default = policy(SharingDisposition::Shareable, DEFAULT_FIELD_ID);
        let policies = vec![default.clone()];
        let exact = policy(SharingDisposition::Shareable, "customer.email");
        let tombstone = tombstone_for(&exact);
        assert_eq!(
            code(
                &decide_field_sharing_with_tombstones(
                    &pair,
                    &policies,
                    &[tombstone.clone()],
                    &key("customer.email"),
                    "contact",
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        assert_eq!(
            decide_field_sharing_with_tombstones(
                &pair,
                &policies,
                &[tombstone.clone()],
                &key("customer.phone"),
                "contact",
                &revision(),
                200
            )
            .unwrap(),
            SharingDecision::Share
        );
        let mut successor = default;
        successor.version = 2;
        successor.effective_at = 400;
        assert_eq!(
            code(
                &require_field_not_revoked_for_key(
                    &[tombstone.clone()],
                    &successor,
                    &key("customer.email")
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        let mut exact_successor = exact;
        exact_successor.version = 2;
        exact_successor.effective_at = 400;
        require_field_not_revoked_for_key(&[tombstone], &exact_successor, &key("customer.email"))
            .unwrap();
    }

    #[test]
    fn field_tombstone_blocks_fallback_successor_in_candidate_only_replay_check() {
        let pair = active();
        let exact = policy(SharingDisposition::Shareable, "customer.email");
        let tombstone = tombstone_for(&exact);
        let mut successor = exact.clone();
        successor.field_id = DEFAULT_FIELD_ID.to_owned();
        successor.version = 2;
        successor.effective_at = 400;
        assert_eq!(
            code(&require_field_not_revoked(&[tombstone.clone()], &successor).unwrap_err()),
            "FIELD_SHARING_REVOKED"
        );
        assert_eq!(
            code(
                &admit_field_write_with_tombstones(
                    &pair,
                    &successor,
                    &[tombstone.clone()],
                    &ranged(2_000, 3_000),
                    2_500,
                    &revision(),
                    500
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        let mut other_pair = successor.clone();
        other_pair.pair_id = RecordId::new("pair-2").unwrap();
        require_field_not_revoked(&[tombstone.clone()], &other_pair).unwrap();
        assert!(!central_copy_removal_allowed(&[tombstone.clone()], &other_pair).unwrap());
        let mut other_record = successor;
        other_record.record_type = "order".to_owned();
        require_field_not_revoked(&[tombstone], &other_record).unwrap();
    }

    #[test]
    fn most_recent_fresh_field_tombstone_blocks_default_covered_write() {
        let pair = active();
        let mut default = fresh_policy(2_000);
        default.field_id = DEFAULT_FIELD_ID.to_owned();
        let candidate = DelegatedAccess {
            policy: default,
            access: ranged(2_000, 3_000),
        };
        let exact = policy(SharingDisposition::Shareable, "customer.email");
        let tombstone = tombstone_for(&exact);
        assert_eq!(
            code(
                &admit_field_write_most_recent_fresh(
                    &pair,
                    &[candidate.clone()],
                    &[tombstone.clone()],
                    &key("customer.email"),
                    2_500,
                    &revision(),
                    200
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_LOCKED"
        );
        let mut successor_policy = fresh_policy(2_000);
        successor_policy.field_id = DEFAULT_FIELD_ID.to_owned();
        successor_policy.version = 2;
        successor_policy.effective_at = 400;
        let successor = DelegatedAccess {
            policy: successor_policy,
            access: ranged(2_000, 3_000),
        };
        assert_eq!(
            code(
                &admit_field_write_most_recent_fresh(
                    &pair,
                    &[successor],
                    &[tombstone.clone()],
                    &key("customer.email"),
                    2_500,
                    &revision(),
                    500
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_LOCKED"
        );
        admit_field_write_most_recent_fresh(
            &pair,
            &[candidate],
            &[tombstone],
            &key("customer.phone"),
            2_500,
            &revision(),
            200,
        )
        .unwrap();
    }

    #[test]
    fn revoke_tombstone_blocks_stale_replay_at_or_below_revoked_version() {
        let stale = policy(SharingDisposition::Shareable, "customer.phone");
        let tombstone = tombstone_for(&stale);
        assert_eq!(
            code(&require_field_not_revoked(&[tombstone], &stale).unwrap_err()),
            "FIELD_SHARING_REVOKED"
        );

        let mut older_policy = policy(SharingDisposition::Shareable, "customer.phone");
        older_policy.version = 2;
        let newer_tombstone = tombstone_for(&older_policy);
        let mut older = older_policy.clone();
        older.version = 1;
        assert_eq!(
            code(&require_field_not_revoked(&[newer_tombstone], &older).unwrap_err()),
            "FIELD_SHARING_REVOKED"
        );
    }

    #[test]
    fn revoke_tombstone_allows_only_higher_version_successor() {
        let base = policy(SharingDisposition::Shareable, "customer.phone");
        let tombstone = tombstone_for(&base);
        let mut successor = base.clone();
        successor.version = 2;
        successor.effective_at = 400;
        require_field_not_revoked(&[tombstone.clone()], &successor).unwrap();

        let mut backdated = successor.clone();
        backdated.effective_at = 250;
        assert_eq!(
            code(&require_field_not_revoked(&[tombstone], &backdated).unwrap_err()),
            "FIELD_SHARING_REVOKED"
        );
    }

    #[test]
    fn revoke_pair_tombstone_blocks_every_field_version() {
        let mut pair = active();
        pair.revoke(2, 500).unwrap();
        let tombstone = FieldRevocationTombstone::for_pair(
            &pair,
            "person-peer",
            "withdrawn",
            500,
            CentralCopyRetention::RevokeCentralCopy,
            false,
        )
        .unwrap();
        let mut successor = policy(SharingDisposition::Shareable, "customer.phone");
        successor.version = 9;
        successor.effective_at = 600;
        assert_eq!(
            code(&require_field_not_revoked(&[tombstone], &successor).unwrap_err()),
            "FIELD_SHARING_REVOKED"
        );
        assert_eq!(
            code(
                &FieldRevocationTombstone::for_pair(
                    &active(),
                    "person-peer",
                    "withdrawn",
                    500,
                    CentralCopyRetention::RevokeCentralCopy,
                    false,
                )
                .unwrap_err()
            ),
            "FIELD_REVOCATION_INVALID"
        );
    }

    #[test]
    fn revoke_app_tombstone_blocks_only_its_app_and_pair() {
        let base = policy(SharingDisposition::Shareable, "customer.phone");
        let tombstone = FieldRevocationTombstone::for_app(
            base.pair_id.clone(),
            "crm",
            &revision(),
            1,
            "person-peer",
            "withdrawn",
            300,
            CentralCopyRetention::Retain,
            false,
        )
        .unwrap();
        assert_eq!(
            code(&require_field_not_revoked(&[tombstone.clone()], &base).unwrap_err()),
            "FIELD_SHARING_REVOKED"
        );
        let mut other_app = base.clone();
        other_app.app_id = "pos".to_owned();
        require_field_not_revoked(&[tombstone.clone()], &other_app).unwrap();
        let mut other_pair = base.clone();
        other_pair.pair_id = RecordId::new("pair-2").unwrap();
        require_field_not_revoked(&[tombstone], &other_pair).unwrap();
    }

    #[test]
    fn revoke_tombstone_validation_and_register_fail_closed() {
        let base = policy(SharingDisposition::Shareable, "customer.phone");
        let mut bad = tombstone_for(&base);
        bad.reason = "two words".to_owned();
        assert_eq!(code(&bad.validate().unwrap_err()), "FIELD_REVOCATION_INVALID");
        let mut bad = tombstone_for(&base);
        bad.revoked_at = 0;
        assert_eq!(code(&bad.validate().unwrap_err()), "FIELD_REVOCATION_INVALID");
        let mut bad = tombstone_for(&base);
        bad.field_version = Some(0);
        assert_eq!(code(&bad.validate().unwrap_err()), "FIELD_REVOCATION_INVALID");
        let mut bad = tombstone_for(&base);
        bad.grant_revision = "not-hex".to_owned();
        assert_eq!(
            code(&require_field_not_revoked(&[bad], &base).unwrap_err()),
            "FIELD_REVOCATION_INVALID"
        );
        let tombstone = tombstone_for(&base);
        assert_eq!(
            code(
                &validate_revocation_tombstones(&[tombstone.clone(), tombstone])
                    .unwrap_err()
            ),
            "FIELD_REVOCATION_INVALID"
        );
    }

    #[test]
    fn revoke_tombstone_retention_never_removes_held_evidence() {
        let base = policy(SharingDisposition::Shareable, "customer.phone");
        let held = FieldRevocationTombstone::for_field(
            &base,
            "person-peer",
            "withdrawn",
            300,
            CentralCopyRetention::RevokeCentralCopy,
            true,
        )
        .unwrap();
        assert!(held.requires_central_copy_removal());
        assert!(!held.allows_central_copy_removal());
        let plain = tombstone_for(&base);
        assert!(plain.allows_central_copy_removal());
        let retained = FieldRevocationTombstone::for_field(
            &base,
            "person-peer",
            "withdrawn",
            300,
            CentralCopyRetention::TakeToBranch,
            false,
        )
        .unwrap();
        assert!(!retained.requires_central_copy_removal());
        assert!(!retained.allows_central_copy_removal());
        assert_eq!(
            CentralCopyRetention::parse("revoke_central_copy"),
            Some(CentralCopyRetention::RevokeCentralCopy)
        );
        assert_eq!(CentralCopyRetention::parse("unknown"), None);
    }

    #[test]
    fn central_copy_removal_obeys_most_specific_revocation_exception() {
        let base = policy(SharingDisposition::Shareable, "customer.phone");
        let mut pair = active();
        pair.revoke(2, 500).unwrap();
        let pair_tombstone = FieldRevocationTombstone::for_pair(
            &pair,
            "person-peer",
            "withdrawn",
            500,
            CentralCopyRetention::RevokeCentralCopy,
            false,
        )
        .unwrap();
        assert!(central_copy_removal_allowed(&[pair_tombstone.clone()], &base).unwrap());
        let held_field = FieldRevocationTombstone::for_field(
            &base,
            "person-peer",
            "withdrawn",
            300,
            CentralCopyRetention::RevokeCentralCopy,
            true,
        )
        .unwrap();
        assert!(
            !central_copy_removal_allowed(&[pair_tombstone, held_field.clone()], &base).unwrap()
        );
        assert!(!central_copy_removal_allowed(&[], &base).unwrap());
        let retain_field = FieldRevocationTombstone::for_field(
            &base,
            "person-peer",
            "withdrawn",
            300,
            CentralCopyRetention::Retain,
            false,
        )
        .unwrap();
        let mut successor = base.clone();
        successor.version = 2;
        let revoke_successor = FieldRevocationTombstone::for_field(
            &successor,
            "person-peer",
            "withdrawn",
            500,
            CentralCopyRetention::RevokeCentralCopy,
            false,
        )
        .unwrap();
        assert_eq!(
            code(
                &central_copy_removal_allowed(&[retain_field, revoke_successor], &base)
                    .unwrap_err()
            ),
            "FIELD_REVOCATION_INVALID"
        );
    }

    #[test]
    fn revoke_pending_tombstones_since_selects_only_newer_than_backup() {
        let base = policy(SharingDisposition::Shareable, "customer.phone");
        let mut later_policy = base.clone();
        later_policy.version = 2;
        let first = tombstone_for(&base);
        let second = FieldRevocationTombstone::for_field(
            &later_policy,
            "person-peer",
            "withdrawn",
            500,
            CentralCopyRetention::Retain,
            false,
        )
        .unwrap();
        let pending = pending_tombstones_since(&[second.clone(), first.clone()], 300).unwrap();
        assert_eq!(pending, vec![second.clone()]);
        let all = pending_tombstones_since(&[second, first], 0).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].revoked_at, 300);
        assert_eq!(all[1].revoked_at, 500);
    }

    fn detach_approval() -> DetachApproval {
        DetachApproval {
            branch_approver_person_id: "person-branch".to_owned(),
            branch_approver_user_id: UserId::new("user-branch").unwrap(),
            centre_approver_person_id: "person-centre".to_owned(),
            centre_approver_user_id: UserId::new("user-centre").unwrap(),
            grant_revision: revision(),
            manifest_ref: "manifest-1".to_owned(),
            rollback_plan_ref: "rollback-1".to_owned(),
            replacement_sign_in_approved: true,
        }
    }

    fn detach_item(
        item_id: &str,
        kind: DetachWorkKind,
        disposition: DetachWorkDisposition,
    ) -> DetachWorkItem {
        DetachWorkItem {
            item_id: item_id.to_owned(),
            kind,
            disposition,
            owner_person_id: "person-owner".to_owned(),
            carried_amount: None,
            branch_approver_person_id: None,
            centre_approver_person_id: None,
            closure_at: None,
        }
    }

    fn carried_item(item_id: &str, kind: DetachWorkKind) -> DetachWorkItem {
        DetachWorkItem {
            carried_amount: Some(500),
            branch_approver_person_id: Some("person-branch".to_owned()),
            centre_approver_person_id: Some("person-centre".to_owned()),
            closure_at: Some(900),
            ..detach_item(item_id, kind, DetachWorkDisposition::CarriedOver)
        }
    }

    #[test]
    fn detach_ready_with_typed_work_dispositions() {
        for kind in [
            DetachWorkKind::UnreconciledInventory,
            DetachWorkKind::OpenPurchaseOrder,
            DetachWorkKind::OpenSalesOrder,
            DetachWorkKind::UnpaidInvoice,
            DetachWorkKind::UnconfirmedTransaction,
        ] {
            assert_eq!(DetachWorkKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(DetachWorkKind::parse("unknown"), None);
        assert!(DetachWorkKind::UnpaidInvoice.allows_carry_over());
        assert!(!DetachWorkKind::UnreconciledInventory.allows_carry_over());
        assert!(!DetachWorkKind::UnconfirmedTransaction.allows_carry_over());
        for disposition in [
            DetachWorkDisposition::Closed,
            DetachWorkDisposition::Reconciled,
            DetachWorkDisposition::CarriedOver,
        ] {
            assert_eq!(
                DetachWorkDisposition::parse(disposition.as_str()),
                Some(disposition)
            );
        }
        assert_eq!(DetachWorkDisposition::parse("unknown"), None);

        let mut pair = active();
        let items = vec![
            detach_item(
                "work-inventory",
                DetachWorkKind::UnreconciledInventory,
                DetachWorkDisposition::Reconciled,
            ),
            detach_item(
                "work-order",
                DetachWorkKind::OpenPurchaseOrder,
                DetachWorkDisposition::Closed,
            ),
            carried_item("work-invoice", DetachWorkKind::UnpaidInvoice),
        ];
        let clearance = pair
            .detach_with_clearance(2, &items, &detach_approval(), 500)
            .unwrap();
        assert_eq!(clearance.closed_count, 1);
        assert_eq!(clearance.reconciled_count, 1);
        assert_eq!(clearance.carried_count, 1);
        assert_eq!(clearance.manifest_ref, "manifest-1");
        assert_eq!(clearance.rollback_plan_ref, "rollback-1");
        assert_eq!(clearance.grant_revision, revision());
        assert_eq!(clearance.decided_at, 500);
        assert_eq!(pair.state, PairState::Detached);
        assert_eq!(pair.terminal_at, Some(500));
        assert_eq!(pair.version, 3);
    }

    #[test]
    fn detach_blocks_unresolved_task_types_without_mutating_pair() {
        let approval = detach_approval();
        for items in [
            vec![detach_item(
                "work-inventory-closed",
                DetachWorkKind::UnreconciledInventory,
                DetachWorkDisposition::Closed,
            )],
            vec![carried_item(
                "work-inventory-carried",
                DetachWorkKind::UnreconciledInventory,
            )],
            vec![carried_item(
                "work-transaction-carried",
                DetachWorkKind::UnconfirmedTransaction,
            )],
        ] {
            let mut pair = active();
            let error = pair
                .detach_with_clearance(2, &items, &approval, 500)
                .unwrap_err();
            assert_eq!(code(&error), "DETACH_WORK_UNRESOLVED");
            assert_eq!(pair.state, PairState::Active);
            assert_eq!(pair.version, 2);
            assert_eq!(pair.terminal_at, None);
        }
        let pair = active();
        let items = vec![detach_item(
            "work-transaction-reconciled",
            DetachWorkKind::UnconfirmedTransaction,
            DetachWorkDisposition::Reconciled,
        )];
        require_detach_ready(&pair, &items, &approval, 500).unwrap();
    }

    #[test]
    fn detach_blocks_implicit_carry_over_without_owner_approvers_or_closure() {
        let pair = active();
        let approval = detach_approval();
        let mut missing_amount = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        missing_amount.carried_amount = None;
        assert_eq!(
            code(&require_detach_ready(&pair, &[missing_amount], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut missing_branch = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        missing_branch.branch_approver_person_id = None;
        assert_eq!(
            code(&require_detach_ready(&pair, &[missing_branch], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut self_approved = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        self_approved.branch_approver_person_id = Some("person-owner".to_owned());
        assert_eq!(
            code(&require_detach_ready(&pair, &[self_approved], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut same_approvers = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        same_approvers.centre_approver_person_id = Some("person-branch".to_owned());
        assert_eq!(
            code(&require_detach_ready(&pair, &[same_approvers], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut closed_with_carry = detach_item(
            "work-1",
            DetachWorkKind::OpenSalesOrder,
            DetachWorkDisposition::Closed,
        );
        closed_with_carry.carried_amount = Some(10);
        assert_eq!(
            code(&require_detach_ready(&pair, &[closed_with_carry], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let duplicate = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        let items = vec![
            detach_item(
                "work-1",
                DetachWorkKind::OpenSalesOrder,
                DetachWorkDisposition::Closed,
            ),
            duplicate,
        ];
        assert_eq!(
            code(&require_detach_ready(&pair, &items, &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut other_branch = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        other_branch.branch_approver_person_id = Some("person-other".to_owned());
        assert_eq!(
            code(&require_detach_ready(&pair, &[other_branch], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut other_centre = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        other_centre.centre_approver_person_id = Some("person-other".to_owned());
        assert_eq!(
            code(&require_detach_ready(&pair, &[other_centre], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut due_now = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        due_now.closure_at = Some(500);
        assert_eq!(
            code(&require_detach_ready(&pair, &[due_now], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut overdue = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        overdue.closure_at = Some(499);
        assert_eq!(
            code(&require_detach_ready(&pair, &[overdue], &approval, 500).unwrap_err()),
            "DETACH_WORK_INVALID"
        );
        let mut due_soon = carried_item("work-1", DetachWorkKind::UnpaidInvoice);
        due_soon.closure_at = Some(501);
        require_detach_ready(&pair, &[due_soon], &approval, 500).unwrap();
    }

    #[test]
    fn detach_requires_both_side_successor_approvals() {
        let pair = active();
        let mut same_side = detach_approval();
        same_side.centre_approver_person_id = "person-branch".to_owned();
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &same_side, 500).unwrap_err()),
            "DETACH_APPROVAL_INVALID"
        );
        let mut same_user = detach_approval();
        same_user.centre_approver_user_id = UserId::new("user-branch").unwrap();
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &same_user, 500).unwrap_err()),
            "DETACH_APPROVAL_INVALID"
        );
        let mut initiator_person = detach_approval();
        initiator_person.branch_approver_person_id = "person-initiator".to_owned();
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &initiator_person, 500).unwrap_err()),
            "DETACH_SELF_APPROVAL_FORBIDDEN"
        );
        let mut initiator_user = detach_approval();
        initiator_user.centre_approver_user_id = UserId::new("user-initiator").unwrap();
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &initiator_user, 500).unwrap_err()),
            "DETACH_SELF_APPROVAL_FORBIDDEN"
        );
        let mut no_replacement = detach_approval();
        no_replacement.replacement_sign_in_approved = false;
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &no_replacement, 500).unwrap_err()),
            "DETACH_APPROVAL_INVALID"
        );
        let mut no_manifest = detach_approval();
        no_manifest.manifest_ref = String::new();
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &no_manifest, 500).unwrap_err()),
            "DETACH_APPROVAL_INVALID"
        );
        let mut same_ref = detach_approval();
        same_ref.rollback_plan_ref = same_ref.manifest_ref.clone();
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &same_ref, 500).unwrap_err()),
            "DETACH_APPROVAL_INVALID"
        );
        let mut stale = detach_approval();
        stale.grant_revision = "d".repeat(64);
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &stale, 500).unwrap_err()),
            "DETACH_APPROVAL_STALE"
        );
    }

    #[test]
    fn detach_clearance_requires_a_detachable_pair() {
        let approval = detach_approval();
        assert_eq!(
            code(&require_detach_ready(&proposed(), &[], &approval, 500).unwrap_err()),
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        let mut pair = active();
        pair.detach(2, 500).unwrap();
        assert_eq!(
            code(&require_detach_ready(&pair, &[], &approval, 600).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
        let mut suspended = active();
        suspended.suspend(2).unwrap();
        require_detach_ready(&suspended, &[], &approval, 500).unwrap();
    }

    #[test]
    fn future_dated_snapshot_is_refused_until_capture_time() {
        let pair = active();
        let incoming = snap("install-b", 1, 800, 2_000, 'a');
        assert_eq!(
            code(&assess_freshness(&pair, None, &incoming, 700).unwrap_err()),
            "SNAPSHOT_FRESHNESS_INVALID"
        );
        assert_eq!(
            assess_freshness(&pair, None, &incoming, 800).unwrap(),
            FreshnessDecision::Accept
        );
        let mut registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        registry.freshness = snap("install-a", 1, 800, 2_000, 'a');
        assert_eq!(
            code(&project_publication(&pair, &registry, "contact", 700, &record()).unwrap_err()),
            "SNAPSHOT_FRESHNESS_INVALID"
        );
        assert_eq!(
            project_publication(&pair, &registry, "contact", 800, &record())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn equal_version_same_digest_with_different_capture_conflicts() {
        let pair = active();
        let current = snap("install-b", 2, 500, 2_000, 'a');
        let recaptured = snap("install-b", 2, 600, 2_000, 'a');
        assert_eq!(
            code(&assess_freshness(&pair, Some(&current), &recaptured, 700).unwrap_err()),
            "SNAPSHOT_CONFLICT"
        );
        let refetched = snap("install-b", 2, 500, 3_000, 'a');
        assert_eq!(
            code(&assess_freshness(&pair, Some(&current), &refetched, 700).unwrap_err()),
            "SNAPSHOT_CONFLICT"
        );
    }

    #[test]
    fn invalid_policy_never_admits_sharing_or_access() {
        let pair = active();
        let mut row = fresh_policy(2_000);
        row.version = 0;
        assert_eq!(
            code(
                &decide_field_sharing(
                    &pair,
                    &[row.clone()],
                    &key("customer.phone"),
                    "contact",
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_POLICY_INVALID"
        );
        assert_eq!(
            code(
                &admit_field_write(&pair, &row, &ranged(2_000, 3_000), 2_500, &revision(), 499)
                    .unwrap_err()
            ),
            "FIELD_SHARING_POLICY_INVALID"
        );
    }

    #[test]
    fn revoked_policy_never_shares_offline_until_successor_version() {
        let pair = active();
        let base = fresh_policy(2_000);
        let tombstone = tombstone_for(&base);
        assert_eq!(
            code(
                &decide_field_sharing_with_tombstones(
                    &pair,
                    &[base.clone()],
                    &[tombstone.clone()],
                    &key("customer.phone"),
                    "contact",
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        let mut successor = base;
        successor.version = 2;
        successor.effective_at = 400;
        assert_eq!(
            decide_field_sharing_with_tombstones(
                &pair,
                &[successor],
                &[tombstone],
                &key("customer.phone"),
                "contact",
                &revision(),
                499
            )
            .unwrap(),
            SharingDecision::Share
        );
    }

    #[test]
    fn offline_cross_company_pair_never_shares() {
        let mut pair = active();
        pair.peer_company_id = CompanyId::new("company-2").unwrap();
        let row = fresh_policy(2_000);
        assert_eq!(
            code(
                &decide_field_sharing(
                    &pair,
                    &[row.clone()],
                    &key("customer.phone"),
                    "contact",
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        assert_eq!(
            code(
                &decide_field_sharing_with_tombstones(
                    &pair,
                    &[row],
                    &[],
                    &key("customer.phone"),
                    "contact",
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
    }

    #[test]
    fn offline_revoked_policy_never_admits_access_until_strict_successor() {
        let pair = active();
        let base = fresh_policy(2_000);
        let tombstone = tombstone_for(&base);
        let rule = ranged(2_000, 3_000);
        assert_eq!(
            code(
                &admit_field_write_with_tombstones(
                    &pair,
                    &base,
                    &[tombstone.clone()],
                    &rule,
                    2_500,
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        assert_eq!(
            code(
                &admit_field_read_with_tombstones(
                    &pair,
                    &base,
                    &[tombstone.clone()],
                    &rule,
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        assert_eq!(
            code(
                &admit_field_export_with_tombstones(
                    &pair,
                    &base,
                    &[tombstone.clone()],
                    &rule,
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        let mut successor = base.clone();
        successor.version = 2;
        successor.effective_at = 300;
        assert_eq!(
            code(
                &admit_field_write_with_tombstones(
                    &pair,
                    &successor,
                    &[tombstone.clone()],
                    &rule,
                    2_500,
                    &revision(),
                    499
                )
                .unwrap_err()
            ),
            "FIELD_SHARING_REVOKED"
        );
        successor.effective_at = 400;
        admit_field_write_with_tombstones(
            &pair,
            &successor,
            &[tombstone],
            &rule,
            2_500,
            &revision(),
            499,
        )
        .unwrap();
    }

    #[test]
    fn offline_invalid_publication_entry_never_projects() {
        let pair = active();
        let mut bad_effective = entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        );
        bad_effective.effective_at = 0;
        let registry = publication(vec![bad_effective]);
        let projected = project_publication(&pair, &registry, "contact", 200, &record()).unwrap();
        assert!(projected.is_empty());
        let mut bad_purpose = entry(
            "customer.phone",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        );
        bad_purpose.purpose = String::new();
        let registry = publication(vec![bad_purpose]);
        let projected = project_publication(&pair, &registry, "", 200, &record()).unwrap();
        assert!(projected.is_empty());
    }

    #[test]
    fn restore_successor_at_revocation_instant_stays_revoked() {
        let base = fresh_policy(2_000);
        let tombstone = tombstone_for(&base);
        let pending = pending_tombstones_since(&[tombstone.clone()], 299).unwrap();
        assert_eq!(pending, vec![tombstone.clone()]);
        let mut successor = base.clone();
        successor.version = 2;
        successor.effective_at = 300;
        assert_eq!(
            code(&require_field_not_revoked(&pending, &successor).unwrap_err()),
            "FIELD_SHARING_REVOKED"
        );
        successor.effective_at = 301;
        require_field_not_revoked(&pending, &successor).unwrap();
    }
}
