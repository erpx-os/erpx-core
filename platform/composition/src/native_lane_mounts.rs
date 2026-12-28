//! Lead-owned mounts for the native migration lanes.
//!
//! Owners implement their lane routers in isolated modules; this module maps
//! every registered Holding to its own database pool and merges the routers
//! into the private API. No owner business logic lives here.

use crate::private_development_api::{DevelopmentApiConfiguration, local_web_bundle_serve};
use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use erpx_identity_access_server::public::{
    SystemAccountClock, effective_authority::HoldingWorkAuthorizer,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis, UserId,
};
use std::{
    collections::BTreeMap,
    sync::Arc,
};

/// Routine-template visibility scope operand: the canonical retained
/// visibility head (published, creator, or holding-owner assignment)
/// adapted to the detail statement's bind numbering ($1 id, $2 company,
/// $3 creator, $4 assignment). The trusted TRUE scope previously
/// mounted here let any same-company actor read unpublished templates.
struct RoutineTemplateVisibilityScope;

impl erpx_operations_server::public::native_routines_detail_read::TemplateScope
    for RoutineTemplateVisibilityScope
{
    fn fragment(
        &self,
        actor: &erpx_operations_server::public::native_routines_detail_read::TemplateActor,
    ) -> erpx_operations_server::public::native_routines_detail_read::TemplateScopeFragment {
        erpx_operations_server::public::native_routines_detail_read::TemplateScopeFragment {
            predicate: "(t.published=1 OR t.creator_user_id=$3 OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=$4 AND a.company_id=t.company_id AND a.revoked_at IS NULL AND a.role='holding_owner' AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))".to_owned(),
            binds: vec![actor.user_id.clone(), actor.assignment_id.clone()],
        }
    }
}

/// People-payroll roster engine adapted to the collaboration
/// [`RosterShiftRescheduler`] port: converts the calendar
/// actor/shift 1:1 into the engine mirrors and delegates to
/// `reschedule_roster_shift_on` on the caller's connection.
/// Business errors pass through.
struct PeoplePayrollRosterShiftRescheduler;

impl erpx_collaboration_server::public::calendar_http::RosterShiftRescheduler
    for PeoplePayrollRosterShiftRescheduler
{
    fn reschedule_roster_shift<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a erpx_collaboration_server::public::calendar_http::CalendarActor,
        shift: &'a erpx_collaboration_server::public::calendar_http::CalendarShiftReschedule,
        now: i64,
    ) -> erpx_collaboration_server::public::calendar_http::CalendarTaskPortFuture<
        'a,
        erpx_collaboration_server::public::calendar_post_http::CalendarCommandReceipt,
    > {
        Box::pin(async move {
            let engine_actor = erpx_people_payroll_server::public::calendar_shift_reschedule::RosterRescheduleActor {
                company_id: actor.company_id.clone(),
                user_id: actor.user_id.clone(),
                role: actor.role.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                beta: actor.beta,
                permissions: actor.permissions.clone(),
            };
            let input = erpx_people_payroll_server::public::calendar_shift_reschedule::RosterShiftRescheduleInput {
                id: shift.id.clone(),
                expected_version: shift.expected_version,
                date: shift.date.clone(),
                start_time: shift.start_time.clone(),
                end_time: shift.end_time.clone(),
                reason: shift.reason.clone(),
            };
            let receipt = erpx_people_payroll_server::public::calendar_shift_reschedule::reschedule_roster_shift_on(connection, &engine_actor, &input, now).await?;
            Ok(
                erpx_collaboration_server::public::calendar_post_http::CalendarCommandReceipt {
                    id: receipt.id,
                    version: receipt.version,
                    status: receipt.status,
                    warnings: receipt.warnings,
                },
            )
        })
    }
}

/// People-payroll run read adapted to the collaboration
/// `ClearancePayrollAccess` port: converts the calendar actor
/// 1:1 into `PayrollReadActor` (expiry threaded by the session
/// actor port, OC755 §4) and delegates to
/// `require_payroll_run_access_on` on the caller's connection.
/// Business errors pass through; a missing expiry fact or an
/// invalid typed id fails closed unavailable.
struct PeoplePayrollRunAccessChecker;

impl erpx_collaboration_server::public::calendar_http::ClearancePayrollAccess
    for PeoplePayrollRunAccessChecker
{
    fn require_payroll_run_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a erpx_collaboration_server::public::calendar_http::CalendarActor,
        run_id: &'a str,
        now: i64,
    ) -> erpx_collaboration_server::public::calendar_http::CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            fn unavailable() -> BusinessError {
                erpx_collaboration_server::public::calendar_http::command_unavailable()
            }
            let read_actor =
                erpx_people_payroll_server::public::payroll_summary::PayrollReadActor {
                    company_id: CompanyId::new(actor.company_id.clone())
                        .map_err(|_| unavailable())?,
                    branch_id: actor
                        .branch_id
                        .clone()
                        .map(RecordId::new)
                        .transpose()
                        .map_err(|_| unavailable())?,
                    department_id: actor
                        .department_id
                        .clone()
                        .map(RecordId::new)
                        .transpose()
                        .map_err(|_| unavailable())?,
                    permissions: actor.permissions.clone(),
                    expires_at: actor.expires_at.ok_or_else(unavailable)?,
                };
            erpx_people_payroll_server::public::payroll_run::require_payroll_run_access_on(
                connection,
                &read_actor,
                run_id,
                TimestampMillis::new(now),
            )
            .await
        })
    }
}

/// Finance journal read adapted to the collaboration
/// `ClearanceJournalAccess` port: converts the calendar actor
/// 1:1 into the typed `FinanceActor` and delegates to
/// `require_journal_exists_on` on the caller's connection, discarding
/// the witness-bound detail. Business errors pass through;
/// persistence and conversion failures fail closed unavailable.
///
/// B3 FLAG (OC755 §7): `require_journal_exists_on` is stricter than the
/// TS `journalDetail` — its ancestry fence 404s non-manual root
/// journals (e.g. payroll-posted/system). Completion is refused,
/// never wrongly admitted; a generic finance existence fn was not
/// sketched in OC755, so this binds `require_journal_exists_on` as-is.
struct FinanceJournalAccessChecker;

impl erpx_collaboration_server::public::calendar_http::ClearanceJournalAccess
    for FinanceJournalAccessChecker
{
    fn require_journal_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a erpx_collaboration_server::public::calendar_http::CalendarActor,
        journal_id: &'a str,
        _now: i64,
    ) -> erpx_collaboration_server::public::calendar_http::CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            fn unavailable() -> BusinessError {
                erpx_collaboration_server::public::calendar_http::command_unavailable()
            }
            let finance_actor = erpx_finance_server::public::FinanceActor {
                user_id: UserId::new(actor.user_id.clone()).map_err(|_| unavailable())?,
                holding_id: HoldingId::new(actor.holding_id.clone().ok_or_else(unavailable)?)
                    .map_err(|_| unavailable())?,
                company_id: CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?,
                assignment_id: AssignmentId::new(
                    actor.assignment_id.clone().ok_or_else(unavailable)?,
                )
                .map_err(|_| unavailable())?,
            };
            let id = RecordId::new(journal_id.to_owned()).map_err(|_| unavailable())?;
            let _detail = erpx_finance_server::public::journal_detail::require_journal_exists_on(
                connection,
                &finance_actor,
                &id,
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(business) => business,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
            Ok(())
        })
    }
}

/// Records linked-request + People spending-pool facts for the
/// finance invoice payment-flow facade, bound 1:1 on the caller's
/// connection (the two facts Finance cannot read itself).
struct CalendarInvoiceExternalFacts;

impl erpx_finance_server::public::invoice_payment_flow::InvoicePaymentExternalFactsPort
    for CalendarInvoiceExternalFacts
{
    fn invoice_request<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        source_id: Option<&'a str>,
        _now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::InvoiceRequestFact>,
        BusinessError,
    > {
        Box::pin(async move {
            let fact = erpx_records_server::public::flow_routing_request::read_definitions_request(
                connection,
                &actor.company_id,
                source_id,
            )
            .await?;
            Ok(fact.map(
                |fact| erpx_workflow_server::public::flow_resolution::InvoiceRequestFact {
                    requester_user_id: fact.requester_user_id,
                    created_by: fact.created_by,
                    approval_json: fact.approval_json,
                },
            ))
        })
    }

    fn invoice_spending_users<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            erpx_people_payroll_server::public::spending_users::spending_user_ids(
                connection,
                &actor.company_id,
                branch_id,
                department_id,
                role,
                now,
            )
            .await
        })
    }
}

/// Finance invoice flow read adapted to the collaboration
/// `ClearanceInvoiceAccess` port: converts the calendar actor
/// 1:1 into `FlowResolutionActor` and delegates to
/// `resolve_invoice_payment_flow` (which binds
/// `PgFinanceInvoiceFlowGuard` itself), discarding the outcome —
/// clearance needs existence/visibility, not treasury `can_act`
/// (blocker B4). Business errors pass through (404
/// `FLOW_NOT_FOUND`, 503 fence); persistence fails closed.
struct FinanceInvoiceAccessChecker;

impl erpx_collaboration_server::public::calendar_http::ClearanceInvoiceAccess
    for FinanceInvoiceAccessChecker
{
    fn require_invoice_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a erpx_collaboration_server::public::calendar_http::CalendarActor,
        invoice_id: &'a str,
        now: i64,
    ) -> erpx_collaboration_server::public::calendar_http::CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            fn unavailable() -> BusinessError {
                erpx_collaboration_server::public::calendar_http::command_unavailable()
            }
            let flow_actor = erpx_workflow_server::public::flow_resolution::FlowResolutionActor {
                user_id: actor.user_id.clone(),
                company_id: actor.company_id.clone(),
                assignment_id: actor.assignment_id.clone().ok_or_else(unavailable)?,
                role: actor.role.clone().ok_or_else(unavailable)?,
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                has_inventory_read: actor.has_permission("inventory.read"),
                has_commerce_read: actor.has_permission("commerce.read"),
                has_leave_evidence_read: actor.has_permission("leave.evidence.read"),
                has_authority_context: actor.authority,
                session_id: actor.session_id.clone(),
                authority_revision: actor.revision,
                assignment_version: actor.assignment_version,
                role_revision: actor.role_revision,
                identity_version: actor.identity_version,
                emergency_until: actor.emergency_until,
                hr_appointment_version: actor.hr_appointment_version,
                permissions: Some(actor.permissions.clone()),
                display_name: actor.snapshot_name.clone(),
            };
            let _outcome =
                erpx_finance_server::public::invoice_payment_flow::resolve_invoice_payment_flow(
                    connection,
                    &flow_actor,
                    invoice_id,
                    TimestampMillis::new(now),
                    &CalendarInvoiceExternalFacts,
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(business) => business,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            Ok(())
        })
    }
}

fn operations_read_exec_router(
    targets: Vec<(
        erpx_operations_server::public::native_operations_read_exec::OperationsReadExecTarget,
        DatabasePool,
    )>,
) -> Result<Router, &'static str> {
    erpx_operations_server::public::native_operations_read_exec::router_for_holdings(targets)
        .map_err(|_| "PRIVATE_API_OPERATIONS_READ_EXECUTE_INVALID")
}

pub struct LearnerPageTarget {
    pub host: String,
    pub holding_slug: String,
    pub authority:
        Arc<dyn erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority>,
}

struct LearnerPageState {
    targets: BTreeMap<
        (String, String),
        Arc<dyn erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority>,
    >,
    dir: std::path::PathBuf,
}

fn learner_page_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn learner_page_valid_id(id: &str) -> bool {
    id.trim() == id
        && !id.is_empty()
        && id.chars().count() <= 200
        && !id.chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '/' || ch == '?' || ch == '#')
}

fn learner_page_not_found() -> Response {
    let mut response = (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})),
    )
        .into_response();
    learner_page_headers(&mut response);
    response
}

fn learner_page_authority(
    state: &LearnerPageState,
    headers: &HeaderMap,
    slug: &str,
) -> Option<(
    String,
    Arc<dyn erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority>,
)> {
    let mut hosts = headers.get_all(header::HOST).iter();
    let host = hosts.next()?;
    if hosts.next().is_some() {
        return None;
    }
    let presented = host.to_str().ok()?;
    let authority = state.targets.get(&(presented.to_owned(), slug.to_owned()))?;
    Some((presented.to_owned(), authority.clone()))
}

fn learner_page_headers(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
}

fn learner_page_error(error: BusinessError) -> Response {
    let mut response = push_get_error_response(error);
    learner_page_headers(&mut response);
    response
}

async fn learner_page_authorized(
    authority: &Arc<
        dyn erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority,
    >,
    host: String,
    slug: &str,
    headers: HeaderMap,
) -> Result<(), Response> {
    let actor = authority
        .authorize(
            &erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthorityRequest {
                host,
                holding_slug: slug.to_owned(),
                headers,
            },
        )
        .await
        .map_err(learner_page_error)?;
    lws::require_company_hr(&actor).map_err(learner_page_error)
}

async fn learning_learner_list(
    State(state): State<Arc<LearnerPageState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some((host, authority)) = learner_page_authority(&state, &headers, &slug) else {
        return learner_page_not_found();
    };
    match learner_page_authorized(&authority, host, &slug, headers).await {
        Ok(()) => local_web_bundle_serve(&state.dir, "").await,
        Err(response) => response,
    }
}

async fn learning_learner_detail(
    State(state): State<Arc<LearnerPageState>>,
    Path((slug, person_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some((host, authority)) = learner_page_authority(&state, &headers, &slug) else {
        return learner_page_not_found();
    };
    if !learner_page_valid_id(&person_id) {
        return learner_page_not_found();
    }
    match learner_page_authorized(&authority, host, &slug, headers).await {
        Ok(()) => local_web_bundle_serve(&state.dir, "").await,
        Err(response) => response,
    }
}

fn learning_learner_pages_router(
    targets: Vec<LearnerPageTarget>,
    dir: std::path::PathBuf,
) -> Result<Router, &'static str> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !learner_page_valid_slug(&target.holding_slug)
            || configured
                .insert((target.host, target.holding_slug), target.authority)
                .is_some()
        {
            return Err("PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID");
        }
    }
    if configured.is_empty() {
        return Err("PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID");
    }
    Ok(Router::new()
        .route(
            "/holdings/{holding_slug}/knowledge/learning/settings/learners",
            get(learning_learner_list),
        )
        .route(
            "/holdings/{holding_slug}/knowledge/learning/settings",
            get(learning_learner_list),
        )
        .route(
            "/holdings/{holding_slug}/knowledge/learning/settings/learners/{person_id}",
            get(learning_learner_detail),
        )
        .with_state(Arc::new(LearnerPageState {
            targets: configured,
            dir,
        })))
}

struct PeopleListBackend {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    clock: Arc<dyn Clock + Send + Sync>,
}

#[derive(Clone, Copy)]
struct PeopleListSources;

impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for PeopleListSources
{
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut sqlx::PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

fn people_list_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PEOPLE_PAYROLL_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn people_list_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_PEOPLE_LIST_READ_UNAVAILABLE",
        "The native People Payroll people-list service is unavailable.",
    )
}

fn people_list_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => people_list_unavailable(),
    }
}

pub struct PosInitialStockDetailAuthority {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
}

impl PosInitialStockDetailAuthority {
    pub fn new(
        policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding_id: HoldingId,
    ) -> Self {
        Self {
            policy,
            authorizer,
            holding_id,
        }
    }
}

#[derive(Clone, Copy)]
struct PosInitialStockDetailSources;

impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for PosInitialStockDetailSources
{
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut sqlx::PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

fn pos_initial_stock_detail_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_INITIAL_STOCK_DETAIL_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn pos_initial_stock_detail_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_INITIAL_STOCK_DETAIL_UNAVAILABLE",
        "The native POS Initial Physical Stock reader is unavailable.",
    )
}

fn pos_initial_stock_detail_business(
    error: PgTransactionError<BusinessError>,
) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => pos_initial_stock_detail_unavailable(),
    }
}

impl erpx_inventory_server::public::native_r3_initial_stock_detail::InitialStockDetailAuthority
    for PosInitialStockDetailAuthority
{
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> erpx_inventory_server::public::native_r3_initial_stock_detail::DetailAuthorityFuture<'a>
    {
        Box::pin(async move {
            use crate::http_scope::BusinessScopeSlugs;
            let inbound =
                erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
                    &self.policy,
                    headers,
                )?;
            if !matches!(
                inbound.audience(),
                erpx_identity_access_server::public::RequestAudience::Holding { .. }
            ) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            if erpx_identity_access_server::public::account_inbound_http::unique_request_header(
                headers, "origin",
            )?
            .is_some_and(|value| value != inbound.expected_origin())
            {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
            let (branch, department) =
                crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders
                    .slugs(headers)?;
            let captured =
                erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation::capture(
                    headers,
                    branch,
                    department,
                );
            let holding_id = self.holding_id.clone();
            let actor = self
                .authorizer
                .execute_with_sources_deferred(
                    host,
                    inbound.into_proof(),
                    move || captured.resolve_rendered_read(),
                    erpx_identity_access_server::public::effective_authority::WorkAuthorizationRequest {
                        permission: erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::Exact(
                            "inventory.read".into(),
                        ),
                        module: Some("inventory".into()),
                        destination: "pos/initial-physical-stock".into(),
                        api: true,
                    },
                    PosInitialStockDetailSources,
                    move |_connection, current| {
                        let holding_id = holding_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding_id {
                                return Err(pos_initial_stock_detail_scope().into());
                            }
                            let selection = current.selection();
                            let workspace = selection.workspace();
                            let assignment = selection.assignment();
                            let actor =
                                erpx_inventory_server::public::native_command::ActorScope::from_session(
                                    current.user_id().as_str().to_owned(),
                                    workspace.company_id.as_str().to_owned(),
                                    workspace
                                        .branch_id
                                        .as_ref()
                                        .map(|value| value.as_str().to_owned()),
                                    assignment.id.as_str().to_owned(),
                                    selection.revision(),
                                    assignment.version,
                                    current.command_iam_metadata().permissions.clone(),
                                    current.modules().to_vec(),
                                )?;
                            Ok(actor)
                        })
                    },
                )
                .await
                .map_err(pos_initial_stock_detail_business)?;
            Ok(actor)
        })
    }
}

struct PeopleListPurchase {
    holding: HoldingId,
    company: CompanyId,
    mode: erpx_commercial_server::public::purchases::PackageEnforcementMode,
    now: TimestampMillis,
}

impl erpx_people_payroll_server::public::native_people_list::PgPeopleListPurchase
    for PeopleListPurchase
{
    fn inspect<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        _scope: &'a erpx_people_payroll_server::public::native_people_list::PeopleListScope,
    ) -> erpx_people_payroll_server::public::native_people_list::ListFuture<'a, ()> {
        Box::pin(async move {
            if self.mode
                != erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled
            {
                let catalogue =
                    erpx_commercial_server::public::purchases::current_package_catalogue()
                        .map_err(|_| people_list_unavailable())?;
                erpx_commercial_server::public::purchases::PgCompanyPurchaseReader::new(
                    self.holding.clone(),
                    self.company.clone(),
                    connection,
                    &catalogue,
                )
                .inspect(
                    &erpx_commercial_server::public::purchases::PurchaseRequest {
                        capabilities: vec!["people.directory".into()],
                        purpose: erpx_commercial_server::public::purchases::CapabilityPurpose::History,
                        mode: self.mode,
                    },
                    self.now,
                )
                .await
                .map_err(people_list_business)?
                .require_allowed()?;
            }
            Ok(())
        })
    }
}

impl erpx_people_payroll_server::public::native_people_list::PeopleListHttpBackend
    for PeopleListBackend
{
    fn list<'a>(
        &'a self,
        request: erpx_people_payroll_server::public::native_people_list::PeopleListHttpRequest<'a>,
    ) -> erpx_people_payroll_server::public::native_people_list::ListFuture<
        'a,
        Vec<erpx_people_payroll_server::public::native_people_list::PersonListRow>,
    > {
        Box::pin(async move {
            use crate::http_scope::BusinessScopeSlugs;
            let inbound =
                erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
                    &self.policy,
                    request.headers,
                )?;
            if !matches!(
                inbound.audience(),
                erpx_identity_access_server::public::RequestAudience::Holding { .. }
            ) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) =
                crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders
                    .slugs(request.headers)?;
            let captured =
                erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation::capture(
                    request.headers,
                    branch,
                    department,
                );
            let mode = crate::records::package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?;
            let holding_id = self.holding_id.clone();
            let clock = self.clock.clone();
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let claimed_company = request.company.to_owned();
            let level = request.level.map(str::to_owned);
            let filter_department = request.filter_department.map(str::to_owned);
            let rows = self
                .authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || captured.resolve_rendered_read(),
                    erpx_identity_access_server::public::effective_authority::WorkAuthorizationRequest {
                        permission: erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::Exact(
                            "people.manage".into(),
                        ),
                        module: Some("people_payroll".into()),
                        destination: "people/people-list".into(),
                        api: true,
                    },
                    PeopleListSources,
                    move |connection, current| {
                        let holding_id = holding_id.clone();
                        let clock = clock.clone();
                        let host = host.clone();
                        let holding_slug = holding_slug.clone();
                        let claimed_company = claimed_company.clone();
                        let level = level.clone();
                        let filter_department = filter_department.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding_id {
                                return Err(people_list_scope().into());
                            }
                            current.require_permission("people.manage")?;
                            let selection = current.selection();
                            let workspace = selection.workspace();
                            if workspace.company_id.as_str() != claimed_company {
                                return Err(people_list_scope().into());
                            }
                            let company = workspace.company_id.clone();
                            let context = erpx_people_payroll_server::public::native_people_list::PeopleListScope {
                                host,
                                holding_slug,
                                company_id: company.as_str().to_owned(),
                                assignment_id: selection.assignment().id.as_str().to_owned(),
                                revision: selection.revision(),
                                assignment_version: selection.assignment().version,
                                branch_slug: workspace.branch_slug.clone(),
                                department_slug: workspace.department_slug.clone(),
                            };
                            let mut query = erpx_people_payroll_server::public::native_people_list::ListPeopleQuery::new(
                                company.as_str(),
                                workspace.branch_slug.as_deref(),
                                workspace.department_slug.as_deref(),
                                level.as_deref(),
                                filter_department.as_deref(),
                            );
                            query.scope = Some(context.clone());
                            let purchase = PeopleListPurchase {
                                holding: holding_id.clone(),
                                company: company.clone(),
                                mode,
                                now: clock.now(),
                            };
                            let rows =
                                erpx_people_payroll_server::public::native_people_list::read_authorized_on_connection(
                                    connection,
                                    &context,
                                    &query,
                                    &purchase,
                                )
                                .await?;
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(people_list_business)?;
            Ok(rows)
        })
    }
}

struct LearningWorkerStartupBackend {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    company: CompanyId,
    module: Option<String>,
}

#[derive(Clone, Copy)]
struct LearningWorkerStartupSources;

impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for LearningWorkerStartupSources
{
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut sqlx::PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

fn learning_worker_startup_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LEARNING_WORKER_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn learning_worker_startup_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_UNAVAILABLE",
        "The native People Payroll Learning worker-startup service is unavailable.",
    )
}

fn learning_worker_startup_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => learning_worker_startup_unavailable(),
    }
}

