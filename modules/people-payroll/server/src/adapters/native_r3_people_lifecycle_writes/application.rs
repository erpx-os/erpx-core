//! Ports and orchestration for the lifecycle writes
//! (`saveLifecycleSettings`, `createRehireEngagement`,
//! `cancelLifecycle`). Owner Pg reads and the one-transaction
//! write units live in `postgres`; the Organization graph snapshot
//! (`organizationGuard`, Organization-owned) stays a composition
//! port whose frozen snapshot the rehire unit re-checks inside its
//! transaction, exactly as the retained staged guard. The retained
//! people-purchase boundary (`withPeoplePurchasedCommand`:
//! capability `people.lifecycle`, purpose fences) remains
//! composition-owned — see the lane report. This slice fails closed
//! without an org-graph port and never falls back to TS.

use super::domain::{
    CancelResult, CaseRow, LifecycleActor, OldEngagementRow, PositionRow, RehireInput, RehirePlan,
    RehireResult, SettingsInput, SettingsResult, definition_person_engagement, evaluate_cancel,
    evaluate_rehire, rehire_input_json, request_hash, require_people_manage, require_settings,
    settings_input_json,
};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin, sync::Arc};

pub type LifecycleFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll lifecycle read
/// plans plus the Organization rehire-position plan).
pub trait LifecycleReads: Send + Sync {
    fn old_engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, Option<OldEngagementRow>>;
    fn rehire_position<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> LifecycleFuture<'a, Option<PositionRow>>;
    fn case_row<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, Option<CaseRow>>;
    /// `(branch_id, department_id)` scope row for the definition's
    /// engagement (`people_payroll_rd_lifecycle_engagement_person`).
    fn engagement_scope<'a>(
        &'a self,
        engagement_id: &'a str,
        person_id: &'a str,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Option<(Option<String>, Option<String>)>>;
}

/// Organization graph snapshot port (composition binds the
/// Organization `org_read_organization_graph` read; the frozen
/// snapshot is re-checked by the rehire unit's transaction guard).
pub trait OrgGraphGuardPort: Send + Sync {
    fn snapshot<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, String>;
}

/// Replay reads + one-transaction staged commits (settings guards +
/// upsert/reassign; rehire org guard + no-active-engagement guard +
/// engagement/person writes; cancel open-case guard + case/cutoff/
/// IAM-revoke/fail-review/task effects), each closing with the
/// workflow ledger. Implemented by `postgres::PgLifecycleWrites`.
pub trait LifecycleUnit: Send + Sync {
    fn replay_settings<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        record_id: &'a str,
        key: &'a str,
        hash: &str,
    ) -> LifecycleFuture<'a, Option<SettingsResult>>;
    fn replay_rehire<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        record_id: &'a str,
        key: &'a str,
        hash: &str,
    ) -> LifecycleFuture<'a, Option<RehireResult>>;
    fn replay_cancel<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        record_id: &'a str,
        key: &'a str,
        hash: &str,
    ) -> LifecycleFuture<'a, Option<CancelResult>>;
    fn commit_settings<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        input: &'a SettingsInput,
        key: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, SettingsResult>;
    fn commit_rehire<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        input: &'a RehireInput,
        key: &'a str,
        plan: &'a RehirePlan,
        org_snapshot: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, RehireResult>;
    fn commit_cancel<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, CancelResult>;
}

pub struct LifecyclePorts {
    pub reads: Arc<dyn LifecycleReads>,
    pub org: Arc<dyn OrgGraphGuardPort>,
    pub unit: Arc<dyn LifecycleUnit>,
}

/// Retained order: gate, replay, staged commit (settings guards run
/// inside the unit, as in the retained ledger commit).
pub async fn save_settings(
    ports: &LifecyclePorts,
    actor: &LifecycleActor,
    input: &SettingsInput,
    key: &str,
    now_ms: i64,
) -> Result<SettingsResult, BusinessError> {
    require_settings(actor)?;
    let hash = request_hash(
        actor,
        super::domain::OP_SETTINGS,
        &actor.company_id,
        &settings_input_json(input),
    );
    if let Some(prior) = ports
        .unit
        .replay_settings(actor, &actor.company_id, key, &hash)
        .await?
    {
        return Ok(prior);
    }
    ports.unit.commit_settings(actor, input, key, now_ms).await
}

/// Retained order: gate, replay, org snapshot, reads/evaluate,
/// staged commit. All facts are read up front, so a Pg fault can
/// surface before an earlier domain rejection (hire-slice caveat).
pub async fn create_rehire(
    ports: &LifecyclePorts,
    actor: &LifecycleActor,
    input: &RehireInput,
    key: &str,
    now_ms: i64,
) -> Result<RehireResult, BusinessError> {
    require_people_manage(actor)?;
    let record_id = format!("eng-rehire-{key}");
    let hash = request_hash(
        actor,
        super::domain::OP_REHIRE,
        &record_id,
        &rehire_input_json(input),
    );
    if let Some(prior) = ports
        .unit
        .replay_rehire(actor, &record_id, key, &hash)
        .await?
    {
        return Ok(prior);
    }
    let snapshot = ports.org.snapshot(&actor.company_id).await?;
    let old = ports
        .reads
        .old_engagement(&actor.company_id, &input.engagement_id, &input.person_id)
        .await?;
    let position = ports
        .reads
        .rehire_position(&actor.company_id, &input.position_id)
        .await?;
    let plan = evaluate_rehire(actor, input, old, position, key)?;
    ports
        .unit
        .commit_rehire(actor, input, key, &plan, &snapshot, now_ms)
        .await
}

/// Retained order: gate, replay, case + engagement reads/evaluate,
/// staged commit.
pub async fn cancel_case(
    ports: &LifecyclePorts,
    actor: &LifecycleActor,
    case_id: &str,
    expected_version: i64,
    key: &str,
    now_ms: i64,
) -> Result<CancelResult, BusinessError> {
    require_people_manage(actor)?;
    let input_json = format!(
        "{{\"id\":{},\"expectedVersion\":{}}}",
        serde_json::to_string(case_id).unwrap_or_else(|_| "\"\"".to_owned()),
        expected_version
    );
    let hash = request_hash(actor, super::domain::OP_CANCEL, case_id, &input_json);
    if let Some(prior) = ports
        .unit
        .replay_cancel(actor, case_id, key, &hash)
        .await?
    {
        return Ok(prior);
    }
    let case = ports.reads.case_row(&actor.company_id, case_id).await?;
    let engagement = match &case {
        Some(case) => match definition_person_engagement(&case.definition) {
            Some((person_id, engagement_id)) => {
                ports
                    .reads
                    .engagement_scope(&engagement_id, &person_id, &actor.company_id)
                    .await?
            }
            None => None,
        },
        None => None,
    };
    let _result = evaluate_cancel(actor, case_id, case, engagement, now_ms)?;
    ports
        .unit
        .commit_cancel(actor, case_id, expected_version, key, now_ms)
        .await
}
