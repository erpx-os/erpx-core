//! Native HTTP writes for executive reports
//! (`POST /api/v1/holdings/{slug}/executive…`), mirroring the retained
//! TypeScript route dispatch in
//! `products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/executive/[[...path]]/route.ts`.
//! Account proof, Holding audience and origin pinning follow
//! `executive_generation`; each write resolves the sealed actor, runs the
//! TypeScript pre-replay gates on the authorizer connection, then commits
//! through `PgCommandLedger` with the effects in
//! [`crate::executive_report_commands`]. The keyless-in-application
//! `preview` action is read-only and runs the shared candidate validation
//! plus per-widget metric reads on the same connection.

use crate::business_http::BusinessScopeSlugs;
use crate::executive_generation_worker::ExecutiveContextView;
use crate::executive_report_commands::{
    CREATE_OPERATION, CreateFingerprint, CreateReportEffects, REVOKE_OPERATION, ReportCommandAuthority,
    RestoreCommandInput, RestoreReportEffects, RevokeFingerprint, RevokeShareEffects,
    SAVE_OPERATION, SHARE_OPERATION, ShareCommandInput, ShareFingerprint, SharePreviewInput,
    ShareReportEffects, TRANSFER_OPERATION, TransferFingerprint, TransferReportEffects,
    SaveCommandInput, SaveFingerprint, SaveReportEffects, active_share_recipient,
    build_preview_context, current_authority_actor, current_authority_target, iam_roles_on_conn,
    load_restore_input, metric_catalog_values, metric_supports_comparison,
    metric_unavailable_value, parse_create_input, parse_restore_input, parse_revoke_input,
    parse_save_input, parse_share_input, parse_share_preview_input, parse_transfer_input,
    query_metric_read, report_access_on_conn, require_author_current, validate_share_candidate,
};
use erpx_collaboration_server::public::executive_report_http::{
    ExecutiveActor, ExecutiveReportFuture, ExecutiveReportHttpTarget,
    ExecutiveReportPorts, Filters, IamRoleInfo, IamSnapshot, PgExecutiveReportBackend, metric_key,
    missing, pg_executive_report_backend, previous_period,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_runtime_server::public::executive_connections::active_executive_engagement;
use erpx_platform_runtime_server::public::executive_events::{
    DISTRIBUTE_PERMISSION, EventsActor, ExecutiveEventsBackend, ExecutiveEventsBackendFuture,
    ExecutiveEventsFuture, ExecutiveEventsPort, ReportAccessView,
};
use erpx_platform_runtime_server::public::{
    http_support::{
        HeaderMap, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode, header,
        post, to_bytes,
    },
    postgres::{DatabasePool, PgTransactionError},
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, IdentifierSource, RecordId,
};
use erpx_workflow_server::public::commands::{CommandJson, PgCommandLedger, WorkflowRequest};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

type Error = PgTransactionError<BusinessError>;
const MAX_BODY: usize = 256_000;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_REPORT_UNAVAILABLE",
        "The executive report could not be read.",
    )
}

fn missing_target() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "This Executive action does not exist.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct ReportSources;

impl HoldingWorkSourcePreparation for ReportSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

struct Ids;

impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("UUID record id")
    }
}

pub struct ExecutiveReportsTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub clock: Arc<C>,
}

type Targets<C> = Arc<BTreeMap<(String, String, String), ExecutiveReportsTarget<C>>>;

pub fn executive_reports_router<C: Clock + Send + Sync + 'static>(
    targets: Vec<ExecutiveReportsTarget<C>>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company.as_str().to_owned(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(unavailable());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/executive",
            post(handle_create::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}",
            post(handle_report_root::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/save",
            post(handle_save::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/share",
            post(handle_share::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/preview",
            post(handle_preview::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/transfer",
            post(handle_transfer::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/revoke",
            post(handle_revoke::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/restore",
            post(handle_restore::<C>),
        )
        .with_state(Arc::new(configured)))
}

fn resolve_target<'a, C>(
    targets: &'a Targets<C>,
    headers: &HeaderMap,
    holding_slug: &str,
) -> Result<&'a ExecutiveReportsTarget<C>, BusinessError> {
    let host = unique_request_header(headers, "host")?.ok_or_else(missing_target)?;
    let requested = unique_request_header(headers, "x-erpx-context-company")?;
    if let Some(company) = requested {
        targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(missing_target)
    } else {
        let mut candidates = targets
            .iter()
            .filter(|((h, s, _), _)| h == host && s == holding_slug);
        let (_, target) = candidates.next().ok_or_else(missing_target)?;
        if candidates.next().is_some() {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            ));
        }
        Ok(target)
    }
}