impl erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority
    for LearningWorkerStartupBackend
{
    fn authorize<'a>(
        &'a self,
        request: &'a erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthorityRequest,
    ) -> erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
        'a,
        erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor,
    > {
        Box::pin(async move {
            use crate::http_scope::BusinessScopeSlugs;
            let inbound =
                erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
                    &self.policy,
                    &request.headers,
                )?;
            if !matches!(
                inbound.audience(),
                erpx_identity_access_server::public::RequestAudience::Holding { .. }
            ) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) =
                crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders
                    .slugs(&request.headers)?;
            let captured =
                erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation::capture(
                    &request.headers,
                    branch,
                    department,
                );
            let holding_id = self.holding_id.clone();
            let company = self.company.clone();
            let module = self.module.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    &request.host,
                    inbound.into_proof(),
                    move || captured.resolve_rendered_read(),
                    erpx_identity_access_server::public::effective_authority::WorkAuthorizationRequest {
                        permission: erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::SelectedAssignment,
                        module,
                        destination: "people/learning-worker-startup".into(),
                        api: true,
                    },
                    LearningWorkerStartupSources,
                    move |_connection, current| {
                        let holding_id = holding_id.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding_id {
                                return Err(learning_worker_startup_scope().into());
                            }
                            let selected = current.selection();
                            let workspace = selected.workspace();
                            if workspace.company_id != company {
                                return Err(learning_worker_startup_scope().into());
                            }
                            let assignment = selected.assignment();
                            let iam =
                                erpx_identity_access_server::public::command_metadata::project_command_iam(
                                    &current,
                                )
                                .map_err(PgTransactionError::Business)?;
                            let iam = serde_json::to_value(iam).map_err(|_| {
                                PgTransactionError::Business(
                                    learning_worker_startup_unavailable(),
                                )
                            })?;
                            Ok(erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor {
                                company_id: workspace.company_id.as_str().to_owned(),
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                permissions: current.command_iam_metadata().permissions.clone(),
                                role: assignment.role.clone(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                authority: Some(
                                    erpx_people_payroll_server::public::native_r3_learning_worker_startup::SealedWorkAuthority {
                                        session_id: current.session_id().as_str().to_owned(),
                                        revision: selected.revision(),
                                        assignment_version: assignment.version,
                                    },
                                ),
                                iam,
                                assignment_scope_kind: assignment.scope_kind.as_str().to_owned(),
                                assignment_scope_node_id: assignment
                                    .scope_node_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                            })
                        })
                    },
                )
                .await
                .map_err(learning_worker_startup_business)
        })
    }
}

use erpx_people_payroll_server::public::native_r3_learning_worker_startup as lws;

fn lws_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

fn lws_text_of(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    use sqlx::Row;
    row.try_get::<Option<String>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i64>, _>(column)
                .ok()
                .flatten()
                .map(|value| value.to_string())
        })
}

fn lws_bool_of(row: &sqlx::postgres::PgRow, column: &str) -> bool {
    use sqlx::Row;
    row.try_get::<Option<bool>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i64>, _>(column)
                .ok()
                .flatten()
                .map(|number| number != 0)
        })
        .or_else(|| {
            row.try_get::<Option<String>, _>(column)
                .ok()
                .flatten()
                .map(|text| text == "1" || text.eq_ignore_ascii_case("true"))
        })
        .unwrap_or(false)
}

fn lws_row_to_value(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    use sqlx::{Column, Row};
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = row
            .try_get::<Option<String>, _>(name)
            .ok()
            .flatten()
            .map(serde_json::Value::String)
            .or_else(|| {
                row.try_get::<Option<i64>, _>(name)
                    .ok()
                    .flatten()
                    .map(|number| serde_json::json!(number))
            })
            .or_else(|| {
                row.try_get::<Option<bool>, _>(name)
                    .ok()
                    .flatten()
                    .map(serde_json::Value::Bool)
            })
            .or_else(|| row.try_get::<serde_json::Value, _>(name).ok())
            .unwrap_or(serde_json::Value::Null);
        map.insert(name.to_owned(), value);
    }
    serde_json::Value::Object(map)
}

fn lws_text_at(binds: &[serde_json::Value], index: usize) -> Option<String> {
    match binds.get(index) {
        Some(serde_json::Value::String(value)) => Some(value.clone()),
        Some(serde_json::Value::Number(number)) => number.as_i64().map(|v| v.to_string()),
        _ => None,
    }
}

async fn lws_org_source_on(
    connection: &mut sqlx::PgConnection,
    company_id: &str,
) -> Result<(Vec<lws::WsNode>, Vec<serde_json::Value>, Vec<lws::WsPosition>, String), BusinessError>
{
    let nodes = sqlx::query(lws::SQL_WORKER_STARTUP_ORG_NODES)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| lws::unavailable())?
        .iter()
        .map(|row| lws::WsNode {
            id: lws_text_of(row, "id").unwrap_or_default(),
            kind: lws_text_of(row, "kind").unwrap_or_default(),
            display_name: lws_text_of(row, "display_name").unwrap_or_default(),
            branch_id: lws_text_of(row, "branch_id"),
        })
        .collect();
    let positions = sqlx::query(lws::SQL_WORKER_STARTUP_ORG_POSITIONS)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| lws::unavailable())?
        .iter()
        .map(|row| lws::WsPosition {
            id: lws_text_of(row, "id").unwrap_or_default(),
            title: lws_text_of(row, "title").unwrap_or_default(),
            branch_id: lws_text_of(row, "branch_id"),
            department_id: lws_text_of(row, "department_id"),
            level_id: lws_text_of(row, "level_id"),
            is_ceo: lws_bool_of(row, "is_ceo"),
        })
        .collect();
    let levels = sqlx::query(lws::SQL_WORKER_STARTUP_ORG_LEVELS)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| lws::unavailable())?
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": lws_text_of(row, "id").unwrap_or_default(),
                "name": lws_text_of(row, "name").unwrap_or_default()
            })
        })
        .collect();
    let mut image_query = sqlx::query_scalar::<_, String>(lws::SQL_WORKER_STARTUP_ORG_IMAGE);
    for _ in 0..4 {
        image_query = image_query.bind(company_id);
    }
    let image = image_query
        .fetch_optional(&mut *connection)
        .await
        .map(|row| row.unwrap_or_default())
        .map_err(|_| lws::unavailable())?;
    Ok((nodes, levels, positions, image))
}

fn lws_account_with_updated_at(
    mut account: serde_json::Value,
    updated_at: Option<i64>,
) -> Result<serde_json::Value, BusinessError> {
    let Some(updated_at) = updated_at else {
        return Err(lws::unavailable());
    };
    let Some(object) = account.as_object_mut() else {
        return Err(lws::unavailable());
    };
    object.insert("updatedAt".to_owned(), serde_json::json!(updated_at));
    Ok(account)
}

fn lws_updated_at(row: &sqlx::postgres::PgRow) -> Option<i64> {
    use sqlx::Row;
    row.try_get::<Option<i64>, _>("updatedAt")
        .ok()
        .flatten()
        .or_else(|| lws_text_of(row, "updatedAt").and_then(|text| text.parse().ok()))
}

async fn lws_control_account_on(
    control_pool: &DatabasePool,
    account_id: &str,
) -> Result<Option<serde_json::Value>, BusinessError> {
    let account_id = account_id.to_owned();
    PgUnitOfWork::new(control_pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let account_id = account_id.clone();
            Box::pin(async move {
                let row = sqlx::query(lws::SQL_WORKER_STARTUP_CONTROL_ACCOUNT)
                    .bind(account_id.as_str())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| PgTransactionError::Business(lws::unavailable()))?;
                let updated_at = row.as_ref().and_then(|row| lws_updated_at(row));
                row.as_ref()
                    .map(lws_row_to_value)
                    .map(|account| lws_account_with_updated_at(account, updated_at))
                    .transpose()
                    .map_err(PgTransactionError::Business)
            })
        })
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => lws::unavailable(),
        })
}

async fn lws_subject_on(
    connection: &mut sqlx::PgConnection,
    control_pool: &DatabasePool,
    company_id: &str,
    account_id: &str,
    retained_selection: bool,
) -> Result<Option<lws::WsAccount>, BusinessError> {
    let members: Vec<serde_json::Value> = sqlx::query(lws::SQL_WORKER_STARTUP_SUBJECT_MEMBERS)
        .bind(company_id)
        .bind(account_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| lws::unavailable())?
        .iter()
        .map(lws_row_to_value)
        .collect();
    if members.is_empty() && !retained_selection {
        return Ok(None);
    }
    let Some(account) = lws_control_account_on(control_pool, account_id).await? else {
        return Ok(None);
    };
    let field = |key: &str| {
        account
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let (id, name, email) = (field("id"), field("name"), field("email"));
    if members.is_empty() {
        let assignments: Vec<serde_json::Value> =
            sqlx::query(lws::SQL_WORKER_STARTUP_SUBJECT_RETAINED)
                .bind(company_id)
                .bind(account_id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| lws::unavailable())?
                .iter()
                .map(lws_row_to_value)
                .collect();
        let image = serde_json::json!({"account": account, "assignments": assignments}).to_string();
        return Ok(Some(lws::WsAccount {
            id,
            name,
            email,
            active: false,
            image,
            person_ids: Vec::new(),
        }));
    }
    let linkage: Vec<serde_json::Value> = sqlx::query(lws::SQL_WORKER_STARTUP_SUBJECT_LINKAGE)
        .bind(company_id)
        .bind(account_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| lws::unavailable())?
        .iter()
        .map(lws_row_to_value)
        .collect();
    let person_ids = linkage
        .iter()
        .filter_map(|row| row.get("person_id").and_then(serde_json::Value::as_str))
        .map(ToOwned::to_owned)
        .collect();
    let image = serde_json::json!({"account": account, "members": members, "linkage": linkage}).to_string();
    Ok(Some(lws::WsAccount {
        id,
        name,
        email,
        active: true,
        image,
        person_ids,
    }))
}

fn lws_identity(holding_id: &str, actor: &lws::LearningWorkerStartupActor) -> lws::WsUnitIdentity {
    lws::WsUnitIdentity {
        holding_id: holding_id.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: if actor.role.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::json!(actor.role)
        },
        authority: match &actor.authority {
            Some(authority) => serde_json::json!({
                "sessionId": authority.session_id,
                "revision": authority.revision,
                "assignmentVersion": authority.assignment_version,
            }),
            None => serde_json::Value::Null,
        },
        iam: if actor.iam.is_object() {
            actor.iam.clone()
        } else {
            serde_json::json!({"permissions": actor.permissions})
        },
        assignment_scope_kind: actor.assignment_scope_kind.clone(),
        assignment_scope_node_id: actor.assignment_scope_node_id.clone(),
    }
}

struct LearningWorkerStartupTxBackend<'c> {
    conn: Arc<tokio::sync::Mutex<&'c mut sqlx::PgConnection>>,
    control_pool: DatabasePool,
    catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
    holding_id: String,
    pool_backend: Arc<lws::PgWsPoolBackend>,
}

impl lws::WsBackend for LearningWorkerStartupTxBackend<'_> {
    fn access<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        consumer: lws::WsConsumer,
        purpose: lws::WsPurpose,
    ) -> lws::LearningWorkerStartupFuture<'a, lws::WsAccess> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let catalogue = self.catalogue.clone();
        let company_id = actor.company_id.clone();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            sqlx::query(lws::SQL_WORKER_STARTUP_PURCHASE_LOCKS)
                .execute(&mut **connection)
                .await
                .map_err(|_| lws::unavailable())?;
            lws::require_releases_on(&mut **connection, &company_id, consumer).await?;
            lws::PgWsBackend
                .access_on(
                    &mut **connection,
                    &catalogue,
                    &company_id,
                    consumer,
                    purpose,
                    TimestampMillis::new(lws_now_ms()),
                )
                .await
        })
    }

    fn state<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        consumer: lws::WsConsumer,
        selection: &'a lws::LearningWorkerStartupSelection,
    ) -> lws::LearningWorkerStartupFuture<'a, lws::WsState> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let control_pool = self.control_pool.clone();
        let actor = actor.clone();
        let selection = selection.clone();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::require_releases_on(&mut **connection, &actor.company_id, consumer).await?;
            let (account_id, retained) = lws::PgWsBackend
                .resolve_account_id_on(&mut **connection, &actor.company_id, consumer, &selection)
                .await?;
            let account = match &account_id {
                Some(id) => {
                    lws_subject_on(
                        &mut **connection,
                        &control_pool,
                        &actor.company_id,
                        id,
                        retained,
                    )
                    .await?
                }
                None => None,
            };
            let holding = lws::PgWsBackend
                .state_reads_on(
                    &mut **connection,
                    &actor.company_id,
                    consumer,
                    account.as_ref(),
                    selection.person_id.as_deref(),
                    retained,
                )
                .await?;
            let (nodes, levels, positions, org_image) =
                lws_org_source_on(&mut **connection, &actor.company_id).await?;
            Ok(lws::WsState {
                retained_selection: retained,
                account,
                person: holding.person,
                people: holding.people,
                engagement: holding.engagement,
                engagements: holding.engagements,
                org_image,
                nodes,
                levels,
                positions,
                managers: holding.managers,
                source: holding.source,
                starter_count: holding.starter_count,
                placements: holding.placements,
                marked: holding.marked,
            })
        })
    }

    fn active_staff<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        account_id: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, Option<String>> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let company_id = actor.company_id.clone();
        let account_id = account_id.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::PgWsBackend
                .active_staff_person_on(&mut **connection, &company_id, &account_id)
                .await
        })
    }

    fn accounts<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        query: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, Vec<serde_json::Value>> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let control_pool = self.control_pool.clone();
        let company_id = actor.company_id.clone();
        let query = query.to_owned();
        Box::pin(async move {
            let subjects = {
                let mut connection = conn.lock().await;
                lws::PgWsBackend
                    .owner_source_locks_on(&mut **connection, false)
                    .await?;
                sqlx::query_scalar::<_, String>(lws::SQL_WORKER_STARTUP_SUBJECTS)
                    .bind(company_id.as_str())
                    .fetch_all(&mut **connection)
                    .await
                    .map_err(|_| lws::unavailable())?
            };
            if subjects.is_empty() {
                return Ok(Vec::new());
            }
            let joined = subjects.join(",");
            PgUnitOfWork::new(control_pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let joined = joined.clone();
                    let query = query.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(lws::SQL_WORKER_STARTUP_CONTROL_OPTIONS)
                            .bind(joined.as_str())
                            .bind(query.as_str())
                            .bind(query.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::Business(lws::unavailable()))?;
                        Ok(rows.iter().map(lws_row_to_value).collect())
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => lws::unavailable(),
                })
        })
    }

    fn receipt<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        key: &'a str,
        operation: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, Option<serde_json::Value>> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let actor = actor.clone();
        let key = key.to_owned();
        let operation = operation.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::PgWsBackend
                .receipt_on(&mut **connection, &actor, &key, &operation)
                .await
        })
    }

    fn source_witness<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        consumer: lws::WsConsumer,
        person_id: &'a str,
        key: &'a str,
        account_id: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, bool> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let company_id = actor.company_id.clone();
        let person_id = person_id.to_owned();
        let key = key.to_owned();
        let account_id = account_id.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::require_releases_on(&mut **connection, &company_id, consumer).await?;
            lws::PgWsBackend
                .source_witness_on(
                    &mut **connection,
                    consumer,
                    &company_id,
                    &person_id,
                    &key,
                    &account_id,
                )
                .await
        })
    }

    fn placement_witness<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        consumer: lws::WsConsumer,
        result_id: &'a str,
        key: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, bool> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let company_id = actor.company_id.clone();
        let result_id = result_id.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::require_releases_on(&mut **connection, &company_id, consumer).await?;
            lws::PgWsBackend
                .placement_witness_on(&mut **connection, consumer, &company_id, &result_id, &key)
                .await
        })
    }

    fn replay<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a serde_json::Value,
    ) -> lws::LearningWorkerStartupFuture<'a, Option<serde_json::Value>> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let pool_backend = self.pool_backend.clone();
        let actor = actor.clone();
        let key = key.to_owned();
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        let input = input.clone();
        Box::pin(async move {
            lws::WsBackend::replay(
                &*pool_backend,
                &actor,
                &key,
                &operation,
                &record_id,
                &input,
            )
            .await
        })
    }

    fn directory<'a>(
        &'a self,
        request: &'a lws::WsDirectoryRequest<'a>,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, request.actor) {
            return Box::pin(async move { Err(error) });
        }
        let actor = request.actor;
        let consumer = request.consumer;
        let key = request.key;
        let operation = request.operation;
        let input = request.input;
        let proof = request.proof;
        let person_id = request.person_id;
        let identity = lws_identity(&self.holding_id, actor);
        let mut registry = lws::WsUnitRegistry::new();
        if let Err(error) = registry.register(identity.clone(), consumer) {
            return Box::pin(async move { Err(error) });
        }
        let binding = lws::WsNativeBinding {
            key: key.to_owned(),
            operation: operation.to_owned(),
            input: input.clone(),
            marker: lws::ws_policy(consumer).startup_marker.to_owned(),
            proof: proof.clone(),
        };
        if let Err(error) = registry.set_binding(&identity, binding) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let actor = actor.clone();
        let key = key.to_owned();
        let input = input.clone();
        let person_id = person_id.map(ToOwned::to_owned);
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::require_pool_hr(&identity.holding_id, &actor)?;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, true)
                .await?;
            lws::require_releases_on(&mut **connection, &actor.company_id, consumer).await?;
            lws::save_directory_person_on(
                &mut **connection,
                &identity,
                &registry,
                person_id.as_deref(),
                &input,
                &key,
            )
            .await
        })
    }

    fn directory_person<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let company_id = actor.company_id.clone();
        let person_id = person_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::PgWsBackend
                .directory_person_on(
                    &mut **connection,
                    &company_id,
                    &person_id,
                    Some(&engagement_id),
                    None,
                    None,
                )
                .await
        })
    }

    fn preview<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        input: &'a serde_json::Value,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let identity = lws_identity(&self.holding_id, actor);
        let conn = self.conn.clone();
        let input = input.clone();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::preview_lifecycle_on(&mut **connection, &identity, &input).await
        })
    }

    fn submit<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        consumer: lws::WsConsumer,
        key: &'a str,
        proof: &'a serde_json::Value,
        input: &'a serde_json::Value,
        token: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let identity = lws_identity(&self.holding_id, actor);
        let mut registry = lws::WsUnitRegistry::new();
        if let Err(error) = registry.register(identity.clone(), consumer) {
            return Box::pin(async move { Err(error) });
        }
        let binding = lws::WsNativeBinding {
            key: key.to_owned(),
            operation: lws::OP_LIFECYCLE_SUBMIT.to_owned(),
            input: input.clone(),
            marker: lws::ws_policy(consumer).placement_marker.to_owned(),
            proof: proof.clone(),
        };
        if let Err(error) = registry.set_binding(&identity, binding) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let actor = actor.clone();
        let key = key.to_owned();
        let input = input.clone();
        let token = token.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::require_pool_hr(&identity.holding_id, &actor)?;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, true)
                .await?;
            lws::require_releases_on(&mut **connection, &actor.company_id, consumer).await?;
            lws::save_lifecycle_on(
                &mut **connection,
                &identity,
                &registry,
                &input,
                &key,
                &token,
            )
            .await
        })
    }

    fn cancel<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let identity = lws_identity(&self.holding_id, actor);
        let registry = lws::WsUnitRegistry::new();
        let conn = self.conn.clone();
        let actor = actor.clone();
        let case_id = case_id.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::require_pool_hr(&identity.holding_id, &actor)?;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, true)
                .await?;
            lws::cancel_lifecycle_on(
                &mut **connection,
                &identity,
                &registry,
                &case_id,
                expected_version,
                &key,
            )
            .await
        })
    }

    fn person_image<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        person_id: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, String> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let company_id = actor.company_id.clone();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::PgWsBackend
                .person_image_on(&mut **connection, &company_id, &person_id)
                .await
        })
    }

    fn evidence<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        record_id: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, String> {
        if let Err(error) = lws::require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let conn = self.conn.clone();
        let company_id = actor.company_id.clone();
        let record_id = record_id.to_owned();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            lws::PgWsBackend
                .owner_source_locks_on(&mut **connection, false)
                .await?;
            lws::PgWsBackend
                .evidence_on(&mut **connection, &company_id, &record_id)
                .await
        })
    }
}

struct LearningWorkerStartupTxWrites<'c> {
    conn: Arc<tokio::sync::Mutex<&'c mut sqlx::PgConnection>>,
}

impl lws::LearningWorkerStartupStorePort for LearningWorkerStartupTxWrites<'_> {
    fn execute<'a>(
        &'a self,
        statement: &'a str,
        binds: &'a [serde_json::Value],
    ) -> lws::LearningWorkerStartupFuture<'a, u64> {
        let conn = self.conn.clone();
        let statement = statement.to_owned();
        let binds = binds.to_vec();
        Box::pin(async move {
            let mut connection = conn.lock().await;
            let need = |index: usize| {
                lws_text_at(&binds, index).ok_or_else(|| {
                    lws::invalid("VALIDATION_FAILED", "Invalid worker-startup bind.")
                })
            };
            if statement == lws::SQL_WORKER_STARTER_INSERT {
                if binds.len() != 9 {
                    return Err(lws::invalid(
                        "VALIDATION_FAILED",
                        "Unknown worker-startup statement.",
                    ));
                }
                return lws::PgWsBackend
                    .starter_insert_on(
                        &mut **connection,
                        lws::WsConsumer::Learn,
                        &need(0)?,
                        &need(1)?,
                        &need(2)?,
                        &need(3)?,
                        &need(4)?,
                        &need(5)?,
                        &need(7)?,
                    )
                    .await;
            }
            if statement == lws::SQL_WORKER_PLACEMENT_INSERT {
                if binds.len() != 9 {
                    return Err(lws::invalid(
                        "VALIDATION_FAILED",
                        "Unknown worker-startup statement.",
                    ));
                }
                return lws::PgWsBackend
                    .placement_insert_on(
                        &mut **connection,
                        lws::WsConsumer::Learn,
                        &need(0)?,
                        &need(1)?,
                        &need(2)?,
                        &need(3)?,
                        &need(4)?,
                        &need(5)?,
                        &need(6)?,
                    )
                    .await;
            }
            if statement == lws::SQL_WORKER_STARTUP_SCHEMA && binds.len() == 2 {
                return lws::PgWsBackend
                    .schema_on(&mut **connection, lws::WsConsumer::Learn)
                    .await
                    .map(u64::from);
            }
            Err(lws::invalid(
                "VALIDATION_FAILED",
                "Unknown worker-startup statement.",
            ))
        })
    }
}

struct LearningWorkerStartupTxEngine {
    pool: DatabasePool,
    control_pool: DatabasePool,
    catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
    holding_id: String,
    pool_backend: Arc<lws::PgWsPoolBackend>,
}

#[derive(Clone)]
enum LearningWorkerStartupOp {
    Workspace {
        actor: lws::LearningWorkerStartupActor,
        selection: lws::LearningWorkerStartupSelection,
    },
    Accounts {
        actor: lws::LearningWorkerStartupActor,
        query: String,
    },
    Prepare {
        actor: lws::LearningWorkerStartupActor,
        body: serde_json::Value,
        key: String,
    },
    Preview {
        actor: lws::LearningWorkerStartupActor,
        person_id: String,
        body: serde_json::Value,
    },
    Submit {
        actor: lws::LearningWorkerStartupActor,
        person_id: String,
        body: serde_json::Value,
        key: String,
    },
    Cancel {
        actor: lws::LearningWorkerStartupActor,
        person_id: String,
        case_id: String,
        body: serde_json::Value,
        key: String,
    },
}

