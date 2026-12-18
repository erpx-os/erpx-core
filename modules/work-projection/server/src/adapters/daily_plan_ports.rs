//! Production Pg implementations of the native daily-plan ports
//! ([`DailyPlanAuthority`], [`DailyPlanSnapshotPort`],
//! [`DailyPlanReplayPort`]) for
//! `GET|POST /api/v1/holdings/{holding_slug}/daily-plan` (R3, lane r16w32).
//!
//! Authority and snapshot resolve the verified work context per request
//! through one composition-built `HoldingWorkAuthorizer` per registered
//! Holding plus the shared Account policy (and, for the snapshot, the
//! shared clock and the composition-bound `DomainWorkProbe`), exactly as
//! `page_layouts_authority` binds its holdings authority: verified
//! Account session proof, selected-assignment permission, branch /
//! department slug selectors and the captured rendered selection. The
//! authority resolve keeps the mutation CAS (`CapturedHoldingMutation::
//! resolve`); the snapshot resolve is the rendered read
//! (`resolve_rendered_read`), mirroring the retained route where the
//! POST authority is the mutating `requireWorkContext` and
//! `workSnapshot(actor)` is a read. The snapshot then composes the
//! native facts read on that same authorized transaction and maps them
//! through the facts mapper (`daily_plan_snapshot_from_facts`) into the
//! R3 domain snapshot, so facts without presentation stay skipped and
//! unavailable sources stay explicit labels, never an empty success.
//!
//! Replay is a pool-backed read of the `daily.plan.save` command
//! receipt (`command_receipts` by idempotency key). The fingerprint
//! needs the full workflow command actor, which the port's
//! `{company_id, user_id}` actor cannot carry, so the historical actor
//! is rebuilt from the receipt's stamped `authority_json` (the same
//! fields the retained terminology bridge reconstructs) and the stored
//! `request_hash` is verified with the workflow `command_fingerprint`:
//! an exact prior returns its result, any mismatch (different input,
//! different actor or record, or an authority stamp that cannot be
//! rebuilt) fails closed with `IDEMPOTENCY_CONFLICT`. One divergence
//! from the retained TS replay remains: the hash is verified against
//! the *historical* stamped authority, so a same-input retry after a
//! selection revision change replays where TS would conflict; a
//! composition wrapper resolving the current `CommandActor` through
//! the authorizer and `PgCommandLedger::replay` removes it (exact
//! lines in the lane report). The daily-plan store itself is
//! `PgDailyPlanStore` in `native_r3_daily_plan`.

use super::daily_plan::daily_plan_snapshot_from_facts;
use super::native_r3_daily_plan::{
    DailyPlanAuthority, DailyPlanFuture, DailyPlanReplayPort, DailyPlanSnapshotPort,
    domain_snapshot_from_daily_plan,
};
use super::work_snapshot_read::{DomainWorkProbe, read_native_work_snapshot_with_domain_probe};
use crate::domain::native_r3_daily_plan::{
    DailyPlanActor, DailyPlanResult, DailyPlanSave, DailyPlanSnapshot as DomainSnapshot, SAVE_KIND,
};
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::RequestAudience;
use erpx_identity_access_server::public::account_inbound_http::{
    CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
};
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
    WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandField, CommandJson, WorkAuthority, command_fingerprint,
    legacy_guest_account_json, legacy_guest_account_operation,
};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_UNAVAILABLE",
        "The native Work service is unavailable.",
    )
}

fn workspace_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_NOT_FOUND",
        "Workspace not found.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to another request.",
    )
}

fn config_invalid() -> BusinessError {
    BusinessError::invalid(
        "DAILY_PLAN_PORTS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn transaction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Bounded workspace slug selector, mirroring `page_layouts_authority`.
fn slug_header(
    headers: &HeaderMap,
    names: &[&'static str],
) -> Result<Option<String>, BusinessError> {
    for name in names {
        if let Some(value) = unique_request_header(headers, name)? {
            if value.is_empty()
                || value.chars().count() > 128
                || !value.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || byte == b'-'
                        || byte == b'_'
                })
            {
                return Err(BusinessError::invalid(
                    "INVALID_WORKSPACE_SELECTOR",
                    "Use an exact workspace slug.",
                ));
            }
            return Ok(Some(value.to_owned()));
        }
    }
    Ok(None)
}

#[derive(Clone, Copy)]
struct DailyPlanSources;

impl HoldingWorkSourcePreparation for DailyPlanSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::SelectedAssignment,
        module: None,
        destination: "work/daily-plan".to_owned(),
        api: true,
    }
}