fn respond(result: Result<Value, BusinessError>) -> Response {
    let mut response = match result {
        Ok(result) => Json(json!({"data": result})).into_response(),
        Err(error) => {
            let status = match error.kind {
                FailureKind::InvalidInput if error.code == "BODY_TOO_LARGE" => {
                    StatusCode::PAYLOAD_TOO_LARGE
                }
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            (
                status,
                Json(json!({"error": {"code": error.code, "message": error.message}})),
            )
                .into_response()
        }
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        "private, no-store".parse().expect("fixed cache policy"),
    );
    response
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_request_header(headers, "idempotency-key")?
        .filter(|key| {
            (8..=100).contains(&key.len())
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
        })
}

async fn read_body(request: Request) -> Result<Value, BusinessError> {
    let body = to_bytes(request.into_body(), MAX_BODY).await.map_err(|_| {
        BusinessError::invalid("BODY_TOO_LARGE", "This report request is too large.")
    })?;
    if body.is_empty() {
        return Err(BusinessError::invalid(
            "INVALID_JSON",
            "A request body is required.",
        ));
    }
    serde_json::from_slice(&body).map_err(|_| {
        BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
    })
}

fn inbound_check(
    target: &ExecutiveReportsTarget<impl Clock>,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing_target());
    }
    if unique_request_header(headers, "origin")? != Some(inbound.expected_origin()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

async fn execute_create<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveReportsTarget<C>,
    headers: &HeaderMap,
    key: String,
    input: crate::executive_report_commands::CreateCommandInput,
) -> Result<Value, BusinessError> {
    inbound_check(target, headers)?;
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    let request = WorkflowRequest {
        record_id: format!("report-{key}"),
        key: key.clone(),
        operation: CREATE_OPERATION.into(),
        input: CommandJson::from_serializable(&CreateFingerprint {
            title: &input.title,
        })?,
    };
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.create".into(),
                module: None,
                destination: "executive/create".into(),
                api: true,
            },
            ReportSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let key = key.clone();
                let request = request.clone();
                let input = input.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing_target().into());
                    }
                    require_author_current(
                        connection,
                        current,
                        "executive.report.create",
                        clock.now().get(),
                    )
                    .await?;
                    let mut authority = ReportCommandAuthority {
                        current,
                        clock: clock.as_ref(),
                        permission: "executive.report.create",
                    };
                    let mut effects = CreateReportEffects {
                        current,
                        clock: clock.as_ref(),
                        key: &key,
                        input: &input,
                        prepared: None,
                    };
                    let mut ids = Ids;
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str())
                        .map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

async fn execute_save<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveReportsTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    key: String,
    input: SaveCommandInput,
) -> Result<Value, BusinessError> {
    inbound_check(target, headers)?;
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    let request = WorkflowRequest {
        record_id: report_id.clone(),
        key,
        operation: SAVE_OPERATION.into(),
        input: CommandJson::from_serializable(&SaveFingerprint {
            expected_version: input.expected_version,
            definition: &input.definition,
            filters: &input.filters,
        })?,
    };
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.edit".into(),
                module: None,
                destination: "executive/save".into(),
                api: true,
            },
            ReportSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let request = request.clone();
                let input = input.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing_target().into());
                    }
                    let access = report_access_on_conn(
                        connection,
                        current,
                        &request.record_id,
                        clock.now().get(),
                    )
                    .await?;
                    if !access.can_edit {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "REPORT_READ_ONLY",
                            "This report is shared as view only.",
                        )
                        .into());
                    }
                    let mut authority = ReportCommandAuthority {
                        current,
                        clock: clock.as_ref(),
                        permission: "executive.report.edit",
                    };
                    let mut effects = SaveReportEffects {
                        current,
                        clock: clock.as_ref(),
                        input: &input,
                        prepared: None,
                    };
                    let mut ids = Ids;
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str())
                        .map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

async fn execute_restore<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveReportsTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    key: String,
    restore: RestoreCommandInput,
) -> Result<Value, BusinessError> {
    inbound_check(target, headers)?;
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.create".into(),
                module: None,
                destination: "executive/restore".into(),
                api: true,
            },
            ReportSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let restore = restore.clone();
                let report_id = report_id.clone();
                let key = key.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing_target().into());
                    }
                    let now = clock.now().get();
                    let access =
                        report_access_on_conn(connection, current, &report_id, now).await?;
                    if !access.owner {
                        return Err(missing().into());
                    }
                    let loaded = load_restore_input(
                        connection,
                        &report_id,
                        restore.version,
                        restore.expected_version,
                    )
                    .await?;
                    if !access.can_edit {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "REPORT_READ_ONLY",
                            "This report is shared as view only.",
                        )
                        .into());
                    }
                    let request = WorkflowRequest {
                        record_id: report_id,
                        key,
                        operation: SAVE_OPERATION.into(),
                        input: CommandJson::from_serializable(&SaveFingerprint {
                            expected_version: loaded.expected_version,
                            definition: &loaded.definition,
                            filters: &loaded.filters,
                        })?,
                    };
                    let mut authority = ReportCommandAuthority {
                        current,
                        clock: clock.as_ref(),
                        permission: "executive.report.create",
                    };
                    let mut effects = RestoreReportEffects {
                        current,
                        clock: clock.as_ref(),
                        restore: &restore,
                        prepared: None,
                    };
                    let mut ids = Ids;
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str())
                        .map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

