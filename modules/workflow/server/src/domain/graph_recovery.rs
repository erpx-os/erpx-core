use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_KEY_CHARS: usize = MAX_ID_CHARS - 5;
pub const MAX_ACTIONS: usize = 512;
pub const MAX_RETRY_ATTEMPTS: u32 = 10;
pub const MAX_DELAY_MS: u32 = 300_000;

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_INPUT_INVALID",
        "Provide a valid tenant, flow, action key, and node id.",
    )
}

fn policy_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_POLICY_INVALID",
        "Provide per-flow retry bounds within the supported limits.",
    )
}

fn limit_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_LIMIT_INVALID",
        "Provide recovery state within the action limits.",
    )
}

fn attempt_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_ATTEMPT_INVALID",
        "Provide the next sequential attempt number for this action key.",
    )
}

fn key_conflict() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_KEY_CONFLICT",
        "Provide a report consistent with the recorded outcome for this action key.",
    )
}

fn key_unknown() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_KEY_UNKNOWN",
        "Provide an action key recorded on this flow.",
    )
}

fn probe_required() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_PROBE_REQUIRED",
        "Probe the receipt for this action before any further attempt.",
    )
}

fn probe_not_pending() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_PROBE_NOT_PENDING",
        "Probe only an action whose outcome is still unknown.",
    )
}

fn compensation_blocked() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_COMPENSATION_BLOCKED",
        "Resolve unknown action outcomes before planning compensation.",
    )
}

fn no_partial_failure() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_NO_PARTIAL_FAILURE",
        "Plan compensation only after a confirmed partial failure.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_OVERFLOW",
        "The recovery revision cannot advance further.",
    )
}

