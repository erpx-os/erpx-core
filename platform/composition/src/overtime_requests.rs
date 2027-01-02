//! Self-contained native R3 overtime composition slice.
//!
//! It mounts the two owner routers whose transport already landed:
//! the `GET .../overtime-requests[/{id}]` reads
//! (`native_r3_overtime_requests`, real People-owned Pg readers via
//! `OvertimePorts::with_pg`) and the `POST|PATCH .../overtime-requests[...]`
//! commands (`native_r3_overtime_commands`). Reads keep the
//! header-actor owner ports (the expenses reads precedent).
//!
//! The commands router binds the landed owner Pg ports:
//! `PgOvertimeCreate` serves root `POST|PATCH` create (gateway-pinned),
//! and `PgOvertimePreview` is bound but unpinned until its purchased-read
//! gate parity lands. The `command` / `eligibility` arms of
//! `PgOvertimeCreate` stay fail-closed (`503
//! PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE`) until slices C/D land,
//! so the retained TypeScript catch-all keeps serving the
//! preview / `{id}`-command / eligibility subpaths. Root create runs
//! with the thin header actor (no purchased-command gate bound); pinning
//! is accepted in `disabled` enforcement only until the authority
//! envelope extension lands — TS-written idempotency receipts will not
//! replay against Rust and vice versa in the interim.
//!
//! Lead integration line:
//!
//! `router = crate::overtime_requests::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, plan_notification_statement,
};
use erpx_people_payroll_server::public::native_r3_overtime_commands::{
    OvertimeCommandPorts, OvertimeNotificationPort, OvertimeNotifyRequest,
    OvertimeTarget as CommandTarget, PgOvertimeCompanyAuthority, PgOvertimeCreate,
    PgOvertimePreview, router as commands_router,
};
use erpx_people_payroll_server::public::overtime_flow_facts::{
    OvertimeApprovalClosePort, OvertimeApprovalOpenPort, OvertimeApprovalPreparePort,
    OvertimeCloseRequest, OvertimePrepareOutcome, OvertimePrepareRequest,
    OvertimeSubmissionOpenRequest,
};
use erpx_people_payroll_server::public::native_r3_overtime_requests::{
    OvertimePorts, OvertimeTarget as ReadTarget, router as reads_router,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::approval_decision_guards::{
    ApprovalDecisionGuardFacts, stage_and_execute_decision_guards,
};
use erpx_workflow_server::public::approval_planning::{
    CloseOwnerApprovals, DecisionOverride, OpenOwnerApproval, PrepareOwnerDecision,
    StaffApprovalStep, close_owner_approvals, current_approval, open_owner_approval,
    prepare_owner_decision_override, prepare_owner_decision_with_evidence,
};
use sqlx::{PgConnection, Row};
use std::{collections::BTreeSet, sync::Arc};
use erpx_people_payroll_server::public::overtime_evidence::PgOvertimeEvidenceBinding;

#[derive(Clone, Debug, Eq, PartialEq)]
struct OvertimeMountTarget {
    host: String,
    holding_slug: String,
}

fn build_targets(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Vec<OvertimeMountTarget>, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_OVERTIME_R3_POOL_MISMATCH");
    }
    let mut seen = BTreeSet::new();
    let mut targets = Vec::with_capacity(config.holdings.len());
    for holding in &config.holdings {
        let host = holding.host.clone();
        let holding_slug = holding.registration.slug.clone();
        if host.is_empty()
            || holding_slug.is_empty()
            || holding_slug.len() > 128
            || !holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
            })
            || !seen.insert((host.clone(), holding_slug.clone()))
        {
            return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
        }
        targets.push(OvertimeMountTarget { host, holding_slug });
    }
    if targets.is_empty() {
        return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
    }
    Ok(targets)
}

/// Transport-only validation, repeated by both owner routers on every
/// request (the leave `validate_targets` twin).
fn validate_targets(targets: &[OvertimeMountTarget]) -> Result<(), &'static str> {
    let mut seen = BTreeSet::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || format!("https://{}", target.host).len() <= 8
            || !seen.insert((target.host.clone(), target.holding_slug.clone()))
        {
            return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
        }
    }
    if seen.is_empty() {
        return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
    }
    Ok(())
}