impl LearningWorkerStartupTxEngine {
    async fn execute(&self, op: LearningWorkerStartupOp) -> Result<serde_json::Value, BusinessError> {
        let mut attempt = 0;
        loop {
            let op = op.clone();
            let pool = self.pool.clone();
            let control_pool = self.control_pool.clone();
            let catalogue = self.catalogue.clone();
            let holding_id = self.holding_id.clone();
            let pool_backend = self.pool_backend.clone();
            let result = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let op = op.clone();
                    let control_pool = control_pool.clone();
                    let catalogue = catalogue.clone();
                    let holding_id = holding_id.clone();
                    let pool_backend = pool_backend.clone();
                    Box::pin(async move {
                        let shared = Arc::new(tokio::sync::Mutex::new(connection));
                        let backend = Arc::new(LearningWorkerStartupTxBackend {
                            conn: shared.clone(),
                            control_pool,
                            catalogue,
                            holding_id,
                            pool_backend,
                        });
                        let writes = Arc::new(LearningWorkerStartupTxWrites { conn: shared });
                        let engine = lws::WorkerStartupEngine::learn(backend, writes);
                        let result = match op {
                            LearningWorkerStartupOp::Workspace { actor, selection } => {
                                lws::LearningWorkerStartupEnginePort::workspace(
                                    &engine,
                                    &actor,
                                    &selection,
                                )
                                .await
                            }
                            LearningWorkerStartupOp::Accounts { actor, query } => {
                                lws::LearningWorkerStartupEnginePort::accounts(
                                    &engine, &actor, &query,
                                )
                                .await
                            }
                            LearningWorkerStartupOp::Prepare { actor, body, key } => {
                                lws::LearningWorkerStartupEnginePort::prepare(
                                    &engine, &actor, &body, &key,
                                )
                                .await
                            }
                            LearningWorkerStartupOp::Preview {
                                actor,
                                person_id,
                                body,
                            } => {
                                lws::LearningWorkerStartupEnginePort::preview(
                                    &engine, &actor, &person_id, &body,
                                )
                                .await
                            }
                            LearningWorkerStartupOp::Submit {
                                actor,
                                person_id,
                                body,
                                key,
                            } => {
                                lws::LearningWorkerStartupEnginePort::submit(
                                    &engine, &actor, &person_id, &body, &key,
                                )
                                .await
                            }
                            LearningWorkerStartupOp::Cancel {
                                actor,
                                person_id,
                                case_id,
                                body,
                                key,
                            } => {
                                lws::LearningWorkerStartupEnginePort::cancel(
                                    &engine, &actor, &person_id, &case_id, &body, &key,
                                )
                                .await
                            }
                        };
                        result.map_err(PgTransactionError::Business)
                    })
                })
                .await;
            match result {
                Ok(value) => return Ok(value),
                Err(PgTransactionError::Business(error)) => return Err(error),
                Err(PgTransactionError::Persistence(error))
                    if error.code == "TRANSACTION_COMMIT_AMBIGUOUS" && attempt == 0 =>
                {
                    attempt += 1;
                }
                Err(PgTransactionError::Persistence(_)) => {
                    return Err(learning_worker_startup_unavailable());
                }
            }
        }
    }
}

impl lws::LearningWorkerStartupEnginePort for LearningWorkerStartupTxEngine {
    fn workspace<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        selection: &'a lws::LearningWorkerStartupSelection,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        let op = LearningWorkerStartupOp::Workspace {
            actor: actor.clone(),
            selection: selection.clone(),
        };
        Box::pin(async move { self.execute(op).await })
    }

    fn accounts<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        query: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        let op = LearningWorkerStartupOp::Accounts {
            actor: actor.clone(),
            query: query.to_owned(),
        };
        Box::pin(async move { self.execute(op).await })
    }

    fn prepare<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        body: &'a serde_json::Value,
        key: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        let op = LearningWorkerStartupOp::Prepare {
            actor: actor.clone(),
            body: body.clone(),
            key: key.to_owned(),
        };
        Box::pin(async move { self.execute(op).await })
    }

    fn preview<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        person_id: &'a str,
        body: &'a serde_json::Value,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        let op = LearningWorkerStartupOp::Preview {
            actor: actor.clone(),
            person_id: person_id.to_owned(),
            body: body.clone(),
        };
        Box::pin(async move { self.execute(op).await })
    }

    fn submit<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        person_id: &'a str,
        body: &'a serde_json::Value,
        key: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        let op = LearningWorkerStartupOp::Submit {
            actor: actor.clone(),
            person_id: person_id.to_owned(),
            body: body.clone(),
            key: key.to_owned(),
        };
        Box::pin(async move { self.execute(op).await })
    }

    fn cancel<'a>(
        &'a self,
        actor: &'a lws::LearningWorkerStartupActor,
        person_id: &'a str,
        case_id: &'a str,
        body: &'a serde_json::Value,
        key: &'a str,
    ) -> lws::LearningWorkerStartupFuture<'a, serde_json::Value> {
        let op = LearningWorkerStartupOp::Cancel {
            actor: actor.clone(),
            person_id: person_id.to_owned(),
            case_id: case_id.to_owned(),
            body: body.clone(),
            key: key.to_owned(),
        };
        Box::pin(async move { self.execute(op).await })
    }
}

struct PushGetEdgeState {
    targets: BTreeMap<
        (String, String),
        Arc<dyn erpx_collaboration_server::public::push_session_backend::PushIdentityPort>,
    >,
}

fn push_get_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn push_get_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_PUSH_SESSION_UNAVAILABLE",
        "A native push session operation is not available.",
    )
}

fn push_get_status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn push_get_error_response(error: BusinessError) -> Response {
    (
        push_get_status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn push_get_slug(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6
        || parts[0] != ""
        || parts[1] != "api"
        || parts[2] != "v1"
        || parts[3] != "holdings"
        || parts[5] != "push"
        || parts[4].is_empty()
    {
        return None;
    }
    Some(parts[4].to_owned())
}

fn push_get_unique_header<'a>(headers: &'a HeaderMap, name: HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

fn push_get_identifier<'a>(headers: &'a HeaderMap, name: HeaderName) -> Option<&'a str> {
    push_get_unique_header(headers, name).filter(|value| {
        erpx_collaboration_server::public::native_lane_16::valid_identifier(value)
    })
}

fn push_get_host(headers: &HeaderMap) -> Option<String> {
    push_get_unique_header(headers, HeaderName::from_static("host"))
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
}

fn push_get_stamp(
    headers: &mut HeaderMap,
    name: HeaderName,
    value: &str,
) -> Result<(), BusinessError> {
    let value = HeaderValue::from_str(value).map_err(|_| push_get_unavailable())?;
    headers.insert(name, value);
    Ok(())
}

async fn push_get_edge(
    State(state): State<Arc<PushGetEdgeState>>,
    mut request: Request,
    next: Next,
) -> Response {
    if request.method() != axum::http::Method::GET {
        return next.run(request).await;
    }
    let Some(slug) = push_get_slug(request.uri().path()) else {
        return next.run(request).await;
    };
    let Some(host) = push_get_host(request.headers()) else {
        return next.run(request).await;
    };
    let Some(port) = state.targets.get(&(host.clone(), slug)).cloned() else {
        return next.run(request).await;
    };
    let headers = request.headers().clone();
    let company_name = HeaderName::from_static("x-erpx-context-company");
    let user_name = HeaderName::from_static("x-erpx-context-user");
    let session_name = HeaderName::from_static("x-erpx-context-session");
    let resolved = async {
        let cookie = push_get_unique_header(&headers, header::COOKIE)
            .filter(|value| !value.is_empty() && value.chars().count() <= 8192)
            .ok_or_else(push_get_unauthenticated)?;
        let company_id = push_get_identifier(&headers, company_name.clone())
            .ok_or_else(push_get_unauthenticated)?
            .to_owned();
        let facts = port
            .resolve_facts(
                erpx_collaboration_server::public::push_session_backend::PushIdentityRequest {
                    host: &host,
                    company_id: &company_id,
                    cookie,
                },
            )
            .await
            .map_err(|error| {
                if matches!(error.kind, FailureKind::Unauthenticated) {
                    push_get_unauthenticated()
                } else {
                    error
                }
            })?;
        if facts.user_id.is_empty()
            || facts.assignment_id.is_empty()
            || facts.role.is_empty()
            || facts.company_id.is_empty()
            || facts.session_id.is_empty()
            || facts.revision < 1
            || facts.assignment_version < 1
        {
            return Err(push_get_unavailable());
        }
        if facts.company_id != company_id
            || push_get_identifier(&headers, user_name.clone())
                .is_some_and(|claim| claim != facts.user_id)
            || push_get_identifier(&headers, session_name.clone())
                .is_some_and(|claim| claim != facts.session_id)
        {
            return Err(push_get_unauthenticated());
        }
        Ok(facts)
    }
    .await;
    let facts = match resolved {
        Ok(facts) => facts,
        Err(error) => return push_get_error_response(error),
    };
    let stamped = (|| {
        for name in [
            company_name.clone(),
            user_name.clone(),
            session_name.clone(),
        ] {
            request.headers_mut().remove(name);
        }
        push_get_stamp(request.headers_mut(), company_name, &facts.company_id)?;
        push_get_stamp(request.headers_mut(), user_name, &facts.user_id)?;
        push_get_stamp(request.headers_mut(), session_name, &facts.session_id)
    })();
    match stamped {
        Ok(()) => next.run(request).await,
        Err(error) => push_get_error_response(error),
    }
}

fn pms_owner_write_enabled(is_test: bool, simulation: bool) -> bool {
    is_test || simulation
}

pub(crate) fn pos_development_actor_enabled(is_test: bool, simulation: bool) -> bool {
    is_test || simulation
}

const POS_RECON_READ_KIND: &str = "pos_read_attachment_backfill_images";
const POS_RECON_WRITE_KIND: &str = "attach_stagebackfillspecializedattachmentseffect13_5";

fn pos_recon_pair(user: &str, assignment: &str) -> bool {
    let Some(suffix) = user.strip_prefix("pos-system-") else {
        return false;
    };
    let Some(assigned) = assignment.strip_prefix("pos-system-assignment-") else {
        return false;
    };
    suffix.len() == 32
        && suffix == assigned
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn pos_recon_modules(modules_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(modules_json)
        .ok()
        .and_then(|value| value.as_array().cloned())
        .is_some_and(|modules| {
            modules
                .iter()
                .any(|module| module.as_str() == Some("pos"))
        })
}

fn pos_drain_ok(company_id: &str, kind: &str) -> bool {
    company_id == "system" && matches!(kind, POS_RECON_READ_KIND | POS_RECON_WRITE_KIND)
}

fn pos_scope_fenced(company_id: &str, kind: &str) -> bool {
    (company_id == "system" && !pos_drain_ok(company_id, kind))
        || (company_id == "pos-system"
            && matches!(kind, POS_RECON_READ_KIND | POS_RECON_WRITE_KIND))
}

fn pos_recon_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_ACTOR_UNAVAILABLE",
        "The native POS actor is unavailable.",
    )
}

pub(crate) struct PosReconciliationGuardExecutor {
    inner: Arc<dyn crate::pos_owner_writes::PosOwnerWriteExecutor>,
}

impl PosReconciliationGuardExecutor {
    pub(crate) fn new(inner: Arc<dyn crate::pos_owner_writes::PosOwnerWriteExecutor>) -> Self {
        Self { inner }
    }
}

impl crate::pos_owner_writes::PosOwnerWriteExecutor for PosReconciliationGuardExecutor {
    fn execute<'a>(
        &'a self,
        company_id: &'a str,
        kind: &'a str,
        values: &'a [serde_json::Value],
        key: &'a str,
    ) -> erpx_pos_server::public::owner_writes_http::PosOwnerWriteFuture<'a> {
        Box::pin(async move {
            if pos_scope_fenced(company_id, kind) {
                return Err(erpx_pos_server::public::actor_context::scope_mismatch());
            }
            self.inner.execute(company_id, kind, values, key).await
        })
    }

    fn execute_plan<'a>(
        &'a self,
        company_id: &'a str,
        kind: &'a str,
        values: &'a [serde_json::Value],
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a,
        >,
    > {
        Box::pin(async move {
            if pos_scope_fenced(company_id, kind) {
                return Err(erpx_pos_server::public::actor_context::scope_mismatch());
            }
            self.inner.execute_plan(company_id, kind, values).await
        })
    }
}

pub(crate) struct DevelopmentPosActorContextPort {
    company_holdings: BTreeMap<String, HoldingId>,
    control_pool: Option<DatabasePool>,
    reconciliation_pool: Option<DatabasePool>,
}

impl DevelopmentPosActorContextPort {
    pub(crate) fn new(company_holdings: BTreeMap<String, HoldingId>) -> Self {
        Self {
            company_holdings,
            control_pool: None,
            reconciliation_pool: None,
        }
    }

    pub(crate) fn with_iam_pools(
        mut self,
        control_pool: DatabasePool,
        reconciliation_pool: DatabasePool,
    ) -> Self {
        self.control_pool = Some(control_pool);
        self.reconciliation_pool = Some(reconciliation_pool);
        self
    }

    async fn pos_recon_actor(
        &self,
        company: &str,
        headers: &HeaderMap,
    ) -> Result<erpx_pos_server::public::actor_context::PosActorContext, BusinessError> {
        use sqlx::Row;
        if company != "system" {
            return Err(erpx_pos_server::public::actor_context::session_required());
        }
        let user = pos_context_header(headers, "x-erpx-context-user")?;
        let assignment = pos_context_header(headers, "x-erpx-context-assignment")?;
        if pos_context_header_optional(headers, "x-erpx-context-branch")?.is_some()
            || pos_context_header_optional(headers, "x-erpx-context-department")?.is_some()
            || !pos_recon_pair(&user, &assignment)
        {
            return Err(erpx_pos_server::public::actor_context::session_required());
        }
        let holding_id = HoldingId::new("h001").map_err(|_| pos_recon_unavailable())?;
        if self.company_holdings.get("acme-co") != Some(&holding_id) {
            return Err(pos_recon_unavailable());
        }
        let (Some(control_pool), Some(reconciliation_pool)) =
            (&self.control_pool, &self.reconciliation_pool)
        else {
            return Err(pos_recon_unavailable());
        };
        let principal = sqlx::query("SELECT id FROM \"user\" WHERE id=$1")
            .bind(&user)
            .fetch_optional(control_pool.raw())
            .await
            .map_err(|_| pos_recon_unavailable())?;
        if principal.is_none() {
            return Err(erpx_pos_server::public::actor_context::session_required());
        }
        let now = lws_now_ms();
        let row = sqlx::query(
            "SELECT user_id,role,modules_json,company_id,scope_kind,revoked_at,valid_from,valid_until,iam_assignment_active(id,$2) AS active FROM assignments WHERE id=$1",
        )
        .bind(&assignment)
        .bind(now)
        .fetch_optional(reconciliation_pool.raw())
        .await
        .map_err(|_| pos_recon_unavailable())?;
        let Some(row) = row else {
            return Err(erpx_pos_server::public::actor_context::session_required());
        };
        let text = |column: &str| row.try_get::<String, _>(column).ok();
        let revoked = row.try_get::<Option<i64>, _>("revoked_at").unwrap_or(Some(-1));
        let valid_from = row.try_get::<i64, _>("valid_from").unwrap_or(i64::MAX);
        let valid_until = row.try_get::<i64, _>("valid_until").unwrap_or(i64::MIN);
        let active = row.try_get::<bool, _>("active").unwrap_or(false);
        let modules_ok = text("modules_json").is_some_and(|value| pos_recon_modules(&value));
        if text("user_id").as_deref() != Some(user.as_str())
            || text("role").as_deref() != Some("pos_reconciliation")
            || text("company_id").as_deref() != Some("acme-co")
            || text("scope_kind").as_deref() != Some("holding")
            || revoked.is_some()
            || valid_from > now
            || now >= valid_until
            || !active
            || !modules_ok
        {
            return Err(erpx_pos_server::public::actor_context::session_required());
        }
        use crate::pos_owner_writes::PosPackageAccessPort as _;
        let company_id = CompanyId::new(company)?;
        let (enforced, history, settle_existing) =
            crate::pos_owner_writes::UnboundPosPackageAccess
                .decide(&holding_id, &company_id)
                .await?;
        Ok(erpx_pos_server::public::actor_context::PosActorContext::new(
            &user,
            &assignment,
            company,
            None,
            None,
            vec!["pos.read".to_owned(), "pos.write".to_owned()],
            Vec::new(),
            enforced,
            history,
            settle_existing,
        ))
    }
}

fn pos_context_header(
    headers: &HeaderMap,
    name: &'static str,
) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(erpx_pos_server::public::actor_context::session_required());
    }
    value.ok_or_else(erpx_pos_server::public::actor_context::session_required)
}

fn pos_context_header_optional(
    headers: &HeaderMap,
    name: &'static str,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let value = values.next();
    if values.next().is_some() {
        return Err(erpx_pos_server::public::actor_context::session_required());
    }
    match value {
        None => Ok(None),
        Some(value) => value
            .to_str()
            .map(|value| Some(value.to_owned()))
            .map_err(|_| erpx_pos_server::public::actor_context::session_required()),
    }
}

impl erpx_pos_server::public::actor_context::PosActorContextPort
    for DevelopmentPosActorContextPort
{
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> erpx_pos_server::public::actor_context::PosActorContextFuture<'a> {
        Box::pin(async move {
            let company = pos_context_header(headers, "x-erpx-context-company")?;
            if !erpx_pos_server::public::actor_context::valid_id(&company) {
                return Err(erpx_pos_server::public::actor_context::session_required());
            }
            if host.is_empty() && !holding_slug.is_empty() && holding_slug != company {
                return Err(erpx_pos_server::public::actor_context::scope_mismatch());
            }
            if company == "system" {
                return self.pos_recon_actor(&company, headers).await;
            }
            if company == "pos-system" {
                let pair_user = pos_context_header_optional(headers, "x-erpx-context-user")?;
                let pair_assignment =
                    pos_context_header_optional(headers, "x-erpx-context-assignment")?;
                if matches!(
                    (pair_user.as_deref(), pair_assignment.as_deref()),
                    (Some(user), Some(assignment)) if pos_recon_pair(user, assignment)
                ) {
                    return Err(erpx_pos_server::public::actor_context::session_required());
                }
            }
            let user = pos_context_header(headers, "x-erpx-context-user")?;
            let assignment = pos_context_header(headers, "x-erpx-context-assignment")?;
            let branch = pos_context_header_optional(headers, "x-erpx-context-branch")?;
            let department =
                pos_context_header_optional(headers, "x-erpx-context-department")?;
            let holding = self.company_holdings.get(&company).or_else(|| {
                if company == "pos-system" {
                    self.company_holdings.values().next()
                } else {
                    None
                }
            });
            let Some(holding) = holding else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_ACTOR_UNAVAILABLE",
                    "The native POS actor is unavailable.",
                ));
            };
            let company_id = CompanyId::new(&company)?;
            use crate::pos_owner_writes::PosPackageAccessPort as _;
            let (enforced, history, settle_existing) =
                crate::pos_owner_writes::UnboundPosPackageAccess
                    .decide(holding, &company_id)
                    .await?;
            Ok(erpx_pos_server::public::actor_context::PosActorContext::new(
                &user,
                &assignment,
                &company,
                branch.as_deref(),
                department.as_deref(),
                vec!["pos.read".to_owned(), "pos.write".to_owned()],
                Vec::new(),
                enforced,
                history,
                settle_existing,
            ))
        })
    }
}

