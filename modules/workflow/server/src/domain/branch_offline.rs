use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldMode {
    Locked,
    Ranged { min: i64, max: i64 },
    Delegated { min: i64, max: i64 },
}

impl FieldMode {
    pub fn contains(mode: Self, value: i64) -> bool {
        match mode {
            Self::Locked => false,
            Self::Ranged { min, max } | Self::Delegated { min, max } => {
                min <= value && value <= max
            }
        }
    }

    pub fn valid(mode: Self) -> bool {
        match mode {
            Self::Locked => true,
            Self::Ranged { min, max } | Self::Delegated { min, max } => min <= max,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OfflinePolicy {
    pub field_id: String,
    pub mode: FieldMode,
    pub can_write: bool,
    pub grant_revision: String,
    pub version: i64,
    pub fresh_until: Option<i64>,
}

impl OfflinePolicy {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.field_id)
            || !valid_text(&self.grant_revision)
            || self.version <= 0
            || self.fresh_until.is_some_and(|until| until <= 0)
            || !FieldMode::valid(self.mode)
        {
            return Err(policy_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldWrite {
    pub field_id: String,
    pub value: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueuedWork {
    pub work_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub fields: Vec<FieldWrite>,
    pub policies: Vec<OfflinePolicy>,
    pub queued_at: i64,
}

impl QueuedWork {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.work_id)
            || !valid_text(&self.company_id)
            || !valid_text(&self.branch_id)
            || self.queued_at <= 0
            || self.fields.is_empty()
        {
            return Err(work_invalid());
        }
        for policy in &self.policies {
            policy.validate()?;
        }
        for (index, field) in self.fields.iter().enumerate() {
            if !valid_text(&field.field_id)
                || self.fields[..index]
                    .iter()
                    .any(|seen| seen.field_id == field.field_id)
                || self
                    .policies
                    .iter()
                    .filter(|policy| policy.field_id == field.field_id)
                    .count()
                    != 1
            {
                return Err(work_invalid());
            }
        }
        if self.policies.iter().any(|policy| {
            self.fields
                .iter()
                .filter(|field| field.field_id == policy.field_id)
                .count()
                != 1
        }) {
            return Err(work_invalid());
        }
        Ok(())
    }

    pub fn policy(&self, field_id: &str) -> Option<&OfflinePolicy> {
        self.policies
            .iter()
            .find(|policy| policy.field_id == field_id)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevokedField {
    pub field_id: String,
    pub revoked_at: i64,
}

impl RevokedField {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_text(&self.field_id) || self.revoked_at <= 0 {
            return Err(work_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldConflict {
    pub field_id: String,
    pub error: BusinessError,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppliedField {
    pub field_id: String,
    pub value: i64,
    pub policy_version: i64,
    pub grant_revision: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkStatus {
    Reconciled,
    Conflicted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkOutcome {
    pub work_id: String,
    pub status: WorkStatus,
    pub applied: Vec<AppliedField>,
    pub conflicts: Vec<FieldConflict>,
}

pub fn plan_queued_work(work: &QueuedWork) -> Result<(), BusinessError> {
    work.validate()?;
    for field in &work.fields {
        let policy = work.policy(&field.field_id).ok_or_else(not_registered)?;
        admit(policy, field.value, work.queued_at)?;
    }
    Ok(())
}

pub fn reconcile_queued_work(
    work: &QueuedWork,
    current: &[OfflinePolicy],
    revoked: &[RevokedField],
    now: i64,
) -> Result<WorkOutcome, BusinessError> {
    work.validate()?;
    validate_current(current, revoked)?;
    let mut applied = Vec::with_capacity(work.fields.len());
    let mut conflicts = Vec::new();
    for field in &work.fields {
        let snapshot = work.policy(&field.field_id).ok_or_else(not_registered)?;
        match reconcile_field(field, snapshot, current, revoked, now) {
            Ok(candidate) => applied.push(candidate),
            Err(error) => conflicts.push(FieldConflict {
                field_id: field.field_id.clone(),
                error,
            }),
        }
    }
    if conflicts.is_empty() {
        Ok(WorkOutcome {
            work_id: work.work_id.clone(),
            status: WorkStatus::Reconciled,
            applied,
            conflicts,
        })
    } else {
        Ok(WorkOutcome {
            work_id: work.work_id.clone(),
            status: WorkStatus::Conflicted,
            applied: Vec::new(),
            conflicts,
        })
    }
}

fn reconcile_field(
    field: &FieldWrite,
    snapshot: &OfflinePolicy,
    current: &[OfflinePolicy],
    revoked: &[RevokedField],
    now: i64,
) -> Result<AppliedField, BusinessError> {
    if revoked.iter().any(|entry| entry.field_id == field.field_id) {
        return Err(revoked_error());
    }
    let policy = current
        .iter()
        .find(|policy| policy.field_id == field.field_id)
        .ok_or_else(not_registered)?;
    if policy.version < snapshot.version
        || (policy.version == snapshot.version && policy.grant_revision != snapshot.grant_revision)
    {
        return Err(stale());
    }
    admit(policy, field.value, now)?;
    Ok(AppliedField {
        field_id: field.field_id.clone(),
        value: field.value,
        policy_version: policy.version,
        grant_revision: policy.grant_revision.clone(),
    })
}

fn admit(policy: &OfflinePolicy, value: i64, now: i64) -> Result<(), BusinessError> {
    if policy.fresh_until.is_none_or(|until| now >= until) {
        return Err(expired());
    }
    if !policy.can_write {
        return Err(write_denied());
    }
    match policy.mode {
        FieldMode::Locked => Err(locked()),
        mode if FieldMode::contains(mode, value) => Ok(()),
        _ => Err(out_of_range()),
    }
}

fn validate_current(
    current: &[OfflinePolicy],
    revoked: &[RevokedField],
) -> Result<(), BusinessError> {
    for entry in revoked {
        entry.validate()?;
    }
    for (index, policy) in current.iter().enumerate() {
        policy.validate()?;
        if current[..index]
            .iter()
            .any(|seen| seen.field_id == policy.field_id)
        {
            return Err(policy_invalid());
        }
    }
    Ok(())
}

fn valid_text(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn work_invalid() -> BusinessError {
    BusinessError::invalid(
        "BRANCH_OFFLINE_WORK_INVALID",
        "Queued branch work is invalid. Queue it again under the current field policies.",
    )
}

fn policy_invalid() -> BusinessError {
    BusinessError::invalid(
        "BRANCH_OFFLINE_POLICY_INVALID",
        "This field policy is invalid. Refresh the field policies and try again.",
    )
}

fn not_registered() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_NOT_REGISTERED",
        "This field is not registered for sharing on this pair.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_STALE",
        "This field sharing policy is not at the current grant revision.",
    )
}

fn expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_EXPIRED",
        "This field permission expired. Reconnect to request fresh permission.",
    )
}

fn write_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_WRITE_DENIED",
        "This field may not be written under its current permission.",
    )
}

fn locked() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_LOCKED",
        "This field is locked and rejects every write.",
    )
}

fn out_of_range() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SHARING_VALUE_OUT_OF_RANGE",
        "This value is outside the most recent fresh permission range for this field.",
    )
}

fn revoked_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_REVOKED",
        "This field sharing permission was revoked. A successor grant at a higher field version is required.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_bound_counts_unicode_scalars() {
        assert!(valid_text(&"é".repeat(200)));
        assert!(!valid_text(&"é".repeat(201)));
    }

    fn policy(field_id: &str, mode: FieldMode) -> OfflinePolicy {
        OfflinePolicy {
            field_id: field_id.to_owned(),
            mode,
            can_write: true,
            grant_revision: "rev-1".to_owned(),
            version: 1,
            fresh_until: Some(1_000),
        }
    }

    fn work(fields: Vec<FieldWrite>, policies: Vec<OfflinePolicy>) -> QueuedWork {
        QueuedWork {
            work_id: "work-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            fields,
            policies,
            queued_at: 100,
        }
    }

    fn write(field_id: &str, value: i64) -> FieldWrite {
        FieldWrite {
            field_id: field_id.to_owned(),
            value,
        }
    }

    #[test]
    fn queues_in_range_against_original_snapshot() {
        let queued = work(
            vec![write("amount", 2_100)],
            vec![policy(
                "amount",
                FieldMode::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
            )],
        );
        assert_eq!(plan_queued_work(&queued), Ok(()));
    }

    #[test]
    fn rejects_known_out_of_range_while_offline() {
        let queued = work(
            vec![write("amount", 3_500)],
            vec![policy(
                "amount",
                FieldMode::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
            )],
        );
        assert_eq!(
            plan_queued_work(&queued).unwrap_err().code,
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
    }

    #[test]
    fn rejects_locked_no_write_and_expired_snapshot() {
        let locked = work(
            vec![write("amount", 1)],
            vec![policy("amount", FieldMode::Locked)],
        );
        assert_eq!(
            plan_queued_work(&locked).unwrap_err().code,
            "FIELD_SHARING_LOCKED"
        );
        let mut denied = policy("amount", FieldMode::Delegated { min: 0, max: 9 });
        denied.can_write = false;
        let denied = work(vec![write("amount", 1)], vec![denied]);
        assert_eq!(
            plan_queued_work(&denied).unwrap_err().code,
            "FIELD_SHARING_WRITE_DENIED"
        );
        let mut expired = policy("amount", FieldMode::Delegated { min: 0, max: 9 });
        expired.fresh_until = Some(100);
        let expired = work(vec![write("amount", 1)], vec![expired]);
        assert_eq!(
            plan_queued_work(&expired).unwrap_err().code,
            "FIELD_SHARING_POLICY_EXPIRED"
        );
    }

    #[test]
    fn missing_fresh_until_never_admits() {
        let ranged = FieldMode::Ranged { min: 0, max: 9_999 };
        let mut open = policy("amount", ranged);
        open.fresh_until = None;
        let queued = work(vec![write("amount", 100)], vec![open.clone()]);
        assert_eq!(
            plan_queued_work(&queued).unwrap_err().code,
            "FIELD_SHARING_POLICY_EXPIRED"
        );
        let outcome = reconcile_queued_work(&queued, &[open], &[], 999_999).unwrap();
        assert_eq!(outcome.status, WorkStatus::Conflicted);
        assert!(outcome.applied.is_empty());
        assert_eq!(outcome.conflicts.len(), 1);
        assert_eq!(
            outcome.conflicts[0].error.code,
            "FIELD_SHARING_POLICY_EXPIRED"
        );
    }

    #[test]
    fn rejects_unregistered_duplicate_and_orphan_fields() {
        let missing = work(vec![write("ghost", 1)], vec![]);
        assert_eq!(
            plan_queued_work(&missing).unwrap_err().code,
            "BRANCH_OFFLINE_WORK_INVALID"
        );
        let ranged = FieldMode::Ranged { min: 0, max: 9 };
        let duplicate = work(
            vec![write("amount", 1), write("amount", 2)],
            vec![policy("amount", ranged)],
        );
        assert_eq!(
            plan_queued_work(&duplicate).unwrap_err().code,
            "BRANCH_OFFLINE_WORK_INVALID"
        );
        let orphan = work(
            vec![write("amount", 1)],
            vec![policy("amount", ranged), policy("note", ranged)],
        );
        assert_eq!(
            plan_queued_work(&orphan).unwrap_err().code,
            "BRANCH_OFFLINE_WORK_INVALID"
        );
    }

    #[test]
    fn reconciles_when_current_policy_still_admits_value() {
        let queued = work(
            vec![write("amount", 2_100)],
            vec![policy(
                "amount",
                FieldMode::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
            )],
        );
        let mut current = policy(
            "amount",
            FieldMode::Ranged {
                min: 2_000,
                max: 3_000,
            },
        );
        current.version = 2;
        current.grant_revision = "rev-2".to_owned();
        let outcome = reconcile_queued_work(&queued, &[current], &[], 500).unwrap();
        assert_eq!(outcome.status, WorkStatus::Reconciled);
        assert_eq!(outcome.applied.len(), 1);
        assert_eq!(outcome.applied[0].policy_version, 2);
        assert_eq!(outcome.applied[0].grant_revision, "rev-2");
        assert!(outcome.conflicts.is_empty());
    }

    #[test]
    fn narrowed_range_conflicts_without_applying() {
        let queued = work(
            vec![write("amount", 2_100)],
            vec![policy(
                "amount",
                FieldMode::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
            )],
        );
        let mut current = policy(
            "amount",
            FieldMode::Ranged {
                min: 2_300,
                max: 3_000,
            },
        );
        current.version = 2;
        current.grant_revision = "rev-2".to_owned();
        let outcome = reconcile_queued_work(&queued, &[current], &[], 500).unwrap();
        assert_eq!(outcome.status, WorkStatus::Conflicted);
        assert!(outcome.applied.is_empty());
        assert_eq!(outcome.conflicts.len(), 1);
        assert_eq!(
            outcome.conflicts[0].error.code,
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
        assert_eq!(queued.policies[0].version, 1);
    }

    #[test]
    fn revoked_field_never_resurrects_and_blocks_whole_item() {
        let ranged = FieldMode::Ranged { min: 0, max: 9_999 };
        let queued = work(
            vec![write("amount", 100), write("note", 1)],
            vec![policy("amount", ranged), policy("note", ranged)],
        );
        assert_eq!(plan_queued_work(&queued), Ok(()));
        let current = vec![policy("amount", ranged), policy("note", ranged)];
        let revoked = vec![
            RevokedField {
                field_id: "amount".to_owned(),
                revoked_at: 200,
            },
            RevokedField {
                field_id: "amount".to_owned(),
                revoked_at: 300,
            },
        ];
        let outcome = reconcile_queued_work(&queued, &current, &revoked, 500).unwrap();
        assert_eq!(outcome.status, WorkStatus::Conflicted);
        assert!(outcome.applied.is_empty());
        assert_eq!(outcome.conflicts.len(), 1);
        assert_eq!(outcome.conflicts[0].field_id, "amount");
        assert_eq!(outcome.conflicts[0].error.code, "FIELD_SHARING_REVOKED");
        assert_eq!(outcome.conflicts[0].error.kind, FailureKind::Conflict);
    }

    #[test]
    fn locked_missing_stale_and_expired_current_conflict() {
        let ranged = FieldMode::Ranged { min: 0, max: 9_999 };
        let queued = work(vec![write("amount", 100)], vec![policy("amount", ranged)]);
        let locked =
            reconcile_queued_work(&queued, &[policy("amount", FieldMode::Locked)], &[], 500)
                .unwrap();
        assert_eq!(locked.conflicts[0].error.code, "FIELD_SHARING_LOCKED");
        let missing = reconcile_queued_work(&queued, &[], &[], 500).unwrap();
        assert_eq!(
            missing.conflicts[0].error.code,
            "FIELD_SHARING_NOT_REGISTERED"
        );
        let mut regressed = policy("amount", ranged);
        regressed.version = 1;
        let mut snapshot = queued.clone();
        snapshot.policies[0].version = 2;
        let stale = reconcile_queued_work(&snapshot, &[regressed], &[], 500).unwrap();
        assert_eq!(stale.conflicts[0].error.code, "FIELD_SHARING_POLICY_STALE");
        let mut expired = policy("amount", ranged);
        expired.fresh_until = Some(500);
        let expired = reconcile_queued_work(&queued, &[expired], &[], 500).unwrap();
        assert_eq!(
            expired.conflicts[0].error.code,
            "FIELD_SHARING_POLICY_EXPIRED"
        );
        assert!(
            locked.applied.is_empty()
                && missing.applied.is_empty()
                && stale.applied.is_empty()
                && expired.applied.is_empty()
        );
    }
}