/// Merge the native overtime reads + commands routers. `pools[0]` is
/// the Control pool; `pools[i + 1]` is the registered Holding pool for
/// `config.holdings[i]`. Root create is gateway-pinned; the
/// preview/command/eligibility subpaths stay on the retained TypeScript
/// catch-all until slices C/D land (see module docs).
/// Composition binding of the owner narrow Workflow approval
/// ports: each mirror request forwards 1:1 to the landed
/// Workflow owner port (`kind` fixed `"overtime"`; the open arm
/// passes `blocked_reason: None` — a blocked route already gated
/// `409 OVERTIME_BLOCKED` owner-side before open, exactly as
/// retained). The prepare outcome binds `next_stage: None`: the
/// owner derives the retained `next?.stage` from the advanced
/// instance after prepare (see owner REPORT (c.0) gap 3).
#[derive(Clone, Copy, Debug, Default)]
struct WorkflowOvertimeOpen;

impl OvertimeApprovalOpenPort for WorkflowOvertimeOpen {
    fn open_submission<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeSubmissionOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            let steps: Vec<StaffApprovalStep> = request
                .steps
                .iter()
                .map(|step| StaffApprovalStep {
                    user_id: step.user_id.clone(),
                    authority: step.authority.clone(),
                    candidate_user_ids: step.candidate_user_ids.clone(),
                    required_role: step.required_role.clone(),
                    stage: step.stage.clone(),
                    snapshot_json: step.snapshot_json.clone(),
                })
                .collect();
            open_owner_approval(
                connection,
                OpenOwnerApproval {
                    key: &request.key,
                    company_id: &request.company_id,
                    branch_id: request.branch_id.as_deref(),
                    department_id: request.department_id.as_deref(),
                    record_id: &request.record_id,
                    phase: &request.phase,
                    requester_user_id: &request.requester_user_id,
                    assignee_user_id: request.assignee_user_id.as_deref(),
                    record_version: request.record_version,
                    steps: &steps,
                    now: request.now,
                    kind: "overtime",
                    blocked_reason: None,
                },
            )
            .await
            .map_err(PgTransactionError::from)
        })
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE",
        "The native overtime backend is unavailable.",
    )
}

fn pool_ids(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|value| serde_json::from_str::<Vec<String>>(value).ok())
        .unwrap_or_default()
}

struct GuardStepRow {
    id: String,
    ordinal: i64,
    approver_user_id: String,
    authority: String,
    required_role: Option<String>,
    stage: Option<String>,
    state: String,
    approver_pool_json: Option<String>,
    route_snapshot_json: Option<String>,
}

fn has_next(steps: &[GuardStepRow], ordinal: i64) -> bool {
    steps
        .iter()
        .any(|step| step.ordinal > ordinal && step.state == "pending")
}

