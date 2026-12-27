use crate::domain::people_lifecycle_jobs::{
    LifecycleCase, LifecycleEngagement, LifecyclePay, LifecyclePolicy, LifecyclePriorPolicy,
    LifecyclePosition, PlacementSnapshot, day_before, managed_policy_key, next_year_jan1,
    placement_engagement_changed, placement_snapshot,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type LifecycleFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LifecycleClaimMode {
    Disabled,
    Shadow,
    Enforced,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectWorkerTarget {
    pub case_id: String,
    pub company_id: String,
    pub consumer: String,
}

#[derive(Clone, Debug)]
pub struct ClaimedCase {
    pub case: LifecycleCase,
    pub authorizing_assignment_id: Option<String>,
}

pub trait LifecycleIdentityPort<E>: Send + Sync {
    fn revoke_assignments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), E>;
    fn clear_active_contexts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, (), E>;
    fn authority_valid<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        authorizing_assignment_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, bool, E>;
    fn revoke_case_assignments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), E>;
    fn revoke_cutoff<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), E>;
    fn applied_audit_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        value: &'a str,
        company_id: &'a str,
        case_id: &'a str,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), E>;
}

pub trait LifecycleOrganizationPort<E>: Send + Sync {
    fn read_position<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        position_id: Option<&'a str>,
    ) -> LifecycleFuture<'a, Option<LifecyclePosition>, E>;
    fn manager_eligible<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        manager: &'a str,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, bool, E>;
    fn read_pay<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        position_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePay>, E>;
    fn read_policy<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePolicy>, E>;
}

pub trait LifecycleWorkflowPort<E>: Send + Sync {
    fn applied_outbox<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        value: &'a str,
        actor: &'a str,
        case_id: &'a str,
        version: i64,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), E>;
}

#[derive(Debug)]
pub enum LifecycleDrainFailure<E> {
    Business {
        case_id: Option<String>,
        error: BusinessError,
    },
    Repository {
        case_id: Option<String>,
        error: E,
    },
}

impl<E> LifecycleDrainFailure<E> {
    pub fn case_id(&self) -> Option<&str> {
        match self {
            Self::Business { case_id, .. } | Self::Repository { case_id, .. } => {
                case_id.as_deref()
            }
        }
    }
}

#[derive(Debug)]
pub enum LifecycleDrainOutcome {
    Empty,
    Applied { case_id: String },
}

pub trait LifecycleDrainRepository {
    type Error;