async fn execute_share<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveReportsTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    key: String,
    input: ShareCommandInput,
) -> Result<Value, BusinessError> {
    inbound_check(target, headers)?;
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let holding_slug = target.holding_slug.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    let request = WorkflowRequest {
        record_id: report_id,
        key,
        operation: SHARE_OPERATION.into(),
        input: CommandJson::from_serializable(&ShareFingerprint {
            recipient_id: &input.recipient_id,
            mode: &input.mode,
            role: &input.role,
            widget_ids: &input.widget_ids,
            expires_at: input.expires_at,
            filters: &input.filters,
        })?,
    };
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.share".into(),
                module: None,
                destination: "executive/share".into(),
                api: true,
            },
            ReportSources,
            move |connection, current| {
                let holding = holding.clone();
                let holding_slug = holding_slug.clone();
                let company = company.clone();
                let clock = clock.clone();
                let request = request.clone();
                let input = input.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing_target().into());
                    }
                    validate_share_candidate(
                        connection,
                        current,
                        &request.record_id,
                        &input,
                        true,
                        clock.now().get(),
                    )
                    .await?;
                    let mut authority = ReportCommandAuthority {
                        current,
                        clock: clock.as_ref(),
                        permission: "executive.report.share",
                    };
                    let mut effects = ShareReportEffects {
                        current,
                        clock: clock.as_ref(),
                        holding_slug: &holding_slug,
                        input: &input,
                        prepared: None,
                    };
                    let mut ids = Ids;
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str())
                        .map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

async fn execute_transfer<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveReportsTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    key: String,
    input: crate::executive_report_commands::TransferCommandInput,
) -> Result<Value, BusinessError> {
    inbound_check(target, headers)?;
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    let request = WorkflowRequest {
        record_id: report_id,
        key,
        operation: TRANSFER_OPERATION.into(),
        input: CommandJson::from_serializable(&TransferFingerprint {
            owner_id: &input.owner_id,
            assignment_id: &input.assignment_id,
            expected_version: input.expected_version,
            expected_shares: &input.expected_shares,
        })?,
    };
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.share".into(),
                module: None,
                destination: "executive/transfer".into(),
                api: true,
            },
            ReportSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let request = request.clone();
                let input = input.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing_target().into());
                    }
                    require_author_current(
                        connection,
                        current,
                        "executive.report.share",
                        clock.now().get(),
                    )
                    .await?;
                    let mut authority = ReportCommandAuthority {
                        current,
                        clock: clock.as_ref(),
                        permission: "executive.report.share",
                    };
                    let mut effects = TransferReportEffects {
                        current,
                        clock: clock.as_ref(),
                        input: &input,
                        prepared: None,
                    };
                    let mut ids = Ids;
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str())
                        .map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

async fn execute_revoke<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveReportsTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    key: String,
    share_id: String,
) -> Result<Value, BusinessError> {
    inbound_check(target, headers)?;
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    let request = WorkflowRequest {
        record_id: report_id,
        key,
        operation: REVOKE_OPERATION.into(),
        input: CommandJson::from_serializable(&RevokeFingerprint {
            share_id: &share_id,
        })?,
    };
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.share".into(),
                module: None,
                destination: "executive/revoke".into(),
                api: true,
            },
            ReportSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let request = request.clone();
                let share_id = share_id.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing_target().into());
                    }
                    let now = clock.now().get();
                    require_author_current(connection, current, "executive.report.share", now)
                        .await?;
                    let access = report_access_on_conn(
                        connection,
                        current,
                        &request.record_id,
                        now,
                    )
                    .await?;
                    if !access.owner {
                        return Err(missing().into());
                    }
                    let mut authority = ReportCommandAuthority {
                        current,
                        clock: clock.as_ref(),
                        permission: "executive.report.share",
                    };
                    let mut effects = RevokeShareEffects {
                        current,
                        clock: clock.as_ref(),
                        share_id: &share_id,
                        prepared: None,
                    };
                    let mut ids = Ids;
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str())
                        .map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

fn unavailable_widget(
    metric: &str,
    error: &Error,
    fallback_reason: &str,
    currency: &str,
    now: i64,
) -> Value {
    let (reason, status): (String, &'static str) = match error {
        Error::Business(found) => (found.message.to_owned(), "unavailable"),
        Error::Persistence(_) => (fallback_reason.to_owned(), "failed"),
    };
    metric_unavailable_value(metric, &reason, status, currency, now)
}

