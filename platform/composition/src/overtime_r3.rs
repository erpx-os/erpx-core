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
//! `router = crate::overtime_r3::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, plan_notification_statement,
};
use erpx_people_payroll_server::public::native_r3_overtime_commands::{
    OvertimeActor as CommandActor, OvertimeAttachmentBindingPort, OvertimeBindingRequest, OvertimeBindingStep,
    OvertimeCommandPort, OvertimeCommandPorts, OvertimeNotificationPort, OvertimePreparedBinding,
    OvertimeTarget as CommandTarget, PgOvertimeCreate, PgOvertimePreview,
    router as commands_router,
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
use erpx_workflow_server::public::approval_planning::{
    CloseOwnerApprovals, DecisionOverride, OpenOwnerApproval, PrepareOwnerDecision,
    StaffApprovalStep, close_owner_approvals, open_owner_approval,
    prepare_owner_decision_override, prepare_owner_decision_with_evidence,
};
use sqlx::PgConnection;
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

#[derive(Clone, Copy, Debug, Default)]
struct WorkflowOvertimePrepare;

impl OvertimeApprovalPreparePort for WorkflowOvertimePrepare {
    fn prepare_decision<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimePrepareRequest,
    ) -> PgWorkFuture<'a, OvertimePrepareOutcome, BusinessError> {
        Box::pin(async move {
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
    #[allow(clippy::too_many_arguments)]
    fn notify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        record_type: &'a str,
        record_id: &'a str,
        record_version: i64,
        message: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let company = CompanyId::new(company_id.to_owned())?;
            let planned = plan_notification_statement(
                &company,
                &NotificationStatementInput {
                    company_id: company_id.to_owned(),
                    user_id: user_id.to_owned(),
                    record_type: record_type.to_owned(),
                    record_id: record_id.to_owned(),
                    record_version,
                    message: message.to_owned(),
                    now,
                    idempotency_key: format!("overtime-{record_id}-{record_version}"),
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
                        Arc::new(PgOvertimeCreate::with_ports(
                            pools[index + 1].clone(),
                            Arc::new(WorkflowOvertimeOpen),
                            Arc::new(WorkflowOvertimePrepare),
                            Arc::new(WorkflowOvertimeClose),
                            Arc::new(PgOvertimeEvidenceBinding),
                            Arc::new(CollaborationOvertimeNotify),
                        )),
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
        // Slice C landed: the command arm parses first (`{}`
        // fails the schema gate before any port touch), it no
        // longer returns the stub code. Eligibility remains the
        // stub until slice D.
        let command_error = command.unwrap_err();
        assert_eq!(command_error.code, "VALIDATION_FAILED");
        assert_eq!(command_error.kind, FailureKind::InvalidInput);
        let eligibility_error = eligibility.unwrap_err();
        assert_eq!(
            eligibility_error.code,
            "PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE"
        );
        assert_eq!(eligibility_error.kind, FailureKind::Unavailable);
    }
}