async fn replayed(
    connection: &mut PgConnection,
    request: &OvertimePrepareRequest,
) -> Result<bool, BusinessError> {
    let row = sqlx::query(
        "SELECT d.action FROM approval_decisions d \
         JOIN approval_instances i ON i.id=d.instance_id \
         WHERE d.command_id=$1 AND i.company_id=$2 AND i.record_type='overtime' AND i.record_id=$3 \
         ORDER BY d.insertion_order DESC LIMIT 1",
    )
    .bind(&request.key)
    .bind(&request.company_id)
    .bind(&request.record_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

async fn stage_overtime_guards(
    connection: &mut PgConnection,
    request: &OvertimePrepareRequest,
) -> Result<(), BusinessError> {
    if replayed(connection, request).await? {
        return Ok(());
    }
    if (!request.approve && request.note.trim().is_empty())
        || (request.override_decision && request.note.trim().chars().count() < 3)
    {
        return Ok(());
    }
    if request.override_decision && !request.can_override {
        return Ok(());
    }
    let Some(instance) = current_approval(
        connection,
        &request.company_id,
        "overtime",
        &request.record_id,
    )
    .await?
    else {
        return Ok(());
    };
    if instance.state != "pending" {
        return Ok(());
    }
    if instance
        .blocked_reason
        .as_deref()
        .is_some_and(|reason| !reason.is_empty())
    {
        return Ok(());
    }
    let rows = sqlx::query(
        "SELECT id,ordinal,approver_user_id,authority,required_role,stage,state,approver_pool_json,route_snapshot_json \
         FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal LIMIT 100",
    )
    .bind(&instance.id)
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let steps: Vec<GuardStepRow> = rows
        .iter()
        .map(|row| {
            Ok(GuardStepRow {
                id: row.try_get("id").map_err(|_| unavailable())?,
                ordinal: row.try_get("ordinal").map_err(|_| unavailable())?,
                approver_user_id: row
                    .try_get("approver_user_id")
                    .map_err(|_| unavailable())?,
                authority: row.try_get("authority").map_err(|_| unavailable())?,
                required_role: row.try_get("required_role").map_err(|_| unavailable())?,
                stage: row.try_get("stage").map_err(|_| unavailable())?,
                state: row.try_get("state").map_err(|_| unavailable())?,
                approver_pool_json: row
                    .try_get("approver_pool_json")
                    .map_err(|_| unavailable())?,
                route_snapshot_json: row
                    .try_get("route_snapshot_json")
                    .map_err(|_| unavailable())?,
            })
        })
        .collect::<Result<Vec<GuardStepRow>, BusinessError>>()?;
    let Some(current) = steps
        .iter()
        .find(|step| step.ordinal == instance.current_step && step.state == "pending")
    else {
        return Ok(());
    };
    let step = StaffApprovalStep {
        user_id: current.approver_user_id.clone(),
        authority: current.authority.clone(),
        candidate_user_ids: pool_ids(current.approver_pool_json.as_deref()),
        required_role: current.required_role.clone(),
        stage: current.stage.clone(),
        snapshot_json: current.route_snapshot_json.clone(),
    };
    let facts = ApprovalDecisionGuardFacts {
        key: &request.key,
        company_id: &request.company_id,
        kind: "overtime",
        record_id: &request.record_id,
        actor_user_id: &request.user_id,
        actor_assignment_id: &request.assignment_id,
        actor_role: &request.role,
        approve: request.approve,
        is_override: request.override_decision,
        instance_id: &instance.id,
        instance_version: instance.version,
        instance_requester_user_id: &instance.requester_user_id,
        instance_assignee_user_id: instance.assignee_user_id.as_deref(),
        instance_branch_id: instance.branch_id.as_deref(),
        instance_department_id: instance.department_id.as_deref(),
        step: &step,
        step_id: &current.id,
        step_ordinal: current.ordinal,
        step_pool_present: current
            .approver_pool_json
            .as_deref()
            .is_some_and(|pool| !pool.is_empty()),
        record_version: request.expected_version,
        now: request.now,
        authority_snapshot_guard: None,
        has_next: has_next(&steps, current.ordinal),
        next_recipients: &[],
    };
    stage_and_execute_decision_guards(
        connection,
        &crate::approval_open_policy::OwnerPolicy,
        &crate::approval_decision_policy::OwnerPolicy,
        &facts,
    )
    .await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
struct WorkflowOvertimePrepare;

impl OvertimeApprovalPreparePort for WorkflowOvertimePrepare {
    fn prepare_decision<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimePrepareRequest,
    ) -> PgWorkFuture<'a, OvertimePrepareOutcome, BusinessError> {
        Box::pin(async move {
            stage_overtime_guards(connection, request).await?;
            let decision = if request.override_decision {
                prepare_owner_decision_override(
                    connection,
                    PrepareOwnerDecision {
                        company_id: &request.company_id,
                        user_id: &request.user_id,
                        role: &request.role,
                        key: &request.key,
                        record_id: &request.record_id,
                        approve: request.approve,
                        note: &request.note,
                        expected_version: request.expected_version,
                        now: request.now,
                        kind: "overtime",
                    },
                    DecisionOverride {
                        can_override: request.can_override,
                        evidence_json: &request.evidence_json,
                    },
                )
                .await?
            } else {
                prepare_owner_decision_with_evidence(
                    connection,
                    PrepareOwnerDecision {
                        company_id: &request.company_id,
                        user_id: &request.user_id,
                        role: &request.role,
                        key: &request.key,
                        record_id: &request.record_id,
                        approve: request.approve,
                        note: &request.note,
                        expected_version: request.expected_version,
                        now: request.now,
                        kind: "overtime",
                    },
                    &request.evidence_json,
                )
                .await?
            };
            Ok(OvertimePrepareOutcome {
                final_decision: decision.final_decision,
                next_stage: None,
                phase: decision.phase,
            })
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct WorkflowOvertimeClose;

impl OvertimeApprovalClosePort for WorkflowOvertimeClose {
    fn close_approvals<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            close_owner_approvals(
                connection,
                CloseOwnerApprovals {
                    company_id: &request.company_id,
                    key: &request.key,
                    record_id: &request.record_id,
                    user_id: &request.user_id,
                    reason: &request.reason,
                    expected_version: request.expected_version,
                    now: request.now,
                    kind: "overtime",
                },
            )
            .await
            .map_err(PgTransactionError::from)
        })
    }
}

/// Execute one `$n` statement with ordered JSON binds on the
/// caller's connection (the work_probe planned-statement
/// pattern, restricted to the String/Number binds both planners
/// here emit).
async fn exec_bound(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[serde_json::Value],
) -> Result<(), PgTransactionError<BusinessError>> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in binds {
        query = match value {
            serde_json::Value::String(text) => query.bind(text.clone()),
            serde_json::Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
            serde_json::Value::Null => query.bind(Option::<String>::None),
            serde_json::Value::Bool(flag) => query.bind(*flag),
            _ => query.bind(Option::<String>::None),
        };
    }
    query.execute(&mut *connection).await?;
    Ok(())
}

/// `?` → `$n` renumbering for planner statements (the
/// `work_probe.rs` `renumber` twin).
fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Collaboration notification binding: the pure planner owns the
/// INSERT + binds (id `ntf-overtime-{id}-{version}-{user}` from
/// idempotency key `overtime-{id}-{version}`, the retained
/// `nativeOvertimeNotification` shape); this adapter executes
/// the planned statement verbatim on the caller's connection.
#[derive(Clone, Copy, Debug, Default)]
struct CollaborationOvertimeNotify;

impl OvertimeNotificationPort for CollaborationOvertimeNotify {
    fn notify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeNotifyRequest<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let company = CompanyId::new(request.company_id.to_owned())?;
            let planned = plan_notification_statement(
                &company,
                &NotificationStatementInput {
                    company_id: request.company_id.to_owned(),
                    user_id: request.user_id.to_owned(),
                    record_type: request.record_type.to_owned(),
                    record_id: request.record_id.to_owned(),
                    record_version: request.record_version,
                    message: request.message.to_owned(),
                    now: request.now,
                    idempotency_key: format!("overtime-{}-{}", request.record_id, request.record_version),
                    ..Default::default()
                },
            )?;
            exec_bound(connection, &renumber(&planned.sql), &planned.values).await
        })
    }
}

pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let targets = build_targets(config, pools)?;
    validate_targets(&targets)?;
    let reads = reads_router(
        targets
            .iter()
            .enumerate()
            .map(|(index, target)| {
                (
                    ReadTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                    },
                    OvertimePorts::with_pg(pools[index + 1].clone()),
                )
            })
            .collect(),
    )
    .map_err(|_| "PRIVATE_API_OVERTIME_R3_READS_INVALID")?;
    let commands = commands_router(
        targets
            .iter()
            .enumerate()
            .map(|(index, target)| {
                (
                    CommandTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                        origin: format!("https://{}", target.host),
                    },
                    OvertimeCommandPorts::with_pg(
                        pools[index + 1].clone(),
                        Arc::new(PgOvertimePreview::new(pools[index + 1].clone())),
                        Arc::new(
                            PgOvertimeCreate::with_ports(
                                pools[index + 1].clone(),
                                Arc::new(WorkflowOvertimeOpen),
                                Arc::new(WorkflowOvertimePrepare),
                                Arc::new(WorkflowOvertimeClose),
                                Arc::new(PgOvertimeEvidenceBinding),
                                Arc::new(CollaborationOvertimeNotify),
                            )
                            .with_authority(Arc::new(PgOvertimeCompanyAuthority)),
                        ),
                    ),
                )
            })
            .collect(),
    )
    .map_err(|_| "PRIVATE_API_OVERTIME_R3_COMMANDS_INVALID")?;
    Ok(router.merge(reads).merge(commands))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_people_payroll_server::public::native_r3_overtime_commands::{
        OvertimeActor as CommandActor, OvertimeCommandPort,
    };
    use std::future::Future;

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn target(host: &str, slug: &str) -> OvertimeMountTarget {
        OvertimeMountTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
        }
    }

    fn actor() -> CommandActor {
        CommandActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            permissions: Vec::new(),
        }
    }

    fn guard_row(ordinal: i64, state: &str) -> GuardStepRow {
        GuardStepRow {
            id: format!("s-{ordinal}"),
            ordinal,
            approver_user_id: "u-1".into(),
            authority: "department".into(),
            required_role: None,
            stage: None,
            state: state.into(),
            approver_pool_json: None,
            route_snapshot_json: None,
        }
    }

    #[test]
    fn guard_facts_pool_and_next_mirror_persisted_rows() {
        assert_eq!(pool_ids(Some("[\"a\",\"b\"]")), ["a", "b"]);
        assert!(pool_ids(None).is_empty());
        assert!(pool_ids(Some("not-json")).is_empty());
        assert!(pool_ids(Some("[]")).is_empty());
        let steps = vec![guard_row(1, "approved"), guard_row(2, "pending")];
        assert!(has_next(&steps, 1));
        assert!(!has_next(&steps, 2));
        let done = vec![guard_row(1, "pending"), guard_row(2, "approved")];
        assert!(!has_next(&done, 1));
    }

    #[test]
    fn targets_are_exact_and_distinct() {
        assert!(validate_targets(&[target("acme.jesadakorn.com", "acme")]).is_ok());
        for invalid in [
            vec![],
            vec![target("acme.jesadakorn.com", "acme"); 2],
            vec![target("", "acme")],
            vec![target("acme.jesadakorn.com", "")],
        ] {
            assert_eq!(
                validate_targets(&invalid),
                Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID")
            );
        }
    }

        #[test]
    fn pg_command_parse_gates_and_eligibility_stays_fail_closed() {
        use std::str::FromStr;
        let (command, eligibility) = block_on(async {
            let options = sqlx::postgres::PgConnectOptions::from_str(
                "postgres://erpx_test_admin@127.0.0.1:5432/postgres",
            )
            .unwrap();
            let config =
                erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(
                    options,
                )
                .unwrap();
            let pool = erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
                &config,
                erpx_platform_runtime_server::public::postgres::PoolLimits::default(),
            )
            .unwrap();
            let port = PgOvertimeCreate::new(pool);
            let who = actor();
            let body = serde_json::json!({});
            let command = port.command(&who, "ot-1", &body, "k-1").await;
            let eligibility = port.eligibility(&who, &body, "k-1").await;
            (command, eligibility)
        });
        // Slices C/D landed: both arms parse first (`{}`
        // fails the schema gate before any port touch), exactly
        // as the owner tests pin.
        let command_error = command.unwrap_err();
        assert_eq!(command_error.code, "VALIDATION_FAILED");
        assert_eq!(command_error.kind, FailureKind::InvalidInput);
        let eligibility_error = eligibility.unwrap_err();
        assert_eq!(eligibility_error.code, "VALIDATION_FAILED");
        assert_eq!(eligibility_error.kind, FailureKind::InvalidInput);
    }
}