/// Read-only share preview (TS `previewShare`): candidate validation
/// without distribution reads, reader-context metric readings with
/// per-widget unavailable fallbacks, then freshness rechecks.
async fn execute_preview<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveReportsTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    input: SharePreviewInput,
) -> Result<Value, BusinessError> {
    inbound_check(target, headers)?;
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.share".into(),
                module: None,
                destination: "executive/preview".into(),
                api: true,
            },
            ReportSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let report_id = report_id.clone();
                let input = input.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing_target().into());
                    }
                    let now = clock.now().get();
                    let candidate_input = ShareCommandInput {
                        recipient_id: input.recipient_id.clone(),
                        mode: input.mode.clone(),
                        role: "viewer".to_owned(),
                        widget_ids: input.widget_ids.clone(),
                        expires_at: None,
                        filters: input.filters.clone(),
                    };
                    let candidate = validate_share_candidate(
                        connection,
                        current,
                        &report_id,
                        &candidate_input,
                        false,
                        now,
                    )
                    .await?;
                    let reader = if input.mode == "distribution" {
                        None
                    } else {
                        Some(
                            build_preview_context(
                                connection,
                                company.as_str(),
                                &input.recipient_id,
                                input.assignment_id.as_deref().unwrap_or(""),
                                now,
                            )
                            .await?,
                        )
                    };
                    let view = crate::executive_report_commands::view_from(current);
                    let mut metrics: std::collections::HashMap<String, Value> =
                        std::collections::HashMap::new();
                    let mut comparisons: std::collections::HashMap<String, Value> =
                        std::collections::HashMap::new();
                    for widget in &candidate.widgets {
                        let key = metric_key(&widget.metric, widget.breakdown.as_deref());
                        if let std::collections::hash_map::Entry::Vacant(e) = metrics.entry(key) {
                            let breakdown = widget.breakdown.as_deref().unwrap_or("default");
                            let value = match query_metric_read(
                                connection,
                                &view,
                                &widget.metric,
                                &input.filters,
                                breakdown,
                            )
                            .await
                            {
                                Ok(data) => data,
                                Err(error) => unavailable_widget(
                                    &widget.metric,
                                    &error,
                                    "This metric could not be previewed.",
                                    &input.filters.currency,
                                    now,
                                ),
                            };
                            e.insert(value);
                        }
                        if widget.compare_period.is_some() {
                            let value = if !metric_supports_comparison(&widget.metric) {
                                metric_unavailable_value(
                                    &widget.metric,
                                    "This metric does not support period comparison.",
                                    "unavailable",
                                    &input.filters.currency,
                                    now,
                                )
                            } else {
                                match previous_period(&input.filters) {
                                    Ok(previous) => {
                                        let breakdown =
                                            widget.breakdown.as_deref().unwrap_or("default");
                                        match query_metric_read(
                                            connection,
                                            &view,
                                            &widget.metric,
                                            &previous,
                                            breakdown,
                                        )
                                        .await
                                        {
                                            Ok(data) => data,
                                            Err(error) => unavailable_widget(
                                                &widget.metric,
                                                &error,
                                                "The comparison period could not be previewed.",
                                                &input.filters.currency,
                                                now,
                                            ),
                                        }
                                    }
                                    Err(error) => metric_unavailable_value(
                                        &widget.metric,
                                        error.message,
                                        "unavailable",
                                        &input.filters.currency,
                                        now,
                                    ),
                                }
                            };
                            comparisons.insert(widget.id.clone(), value);
                        }
                    }
                    require_selected_actor_current(connection, current, clock.now().get())
                        .await?;
                    if let Some(found) = &reader {
                        current_authority_target(
                            connection,
                            company.as_str(),
                            &input.recipient_id,
                            found,
                            now,
                        )
                        .await?;
                    } else if active_share_recipient(
                        connection,
                        company.as_str(),
                        &input.recipient_id,
                        now,
                    )
                    .await?
                    .is_none()
                    {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "RECIPIENT_ACCESS_CHANGED",
                            "The recipient's active membership or work role changed. Refresh the share preview.",
                        )
                        .into());
                    }
                    let fresh =
                        report_access_on_conn(connection, current, &report_id, now).await?;
                    if fresh.report.version != candidate.access.report.version {
                        return Err(BusinessError::new(
                            FailureKind::Conflict,
                            "REPORT_CHANGED",
                            "The report changed while its share preview was loading.",
                        )
                        .into());
                    }
                    let widgets: Vec<Value> = candidate
                        .widgets
                        .iter()
                        .map(|widget| {
                            let mut entry = json!({
                                "id": widget.id,
                                "title": widget.title,
                                "metric": widget.metric,
                                "data": metrics.get(&metric_key(&widget.metric, widget.breakdown.as_deref())).cloned().unwrap_or(Value::Null),
                            });
                            if widget.compare_period.is_some() {
                                entry["comparison"] = comparisons
                                    .get(&widget.id)
                                    .cloned()
                                    .unwrap_or(Value::Null);
                            }
                            entry
                        })
                        .collect();
                    Ok(json!({
                        "mode": input.mode,
                        "recipientContext": match &reader {
                            None => Value::Null,
                            Some(found) => json!({
                                "assignmentId": found.row.id,
                                "role": found.row.role,
                                "scope": found.scope,
                            }),
                        },
                        "widgets": widgets,
                        "updatedAt": clock.now().get(),
                    }))
                })
            },
        )
        .await
        .map_err(business)
}

async fn handle_create<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let target = resolve_target(&targets, &headers, &holding_slug)?;
        let key = command_key(&headers)?;
        let body = read_body(request).await?;
        let input = parse_create_input(&body)?;
        execute_create(target, &headers, key, input).await
    }
    .await;
    respond(result)
}

async fn action_request<C: Clock + Send + Sync + 'static>(
    targets: &Targets<C>,
    holding_slug: &str,
    report_id: &str,
    action: &str,
    request: Request,
) -> Result<Value, BusinessError> {
    let headers = request.headers().clone();
    let target = resolve_target(targets, &headers, holding_slug)?;
    let key = command_key(&headers)?;
    let body = read_body(request).await?;
    RecordId::new(report_id.to_owned()).map_err(|_| missing())?;
    let id = report_id.to_owned();
    match action {
        "save" => {
            let input = parse_save_input(&body)?;
            execute_save(target, &headers, id, key, input).await
        }
        "restore" => {
            let input = parse_restore_input(&body)?;
            execute_restore(target, &headers, id, key, input).await
        }
        "share" => {
            let input = parse_share_input(&body)?;
            execute_share(target, &headers, id, key, input).await
        }
        "preview" => {
            let input = parse_share_preview_input(&body)?;
            execute_preview(target, &headers, id, input).await
        }
        "transfer" => {
            let input = parse_transfer_input(&body)?;
            execute_transfer(target, &headers, id, key, input).await
        }
        "revoke" => {
            let share_id = parse_revoke_input(&body)?;
            execute_revoke(target, &headers, id, key, share_id).await
        }
        _ => Err(action_not_found()),
    }
}