/// Merge every ready native lane router into the private API router.
///
/// `pools[0]` is the control plane; `pools[i + 1]` is the pool for
/// `config.holdings[i]`. Each lane resolves a request by its exact
/// `(Host, holding_slug)` target, so one Holding can never read another
/// Holding's database.
pub fn mount(
    mut router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    holding_product_pools: &BTreeMap<(HoldingId, String), DatabasePool>,
) -> Result<Router, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_NATIVE_LANE_POOL_MISMATCH");
    }

    // People & Payroll lane 6: calendar availability leave days.
    router = router.merge(
        erpx_people_payroll_server::public::native_lane_6::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_lane_6::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LANE6_INVALID")?,
    );

    // People & Payroll lane 9: person-image evidence.
    router = router.merge(
        erpx_people_payroll_server::public::native_lane_9::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_lane_9::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LANE9_INVALID")?,
    );

    use erpx_people_payroll_server::public::native_pay_group_options::{
        PayGroupOptionsTarget, router as pay_group_options_router,
    };
    router = router.merge(
        pay_group_options_router(
            config
                .holdings
                .iter()
                .zip(&pools[1..])
                .map(|(holding, pool)| {
                    (
                        PayGroupOptionsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pool.clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAY_GROUP_OPTIONS_INVALID")?,
    );

    // Identity & Access lane 11: IAM person identity reads.
    router = router.merge(
        erpx_identity_access_server::public::native_lane_11::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_identity_access_server::public::native_lane_11::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_IDENTITY_LANE11_INVALID")?,
    );

    // Identity & Access lane 12: people template attributes.
    router = router.merge(
        erpx_identity_access_server::public::native_lane_12::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_identity_access_server::public::native_lane_12::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_IDENTITY_LANE12_INVALID")?,
    );

    // Identity: private-file denial authority witness.
    router = router.merge(
        erpx_identity_access_server::public::private_file_denial_http::private_file_denial_http_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    erpx_identity_access_server::public::private_file_denial_http::PrivateFileDenialHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: std::sync::Arc::new(
                            crate::private_file_denial::PrivateFileDenialBackend::new(
                                pools[i + 1].clone(),
                            ),
                        ),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_IDENTITY_PRIVATE_FILE_DENIAL_INVALID")?,
    );

    // Identity: Control read-plan port (caller executes on its own Control unit).
    router = router.merge(
        erpx_identity_access_server::public::control_read_plan::router_for_holdings(
            config
                .holdings
                .iter()
                .map(|holding| {
                    erpx_identity_access_server::public::control_read_plan::ControlReadTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_IDENTITY_CONTROL_READ_PLAN_INVALID")?,
    );

    // Commerce lane 13: entrypoint identity facts.
    router = router.merge(
        erpx_commerce_server::public::native_lane_13::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_commerce_server::public::native_lane_13::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_COMMERCE_LANE13_INVALID")?,
    );

    // Commerce lane 14: workflow order reads.
    router = router.merge(
        erpx_commerce_server::public::native_lane_14::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_commerce_server::public::native_lane_14::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_COMMERCE_LANE14_INVALID")?,
    );

    // Commerce: executing owner reads (read-execute). The TypeScript
    // commerce read bridge (nativeCommerceReadFirst/All) posts only typed
    // kinds here; without this mount every such read falls through to a
    // plain 404 and surfaces as COMMERCE_READ_FAILED.
    router = router.merge(
        erpx_commerce_server::public::native_commerce_read_exec::router_for_holdings_with_session(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_commerce_server::public::native_commerce_read_exec::CommerceReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            crate::commerce_reads::commerce_read_session(
                config.environment() == "development" || config.is_test(),
            ),
        )
        .map_err(|_| "PRIVATE_API_COMMERCE_READ_EXECUTE_INVALID")?,
    );

    // PMS lane 19: guest-account finance evidence.
    router = router.merge(
        erpx_pms_server::public::native_lane_19::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pms_server::public::native_lane_19::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PMS_LANE19_INVALID")?,
    );

    // PMS lane 20: property readiness facts.
    router = router.merge(
        erpx_pms_server::public::native_lane_20::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pms_server::public::native_lane_20::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PMS_LANE20_INVALID")?,
    );

    // Account profile read (Control pool).
    router = router.merge(
        erpx_identity_access_server::public::account_profile_read::account_profile_read_router(
            config
                .holdings
                .iter()
                .map(|holding| {
                    erpx_identity_access_server::public::account_profile_read::AccountProfileReadTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        reader: std::sync::Arc::new(
                            erpx_identity_access_server::public::account_profile_read::PgAccountProfileReader::new(
                                pools[0].clone(),
                            ),
                        ),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ACCOUNT_PROFILE_INVALID")?,
    );

    // Manufacturing production accounting-profile read.
    router = router.merge(
        erpx_manufacturing_server::public::production_profiles_http::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_manufacturing_server::public::production_profiles_http::ProductionProfilesTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MANUFACTURING_PRODUCTION_PROFILES_INVALID")?,
    );

    // Product-only usage does not apply to a Holding-only deployment.
    let product_hosts = config.product_hosts();
    if !product_hosts.is_empty() {
        router = router.merge(
            erpx_platform_administration_server::public::native_platform_usage::platform_usage_router_for_hosts(
                product_hosts,
                erpx_platform_administration_server::public::native_platform_usage::shared_reader(
                    pools[0].clone(),
                ),
            )
            .map_err(|_| "PRIVATE_API_PLATFORM_USAGE_INVALID")?,
        );
    }

    // PMS home hotel-metrics read.
    router = router.merge(
        erpx_pms_server::public::home_metrics::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pms_server::public::home_metrics::HomeMetricsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PMS_HOME_METRICS_INVALID")?,
    );

    // Files lane 22: work evidence reads.
    router = router.merge(
        erpx_files_server::public::native_lane_22::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_files_server::public::native_lane_22::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FILES_LANE22_INVALID")?,
    );

    // Organization lane 23: directory hierarchy facts.
    router = router.merge(
        erpx_organization_server::public::native_lane_23::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_organization_server::public::native_lane_23::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ORGANIZATION_LANE23_INVALID")?,
    );

    let mut pos_actor_authorities = BTreeMap::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        pos_actor_authorities.insert(
            (
                holding.host.clone(),
                holding.registration.slug.clone(),
            ),
            (
                Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.account_policy()).clone(),
                        Arc::new(SystemAccountClock),
                        config.configured_holdings(),
                    )
                    .map_err(|_| "PRIVATE_API_POS_ACTOR_INVALID")?,
                ),
                holding.registration.holding_id.clone(),
            ),
        );
    }
    let pos_actor: Arc<dyn erpx_pos_server::public::actor_context::PosActorContextPort> =
        Arc::new(crate::pos_owner_writes::SessionPosActorContextPort::new(
            config.account_policy(),
            pos_actor_authorities,
        ));

    // POS lane 25: executive transaction evidence.
    router = router.merge(
        erpx_pos_server::public::native_lane_25::router_for_holdings_with_actor(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pos_server::public::native_lane_25::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            pos_actor.clone(),
        )
        .map_err(|_| "PRIVATE_API_POS_LANE25_INVALID")?,
    );

    // Legal lane 26: executed-copy reads.
    router = router.merge(
        erpx_legal_server::public::native_lane_26::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_legal_server::public::native_lane_26::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_LEGAL_LANE26_INVALID")?,
    );

    // Projects lane 27: actuals list. The visible reads enforce the
    // mode-aware `projects.wbs` retained-history gate in the owner reader,
    // so the mount binds each Holding id, the shared catalogue and the
    // resolved purchase mode.
    let projects_catalogue = Arc::new(
        erpx_commercial_server::public::purchases::current_package_catalogue()
            .map_err(|_| "PRIVATE_API_PROJECTS_LANE27_INVALID")?,
    );
    let projects_purchase_mode = crate::projects::project_actuals_purchase_mode()
        .map_err(|_| "PRIVATE_API_PROJECTS_LANE27_INVALID")?;
    router = router.merge(
        erpx_projects_server::public::native_lane_27::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_projects_server::public::native_lane_27::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            holding_id: holding.registration.holding_id.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            projects_catalogue,
            projects_purchase_mode,
        )
        .map_err(|_| "PRIVATE_API_PROJECTS_LANE27_INVALID")?,
    );

    // Sales lane 30: customer note projections.
    router = router.merge(
        erpx_sales_server::public::native_lane_30::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_sales_server::public::native_lane_30::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_SALES_LANE30_INVALID")?,
    );

    // Sales price-list SSR reads use the registered Holding's writer pool.
    router = router.merge(
        erpx_sales_server::public::native_lane_30::price_list_router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_sales_server::public::native_lane_30::PriceListTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_SALES_PRICE_LIST_READ_INVALID")?,
    );

    // Learning lane 31: evidence detail.
    router = router.merge(
        erpx_learning_server::public::native_lane_31::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_learning_server::public::native_lane_31::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_LEARNING_LANE31_INVALID")?,
    );

    {
        let mut learner_page_targets = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(company) = config.holding_company(&holding.registration.holding_id) else {
                continue;
            };
            let company = CompanyId::new(&company)
                .map_err(|_| "PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID")?;
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID")?,
            );
            let authority: Arc<
                dyn erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority,
            > = Arc::new(LearningWorkerStartupBackend {
                policy: config.account_policy(),
                authorizer,
                holding_id: holding.registration.holding_id.clone(),
                company,
                module: None,
            });
            learner_page_targets.push(LearnerPageTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                authority,
            });
        }
        if !learner_page_targets.is_empty() {
            if let Some(bundle_root) = config.web_bundle_dir() {
                router = router.merge(learning_learner_pages_router(
                    learner_page_targets,
                    bundle_root.join("dom"),
                )?);
            }
        }
    }

    #[cfg(feature = "existing-business")]
    {
        let mut legal_page_targets = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(company) = config.holding_company(&holding.registration.holding_id) else {
                continue;
            };
            let company = CompanyId::new(&company)
                .map_err(|_| "PRIVATE_API_LEGAL_PAGES_INVALID")?;
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_LEGAL_PAGES_INVALID")?,
            );
            let backend: Arc<
                dyn erpx_legal_server::public::legal_signing_http::LegalSigningHttpBackend,
            > = Arc::new(crate::legal::LegalFamilyBackend::new(
                config.account_policy(),
                Arc::new(crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders),
                authorizer,
                crate::legal::LegalConfiguration::new(
                    holding.registration.holding_id.clone(),
                    holding.registration.slug.clone(),
                    company,
                ),
                Arc::new(SystemAccountClock),
            ));
            legal_page_targets.push(crate::legal_page::LegalRecordPageTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                backend,
            });
        }
        if !legal_page_targets.is_empty() {
            if let Some(bundle_root) = config.web_bundle_dir() {
                router = router.merge(crate::legal_page::legal_record_pages_router(
                    legal_page_targets,
                    bundle_root.join("dom"),
                )?);
            }
        }
    }
    // Benefits lane 32: released payroll inputs.
    router = router.merge(
        erpx_benefits_server::public::native_lane_32::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_benefits_server::public::native_lane_32::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_BENEFITS_LANE32_INVALID")?,
    );

    // Customer 360 native read-plan route.
    let c360_read_targets: Vec<_> = config
        .holdings
        .iter()
        .filter_map(|holding| {
            config
                .holding_company(&holding.registration.holding_id)
                .map(|company_id| {
                    erpx_customer_360_server::public::native_360_read_http::Customer360ReadPlanTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        company_id: company_id.as_str().to_owned(),
                    }
                })
        })
        .collect();
    if !c360_read_targets.is_empty() {
        router = router.merge(
            erpx_customer_360_server::public::native_360_read_http::router_for_holdings(
                c360_read_targets,
            )
            .map_err(|_| "PRIVATE_API_CUSTOMER_360_READ_PLAN_INVALID")?,
        );
    }

    // Customer 360 metric read-execute route (autocommit pair). The
    // TypeScript executive-metric bridge posts only the two allow-listed
    // timeline-metric kinds here; the planner statement executes on the
    // Holding pool in Rust and returns typed {label, value} rows.
    router = router.merge(
        erpx_customer_360_server::public::native_360_read_exec::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_customer_360_server::public::native_360_read_exec::Customer360MetricReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_CUSTOMER_360_READ_EXECUTE_INVALID")?,
    );

    // Benefits: native settlement event history.
    router = router.merge(
        erpx_benefits_server::public::native_settlement_events::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_benefits_server::public::native_settlement_events::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_BENEFITS_SETTLEMENT_EVENTS_INVALID")?,
    );

    // Runtime lane 33: holding-binding reads (Control database).
    router = router.merge(
        erpx_platform_runtime_server::public::native_lane_33::router_for_holdings(
            config
                .holdings
                .iter()
                .map(|holding| {
                    (
                        erpx_platform_runtime_server::public::native_lane_33::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[0].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_RUNTIME_LANE33_INVALID")?,
    );

    // Manage ERPX lane 34: beta feedback.
    router = router.merge(
        erpx_manage_erpx_server::public::native_lane_34::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_manage_erpx_server::public::native_lane_34::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MANAGE_ERPX_LANE34_INVALID")?,
    );

    // Records lane 35: work-report reads.
    router = router.merge(
        erpx_records_server::public::native_lane_35::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_records_server::public::native_lane_35::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_RECORDS_LANE35_INVALID")?,
    );

    // Planning lane 36: scoped workspace sources.
    router = router.merge(
        erpx_planning_server::public::native_lane_36::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_planning_server::public::native_lane_36::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PLANNING_LANE36_INVALID")?,
    );

    // Maintenance lane 36: attachment target descriptor.
    router = router.merge(
        erpx_maintenance_server::public::native_lane_36::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_maintenance_server::public::native_lane_36::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MAINTENANCE_LANE36_INVALID")?,
    );

    // Commercial lane 37: holding seat history on the Holding pool; the
    // projection-facts and seat-summary reads run on the control pool.
    router = router.merge(
        erpx_commercial_server::public::native_lane_37::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_commercial_server::public::native_lane_37::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            holding_id: holding.registration.holding_id.clone().into(),
                        },
                        pools[i + 1].clone(),
                        pools[0].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_COMMERCIAL_LANE37_INVALID")?,
    );

    // Finance lane 2: invoice aging reads (public aging branch).
    router = router.merge(
        erpx_finance_server::public::native_lane_2::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_finance_server::public::native_lane_2::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_LANE2_INVALID")?,
    );

    // Finance lane 3: invoice-line reads.
    router = router.merge(
        erpx_finance_server::public::native_lane_3::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_finance_server::public::native_lane_3::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_LANE3_INVALID")?,
    );

    // Finance lane 4: reference-option reads.
    router = router.merge(
        erpx_finance_server::public::native_lane_4::router_for_holdings_with_actor(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_finance_server::public::native_lane_4::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            crate::finance_owner_write::finance_actor(config.environment() == "development"),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_LANE4_INVALID")?,
    );

    // Finance lane 5: customer master reads.
    router = router.merge(
        erpx_finance_server::public::native_lane_5::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_finance_server::public::native_lane_5::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_LANE5_INVALID")?,
    );

    // Finance lane 5B: record-details owned facts read.
    router = router.merge(
        erpx_finance_server::public::native_lane_5::record_facts_router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_finance_server::public::native_lane_5::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_LANE5_RECORD_FACTS_INVALID")?,
    );

    // Finance lane 1: posting document preview reads. Requires the exact
    // registered Company per Holding; skip Holdings without a configured Company.
    let lane1_targets: Vec<_> = config
        .holdings
        .iter()
        .enumerate()
        .filter_map(|(i, holding)| {
            config
                .holding_company(&holding.registration.holding_id)
                .map(|company_id| {
                    (
                        erpx_finance_server::public::native_lane_1::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            company_id,
                        },
                        pools[i + 1].clone(),
                    )
                })
        })
        .collect();
    if !lane1_targets.is_empty() {
        router = router.merge(
            erpx_finance_server::public::native_lane_1::router_for_holdings(lane1_targets.clone())
                .map_err(|_| "PRIVATE_API_FINANCE_LANE1_EXPENSE_PROJECTION_INVALID")?,
        );
        router = router.merge(
            erpx_finance_server::public::native_lane_1::doc_preview_router_for_holdings(
                lane1_targets,
            )
            .map_err(|_| "PRIVATE_API_FINANCE_LANE1_DOC_PREVIEW_INVALID")?,
        );
    }

    // People & Payroll lane 8: app-entrypoint reads.
    router = router.merge(
        erpx_people_payroll_server::public::native_lane_8::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_lane_8::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LANE8_INVALID")?,
    );

    // People & Payroll lane 7: legacy people-access clock.
    router = router.merge(
        erpx_people_payroll_server::public::native_lane_7::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_lane_7::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LANE7_INVALID")?,
    );

    // Identity & Access lane 10: account invitation reads (Control database).
    router = router.merge(
        erpx_identity_access_server::public::native_lane_10::router_for_holdings(
            config
                .holdings
                .iter()
                .map(|holding| {
                    (
                        erpx_identity_access_server::public::native_lane_10::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[0].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_IDENTITY_LANE10_INVALID")?,
    );

    // Collaboration lane 15: beta management facts.
    router = router.merge(
        erpx_collaboration_server::public::native_lane_15::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_collaboration_server::public::native_lane_15::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_COLLABORATION_LANE15_INVALID")?,
    );

    // Inventory lane 17: landed-cost reads.
    router = router.merge(
        erpx_inventory_server::public::native_lane_17::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_inventory_server::public::native_lane_17::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_INVENTORY_LANE17_INVALID")?,
    );

    // Inventory lane 18: POS stock-availability facts.
    router = router.merge(
        erpx_inventory_server::public::native_lane_18::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_inventory_server::public::native_lane_18::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_INVENTORY_LANE18_INVALID")?,
    );

    router = router.merge(operations_read_exec_router(
        config
            .holdings
            .iter()
            .enumerate()
            .map(|(i, holding)| {
                (
                    erpx_operations_server::public::native_operations_read_exec::OperationsReadExecTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                    },
                    pools[i + 1].clone(),
                )
            })
            .collect(),
    )?);

    // Operations lane 28: staff-level acceptance facts.
    router = router.merge(
        erpx_operations_server::public::native_lane_28::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_operations_server::public::native_lane_28::Lane28Target {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_OPERATIONS_LANE28_INVALID")?,
    );

    // Manufacturing lane 28: initial-stock and existing-posting reads.
    router = router.merge(
        erpx_manufacturing_server::public::native_lane_28::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_manufacturing_server::public::native_lane_28::Lane28Target {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MANUFACTURING_LANE28_INVALID")?,
    );

    // Marketing lane 40: workspace candidate and attribution reads.
    router = router.merge(
        erpx_marketing_server::public::native_lane_40::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_marketing_server::public::native_lane_40::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MARKETING_LANE40_INVALID")?,
    );

    // Billing lane 38: executive snapshot watermarks.
    router = router.merge(
        erpx_billing_server::public::native_lane_38::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_billing_server::public::native_lane_38::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_BILLING_LANE38_INVALID")?,
    );

    // Brand lane 39: workspace-choice publication reads.
    router = router.merge(
        erpx_brand_server::public::native_lane_39::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_brand_server::public::native_lane_39::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_BRAND_LANE39_INVALID")?,
    );

    // Brand lane 39: executive evidence search.
    router = router.merge(
        erpx_brand_server::public::native_lane_39::evidence_router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_brand_server::public::native_lane_39::EvidenceTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_BRAND_LANE39_EVIDENCE_INVALID")?,
    );

    // Brand executive metric: owner-executed RD_METRIC_* reads (lane877 handler).
    router = router.merge(
        erpx_brand_server::public::native_brand_metric::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_brand_server::public::native_brand_metric::MetricTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_BRAND_METRIC_INVALID")?,
    );

    // Ecommerce lane 39: workspace list reads.
    router = router.merge(
        erpx_ecommerce_server::public::native_lane_39::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_ecommerce_server::public::native_lane_39::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ECOMMERCE_LANE39_INVALID")?,
    );

    // Organization lane 24: structural and evaluation reference reads.
    router = router.merge(
        erpx_organization_server::public::native_lane_24::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_organization_server::public::native_lane_24::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ORGANIZATION_LANE24_INVALID")?,
    );

    // Collaboration lane 16: sent-notice reads. The owner requires the exact
    // registered Company per Holding; skip Holdings without a configured Company.
    let lane16_targets: Vec<_> = config
        .holdings
        .iter()
        .enumerate()
        .filter_map(|(i, holding)| {
            config
                .holding_company(&holding.registration.holding_id)
                .map(|company_id| {
                    (
                        erpx_collaboration_server::public::native_lane_16::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            company_id,
                        },
                        pools[i + 1].clone(),
                    )
                })
        })
        .collect();
    if !lane16_targets.is_empty() {
        let mut push_get_targets = BTreeMap::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            if config
                .holding_company(&holding.registration.holding_id)
                .is_none()
            {
                continue;
            }
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_COLLABORATION_LANE16_INVALID")?,
            );
            push_get_targets.insert(
                (holding.host.clone(), holding.registration.slug.clone()),
                Arc::new(
                    erpx_collaboration_server::public::push_session_backend::HoldingPushIdentityPort::new(
                        authorizer,
                        (*config.account_policy()).clone(),
                    ),
                ) as Arc<
                    dyn erpx_collaboration_server::public::push_session_backend::PushIdentityPort,
                >,
            );
        }
        let lane16_router =
            erpx_collaboration_server::public::native_lane_16::router_for_holdings(lane16_targets)
                .map_err(|_| "PRIVATE_API_COLLABORATION_LANE16_INVALID")?;
        router = router.merge(lane16_router.layer(middleware::from_fn_with_state(
            Arc::new(PushGetEdgeState {
                targets: push_get_targets,
            }),
            push_get_edge,
        )));
    }

    // Work projection lane 29: calendar owner reads.
    router = router.merge(
        erpx_work_projection_server::public::native_lane_29::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_work_projection_server::public::native_lane_29::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_WORK_PROJECTION_LANE29_INVALID")?,
    );

    // Files lane 21: commercial storage-reconciliation usage facts.
    router = router.merge(
        erpx_files_server::public::native_lane_21::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_files_server::public::native_lane_21::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FILES_LANE21_INVALID")?,
    );

    // Records lane 35 wave 2: owner-scope attachment read.
    router = router.merge(
        erpx_records_server::public::native_lane_35::owner_scope_router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_records_server::public::native_lane_35::OwnerScopeTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_RECORDS_LANE35_OWNER_SCOPE_INVALID")?,
    );

    // Work Projection calendar reads: owner SELECTs on the caller Holding.
    router = router.merge(
        erpx_work_projection_server::public::calendar_read_http::calendar_read_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    erpx_work_projection_server::public::calendar_read_http::CalendarReadHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_work_projection_server::public::calendar_read_http::PgCalendarReadBackend::new([(
                                holding.registration.slug.clone(),
                                pools[i + 1].clone(),
                            )]),
                        ),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_WORK_CALENDAR_READ_INVALID")?,
    );

    // Collaboration: calendar GET reads and POST commands
    // (announcements, appointment invitations, the appointment
    // lifecycle slice, and preparation-task / roster-shift kinds).
    // One owner-local backend per Holding over the Holding pool with
    // session-backed actor resolution, bound with the registered
    // Holding id via `with_purchase_holding` so the manual purchase
    // boundary can attach in non-disabled modes.
    // Product stamp per registered host kind (retained
    // `productHostForHost`): the Holding host is no product host, so
    // `Other`; a registered `people` product origin for the same
    // Holding keeps `People`, which 404s announcement/appointment
    // actions exactly as retained. The appointments route and the
    // POST catch-all are gateway-flipped (templates in
    // `scripts/local/native-api-paths.json`).
    {
        let mut calendar_targets = Vec::new();
        let mut calendar_post_targets = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_CALENDAR_CONFIGURATION_INVALID")?,
            );
            let actors = Arc::new(
                erpx_collaboration_server::public::calendar_http::SessionCalendarActorPort::new(
                    Arc::new(
                        erpx_collaboration_server::public::calendar_http::HoldingCalendarIdentityPort::new(
                            authorizer,
                            (*config.account_policy()).clone(),
                        ),
                    ),
                    &holding.host,
                    &holding.registration.slug,
                    None,
                )
                .map_err(|_| "PRIVATE_API_CALENDAR_CONFIGURATION_INVALID")?,
            );
            let backend = Arc::new(
                erpx_collaboration_server::public::calendar_http::CalendarBackend::new(
                    pools[i + 1].clone(),
                    actors,
                    Arc::new(SystemAccountClock),
                )
                .with_purchase_holding(holding.registration.holding_id.clone())
                .with_task_ports(Arc::new(
                    erpx_collaboration_server::public::calendar_http::CollaborationTaskPorts::default()
                        .with_clearance_attachment_binder(Arc::new(
                            erpx_files_server::public::clearance_evidence::FilesClearanceAttachmentBinder,
                        ))
                        .with_roster_shift_rescheduler(Arc::new(
                            PeoplePayrollRosterShiftRescheduler,
                        ))
                        .with_clearance_payroll_access(Arc::new(
                            PeoplePayrollRunAccessChecker,
                        ))
                        .with_clearance_journal_access(Arc::new(
                            FinanceJournalAccessChecker,
                        ))
                        .with_clearance_invoice_access(Arc::new(
                            FinanceInvoiceAccessChecker,
                        )),
                )),
            );
            calendar_targets.push(
                erpx_collaboration_server::public::calendar_http::CalendarHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: backend.clone(),
                },
            );
            calendar_post_targets.push(
                erpx_collaboration_server::public::calendar_post_http::CalendarPostTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    product:
                        erpx_collaboration_server::public::calendar_post_http::CalendarProduct::Other,
                    backend: backend.clone(),
                },
            );
            for product in config.account_policy().products.iter().filter(|product| {
                product.audience == "people"
                    && product.holding_id == holding.registration.holding_id
            }) {
                calendar_post_targets.push(
                    erpx_collaboration_server::public::calendar_post_http::CalendarPostTarget {
                        host: product.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", product.host),
                        product:
                            erpx_collaboration_server::public::calendar_post_http::CalendarProduct::People,
                        backend: backend.clone(),
                    },
                );
            }
        }
        if !calendar_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::calendar_http::calendar_router(calendar_targets)
                    .map_err(|_| "PRIVATE_API_CALENDAR_CONFIGURATION_INVALID")?,
            );
        }
        if !calendar_post_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::calendar_post_http::calendar_post_router(
                    calendar_post_targets,
                )
                .map_err(|_| "PRIVATE_API_CALENDAR_CONFIGURATION_INVALID")?,
            );
        }
    }

    // Workflow lane 32: inbox failed-metrics read.
    router = router.merge(
        erpx_workflow_server::public::native_lane_32::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_workflow_server::public::native_lane_32::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_WORKFLOW_LANE32_INVALID")?,
    );

    // Marketing: active public form source read.
    router = router.merge(
        erpx_marketing_server::public::public_form_source::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_marketing_server::public::public_form_source::PublicFormTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MARKETING_PUBLIC_FORM_INVALID")?,
    );

    // PMS: import batch list read.
    router = router.merge(
        erpx_pms_server::public::import_batches::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pms_server::public::import_batches::ImportBatchTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PMS_IMPORT_BATCHES_INVALID")?,
    );

    // People & Payroll: people-directory list read.
    let mut people_list_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding.registration.holding_id.clone(),
                (*config.account_policy()).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| "PRIVATE_API_PEOPLE_LIST_INVALID")?,
        );
        people_list_targets.push((
            erpx_people_payroll_server::public::native_people_list::PeopleListTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
            },
            Arc::new(PeopleListBackend {
                policy: config.account_policy(),
                authorizer,
                holding_id: holding.registration.holding_id.clone(),
                clock: Arc::new(SystemAccountClock),
            }) as Arc<dyn erpx_people_payroll_server::public::native_people_list::PeopleListHttpBackend>,
        ));
    }
    router = router.merge(
        erpx_people_payroll_server::public::native_people_list::composed_people_list_router(
            people_list_targets,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_LIST_INVALID")?,
    );

    // Talent: application detail read.
    let talent_purchases = std::sync::Arc::new(
        crate::talent_lifecycle::TalentDetailPurchaseResolver::new()
            .map_err(|_| "PRIVATE_API_TALENT_DETAIL_INVALID")?,
    );
    let talent_detail_router =
        erpx_talent_server::public::native_talent_detail::router_for_holdings_with_purchases(
            erpx_talent_server::public::native_talent_detail::TalentDetailBrowserAuthorization::authorized_by_browser_layer(),
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_talent_server::public::native_talent_detail::TalentDetailTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            talent_purchases,
        )
        .map_err(|_| "PRIVATE_API_TALENT_DETAIL_INVALID")?;
    let mut talent_browser_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        talent_browser_targets.push((
            holding.host.clone(),
            holding.registration.slug.clone(),
            crate::talent_detail_browser::TalentDetailBrowserTarget {
                authorizer: Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.account_policy()).clone(),
                        Arc::new(SystemAccountClock),
                        config.configured_holdings(),
                    )
                    .map_err(|_| "PRIVATE_API_TALENT_DETAIL_INVALID")?,
                ),
                holding: holding.registration.holding_id.clone(),
            },
        ));
    }
    router = router.merge(crate::talent_detail_browser::talent_detail_browser_layer(
        talent_detail_router,
        config.account_policy(),
        Arc::new(crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders),
        talent_browser_targets,
    ));

    // Finance: browser owner-write envelope. The same registered Holding
    // targets as the command-plan read, with the ledger-preserving backend.
    router = router.merge(
        erpx_finance_server::public::finance_owner_write_http::owner_write_router_with_actor(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    erpx_finance_server::public::finance_owner_write_http::FinanceOwnerWriteTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::finance_owner_write::FinanceOwnerWriteBackendImpl::new(
                                pools[i + 1].clone(),
                            ),
                        ),
                    }
                })
                .collect(),
            crate::finance_owner_write::finance_actor(config.environment() == "development"),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_OWNER_WRITE_INVALID")?,
    );

    // Ecommerce: listing-evidence command-plan reads. Same registered
    // Holding targets as the Finance command-plan read; planning is pure
    // (no backend, no execution), so no pool is bound.
    router = router.merge(
        erpx_ecommerce_server::public::ecommerce_command_plan_http::ecommerce_command_plan_router(
            config
                .holdings
                .iter()
                .map(|holding| {
                    erpx_ecommerce_server::public::ecommerce_command_plan_http::EcommerceCommandPlanTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ECOMMERCE_COMMAND_PLAN_INVALID")?,
    );

    // Finance: payments list read. One backend per registered Holding; the
    // session, `finance.read`, the `finance.banking` purchase and the
    // serializable downstream lock are rechecked inside the Holding unit.
    {
        let catalogue = Arc::new(
            erpx_commercial_server::public::purchases::current_package_catalogue()
                .map_err(|_| "PRIVATE_API_FINANCE_PAYMENTS_LIST_INVALID")?,
        );
        let purchase_mode =
            crate::finance_journal_detail::finance_purchase_mode(config.environment())
                .map_err(|_| "PRIVATE_API_FINANCE_PAYMENTS_LIST_INVALID")?;
        let mut targets = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_FINANCE_PAYMENTS_LIST_INVALID")?,
            );
            targets.push(
                erpx_finance_server::public::payments_list_http::FinancePaymentsListHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::finance_payments_list::FinancePaymentsListBackend {
                        policy: config.account_policy(),
                        scopes: Arc::new(
                            crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders,
                        ),
                        authorizer,
                        holding: holding.registration.holding_id.clone(),
                        catalogue: catalogue.clone(),
                        clock: Arc::new(SystemAccountClock),
                        purchase_mode,
                    }),
                },
            );
        }
        if !targets.is_empty() {
            router = router.merge(
                erpx_finance_server::public::payments_list_http::finance_payments_list_http_router(
                    targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_PAYMENTS_LIST_INVALID")?,
            );
        }
    }

    // Collaboration: browser native command envelope.
    router = router.merge(
        erpx_collaboration_server::public::native_command::collaboration_native_command_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(
                            erpx_collaboration_server::public::native_command::PgCollaborationNativeBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SystemAccountClock),
                            ),
                        ) as Arc<
                            dyn erpx_collaboration_server::public::native_command::NativeCommandHttpBackend,
                        >,
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_COLLABORATION_NATIVE_COMMAND_INVALID")?,
    );

    // Workflow: browser native command envelope.
    router = router.merge(
        erpx_workflow_server::public::native_command::native_command_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    erpx_workflow_server::public::native_command::NativeCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(WorkflowNativeCommandBackend::new(pools[i + 1].clone())),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_WORKFLOW_NATIVE_COMMAND_INVALID")?,
    );

    // PMS: workflow-compatible command ledger.
    router = router.merge(
        crate::pms_owner_write::command_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PMS_COMMAND_LEDGER_INVALID")?,
    );

    if pms_owner_write_enabled(
        config.is_test(),
        std::env::var_os("ERPX_BROWSER_SIMULATION_RUN_ID").is_some(),
    ) {
        let mut by_company: BTreeMap<String, DatabasePool> = BTreeMap::new();
        let mut holding_of: BTreeMap<String, HoldingId> = BTreeMap::new();
        let mut targets: Vec<(String, String, String, Arc<dyn crate::pms_owner_write::PmsOwnerWriteExecutor>)> =
            Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let pool = match config
                .resolved_scoped_product_database(&holding.registration.holding_id, "pms")
            {
                Ok(Some(_)) => holding_product_pools
                    .get(&(holding.registration.holding_id.clone(), "pms".to_owned()))
                    .cloned()
                    .ok_or("PRIVATE_API_PMS_OWNER_WRITE_INVALID")?,
                Ok(None) => pools[i + 1].clone(),
                Err(_) => return Err("PRIVATE_API_PMS_OWNER_WRITE_INVALID"),
            };
            let mut local: BTreeMap<String, DatabasePool> = BTreeMap::new();
            for company in config.holding_companies(&holding.registration.holding_id) {
                let company = company.as_str().to_owned();
                match holding_of.get(&company) {
                    Some(owner) if *owner != holding.registration.holding_id => {
                        return Err("PRIVATE_API_PMS_OWNER_WRITE_INVALID");
                    }
                    Some(_) => {}
                    None => {
                        holding_of.insert(company.clone(), holding.registration.holding_id.clone());
                        by_company.insert(company.clone(), pool.clone());
                    }
                }
                local.insert(company, pool.clone());
            }
            if !local.is_empty() {
                targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    Arc::new(crate::pms_owner_write::PmsOwnerWriteCompanyExecutor::new(local)),
                ));
            }
        }
        if !by_company.is_empty() {
            router = router.merge(
                crate::pms_owner_write::targets_router(targets)
                    .map_err(|_| "PRIVATE_API_PMS_OWNER_WRITE_INVALID")?,
            );
            let executor: Arc<dyn crate::pms_owner_write::PmsOwnerWriteExecutor> = Arc::new(
                crate::pms_owner_write::PmsOwnerWriteCompanyExecutor::new(by_company.clone()),
            );
            router = router.merge(
                crate::pms_owner_write::company_router(executor, by_company.keys().cloned().collect())
                    .map_err(|_| "PRIVATE_API_PMS_OWNER_WRITE_INVALID")?,
            );
        }
    }

    // Marketing: workflow-compatible native command commit.
    router = router.merge(
        erpx_marketing_server::public::native_commit_http::native_commit_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    erpx_marketing_server::public::native_commit_http::NativeCommitTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_marketing_server::public::native_commit_postgres::PgMarketingCommitBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SystemAccountClock),
                            ),
                        ),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MARKETING_NATIVE_COMMIT_INVALID")?,
    );

    // Support: ledger-only native workflow receipt. The caller verifies replay,
    // purchase and all guard effects; the owner stores the receipt/audit/outbox
    // in one serializable Holding unit with no business write.
    router = router.merge(
        erpx_support_server::public::native_command_http::native_support_command_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    erpx_support_server::public::native_command_http::NativeSupportCommandTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_support_server::public::native_command_pg::PgSupportNativeCommandBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SystemAccountClock),
                            ),
                        ),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_NATIVE_COMMAND_INVALID")?,
    );

    // Legal: ledger-only native workflow receipt. The caller verifies replay,
    // purchase and all guard effects; the owner stores the receipt/audit/outbox
    // in one serializable Holding unit with no business write.
    router = router.merge(
        erpx_legal_server::public::native_command_http::native_legal_command_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    erpx_legal_server::public::native_command_http::NativeLegalCommandTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_legal_server::public::native_command_pg::PgLegalNativeCommandBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SystemAccountClock),
                            ),
                        ),
                    }
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_LEGAL_NATIVE_COMMAND_INVALID")?,
    );

    // Platform Administration: native release command envelope.
    router = router.merge(
        erpx_platform_administration_server::public::release_command::native_release_command_router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PLATFORM_RELEASE_COMMAND_INVALID")?,
    );

    // Finance lane 6: chart-list read.
    router = router.merge(
        erpx_finance_server::public::native_lane_6::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_finance_server::public::native_lane_6::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_LANE6_INVALID")?,
    );

    // Legal: rule-impact read.
    router = router.merge(
        erpx_legal_server::public::native_rule_impact::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_legal_server::public::native_rule_impact::RuleImpactTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_LEGAL_RULE_IMPACT_INVALID")?,
    );

    // POS: room-charge reversal queue read.
    router = router.merge(
        erpx_pos_server::public::native_room_charges::router_for_holdings_with_actor(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pos_server::public::native_room_charges::RoomChargeTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            pos_actor.clone(),
        )
        .map_err(|_| "PRIVATE_API_POS_ROOM_CHARGES_INVALID")?,
    );

    // Commerce: order return-line read.
    router = router.merge(
        erpx_commerce_server::public::native_return_lines::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_commerce_server::public::native_return_lines::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_COMMERCE_RETURN_LINES_INVALID")?,
    );

    // Maintenance: eligible-owner option read.
    router = router.merge(
        erpx_maintenance_server::public::native_owner_options::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_maintenance_server::public::native_owner_options::OwnerOptionTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MAINTENANCE_OWNER_OPTIONS_INVALID")?,
    );

    // Agent: assistant source-reference read.
    router = router.merge(
        erpx_agent_server::public::native_assistant_sources::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_agent_server::public::native_assistant_sources::AssistantSourcesTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_AGENT_ASSISTANT_SOURCES_INVALID")?,
    );

    // Finance attachment-version guard/step were replaced by the single
    // whole-command binding route mounted with the Files command router.

    // Operations: routine-template list read.
    router = router.merge(
        erpx_operations_server::public::native_routines_read::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_operations_server::public::native_routines_read::TemplateReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_OPERATIONS_ROUTINES_INVALID")?,
    );

    // Ecommerce: checkout detail-link read.
    router = router.merge(
        erpx_ecommerce_server::public::native_detail_links::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_ecommerce_server::public::native_detail_links::DetailLinkTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ECOMMERCE_DETAIL_LINKS_INVALID")?,
    );

    // Brand: active Branch/Company management guards.
    router = router.merge(
        erpx_brand_server::public::native_lane_40::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_brand_server::public::native_lane_40::ManagementGuardTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_BRAND_LANE40_INVALID")?,
    );

    // Identity & Access lane 45: IAM session list read. The Account host reads
    // the same Control session table, so it selects the first Holding slug on
    // the Control pool while keeping an exact registered Host target.
    let mut lane45_targets: Vec<_> = config
        .holdings
        .iter()
        .map(|holding| {
            (
                erpx_identity_access_server::public::native_lane_45::LaneTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                },
                pools[0].clone(),
            )
        })
        .collect();
    if let Some(first) = config.holdings.first() {
        lane45_targets.push((
            erpx_identity_access_server::public::native_lane_45::LaneTarget {
                host: config.account_host().to_owned(),
                holding_slug: first.registration.slug.clone(),
            },
            pools[0].clone(),
        ));
    }
    router = router.merge(
        erpx_identity_access_server::public::native_lane_45::router_for_holdings(lane45_targets)
            .map_err(|_| "PRIVATE_API_IDENTITY_LANE45_INVALID")?,
    );

    // Organization: native draft read.
    router = router.merge(
        erpx_organization_server::public::native_draft_read::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_organization_server::public::native_draft_read::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ORGANIZATION_DRAFT_READ_INVALID")?,
    );

    // Field Service: part-reservation read, one pool per Holding.
    let field_targets = config
        .holdings
        .iter()
        .map(|holding| {
            erpx_field_service_server::public::reservation_part::FieldPartReservationTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                holding_id: holding.registration.holding_id.as_str().to_owned(),
                origin: format!("https://{}", holding.host),
            }
        })
        .collect();
    let field_store = std::sync::Arc::new(
        erpx_field_service_server::public::reservation_part::PgFieldPartReservationStore::for_holdings(
            config.holdings.iter().enumerate().map(|(i, holding)| {
                (holding.registration.holding_id.as_str().to_owned(), pools[i + 1].raw().clone())
            }),
        ),
    );
    router = router.merge(
        erpx_field_service_server::public::reservation_part::field_part_reservation_router(
            field_targets,
            field_store,
        )
        .map_err(|_| "PRIVATE_API_FIELD_RESERVATION_PART_INVALID")?,
    );

    // Manufacturing: production order event history.
    router = router.merge(
        erpx_manufacturing_server::public::order_events_http::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_manufacturing_server::public::order_events_http::OrderEventsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MANUFACTURING_ORDER_EVENTS_INVALID")?,
    );
    let mut manufacturing_posting_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding.registration.holding_id.clone(),
                (*config.account_policy()).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| "PRIVATE_API_MANUFACTURING_POSTING_SUBTREE_INVALID")?,
        );
        manufacturing_posting_targets.push(
            erpx_manufacturing_server::public::production_subtrees::PostingSubtreeTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                origin: format!("https://{}", holding.host),
                backend: crate::manufacturing_posting_setup::manufacturing_posting_subtree_backend(
                    pools[i + 1].clone(),
                    Arc::new(SystemAccountClock),
                    authorizer,
                    config.account_policy(),
                    holding.registration.holding_id.clone(),
                ),
            },
        );
    }
    router = router.merge(
        erpx_manufacturing_server::public::production_subtrees::posting_setup_subtree_router(
            manufacturing_posting_targets,
        )
        .map_err(|_| "PRIVATE_API_MANUFACTURING_POSTING_SUBTREE_INVALID")?,
    );

    // People & Payroll lane 10: active leave-policy settings read.
    router = router.merge(
        erpx_people_payroll_server::public::native_lane_10::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_lane_9::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_LEAVE_POLICIES_INVALID")?,
    );

    // Commerce: employee-request purchase-order scope read.
    router = router.merge(
        erpx_commerce_server::public::native_employee_request_order::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_commerce_server::public::native_employee_request_order::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_COMMERCE_EMPLOYEE_ORDER_INVALID")?,
    );

    // Finance lane 7: invoice list read.
    router = router.merge(
        erpx_finance_server::public::native_lane_7::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_finance_server::public::native_lane_7::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_FINANCE_LANE7_INVALID")?,
    );

    // Projects: member roster read.
    let mut project_member_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        project_member_targets.push(crate::project_members::target(
            holding.host.clone(),
            holding.registration.slug.clone(),
            pools[i + 1].clone(),
            config.account_policy(),
            Arc::new(crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders),
            Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_MEMBERS_INVALID")?,
            ),
            holding.registration.holding_id.clone(),
            Arc::new(config.holding_companies(&holding.registration.holding_id)),
        ));
    }
    router = router.merge(
        erpx_projects_server::public::project_members_http::project_members_router(
            project_member_targets,
        )
        .map_err(|_| "PRIVATE_API_PROJECTS_MEMBERS_INVALID")?,
    );

    // PMS: document entrypoint and related postings.
    router = router.merge(
        erpx_pms_server::public::native_documents::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pms_server::public::native_documents::DocumentTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PMS_DOCUMENTS_INVALID")?,
    );

    // Inventory: native stock-transfer detail.
    let mut transfer_detail_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let Ok(authorizer) = HoldingWorkAuthorizer::new(
            pools[0].clone(),
            pools[i + 1].clone(),
            holding.registration.holding_id.clone(),
            (*config.account_policy()).clone(),
            Arc::new(SystemAccountClock),
            config.configured_holdings(),
        ) else {
            continue;
        };
        let authorizer = Arc::new(authorizer);
        transfer_detail_targets.push((
            erpx_inventory_server::public::native_transfer_detail::TransferDetailTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
            },
            pools[i + 1].clone(),
            Arc::new(crate::private_development_api::InventoryReadAuthority::new(
                config.account_policy().clone(),
                authorizer,
                holding.registration.holding_id.clone(),
                Arc::new(crate::field_service_reservation_read_http::FieldServiceReadScopeHeaders),
                "inventory/transfer",
                "INVENTORY_TRANSFER_DETAIL_SCOPE_REQUIRED",
                "INVENTORY_TRANSFER_DETAIL_READ_UNAVAILABLE",
                "The native Inventory transfer detail reader is unavailable.",
            )) as Arc<dyn erpx_inventory_server::public::native_transfer_detail::TransferDetailAuthority>,
        ));
    }
    if !transfer_detail_targets.is_empty() {
        router = router.merge(
            erpx_inventory_server::public::native_transfer_detail::router_for_holdings_with_authority(
                transfer_detail_targets,
            )
            .map_err(|_| "PRIVATE_API_INVENTORY_TRANSFER_DETAIL_INVALID")?,
        );
    }

    // Maintenance: organization-node options.
    router = router.merge(
        erpx_maintenance_server::public::native_org_nodes::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_maintenance_server::public::native_org_nodes::OrgNodeTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_MAINTENANCE_ORG_NODES_INVALID")?,
    );

    // POS: customer search.
    router = router.merge(
        erpx_pos_server::public::native_customer_search::router_for_holdings_with_actor(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_pos_server::public::native_customer_search::CustomerSearchTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            pos_actor.clone(),
        )
        .map_err(|_| "PRIVATE_API_POS_CUSTOMER_SEARCH_INVALID")?,
    );

    // Operations: routine-template detail read.
    router = router.merge(
        erpx_operations_server::public::native_routines_detail_read::router_for_holdings_with_scope(
            config.holdings.iter().enumerate().map(|(i, holding)| (
                erpx_operations_server::public::native_routines_detail_read::TemplateDetailTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                },
                pools[i + 1].clone(),
            )).collect(),
            Arc::new(RoutineTemplateVisibilityScope),
        ).map_err(|_| "PRIVATE_API_OPERATIONS_ROUTINE_DETAIL_INVALID")?,
    );

    // Quality: executive inspection evidence search.
    let mut evidence_authorities = BTreeMap::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        evidence_authorities.insert(
            (
                holding.host.clone(),
                holding.registration.slug.clone(),
            ),
            (
                Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.account_policy()).clone(),
                        Arc::new(SystemAccountClock),
                        config.configured_holdings(),
                    )
                    .map_err(|_| "PRIVATE_API_QUALITY_EVIDENCE_INVALID")?,
                ),
                holding.registration.holding_id.clone(),
            ),
        );
    }
    router = router.merge(
        erpx_quality_server::public::quality_evidence::router_for_holdings_with_actor(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_quality_server::public::quality_evidence::QualityEvidenceTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            Arc::new(QualityEvidenceActorPortImpl {
                policy: config.account_policy(),
                targets: evidence_authorities,
            }),
        )
        .map_err(|_| "PRIVATE_API_QUALITY_EVIDENCE_INVALID")?,
    );

    // Quality: committed native read (alert hold id, hold/spec existence probes).
    router = router.merge(
        erpx_quality_server::public::native_quality_read::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_quality_server::public::native_quality_read::NativeQualityReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_QUALITY_NATIVE_READ_INVALID")?,
    );

    // Legal wf3a13 system planner: holdings/companies are only route keys; the
    // caller executes the returned statement on its own Holding unit.
    router = router.merge(
        crate::legal_wave3::legal_wave3_system(
            Arc::new(crate::legal_wave3::LegalWave3Planner),
            config
                .holdings
                .iter()
                .map(|holding| holding.registration.holding_id.as_str().to_owned())
                .collect(),
            Vec::new(),
        )
        .map_err(|_| "PRIVATE_API_LEGAL_WAVE3_SYSTEM_INVALID")?,
    );

    // Legal: processing-status read.
    router = router.merge(
        erpx_legal_server::public::native_processing_status::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                erpx_legal_server::public::native_processing_status::ProcessingStatusTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                },
                pools[i + 1].clone(),
            )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_LEGAL_PROCESSING_STATUS_INVALID")?,
    );

    // Talent: executive evidence point read.
    router = router.merge(
        erpx_talent_server::public::native_talent_evidence::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_talent_server::public::native_talent_evidence::TalentEvidenceTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_TALENT_EVIDENCE_INVALID")?,
    );

    // Identity & Access lane 46: directory connection by id.
    router = router.merge(
        erpx_identity_access_server::public::native_lane_46::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_identity_access_server::public::native_lane_46::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_IDENTITY_LANE46_INVALID")?,
    );

    // Organization: Company setup-acceptance read.
    router = router.merge(
        erpx_organization_server::public::native_acceptance_read::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_organization_server::public::native_acceptance_read::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ORGANIZATION_ACCEPTANCE_INVALID")?,
    );

    // Organization: business-readiness read.
    router = router.merge(
        erpx_organization_server::public::native_r3_business_readiness::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                erpx_organization_server::public::native_r3_business_readiness::LaneTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                },
                pools[i + 1].clone(),
            )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_ORGANIZATION_BUSINESS_READINESS_INVALID")?,
    );

    // People & Payroll: project worker-startup people options.
    let mut worker_people_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let Some(company) = config.holding_company(&holding.registration.holding_id) else {
            continue;
        };
        let company = CompanyId::new(&company)
            .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_WORKER_PEOPLE_INVALID")?;
        #[cfg(feature = "existing-business")]
        let authority: Arc<
            dyn erpx_people_payroll_server::public::native_r3_project_worker_startup::WorkerStartupAuthority,
        > = Arc::new(crate::private_development_api::ProjectWorkerStartupBackend {
            policy: config.account_policy(),
            authorizer: Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_WORKER_PEOPLE_INVALID")?,
            ),
            holding_id: holding.registration.holding_id.clone(),
            company,
        });
        #[cfg(not(feature = "existing-business"))]
        {
            let _ = &company;
        }
        #[cfg(not(feature = "existing-business"))]
        let authority: Arc<
            dyn erpx_people_payroll_server::public::native_r3_project_worker_startup::WorkerStartupAuthority,
        > = Arc::new(
            erpx_people_payroll_server::public::native_r3_project_worker_startup::UnconfiguredWorkerStartupAuthority,
        );
        worker_people_targets.push((
            erpx_people_payroll_server::public::native_r3_worker_people_options::WorkerPeopleOptionsTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
            },
            Arc::new(
                erpx_people_payroll_server::public::native_r3_worker_people_options::PgWorkerPeopleOptionsRead::new(
                    pools[i + 1].clone(),
                ),
            ) as Arc<
                dyn erpx_people_payroll_server::public::native_r3_worker_people_options::WorkerPeopleOptionsRead,
            >,
            authority,
        ));
    }
    router = router.merge(
        erpx_people_payroll_server::public::native_r3_worker_people_options::router_with_authority(
            worker_people_targets,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_WORKER_PEOPLE_INVALID")?,
    );

    {
        let mut learning_worker_startup_targets = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(company) = config.holding_company(&holding.registration.holding_id) else {
                continue;
            };
            let company = CompanyId::new(&company)
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_INVALID")?;
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_INVALID")?,
            );
            let holding_id = holding.registration.holding_id.as_str().to_owned();
            let pool_backend = Arc::new(
                erpx_people_payroll_server::public::native_r3_learning_worker_startup::PgWsPoolBackend::new(
                    pools[i + 1].clone(),
                    pools[0].clone(),
                    erpx_commercial_server::public::purchases::current_package_catalogue()
                        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_INVALID")?,
                    holding_id.clone(),
                ),
            );
            let engine: Arc<
                dyn erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupEnginePort,
            > = Arc::new(LearningWorkerStartupTxEngine {
                pool: pools[i + 1].clone(),
                control_pool: pools[0].clone(),
                catalogue: Arc::new(
                    erpx_commercial_server::public::purchases::current_package_catalogue()
                        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_INVALID")?,
                ),
                holding_id,
                pool_backend,
            });
            let authority: Arc<
                dyn erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority,
            > = Arc::new(LearningWorkerStartupBackend {
                policy: config.account_policy(),
                authorizer,
                holding_id: holding.registration.holding_id.clone(),
                company,
                module: Some("people_payroll".into()),
            });
            learning_worker_startup_targets.push((
                erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                },
                erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupPorts::with_pg(
                    pools[i + 1].clone(),
                    engine,
                ),
                authority,
            ));
        }
        if !learning_worker_startup_targets.is_empty() {
            router = router.merge(
                erpx_people_payroll_server::public::native_r3_learning_worker_startup::router_with_authority(
                    learning_worker_startup_targets,
                )
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_INVALID")?,
            );
        }
    }

    // Inventory: POS initial physical stock detail read.
    if !config.inventory_availability_enabled() {
        let mut pos_initial_stock_detail_targets = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_INVENTORY_INITIAL_STOCK_DETAIL_INVALID")?,
            );
            let authority: Arc<
                dyn erpx_inventory_server::public::native_r3_initial_stock_detail::InitialStockDetailAuthority,
            > = Arc::new(PosInitialStockDetailAuthority::new(
                config.account_policy(),
                authorizer,
                holding.registration.holding_id.clone(),
            ));
            pos_initial_stock_detail_targets.push((
                erpx_inventory_server::public::native_r3_initial_stock_detail::DetailTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                },
                pools[i + 1].clone(),
                authority,
            ));
        }
        if !pos_initial_stock_detail_targets.is_empty() {
            router = router.merge(
                erpx_inventory_server::public::native_r3_initial_stock_detail::router_for_holdings(
                    pos_initial_stock_detail_targets,
                )
                .map_err(|_| "PRIVATE_API_INVENTORY_INITIAL_STOCK_DETAIL_INVALID")?,
            );
        }
    }

    // These Operations lanes require a Company scope. Session-only deployments
    // have no targets, so their routes stay absent.
    let operations_targets: Vec<_> = config
        .holdings
        .iter()
        .enumerate()
        .filter_map(|(index, holding)| {
            config
                .holding_company(&holding.registration.holding_id)
                .map(|company| (index, holding, company))
        })
        .collect();
    if !operations_targets.is_empty() {
        use erpx_operations_server::public::{
            native_r3_handover_ack, native_r3_handover_ack_write, native_staff_settings,
        };

        router = router.merge(
            native_r3_handover_ack::router_for_holdings(
                operations_targets
                    .iter()
                    .map(|(index, holding, company)| {
                        (
                            native_r3_handover_ack::AckTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                company_id: company.clone(),
                            },
                            pools[*index + 1].clone(),
                        )
                    })
                    .collect(),
            )
            .map_err(|_| "PRIVATE_API_OPERATIONS_HANDOVER_ACK_INVALID")?,
        );

        // The writer and command ledger use the same registered Holding pool.
        router = router.merge(
            native_r3_handover_ack_write::router_for_holdings(
                operations_targets
                    .iter()
                    .map(|(index, holding, company)| {
                        (
                            native_r3_handover_ack_write::AckWriteTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                company_id: company.clone(),
                                origin: format!("https://{}", holding.host),
                            },
                            pools[*index + 1].clone(),
                        )
                    })
                    .collect(),
                Arc::new(
                    crate::operations::native_handover_ack::PgAckCommandLedger::new(
                        operations_targets.iter().map(|(index, holding, company)| {
                            (
                                (company.clone(), holding.registration.slug.clone()),
                                pools[*index + 1].clone(),
                            )
                        }),
                    ),
                ),
            )
            .map_err(|_| "PRIVATE_API_OPERATIONS_HANDOVER_ACK_WRITE_INVALID")?,
        );

        let mut staff_settings_targets = Vec::new();
        let mut staff_settings_authorities = Vec::new();
        for (index, holding, company) in operations_targets {
            let company = CompanyId::new(company)
                .map_err(|_| "PRIVATE_API_OPERATIONS_STAFF_SETTINGS_INVALID")?;
            let policy = config.account_policy();
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*policy).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_OPERATIONS_STAFF_SETTINGS_INVALID")?,
            );
            let key = (holding.host.clone(), holding.registration.slug.clone());
            staff_settings_targets.push((
                native_staff_settings::StaffSettingsTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                },
                pools[index + 1].clone(),
            ));
            staff_settings_authorities.push((
                key,
                authorizer,
                policy,
                holding.registration.holding_id.clone(),
                company,
            ));
        }
        router = router.merge(
            native_staff_settings::router_for_holdings_with_organization(
                staff_settings_targets,
                Arc::new(crate::staff_settings::StaffSettingsAuthorityImpl::new(
                    staff_settings_authorities,
                )),
                Arc::new(crate::staff_settings::OrganizationStaffSettingsPort),
            )
            .map_err(|_| "PRIVATE_API_OPERATIONS_STAFF_SETTINGS_INVALID")?,
        );
    }

    // Operations: native guided-intake GET/POST. One serializable Holding unit
    // per request carries authority, provider, reservation and completion.
    if let Some(authority) = crate::guided_intake::authority(config, pools[0].clone(), &pools[1..])?
    {
        router = router.merge(
            authority
                .router()
                .map_err(|_| "PRIVATE_API_OPERATIONS_GUIDED_INTAKE_INVALID")?,
        );
    }

    // Agent: native assistant GET/POST on the exact retained public path
    // (N166). Authority, governance and turn SQL stay in the Agent owner.
    router = crate::assistant::mount(router, config, pools)?;

    // People & Payroll: ledger-preserving native command router. The owner
    // executes the allow-listed statement in the Holding unit; this composition
    // backend writes the correlated receipt/audit/outbox in the Control unit.
    // One router carries every Holding target so the path pattern is registered
    // once.
    router = router.merge(
        crate::people_payroll_axum_wave4::people_payroll_native_router_for_targets(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(crate::people_payroll_axum_wave4::PeoplePayrollNativeBackend::new(
                            pools[i + 1].clone(),
                            pools[0].clone(),
                            Arc::new(SystemAccountClock),
                        )) as Arc<dyn erpx_people_payroll_server::public::native_command_http::NativeCommandHttpBackend>,
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_NATIVE_COMMAND_INVALID")?,
    );

    // PMS: hospitality setup properties read.
    router = router.merge(
        erpx_pms_server::public::native_r3_hospitality_setup_properties::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                erpx_pms_server::public::native_r3_hospitality_setup_properties::LaneTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                },
                pools[i + 1].clone(),
            )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PMS_HOSPITALITY_SETUP_PROPERTIES_INVALID")?,
    );

    // Billing R3: platform target + Holding forecast (authority-preserving slice).
    router = crate::billing_r3::mount(router, config, pools)?;

    // People & Payroll L02: leave summary + leave-request owner routes.
    router = crate::leave_r3::mount(router, config, pools)?;

    // People & Payroll: native expenses owner routes (OC596 bridges).
    router = crate::expenses_r3::mount(router, config, pools)?;

    // People & Payroll: native overtime reads (real Pg) + commands
    // (root create bound to Pg, gateway-pinned; command/eligibility arms
    // fail-closed until slices C/D land; see overtime_r3).
    router = crate::overtime_r3::mount(router, config, pools)?;

    // People & Payroll: people-core reads, DORMANT (no gateway pins).
    // pg_ports wires the same-owner subset; leave_administration stays None
    // until composition supplies the TS company-authority + purchase wrapper
    // (r11w03 gate), so leave/calendars keep failing closed 503.
    router = router.merge(
        erpx_people_payroll_server::public::native_r3_people_core::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    let ports = Arc::new(
                        erpx_people_payroll_server::public::native_r3_people_core::PeopleCorePorts {
                            leave_administration: None,
                            ..erpx_people_payroll_server::public::native_r3_people_core::pg_ports(
                                pools[i + 1].clone(),
                            )
                        },
                    );
                    erpx_people_payroll_server::public::native_r3_people_core::PeopleCoreTarget::new(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(
                            erpx_people_payroll_server::public::native_r3_people_core::PgPeopleCoreRead::new(
                                pools[i + 1].clone(),
                            ),
                        ),
                    )
                    .with_ports(ports)
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_CORE_CONFIGURATION_INVALID")?,
    );

    // People & Payroll: roster GET|POST owner routes (r15w12 ports;
    // purchase boundary unbound in shadow/enforced modes, waiver in register).
    router = router.merge(
        erpx_people_payroll_server::public::native_r3_roster::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_roster::RosterTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        erpx_people_payroll_server::public::native_r3_roster::pg_roster_ports(
                            pools[i + 1].clone(),
                        ),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_ROSTER_CONFIGURATION_INVALID")?,
    );

    // People & Payroll: hire-handoffs pay-groups GET|POST consolidated
    // owner routes (r15w17; people-core duplicate GET removed).
    router = router.merge(
        erpx_people_payroll_server::public::native_r3_hire_pay_groups::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_hire_pay_groups::Target {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        erpx_people_payroll_server::public::native_r3_hire_pay_groups::HirePayGroupsPorts::with_production_pg(
                            pools[i + 1].clone(),
                        ),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_HIRE_PAY_GROUPS_CONFIGURATION_INVALID")?,
    );

    // Files R3: sanitization attestation (authority-hardened per attestation-w25.md §6).
    router = crate::attestation_r3::mount(router, config, pools)?;

    // Files: media-publications GET/POST root (per-Holding publishers;
    // fails closed unmounted when MinIO env is unavailable).
    router = crate::media_r3::mount_publications(router, config, pools)?;

    // Files: public publication content bytes (N491 prep; fails closed
    // unmounted when MinIO env is unavailable).
    router = crate::media_r3::mount_public_content(router, config, pools)?;

    // Files R3: media commands + profile-media byte read + assistant GET.
    // Full-coverage assistant backends are registered in `assistant::mount`
    // (run above); without registration only the assistant GET stays
    // unmounted here and every mount error fails boot. Partial coverage
    // keeps the assistant GET in `assistant::mount`; TS serves the rest.
    router = crate::media_r3::mount(router, config, pools)?;

    // Account R3: Holding-host account preferences read+write (Control pool).
    router = crate::account_r3::mount(router, config, pools)?;

    // PMS night audit: day-close command (`night.start`/`night.resume`/
    // `night.step`; the owner application keeps `night.step` worker-only).
    // One target per Holding with an explicit Company, built like the
    // sibling PMS subpath backends in `private_development_api`.
    let mut night_audit_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let Some(company) = config.holding_company(&holding.registration.holding_id) else {
            continue;
        };
        let company =
            CompanyId::new(&company).map_err(|_| "PRIVATE_API_PMS_NIGHT_AUDIT_INVALID")?;
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding.registration.holding_id.clone(),
                (*config.account_policy()).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| "PRIVATE_API_PMS_NIGHT_AUDIT_INVALID")?,
        );
        let mut service = crate::pms::PmsService::new(
            authorizer,
            crate::pms::PmsConfiguration::new(holding.registration.holding_id.clone(), company),
            Arc::new(SystemAccountClock),
        );
        if let Some(booking_mail) =
            crate::pms::PmsService::<SystemAccountClock>::booking_mail_config(format!(
                "https://{}",
                holding.host
            ))
        {
            service = service.with_booking_mail_config(booking_mail);
        }
        let mut service = service.with_pool(pools[i + 1].clone());
        match config.resolved_scoped_product_database(&holding.registration.holding_id, "pos") {
            Ok(Some(_)) => {
                let pos_pool = holding_product_pools
                    .get(&(
                        holding.registration.holding_id.clone(),
                        "pos".to_owned(),
                    ))
                    .cloned()
                    .ok_or("PRIVATE_API_PMS_NIGHT_AUDIT_INVALID")?;
                service = service.with_pos_pool(pos_pool);
            }
            Ok(None) => {}
            Err(_) => return Err("PRIVATE_API_PMS_NIGHT_AUDIT_INVALID"),
        }
        night_audit_targets.push(
            erpx_pms_server::public::night_audit::PmsNightAuditHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                origin: format!("https://{}", holding.host),
                backend: Arc::new(crate::pms::PmsBackend::new(
                    config.account_policy(),
                    Arc::new(crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders),
                    Arc::new(service),
                )),
            },
        );
    }
    if !night_audit_targets.is_empty() {
        router = router.merge(
            erpx_pms_server::public::night_audit::pms_night_audit_router(night_audit_targets)
                .map_err(|_| "PRIVATE_API_PMS_NIGHT_AUDIT_INVALID")?,
        );
    }

    // PMS R3: hospitality setup aggregate read (r15w30).
    {
        let mut setup_targets = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(company) = config.holding_company(&holding.registration.holding_id) else {
                continue;
            };
            let company = CompanyId::new(&company)
                .map_err(|_| "PRIVATE_API_PMS_HOSPITALITY_SETUP_INVALID")?;
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.account_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    config.configured_holdings(),
                )
                .map_err(|_| "PRIVATE_API_PMS_HOSPITALITY_SETUP_INVALID")?,
            );
            let resolver = Arc::new(HospitalitySetupResolver {
                policy: config.account_policy(),
                authorizer,
                holding_id: holding.registration.holding_id.clone(),
                company,
            });
            setup_targets.push(
                erpx_pms_server::public::native_r3_hospitality_setup::HospitalitySetupR3Target::over_pool_wrapped(
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    pools[i + 1].clone(),
                    resolver,
                    Some(Arc::new(
                        |data: &mut serde_json::Value| {
                            erpx_work_projection_server::public::destination_links::canonical_destination_links(data)
                        },
                    )),
                ),
            );
        }
        if !setup_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::native_r3_hospitality_setup::hospitality_setup_r3_router(
                    setup_targets,
                )
                .map_err(|_| "PRIVATE_API_PMS_HOSPITALITY_SETUP_INVALID")?,
            );
        }
    }

    router = mount_payroll_tail_reads(
        router,
        config,
        pools,
        Arc::new(crate::people_ports::FailClosedPayrollFileRead),
    )?;
    router = mount_payroll_money_reads(router, config, pools)?;
    router = mount_payroll_deferred(router, config, pools, &|i| {
        crate::people_ports::payroll_composition_ports(
            &pools[i + 1],
            payroll_holding_company(config, i),
        )
    })?;
    router = mount_people_country_packs(router, config, pools)?;
    router = mount_people_catchall_reads(router, config, pools)?;
    router = mount_payroll_run_writes(router, config, pools, &|i| {
        crate::people_ports::payroll_run_write_ports(
            &pools[i + 1],
            payroll_holding_company(config, i),
        )
    })?;
    router = mount_people_lifecycle_writes(
        router,
        config,
        pools,
        Arc::new(crate::people_ports::FailClosedOrgGuardWrites),
    )?;
    router = mount_people_lifecycle_cases(
        router,
        config,
        pools,
        Arc::new(crate::people_ports::FailClosedOrgGuardCases),
        Arc::new(crate::people_ports::FailClosedStaffOrgCases),
        Arc::new(crate::people_ports::FailClosedNotificationCases),
        Arc::new(crate::people_ports::FailClosedCalendarTaskCases),
    )?;
    router = mount_people_hire_consume(
        router,
        config,
        pools,
        Arc::new(crate::people_ports::FailClosedHireMoney),
        Arc::new(crate::people_ports::FailClosedHireBoundary),
    )?;
    router = mount_people_core_writes(router, config, pools)?;
    router = mount_people_time_entries(
        router, config, pools,
        Arc::new(erpx_people_payroll_server::public::native_r3_people_time_entries::FailClosedAttachments),
    )?;
    router = mount_payroll_recoveries(
        router,
        config,
        pools,
        Arc::new(erpx_people_payroll_server::public::native_r3_payroll_recoveries::FailClosedMoney),
        Arc::new(
            erpx_people_payroll_server::public::native_r3_payroll_recoveries::FailClosedJournal,
        ),
        Arc::new(
            erpx_people_payroll_server::public::native_r3_payroll_recoveries::FailClosedModule,
        ),
    )?;
    router = mount_people_org_writes(router, config, pools)?;
    router = mount_people_directory_access(
        router, config, pools,
        Arc::new(erpx_people_payroll_server::public::native_r3_people_directory_access::FailClosedGrant),
        Arc::new(erpx_people_payroll_server::public::native_r3_people_directory_access::FailClosedRevoke),
        Arc::new(erpx_people_payroll_server::public::native_r3_people_directory_access::FailClosedFreshMfa),
        Arc::new(erpx_people_payroll_server::public::native_r3_people_directory_access::FailClosedToken),
        Arc::new(erpx_people_payroll_server::public::native_r3_people_directory_access::FailClosedPropose),
    )?;
    router = mount_people_org_drafts(
        router,
        config,
        pools,
        Arc::new(
            erpx_people_payroll_server::public::native_r3_people_org_drafts::FailClosedRelocation,
        ),
        Arc::new(erpx_people_payroll_server::public::native_r3_people_org_drafts::FailClosedGpo),
        Arc::new(
            erpx_people_payroll_server::public::native_r3_people_org_drafts::FailClosedCancelLegacy,
        ),
    )?;
    router = mount_payroll_account_mappings(router, config, pools)?;
    router = mount_payroll_advances(
        router,
        config,
        pools,
        Arc::new(
            erpx_people_payroll_server::public::native_r3_payroll_advances::FailClosedAdvanceNotice,
        ),
    )?;
    router = mount_payment_batches(
        router,
        config,
        pools,
        Arc::new(erpx_people_payroll_server::public::native_r3_payment_batches::FailClosedJournal),
        Arc::new(erpx_people_payroll_server::public::native_r3_payment_batches::FailClosedFile),
        Arc::new(
            erpx_people_payroll_server::public::native_r3_payment_batches::FailClosedStatutory,
        ),
        Arc::new(
            erpx_people_payroll_server::public::native_r3_payment_batches::FailClosedFinanceStmts,
        ),
    )?;
    router = mount_payroll_other_remittances(
        router, config, pools,
        Arc::new(erpx_people_payroll_server::public::native_r3_payroll_other_remittances::FailClosedJournal),
        Arc::new(erpx_people_payroll_server::public::native_r3_payroll_other_remittances::FailClosedMoney),
        Arc::new(erpx_people_payroll_server::public::native_r3_payroll_other_remittances::FailClosedBank),
        Arc::new(erpx_people_payroll_server::public::native_r3_payroll_other_remittances::FailClosedStatutory),
        Arc::new(erpx_people_payroll_server::public::native_r3_payroll_other_remittances::FailClosedModule),
    )?;
    router = mount_people_lifecycle_extras(
        router,
        config,
        pools,
        Arc::new(crate::people_ports::FailClosedTemplateAttributes),
        Arc::new(crate::people_ports::FailClosedIamReview),
        Arc::new(crate::people_ports::FailClosedExtrasFreshMfa),
        Arc::new(crate::people_ports::FailClosedLifecycleReadiness),
        Arc::new(crate::people_ports::FailClosedThaiPack),
    )?;
    router = mount_payroll_posting_prerequisites(
        router,
        config,
        pools,
        erpx_people_payroll_server::public::native_r3_payroll_posting_prerequisites::PostingPorts::default(),
    )?;
    router = mount_people_lifecycle_read(router, config, pools)?;
    router = mount_people_org_readiness(router, config, pools)?;
    Ok(router)
}