    fn claim<'a>(
        &'a mut self,
        now: i64,
        mode: LifecycleClaimMode,
    ) -> LifecycleFuture<'a, Option<ClaimedCase>, Self::Error>;
    fn read_people_status<'a>(
        &'a mut self,
        person_id: &'a str,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Option<String>, Self::Error>;
    fn read_engagement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        person_id: &'a str,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecycleEngagement>, Self::Error>;
    fn identity_revoke_assignments<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn identity_clear_contexts<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn end_engagement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        ended: bool,
        last_working_date: Option<&'a str>,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn deactivate_employee<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn case_active<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, bool, Self::Error>;
    fn authority_valid<'a>(
        &'a mut self,
        authorizing_assignment_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, bool, Self::Error>;
    fn saved_snapshot<'a>(
        &'a mut self,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, Option<Value>, Self::Error>;
    fn read_position<'a>(
        &'a mut self,
        company_id: &'a str,
        position_id: Option<&'a str>,
    ) -> LifecycleFuture<'a, Option<LifecyclePosition>, Self::Error>;
    fn manager_eligible<'a>(
        &'a mut self,
        manager: &'a str,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, bool, Self::Error>;
    fn identity_revoke_case_assignments<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn identity_revoke_cutoff<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn restore_access_cutoffs<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn end_applied_packages<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn stage_applied_package<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn complete_case_early<'a>(
        &'a mut self,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn set_payroll_date<'a>(
        &'a mut self,
        date: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn local_date<'a>(
        &'a mut self,
        effective_at: i64,
        timezone: &'a str,
    ) -> LifecycleFuture<'a, String, Self::Error>;
    fn apply_engagement_placement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        position_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        level_id: &'a str,
        manager: Option<&'a str>,
        title: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn read_pay<'a>(
        &'a mut self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePay>, Self::Error>;
    fn compensation_exists<'a>(
        &'a mut self,
        engagement_id: &'a str,
    ) -> LifecycleFuture<'a, bool, Self::Error>;
    fn set_pay_group<'a>(
        &'a mut self,
        engagement_id: &'a str,
        pay_group_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn insert_compensation<'a>(
        &'a mut self,
        id: &'a str,
        engagement_id: &'a str,
        date: &'a str,
        monthly_amount_minor: i64,
        currency: &'a str,
        created_by: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn read_policy<'a>(
        &'a mut self,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePolicy>, Self::Error>;
    fn read_prior_policy<'a>(
        &'a mut self,
        company_id: &'a str,
        engagement_id: &'a str,
        date: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePriorPolicy>, Self::Error>;
    fn close_prior_policy<'a>(
        &'a mut self,
        until: &'a str,
        prior_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn insert_leave_assignment<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
        engagement_id: &'a str,
        policy_version_id: &'a str,
        effective: &'a str,
        created_by: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn activate_employee<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn insert_history<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
        engagement_id: &'a str,
        before_json: &'a str,
        after_json: &'a str,
        created_by: &'a str,
        reason: &'a str,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn complete_case<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn applied_audit_insert<'a>(
        &'a mut self,
        value: &'a str,
        company_id: &'a str,
        case_id: &'a str,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn applied_outbox<'a>(
        &'a mut self,
        value: &'a str,
        actor: &'a str,
        case_id: &'a str,
        version: i64,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error>;
    fn stamp_retry<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
        code: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error>;
}

fn lifecycle_error(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        code,
        "The lifecycle case changed. Review it again.",
    )
}