/// One registered Holding authorizer, keyed by Holding slug. The lead
/// builds each `HoldingWorkAuthorizer` exactly as the other native lane
/// mounts do: Control pool, Holding pool, Holding id, a clone of the
/// shared Account policy, the system clock and the configured holding
/// registry.
pub struct PgDailyPlanHolding {
    pub slug: String,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
}

fn holdings_map(
    holdings: Vec<PgDailyPlanHolding>,
) -> Result<BTreeMap<String, Arc<HoldingWorkAuthorizer>>, BusinessError> {
    let mut by_slug: BTreeMap<String, Arc<HoldingWorkAuthorizer>> = BTreeMap::new();
    for holding in holdings {
        if holding.slug.is_empty() || by_slug.insert(holding.slug, holding.authorizer).is_some() {
            return Err(config_invalid());
        }
    }
    if by_slug.is_empty() {
        return Err(config_invalid());
    }
    Ok(by_slug)
}

/// Resolve the verified work context through one Holding authorizer and
/// run `action` on its authorized transaction. `mutation` selects the
/// captured-selection CAS resolve (authority on the POST path) over the
/// rendered read (snapshot composition).
async fn resolve<T, F>(
    policy: &AccountPolicy,
    authorizer: &HoldingWorkAuthorizer,
    host: &str,
    headers: &HeaderMap,
    mutation: bool,
    action: F,
) -> Result<T, BusinessError>
where
    T: Send + 'static,
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
        ) -> PgWorkFuture<'c, T, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    let inbound = parse_inbound_account_request(policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found());
    }
    let branch = slug_header(headers, &["x-erpx-workspace-branch", "x-erpx-branch-slug"])?;
    let department = slug_header(
        headers,
        &["x-erpx-workspace-department", "x-erpx-department-slug"],
    )?;
    let captured = CapturedHoldingMutation::capture(headers, branch, department);
    let selection = if mutation {
        captured.resolve()?
    } else {
        captured.resolve_rendered_read()?
    };
    let proof = inbound.into_proof();
    let host = host.to_owned();
    authorizer
        .execute_with_sources_deferred(
            &host,
            proof,
            move || Ok(selection),
            access(),
            DailyPlanSources,
            action,
        )
        .await
        .map_err(transaction)
}

/// Pg-backed work authority (`requireWorkContext` equivalent): resolves
/// the verified actor facts for one registered Holding per request.
pub struct PgDailyPlanAuthority {
    policy: Arc<AccountPolicy>,
    holdings: BTreeMap<String, Arc<HoldingWorkAuthorizer>>,
}

impl PgDailyPlanAuthority {
    pub fn new(
        policy: Arc<AccountPolicy>,
        holdings: Vec<PgDailyPlanHolding>,
    ) -> Result<Self, BusinessError> {
        policy.validate().map_err(|_| config_invalid())?;
        Ok(Self {
            policy,
            holdings: holdings_map(holdings)?,
        })
    }
}

impl DailyPlanAuthority for PgDailyPlanAuthority {
    fn actor<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> DailyPlanFuture<'a, DailyPlanActor> {
        let authorizer = self.holdings.get(holding_slug).cloned();
        let policy = self.policy.clone();
        let host = host.to_owned();
        let headers = headers.clone();
        Box::pin(async move {
            let authorizer = authorizer.ok_or_else(workspace_not_found)?;
            let (company, user) = resolve(
                &policy,
                &authorizer,
                &host,
                &headers,
                true,
                move |_connection, current| {
                    Box::pin(async move {
                        Ok((
                            current
                                .selection()
                                .workspace()
                                .company_id
                                .as_str()
                                .to_owned(),
                            current.user_id().as_str().to_owned(),
                        ))
                    })
                },
            )
            .await?;
            Ok(DailyPlanActor {
                company_id: company,
                user_id: user,
            })
        })
    }
}

/// Pg-backed current-work snapshot (`workSnapshot` equivalent): resolves
/// the verified context again as a rendered read, composes the native
/// snapshot facts on that transaction and maps them to the R3 domain
/// snapshot. The resolved company / user must still match the actor the
/// authority port verified for this request. The port trait carries no
/// Holding slug, so one instance is built per registered Holding (the
/// same shape as the composition `NativeWorkSnapshotService`).
pub struct PgDailyPlanSnapshotPort {
    policy: Arc<AccountPolicy>,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    probe: Option<Arc<dyn DomainWorkProbe>>,
}