/// PMS hospitality-setup actor resolver (r15w30): Account proof ->
/// sealed work context -> `SetupActorFacts` -> `mint_actor`. Read-only;
/// source preparation is a no-op (facts reads take no authority locks).
struct HospitalitySetupResolver {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    company: CompanyId,
}

#[derive(Clone, Copy)]
struct HospitalitySetupSources;

impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for HospitalitySetupSources
{
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut sqlx::PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

fn hospitality_setup_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "PMS_SETUP_UNAVAILABLE",
            "The hospitality setup service is unavailable.",
        ),
    }
}

impl erpx_pms_server::public::native_r3_hospitality_setup::SetupActorResolver
    for HospitalitySetupResolver
{
    fn resolve<'a>(
        &'a self,
        request: &'a erpx_pms_server::public::native_r3_hospitality_setup::HospitalitySetupHttpRequest<'a>,
    ) -> erpx_pms_server::public::native_r3_hospitality_setup::SetupActorFuture<'a> {
        use crate::http_scope::BusinessScopeSlugs;
        Box::pin(async move {
            let inbound = erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
                &self.policy,
                request.headers,
            )?;
            if !matches!(
                inbound.audience(),
                erpx_identity_access_server::public::RequestAudience::Holding { .. }
            ) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) =
                crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders
                    .slugs(request.headers)?;
            let holding = self.holding_id.clone();
            let company = self.company.clone();
            let facts = self
                .authorizer
                .execute_with_sources(
                    request.host,
                    inbound.into_proof(),
                    erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest {
                        company_id: self.company.clone(),
                        branch_slug: branch,
                        department_slug: department,
                        expected: None,
                        mutation: false,
                    },
                    erpx_identity_access_server::public::effective_authority::WorkAuthorizationRequest {
                        permission: "pms.configure".into(),
                        module: Some("pms".into()),
                        destination: "pms".into(),
                        api: true,
                    },
                    HospitalitySetupSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "PMS_SETUP_SCOPE_REQUIRED",
                                    "Choose the current authorized Company workspace.",
                                )
                                .into());
                            }
                            let workspace = current.selection().workspace();
                            Ok(
                                erpx_pms_server::public::native_r3_hospitality_setup::SetupActorFacts {
                                    holding_id: current.holding_id().as_str().to_owned(),
                                    company_id: workspace.company_id.as_str().to_owned(),
                                    branch_id: workspace
                                        .branch_id
                                        .as_ref()
                                        .map(|value| value.as_str().to_owned()),
                                    department_id: workspace
                                        .department_id
                                        .as_ref()
                                        .map(|value| value.as_str().to_owned()),
                                    beta: current.beta(),
                                    permissions: current
                                        .command_iam_metadata()
                                        .permissions
                                        .clone(),
                                    expires_at_ms: current.expires_at(),
                                },
                            )
                        })
                    },
                )
                .await
                .map_err(hospitality_setup_business)?;
            erpx_pms_server::public::native_r3_hospitality_setup::mint_actor(
                self.holding_id.as_str(),
                self.company.as_str(),
                facts,
                erpx_pms_server::public::native_r3_hospitality_setup::system_now_ms(),
            )
        })
    }
}