pub async fn drain_once<R: LifecycleDrainRepository>(
    repository: &mut R,
    now: i64,
    mode: LifecycleClaimMode,
) -> Result<LifecycleDrainOutcome, LifecycleDrainFailure<R::Error>> {
    let claimed = repository
        .claim(now, mode)
        .await
        .map_err(|error| LifecycleDrainFailure::Repository {
            case_id: None,
            error,
        })?;
    let Some(claimed) = claimed else {
        return Ok(LifecycleDrainOutcome::Empty);
    };
    let case_id = Some(claimed.case.id.clone());
    let business = |code: &'static str| LifecycleDrainFailure::Business {
        case_id: case_id.clone(),
        error: lifecycle_error(code),
    };
    let repo_err = |error: R::Error| LifecycleDrainFailure::Repository {
        case_id: case_id.clone(),
        error,
    };
    let case = claimed.case.clone();
    let people_status = repository
        .read_people_status(&case.person_id, &case.company_id)
        .await
        .map_err(repo_err)?;
    let engagement = repository
        .read_engagement(&case.engagement_id, &case.person_id, &case.company_id)
        .await
        .map_err(repo_err)?;
    let (Some(people_status), Some(engagement)) = (people_status, engagement) else {
        return Err(business("LIFECYCLE_REFERENCE_UNAVAILABLE"));
    };
    if case.outgoing() {
        repository
            .identity_revoke_assignments(&case.company_id, &case.person_id, case.effective_at)
            .await
            .map_err(repo_err)?;
        repository
            .identity_clear_contexts(&case.company_id, &case.person_id)
            .await
            .map_err(repo_err)?;
        repository
            .end_engagement(
                &case.engagement_id,
                case.kind == "offboarding",
                case.definition.last_working_date.as_deref(),
                now,
            )
            .await
            .map_err(repo_err)?;
        repository
            .deactivate_employee(&case.company_id, &case.person_id)
            .await
            .map_err(repo_err)?;
    } else {
        if !case.placement()
            && !repository
                .case_active(&case.id, now)
                .await
                .map_err(repo_err)?
        {
            return Err(business("LIFECYCLE_REVIEW_CHANGED"));
        }
        let mut snapshot: Option<PlacementSnapshot> = None;
        if case.placement() {
            let Some(authorizing) = claimed.authorizing_assignment_id.as_deref() else {
                return Err(business("LIFECYCLE_AUTHORITY_CHANGED"));
            };
            if !repository
                .authority_valid(authorizing, now)
                .await
                .map_err(repo_err)?
            {
                return Err(business("LIFECYCLE_AUTHORITY_CHANGED"));
            }
            let saved = repository
                .saved_snapshot(&case.id)
                .await
                .map_err(repo_err)?;
            let saved_object = saved
                .as_ref()
                .filter(|value| value.is_object())
                .cloned();
            if placement_engagement_changed(&engagement, saved_object.as_ref()) {
                return Err(business("LIFECYCLE_PLACEMENT_CHANGED"));
            }
            snapshot = placement_snapshot(saved_object.as_ref());
        }
        let position = repository
            .read_position(&case.company_id, case.definition.position_id.as_deref())
            .await
            .map_err(repo_err)?;
        let Some(position) = position else {
            return Err(business("LIFECYCLE_PLACEMENT_CHANGED"));
        };
        if engagement.status == "ended" || people_status != "active" {
            return Err(business("LIFECYCLE_PLACEMENT_CHANGED"));
        }
        if case.placement() {
            let expected = snapshot.clone().unwrap_or_default();
            if position.level_id != expected.level_id.unwrap_or_default()
                || position.branch_id != expected.position_branch
                || position.department_id != expected.position_department
            {
                return Err(business("LIFECYCLE_PLACEMENT_CHANGED"));
            }
        }
        let manager = case.definition.manager_person_id.as_deref();
        if !position.is_ceo {
            let eligible = match manager {
                Some(manager) => repository
                    .manager_eligible(manager, &case.company_id, &position.level_id)
                    .await
                    .map_err(repo_err)?,
                None => false,
            };
            if !eligible {
                return Err(business("LIFECYCLE_MANAGER_CHANGED"));
            }
        }
        if !case.placement() {
            repository
                .identity_revoke_case_assignments(
                    &case.company_id,
                    &case.person_id,
                    case.effective_at,
                    &case.id,
                )
                .await
                .map_err(repo_err)?;
            repository
                .identity_revoke_cutoff(
                    &case.company_id,
                    &case.person_id,
                    case.effective_at,
                    &case.id,
                )
                .await
                .map_err(repo_err)?;
            repository
                .restore_access_cutoffs(&case.company_id, &case.person_id, case.effective_at)
                .await
                .map_err(repo_err)?;
            repository
                .end_applied_packages(&case.company_id, &case.person_id, case.effective_at)
                .await
                .map_err(repo_err)?;
            repository
                .stage_applied_package(&case.id, now)
                .await
                .map_err(repo_err)?;
        }
        repository
            .complete_case_early(&case.id)
            .await
            .map_err(repo_err)?;
        let date = repository
            .local_date(case.effective_at, &case.definition.timezone)
            .await
            .map_err(repo_err)?;
        repository
            .set_payroll_date(&date)
            .await
            .map_err(repo_err)?;
        let branch_id = position.branch_id.as_deref().or(engagement.branch_id.as_deref());
        let department_id = position
            .department_id
            .as_deref()
            .or(engagement.department_id.as_deref());
        repository
            .apply_engagement_placement(
                &case.engagement_id,
                &position.id,
                branch_id,
                department_id,
                &position.level_id,
                manager,
                &position.title,
                now,
            )
            .await
            .map_err(repo_err)?;
        if case.definition.accept_recommended_pay {
            let pay = repository
                .read_pay(&case.company_id, &position.id)
                .await
                .map_err(repo_err)?;
            let existing = repository
                .compensation_exists(&case.engagement_id)
                .await
                .map_err(repo_err)?;
            if let Some(pay) = pay {
                if pay.currency == engagement.currency && !existing {
                    repository
                        .set_pay_group(&case.engagement_id, &pay.pay_group_id)
                        .await
                        .map_err(repo_err)?;
                    let compensation_id = format!("comp-default-lifecycle-{}", case.id);
                    repository
                        .insert_compensation(
                            &compensation_id,
                            &case.engagement_id,
                            &date,
                            pay.monthly_amount_minor,
                            &pay.currency,
                            &case.created_by,
                            now,
                        )
                        .await
                        .map_err(repo_err)?;
                }
            }
        }
        if case.definition.accept_recommended_leave {
            let policy = repository
                .read_policy(&case.company_id, &position.level_id)
                .await
                .map_err(repo_err)?;
            if let Some(policy) = policy {
                let prior = repository
                    .read_prior_policy(&case.company_id, &case.engagement_id, &date)
                    .await
                    .map_err(repo_err)?;
                let managed = match &prior {
                    None => true,
                    Some(prior) => {
                        prior.policy_key == "legacy-untracked"
                            || managed_policy_key(&prior.policy_key)
                    }
                };
                let changed = engagement
                    .level_id
                    .as_deref()
                    .is_some_and(|level| level != position.level_id);
                let applies = managed
                    && (prior.is_none() || changed || prior.as_ref().is_some_and(|p| p.policy_key == "legacy-untracked"));
                if applies {
                    let effective = if changed {
                        next_year_jan1(&date).unwrap_or_else(|| date.clone())
                    } else if date < policy.effective_from {
                        policy.effective_from.clone()
                    } else {
                        date.clone()
                    };
                    if let Some(prior) = &prior {
                        if prior.effective_from >= effective {
                            return Err(business("LIFECYCLE_LEAVE_ASSIGNMENT_OVERLAP"));
                        }
                    }
                    let until = day_before(&effective)
                        .ok_or_else(|| business("LIFECYCLE_RETRY_REQUIRED"))?;
                    if let Some(prior) = &prior {
                        let overlaps = prior.effective_from <= until
                            && prior
                                .effective_to
                                .as_deref()
                                .is_none_or(|to| to > until.as_str());
                        if overlaps {
                            repository
                                .close_prior_policy(&until, &prior.id)
                                .await
                                .map_err(repo_err)?;
                        }
                    }
                    let assignment_id = format!("leave-default-lifecycle-{}", case.id);
                    repository
                        .insert_leave_assignment(
                            &assignment_id,
                            &case.company_id,
                            &case.engagement_id,
                            &policy.policy_version_id,
                            &effective,
                            &case.created_by,
                            now,
                        )
                        .await
                        .map_err(repo_err)?;
                }
            }
        }
        repository
            .activate_employee(&case.company_id, &case.person_id, branch_id, department_id)
            .await
            .map_err(repo_err)?;
        let before = serde_json::json!({
            "positionId": engagement.position_id,
            "levelId": engagement.level_id,
            "managerPersonId": engagement.manager_person_id,
        })
        .to_string();
        let after = serde_json::json!({
            "positionId": position.id,
            "levelId": position.level_id,
            "managerPersonId": manager,
        })
        .to_string();
        let history_id = format!("history-{}", case.id);
        repository
            .insert_history(
                &history_id,
                &case.company_id,
                &case.engagement_id,
                &before,
                &after,
                &case.created_by,
                &case.definition.reason,
                &case.id,
                now,
            )
            .await
            .map_err(repo_err)?;
    }
    repository
        .complete_case(&case.id, now)
        .await
        .map_err(repo_err)?;
    let applied_payload = serde_json::json!({
        "effectiveAt": case.effective_at,
        "kind": case.kind,
        "personId": case.person_id,
    })
    .to_string();
    let audit_value = format!("applied-{}", case.id);
    repository
        .applied_audit_insert(&audit_value, &case.company_id, &case.id, &applied_payload, now)
        .await
        .map_err(repo_err)?;
    let next_version = case.version + 1;
    let outbox_payload = serde_json::json!({
        "id": case.id,
        "companyId": case.company_id,
        "personId": case.person_id,
        "kind": case.kind,
        "state": "completed",
        "effectiveAt": case.effective_at,
        "version": next_version,
    })
    .to_string();
    let outbox_value = format!("event-applied-{}", case.id);
    let outbox_actor = format!("system-apply-{}", case.id);
    repository
        .applied_outbox(
            &outbox_value,
            &outbox_actor,
            &case.id,
            next_version,
            &outbox_payload,
            now,
        )
        .await
        .map_err(repo_err)?;
    Ok(LifecycleDrainOutcome::Applied {
        case_id: case.id.clone(),
    })
}