impl PgDailyPlanSnapshotPort {
    pub fn new(
        policy: Arc<AccountPolicy>,
        clock: Arc<dyn Clock + Send + Sync>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        probe: Option<Arc<dyn DomainWorkProbe>>,
    ) -> Self {
        Self {
            policy,
            clock,
            authorizer,
            probe,
        }
    }
}

impl DailyPlanSnapshotPort for PgDailyPlanSnapshotPort {
    fn snapshot<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> DailyPlanFuture<'a, DomainSnapshot> {
        let authorizer = self.authorizer.clone();
        let policy = self.policy.clone();
        let clock = self.clock.clone();
        let probe = self.probe.clone();
        let host = host.to_owned();
        let headers = headers.clone();
        let company = actor.company_id.clone();
        let user = actor.user_id.clone();
        Box::pin(async move {
            resolve(
                &policy,
                &authorizer,
                &host,
                &headers,
                false,
                move |connection, current| {
                    let company = company.clone();
                    let user = user.clone();
                    let clock = clock.clone();
                    let probe = probe.clone();
                    Box::pin(async move {
                        if current.user_id().as_str() != user
                            || current.selection().workspace().company_id.as_str() != company
                        {
                            return Err(PgTransactionError::Business(context_changed()));
                        }
                        let snapshot = read_native_work_snapshot_with_domain_probe(
                            connection,
                            current,
                            clock.now(),
                            probe.as_deref(),
                        )
                        .await?;
                        let facts = daily_plan_snapshot_from_facts(
                            &snapshot.items,
                            &snapshot.unavailable_sources,
                        );
                        Ok(domain_snapshot_from_daily_plan(&facts))
                    })
                },
            )
            .await
        })
    }
}

// ---------------------------------------------------------------------------
// replay (pool-backed receipt read, historical-actor fingerprint verify)
// ---------------------------------------------------------------------------

/// Save input JSON in TS `dailyPlanSaveSchema` output order, the byte
/// shape the retained `replayCommand` fingerprint hashes.
fn save_input_text(input: &DailyPlanSave) -> String {
    fn text(value: &str) -> String {
        serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
    }
    fn int_or_null(value: Option<i64>) -> String {
        value
            .map(|value| value.to_string())
            .unwrap_or_else(|| "null".to_owned())
    }
    let mut out = String::from("{\"date\":");
    out.push_str(&text(&input.date));
    out.push_str(",\"expectedVersion\":");
    out.push_str(&input.expected_version.to_string());
    out.push_str(",\"items\":[");
    for (index, item) in input.items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let reference = &item.reference;
        out.push_str("{\"type\":");
        out.push_str(&text(&reference.kind));
        out.push_str(",\"id\":");
        out.push_str(&text(&reference.id));
        out.push_str(",\"variant\":");
        out.push_str(&text(&reference.variant));
        out.push_str(",\"startMinute\":");
        out.push_str(&int_or_null(reference.start_minute));
        out.push_str(",\"plannedMinutes\":");
        out.push_str(&int_or_null(reference.planned_minutes));
        out.push_str(",\"sourceUpdatedAt\":");
        out.push_str(&item.source_updated_at.to_string());
        out.push('}');
    }
    out.push_str("]}");
    out
}

fn int_field(value: &serde_json::Value, key: &str) -> Option<i64> {
    let number = value.get(key)?;
    number.as_i64().or_else(|| {
        number
            .as_f64()
            .filter(|f| f.fract() == 0.0)
            .map(|f| f as i64)
    })
}

fn tri_field(value: &serde_json::Value, key: &str) -> Option<CommandField<String>> {
    match value.get(key) {
        None => Some(CommandField::Omitted),
        Some(serde_json::Value::Null) => Some(CommandField::Null),
        Some(serde_json::Value::String(text)) => Some(CommandField::Value(text.clone())),
        Some(_) => None,
    }
}