struct QualityEvidenceActorPortImpl {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
}

fn quality_evidence_actor_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_EVIDENCE_ACTOR_UNAVAILABLE",
        "The native Quality evidence actor is unavailable.",
    )
}

fn quality_evidence_actor_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "QUALITY_EVIDENCE_ACTOR_UNAUTHENTICATED",
        "Use an authorized Quality assignment.",
    )
}

impl erpx_quality_server::public::quality_evidence::QualityEvidenceActorPort
    for QualityEvidenceActorPortImpl
{
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> erpx_quality_server::public::quality_evidence::QualityEvidenceActorFuture<'a> {
        Box::pin(async move {
            let (authorizer, holding_id) = self
                .targets
                .get(&(host.to_owned(), holding_slug.to_owned()))
                .ok_or_else(quality_evidence_actor_unavailable)?;
            let company_name = erpx_platform_runtime_server::public::http_support::HeaderName::from_static(
                "x-erpx-context-company",
            );
            let mut companies = headers.get_all(company_name).iter();
            let company = companies
                .next()
                .ok_or_else(quality_evidence_actor_unauthenticated)?;
            if companies.next().is_some() {
                return Err(quality_evidence_actor_unauthenticated());
            }
            let company = company
                .to_str()
                .map_err(|_| quality_evidence_actor_unauthenticated())?
                .to_owned();
            if company.is_empty()
                || company.chars().count() > 200
                || !company.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
                })
            {
                return Err(quality_evidence_actor_unauthenticated());
            }
            let inbound =
                erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
                    &self.policy,
                    headers,
                )?;
            if !matches!(
                inbound.audience(),
                erpx_identity_access_server::public::RequestAudience::Holding { .. }
            ) {
                return Err(quality_evidence_actor_unauthenticated());
            }
            let holding = holding_id.clone();
            let claimed = company.clone();
            authorizer
                .execute(
                    host,
                    inbound.into_proof(),
                    erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest {
                        company_id: CompanyId::new(company)?,
                        branch_slug: None,
                        department_slug: None,
                        expected: None,
                        mutation: false,
                    },
                    erpx_identity_access_server::public::effective_authority::WorkAuthorizationRequest {
                        permission: "quality.read".into(),
                        module: Some("quality".into()),
                        destination: "quality".into(),
                        api: true,
                    },
                    move |_connection, current| {
                        let holding = holding.clone();
                        let claimed = claimed.clone();
                        Box::pin(async move {
                            let workspace = current.selection().workspace();
                            if current.holding_id() != &holding
                                || workspace.company_id.as_str() != claimed
                            {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "QUALITY_EVIDENCE_SCOPE_REQUIRED",
                                    "Choose the current authorized Company workspace.",
                                )
                                .into());
                            }
                            Ok(erpx_quality_server::public::quality_read::QualityActor {
                                user_id: current.user_id().clone(),
                                company_id: workspace.company_id.clone(),
                                branch_id: workspace.branch_id.clone(),
                                department_id: workspace.department_id.clone(),
                                permissions: current.command_iam_metadata().permissions.clone(),
                            })
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => quality_evidence_actor_unavailable(),
                })
        })
    }
}