fn corrupt() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_STATE_INVALID",
        "Provide a valid persisted recovery state.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_key(value: &str) -> bool {
    let limit = if value.starts_with("comp:") {
        MAX_ID_CHARS
    } else {
        MAX_KEY_CHARS
    };
    !value.is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    ConfirmedSuccess,
    ConfirmedFailure,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ManualItemReason {
    RetriesExhausted,
    UnknownOutcome,
    UncompensableIrreversible,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProbeResult {
    ConfirmedSuccess,
    ConfirmedFailure,
    Inconclusive,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecoveryDecision {
    Settled {
        action_key: String,
    },
    Retry {
        action_key: String,
        next_attempt: u32,
        delay_ms: u32,
    },
    ProbeReceipt {
        action_key: String,
    },
    ManualReview {
        action_key: String,
        reason: ManualItemReason,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawRetryPolicy")]
pub struct RetryPolicy {
    max_attempts: u32,
    base_delay_ms: u32,
    max_delay_ms: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawRetryPolicy {
    max_attempts: u32,
    base_delay_ms: u32,
    max_delay_ms: u32,
}

impl TryFrom<RawRetryPolicy> for RetryPolicy {
    type Error = BusinessError;

    fn try_from(raw: RawRetryPolicy) -> Result<Self, BusinessError> {
        let policy = Self {
            max_attempts: raw.max_attempts,
            base_delay_ms: raw.base_delay_ms,
            max_delay_ms: raw.max_delay_ms,
        };
        policy.validate()?;
        Ok(policy)
    }
}

impl RetryPolicy {
    pub fn new(
        max_attempts: u32,
        base_delay_ms: u32,
        max_delay_ms: u32,
    ) -> Result<Self, BusinessError> {
        let policy = Self {
            max_attempts,
            base_delay_ms,
            max_delay_ms,
        };
        policy.validate()?;
        Ok(policy)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if !(1..=MAX_RETRY_ATTEMPTS).contains(&self.max_attempts)
            || self.base_delay_ms == 0
            || self.base_delay_ms > MAX_DELAY_MS
            || self.max_delay_ms < self.base_delay_ms
            || self.max_delay_ms > MAX_DELAY_MS
        {
            return Err(policy_invalid());
        }
        Ok(())
    }

    pub fn delay_ms(&self, attempts_done: u32) -> u32 {
        let mut delay = self.base_delay_ms;
        for _ in 1..attempts_done {
            delay = delay.saturating_mul(2).min(self.max_delay_ms);
        }
        delay.min(self.max_delay_ms)
    }

    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }

    pub fn base_delay_ms(&self) -> u32 {
        self.base_delay_ms
    }

    pub fn max_delay_ms(&self) -> u32 {
        self.max_delay_ms
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawActionRecord")]
pub struct ActionRecord {
    key: String,
    node_id: String,
    outcome: Outcome,
    attempts: u32,
    reversible: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawActionRecord {
    key: String,
    node_id: String,
    outcome: Outcome,
    attempts: u32,
    reversible: bool,
}

impl TryFrom<RawActionRecord> for ActionRecord {
    type Error = BusinessError;

    fn try_from(raw: RawActionRecord) -> Result<Self, BusinessError> {
        if !valid_key(&raw.key) || !valid_id(&raw.node_id) || raw.attempts == 0 {
            return Err(corrupt());
        }
        Ok(Self {
            key: raw.key,
            node_id: raw.node_id,
            outcome: raw.outcome,
            attempts: raw.attempts,
            reversible: raw.reversible,
        })
    }
}

impl ActionRecord {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn outcome(&self) -> Outcome {
        self.outcome
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    pub fn reversible(&self) -> bool {
        self.reversible
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawManualItem")]
pub struct ManualItem {
    action_key: String,
    node_id: String,
    reason: ManualItemReason,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawManualItem {
    action_key: String,
    node_id: String,
    reason: ManualItemReason,
}

impl TryFrom<RawManualItem> for ManualItem {
    type Error = BusinessError;

    fn try_from(raw: RawManualItem) -> Result<Self, BusinessError> {
        if !valid_key(&raw.action_key) || !valid_id(&raw.node_id) {
            return Err(corrupt());
        }
        Ok(Self {
            action_key: raw.action_key,
            node_id: raw.node_id,
            reason: raw.reason,
        })
    }
}

impl ManualItem {
    pub fn action_key(&self) -> &str {
        &self.action_key
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn reason(&self) -> ManualItemReason {
        self.reason
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationStep {
    action_key: String,
    node_id: String,
    compensation_key: String,
}

impl CompensationStep {
    pub fn action_key(&self) -> &str {
        &self.action_key
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn compensation_key(&self) -> &str {
        &self.compensation_key
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlockedAction {
    action_key: String,
    node_id: String,
}

impl BlockedAction {
    pub fn action_key(&self) -> &str {
        &self.action_key
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationPlan {
    failed_key: String,
    steps: Vec<CompensationStep>,
    blocked: Vec<BlockedAction>,
}

impl CompensationPlan {
    pub fn failed_key(&self) -> &str {
        &self.failed_key
    }

    pub fn steps(&self) -> &[CompensationStep] {
        &self.steps
    }

    pub fn blocked(&self) -> &[BlockedAction] {
        &self.blocked
    }

    pub fn complete(&self) -> bool {
        self.blocked.is_empty()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawRecoveryState")]
pub struct RecoveryState {
    version: u32,
    tenant_id: String,
    flow_id: String,
    policy: RetryPolicy,
    revision: u64,
    records: Vec<ActionRecord>,
    inbox: Vec<ManualItem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawRecoveryState {
    version: u32,
    tenant_id: String,
    flow_id: String,
    policy: RetryPolicy,
    revision: u64,
    records: Vec<ActionRecord>,
    inbox: Vec<ManualItem>,
}

impl TryFrom<RawRecoveryState> for RecoveryState {
    type Error = BusinessError;

    fn try_from(raw: RawRecoveryState) -> Result<Self, BusinessError> {
        let state = Self {
            version: raw.version,
            tenant_id: raw.tenant_id,
            flow_id: raw.flow_id,
            policy: raw.policy,
            revision: raw.revision,
            records: raw.records,
            inbox: raw.inbox,
        };
        state.validate()?;
        Ok(state)
    }
}

impl RecoveryState {
    pub fn new(tenant_id: &str, flow_id: &str, policy: RetryPolicy) -> Result<Self, BusinessError> {
        if !valid_id(tenant_id) || !valid_id(flow_id) {
            return Err(invalid_input());
        }
        let state = Self {
            version: SCHEMA_VERSION,
            tenant_id: tenant_id.to_string(),
            flow_id: flow_id.to_string(),
            policy,
            revision: 0,
            records: Vec::new(),
            inbox: Vec::new(),
        };
        state.validate()?;
        Ok(state)
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(corrupt());
        }
        let raw: RawRecoveryState = serde_json::from_str(json).map_err(|_| corrupt())?;
        Self::try_from(raw)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|_| corrupt())?;
        if encoded.len() > MAX_BYTES {
            return Err(corrupt());
        }
        Ok(encoded)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        self.policy.validate().map_err(|_| corrupt())?;
        if !valid_id(&self.tenant_id) || !valid_id(&self.flow_id) {
            return Err(corrupt());
        }
        if self.records.len() > MAX_ACTIONS || self.inbox.len() > MAX_ACTIONS {
            return Err(corrupt());
        }
        let spent: u64 = self
            .records
            .iter()
            .map(|record| u64::from(record.attempts))
            .sum();
        if spent > self.revision {
            return Err(corrupt());
        }
        for (index, record) in self.records.iter().enumerate() {
            if record.attempts > self.policy.max_attempts {
                return Err(corrupt());
            }
            if self.records[..index]
                .iter()
                .any(|seen| seen.key == record.key)
            {
                return Err(corrupt());
            }
            if let Some(base_key) = record.key.strip_prefix("comp:") {
                if base_key.is_empty() || base_key.starts_with("comp:") {
                    return Err(corrupt());
                }
                let base = self.records[..index]
                    .iter()
                    .find(|seen| seen.key == base_key)
                    .ok_or_else(corrupt)?;
                if base.node_id != record.node_id
                    || base.outcome != Outcome::ConfirmedSuccess
                    || !base.reversible
                    || !record.reversible
                {
                    return Err(corrupt());
                }
            }
        }
        for record in &self.records {
            if record.outcome == Outcome::ConfirmedFailure
                && record.attempts >= self.policy.max_attempts
                && !self.inbox.iter().any(|item| {
                    item.action_key == record.key
                        && item.reason == ManualItemReason::RetriesExhausted
                })
            {
                return Err(corrupt());
            }
        }
        for (index, item) in self.inbox.iter().enumerate() {
            let record = self
                .records
                .iter()
                .find(|record| record.key == item.action_key)
                .ok_or_else(corrupt)?;
            if record.node_id != item.node_id {
                return Err(corrupt());
            }
            let bound = match item.reason {
                ManualItemReason::RetriesExhausted => {
                    record.outcome == Outcome::ConfirmedFailure
                        && record.attempts >= self.policy.max_attempts
                }
                ManualItemReason::UnknownOutcome => record.outcome == Outcome::Unknown,
                ManualItemReason::UncompensableIrreversible => {
                    record.outcome == Outcome::ConfirmedSuccess && !record.reversible
                }
            };
            if !bound {
                return Err(corrupt());
            }
            if self.inbox[..index]
                .iter()
                .any(|seen| seen.action_key == item.action_key && seen.reason == item.reason)
            {
                return Err(corrupt());
            }
        }
        Ok(())
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn flow_id(&self) -> &str {
        &self.flow_id
    }

    pub fn policy(&self) -> &RetryPolicy {
        &self.policy
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn records(&self) -> &[ActionRecord] {
        &self.records
    }

    pub fn record(&self, key: &str) -> Option<&ActionRecord> {
        self.records.iter().find(|record| record.key == key)
    }

    pub fn inbox(&self) -> &[ManualItem] {
        &self.inbox
    }

    fn bump(&mut self) -> Result<(), BusinessError> {
        self.revision = self.revision.checked_add(1).ok_or_else(overflow)?;
        Ok(())
    }

    fn decision_for(&self, record: &ActionRecord) -> RecoveryDecision {
        match record.outcome {
            Outcome::ConfirmedSuccess => RecoveryDecision::Settled {
                action_key: record.key.clone(),
            },
            Outcome::Unknown => RecoveryDecision::ProbeReceipt {
                action_key: record.key.clone(),
            },
            Outcome::ConfirmedFailure => {
                if record.attempts < self.policy.max_attempts {
                    RecoveryDecision::Retry {
                        action_key: record.key.clone(),
                        next_attempt: record.attempts + 1,
                        delay_ms: self.policy.delay_ms(record.attempts),
                    }
                } else {
                    RecoveryDecision::ManualReview {
                        action_key: record.key.clone(),
                        reason: ManualItemReason::RetriesExhausted,
                    }
                }
            }
        }
    }

    fn add_inbox(&mut self, record: &ActionRecord, reason: ManualItemReason) -> bool {
        if self
            .inbox
            .iter()
            .any(|item| item.action_key == record.key && item.reason == reason)
        {
            return false;
        }
        self.inbox.push(ManualItem {
            action_key: record.key.clone(),
            node_id: record.node_id.clone(),
            reason,
        });
        true
    }

    fn is_terminal_failure(record: &ActionRecord, policy: &RetryPolicy) -> bool {
        record.outcome == Outcome::ConfirmedFailure && record.attempts >= policy.max_attempts
    }

    pub(crate) fn first_terminal_failure_index(&self) -> Option<usize> {
        self.records.iter().position(|record| {
            !record.key.starts_with("comp:") && Self::is_terminal_failure(record, &self.policy)
        })
    }

    pub fn record_attempt(
        &mut self,
        key: &str,
        node_id: &str,
        reversible: bool,
        attempt: u32,
        outcome: Outcome,
    ) -> Result<RecoveryDecision, BusinessError> {
        if !valid_key(key) || !valid_id(node_id) {
            return Err(invalid_input());
        }
        if attempt == 0 {
            return Err(attempt_invalid());
        }
        let existing = self.records.iter().position(|record| record.key == key);
        if let Some(index) = existing {
            let record = &self.records[index];
            if record.node_id != node_id || record.reversible != reversible {
                return Err(key_conflict());
            }
            if attempt == record.attempts {
                if record.outcome != outcome {
                    return Err(key_conflict());
                }
                return Ok(self.decision_for(record));
            }
            if attempt < record.attempts {
                return Err(key_conflict());
            }
            if attempt > record.attempts + 1 {
                return Err(attempt_invalid());
            }
            match record.outcome {
                Outcome::Unknown => return Err(probe_required()),
                Outcome::ConfirmedSuccess => return Err(key_conflict()),
                Outcome::ConfirmedFailure => {
                    if record.attempts >= self.policy.max_attempts {
                        return Ok(self.decision_for(record));
                    }
                }
            }
            self.bump()?;
            let record = &mut self.records[index];
            record.attempts = attempt;
            record.outcome = outcome;
            let record = self.records[index].clone();
            if Self::is_terminal_failure(&record, &self.policy) {
                self.add_inbox(&record, ManualItemReason::RetriesExhausted);
            }
            return Ok(self.decision_for(&record));
        }
        if attempt != 1 {
            return Err(attempt_invalid());
        }
        if self.records.len() >= MAX_ACTIONS {
            return Err(limit_invalid());
        }
        if let Some(base_key) = key.strip_prefix("comp:") {
            let base = self.records.iter().find(|record| record.key == base_key);
            match base {
                Some(base)
                    if reversible
                        && !base_key.is_empty()
                        && !base_key.starts_with("comp:")
                        && base.node_id == node_id
                        && base.outcome == Outcome::ConfirmedSuccess
                        && base.reversible => {}
                _ => return Err(key_conflict()),
            }
        }
        self.bump()?;
        let record = ActionRecord {
            key: key.to_string(),
            node_id: node_id.to_string(),
            outcome,
            attempts: 1,
            reversible,
        };
        self.records.push(record.clone());
        if Self::is_terminal_failure(&record, &self.policy) {
            self.add_inbox(&record, ManualItemReason::RetriesExhausted);
        }
        Ok(self.decision_for(&record))
    }

    pub fn record_probe(
        &mut self,
        key: &str,
        result: ProbeResult,
    ) -> Result<RecoveryDecision, BusinessError> {
        if !valid_key(key) {
            return Err(invalid_input());
        }
        let index = self
            .records
            .iter()
            .position(|record| record.key == key)
            .ok_or_else(key_unknown)?;
        if self.records[index].outcome != Outcome::Unknown {
            return Err(probe_not_pending());
        }
        match result {
            ProbeResult::Inconclusive => {
                let record = self.records[index].clone();
                if self.add_inbox(&record, ManualItemReason::UnknownOutcome) {
                    self.bump()?;
                }
                Ok(RecoveryDecision::ManualReview {
                    action_key: key.to_string(),
                    reason: ManualItemReason::UnknownOutcome,
                })
            }
            ProbeResult::ConfirmedSuccess | ProbeResult::ConfirmedFailure => {
                self.bump()?;
                let outcome = if result == ProbeResult::ConfirmedSuccess {
                    Outcome::ConfirmedSuccess
                } else {
                    Outcome::ConfirmedFailure
                };
                self.records[index].outcome = outcome;
                self.inbox.retain(|item| {
                    !(item.action_key == key && item.reason == ManualItemReason::UnknownOutcome)
                });
                let record = self.records[index].clone();
                if Self::is_terminal_failure(&record, &self.policy) {
                    self.add_inbox(&record, ManualItemReason::RetriesExhausted);
                }
                Ok(self.decision_for(&record))
            }
        }
    }

    pub fn build_compensation_plan(&mut self) -> Result<CompensationPlan, BusinessError> {
        let failed_index = self
            .first_terminal_failure_index()
            .ok_or_else(no_partial_failure)?;
        let prior = &self.records[..failed_index];
        if self
            .records
            .iter()
            .any(|record| record.outcome == Outcome::Unknown)
        {
            return Err(compensation_blocked());
        }
        let succeeded: Vec<&ActionRecord> = prior
            .iter()
            .filter(|record| {
                record.outcome == Outcome::ConfirmedSuccess && !record.key.starts_with("comp:")
            })
            .collect();
        if succeeded.is_empty() {
            return Err(no_partial_failure());
        }
        let mut steps = Vec::new();
        let mut blocked = Vec::new();
        for record in succeeded.iter().rev() {
            if record.reversible {
                steps.push(CompensationStep {
                    action_key: record.key.clone(),
                    node_id: record.node_id.clone(),
                    compensation_key: format!("comp:{}", record.key),
                });
            }
        }
        for record in succeeded.iter().rev() {
            if !record.reversible {
                blocked.push(BlockedAction {
                    action_key: record.key.clone(),
                    node_id: record.node_id.clone(),
                });
            }
        }
        let plan = CompensationPlan {
            failed_key: self.records[failed_index].key.clone(),
            steps,
            blocked,
        };
        let blocked_records: Vec<ActionRecord> = plan
            .blocked
            .iter()
            .filter_map(|blocked| self.record(&blocked.action_key).cloned())
            .collect();
        let mut changed = false;
        for record in &blocked_records {
            changed =
                self.add_inbox(record, ManualItemReason::UncompensableIrreversible) || changed;
        }
        if changed {
            self.bump()?;
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code<T>(result: Result<T, BusinessError>) -> &'static str {
        result.err().unwrap().code
    }

    fn state(max_attempts: u32) -> RecoveryState {
        RecoveryState::new(
            "tenant-1",
            "flow-1",
            RetryPolicy::new(max_attempts, 100, 250).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn bounded_retry_is_deterministic_and_stops_at_the_flow_bound() {
        let mut flow = state(3);
        let first = flow
            .record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            first,
            RecoveryDecision::Retry {
                action_key: "k1".to_string(),
                next_attempt: 2,
                delay_ms: 100
            }
        );
        let second = flow
            .record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            second,
            RecoveryDecision::Retry {
                action_key: "k1".to_string(),
                next_attempt: 3,
                delay_ms: 200
            }
        );
        let third = flow
            .record_attempt("k1", "n1", true, 3, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            third,
            RecoveryDecision::ManualReview {
                action_key: "k1".to_string(),
                reason: ManualItemReason::RetriesExhausted,
            }
        );
        assert_eq!(flow.inbox().len(), 1);
        assert_eq!(flow.inbox()[0].reason(), ManualItemReason::RetriesExhausted);
        assert_eq!(flow.policy().delay_ms(9), 250);
        let extra = flow
            .record_attempt("k1", "n1", true, 4, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(extra, third);
        assert_eq!(flow.record("k1").unwrap().attempts(), 3);
        assert_eq!(flow.inbox().len(), 1);
    }

    #[test]
    fn duplicate_attempt_reports_dedup_without_double_counting() {
        let mut flow = state(3);
        let first = flow
            .record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        let replay = flow
            .record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(replay, first);
        assert_eq!(flow.revision(), revision);
        assert_eq!(flow.record("k1").unwrap().attempts(), 1);
        assert_eq!(
            code(flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedSuccess)),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert_eq!(
            code(flow.record_attempt("k1", "n1", true, 3, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_ATTEMPT_INVALID"
        );
        flow.record_attempt("k2", "n2", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        assert_eq!(
            code(flow.record_attempt("k2", "n2", true, 2, Outcome::ConfirmedSuccess)),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert_eq!(
            code(flow.record_attempt("k3", "n3", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_ATTEMPT_INVALID"
        );
    }

    #[test]
    fn unknown_outcome_requires_probe_before_retry() {
        let mut flow = state(3);
        let decision = flow
            .record_attempt("k1", "n1", true, 1, Outcome::Unknown)
            .unwrap();
        assert_eq!(
            decision,
            RecoveryDecision::ProbeReceipt {
                action_key: "k1".to_string()
            }
        );
        assert_eq!(
            code(flow.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        let review = flow.record_probe("k1", ProbeResult::Inconclusive).unwrap();
        assert_eq!(
            review,
            RecoveryDecision::ManualReview {
                action_key: "k1".to_string(),
                reason: ManualItemReason::UnknownOutcome,
            }
        );
        assert_eq!(flow.inbox().len(), 1);
        let retry = flow
            .record_probe("k1", ProbeResult::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            retry,
            RecoveryDecision::Retry {
                action_key: "k1".to_string(),
                next_attempt: 2,
                delay_ms: 100
            }
        );
        assert_eq!(
            code(flow.record_probe("k1", ProbeResult::ConfirmedSuccess)),
            "GRAPH_RECOVERY_PROBE_NOT_PENDING"
        );
        flow.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        let exhausted = flow
            .record_attempt("k1", "n1", true, 3, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            exhausted,
            RecoveryDecision::ManualReview {
                action_key: "k1".to_string(),
                reason: ManualItemReason::RetriesExhausted,
            }
        );
        assert_eq!(flow.inbox().len(), 1);
        assert_eq!(flow.inbox()[0].reason(), ManualItemReason::RetriesExhausted);
        assert!(!flow
            .inbox()
            .iter()
            .any(|item| item.reason() == ManualItemReason::UnknownOutcome));
    }

    #[test]
    fn probe_resolved_success_settles() {
        let mut flow = state(3);
        flow.record_attempt("k1", "n1", true, 1, Outcome::Unknown)
            .unwrap();
        let settled = flow
            .record_probe("k1", ProbeResult::ConfirmedSuccess)
            .unwrap();
        assert_eq!(
            settled,
            RecoveryDecision::Settled {
                action_key: "k1".to_string()
            }
        );
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(
            code(flow.record_probe("ghost", ProbeResult::ConfirmedSuccess)),
            "GRAPH_RECOVERY_KEY_UNKNOWN"
        );
        assert!(flow.inbox().is_empty());
    }

    #[test]
    fn probe_success_clears_stale_unknown_outcome_item() {
        let mut reasons = std::collections::HashSet::new();
        reasons.insert(ManualItemReason::UnknownOutcome);
        assert!(reasons.contains(&ManualItemReason::UnknownOutcome));
        assert!(!reasons.contains(&ManualItemReason::RetriesExhausted));
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("a", ProbeResult::Inconclusive).unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("c", ProbeResult::Inconclusive).unwrap();
        assert_eq!(flow.inbox().len(), 3);
        let revision = flow.revision();
        let settled = flow
            .record_probe("a", ProbeResult::ConfirmedSuccess)
            .unwrap();
        assert_eq!(
            settled,
            RecoveryDecision::Settled {
                action_key: "a".to_string()
            }
        );
        assert!(flow.revision() > revision);
        assert_eq!(flow.records().len(), 3);
        assert_eq!(
            flow.record("a").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(flow.record("a").unwrap().attempts(), 1);
        assert_eq!(
            flow.record("b").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(flow.record("c").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(flow.inbox().len(), 2);
        assert!(!flow
            .inbox()
            .iter()
            .any(|item| item.action_key() == "a"
                && item.reason() == ManualItemReason::UnknownOutcome));
        assert!(flow
            .inbox()
            .iter()
            .any(|item| item.action_key() == "b"
                && item.reason() == ManualItemReason::RetriesExhausted));
        assert!(flow
            .inbox()
            .iter()
            .any(|item| item.action_key() == "c"
                && item.reason() == ManualItemReason::UnknownOutcome));
        let parsed = RecoveryState::parse(&flow.encode().unwrap()).unwrap();
        assert_eq!(parsed, flow);
    }

    #[test]
    fn probe_failure_clears_stale_unknown_outcome_item() {
        let mut flow = state(3);
        flow.record_attempt("a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("a", ProbeResult::Inconclusive).unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("b", ProbeResult::Inconclusive).unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("c", ProbeResult::Inconclusive).unwrap();
        assert_eq!(flow.inbox().len(), 3);
        let revision = flow.revision();
        let retry = flow
            .record_probe("a", ProbeResult::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            retry,
            RecoveryDecision::Retry {
                action_key: "a".to_string(),
                next_attempt: 2,
                delay_ms: 100
            }
        );
        assert!(flow.revision() > revision);
        assert_eq!(flow.record("a").unwrap().outcome(), Outcome::ConfirmedFailure);
        assert_eq!(flow.record("a").unwrap().attempts(), 1);
        assert_eq!(flow.record("b").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(flow.record("c").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(flow.inbox().len(), 2);
        assert!(!flow
            .inbox()
            .iter()
            .any(|item| item.action_key() == "a"
                && item.reason() == ManualItemReason::UnknownOutcome));
        assert!(flow
            .inbox()
            .iter()
            .any(|item| item.action_key() == "b"
                && item.reason() == ManualItemReason::UnknownOutcome));
        assert!(flow
            .inbox()
            .iter()
            .any(|item| item.action_key() == "c"
                && item.reason() == ManualItemReason::UnknownOutcome));
        let parsed = RecoveryState::parse(&flow.encode().unwrap()).unwrap();
        assert_eq!(parsed, flow);
    }

    #[test]
    fn probe_failure_at_bound_clears_unknown_outcome_and_keeps_manual_review() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("a", ProbeResult::Inconclusive).unwrap();
        assert_eq!(flow.inbox().len(), 1);
        assert_eq!(flow.inbox()[0].action_key(), "a");
        assert_eq!(flow.inbox()[0].reason(), ManualItemReason::UnknownOutcome);
        let review = flow
            .record_probe("a", ProbeResult::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            review,
            RecoveryDecision::ManualReview {
                action_key: "a".to_string(),
                reason: ManualItemReason::RetriesExhausted,
            }
        );
        assert_eq!(flow.record("a").unwrap().outcome(), Outcome::ConfirmedFailure);
        assert_eq!(flow.inbox().len(), 1);
        assert_eq!(flow.inbox()[0].action_key(), "a");
        assert_eq!(flow.inbox()[0].reason(), ManualItemReason::RetriesExhausted);
        let parsed = RecoveryState::parse(&flow.encode().unwrap()).unwrap();
        assert_eq!(parsed, flow);
    }

    #[test]
    fn compensation_reverses_confirmed_successes_and_never_irreversible_records() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let failed = flow
            .record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            failed,
            RecoveryDecision::ManualReview {
                action_key: "d".to_string(),
                reason: ManualItemReason::RetriesExhausted,
            }
        );
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "d");
        let step_keys: Vec<&str> = plan.steps().iter().map(|step| step.action_key()).collect();
        assert_eq!(step_keys, vec!["c", "a"]);
        let comp_keys: Vec<&str> = plan
            .steps()
            .iter()
            .map(|step| step.compensation_key())
            .collect();
        assert_eq!(comp_keys, vec!["comp:c", "comp:a"]);
        let blocked: Vec<&str> = plan
            .blocked()
            .iter()
            .map(|item| item.action_key())
            .collect();
        assert_eq!(blocked, vec!["b"]);
        assert!(!plan.complete());
        assert_eq!(flow.inbox().len(), 2);
        assert!(flow.inbox().iter().any(|item| item.action_key() == "b"
            && item.reason() == ManualItemReason::UncompensableIrreversible));
        let replay = flow.build_compensation_plan().unwrap();
        assert_eq!(replay, plan);
        assert_eq!(flow.inbox().len(), 2);
    }

    #[test]
    fn compensation_is_blocked_by_unknown_and_absent_without_partial_failure() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            code(flow.build_compensation_plan()),
            "GRAPH_RECOVERY_COMPENSATION_BLOCKED"
        );

        let mut settled = state(1);
        settled
            .record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        assert_eq!(
            code(settled.build_compensation_plan()),
            "GRAPH_RECOVERY_NO_PARTIAL_FAILURE"
        );

        let mut failed_first = state(1);
        failed_first
            .record_attempt("a", "na", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            code(failed_first.build_compensation_plan()),
            "GRAPH_RECOVERY_NO_PARTIAL_FAILURE"
        );
    }

    #[test]
    fn unknown_after_failure_blocks_compensation() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("e", "ne", true, 1, Outcome::Unknown)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(flow.build_compensation_plan()),
            "GRAPH_RECOVERY_COMPENSATION_BLOCKED"
        );
        assert_eq!(flow.revision(), revision);
        assert_eq!(flow.inbox().len(), 1);
        assert_eq!(flow.inbox()[0].action_key(), "d");

        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.build_compensation_plan().unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(flow.build_compensation_plan()),
            "GRAPH_RECOVERY_COMPENSATION_BLOCKED"
        );
        assert_eq!(flow.revision(), revision);
    }

    #[test]
    fn probe_resolved_success_is_compensable_after_later_terminal_failure() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("a", ProbeResult::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("b", "nb", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "b");
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].action_key(), "a");
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
        assert!(plan.complete());
    }

    #[test]
    fn policy_bounds_and_persisted_state_validation() {
        assert_eq!(
            code(RetryPolicy::new(0, 100, 250)),
            "GRAPH_RECOVERY_POLICY_INVALID"
        );
        assert_eq!(
            code(RetryPolicy::new(11, 100, 250)),
            "GRAPH_RECOVERY_POLICY_INVALID"
        );
        assert_eq!(
            code(RetryPolicy::new(3, 0, 250)),
            "GRAPH_RECOVERY_POLICY_INVALID"
        );
        assert_eq!(
            code(RetryPolicy::new(3, 300, 250)),
            "GRAPH_RECOVERY_POLICY_INVALID"
        );
        assert_eq!(
            code(RecoveryState::new(
                "",
                "flow-1",
                RetryPolicy::new(3, 100, 250).unwrap()
            )),
            "GRAPH_RECOVERY_INPUT_INVALID"
        );

        let mut flow = state(3);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("b", ProbeResult::Inconclusive).unwrap();
        let parsed = RecoveryState::parse(&flow.encode().unwrap()).unwrap();
        assert_eq!(parsed, flow);
        assert_eq!(parsed.policy().max_attempts(), 3);
        assert_eq!(parsed.inbox().len(), 1);

        let duplicated = r#"{"version":1,"tenantId":"tenant-1","flowId":"flow-1","policy":{"maxAttempts":3,"baseDelayMs":100,"maxDelayMs":250},"revision":1,"records":[{"key":"a","nodeId":"na","outcome":"confirmedSuccess","attempts":1,"reversible":true},{"key":"a","nodeId":"na","outcome":"confirmedSuccess","attempts":1,"reversible":true}],"inbox":[]}"#;
        assert_eq!(
            code(RecoveryState::parse(duplicated)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
        let over_attempted = r#"{"version":1,"tenantId":"tenant-1","flowId":"flow-1","policy":{"maxAttempts":3,"baseDelayMs":100,"maxDelayMs":250},"revision":1,"records":[{"key":"a","nodeId":"na","outcome":"confirmedFailure","attempts":4,"reversible":true}],"inbox":[]}"#;
        assert_eq!(
            code(RecoveryState::parse(over_attempted)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
        let unknown_field = r#"{"version":1,"tenantId":"tenant-1","flowId":"flow-1","policy":{"maxAttempts":3,"baseDelayMs":100,"maxDelayMs":250},"revision":1,"records":[],"inbox":[],"extra":1}"#;
        assert_eq!(
            code(RecoveryState::parse(unknown_field)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
    }

    #[test]
    fn unknown_blocks_retry_while_confirmed_failure_allows_it() {
        let mut flow = state(3);
        flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_attempt("f", "nf", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            code(flow.record_attempt("u", "nu", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        assert_eq!(
            flow.record_attempt("f", "nf", true, 2, Outcome::ConfirmedFailure)
                .unwrap(),
            RecoveryDecision::Retry {
                action_key: "f".to_string(),
                next_attempt: 3,
                delay_ms: 200
            }
        );
        flow.record_probe("u", ProbeResult::Inconclusive).unwrap();
        assert_eq!(flow.record("u").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(
            code(flow.record_attempt("u", "nu", true, 2, Outcome::ConfirmedSuccess)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        flow.record_probe("u", ProbeResult::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            flow.record_attempt("u", "nu", true, 2, Outcome::ConfirmedFailure)
                .unwrap(),
            RecoveryDecision::Retry {
                action_key: "u".to_string(),
                next_attempt: 3,
                delay_ms: 200
            }
        );
    }

    #[test]
    fn idempotency_conflict_on_identity_and_stale_attempt() {
        let mut flow = state(3);
        let first = flow
            .record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
                .unwrap(),
            first
        );
        assert_eq!(flow.revision(), revision);
        assert_eq!(
            code(flow.record_attempt("u", "nu", true, 1, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert_eq!(
            code(flow.record_attempt("u", "other", true, 1, Outcome::Unknown)),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert_eq!(
            code(flow.record_attempt("u", "nu", false, 1, Outcome::Unknown)),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        flow.record_probe("u", ProbeResult::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("u", "nu", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            code(flow.record_attempt("u", "nu", true, 1, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert_eq!(flow.record("u").unwrap().attempts(), 2);
    }

    #[test]
    fn bounded_compensation_requires_terminal_failure_and_respects_limits() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            code(flow.build_compensation_plan()),
            "GRAPH_RECOVERY_NO_PARTIAL_FAILURE"
        );
        flow.record_attempt("c", "nc", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "c");
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].action_key(), "a");
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
        assert_eq!(plan.blocked().len(), 1);
        assert_eq!(plan.blocked()[0].action_key(), "b");
        assert!(!plan.complete());

        let mut irreversible = state(1);
        irreversible
            .record_attempt("a", "na", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        irreversible
            .record_attempt("b", "nb", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let blocked_plan = irreversible.build_compensation_plan().unwrap();
        assert!(blocked_plan.steps().is_empty());
        assert_eq!(blocked_plan.blocked().len(), 1);
        assert!(!blocked_plan.complete());

        let mut bounded = state(1);
        for index in 0..MAX_ACTIONS {
            bounded
                .record_attempt(
                    &format!("k{index}"),
                    "n",
                    true,
                    1,
                    Outcome::ConfirmedSuccess,
                )
                .unwrap();
        }
        assert_eq!(
            code(bounded.record_attempt("overflow", "n", true, 1, Outcome::ConfirmedSuccess)),
            "GRAPH_RECOVERY_LIMIT_INVALID"
        );
    }

    #[test]
    fn durable_receipt_mismatch_is_rejected_after_restoration() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.build_compensation_plan().unwrap();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let encoded = flow.encode().unwrap();
        assert_eq!(RecoveryState::parse(&encoded).unwrap(), flow);
        let replayed_key = encoded.replace(
            "\"key\":\"comp:c\",\"nodeId\":\"nc\"",
            "\"key\":\"comp:c\",\"nodeId\":\"na\"",
        );
        assert_eq!(
            code(RecoveryState::parse(&replayed_key)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
        let orphaned = encoded.replace("\"key\":\"comp:c\"", "\"key\":\"comp:zz\"");
        assert_eq!(
            code(RecoveryState::parse(&orphaned)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
        let flipped = encoded.replace(
            "\"key\":\"comp:c\",\"nodeId\":\"nc\",\"outcome\":\"confirmedSuccess\",\"attempts\":1,\"reversible\":true",
            "\"key\":\"comp:c\",\"nodeId\":\"nc\",\"outcome\":\"confirmedSuccess\",\"attempts\":1,\"reversible\":false",
        );
        assert_eq!(
            code(RecoveryState::parse(&flipped)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );

        let mut shared = state(1);
        shared
            .record_attempt("a", "n", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        shared
            .record_attempt("b", "n", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        shared
            .record_attempt("d", "n", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        shared.build_compensation_plan().unwrap();
        let encoded = shared.encode().unwrap();
        assert_eq!(RecoveryState::parse(&encoded).unwrap(), shared);
        let moved = encoded.replace(
            "\"actionKey\":\"b\",\"nodeId\":\"n\",\"reason\":\"uncompensableIrreversible\"",
            "\"actionKey\":\"a\",\"nodeId\":\"n\",\"reason\":\"uncompensableIrreversible\"",
        );
        assert_eq!(
            code(RecoveryState::parse(&moved)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );

        let mut versioned = state(3);
        versioned
            .record_attempt("f1", "n", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        versioned
            .record_attempt("f2", "n", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        versioned
            .record_attempt("f2", "n", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        versioned
            .record_attempt("f2", "n", true, 3, Outcome::ConfirmedFailure)
            .unwrap();
        let encoded = versioned.encode().unwrap();
        assert_eq!(RecoveryState::parse(&encoded).unwrap(), versioned);
        let stale = encoded.replace("\"actionKey\":\"f2\"", "\"actionKey\":\"f1\"");
        assert_eq!(
            code(RecoveryState::parse(&stale)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );

        let mut probed = state(3);
        probed
            .record_attempt("u", "n", true, 1, Outcome::Unknown)
            .unwrap();
        probed
            .record_attempt("a", "n", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        probed.record_probe("u", ProbeResult::Inconclusive).unwrap();
        let encoded = probed.encode().unwrap();
        let moved = encoded.replace("\"actionKey\":\"u\"", "\"actionKey\":\"a\"");
        assert_eq!(
            code(RecoveryState::parse(&moved)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
    }

    #[test]
    fn policy_override_cannot_terminalize_pending_failure() {
        let mut flow = state(3);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("f", "nf", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        assert_eq!(
            code(flow.build_compensation_plan()),
            "GRAPH_RECOVERY_NO_PARTIAL_FAILURE"
        );
        let encoded = flow.encode().unwrap();
        assert_eq!(RecoveryState::parse(&encoded).unwrap(), flow);
        let lowered = encoded.replace("\"maxAttempts\":3", "\"maxAttempts\":1");
        assert_ne!(lowered, encoded);
        assert_eq!(
            code(RecoveryState::parse(&lowered)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
        let mut exhausted = state(1);
        exhausted
            .record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        exhausted
            .record_attempt("f", "nf", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let encoded = exhausted.encode().unwrap();
        let raised = encoded.replace("\"maxAttempts\":1", "\"maxAttempts\":3");
        assert_ne!(raised, encoded);
        assert_eq!(
            code(RecoveryState::parse(&raised)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
    }

    #[test]
    fn compensation_receipt_is_never_a_target() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "d");
        let steps: Vec<&str> = plan
            .steps()
            .iter()
            .map(|step| step.action_key())
            .collect();
        assert_eq!(steps, vec!["a"]);
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
        assert!(plan.blocked().is_empty());
    }

    #[test]
    fn exhausted_receipt_does_not_trigger_compensation_plan() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "d");
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
    }

    #[test]
    fn checkpoint_with_rewound_revision_is_rejected() {
        let mut flow = state(3);
        flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("k1", "n1", true, 3, Outcome::ConfirmedFailure)
            .unwrap();
        let encoded = flow.encode().unwrap();
        assert_eq!(RecoveryState::parse(&encoded).unwrap(), flow);
        let rewound = encoded.replace("\"revision\":3", "\"revision\":2");
        assert_ne!(rewound, encoded);
        assert_eq!(
            code(RecoveryState::parse(&rewound)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
        let zeroed = encoded.replace("\"revision\":3", "\"revision\":0");
        assert_eq!(
            code(RecoveryState::parse(&zeroed)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
    }

    #[test]
    fn compensation_plan_reverses_blocked_and_rejects_receipt_for_uncertain_base() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        assert_eq!(
            code(flow.record_attempt(
                "comp:u",
                "nu",
                true,
                1,
                Outcome::ConfirmedSuccess
            )),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert!(flow.record("comp:u").is_none());
        flow.record_probe("u", ProbeResult::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        let step_keys: Vec<&str> = plan
            .steps()
            .iter()
            .map(|step| step.action_key())
            .collect();
        assert_eq!(step_keys, vec!["u", "b"]);
        let blocked: Vec<&str> = plan
            .blocked()
            .iter()
            .map(|item| item.action_key())
            .collect();
        assert_eq!(blocked, vec!["c", "a"]);
        let inbox_blocked: Vec<&str> = flow
            .inbox()
            .iter()
            .filter(|item| item.reason() == ManualItemReason::UncompensableIrreversible)
            .map(|item| item.action_key())
            .collect();
        assert_eq!(inbox_blocked, vec!["c", "a"]);
    }

    #[test]
    fn compensation_receipt_rejects_irreversible_and_nested_keys() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(flow.record_attempt(
                "comp:a",
                "na",
                false,
                1,
                Outcome::ConfirmedSuccess
            )),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert!(flow.record("comp:a").is_none());
        assert_eq!(flow.revision(), revision);
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(flow.record_attempt(
                "comp:comp:a",
                "na",
                true,
                1,
                Outcome::ConfirmedSuccess
            )),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert!(flow.record("comp:comp:a").is_none());
        assert_eq!(flow.revision(), revision);
        assert_eq!(RecoveryState::parse(&flow.encode().unwrap()).unwrap(), flow);
    }

    #[test]
    fn long_base_compensation_key_round_trips_and_plain_long_key_is_rejected() {
        let base = "a".repeat(MAX_KEY_CHARS);
        let comp = format!("comp:{}", base);
        let mut flow = state(1);
        flow.record_attempt(&base, "n", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].action_key(), base.as_str());
        assert_eq!(plan.steps()[0].compensation_key(), comp.as_str());
        flow.record_attempt(&comp, "n", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        assert_eq!(RecoveryState::parse(&flow.encode().unwrap()).unwrap(), flow);
        assert_eq!(
            code(flow.record_attempt(
                &"b".repeat(MAX_KEY_CHARS + 1),
                "n",
                true,
                1,
                Outcome::ConfirmedSuccess
            )),
            "GRAPH_RECOVERY_INPUT_INVALID"
        );
        assert_eq!(
            code(flow.record_attempt(
                &format!("comp:{}", "c".repeat(MAX_KEY_CHARS + 1)),
                "n",
                true,
                1,
                Outcome::ConfirmedSuccess
            )),
            "GRAPH_RECOVERY_INPUT_INVALID"
        );

        let mut failed = state(1);
        failed
            .record_attempt(&base, "n", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        failed
            .record_attempt(&comp, "n", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        assert!(failed
            .inbox()
            .iter()
            .any(|item| item.action_key() == comp.as_str()
                && item.reason() == ManualItemReason::RetriesExhausted));
        assert_eq!(
            RecoveryState::parse(&failed.encode().unwrap()).unwrap(),
            failed
        );
    }

    #[test]
    fn unknown_outcome_survives_owner_release_and_restart_without_second_effect() {
        let mut flow = state(3);
        flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        let encoded = flow.encode().unwrap();
        let released = encoded.replacen(
            "\"revision\":1,\"records\"",
            "\"revision\":2,\"records\"",
            1,
        );
        assert_ne!(released, encoded);
        let mut restarted = RecoveryState::parse(&released).unwrap();
        assert_eq!(restarted.revision(), 2);
        assert_eq!(restarted.record("u").unwrap().attempts(), 1);
        assert_eq!(restarted.record("u").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(
            code(restarted.record_attempt(
                "u",
                "nu",
                true,
                2,
                Outcome::ConfirmedSuccess
            )),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        assert_eq!(restarted.record("u").unwrap().attempts(), 1);
        let review = restarted
            .record_probe("u", ProbeResult::Inconclusive)
            .unwrap();
        assert_eq!(
            review,
            RecoveryDecision::ManualReview {
                action_key: "u".to_string(),
                reason: ManualItemReason::UnknownOutcome,
            }
        );
        let mut restarted = RecoveryState::parse(&restarted.encode().unwrap()).unwrap();
        assert_eq!(restarted.record("u").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(restarted.record("u").unwrap().attempts(), 1);
        assert!(restarted
            .inbox()
            .iter()
            .any(|item| item.action_key() == "u"
                && item.reason() == ManualItemReason::UnknownOutcome));
        assert_eq!(
            code(restarted.record_attempt(
                "u",
                "nu",
                true,
                2,
                Outcome::ConfirmedFailure
            )),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        assert_eq!(
            restarted
                .record_attempt("u", "nu", true, 1, Outcome::Unknown)
                .unwrap(),
            RecoveryDecision::ProbeReceipt {
                action_key: "u".to_string()
            }
        );
        assert_eq!(restarted.record("u").unwrap().attempts(), 1);
        let retry = restarted
            .record_probe("u", ProbeResult::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            retry,
            RecoveryDecision::Retry {
                action_key: "u".to_string(),
                next_attempt: 2,
                delay_ms: 100
            }
        );
        restarted
            .record_attempt("u", "nu", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(restarted.record("u").unwrap().attempts(), 2);
        assert_eq!(
            RecoveryState::parse(&restarted.encode().unwrap()).unwrap(),
            restarted
        );
    }

    #[test]
    fn confirmed_failure_prior_neither_blocks_nor_enters_compensation() {
        let mut flow = state(2);
        flow.record_attempt("f", "nf", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("u", ProbeResult::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(flow.record_attempt(
                "comp:f",
                "nf",
                true,
                1,
                Outcome::ConfirmedSuccess
            )),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
        assert!(flow.record("comp:f").is_none());
        assert_eq!(flow.revision(), revision);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "d");
        let steps: Vec<&str> = plan
            .steps()
            .iter()
            .map(|step| step.action_key())
            .collect();
        assert_eq!(steps, vec!["a"]);
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
        assert!(plan.blocked().is_empty());
        assert!(plan.complete());
    }

    #[test]
    fn probe_confirmed_terminal_failure_selects_compensation() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        assert_eq!(
            code(flow.build_compensation_plan()),
            "GRAPH_RECOVERY_NO_PARTIAL_FAILURE"
        );
        flow.record_probe("u", ProbeResult::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "u");
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].action_key(), "a");
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
        assert!(plan.complete());
    }

    #[test]
    fn prior_unknown_receipt_blocks_plan_until_probe_resolves_it() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("comp:a", ProbeResult::Inconclusive)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(flow.build_compensation_plan()),
            "GRAPH_RECOVERY_COMPENSATION_BLOCKED"
        );
        assert_eq!(flow.revision(), revision);
        assert!(flow.inbox().iter().any(|item| item.action_key() == "comp:a"
            && item.reason() == ManualItemReason::UnknownOutcome));
        assert_eq!(RecoveryState::parse(&flow.encode().unwrap()).unwrap(), flow);
        flow.record_probe("comp:a", ProbeResult::ConfirmedSuccess)
            .unwrap();
        assert!(!flow
            .inbox()
            .iter()
            .any(|item| item.action_key() == "comp:a"));
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "d");
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
        assert!(plan.complete());
        assert_eq!(RecoveryState::parse(&flow.encode().unwrap()).unwrap(), flow);
    }

    #[test]
    fn compensation_receipt_before_its_base_is_rejected_after_restoration() {
        let receipt_first = r#"{"version":1,"tenantId":"tenant-1","flowId":"flow-1","policy":{"maxAttempts":1,"baseDelayMs":100,"maxDelayMs":250},"revision":2,"records":[{"key":"comp:a","nodeId":"na","outcome":"unknown","attempts":1,"reversible":true},{"key":"a","nodeId":"na","outcome":"confirmedSuccess","attempts":1,"reversible":true}],"inbox":[]}"#;
        assert_eq!(
            code(RecoveryState::parse(receipt_first)),
            "GRAPH_RECOVERY_STATE_INVALID"
        );
        let base_first = r#"{"version":1,"tenantId":"tenant-1","flowId":"flow-1","policy":{"maxAttempts":1,"baseDelayMs":100,"maxDelayMs":250},"revision":2,"records":[{"key":"a","nodeId":"na","outcome":"confirmedSuccess","attempts":1,"reversible":true},{"key":"comp:a","nodeId":"na","outcome":"unknown","attempts":1,"reversible":true}],"inbox":[]}"#;
        assert!(RecoveryState::parse(base_first).is_ok());
    }
}