/// Rebuild the workflow command actor from a receipt's stamped
/// `authority_json` (role / assignment / company / branch / department /
/// session authority / scope), the fields the retained receipt stamps.
/// `None` when any required field is absent or misshapen: the caller
/// fails closed with `IDEMPOTENCY_CONFLICT`.
fn historical_actor(authority_json: Option<&str>, user_id: &str) -> Option<CommandActor> {
    let value: serde_json::Value = serde_json::from_str(authority_json?).ok()?;
    let object = value.as_object()?;
    let get = |key: &str| object.get(key).and_then(serde_json::Value::as_str);
    let scope_kind = get("scopeKind")?;
    if !matches!(scope_kind, "platform" | "holding" | "branch" | "department") {
        return None;
    }
    let node = match object.get("scopeNodeId") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(text)) => Some(text.clone()),
        Some(_) => return None,
    };
    Some(CommandActor {
        user_id: UserId::new(user_id).ok()?,
        assignment_id: AssignmentId::new(get("assignmentId")?).ok()?,
        role: get("role")?.to_owned(),
        company_id: CompanyId::new(get("companyId")?).ok()?,
        branch_id: tri_field(&value, "branchId")?,
        department_id: tri_field(&value, "departmentId")?,
        authority: CommandField::Value(WorkAuthority {
            session_id: get("sessionId")?.to_owned(),
            revision: int_field(&value, "revision")?,
            assignment_version: int_field(&value, "assignmentVersion")?,
        }),
        iam: CommandField::Omitted,
        assignment_scope_kind: scope_kind.to_owned(),
        assignment_scope_node_id: node,
    })
}

/// Pure replay decision over one stamped receipt row: verify actor and
/// record binding, rebuild the historical actor, verify the stored
/// hash against the current input (with the retained guest-account
/// legacy spelling as the second try), then decode the prior result.
#[derive(Clone, Copy)]
struct ReplayDecision<'a> {
    stored_hash: &'a str,
    result_json: Option<&'a str>,
    stored_actor: &'a str,
    stored_record: &'a str,
    authority_json: Option<&'a str>,
    actor: &'a DailyPlanActor,
    record_id: &'a str,
    input: &'a DailyPlanSave,
}

fn replay_decision(
    decision: &ReplayDecision<'_>,
) -> Result<Option<DailyPlanResult>, BusinessError> {
    let ReplayDecision {
        stored_hash,
        result_json,
        stored_actor,
        stored_record,
        authority_json,
        actor,
        record_id,
        input,
    } = *decision;
    if stored_actor != actor.user_id || stored_record != record_id {
        return Err(idempotency_conflict());
    }
    let historical =
        historical_actor(authority_json, &actor.user_id).ok_or_else(idempotency_conflict)?;
    let input_json = CommandJson::parse(&save_input_text(input))?;
    let digest = command_fingerprint(&historical, SAVE_KIND, record_id, &input_json)?;
    let mut matches = stored_hash == digest;
    if !matches {
        let legacy_operation = legacy_guest_account_operation(SAVE_KIND);
        let legacy_input = legacy_guest_account_json(&input_json)?;
        matches = stored_hash
            == command_fingerprint(&historical, &legacy_operation, record_id, &legacy_input)?;
    }
    if !matches {
        return Err(idempotency_conflict());
    }
    let result_json = result_json.ok_or_else(unavailable)?;
    let result: serde_json::Value = serde_json::from_str(result_json).map_err(|_| unavailable())?;
    let date = result
        .get("date")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(unavailable)?;
    let version = result
        .get("version")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(unavailable)?;
    Ok(Some(DailyPlanResult {
        date: date.to_owned(),
        version,
    }))
}

/// Pool-backed `daily.plan.save` replay reader for one Holding
/// database. One instance per registered Holding pool.
pub struct PgDailyPlanReplayPort {
    pool: DatabasePool,
}