struct WorkflowNativeCommandBackend {
    pool: DatabasePool,
}

impl WorkflowNativeCommandBackend {
    fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn workflow_native_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "WORKFLOW_NATIVE_COMMAND_INVALID",
        "Use one bounded native Workflow command.",
    )
}

fn workflow_native_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_NATIVE_COMMAND_UNAVAILABLE",
        "The native Workflow command is unavailable.",
    )
}

fn workflow_native_header<'a>(
    headers: &'a HeaderMap,
    name: &str,
) -> Result<&'a str, BusinessError> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .ok_or_else(workflow_native_invalid)
}

impl erpx_workflow_server::public::native_command::NativeCommandHttpBackend
    for WorkflowNativeCommandBackend
{
    fn execute<'a>(
        &'a self,
        request: erpx_workflow_server::public::native_command::NativeCommandHttpRequest<'a>,
    ) -> erpx_workflow_server::public::native_command::NativeCommandHttpFuture<'a> {
        use erpx_workflow_server::public::commands::{
            CommandActor, CommandField, WorkAuthority,
        };
        Box::pin(async move {
            let company = workflow_native_header(request.headers, "x-erpx-context-company")?;
            let user = workflow_native_header(request.headers, "x-erpx-context-user")?;
            let assignment =
                workflow_native_header(request.headers, "x-erpx-context-assignment")?;
            let role = workflow_native_header(request.headers, "x-erpx-context-role")?;
            let branch = workflow_native_header(request.headers, "x-erpx-context-branch-id")?;
            let department =
                workflow_native_header(request.headers, "x-erpx-context-department-id")?;
            let optional_header = |name: &str| {
                request
                    .headers
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
            };
            let scope_kind = optional_header("x-erpx-context-scope-kind")
                .unwrap_or_else(|| "holding".to_owned());
            let scope_node = optional_header("x-erpx-context-scope-node");
            let authority = match (
                optional_header("x-erpx-context-session"),
                optional_header("x-erpx-context-revision"),
                optional_header("x-erpx-context-assignment-version"),
            ) {
                (Some(session_id), Some(revision), Some(assignment_version)) => {
                    CommandField::Value(WorkAuthority {
                        session_id,
                        revision: revision
                            .parse()
                            .map_err(|_| workflow_native_invalid())?,
                        assignment_version: assignment_version
                            .parse()
                            .map_err(|_| workflow_native_invalid())?,
                    })
                }
                (None, None, None) => CommandField::Omitted,
                _ => return Err(workflow_native_invalid()),
            };
            let field = |value: &str| {
                if value == "-" {
                    CommandField::Null
                } else {
                    CommandField::Value(value.to_owned())
                }
            };
            let actor = CommandActor {
                user_id: UserId::new(user.to_owned()).map_err(|_| workflow_native_invalid())?,
                assignment_id: AssignmentId::new(assignment.to_owned())
                    .map_err(|_| workflow_native_invalid())?,
                role: role.to_owned(),
                company_id: CompanyId::new(company.to_owned())
                    .map_err(|_| workflow_native_invalid())?,
                branch_id: field(branch),
                department_id: field(department),
                authority,
                iam: CommandField::Omitted,
                assignment_scope_kind: scope_kind,
                assignment_scope_node_id: scope_node,
            };
            let command = request.command.clone();
            let key = request.key.as_str().to_owned();
            let now = if request.command.now > 0 {
                request.command.now
            } else {
                SystemAccountClock.now().get()
            };
            let pool = self.pool.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    let key = key.clone();
                    let actor = actor.clone();
                    Box::pin(async move {
                        erpx_workflow_server::public::native_command::execute_native_command(
                            connection, &command, &key, &actor, now,
                        )
                        .await
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => workflow_native_unavailable(),
                })
        })
    }
}

pub fn mount_payroll_tail_reads(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    payroll_file_read: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payroll_tail_reads::PayrollFileRead,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_payroll_tail_reads::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payroll_tail_reads::TailReadsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                        payroll_file_read.clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_TAIL_READS_INVALID")?,
    ))
}

fn payroll_holding_company(
    config: &DevelopmentApiConfiguration,
    i: usize,
) -> Option<CompanyId> {
    let holding = &config.holdings[i];
    let company = config.holding_company(&holding.registration.holding_id)?;
    CompanyId::new(&company).ok()
}

#[cfg(feature = "existing-business")]
fn payroll_stamp_gates(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<crate::private_development_api::PayrollStampGates, &'static str> {
    let mut gates = BTreeMap::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let Some(company) = payroll_holding_company(config, i) else {
            continue;
        };
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding.registration.holding_id.clone(),
                (*config.account_policy()).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_STAMP_INVALID")?,
        );
        if gates
            .insert(
                (holding.host.clone(), holding.registration.slug.clone()),
                Arc::new(crate::private_development_api::PayrollStampGate::new(
                    authorizer,
                    config.account_policy(),
                    Arc::new(crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders),
                    holding.registration.holding_id.clone(),
                    company,
                )),
            )
            .is_some()
        {
            return Err("PRIVATE_API_PEOPLE_PAYROLL_STAMP_INVALID");
        }
    }
    Ok(Arc::new(gates))
}

pub fn mount_payroll_money_reads(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let money_reads =
        erpx_people_payroll_server::public::native_r3_payroll_money_reads::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payroll_money_reads::MoneyReadsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_MONEY_READS_INVALID")?;
    #[cfg(feature = "existing-business")]
    let money_reads = money_reads.layer(middleware::from_fn_with_state(
        payroll_stamp_gates(config, pools)?,
        crate::private_development_api::payroll_stamp_gate,
    ));
    Ok(router.merge(money_reads))
}

pub fn mount_payroll_deferred(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    composition_ports_for: &dyn Fn(
        usize,
    ) -> erpx_people_payroll_server::public::native_r3_payroll_deferred::CompositionPorts,
) -> Result<Router, &'static str> {
    let deferred = erpx_people_payroll_server::public::native_r3_payroll_deferred::router(
        config
            .holdings
            .iter()
            .enumerate()
            .map(|(i, holding)| {
                (
                    erpx_people_payroll_server::public::native_r3_payroll_deferred::DeferredTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                    },
                    pools[i + 1].clone(),
                    composition_ports_for(i),
                )
            })
            .collect(),
    )
    .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_DEFERRED_INVALID")?;
    #[cfg(feature = "existing-business")]
    let deferred = deferred.layer(middleware::from_fn_with_state(
        payroll_stamp_gates(config, pools)?,
        crate::private_development_api::payroll_stamp_gate,
    ));
    Ok(router.merge(deferred))
}

pub fn mount_people_country_packs(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_country_packs::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_country_packs::CountryPacksTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_COUNTRY_PACKS_INVALID")?,
    ))
}

pub fn mount_people_catchall_reads(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_catchall_reads::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_catchall_reads::CatchallReadsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_CATCHALL_READS_INVALID")?,
    ))
}

pub fn mount_payroll_run_writes(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    run_write_ports_for: &dyn Fn(
        usize,
    ) -> erpx_people_payroll_server::public::native_r3_payroll_run_writes::RunWritePorts,
) -> Result<Router, &'static str> {
    let run_writes = erpx_people_payroll_server::public::native_r3_payroll_run_writes::router(
        config
            .holdings
            .iter()
            .enumerate()
            .map(|(i, holding)| {
                (
                    erpx_people_payroll_server::public::native_r3_payroll_run_writes::RunWritesTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                    },
                    pools[i + 1].clone(),
                    run_write_ports_for(i),
                )
            })
            .collect(),
    )
    .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_RUN_WRITES_INVALID")?;
    #[cfg(feature = "existing-business")]
    let run_writes = run_writes.layer(middleware::from_fn_with_state(
        payroll_stamp_gates(config, pools)?,
        crate::private_development_api::payroll_stamp_gate,
    ));
    Ok(router.merge(run_writes))
}

pub fn mount_people_lifecycle_writes(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    org: Arc<dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_writes::OrgGraphGuardPort>,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_lifecycle_writes::router_with_org_guard(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_lifecycle_writes::LifecycleTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            org,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_LIFECYCLE_WRITES_INVALID")?,
    ))
}

pub fn mount_people_lifecycle_cases(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    org: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::OrgGraphGuardPort,
    >,
    staff: Arc<dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::StaffOrganizationPort>,
    notify: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::NotificationPort,
    >,
    calendar: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::CalendarTaskPort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::router_with_case_ports(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::CaseTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            org,
            staff,
            notify,
            calendar,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_LIFECYCLE_CASES_INVALID")?,
    ))
}

pub fn mount_people_hire_consume(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    money: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_hire_consume::HireMoneyPort,
    >,
    boundary: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_hire_consume::HireBoundaryPort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_hire_consume::router_with_money(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_hire_consume::HireConsumeTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            money,
            boundary,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_HIRE_CONSUME_INVALID")?,
    ))
}

// ---------------------------------------------------------------------
// Table D promoted slices (impl3–impl9 landed owner-local routes the
// prep spec listed as no-route; mount+pin now applies). D39 stays
// delete-only — no mount.

pub fn mount_people_core_writes(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_core_writes::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_core_writes::CoreWritesTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_CORE_WRITES_INVALID")?,
    ))
}

pub fn mount_people_time_entries(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    attachments: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_time_entries::AttachmentPort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_time_entries::router_with_attachment_port(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_time_entries::TimeTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            attachments,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_TIME_ENTRIES_INVALID")?,
    ))
}

pub fn mount_payroll_recoveries(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    money: Arc<dyn erpx_people_payroll_server::public::native_r3_payroll_recoveries::MoneyPort>,
    journal: Arc<dyn erpx_people_payroll_server::public::native_r3_payroll_recoveries::JournalPort>,
    module: Arc<dyn erpx_people_payroll_server::public::native_r3_payroll_recoveries::ModulePort>,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_payroll_recoveries::router_with_ports_external(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payroll_recoveries::RecoveryTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            money,
            journal,
            module,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_RECOVERIES_INVALID")?,
    ))
}

pub fn mount_people_org_writes(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_org_writes::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_org_writes::OrgTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_ORG_WRITES_INVALID")?,
    ))
}

pub fn mount_people_directory_access(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    grant: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_directory_access::GrantPort,
    >,
    revoke: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_directory_access::RevokePort,
    >,
    fresh: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_directory_access::FreshMfaPort,
    >,
    token: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_directory_access::TokenPort,
    >,
    propose: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_directory_access::ProposePort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_directory_access::router_with_ports_external(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_directory_access::DirectoryTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            grant,
            revoke,
            fresh,
            token,
            propose,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_DIRECTORY_ACCESS_INVALID")?,
    ))
}

pub fn mount_people_org_drafts(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    relocation: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_org_drafts::RelocationPort,
    >,
    gpo: Arc<dyn erpx_people_payroll_server::public::native_r3_people_org_drafts::GpoPort>,
    cancel_legacy: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_org_drafts::CancelLegacyPort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_org_drafts::router_with_ports_external(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_org_drafts::DraftTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            relocation,
            gpo,
            cancel_legacy,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_ORG_DRAFTS_INVALID")?,
    ))
}

pub fn mount_payroll_account_mappings(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_payroll_account_mappings::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payroll_account_mappings::MappingTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_ACCOUNT_MAPPINGS_INVALID")?,
    ))
}

pub fn mount_payroll_advances(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    notice: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payroll_advances::AdvanceNoticePort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_payroll_advances::router_with_notice_port(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payroll_advances::AdvanceTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            notice,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_ADVANCES_INVALID")?,
    ))
}

pub fn mount_payment_batches(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    journal: Arc<dyn erpx_people_payroll_server::public::native_r3_payment_batches::JournalPort>,
    files: Arc<dyn erpx_people_payroll_server::public::native_r3_payment_batches::FilePort>,
    statutory: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payment_batches::StatutoryPort,
    >,
    finance_stmts: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payment_batches::FinanceStmtPort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_payment_batches::router_with_ports_external(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payment_batches::BatchTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            journal,
            files,
            statutory,
            finance_stmts,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYMENT_BATCHES_INVALID")?,
    ))
}

pub fn mount_payroll_other_remittances(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    journal: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payroll_other_remittances::JournalPort,
    >,
    money: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payroll_other_remittances::MoneyPort,
    >,
    bank: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payroll_other_remittances::BankPort,
    >,
    statutory: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payroll_other_remittances::StatutoryPort,
    >,
    module: Arc<
        dyn erpx_people_payroll_server::public::native_r3_payroll_other_remittances::ModulePort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_payroll_other_remittances::router_with_ports_external(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payroll_other_remittances::RemitTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            journal,
            money,
            bank,
            statutory,
            module,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_OTHER_REMITTANCES_INVALID")?,
    ))
}

/// Suggested call order inside `mount(...)` (after the landed
/// `native_r3_people_core` merge, ~line 2882). Table A first
/// (mount-only, pins present), then Table B (mount+pin), then
/// Table D promoted (mount+pin per family as ports bind).
/// Each call is `?`-propagated so a bad target fails boot, matching
/// every neighbouring mount.

pub fn mount_people_lifecycle_extras(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    attrs: Arc<dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::TemplateAttributesPort>,
    iam: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::IamReviewPort,
    >,
    mfa: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::FreshMfaPort,
    >,
    readiness: Arc<dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::LifecycleReadinessPort>,
    thai: Arc<
        dyn erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ThaiPackPort,
    >,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::router_with_extras_ports(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
            attrs,
            iam,
            mfa,
            readiness,
            thai,
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_LIFECYCLE_EXTRAS_INVALID")?,
    ))
}

pub fn mount_payroll_posting_prerequisites(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    posting_ports: erpx_people_payroll_server::public::native_r3_payroll_posting_prerequisites::PostingPorts,
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_payroll_posting_prerequisites::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_payroll_posting_prerequisites::PostingTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                        },
                        pools[i + 1].clone(),
                        posting_ports.clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_POSTING_PREREQUISITES_INVALID")?,
    ))
}

pub fn mount_people_lifecycle_read(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_lifecycle_read::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_lifecycle_read::LifecycleReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_LIFECYCLE_READ_INVALID")?,
    ))
}