async fn handle_report_root<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(action_request(&targets, &holding_slug, &report_id, "", request).await)
}

async fn handle_save<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(action_request(&targets, &holding_slug, &report_id, "save", request).await)
}

async fn handle_share<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(action_request(&targets, &holding_slug, &report_id, "share", request).await)
}

async fn handle_preview<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(action_request(&targets, &holding_slug, &report_id, "preview", request).await)
}

async fn handle_transfer<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(action_request(&targets, &holding_slug, &report_id, "transfer", request).await)
}

async fn handle_revoke<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(action_request(&targets, &holding_slug, &report_id, "revoke", request).await)
}

async fn handle_restore<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(action_request(&targets, &holding_slug, &report_id, "restore", request).await)
}

// ---------------------------------------------------------------------------
// Native GET report reads: composition ports behind the collaboration
// `executive_report_router` (OC710 Group A). Session resolution mirrors
// `executive_reads::authorize` with a selected-assignment admission (the
// calendar identity-port precedent): resource gates stay in the owner
// service (`reportAccess`/`requireAuthor` semantics via these ports).
// Metric reads bind the fail-closed `query_metric_read` seam until the
// generation worker metric port is promoted; HTML documents and module
// coverage have no Rust seam yet and fail closed (see REPORT.md).
// ---------------------------------------------------------------------------

fn author_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_AUTHOR_REQUIRED",
        "Executive authoring requires an active Level 1 or Level 2 engagement and a reviewed Executive access grant. Holding owners are also eligible.",
    )
}

pub struct ExecutiveReportReadPorts {
    host: String,
    holding_slug: String,
    holding: HoldingId,
    company: CompanyId,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl ExecutiveReportReadPorts {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host: String,
        holding_slug: String,
        holding: HoldingId,
        company: CompanyId,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            host,
            holding_slug,
            holding,
            company,
            policy,
            scopes,
            authorizer,
            pool,
            clock,
        }
    }

    fn now(&self) -> i64 {
        self.clock.now().get()
    }

    async fn connection(
        &self,
    ) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, BusinessError> {
        self.pool
            .raw()
            .acquire()
            .await
            .map_err(|_| unavailable())
    }

    fn view(actor: &ExecutiveActor) -> ExecutiveContextView {
        ExecutiveContextView {
            holding_id: actor.holding_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            scope_kind: if actor.department_id.is_some() {
                "department"
            } else if actor.branch_id.is_some() {
                "branch"
            } else {
                "holding"
            },
            role_revision: actor.role_revision().unwrap_or(0),
            identity_version: actor.identity_version().unwrap_or(0),
            // The plain snapshot carries no beta/modules facts; beta is
            // `false` and modules empty, so module-gated metrics stay
            // unavailable instead of being read without their gate.
            beta: false,
            permissions: actor.effective_permissions().to_vec(),
            modules: Vec::new(),
        }
    }
}

