use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::{Deserialize, Serialize};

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
            "proposed" => Some(Self::Proposed),
            "active" => Some(Self::Active),
            "suspended" => Some(Self::Suspended),
            "revoked" => Some(Self::Revoked),
            "detached" => Some(Self::Detached),
            _ => None,
        }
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
            || self.module_id.len() > 200
            || self.module_id.chars().any(char::is_control)
            || !valid_text(&self.record_type)
            || !valid_text(&self.field_id)
            || !valid_text(&self.approver_person_id)
            || !hex64(&self.grant_revision)
            || self.effective_at <= 0
            || self.version <= 0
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

    pub fn resume(&mut self, expected_version: i64) -> Result<(), BusinessError> {
        self.transition(PairState::Active, expected_version, None)
    }

    pub fn revoke(&mut self, expected_version: i64, now: i64) -> Result<(), BusinessError> {
        self.transition(PairState::Revoked, expected_version, Some(now))
    }

    pub fn detach(&mut self, expected_version: i64, now: i64) -> Result<(), BusinessError> {
        self.transition(PairState::Detached, expected_version, Some(now))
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
        || input.agreement_ref.len() > 500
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
    let mut seen = Vec::with_capacity(policies.len());
    for policy in policies {
        policy.validate()?;
        let key = (policy.pair_id.clone(), policy.key());
        if seen.contains(&key) {
            return Err(field_policy_invalid());
        }
        seen.push(key);
    }
    Ok(())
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
    let mut matched: Option<&FieldSharingPolicy> = None;
    for policy in policies {
        if policy.pair_id == pair.id && policy.key() == *key {
            if matched.is_some() {
                return Err(field_policy_ambiguous());
            }
            matched = Some(policy);
        }
    }
    let policy = matched.ok_or_else(field_not_registered)?;
    if policy.grant_revision != pair.grant_revision || policy.grant_revision != grant_revision {
        return Err(field_policy_stale());
    }
    if policy.effective_at > now {
        return Err(field_policy_not_effective());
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
    incoming.validate()?;
    if incoming.source_installation_id != pair.initiator_installation_id
        && incoming.source_installation_id != pair.peer_installation_id
    {
        return Err(snapshot_source_mismatch());
    }
    if now >= incoming.fresh_until {
        return Err(snapshot_stale());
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
        if incoming.digest == current.digest {
            return Ok(FreshnessDecision::AcceptDuplicate);
        }
        return Err(snapshot_conflict());
    }
    Ok(FreshnessDecision::Accept)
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
            || self.key.module_id.len() > 200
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
            field.validate()?;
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
    let mut projected = Vec::new();
    for (key, value) in fields {
        let mut matched: Option<&PublishedField> = None;
        let mut ambiguous = false;
        for entry in &registry.fields {
            if entry.key == *key {
                if matched.is_some() {
                    ambiguous = true;
                }
                matched = Some(entry);
            }
        }
        let Some(entry) = matched.filter(|_| !ambiguous) else {
            continue;
        };
        if !entry.kind.is_publishable()
            || entry.sharing == SharingDisposition::NotShareable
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
        && value.len() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn hex64(value: &str) -> bool {
    value.len() == 64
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

#[cfg(test)]
mod tests {
    use super::*;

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
            expires_at: Some(1_000),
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
        let error = pair.activate(&decide(), 1_000).unwrap_err();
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
        pair.resume(3).unwrap();
        assert_eq!(pair.state, PairState::Active);
        pair.require_active().unwrap();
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
            code(&pair.resume(3).unwrap_err()),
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
            code(&pair.resume(3).unwrap_err()),
            "INSTALLATION_PAIR_TERMINAL"
        );
    }

    #[test]
    fn illegal_transitions_are_refused() {
        let mut pair = proposed();
        assert_eq!(
            code(&pair.resume(1).unwrap_err()),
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
    fn duplicate_policy_keys_are_invalid() {
        let one = policy(SharingDisposition::Shareable, "customer.phone");
        let two = policy(SharingDisposition::ShareableMasked, "customer.phone");
        assert_eq!(
            code(&validate_field_sharing_register(&[one, two]).unwrap_err()),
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
        assert_eq!(PairState::parse("pending"), None);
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
    fn core_and_private_publications_fail_validation_and_never_project() {
        let pair = active();
        for kind in [FieldClass::Core, FieldClass::Private] {
            let registry = publication(vec![
                entry(
                    "customer.phone",
                    SharingDisposition::Shareable,
                    FieldClass::Normal,
                ),
                entry("customer.email", SharingDisposition::Shareable, kind),
            ]);
            assert_eq!(
                code(&registry.validate().unwrap_err()),
                "FIELD_PUBLICATION_INVALID"
            );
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
    fn not_shareable_and_duplicate_publications_fail_closed() {
        let pair = active();
        let registry = publication(vec![entry(
            "customer.phone",
            SharingDisposition::NotShareable,
            FieldClass::Normal,
        )]);
        assert_eq!(
            code(&registry.validate().unwrap_err()),
            "FIELD_PUBLICATION_INVALID"
        );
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
}