pub fn mount_people_org_readiness(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    Ok(router.merge(
        erpx_people_payroll_server::public::native_r3_people_org_readiness::router(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_r3_people_org_readiness::OrgReadinessTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_ORGANIZATION_READINESS_INVALID")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        DevelopmentPosActorContextPort, LearnerPageTarget, PosReconciliationGuardExecutor,
        learning_learner_pages_router, operations_read_exec_router, pms_owner_write_enabled,
        pos_development_actor_enabled, pos_drain_ok, pos_recon_modules, pos_recon_pair,
    };
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use erpx_operations_server::public::native_operations_read::{
        RD_FIELD_POLICY, RD_STAFF_TASK_READ_ROW_FRAG,
    };
    use erpx_operations_server::public::native_operations_read_exec::OperationsReadExecTarget;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, PoolLimits, connect_pool_lazy,
    };
    use tower::ServiceExt;

    #[test]
    fn pms_owner_write_gate_honours_test_and_simulation() {
        assert!(!pms_owner_write_enabled(false, false));
        assert!(pms_owner_write_enabled(true, false));
        assert!(pms_owner_write_enabled(false, true));
        assert!(pms_owner_write_enabled(true, true));
    }

    #[test]
    fn pos_development_actor_gate_honours_test_and_simulation() {
        assert!(!pos_development_actor_enabled(false, false));
        assert!(pos_development_actor_enabled(true, false));
        assert!(pos_development_actor_enabled(false, true));
        assert!(pos_development_actor_enabled(true, true));
    }

    #[tokio::test]
    async fn development_pos_actor_claims_context_headers() {
        use erpx_pos_server::public::actor_context::PosActorContextPort as _;
        use erpx_platform_shared_server::public::HoldingId;
        let port = DevelopmentPosActorContextPort::new(
            [("riverside-co".to_owned(), HoldingId::new("h002").unwrap())].into(),
        );
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            "x-erpx-context-company",
            axum::http::HeaderValue::from_static("riverside-co"),
        );
        headers.insert(
            "x-erpx-context-user",
            axum::http::HeaderValue::from_static("user-1"),
        );
        headers.insert(
            "x-erpx-context-assignment",
            axum::http::HeaderValue::from_static("assignment-1"),
        );
        let actor = port
            .resolve("127.0.0.1:1", "riverside-co", &headers)
            .await
            .unwrap();
        assert_eq!(actor.company_id, "riverside-co");
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        let mut bare = axum::http::HeaderMap::new();
        bare.insert(
            "x-erpx-context-company",
            axum::http::HeaderValue::from_static("riverside-co"),
        );
        assert!(port.resolve("127.0.0.1:1", "riverside-co", &bare).await.is_err());
    }

    #[test]
    fn pos_recon_pair_requires_matching_32hex_suffix() {
        let suffix = "0123456789abcdef0123456789abcdef";
        assert!(pos_recon_pair(
            &format!("pos-system-{suffix}"),
            &format!("pos-system-assignment-{suffix}")
        ));
        assert!(!pos_recon_pair(
            &format!("pos-system-{suffix}"),
            "pos-system-assignment-fedcba9876543210fedcba9876543210"
        ));
        assert!(!pos_recon_pair(
            "pos-system-0123456789abcdef",
            "pos-system-assignment-0123456789abcdef"
        ));
        assert!(!pos_recon_pair(
            "pos-system-0123456789ABCDEF0123456789ABCDEF",
            "pos-system-assignment-0123456789ABCDEF0123456789ABCDEF"
        ));
        assert!(!pos_recon_pair(
            "pos-system-0123456789abcdef0123456789abcdeg",
            "pos-system-assignment-0123456789abcdef0123456789abcdeg"
        ));
        assert!(!pos_recon_pair("user-1", "assignment-1"));
        assert!(!pos_recon_pair(
            "pos-system-testuser",
            "pos-system-testassignment"
        ));
        assert!(!pos_recon_pair(
            "system:attachment-reconciliation",
            "system:attachment-reconciliation"
        ));
    }

    #[test]
    fn pos_recon_modules_requires_pos_entry() {
        assert!(pos_recon_modules("[\"pos\"]"));
        assert!(pos_recon_modules("[\"finance\",\"pos\"]"));
        assert!(!pos_recon_modules("[]"));
        assert!(!pos_recon_modules("[\"finance\"]"));
        assert!(!pos_recon_modules("{\"pos\":true}"));
        assert!(!pos_recon_modules("not-json"));
    }

    #[test]
    fn pos_drain_pairs_are_exact_system_pairs() {
        assert!(pos_drain_ok(
            "system",
            "pos_read_attachment_backfill_images"
        ));
        assert!(pos_drain_ok(
            "system",
            "attach_stagebackfillspecializedattachmentseffect13_5"
        ));
        assert!(!pos_drain_ok("system", "core_writeposjobs3_468"));
        assert!(!pos_drain_ok(
            "pos-system",
            "pos_read_attachment_backfill_images"
        ));
        assert!(!pos_drain_ok(
            "pos-system",
            "attach_stagebackfillspecializedattachmentseffect13_5"
        ));
        assert!(!pos_drain_ok(
            "acme-co",
            "pos_read_attachment_backfill_images"
        ));
    }

    struct StubPosExecutor {
        plans: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        runs: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl crate::pos_owner_writes::PosOwnerWriteExecutor for StubPosExecutor {
        fn execute<'a>(
            &'a self,
            _company_id: &'a str,
            _kind: &'a str,
            _values: &'a [serde_json::Value],
            _key: &'a str,
        ) -> erpx_pos_server::public::owner_writes_http::PosOwnerWriteFuture<'a> {
            self.runs
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move {
                Ok(erpx_pos_server::public::owner_writes_http::PosOwnerStatement {
                    sql: "SELECT 1".to_owned(),
                    values: Vec::new(),
                })
            })
        }

        fn execute_plan<'a>(
            &'a self,
            _company_id: &'a str,
            _kind: &'a str,
            _values: &'a [serde_json::Value],
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<
                            serde_json::Value,
                            erpx_platform_shared_server::public::BusinessError,
                        >,
                    > + Send
                    + 'a,
            >,
        > {
            self.plans
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move { Ok(serde_json::json!({"affected": 1})) })
        }
    }

    #[tokio::test]
    async fn pos_recon_executor_delegates_only_system_drain_pairs() {
        use crate::pos_owner_writes::PosOwnerWriteExecutor as _;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let plans = Arc::new(AtomicUsize::new(0));
        let runs = Arc::new(AtomicUsize::new(0));
        let guard = PosReconciliationGuardExecutor::new(Arc::new(StubPosExecutor {
            plans: plans.clone(),
            runs: runs.clone(),
        }));
        assert!(guard
            .execute_plan("system", "pos_read_attachment_backfill_images", &[])
            .await
            .is_ok());
        assert!(guard
            .execute_plan(
                "system",
                "attach_stagebackfillspecializedattachmentseffect13_5",
                &[]
            )
            .await
            .is_ok());
        let denied = guard
            .execute_plan("system", "core_writeposjobs3_468", &[])
            .await
            .unwrap_err();
        assert_eq!(denied.code, "POS_ACTOR_SCOPE_MISMATCH");
        assert!(guard
            .execute_plan(
                "pos-system",
                "attach_stagebackfillspecializedattachmentseffect13_5",
                &[]
            )
            .await
            .is_err());
        assert!(guard
            .execute_plan("pos-system", "pos_read_attachment_backfill_images", &[])
            .await
            .is_err());
        assert!(guard
            .execute("system", "core_writeposjobs3_468", &[], "key-1")
            .await
            .is_err());
        assert!(guard
            .execute_plan("acme-co", "core_writeposjobs3_468", &[])
            .await
            .is_ok());
        assert!(guard
            .execute_plan("pos-system", "core_writeposjobs3_468", &[])
            .await
            .is_ok());
        assert_eq!(plans.load(Ordering::SeqCst), 4);
        assert_eq!(runs.load(Ordering::SeqCst), 0);
    }

    fn pos_recon_headers(company: &str, user: &str, assignment: &str) -> axum::http::HeaderMap {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            "x-erpx-context-company",
            axum::http::HeaderValue::from_str(company).unwrap(),
        );
        headers.insert(
            "x-erpx-context-user",
            axum::http::HeaderValue::from_str(user).unwrap(),
        );
        headers.insert(
            "x-erpx-context-assignment",
            axum::http::HeaderValue::from_str(assignment).unwrap(),
        );
        headers
    }

    #[tokio::test]
    async fn pos_recon_actor_fails_closed_without_leased_iam_seed() {
        use erpx_platform_shared_server::public::HoldingId;
        use erpx_pos_server::public::actor_context::PosActorContextPort as _;
        let suffix = "0123456789abcdef0123456789abcdef";
        let user = format!("pos-system-{suffix}");
        let assignment = format!("pos-system-assignment-{suffix}");
        let port = DevelopmentPosActorContextPort::new(
            [("acme-co".to_owned(), HoldingId::new("h001").unwrap())].into(),
        );
        let headers = pos_recon_headers("system", &user, &assignment);
        let error = port
            .resolve("127.0.0.1:1", "system", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_UNAVAILABLE");
        let headers = pos_recon_headers("system", "user-1", "assignment-1");
        let error = port
            .resolve("127.0.0.1:1", "system", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_SESSION_REQUIRED");
        let headers = pos_recon_headers("pos-system", &user, &assignment);
        let error = port
            .resolve("127.0.0.1:1", "pos-system", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_SESSION_REQUIRED");
        let mut scoped = pos_recon_headers("system", &user, &assignment);
        scoped.insert(
            "x-erpx-context-branch",
            axum::http::HeaderValue::from_static("branch-1"),
        );
        assert!(port
            .resolve("127.0.0.1:1", "system", &scoped)
            .await
            .is_err());
        let wrong_holding = DevelopmentPosActorContextPort::new(
            [("acme-co".to_owned(), HoldingId::new("h002").unwrap())].into(),
        );
        let headers = pos_recon_headers("system", &user, &assignment);
        let error = wrong_holding
            .resolve("127.0.0.1:1", "system", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_UNAVAILABLE");
        let unregistered = DevelopmentPosActorContextPort::new(
            [("other-co".to_owned(), HoldingId::new("h001").unwrap())].into(),
        );
        assert!(unregistered
            .resolve("127.0.0.1:1", "system", &headers)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn pos_system_placeholder_resolves_only_as_strict_ordinary_context() {
        use erpx_platform_shared_server::public::HoldingId;
        use erpx_pos_server::public::actor_context::PosActorContextPort as _;
        let suffix = "0123456789abcdef0123456789abcdef";
        let pair_user = format!("pos-system-{suffix}");
        let pair_assignment = format!("pos-system-assignment-{suffix}");
        let port = DevelopmentPosActorContextPort::new(
            [("acme-co".to_owned(), HoldingId::new("h001").unwrap())].into(),
        );
        let headers = pos_recon_headers("pos-system", "user-1", "assignment-1");
        let actor = port
            .resolve("127.0.0.1:1", "pos-system", &headers)
            .await
            .unwrap();
        assert_eq!(actor.company_id, "pos-system");
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(
            actor.permissions,
            vec!["pos.read".to_owned(), "pos.write".to_owned()]
        );
        let mut bare = axum::http::HeaderMap::new();
        bare.insert(
            "x-erpx-context-company",
            axum::http::HeaderValue::from_static("pos-system"),
        );
        let error = port
            .resolve("127.0.0.1:1", "pos-system", &bare)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_SESSION_REQUIRED");
        let headers = pos_recon_headers("pos-system", &pair_user, &pair_assignment);
        let error = port
            .resolve("127.0.0.1:1", "pos-system", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_SESSION_REQUIRED");
        let headers = pos_recon_headers("system", "user-1", "assignment-1");
        let error = port
            .resolve("127.0.0.1:1", "system", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_SESSION_REQUIRED");
        let empty = DevelopmentPosActorContextPort::new(std::collections::BTreeMap::new());
        let headers = pos_recon_headers("pos-system", "user-1", "assignment-1");
        let error = empty
            .resolve("127.0.0.1:1", "pos-system", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_UNAVAILABLE");
    }

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    fn target() -> OperationsReadExecTarget {
        OperationsReadExecTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        }
    }

    fn router() -> Router {
        operations_read_exec_router(vec![(target(), pool())]).expect("router")
    }

    async fn post(router: Router, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/operations/read-execute")
                    .header("host", "acme.example.test")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn operations_read_exec_router_rejects_empty_and_duplicate_targets() {
        assert_eq!(
            operations_read_exec_router(vec![]).map(|_| ()).unwrap_err(),
            "PRIVATE_API_OPERATIONS_READ_EXECUTE_INVALID"
        );
        assert_eq!(
            operations_read_exec_router(vec![(target(), pool()), (target(), pool())])
                .map(|_| ())
                .unwrap_err(),
            "PRIVATE_API_OPERATIONS_READ_EXECUTE_INVALID"
        );
    }

    #[tokio::test]
    async fn operations_read_execute_rejects_unknown_kind_in_rust() {
        let (status, body) = post(
            router(),
            serde_json::json!({"kind": "operations_rd_unknown", "values": []}),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "OPERATIONS_REQUEST_INVALID");
    }

    #[tokio::test]
    async fn operations_read_execute_rejects_bind_mismatch_before_pool() {
        let (status, body) = post(
            router(),
            serde_json::json!({"kind": RD_FIELD_POLICY, "values": []}),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "OPERATIONS_REQUEST_INVALID");
    }

    #[tokio::test]
    async fn operations_read_execute_refuses_fragment_kinds_to_plan_route() {
        let values: Vec<serde_json::Value> = (0..11)
            .map(|index| serde_json::json!(format!("value-{index}")))
            .collect();
        let (status, body) = post(
            router(),
            serde_json::json!({
                "kind": RD_STAFF_TASK_READ_ROW_FRAG,
                "values": values,
                "runtimePredicate": "TRUE",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "OPERATIONS_REQUEST_INVALID");
    }

    #[derive(Clone, Copy)]
    enum PageAuthorityResult {
        Authorized,
        Denied(&'static [&'static str]),
        Unauthenticated,
        Forbidden,
    }

    struct PageAuthority {
        result: PageAuthorityResult,
    }

    impl erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority
        for PageAuthority
    {
        fn authorize<'a>(
            &'a self,
            _request: &'a erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthorityRequest,
        ) -> erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor,
        > {
            let result = match self.result {
                PageAuthorityResult::Authorized => Ok(
                    erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor {
                        company_id: "co-1".into(),
                        user_id: "user-1".into(),
                        assignment_id: "asg-1".into(),
                        permissions: vec!["people.manage".into(), "organization.manage".into()],
                        role: String::new(),
                        branch_id: None,
                        department_id: None,
                        authority: None,
                        iam: serde_json::Value::Null,
                        assignment_scope_kind: "holding".into(),
                        assignment_scope_node_id: None,
                    },
                ),
                PageAuthorityResult::Denied(permissions) => Ok(
                    erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor {
                        company_id: "co-1".into(),
                        user_id: "user-1".into(),
                        assignment_id: "asg-1".into(),
                        permissions: permissions.iter().map(|permission| (*permission).to_owned()).collect(),
                        role: String::new(),
                        branch_id: None,
                        department_id: None,
                        authority: None,
                        iam: serde_json::Value::Null,
                        assignment_scope_kind: "holding".into(),
                        assignment_scope_node_id: None,
                    },
                ),
                PageAuthorityResult::Unauthenticated => Err(
                    erpx_platform_shared_server::public::BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in to continue.",
                    ),
                ),
                PageAuthorityResult::Forbidden => Err(
                    erpx_platform_shared_server::public::BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Forbidden,
                        "LEARNING_WORKER_SCOPE_REQUIRED",
                        "Choose the current authorized Company workspace.",
                    ),
                ),
            };
            Box::pin(async move { result })
        }
    }

    fn page_target_with(result: PageAuthorityResult) -> LearnerPageTarget {
        LearnerPageTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            authority: std::sync::Arc::new(PageAuthority { result }),
        }
    }

    fn page_target() -> LearnerPageTarget {
        page_target_with(PageAuthorityResult::Authorized)
    }

    fn page_router() -> Router {
        page_router_with(PageAuthorityResult::Authorized)
    }

    fn page_router_with(result: PageAuthorityResult) -> Router {
        learning_learner_pages_router(vec![page_target_with(result)], page_bundle_dir())
            .expect("router")
    }

    fn page_bundle_dir() -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "erpx-learner-page-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dom")).unwrap();
        std::fs::write(root.join("dom").join("index.html"), "dom index").unwrap();
        root.join("dom")
    }

    async fn get_page(
        router: Router,
        uri: &str,
        host: &str,
    ) -> (StatusCode, serde_json::Value) {
        let response = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(uri)
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    async fn get_page_text(router: Router, uri: &str, host: &str) -> (StatusCode, String) {
        let response = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(uri)
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[test]
    fn learning_learner_pages_rejects_empty_duplicate_and_invalid_targets() {
        assert_eq!(
            learning_learner_pages_router(vec![], page_bundle_dir()).map(|_| ()).unwrap_err(),
            "PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID"
        );
        assert_eq!(
            learning_learner_pages_router(vec![page_target(), page_target()], page_bundle_dir())
                .map(|_| ())
                .unwrap_err(),
            "PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID"
        );
        assert_eq!(
            learning_learner_pages_router(
                vec![LearnerPageTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "ACME".into(),
                    authority: std::sync::Arc::new(PageAuthority {
                        result: PageAuthorityResult::Authorized,
                    }),
                }],
                page_bundle_dir(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID"
        );
        assert_eq!(
            learning_learner_pages_router(
                vec![LearnerPageTarget {
                    host: String::new(),
                    holding_slug: "acme".into(),
                    authority: std::sync::Arc::new(PageAuthority {
                        result: PageAuthorityResult::Authorized,
                    }),
                }],
                page_bundle_dir(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_LEARNING_LEARNER_PAGES_INVALID"
        );
    }

    #[tokio::test]
    async fn learning_learner_list_page_serves_dom_shell() {
        let (status, body) = get_page_text(
            page_router(),
            "/holdings/acme/knowledge/learning/settings/learners",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
    }

    #[tokio::test]
    async fn learning_settings_alias_serves_dom_shell() {
        let (status, body) = get_page_text(
            page_router(),
            "/holdings/acme/knowledge/learning/settings",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
    }

    #[tokio::test]
    async fn learning_learner_pages_reject_unauthenticated_request() {
        let (status, body) = get_page(
            page_router_with(PageAuthorityResult::Unauthenticated),
            "/holdings/acme/knowledge/learning/settings",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
        let (status, body) = get_page(
            page_router_with(PageAuthorityResult::Unauthenticated),
            "/holdings/acme/knowledge/learning/settings/learners/person-1",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
    }

    #[tokio::test]
    async fn learning_learner_pages_reject_cross_scope_actor() {
        let (status, body) = get_page(
            page_router_with(PageAuthorityResult::Forbidden),
            "/holdings/acme/knowledge/learning/settings/learners/person-1",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"]["code"], "LEARNING_WORKER_SCOPE_REQUIRED");
    }

    #[tokio::test]
    async fn learning_learner_pages_require_company_hr_permissions() {
        let denied_sets: &[&[&str]] = &[
            &[],
            &["people.manage"],
            &["organization.manage"],
            &["records.read"],
        ];
        for &denied in denied_sets {
            let (status, body) = get_page(
                page_router_with(PageAuthorityResult::Denied(denied)),
                "/holdings/acme/knowledge/learning/settings/learners",
                "acme.example.test",
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body["error"]["code"], "COMPANY_HR_REQUIRED");
            let (status, body) = get_page(
                page_router_with(PageAuthorityResult::Denied(denied)),
                "/holdings/acme/knowledge/learning/settings/learners/person-1",
                "acme.example.test",
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body["error"]["code"], "COMPANY_HR_REQUIRED");
        }
    }

    #[test]
    fn learning_worker_startup_tx_backend_requires_holding_hr() {
        use erpx_people_payroll_server::public::native_r3_learning_worker_startup as lws;
        fn actor(branch_id: Option<String>, scope_kind: &str) -> lws::LearningWorkerStartupActor {
            lws::LearningWorkerStartupActor {
                company_id: "co-1".to_owned(),
                user_id: "user-1".to_owned(),
                assignment_id: "asg-1".to_owned(),
                permissions: vec![
                    "people.manage".to_owned(),
                    "organization.manage".to_owned(),
                ],
                role: "hr_admin".to_owned(),
                branch_id,
                department_id: None,
                authority: Some(lws::SealedWorkAuthority {
                    session_id: "session-1".to_owned(),
                    revision: 1,
                    assignment_version: 1,
                }),
                iam: serde_json::json!({"beta": false}),
                assignment_scope_kind: scope_kind.to_owned(),
                assignment_scope_node_id: None,
            }
        }
        for denied in [
            actor(Some("branch-1".to_owned()), "holding"),
            actor(None, "branch"),
        ] {
            let error = lws::require_pool_hr("hold-1", &denied).unwrap_err();
            assert_eq!(error.code, "COMPANY_HR_REQUIRED");
        }
        assert!(lws::require_pool_hr("hold-1", &actor(None, "holding")).is_ok());
    }

    #[tokio::test]
    async fn learning_learner_pages_serve_shell_only_on_exact_registered_host() {
        let (status, body) = get_page_text(
            page_router(),
            "/holdings/acme/knowledge/learning/settings/learners",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        for host in [
            "ACME.EXAMPLE.TEST",
            "acme.example.test:443",
            "ACME.EXAMPLE.TEST:443",
            "acme.example.test:8443",
            "acme.example.test:443:443",
        ] {
            let (status, body) = get_page(
                page_router(),
                "/holdings/acme/knowledge/learning/settings/learners",
                host,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{host}");
            assert_eq!(body["error"]["code"], "NOT_FOUND");
        }
    }

    #[tokio::test]
    async fn learning_learner_pages_resolve_port_carrying_configured_host() {
        struct CapturingPageAuthority {
            seen: std::sync::Arc<std::sync::Mutex<Option<String>>>,
        }

        impl erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthority
            for CapturingPageAuthority
        {
            fn authorize<'a>(
                &'a self,
                request: &'a erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupAuthorityRequest,
            ) -> erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
                'a,
                erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor,
            > {
                *self.seen.lock().unwrap() = Some(request.host.clone());
                Box::pin(async move {
                    Ok(
                        erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor {
                            company_id: "co-1".into(),
                            user_id: "user-1".into(),
                            assignment_id: "asg-1".into(),
                            permissions: vec![
                                "people.manage".into(),
                                "organization.manage".into(),
                            ],
                            role: String::new(),
                            branch_id: None,
                            department_id: None,
                            authority: None,
                            iam: serde_json::Value::Null,
                            assignment_scope_kind: "holding".into(),
                            assignment_scope_node_id: None,
                        },
                    )
                })
            }
        }

        for configured_host in [
            "acme.erpxbrowser.test:3102",
            "acme.erpx.localhost:3443",
        ] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
            let target = LearnerPageTarget {
                host: configured_host.into(),
                holding_slug: "acme".into(),
                authority: std::sync::Arc::new(CapturingPageAuthority {
                    seen: seen.clone(),
                }),
            };
            let (status, body) = get_page_text(
                learning_learner_pages_router(vec![target], page_bundle_dir())
                    .expect("router"),
                "/holdings/acme/knowledge/learning/settings/learners",
                configured_host,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert!(body.contains("dom index"), "{body}");
            assert_eq!(
                seen.lock().unwrap().clone(),
                Some(configured_host.to_owned())
            );
        }

        let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
        let port_router = learning_learner_pages_router(
            vec![LearnerPageTarget {
                host: "acme.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                authority: std::sync::Arc::new(CapturingPageAuthority {
                    seen: seen.clone(),
                }),
            }],
            page_bundle_dir(),
        )
        .expect("router");
        let (status, body) = get_page_text(
            port_router.clone(),
            "/holdings/acme/knowledge/learning/settings/learners/person-1",
            "acme.erpxbrowser.test:3102",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        assert_eq!(
            seen.lock().unwrap().clone(),
            Some("acme.erpxbrowser.test:3102".to_owned())
        );
        *seen.lock().unwrap() = None;
        for host in [
            "acme.erpxbrowser.test",
            "acme.erpxbrowser.test:3103",
            "acme.erpxbrowser.test:443",
        ] {
            let (status, body) = get_page(
                port_router.clone(),
                "/holdings/acme/knowledge/learning/settings/learners",
                host,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body["error"]["code"], "NOT_FOUND");
        }
        assert_eq!(seen.lock().unwrap().clone(), None);

        let denied_router = learning_learner_pages_router(
            vec![LearnerPageTarget {
                host: "acme.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                authority: std::sync::Arc::new(PageAuthority {
                    result: PageAuthorityResult::Unauthenticated,
                }),
            }],
            page_bundle_dir(),
        )
        .expect("router");
        let (status, body) = get_page(
            denied_router,
            "/holdings/acme/knowledge/learning/settings/learners",
            "acme.erpxbrowser.test:3102",
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
    }

    #[tokio::test]
    async fn learning_learner_pages_not_found_carries_no_store() {
        let response = page_router()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/holdings/northstar/knowledge/learning/settings/learners")
                    .header("host", "acme.example.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("private, no-store")
        );
    }

    #[tokio::test]
    async fn learning_learner_detail_page_serves_dom_shell() {
        let (status, body) = get_page_text(
            page_router(),
            "/holdings/acme/knowledge/learning/settings/learners/person-1",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
    }

    #[tokio::test]
    async fn learning_learner_detail_unknown_person_still_serves_dom_shell() {
        let (status, body) = get_page_text(
            page_router(),
            "/holdings/acme/knowledge/learning/settings/learners/no-such-person",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
    }

    #[tokio::test]
    async fn learning_learner_pages_deny_unknown_holding_and_host() {
        let (status, body) = get_page(
            page_router(),
            "/holdings/northstar/knowledge/learning/settings/learners",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let (status, body) = get_page(
            page_router(),
            "/holdings/acme/knowledge/learning/settings/learners",
            "northstar.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn learning_learner_detail_rejects_extra_segment_and_overlong_id() {
        let (status, _) = get_page(
            page_router(),
            "/holdings/acme/knowledge/learning/settings/learners/person-1/extra",
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let long_id = "x".repeat(201);
        let (status, body) = get_page(
            page_router(),
            &format!(
                "/holdings/acme/knowledge/learning/settings/learners/{long_id}"
            ),
            "acme.example.test",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[test]
    fn learning_worker_startup_tx_identity_and_binds_match_owner_contract() {
        let actor =
            erpx_people_payroll_server::public::native_r3_learning_worker_startup::LearningWorkerStartupActor {
                company_id: "co-1".into(),
                user_id: "user-1".into(),
                assignment_id: "asg-1".into(),
                permissions: vec!["people.manage".into(), "organization.manage".into()],
                role: String::new(),
                branch_id: None,
                department_id: None,
                authority: None,
                iam: serde_json::Value::Null,
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            };
        let identity = super::lws_identity("hold-1", &actor);
        assert_eq!(identity.holding_id, "hold-1");
        assert_eq!(identity.role, serde_json::Value::Null);
        assert_eq!(identity.authority, serde_json::Value::Null);
        assert_eq!(
            identity.iam,
            serde_json::json!({"permissions": ["people.manage", "organization.manage"]})
        );
        let binds = vec![
            serde_json::json!("person-1"),
            serde_json::json!(7),
            serde_json::json!(true),
        ];
        assert_eq!(super::lws_text_at(&binds, 0).as_deref(), Some("person-1"));
        assert_eq!(super::lws_text_at(&binds, 1).as_deref(), Some("7"));
        assert_eq!(super::lws_text_at(&binds, 2), None);
    }

    #[test]
    fn lws_account_updated_at_is_preserved_or_retries() {
        let mut object = serde_json::Map::new();
        object.insert(
            "id".to_owned(),
            serde_json::Value::String("user-1".to_owned()),
        );
        object.insert("updatedAt".to_owned(), serde_json::Value::Null);
        let account =
            super::lws_account_with_updated_at(serde_json::Value::Object(object), Some(42))
                .unwrap();
        assert_eq!(account["updatedAt"].as_i64(), Some(42));
        assert_eq!(account["id"].as_str(), Some("user-1"));
        assert!(
            super::lws_account_with_updated_at(
                serde_json::Value::Object(serde_json::Map::new()),
                None
            )
            .is_err()
        );
    }
}