impl ExecutiveReportPorts for ExecutiveReportReadPorts {
    fn resolve_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> ExecutiveReportFuture<'a, ExecutiveActor> {
        Box::pin(async move {
            if host != self.host || holding_slug != self.holding_slug {
                return Err(missing_target());
            }
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(missing_target());
            }
            if unique_request_header(headers, "origin")?
                .is_some_and(|value| value != inbound.expected_origin())
            {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
            let (branch, department) = self.scopes.slugs(headers)?;
            let captured = CapturedHoldingMutation::capture(headers, branch, department);
            let company = self.company.clone();
            let expected_company = self.company.clone();
            let holding = self.holding.clone();
            let slug = self.holding_slug.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    host,
                    inbound.into_proof(),
                    move || captured.resolve_read(company),
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: None,
                        destination: "executive/read".into(),
                        api: true,
                    },
                    ReportSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = expected_company.clone();
                        let slug = slug.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(missing_target().into());
                            }
                            let selected = current.selection();
                            let workspace = selected.workspace();
                            let assignment = selected.assignment();
                            let permissions =
                                current.command_iam_metadata().permissions.clone();
                            Ok(ExecutiveActor {
                                company_id: workspace.company_id.as_str().to_owned(),
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                holding_id: holding.as_str().to_owned(),
                                holding_slug: slug.clone(),
                                holding_name: slug,
                                role: assignment.role.clone(),
                                permissions: permissions.clone(),
                                iam: Some(IamSnapshot {
                                    permissions,
                                    role_revision: Some(selected.role_revision()),
                                    identity_version: Some(
                                        current.command_iam_metadata().identity_version,
                                    ),
                                }),
                            })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn current_authority<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
    ) -> ExecutiveReportFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection().await?;
            current_authority_actor(
                &mut connection,
                &actor.assignment_id,
                &actor.company_id,
                &actor.user_id,
                &actor.role,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
                None,
                actor.role_revision(),
                actor.identity_version(),
                None,
                None,
                None,
                self.now(),
            )
            .await
            .map_err(business)
        })
    }

    fn can_author<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
    ) -> ExecutiveReportFuture<'a, bool> {
        Box::pin(async move {
            Ok(self.has_permission(actor, "executive.access")
                && self.has_permission(actor, "executive.report.create")
                && self.executive_eligible(actor).await?)
        })
    }

    fn require_author<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
        permission: &'a str,
    ) -> ExecutiveReportFuture<'a, ()> {
        Box::pin(async move {
            self.current_authority(actor).await?;
            if !self.can_author(actor).await?
                || !self.has_permission(actor, permission)
            {
                return Err(author_required());
            }
            Ok(())
        })
    }

    fn executive_eligible<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
    ) -> ExecutiveReportFuture<'a, bool> {
        Box::pin(async move {
            if actor.role == "holding_owner"
                && self.has_permission(actor, "company.owner")
            {
                return Ok(true);
            }
            let mut connection = self.connection().await?;
            active_executive_engagement(
                &mut connection,
                &actor.company_id,
                &actor.user_id,
            )
            .await
            .map_err(business)
        })
    }

    fn has_permission(&self, actor: &ExecutiveActor, permission: &str) -> bool {
        actor.effective_permissions().iter().any(|value| value == permission)
    }

    fn metric_catalog<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
    ) -> ExecutiveReportFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let view = Self::view(actor);
            let mut connection = self.connection().await?;
            metric_catalog_values(&mut connection, &view)
                .await
                .map_err(business)
        })
    }

    fn query_metric<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
        metric: &'a str,
        filters: &'a Filters,
        breakdown: Option<&'a str>,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let view = Self::view(actor);
            let mut connection = self.connection().await?;
            query_metric_read(
                &mut connection,
                &view,
                metric,
                filters,
                breakdown.unwrap_or("default"),
            )
            .await
            .map_err(business)
        })
    }

    fn metric_supports_comparison(&self, metric: &str) -> bool {
        crate::executive_report_commands::metric_supports_comparison(metric)
    }

    fn metric_unavailable(
        &self,
        metric: &str,
        reason: &str,
        status: &str,
        currency: &str,
        now: i64,
    ) -> Value {
        crate::executive_report_commands::metric_unavailable_value(
            metric, reason, status, currency, now,
        )
    }

    fn html_widget_document(&self, _widget: &Value, _data: &Value, _accent: &str) -> Value {
        // Fail closed: the TS sanitizer/theme/chart rendering has no Rust
        // seam yet, so no document is minted (never an unsanitized one).
        Value::String(String::new())
    }

    fn iam_roles<'a>(
        &'a self,
        company_id: &'a str,
        roles: &'a [String],
    ) -> ExecutiveReportFuture<'a, BTreeMap<String, IamRoleInfo>> {
        Box::pin(async move {
            let mut connection = self.connection().await?;
            let roles = iam_roles_on_conn(&mut connection, company_id, roles)
                .await
                .map_err(business)?;
            Ok(roles
                .into_iter()
                .map(|(id, role)| {
                    (
                        id,
                        IamRoleInfo {
                            name: role.name,
                            scopes: role.scopes,
                            permissions: role.permissions,
                        },
                    )
                })
                .collect())
        })
    }

    fn executive_coverage(&self) -> Value {
        // Fail closed: the TS 32-module coverage plan has no Rust port
        // yet; the library payload carries an empty coverage list.
        json!([])
    }

    fn executive_ai_context<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
        filters: &'a Filters,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let view = Self::view(actor);
            let mut connection = self.connection().await?;
            let catalog = metric_catalog_values(&mut connection, &view)
                .await
                .map_err(business)?;
            let mut kept_catalog = Vec::new();
            let mut snapshots = Vec::new();
            let mut unavailable_metrics = Vec::new();
            for entry in catalog {
                if entry.get("available") != Some(&Value::Bool(true)) {
                    continue;
                }
                let Some(metric) = entry.get("id").and_then(Value::as_str) else {
                    continue;
                };
                match query_metric_read(
                    &mut connection,
                    &view,
                    metric,
                    filters,
                    "default",
                )
                .await
                {
                    Ok(data) => {
                        snapshots.push(json!({
                            "metric": metric,
                            "breakdown": "default",
                            "data": data,
                        }));
                        kept_catalog.push(entry);
                    }
                    Err(_error) => unavailable_metrics.push(json!(metric)),
                }
            }
            let organization = if self.has_permission(actor, "people.read") {
                json!({
                    "available": false,
                    "reason": "The organization source could not be read.",
                })
            } else {
                json!({
                    "available": false,
                    "reason": "The selected role cannot read organization and people data.",
                })
            };
            Ok(json!({
                "scope": {
                    "companyId": actor.company_id,
                    "branchId": actor.branch_id,
                    "departmentId": actor.department_id,
                    "role": actor.role,
                    "roleRevision": actor.role_revision(),
                },
                "filters": serde_json::to_value(filters).map_err(|_| unavailable())?,
                "catalog": kept_catalog,
                "modules": view.modules,
                "organization": organization,
                "snapshots": snapshots,
                "unavailableMetrics": unavailable_metrics,
                "capturedAt": self.now(),
                "coverage": "Authorized metric adapters available in the selected company and work scope. Module descriptions are structural context. Never infer missing payroll, profit, occupancy, forecasts or another company's data.",
            }))
        })
    }
}

