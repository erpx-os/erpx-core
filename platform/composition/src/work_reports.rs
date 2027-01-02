//! Native Work reports HTTP assembly.
//!
//! Composition supplies the current Account/Holding proof and runs
//! every owner fact read inside one `HoldingWorkAuthorizer` unit
//! (the retained `withPolicyReadSnapshot` fence), mirroring
//! `NativeWorkReportService::read` for the POST loopback: access
//! permission `self.tasks`, destination `work/native-report`.
//! Owner SQL stays with its owner: people-payroll candidate/people
//! reads via the native-read planner, records candidates via the
//! lane-35 statements and projection, workflow decisions/saved
//! routes via the wave3 planner, flow views via the combined
//! resolver, and the projection via one `read_projection_facts`
//! call. Organization nodes run through the Organization owner
//! planner (`owner_statement` on the `work_report_organization_nodes`
//! kind) and records events through the lane-35 `EVENTS_SQL` plus
//! `project_events`, both on the unit connection inside the same
//! fence. See the r27w07 lane REPORT for the per-source
//! verification.
use crate::business_http::BusinessScopeSlugs;
use crate::expenses_flow::{PgExpenseFlowFactsAdapter, PgExpenseFlowGuardAdapter};
use crate::work_probe::{
    OrderFlowFactsAdapter, OrderFlowGuard, OtherFlowInventoryGuard, OtherFlowInvoiceFacts,
    OtherFlowInvoiceGuard, OtherFlowJournalGuard, OtherFlowMarkedAuthority, OtherFlowRequestFacts,
    OtherFlowWorkforceGuard, flow_resolution_actor,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_organization_server::public::organization_owner_write::owner_statement;
use erpx_people_payroll_server::public::native_read_sql::read_statement;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_records_server::public::native_lane_35::domain::{
    CandidateRow, EventRow, SubmitTime, parse_ids, project_candidates, project_events,
};
use erpx_records_server::public::native_lane_35::postgres::{
    CANDIDATES_SQL, EVENTS_SQL, SUBMITS_SQL,
};
use erpx_work_projection_server::public::native_r3_work_reports::{
    NativeWorkReportsActor, NativeWorkReportsBackend, NativeWorkReportsFuture,
    NativeWorkReportsProjection, NativeWorkReportsRequest, context_changed, read_projection_facts,
};
use erpx_work_projection_server::public::work_report_facts::ReportFacts;
use erpx_workflow_server::public::flow_http_impl::{FlowGuards, combined};
use erpx_workflow_server::public::routing_attention::FlowKind;
use erpx_workflow_server::public::workflow_wave3::{
    WF_NATIVE_WORK_REPORT_DECISIONS, WF_NATIVE_WORK_REPORT_SAVED_ROUTES, plan,
};
use serde_json::{Map, Value};
use sqlx::{Column, PgConnection, Row, TypeInfo};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORK_REPORTS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_REPORT_UNAVAILABLE",
        "The native Work report is unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn flow_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "FLOW_NOT_FOUND",
        "Flow record not found.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct WorkReportsSources;

impl HoldingWorkSourcePreparation for WorkReportsSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct NativeWorkReportsConfiguration {
    holding: HoldingId,
    /// Holding pool retained for the W3 constructor contract; every
    /// fact read (nodes and records events included) runs on the
    /// authorizer unit connection and does not use it.
    #[allow(dead_code)]
    pool: DatabasePool,
}

impl NativeWorkReportsConfiguration {
    pub fn new(holding: HoldingId, pool: DatabasePool) -> Self {
        Self { holding, pool }
    }
}

/// Owner read kinds, byte-identical to the literals the retained TS
/// adapters send (`native_read_sql` consts are not re-exported
/// publicly yet; `read_statement` is the public entry).
const EXPENSE_OPEN: &str = "people_payroll_rd_work_report_expense_open";
const EXPENSE_ENFORCED: &str = "people_payroll_rd_work_report_expense_enforced";
const LEAVE: &str = "people_payroll_rd_work_report_leave";
const PEOPLE: &str = "people_payroll_rd_work_report_people";
/// Organization planner kind, byte-identical to
/// `WORK_REPORT_ORGANIZATION_NODES` (`organization_owner_write.rs:423`).
/// The const is not re-exported publicly, `owner_statement` is
/// (composition precedent: the org deadline literal in
/// `commercial.rs`).
const NODES: &str = "work_report_organization_nodes";

/// TS `expenseCompanyHistoryScope` selection, pure form: only
/// `enforced` selects the enforced expense statement; `shadow`,
/// `disabled` and unset select the open statement. Invalid values
/// and non-local enforcement fail closed with the retained
/// package-enforcement codes.
fn expense_kind_for(
    mode: Option<&str>,
    environment: Option<&str>,
) -> Result<&'static str, BusinessError> {
    let mode = mode.unwrap_or("disabled");
    let enforced = match mode {
        "disabled" | "shadow" => false,
        "enforced" => true,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != "disabled" && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(if enforced {
        EXPENSE_ENFORCED
    } else {
        EXPENSE_OPEN
    })
}

fn expense_kind() -> Result<&'static str, BusinessError> {
    expense_kind_for(
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
            .ok()
            .as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

fn flow_kind(value: &str) -> Option<FlowKind> {
    FlowKind::parse(value)
}

/// Owner planner statements use `?` placeholders; renumber to
/// PostgreSQL `$n` in order (composition precedent).
fn renumbered(plan_sql: &str) -> String {
    let mut out = String::with_capacity(plan_sql.len() + 8);
    let mut index = 0usize;
    for ch in plan_sql.chars() {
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

fn cell(row: &sqlx::postgres::PgRow, name: &str) -> Result<Value, BusinessError> {
    let type_name = row
        .columns()
        .iter()
        .find(|column| column.name() == name)
        .map(|column| column.type_info().name().to_owned())
        .unwrap_or_default();
    let value = match type_name.as_str() {
        "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" => row
            .try_get::<Option<String>, _>(name)
            .map(|value| value.map(Value::String).unwrap_or(Value::Null)).map_err(|_| unavailable())?,
        "INT8" => row
            .try_get::<Option<i64>, _>(name)
            .map(|value| value.map(Value::from).unwrap_or(Value::Null)).map_err(|_| unavailable())?,
        "INT4" => row.try_get::<Option<i32>, _>(name).map(|value| {
            value
                .map(|number| Value::from(i64::from(number)))
                .unwrap_or(Value::Null)
        }).map_err(|_| unavailable())?,
        "INT2" => row.try_get::<Option<i16>, _>(name).map(|value| {
            value
                .map(|number| Value::from(i64::from(number)))
                .unwrap_or(Value::Null)
        }).map_err(|_| unavailable())?,
        "FLOAT8" => row.try_get::<Option<f64>, _>(name).map(|value| {
            value
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        }).map_err(|_| unavailable())?,
        "FLOAT4" => row.try_get::<Option<f32>, _>(name).map(|value| {
            value
                .and_then(|number| serde_json::Number::from_f64(f64::from(number)))
                .map(Value::Number)
                .unwrap_or(Value::Null)
        }).map_err(|_| unavailable())?,
        "NUMERIC" => row
            .try_get::<Option<String>, _>(name)
            .map(|value| match value {
                None => Value::Null,
                Some(text) => text
                    .parse::<f64>()
                    .ok()
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number)
                    .unwrap_or(Value::Null),
            }).map_err(|_| unavailable())?,
        "BOOL" => row
            .try_get::<Option<bool>, _>(name)
            .map(|value| value.map(Value::Bool).unwrap_or(Value::Null)).map_err(|_| unavailable())?,
        "JSON" | "JSONB" => row
            .try_get::<Option<Value>, _>(name)
            .map(|value| value.unwrap_or(Value::Null)).map_err(|_| unavailable())?,
        _ => row.try_get::<Value, _>(name).map_err(|_| unavailable())?,
    };
    Ok(value)
}

fn row_values(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = Map::new();
    for column in row.columns() {
        object.insert(
            column.name().to_owned(),
            cell(row, column.name()).map_err(|_| unavailable())?,
        );
    }
    Ok(Value::Object(object))
}

/// Run one owner-planned statement on the unit connection and render
/// every column as JSON. Persistence failure fails closed.
async fn read_all(
    connection: &mut PgConnection,
    plan_sql: &str,
    binds: &[String],
) -> Result<Vec<Value>, BusinessError> {
    let sql = renumbered(plan_sql);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = query.bind(bind.as_str());
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.iter().map(row_values).collect()
}

fn planned_values(values: &[Value]) -> Result<Vec<String>, BusinessError> {
    values
        .iter()
        .map(|value| value.as_str().map(str::to_owned).ok_or_else(unavailable))
        .collect()
}

pub struct NativeWorkReportsService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: NativeWorkReportsConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> NativeWorkReportsService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: NativeWorkReportsConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "self.tasks".into(),
            module: None,
            destination: "work/native-report".into(),
            api: true,
        }
    }

    /// One authorizer unit: holding fence plus `self.tasks`, then
    /// the caller's read on the unit connection. Every fact read
    /// below runs through here.
    async fn unit<T, F>(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        op: F,
    ) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'c>,
            >
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let holding = self.configuration.holding.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || Ok(selection),
                Self::access(),
                WorkReportsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let op = op.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("self.tasks")?;
                        op(connection, current).await.map_err(PgTransactionError::Business)
                    })
                },
            )
            .await
    }

    pub async fn actor_company(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<String, Error> {
        self.unit(host, proof, selection, |_, current| {
            Box::pin(async move {
                Ok(current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned())
            })
        })
        .await
    }

    pub async fn candidates(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<Vec<Value>, Error> {
        self.unit(host, proof, selection, |connection, current| {
            Box::pin(async move {
                let company = current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned();
                let expense_kind = expense_kind()?;
                let expense_sql = read_statement(expense_kind).ok_or_else(unavailable)?.sql;
                let leave_sql = read_statement(LEAVE).ok_or_else(unavailable)?.sql;
                let bind = [company.clone()];
                let mut rows = read_all(connection, expense_sql, &bind).await?;
                rows.extend(read_all(connection, leave_sql, &bind).await?);
                let candidate_rows = sqlx::query(CANDIDATES_SQL)
                    .bind(company.as_str())
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?
                    .into_iter()
                    .map(|row| {
                        Ok(CandidateRow {
                            approval_json: row.try_get("approval_json")?,
                            items_json: row.try_get("items_json")?,
                            id: row.try_get("id")?,
                            kind: row.try_get("kind")?,
                            title: row.try_get("title")?,
                            state: row.try_get("state")?,
                            requester_user_id: row.try_get("requester_user_id")?,
                            branch_id: row.try_get("branch_id")?,
                            department_id: row.try_get("department_id")?,
                            currency: row.try_get("currency")?,
                            created_at: row.try_get("created_at")?,
                            updated_at: row.try_get("updated_at")?,
                        })
                    })
                    .collect::<Result<Vec<CandidateRow>, sqlx::Error>>()
                    .map_err(|_| unavailable())?;
                let ids: Vec<String> = candidate_rows.iter().map(|row| row.id.clone()).collect();
                let submits = if ids.is_empty() {
                    Vec::new()
                } else {
                    let ids_json = serde_json::to_string(&ids).map_err(|_| unavailable())?;
                    sqlx::query(SUBMITS_SQL)
                        .bind(company.as_str())
                        .bind(ids_json.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .into_iter()
                        .map(|row| {
                            Ok(SubmitTime {
                                request_id: row.try_get("request_id")?,
                                submitted_at: row.try_get("submitted_at")?,
                            })
                        })
                        .collect::<Result<Vec<SubmitTime>, sqlx::Error>>()
                        .map_err(|_| unavailable())?
                };
                let projected = project_candidates(candidate_rows, submits);
                for candidate in &projected {
                    rows.push(serde_json::to_value(candidate).map_err(|_| unavailable())?);
                }
                Ok(rows)
            })
        })
        .await
    }

    pub async fn people(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<Vec<Value>, Error> {
        self.unit(host, proof, selection, |connection, current| {
            Box::pin(async move {
                let company = current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned();
                let sql = read_statement(PEOPLE).ok_or_else(unavailable)?.sql;
                read_all(connection, sql, &[company]).await
            })
        })
        .await
    }

    pub async fn nodes(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<Vec<Value>, Error> {
        self.unit(host, proof, selection, |connection, current| {
            Box::pin(async move {
                let company = current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned();
                let planned =
                    owner_statement(NODES, &[Value::String(company)]).map_err(business)?;
                let binds = planned_values(&planned.1)?;
                read_all(connection, &planned.0, &binds).await
            })
        })
        .await
    }

    pub async fn events(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        ids: String,
    ) -> Result<Vec<Value>, Error> {
        self.unit(host, proof, selection, move |connection, current| {
            let ids = ids.clone();
            Box::pin(async move {
                let company = current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned();
                // Lane-35 handler parity: strictly validate the id
                // array before it reaches the `$2::jsonb` cast.
                parse_ids(&ids)?;
                let event_rows = sqlx::query(EVENTS_SQL)
                    .bind(company.as_str())
                    .bind(ids.as_str())
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?
                    .into_iter()
                    .map(|row| {
                        Ok(EventRow {
                            id: row.try_get("id")?,
                            record_id: row.try_get("record_id")?,
                            action: row.try_get("action")?,
                            actor: row.try_get("actor")?,
                            at: row.try_get("at")?,
                            reason: row.try_get("reason")?,
                        })
                    })
                    .collect::<Result<Vec<EventRow>, sqlx::Error>>()
                    .map_err(|_| unavailable())?;
                let events = project_events(event_rows);
                events
                    .iter()
                    .map(|event| serde_json::to_value(event).map_err(|_| unavailable()))
                    .collect()
            })
        })
        .await
    }

    pub async fn access_flow(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: String,
        id: String,
    ) -> Result<(), Error> {
        let Some(kind) = flow_kind(&kind) else {
            return Err(PgTransactionError::Business(flow_not_found()));
        };
        let clock = self.clock.clone();
        // Access pre-check over the same resolver `flow` serves:
        // guard/record refusals keep their `FailureKind` so the
        // router skips the candidate. The retained per-kind
        // detail-reader port is the follow-up binding (REPORT).
        self.unit(host, proof, selection, move |connection, current| {
            let clock = clock.clone();
            let id = id.clone();
            Box::pin(async move {
                resolve_view(&*clock, connection, current, kind, &id).await?;
                Ok(())
            })
        })
        .await
    }

    pub async fn flow_view(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: String,
        id: String,
    ) -> Result<Value, Error> {
        let Some(kind) = flow_kind(&kind) else {
            return Err(PgTransactionError::Business(flow_not_found()));
        };
        let clock = self.clock.clone();
        self.unit(host, proof, selection, move |connection, current| {
            let clock = clock.clone();
            let id = id.clone();
            Box::pin(async move { resolve_view(&*clock, connection, current, kind, &id).await })
        })
        .await
    }

    pub async fn decisions(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        ids: String,
    ) -> Result<Vec<Value>, Error> {
        self.unit(host, proof, selection, move |connection, current| {
            let ids = ids.clone();
            Box::pin(async move {
                let company = current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned();
                let planned = plan(
                    WF_NATIVE_WORK_REPORT_DECISIONS,
                    vec![Value::String(company), Value::String(ids)],
                )?;
                let binds = planned_values(&planned.values)?;
                read_all(connection, &planned.sql, &binds).await
            })
        })
        .await
    }

    pub async fn saved_routes(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        ids: String,
    ) -> Result<Vec<Value>, Error> {
        self.unit(host, proof, selection, move |connection, current| {
            let ids = ids.clone();
            Box::pin(async move {
                let company = current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned();
                let planned = plan(
                    WF_NATIVE_WORK_REPORT_SAVED_ROUTES,
                    vec![Value::String(company), Value::String(ids)],
                )?;
                let binds = planned_values(&planned.values)?;
                read_all(connection, &planned.sql, &binds).await
            })
        })
        .await
    }

    pub async fn projection(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        projection: NativeWorkReportsProjection,
        export_all: bool,
    ) -> Result<ReportFacts, Error> {
        self.unit(host, proof, selection, move |connection, current| {
            let projection = projection.clone();
            Box::pin(async move {
                let _ = current;
                read_projection_facts(connection, &projection, export_all).await
            })
        })
        .await
    }

    pub fn now_millis(&self) -> i64 {
        self.clock.now().get()
    }
}

/// Combined-resolver flow view on the unit connection. The
/// resolver raises `Forbidden`/`NotFound` business errors
/// verbatim, so the owner router skips refused candidates;
/// persistence failure maps to `WORK_REPORT_UNAVAILABLE`.
async fn resolve_view<C: Clock>(
    clock: &C,
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    kind: FlowKind,
    id: &str,
) -> Result<Value, BusinessError> {
    let resolver = combined(FlowGuards {
        inventory: OtherFlowInventoryGuard {
            holding: current.holding_id().clone(),
        },
        authority: OtherFlowMarkedAuthority,
        workforce: OtherFlowWorkforceGuard,
        journal: OtherFlowJournalGuard,
        order: OrderFlowGuard {
            holding: current.holding_id().clone(),
        },
        order_facts: OrderFlowFactsAdapter,
        invoice: OtherFlowInvoiceGuard,
        invoice_facts: OtherFlowInvoiceFacts,
        expense: PgExpenseFlowGuardAdapter,
        expense_facts: PgExpenseFlowFactsAdapter::new(),
        request_facts: OtherFlowRequestFacts,
    });
    resolver
        .resolve_flow_view(
            connection,
            &flow_resolution_actor(current),
            kind,
            id,
            clock.now(),
        )
        .await
        .map_err(business)
}

pub struct NativeWorkReportsHttpBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<NativeWorkReportsService<C>>,
}

impl<C: Clock + Send + Sync + 'static> NativeWorkReportsHttpBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<NativeWorkReportsService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch_slug, department_slug) = self.scopes.slugs(headers)?;
        let company = headers
            .get("x-erpx-context-company")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        if company.is_empty() {
            return Err(context_changed());
        }
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: CompanyId::new(company)?,
                branch_slug,
                department_slug,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> NativeWorkReportsBackend
    for NativeWorkReportsHttpBackend<C>
{
    fn actor_context<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
    ) -> NativeWorkReportsFuture<'a, NativeWorkReportsActor> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let company_id = self
                .service
                .actor_company(request.host, proof, selection)
                .await
                .map_err(business)?;
            Ok(NativeWorkReportsActor { company_id })
        })
    }

    fn candidates<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .candidates(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }

    fn access<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
        flow_kind: &'a str,
        id: &'a str,
    ) -> NativeWorkReportsFuture<'a, ()> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .access_flow(
                    request.host,
                    proof,
                    selection,
                    flow_kind.to_owned(),
                    id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    fn flow<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
        flow_kind: &'a str,
        id: &'a str,
    ) -> NativeWorkReportsFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .flow_view(
                    request.host,
                    proof,
                    selection,
                    flow_kind.to_owned(),
                    id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    fn people<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .people(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }

    fn nodes<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .nodes(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }

    fn decisions<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
        ids_json: &'a str,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .decisions(request.host, proof, selection, ids_json.to_owned())
                .await
                .map_err(business)
        })
    }

    fn events<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
        ids_json: &'a str,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .events(request.host, proof, selection, ids_json.to_owned())
                .await
                .map_err(business)
        })
    }

    fn saved_routes<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
        ids_json: &'a str,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .saved_routes(request.host, proof, selection, ids_json.to_owned())
                .await
                .map_err(business)
        })
    }

    fn projection<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        _: &'a NativeWorkReportsActor,
        projection: &'a NativeWorkReportsProjection,
        export_all: bool,
    ) -> NativeWorkReportsFuture<'a, ReportFacts> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .projection(
                    request.host,
                    proof,
                    selection,
                    projection.clone(),
                    export_all,
                )
                .await
                .map_err(business)
        })
    }

    fn now_millis(&self) -> i64 {
        self.service.now_millis()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_is_the_native_report_api_read() {
        let access = NativeWorkReportsService::<SharedClockProbe>::access();
        assert!(
            access
                .permission
                .is_satisfied_by(&["self.tasks".into()].into_iter().collect())
        );
        assert_eq!(access.destination, "work/native-report");
        assert!(access.api);
        assert!(access.module.is_none());
    }

    #[test]
    fn failure_mapping_keeps_business_errors_and_hides_persistence() {
        let forbidden = business(PgTransactionError::Business(scope()));
        assert_eq!(forbidden.code, "WORK_REPORTS_SCOPE_REQUIRED");
        assert_eq!(forbidden.kind, FailureKind::Forbidden);
        let unavailable = business(PgTransactionError::Persistence(
            sqlx::Error::PoolClosed.into(),
        ));
        assert_eq!(unavailable.code, "WORK_REPORT_UNAVAILABLE");
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
    }

    #[test]
    fn nodes_kind_plans_one_company_bind() {
        let (sql, values) = owner_statement(NODES, &[Value::String("company".to_owned())]).unwrap();
        assert_eq!(
            sql,
            "SELECT id,display_name FROM organization_nodes WHERE company_id=?"
        );
        assert_eq!(values, vec![Value::String("company".to_owned())]);
        assert_eq!(
            renumbered(&sql),
            "SELECT id,display_name FROM organization_nodes WHERE company_id=$1"
        );
        assert!(owner_statement(NODES, &[]).is_err());
    }

    #[test]
    fn events_sql_and_ids_stay_lane35_shaped() {
        assert!(EVENTS_SQL.contains("company_id=$1"));
        assert!(EVENTS_SQL.contains("$2::jsonb"));
        assert!(EVENTS_SQL.contains("ORDER BY created_at,id"));
        assert!(parse_ids("[\"r1\"]").is_ok());
        assert_eq!(
            parse_ids("' OR TRUE --").unwrap_err().code,
            "NATIVE_RECORDS_WORK_REPORT_REQUEST_INVALID"
        );
    }

    #[test]
    fn expense_kind_selects_open_unless_enforced_and_local() {
        assert_eq!(expense_kind_for(None, None).unwrap(), EXPENSE_OPEN);
        assert_eq!(
            expense_kind_for(Some("shadow"), Some("local")).unwrap(),
            EXPENSE_OPEN
        );
        assert_eq!(
            expense_kind_for(Some("enforced"), Some("local")).unwrap(),
            EXPENSE_ENFORCED
        );
        assert_eq!(
            expense_kind_for(Some("enforced"), None).unwrap_err().code,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT"
        );
        assert_eq!(
            expense_kind_for(Some("bogus"), Some("local"))
                .unwrap_err()
                .code,
            "PACKAGE_ENFORCEMENT_CONFIGURATION"
        );
    }

    #[test]
    fn renumber_rewrites_placeholders_in_order() {
        assert_eq!(renumbered("a=? AND b=?::jsonb"), "a=$1 AND b=$2::jsonb");
        assert_eq!(renumbered("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn unknown_flow_kind_is_none_so_access_skips() {
        assert_eq!(flow_kind("expense"), Some(FlowKind::Expense));
        assert_eq!(flow_kind("request"), Some(FlowKind::Request));
        assert_eq!(flow_kind("bogus"), None);
    }

    struct SharedClockProbe;

    impl Clock for SharedClockProbe {
        fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
            erpx_platform_shared_server::public::TimestampMillis::new(0)
        }
    }
}