impl PgDailyPlanReplayPort {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl DailyPlanReplayPort for PgDailyPlanReplayPort {
    fn replay<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        key: &'a str,
        record_id: &'a str,
        input: &'a DailyPlanSave,
    ) -> DailyPlanFuture<'a, Option<DailyPlanResult>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, user, key, record, input) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            key.to_owned(),
            record_id.to_owned(),
            input.clone(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, record, parsed) =
                    (company.clone(), user.clone(), record.clone(), input.clone());
                let key = key.clone();
                Box::pin(async move {
                    let row = sqlx::query(
                        "SELECT request_hash,result_json,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
                    )
                    .bind(&key)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    let Some(row) = row else {
                        return Ok(None);
                    };
                    let business = |_| PgTransactionError::Business(unavailable());
                    let stored_hash: String = row.try_get("request_hash").map_err(business)?;
                    let result_json: Option<String> = row.try_get("result_json").map_err(business)?;
                    let stored_actor: String = row.try_get("actor_id").map_err(business)?;
                    let stored_record: String = row.try_get("record_id").map_err(business)?;
                    let authority_json: Option<String> =
                        row.try_get("authority_json").map_err(business)?;
                    let actor = DailyPlanActor {
                        company_id: company.clone(),
                        user_id: user,
                    };
                    let decision = replay_decision(&ReplayDecision {
                        stored_hash: &stored_hash,
                        result_json: result_json.as_deref(),
                        stored_actor: &stored_actor,
                        stored_record: &stored_record,
                        authority_json: authority_json.as_deref(),
                        actor: &actor,
                        record_id: &record,
                        input: &parsed,
                    })
                    .map_err(PgTransactionError::Business)?;
                    Ok(decision)
                })
            })
            .await
            .map_err(transaction)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::native_r3_daily_plan::{PlanItemInput, PlanReference};

    fn command_actor() -> CommandActor {
        CommandActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: "staff".to_owned(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Null,
            authority: CommandField::Value(WorkAuthority {
                session_id: "session-1".to_owned(),
                revision: 3,
                assignment_version: 2,
            }),
            iam: CommandField::Omitted,
            assignment_scope_kind: "holding".to_owned(),
            assignment_scope_node_id: None,
        }
    }

    fn save() -> DailyPlanSave {
        DailyPlanSave {
            date: "2026-09-26".to_owned(),
            expected_version: 3,
            items: vec![PlanItemInput {
                reference: PlanReference {
                    kind: "task".to_owned(),
                    id: "task-1".to_owned(),
                    variant: "record".to_owned(),
                    start_minute: Some(60),
                    planned_minutes: Some(30),
                },
                source_updated_at: 10,
            }],
        }
    }

    fn stamped() -> (String, String, DailyPlanActor, String, DailyPlanSave) {
        let actor = command_actor();
        let authority = actor.receipt_authority().unwrap().as_str().to_owned();
        let input = save();
        let record = "daily-plan:company-1:user-1:2026-09-26".to_owned();
        let hash = command_fingerprint(
            &actor,
            SAVE_KIND,
            &record,
            &CommandJson::parse(&save_input_text(&input)).unwrap(),
        )
        .unwrap();
        (
            hash,
            authority,
            DailyPlanActor {
                company_id: "company-1".to_owned(),
                user_id: "user-1".to_owned(),
            },
            record,
            input,
        )
    }

    #[test]
    fn replay_decision_round_trips_the_stamped_receipt() {
        let (hash, authority, actor, record, input) = stamped();
        let prior = replay_decision(&ReplayDecision {
            stored_hash: &hash,
            result_json: Some(r#"{"date":"2026-09-26","version":4}"#),
            stored_actor: "user-1",
            stored_record: &record,
            authority_json: Some(&authority),
            actor: &actor,
            record_id: &record,
            input: &input,
        })
        .unwrap();
        assert_eq!(
            prior,
            Some(DailyPlanResult {
                date: "2026-09-26".to_owned(),
                version: 4,
            })
        );
    }

    #[test]
    fn replay_decision_conflicts_on_changed_input_actor_and_missing_authority() {
        let (hash, authority, actor, record, input) = stamped();
        let result = r#"{"date":"2026-09-26","version":4}"#;

        let mut changed = input.clone();
        changed.items[0].source_updated_at = 11;
        let error = replay_decision(&ReplayDecision {
            stored_hash: &hash,
            result_json: Some(result),
            stored_actor: "user-1",
            stored_record: &record,
            authority_json: Some(&authority),
            actor: &actor,
            record_id: &record,
            input: &changed,
        })
        .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");

        let error = replay_decision(&ReplayDecision {
            stored_hash: &hash,
            result_json: Some(result),
            stored_actor: "user-2",
            stored_record: &record,
            authority_json: Some(&authority),
            actor: &actor,
            record_id: &record,
            input: &input,
        })
        .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");

        let error = replay_decision(&ReplayDecision {
            stored_hash: &hash,
            result_json: Some(result),
            stored_actor: "user-1",
            stored_record: &record,
            authority_json: None,
            actor: &actor,
            record_id: &record,
            input: &input,
        })
        .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
    }

    #[test]
    fn save_input_text_matches_declared_schema_order() {
        assert_eq!(
            save_input_text(&save()),
            r#"{"date":"2026-09-26","expectedVersion":3,"items":[{"type":"task","id":"task-1","variant":"record","startMinute":60,"plannedMinutes":30,"sourceUpdatedAt":10}]}"#
        );
    }
}