/// One registered Holding target for the collaboration GET report router,
/// built beside the POST `executive_report_targets` push.
#[allow(clippy::too_many_arguments)]
pub fn executive_report_read_target(
    host: String,
    holding_slug: String,
    holding: HoldingId,
    company: CompanyId,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
) -> ExecutiveReportHttpTarget {
    let company_id = company.as_str().to_owned();
    let ports: Arc<dyn ExecutiveReportPorts> = Arc::new(ExecutiveReportReadPorts::new(
        host.clone(),
        holding_slug.clone(),
        holding,
        company,
        policy,
        scopes,
        authorizer,
        pool.clone(),
        clock,
    ));
    ExecutiveReportHttpTarget {
        origin: format!("https://{host}"),
        host,
        holding_slug,
        company: company_id,
        backend: Arc::new(pg_executive_report_backend(pool, ports)),
    }
}

// -- Executive events backend for `executive_events_router` -------------------
// One dispatcher backend over every Holding target (the owner router is
// single-backend, unlike the collaboration read router's target list):
// `resolve_actor` dispatches on the Host header and stashes the host in
// the opaque actor value so per-tick facts re-find their target without
// headers. Facts reuse the read ports above; access reuses the
// collaboration service on the same pool.
use sqlx::Row as _;

pub struct ExecutiveEventsTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub pool: DatabasePool,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

struct ExecutiveEventsEntry {
    ports: Arc<ExecutiveReportReadPorts>,
    service: Arc<PgExecutiveReportBackend>,
    pool: DatabasePool,
}

pub fn executive_events_backend(
    targets: Vec<ExecutiveEventsTarget>,
) -> Result<Arc<dyn ExecutiveEventsBackend>, BusinessError> {
    let mut configured: BTreeMap<(String, String, String), ExecutiveEventsEntry> =
        BTreeMap::new();
    for target in targets {
        if target.host.is_empty() || target.holding_slug.is_empty() {
            return Err(unavailable());
        }
        let company_id = target.company.as_str().to_owned();
        let ports = Arc::new(ExecutiveReportReadPorts::new(
            target.host.clone(),
            target.holding_slug.clone(),
            target.holding,
            target.company,
            target.policy,
            target.scopes,
            target.authorizer,
            target.pool.clone(),
            target.clock,
        ));
        let service = Arc::new(pg_executive_report_backend(
            target.pool.clone(),
            ports.clone(),
        ));
        if configured
            .insert(
                (
                    target.host.clone(),
                    target.holding_slug.clone(),
                    company_id,
                ),
                ExecutiveEventsEntry {
                    ports,
                    service,
                    pool: target.pool,
                },
            )
            .is_some()
        {
            return Err(unavailable());
        }
    }
    Ok(Arc::new(ExecutiveEventsBackendImpl {
        targets: configured,
    }))
}

struct ExecutiveEventsBackendImpl {
    targets: BTreeMap<(String, String, String), ExecutiveEventsEntry>,
}

impl ExecutiveEventsBackendImpl {
    fn entry_for_actor(
        &self,
        actor: &EventsActor,
    ) -> Result<(&ExecutiveEventsEntry, ExecutiveActor), BusinessError> {
        let parsed: ExecutiveActor =
            serde_json::from_value(actor.work.clone()).map_err(|_| unavailable())?;
        let host = actor
            .work
            .get("host")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        let entry = self
            .targets
            .get(&(
                host.to_owned(),
                parsed.holding_slug.clone(),
                parsed.company_id.clone(),
            ))
            .ok_or_else(missing_target)?;
        Ok((entry, parsed))
    }
}

impl ExecutiveEventsPort for ExecutiveEventsBackendImpl {
    fn report_access<'a>(
        &'a self,
        actor: &'a EventsActor,
        report_id: &'a str,
    ) -> ExecutiveEventsFuture<'a, ReportAccessView> {
        Box::pin(async move {
            let (entry, parsed) = self.entry_for_actor(actor)?;
            let access = entry.service.report_access(&parsed, report_id).await?;
            Ok(ReportAccessView {
                report_version: access.report.version,
                share_version: access.share.as_ref().map(|share| share.version),
                distribution_publisher_json: access
                    .share
                    .filter(|share| share.mode == "distribution")
                    .map(|share| share.publisher_json),
            })
        })
    }

    fn require_distributor<'a>(
        &'a self,
        actor: &'a EventsActor,
        publisher_json: &'a str,
    ) -> ExecutiveEventsFuture<'a, ()> {
        Box::pin(async move {
            let (entry, _viewer) = self.entry_for_actor(actor)?;
            let publisher: ExecutiveActor =
                serde_json::from_str(publisher_json).map_err(|_| author_required())?;
            entry
                .ports
                .require_author(&publisher, DISTRIBUTE_PERMISSION)
                .await
        })
    }

    fn work_revisions<'a>(
        &'a self,
        actor: &'a EventsActor,
    ) -> ExecutiveEventsFuture<'a, Value> {
        Box::pin(async move {
            let (entry, _parsed) = self.entry_for_actor(actor)?;
            let rows = sqlx::query(
                "SELECT table_name,revision FROM work_cache_revisions ORDER BY table_name",
            )
            .fetch_all(entry.pool.raw())
            .await
            .map_err(|_| unavailable())?;
            let mut revisions = Vec::with_capacity(rows.len());
            for row in &rows {
                let table_name: String =
                    row.try_get("table_name").map_err(|_| unavailable())?;
                let revision: i64 = row.try_get("revision").map_err(|_| unavailable())?;
                revisions.push(json!({"table_name": table_name, "revision": revision}));
            }
            Ok(Value::Array(revisions))
        })
    }
}