fn lifecycle_retry_code(code: &str) -> Option<String> {
    let suffix = code.strip_prefix("LIFECYCLE_")?;
    if !suffix.is_empty()
        && suffix
            .chars()
            .all(|c| c.is_ascii_uppercase() || c == '_')
    {
        Some(code.to_owned())
    } else {
        None
    }
}

pub fn retry_code<E>(failure: &LifecycleDrainFailure<E>) -> String {
    match failure {
        LifecycleDrainFailure::Business { error, .. } => {
            if let Some(code) = lifecycle_retry_code(error.code) {
                code
            } else if error.code.starts_with("LIFECYCLE_") || error.code.is_empty() {
                "LIFECYCLE_RETRY_REQUIRED".to_owned()
            } else {
                error.code.to_owned()
            }
        }
        LifecycleDrainFailure::Repository { .. } => "LIFECYCLE_RETRY_REQUIRED".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn business(code: &'static str) -> LifecycleDrainFailure<()> {
        LifecycleDrainFailure::Business {
            case_id: Some("case-1".to_owned()),
            error: BusinessError::new(
                FailureKind::Conflict,
                code,
                "The lifecycle case changed. Review it again.",
            ),
        }
    }

    #[test]
    fn retry_code_stamps_reviewed_lifecycle_codes() {
        for code in [
            "LIFECYCLE_REFERENCE_UNAVAILABLE",
            "LIFECYCLE_REVIEW_CHANGED",
            "LIFECYCLE_AUTHORITY_CHANGED",
            "LIFECYCLE_PLACEMENT_CHANGED",
            "LIFECYCLE_MANAGER_CHANGED",
            "LIFECYCLE_LEAVE_ASSIGNMENT_OVERLAP",
            "LIFECYCLE_PURCHASE_SOURCE_CHANGED",
            "LIFECYCLE_RETRY_REQUIRED",
        ] {
            assert_eq!(retry_code(&business(code)), code);
        }
    }

    #[test]
    fn retry_code_rejects_digit_empty_and_lowercase_suffixes() {
        for code in ["LIFECYCLE_2STEP", "LIFECYCLE_", "LIFECYCLE_review"] {
            assert_eq!(retry_code(&business(code)), "LIFECYCLE_RETRY_REQUIRED");
        }
    }

    #[test]
    fn retry_code_stamps_foreign_business_codes() {
        assert_eq!(
            retry_code(&business("PURCHASE_LIMIT_REACHED")),
            "PURCHASE_LIMIT_REACHED"
        );
    }

    #[test]
    fn retry_code_maps_repository_failures_to_retry() {
        let failure = LifecycleDrainFailure::<()>::Repository {
            case_id: Some("case-1".to_owned()),
            error: (),
        };
        assert_eq!(retry_code(&failure), "LIFECYCLE_RETRY_REQUIRED");
    }
}