impl ExecutiveEventsBackend for ExecutiveEventsBackendImpl {
    fn resolve_actor<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> ExecutiveEventsBackendFuture<'a, EventsActor> {
        Box::pin(async move {
            let host = unique_request_header(headers, "host")?.ok_or_else(missing_target)?;
            let entry = if let Some(company) =
                unique_request_header(headers, "x-erpx-context-company")?
            {
                self.targets
                    .get(&(
                        host.to_owned(),
                        holding_slug.to_owned(),
                        company.to_owned(),
                    ))
                    .ok_or_else(missing_target)?
            } else {
                let mut candidates = self
                    .targets
                    .iter()
                    .filter(|((h, s, _), _)| h == host && s == holding_slug);
                let (_, entry) = candidates.next().ok_or_else(missing_target)?;
                if candidates.next().is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_COMPANY_REQUIRED",
                        "Select the Company before reading this Holding workspace.",
                    ));
                }
                entry
            };
            let resolved = entry
                .ports
                .resolve_actor(headers, host, holding_slug)
                .await?;
            let mut work = serde_json::to_value(&resolved).map_err(|_| unavailable())?;
            if let Some(object) = work.as_object_mut() {
                object.insert("host".to_owned(), json!(host));
            }
            Ok(EventsActor { work })
        })
    }
}
#[cfg(test)]
mod read_tests {
    use super::*;
    use erpx_collaboration_server::public::executive_report_http::ExecutiveReportBackend;
    use erpx_platform_runtime_server::public::http_support::routing::get;
    use std::net::SocketAddr;

    struct StubBackend;

    fn missing() -> ExecutiveReportFuture<'static, Value> {
        Box::pin(async { Err(missing_target()) })
    }

    impl ExecutiveReportBackend for StubBackend {
        fn library<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
        fn view<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
            _id: &'a str,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
        fn data<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
            _id: &'a str,
            _filters: Option<Filters>,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
        fn context<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
            _id: &'a str,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
        fn jobs<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
            _id: &'a str,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
        #[allow(clippy::too_many_arguments)]
        fn recipients<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
            _id: &'a str,
            _q: &'a str,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
        fn preview_contexts<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
            _id: &'a str,
            _recipient_id: &'a str,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
        fn transfer_candidates<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
            _id: &'a str,
        ) -> ExecutiveReportFuture<'a, Value> {
            missing()
        }
    }

    async fn sibling_ok() -> &'static str {
        "ok"
    }

    fn read_router() -> Router {
        erpx_collaboration_server::public::executive_report_http::executive_report_router(
            vec![ExecutiveReportHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                company: "company-1".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(StubBackend),
            }],
        )
        .expect("read router")
    }

    /// The explicit GET read routes must merge with the mounted
    /// sibling executive routes (ezze reads, generation generate/jobs,
    /// report revoke) without an axum routing panic, in either merge
    /// order. This merge panicked while the reads were a `{*rest}`
    /// catch-all (N125): matchit cannot nest a catch-all under
    /// `{report_id}` children.
    #[test]
    fn executive_read_routes_merge_with_sibling_executive_routes() {
        fn siblings() -> Router {
            Router::new()
                .route(
                    "/api/v1/holdings/{holding_slug}/executive/ezze-demo/access",
                    get(sibling_ok),
                )
                .route(
                    "/api/v1/holdings/{holding_slug}/executive/ezze-demo/metrics",
                    get(sibling_ok),
                )
                .route(
                    "/api/v1/holdings/{holding_slug}/executive/{report_id}/jobs",
                    get(sibling_ok),
                )
                .route(
                    "/api/v1/holdings/{holding_slug}/executive/{report_id}/generate",
                    post(sibling_ok),
                )
                .route(
                    "/api/v1/holdings/{holding_slug}/executive/{report_id}/revoke",
                    post(sibling_ok),
                )
                .route(
                    "/api/v1/holdings/{holding_slug}/executive/{report_id}/events",
                    get(sibling_ok),
                )
                .route(
                    "/api/v1/holdings/{holding_slug}/executive/ezze-demo",
                    post(sibling_ok),
                )
        }
        let _merged = read_router().merge(siblings());
        let _merged = siblings().merge(read_router());
    }

    #[test]
    fn two_companies_one_holding_register_on_read_router() {
        use erpx_collaboration_server::public::executive_report_http::executive_report_router;
        let make = |company: &str| ExecutiveReportHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company: company.into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(StubBackend),
        };
        assert!(executive_report_router(vec![make("company-1"), make("company-2")]).is_ok());
        assert!(executive_report_router(vec![make("company-1"), make("company-1")]).is_err());
    }

    #[tokio::test]
    async fn evidence_prefix_stays_404_on_mounted_read_router() {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, read_router()).await;
        });
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(
                b"GET /api/v1/holdings/acme/executive/evidence HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("HTTP/1.1 404"), "{text}");
    }
}

