//! Native People Payroll read assembly. Current Account/Holding authority
//! remains with the selected coordinator; owner ports supply the bounded
//! payroll summary and run-list facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::purchase_after::write_purchase_shadow_checked_observation;
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    PurchaseWitness, current_package_catalogue,
};
#[cfg(feature = "private-field-api")]
use erpx_commercial_server::public::purchases::lock_purchase_read_sources;
use erpx_finance_server::public::{
    FinanceActor, FinanceCollation, JournalAuthority, JournalDraft, JournalError, JournalStatus,
    PgJournalPreparation, PgJournalStore, embedded_currency_rules, prepare_journal,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::{
    account_companies::read_account_companies,
    account_inbound_http::unique_request_header,
    account_work_presentation::{
        lock_account_work_presentation_sources, read_account_work_presentation,
    },
    account_work_roles::{lock_account_work_roles, read_account_work_roles},
    work_context::{HoldingAccountScope, HoldingWorkContextInspector},
};
#[cfg(feature = "private-field-api")]
use erpx_people_payroll_server::public::holding_directory::{
    HoldingDirectoryBackend, HoldingDirectoryFuture, HoldingDirectoryScope, HoldingPeopleDirectory,
    read_directory_on_connection,
};
#[cfg(feature = "private-field-api")]
use erpx_people_payroll_server::public::native_leave_calendar::{
    CalendarFuture, LeaveCalendarAuthorityContext, LeaveCalendarHttpBackend,
    LeaveCalendarHttpRequest, LeaveCalendarMonth, PgLeaveCalendarAuthority,
    read_authorized_on_connection,
};
use erpx_people_payroll_server::public::payroll_run::PgPayrollCommand;
use erpx_people_payroll_server::public::payroll_run::{
    PayrollCommandActor, PayrollCommandFuture, PayrollJournalDraft, PayrollJournalPort,
    PayrollJournalRequest, PayrollPreparedJournal, approve_payroll_run, calculate_payroll_run,
    cancel_payroll_run, create_payroll_run, post_payroll,
};
use erpx_people_payroll_server::public::payroll_schedule::{
    PayrollScheduleCommandActor, SCHEDULE_OPERATION, save_payroll_schedule,
};
use erpx_people_payroll_server::public::payroll_run_http::{
    PayrollCommandHttpBackend, PayrollCommandHttpFuture, PayrollCommandHttpKind,
    PayrollCommandHttpRequest, PayrollCommandHttpResponse,
};
use erpx_people_payroll_server::public::payroll_summary::{
    PayrollReadActor, PayrollWorkRow, PgPayrollRead, payroll_history, payroll_runs, payroll_summary,
};
use erpx_people_payroll_server::public::payroll_summary_http::{
    PayrollReadHttpBackend, PayrollReadHttpFuture, PayrollReadHttpKind, PayrollReadHttpRequest,
    PayrollReadHttpResponse, PayrollReadHttpTarget, people_payroll_router,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis, UserId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PEOPLE_PAYROLL_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_UNAVAILABLE",
        "The People Payroll workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct PeoplePayrollSources;

impl HoldingWorkSourcePreparation for PeoplePayrollSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct PeoplePayrollConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl PeoplePayrollConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn payroll_actor(current: &AuthorizedWorkContext) -> Result<PayrollReadActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(PayrollReadActor {
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
    })
}

/// Typed in-process reads for the Workflow payroll flow adapters.
///
/// Workflow supplies the current selected Account/Holding context and these
/// functions map it to the two owner actor facts. No SQL, Host proof or
/// purchase receipt is invented at this boundary: the owner reads still enforce
/// Company payroll scope, selected-context expiry, the payroll read permission
/// split and the caller's serializable transaction before returning any row.
pub mod payroll_flow_read {
    use super::{
        AuthorizedWorkContext, BusinessError, PayrollCommandActor, PayrollReadActor,
        PayrollWorkRow, PgConnection, TimestampMillis, Value, payroll_actor, payroll_command_actor,
    };

    /// Owner command actor for one native payroll run detail read. Workflow
    /// never supplies this actor directly; composition derives it from the
    /// retained current work context.
    pub fn run_detail_actor(
        current: &AuthorizedWorkContext,
    ) -> Result<PayrollCommandActor, BusinessError> {
        payroll_command_actor(current)
    }

    /// Owner read actor for native payroll work rows. The row permission stays
    /// `payroll.read`; payment-only readers are intentionally not admitted.
    pub fn work_rows_actor(
        current: &AuthorizedWorkContext,
    ) -> Result<PayrollReadActor, BusinessError> {
        payroll_actor(current)
    }

    /// Read one payroll run through the People Payroll owner. The caller owns a
    /// serializable transaction and the owner rechecks scope, expiry and read
    /// permission.
    pub async fn read_payroll_run_detail(
        connection: &mut PgConnection,
        current: &AuthorizedWorkContext,
        run_id: &str,
        now: TimestampMillis,
    ) -> Result<Value, BusinessError> {
        let actor = run_detail_actor(current)?;
        erpx_people_payroll_server::public::payroll_run::payroll_run_detail_on(
            connection, &actor, run_id, now,
        )
        .await
    }

    /// Read the bounded Work payload rows through the People Payroll owner,
    /// preserving owner `updated_at DESC, id ASC` recency order. The caller owns
    /// a serializable transaction and the owner rechecks scope, expiry and the
    /// `payroll.read` permission.
    pub async fn read_payroll_work_rows(
        connection: &mut PgConnection,
        current: &AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> Result<Vec<PayrollWorkRow>, BusinessError> {
        let actor = work_rows_actor(current)?;
        erpx_people_payroll_server::public::payroll_summary::payroll_work_rows_on(
            connection, &actor, now,
        )
        .await
    }
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct PeoplePayrollService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: PeoplePayrollConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PeoplePayrollService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: PeoplePayrollConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::AnyOf(vec![
                "payroll.read".into(),
                "payroll.payment.read".into(),
            ]),
            module: Some("people_payroll".into()),
            destination: "people/payroll".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn summary<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        pay_month: Option<String>,
    ) -> Result<PayrollReadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let pay_month = pay_month.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PeoplePayrollSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let pay_month = pay_month.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("payroll.read")?;
                        let actor = payroll_actor(current)?;
                        let now = clock.now();
                        let mut repository = PgPayrollRead::new(connection);
                        let rows =
                            payroll_summary(&actor, &mut repository, pay_month.as_deref(), now)
                                .await?;
                        let data = serde_json::to_value(rows).map_err(|_| unavailable())?;
                        Ok(PayrollReadHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn runs<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<PayrollReadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PeoplePayrollSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let actor = payroll_actor(current)?;
                        let now = clock.now();
                        let mut repository = PgPayrollRead::new(connection);
                        let rows = payroll_runs(&actor, &mut repository, now).await?;
                        let data = serde_json::to_value(rows).map_err(|_| unavailable())?;
                        Ok(PayrollReadHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn history<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        cursor: Option<String>,
    ) -> Result<PayrollReadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PeoplePayrollSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let cursor = cursor.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let now = clock.now();
                        let witness =
                            payroll_read_witness(connection, &holding, &company, now).await?;
                        let actor = payroll_actor(current)?;
                        let data =
                            payroll_history(connection, &actor, cursor.as_deref(), now).await?;
                        revalidate_payroll_witness(connection, &holding, &company, witness, now)
                            .await?;
                        Ok(PayrollReadHttpResponse {
                            data: serde_json::to_value(data).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Bounded Workflow Work rows through the typed in-process payroll port.
    pub async fn work_rows<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<PayrollReadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PeoplePayrollSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("payroll.read")?;
                        let now = clock.now();
                        let rows =
                            payroll_flow_read::read_payroll_work_rows(connection, current, now)
                                .await?;
                        let data = serde_json::to_value(rows).map_err(|_| unavailable())?;
                        Ok(PayrollReadHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

const PAYROLL_PURCHASE_CAPABILITY: &str = "people.payroll";

/// `ERPX_PEOPLE_PACKAGE_ENFORCEMENT` mirrors the retained development rollout
/// switch. Invalid values fail closed; non-local environments may not enable
/// enforcement. Disabled mode keeps the native command path unguarded exactly
/// like the retired TypeScript wrapper.
fn payroll_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw =
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn payroll_purchase_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_CAPABILITY_CHANGED",
        "Payroll package access changed. Reload and review before retrying.",
    )
}

/// Begin the retained purchase-command boundary before any payroll run effect.
/// A replay is admitted under `history`, matching the retired TypeScript
/// `withPayrollPurchasedCommand` purpose switch.
#[allow(clippy::too_many_arguments)]
async fn begin_payroll_purchase(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    actor_id: &str,
    key: &erpx_platform_shared_server::public::CommandKey,
    operation: &str,
    record_id: &str,
    purpose: CapabilityPurpose,
) -> Result<Option<PurchaseCommandBoundary>, Error> {
    let mode = payroll_purchase_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let replayed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5)",
    )
    .bind(key.as_str())
    .bind(operation)
    .bind(record_id)
    .bind(actor_id)
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await?;
    let purpose = if replayed {
        CapabilityPurpose::History
    } else {
        purpose
    };
    let catalogue = current_package_catalogue()?;
    let mut boundary = PurchaseCommandBoundary::new(
        mode,
        key.as_str(),
        PurchaseCommandScope {
            company_id: company.clone(),
            capability: PAYROLL_PURCHASE_CAPABILITY.to_owned(),
            purpose,
        },
    )?;
    if let Some(active) = boundary.as_mut() {
        active.begin(connection, holding, &catalogue).await?;
    }
    Ok(boundary)
}

/// Close the boundary after the owner effects; shadow telemetry never fails the
/// command.
async fn complete_payroll_purchase(
    boundary: Option<PurchaseCommandBoundary>,
    connection: &mut PgConnection,
    holding: &HoldingId,
) -> Result<(), Error> {
    let Some(mut boundary) = boundary else {
        return Ok(());
    };
    let catalogue = current_package_catalogue()?;
    let receipt = boundary.complete(connection, holding, &catalogue).await?;
    if let Some(observation) = receipt.observation {
        write_purchase_shadow_checked_observation(&mut std::io::stderr(), &observation);
    }
    Ok(())
}

/// Bounded purchase inspection for the native run detail read. Returns the
/// witness so the caller can revalidate after the owner read. Disabled mode
/// keeps the pre-existing read contract.
async fn payroll_read_witness(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    now: erpx_platform_shared_server::public::TimestampMillis,
) -> Result<Option<PurchaseWitness>, Error> {
    let mode = payroll_purchase_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
    let inspection = reader
        .inspect(
            &PurchaseRequest {
                capabilities: vec![PAYROLL_PURCHASE_CAPABILITY.to_owned()],
                purpose: CapabilityPurpose::History,
                mode,
            },
            now,
        )
        .await
        .map_err(business)?;
    let allowed = inspection
        .access
        .iter()
        .any(|access| access.capability == PAYROLL_PURCHASE_CAPABILITY && access.allowed_by_mode);
    if !allowed {
        return Err(payroll_purchase_forbidden().into());
    }
    Ok(Some(inspection.witness))
}

async fn revalidate_payroll_witness(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    witness: Option<PurchaseWitness>,
    now: erpx_platform_shared_server::public::TimestampMillis,
) -> Result<(), Error> {
    let Some(witness) = witness else {
        return Ok(());
    };
    let catalogue = current_package_catalogue()?;
    PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue)
        .revalidate(&witness, now)
        .await
        .map_err(business)?;
    Ok(())
}

fn payroll_command_actor(
    current: &AuthorizedWorkContext,
) -> Result<PayrollCommandActor, BusinessError> {
    use sha2::{Digest, Sha256};
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let mut hasher = Sha256::new();
    hasher.update(context(current).to_string().as_bytes());
    let work_context = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    Ok(PayrollCommandActor {
        user_id: current.user_id().as_str().to_owned(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        work_context,
        expires_at: current.expires_at(),
    })
}

fn payroll_journal_forbidden() -> JournalError {
    JournalError {
        kind: FailureKind::Forbidden,
        code: "PAYROLL_FINANCE_AUTHORITY_REQUIRED",
        message: "Choose the current authorized Finance workspace for payroll posting.".to_owned(),
    }
}

struct PayrollJournalAuthority<'a> {
    current: &'a AuthorizedWorkContext,
}

impl JournalAuthority for PayrollJournalAuthority<'_> {
    type Error = PgTransactionError<JournalError>;

    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        draft: &JournalDraft,
    ) -> Result<(), Self::Error> {
        let expected = crate::finance_journal_actor::finance_actor(self.current);
        if actor != &expected
            || !self.current.has_permission("finance.write")
            || draft.source_type != "payroll"
            || draft.source_id.is_none()
        {
            return Err(payroll_journal_forbidden().into());
        }
        Ok(())
    }
}

struct PayrollJournalBridge<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
}

impl<C: Clock + Sync + Send> PayrollJournalPort for PayrollJournalBridge<'_, C> {
    fn prepare<'b>(
        &'b mut self,
        connection: &'b mut PgConnection,
        request: &'b PayrollJournalRequest,
    ) -> PayrollCommandFuture<'b, PayrollPreparedJournal, BusinessError> {
        Box::pin(async move {
            let actor = FinanceActor {
                user_id: UserId::new(request.actor.user_id.as_str().to_owned())?,
                holding_id: request.actor.holding_id.clone(),
                company_id: request.actor.company_id.clone(),
                assignment_id: AssignmentId::new(request.actor.assignment_id.as_str().to_owned())?,
            };
            let draft = payroll_journal_draft(&request.draft)?;
            let key = erpx_platform_shared_server::public::CommandKey::new(request.key.clone())?;
            let rules = embedded_currency_rules().map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "PAYROLL_FINANCE_CURRENCY_RULES_UNAVAILABLE",
                    "Finance currency rules are unavailable.",
                )
            })?;
            let collation = FinanceCollation::english().map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "PAYROLL_FINANCE_COLLATION_UNAVAILABLE",
                    "Finance collation is unavailable.",
                )
            })?;
            let holding = actor.holding_id.clone();
            let company = actor.company_id.clone();
            let mut authority = PayrollJournalAuthority {
                current: self.current,
            };
            let plan = {
                let mut ports = PgJournalPreparation::new(
                    connection,
                    &actor,
                    &mut authority,
                    self.clock,
                    &rules,
                    &collation,
                )
                .map_err(payroll_journal_error)?;
                prepare_journal(&mut ports, &actor, &draft, &key, JournalStatus::Posted)
                    .await
                    .map_err(payroll_journal_error)?
            };
            PgJournalStore::new(holding, company, connection)
                .persist(&plan)
                .await
                .map_err(payroll_journal_error)?;
            let result = plan.result();
            Ok(PayrollPreparedJournal {
                id: result.id.clone(),
                number: result.number.clone(),
                status: match result.status {
                    JournalStatus::Posted => "posted".to_owned(),
                    JournalStatus::Draft => "draft".to_owned(),
                },
                version: i64::from(result.version),
                debit: result.debit.clone(),
                credit: result.credit.clone(),
                fx_rate_micros: result.fx_rate_micros,
                base_currency: result.base_currency.clone(),
            })
        })
    }
}

fn payroll_journal_error(error: PgTransactionError<JournalError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => BusinessError::new(
            error.kind,
            error.code,
            "The Finance journal request was rejected.",
        ),
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "PAYROLL_FINANCE_UNAVAILABLE",
            "The Finance journal service is unavailable.",
        ),
    }
}

fn payroll_journal_draft(draft: &PayrollJournalDraft) -> Result<JournalDraft, BusinessError> {
    let lines = draft
        .lines
        .iter()
        .map(|line| erpx_finance_server::public::JournalLineInput {
            account_id: line.account_id.clone(),
            description: Some(line.description.clone()),
            debit: line.debit.clone(),
            credit: line.credit.clone(),
            dimensions: if line.dimensions.is_empty() {
                None
            } else {
                Some(line.dimensions.clone())
            },
        })
        .collect();
    Ok(JournalDraft {
        chart_id: draft.chart_id.clone(),
        period_id: draft.period_id.clone(),
        entry_date: draft.entry_date.clone(),
        currency: draft.currency.clone(),
        fx_rate: draft.fx_rate.clone(),
        is_opening: draft.is_opening,
        memo: draft.memo.clone(),
        source_type: draft.source_type.clone(),
        source_id: draft.source_id.clone(),
        lines,
    })
}

impl<C: Clock + Send + Sync + 'static> PeoplePayrollService<C> {
    pub async fn command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        kind: PayrollCommandHttpKind,
        body: Value,
        key: Option<erpx_platform_shared_server::public::CommandKey>,
    ) -> Result<PayrollCommandHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        let mutation = kind.is_mutation();
        let input = move || {
            let mut request = input()?;
            if request.company_id != expected {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(),
                PeoplePayrollSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    let body = body.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let actor = payroll_command_actor(current)?;
                        let now = clock.now();
                        let data = match kind {
                            PayrollCommandHttpKind::Create => {
                                let key = command_key(key)?;
                                let boundary = begin_payroll_purchase(
                                    connection,
                                    &holding,
                                    &company,
                                    actor.user_id.as_str(),
                                    &key,
                                    erpx_people_payroll_server::public::payroll_run::CREATE_OPERATION,
                                    &format!("payrun-{}", key.as_str()),
                                    CapabilityPurpose::NewWork,
                                )
                                .await?;
                                let mut repository = PgPayrollCommand::new(&mut *connection, &actor);
                                let data =
                                    create_payroll_run(&actor, &body, &key, &mut repository, now)
                                        .await?;
                                drop(repository);
                                complete_payroll_purchase(boundary, connection, &holding).await?;
                                data
                            }
                            PayrollCommandHttpKind::Calculate { run_id } => {
                                let key = command_key(key)?;
                                let boundary = begin_payroll_purchase(
                                    connection,
                                    &holding,
                                    &company,
                                    actor.user_id.as_str(),
                                    &key,
                                    erpx_people_payroll_server::public::payroll_run::CALCULATE_OPERATION,
                                    &run_id,
                                    CapabilityPurpose::SettleExisting,
                                )
                                .await?;
                                let mut repository = PgPayrollCommand::new(&mut *connection, &actor);
                                let data = calculate_payroll_run(
                                    &actor,
                                    &run_id,
                                    &body,
                                    &key,
                                    &mut repository,
                                    now,
                                )
                                .await?;
                                drop(repository);
                                complete_payroll_purchase(boundary, connection, &holding).await?;
                                data
                            }
                            PayrollCommandHttpKind::Cancel { run_id } => {
                                let key = command_key(key)?;
                                let boundary = begin_payroll_purchase(
                                    connection,
                                    &holding,
                                    &company,
                                    actor.user_id.as_str(),
                                    &key,
                                    erpx_people_payroll_server::public::payroll_run::CANCEL_OPERATION,
                                    &run_id,
                                    CapabilityPurpose::SettleExisting,
                                )
                                .await?;
                                let mut repository = PgPayrollCommand::new(&mut *connection, &actor);
                                let data = cancel_payroll_run(
                                    &actor,
                                    &run_id,
                                    &body,
                                    &key,
                                    &mut repository,
                                    now,
                                )
                                .await?;
                                drop(repository);
                                complete_payroll_purchase(boundary, connection, &holding).await?;
                                data
                            }
                            PayrollCommandHttpKind::Approve { run_id } => {
                                let key = command_key(key)?;
                                let boundary = begin_payroll_purchase(
                                    connection,
                                    &holding,
                                    &company,
                                    actor.user_id.as_str(),
                                    &key,
                                    erpx_people_payroll_server::public::payroll_run::APPROVE_OPERATION,
                                    &run_id,
                                    CapabilityPurpose::SettleExisting,
                                )
                                .await?;
                                let mut repository = PgPayrollCommand::new(&mut *connection, &actor);
                                let data = approve_payroll_run(
                                    &actor,
                                    &run_id,
                                    &body,
                                    &key,
                                    &mut repository,
                                    now,
                                )
                                .await?;
                                drop(repository);
                                complete_payroll_purchase(boundary, connection, &holding).await?;
                                data
                            }
                            PayrollCommandHttpKind::Post { run_id } => {
                                let key = command_key(key)?;
                                let boundary = begin_payroll_purchase(
                                    connection,
                                    &holding,
                                    &company,
                                    actor.user_id.as_str(),
                                    &key,
                                    erpx_people_payroll_server::public::payroll_run::POST_OPERATION,
                                    &run_id,
                                    CapabilityPurpose::SettleExisting,
                                )
                                .await?;
                                let mut repository = PgPayrollCommand::new(&mut *connection, &actor);
                                let mut journal = PayrollJournalBridge {
                                    current,
                                    clock: clock.as_ref(),
                                };
                                let data = post_payroll(
                                    &actor,
                                    &run_id,
                                    &body,
                                    &key,
                                    &mut repository,
                                    &mut journal,
                                    now,
                                )
                                .await?;
                                drop(repository);
                                complete_payroll_purchase(boundary, connection, &holding).await?;
                                data
                            }
                            PayrollCommandHttpKind::Detail { run_id } => {
                                let witness = payroll_read_witness(
                                    connection,
                                    &holding,
                                    &company,
                                    now,
                                )
                                .await?;
                                let data = payroll_flow_read::read_payroll_run_detail(
                                    connection, current, &run_id, now,
                                )
                                .await?;
                                revalidate_payroll_witness(
                                    connection,
                                    &holding,
                                    &company,
                                    witness,
                                    now,
                                )
                                .await?;
                                data
                            }
                            PayrollCommandHttpKind::SaveSchedule { group_id } => {
                                let key = command_key(key)?;
                                let input = schedule_input(&body)?;
                                let boundary = begin_payroll_purchase(
                                    connection,
                                    &holding,
                                    &company,
                                    actor.user_id.as_str(),
                                    &key,
                                    SCHEDULE_OPERATION,
                                    &group_id,
                                    if input.enabled {
                                        CapabilityPurpose::NewWork
                                    } else {
                                        CapabilityPurpose::SettleExisting
                                    },
                                )
                                .await?;
                                let selected = current.selection();
                                let assignment = selected.assignment();
                                let schedule_actor = PayrollScheduleCommandActor {
                                    user_id: actor.user_id.clone(),
                                    assignment_id: assignment.id.as_str().to_owned(),
                                    role: assignment.role.clone(),
                                    permissions: current.command_iam_metadata().permissions.clone(),
                                    company_id: company.as_str().to_owned(),
                                    holding_id: holding.as_str().to_owned(),
                                    scope_kind: match assignment.scope_kind {
                                        WorkScopeKind::Holding => "holding",
                                        WorkScopeKind::Branch => "branch",
                                        WorkScopeKind::Department => "department",
                                    }
                                    .to_owned(),
                                };
                                let data = save_payroll_schedule(
                                    &mut *connection,
                                    &schedule_actor,
                                    &key,
                                    &group_id,
                                    input.enabled,
                                    input.pay_delay_days,
                                    input.anchor_date.as_deref(),
                                    input.expected_version,
                                    now.get(),
                                )
                                .await?;
                                complete_payroll_purchase(boundary, connection, &holding).await?;
                                serde_json::to_value(data).map_err(|_| scope())?
                            }
                        };
                        Ok(PayrollCommandHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

fn command_key(
    key: Option<erpx_platform_shared_server::public::CommandKey>,
) -> Result<erpx_platform_shared_server::public::CommandKey, BusinessError> {
    key.ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
    })
}

struct ScheduleInput {
    enabled: bool,
    pay_delay_days: i64,
    anchor_date: Option<String>,
    expected_version: i64,
}

fn schedule_input(body: &Value) -> Result<ScheduleInput, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "PAYROLL_SCHEDULE_REQUEST_INVALID",
            "The payroll schedule request is invalid.",
        )
    };
    let enabled = body.get("enabled").and_then(Value::as_bool).ok_or_else(invalid)?;
    let pay_delay_days = body
        .get("payDelayDays")
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    let anchor_date = match body.get("anchorDate") {
        None | Some(Value::Null) => None,
        Some(Value::String(date)) => Some(date.clone()),
        _ => return Err(invalid()),
    };
    let expected_version = body
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    Ok(ScheduleInput {
        enabled,
        pay_delay_days,
        anchor_date,
        expected_version,
    })
}

pub struct PeoplePayrollBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<PeoplePayrollService<C>>,
}

impl<C: Clock + Send + Sync + 'static> PeoplePayrollBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<PeoplePayrollService<C>>,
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
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        Ok((inbound.into_proof(), captured))
    }
}

impl<C: Clock + Send + Sync + 'static> PayrollCommandHttpBackend for PeoplePayrollBackend<C> {
    fn command<'a>(
        &'a self,
        request: PayrollCommandHttpRequest<'a>,
    ) -> PayrollCommandHttpFuture<'a, PayrollCommandHttpResponse> {
        Box::pin(async move {
            let (proof, captured) = self.context(request.headers)?;
            let mutation = request.kind.is_mutation();
            let company = self.service.company().clone();
            self.service
                .command(
                    request.host,
                    proof,
                    move || {
                        if mutation {
                            captured.resolve()
                        } else {
                            captured.resolve_read(company)
                        }
                    },
                    request.kind.clone(),
                    request.body.clone(),
                    request.key.cloned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PayrollReadHttpBackend for PeoplePayrollBackend<C> {
    fn read<'a>(
        &'a self,
        request: PayrollReadHttpRequest<'a>,
    ) -> PayrollReadHttpFuture<'a, PayrollReadHttpResponse> {
        Box::pin(async move {
            let (proof, captured) = self.context(request.headers)?;
            let company = self.service.company().clone();
            match request.kind {
                PayrollReadHttpKind::Summary { pay_month } => self
                    .service
                    .summary(
                        request.host,
                        proof,
                        move || captured.resolve_read(company),
                        pay_month,
                    )
                    .await
                    .map_err(business),
                PayrollReadHttpKind::Runs => self
                    .service
                    .runs(request.host, proof, move || captured.resolve_read(company))
                    .await
                    .map_err(business),
                PayrollReadHttpKind::History { cursor } => self
                    .service
                    .history(
                        request.host,
                        proof,
                        move || captured.resolve_read(company),
                        cursor,
                    )
                    .await
                    .map_err(business),
                PayrollReadHttpKind::WorkRows => self
                    .service
                    .work_rows(request.host, proof, move || captured.resolve_read(company))
                    .await
                    .map_err(business),
            }
        })
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<PayrollReadHttpTarget>) -> Result<axum::Router, BusinessError> {
    people_payroll_router(targets)
}

/// Configured Holding binding shared by employee calendar and directory reads.
/// Each read retains its own authority and source locks.
#[cfg(feature = "private-field-api")]
pub(crate) struct HoldingPeopleReadBackend<C> {
    pub inspector: Arc<HoldingWorkContextInspector>,
    pub preferences: crate::native_account_preferences::NativeAccountPreferenceService<C>,
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub holding_id: String,
}

#[cfg(feature = "private-field-api")]
#[derive(Clone, Copy)]
struct LeaveCalendarSources(PackageEnforcementMode);

#[cfg(feature = "private-field-api")]
impl HoldingWorkSourcePreparation for LeaveCalendarSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_account_work_roles(connection, false).await?;
            if self.0 != PackageEnforcementMode::Disabled {
                lock_purchase_read_sources(connection).await?;
            }
            Ok(())
        })
    }
}

#[cfg(feature = "private-field-api")]
struct WorkforceHistory<'a> {
    holding: &'a HoldingId,
    company: &'a CompanyId,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
}
#[cfg(feature = "private-field-api")]
impl PgLeaveCalendarAuthority for WorkforceHistory<'_> {
    fn authorize<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _: &'a LeaveCalendarAuthorityContext,
    ) -> CalendarFuture<'a, ()> {
        Box::pin(async move {
            if self.mode != PackageEnforcementMode::Disabled {
                let catalogue = current_package_catalogue()?;
                PgCompanyPurchaseReader::new(
                    self.holding.clone(),
                    self.company.clone(),
                    connection,
                    &catalogue,
                )
                .inspect(
                    &PurchaseRequest {
                        capabilities: vec!["people.workforce".into()],
                        purpose: CapabilityPurpose::History,
                        mode: self.mode,
                    },
                    self.now,
                )
                .await
                .map_err(business)?
                .require_allowed()?;
            }
            Ok(())
        })
    }
}

#[cfg(feature = "private-field-api")]
fn calendar_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before retrying.",
    )
}

#[cfg(feature = "private-field-api")]
#[derive(Clone)]
struct CalendarReadSelection {
    company: Option<CompanyId>,
    branch: Option<String>,
    department: Option<String>,
    user: Option<UserId>,
}

#[cfg(feature = "private-field-api")]
fn calendar_header<'a>(
    headers: &'a HeaderMap,
    name: &str,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map_err(|_| calendar_context_changed()))
        .transpose()?;
    if values.next().is_some() {
        return Err(calendar_context_changed());
    }
    Ok(first)
}

#[cfg(feature = "private-field-api")]
impl<C> HoldingPeopleReadBackend<C> {
    fn read_selection(&self, headers: &HeaderMap) -> Result<CalendarReadSelection, BusinessError> {
        let (branch, department) = self.scopes.slugs(headers)?;
        let key = format!("erpx_company_{}=", self.holding_id);
        let mut cookies = headers
            .get_all("cookie")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|cookie| cookie.split(';'))
            .filter_map(|pair| pair.trim().strip_prefix(&key));
        let cookie = cookies.next();
        if cookies.next().is_some() {
            return Err(calendar_context_changed());
        }
        let company = calendar_header(headers, "x-erpx-requested-company")?
            .or(calendar_header(headers, "x-erpx-context-company")?)
            .or(cookie)
            .map(|value| CompanyId::new(value).map_err(|_| calendar_context_changed()))
            .transpose()?;
        let user = calendar_header(headers, "x-erpx-context-user")?
            .map(|value| UserId::new(value).map_err(|_| calendar_context_changed()))
            .transpose()?;
        Ok(CalendarReadSelection {
            company,
            branch,
            department,
            user,
        })
    }
}

#[cfg(feature = "private-field-api")]
type CompanyPreference = (String, Option<String>);

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> HoldingPeopleReadBackend<C> {
    async fn company_preference(
        &self,
        host: &str,
        proof: &DeviceProof,
    ) -> Result<CompanyPreference, BusinessError> {
        let hint = self
            .preferences
            .read(host.to_owned(), proof.clone())
            .await
            .map_err(|error| {
                let error = business(error);
                if error.kind == FailureKind::Unauthenticated {
                    BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in to continue.",
                    )
                } else {
                    error
                }
            })?;
        Ok((
            hint.session_id,
            hint.company.map(|company| company.company_id),
        ))
    }
}

#[cfg(feature = "private-field-api")]
async fn initial_company(
    connection: &mut PgConnection,
    account: &HoldingAccountScope,
    preference: Option<CompanyPreference>,
    now: i64,
) -> Result<CompanyId, Error> {
    let (session, preferred) = preference.ok_or_else(calendar_context_changed)?;
    if session != account.session_id().as_str() {
        return Err(calendar_context_changed().into());
    }
    if let Some(company) = preferred {
        return Ok(CompanyId::new(company)?);
    }
    let eligible = read_account_companies(connection, account, now).await?;
    let [company] = eligible.as_slice() else {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "COMPANY_REQUIRED",
            "Choose a Company to continue.",
        )
        .into());
    };
    Ok(CompanyId::new(company.id.clone())?)
}

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> LeaveCalendarHttpBackend for HoldingPeopleReadBackend<C> {
    fn read<'a>(
        &'a self,
        request: LeaveCalendarHttpRequest<'a>,
    ) -> CalendarFuture<'a, LeaveCalendarMonth> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let selection = self.read_selection(request.headers);
            let headers = request.headers.clone();
            let mode = payroll_purchase_mode()?;
            let clock = self.clock.clone();
            let host = request.host.to_owned();
            let month = request.month.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let proof = inbound.into_proof();
            // The preference nominates a Company. The Holding transaction
            // independently verifies the same session and current Work authority.
            let preferences = if selection
                .as_ref()
                .is_ok_and(|selection| selection.company.is_none())
            {
                Some(self.company_preference(&host, &proof).await?)
            } else {
                None
            };
            self.inspector
                .with_holding_account(
                    request.host,
                    proof,
                    LeaveCalendarSources(mode),
                    move |connection, account| {
                        let preferences = preferences.clone();
                        let (clock, host, month, holding_slug, selection, headers) = (
                            clock.clone(),
                            host.clone(),
                            month.clone(),
                            holding_slug.clone(),
                            selection.clone(),
                            headers.clone(),
                        );
                        Box::pin(async move {
                            let selectors = selection?;
                            let now = clock.now();
                            let company = if let Some(company) = selectors.company {
                                company
                            } else {
                                initial_company(connection, account, preferences, now.get()).await?
                            };
                            let mut headers = headers;
                            let has_rendered_role = [
                                "x-erpx-context-assignment",
                                "x-erpx-context-revision",
                                "x-erpx-context-assignment-version",
                            ]
                            .into_iter()
                            .any(|header| headers.contains_key(header));
                            if !has_rendered_role {
                                // A Company-only header also served as an initial-read hint.
                                let company_hint =
                                    calendar_header(&headers, "x-erpx-context-company")?;
                                if company_hint.is_some_and(|value| value != company.as_str()) {
                                    return Err(calendar_context_changed().into());
                                }
                                headers.remove("x-erpx-context-company");
                            }
                            let input = CapturedHoldingMutation::capture(
                                &headers,
                                selectors.branch,
                                selectors.department,
                            )
                            .resolve_read(company)?;
                            let scope = account.workspace(input);
                            let current =
                                read_account_work_roles(connection, &scope, now.get(), false)
                                    .await?;
                            let selection = current
                                .selection()
                                .filter(|selection| selection.expires_at > now.get())
                                .ok_or_else(calendar_context_changed)?;
                            let assignment_id = selection
                                .assignment_id
                                .as_deref()
                                .ok_or_else(calendar_context_changed)?;
                            let assignment_version = selection
                                .assignment_version
                                .ok_or_else(calendar_context_changed)?;
                            let selected = current.eligible().any(|choice| {
                                choice.assignment().id.as_str() == assignment_id
                                    && choice.assignment().version == assignment_version
                            });
                            let work = scope.request();
                            if !selected
                                || selectors
                                    .user
                                    .as_ref()
                                    .is_some_and(|user| user != current.user_id())
                                || work.expected.as_ref().is_some_and(|expected| {
                                    expected.assignment_id.as_str() != assignment_id
                                        || expected.assignment_version != assignment_version
                                        || expected.revision != selection.revision
                                })
                            {
                                return Err(calendar_context_changed().into());
                            }
                            let context = LeaveCalendarAuthorityContext {
                                host,
                                holding_slug,
                                company_id: work.company_id.as_str().into(),
                                user_id: current.user_id().as_str().into(),
                                assignment_id: assignment_id.into(),
                                revision: selection.revision,
                                assignment_version,
                            };
                            let history = WorkforceHistory {
                                holding: &work.holding_id,
                                company: &work.company_id,
                                mode,
                                now,
                            };
                            let calendar = read_authorized_on_connection(
                                connection, &context, &month, &history,
                            )
                            .await?;
                            current
                                .require_current(connection, &scope, clock.now().get())
                                .await?;
                            Ok(calendar)
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(feature = "private-field-api")]
#[derive(Clone, Copy)]
struct DirectorySources;

#[cfg(feature = "private-field-api")]
impl HoldingWorkSourcePreparation for DirectorySources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_account_work_roles(connection, false).await?;
            lock_account_work_presentation_sources(connection).await
        })
    }
}

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> HoldingDirectoryBackend for HoldingPeopleReadBackend<C> {
    fn read<'a>(
        &'a self,
        host: &'a str,
        source_headers: &'a HeaderMap,
    ) -> HoldingDirectoryFuture<'a, HoldingPeopleDirectory> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, source_headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            if unique_request_header(source_headers, "origin")?
                .is_some_and(|origin| origin != inbound.expected_origin())
            {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
            let proof = inbound.into_proof();
            let requested = self.read_selection(source_headers);
            let preferences = if requested.as_ref().is_ok_and(|selection| {
                selection.branch.is_none()
                    && selection.department.is_none()
                    && selection.company.is_none()
            }) {
                Some(self.company_preference(host, &proof).await?)
            } else {
                None
            };
            let headers = source_headers.clone();
            let clock = self.clock.clone();
            self.inspector
                .with_holding_account(host, proof, DirectorySources, move |connection, account| {
                    let (requested, mut headers, preferences, clock) = (
                        requested.clone(),
                        headers.clone(),
                        preferences.clone(),
                        clock.clone(),
                    );
                    Box::pin(async move {
                        use erpx_organization_server::public::{
                            PgOrganizationReader, WorkspaceRouteQuery, resolve_workspace,
                        };
                        let requested = requested?;
                        let now = clock.now().get();
                        let company =
                            if requested.branch.is_some() || requested.department.is_some() {
                                let query = WorkspaceRouteQuery::new(
                                    requested.branch.clone(),
                                    requested.department.clone(),
                                    None,
                                )?;
                                resolve_workspace(
                                    &mut PgOrganizationReader::new(
                                        account.holding_id().clone(),
                                        connection,
                                    ),
                                    &query,
                                )
                                .await?
                                .ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::NotFound,
                                        "WORKSPACE_NOT_FOUND",
                                        "Workspace not found.",
                                    )
                                })?
                                .company()
                                .company_id
                                .clone()
                            } else if let Some(company) = requested.company {
                                company
                            } else {
                                initial_company(connection, account, preferences, now).await?
                            };
                        if ![
                            "x-erpx-context-assignment",
                            "x-erpx-context-revision",
                            "x-erpx-context-assignment-version",
                        ]
                        .iter()
                        .any(|name| headers.contains_key(*name))
                        {
                            if calendar_header(&headers, "x-erpx-context-company")?
                                .is_some_and(|hint| hint != company.as_str())
                            {
                                return Err(calendar_context_changed().into());
                            }
                            headers.remove("x-erpx-context-company");
                        }
                        let input = CapturedHoldingMutation::capture(
                            &headers,
                            requested.branch,
                            requested.department,
                        )
                        .resolve_read(company)?;
                        let workspace = account.workspace(input);
                        let presentation = read_account_work_presentation(
                            connection,
                            &workspace,
                            "people-public-directory",
                            true,
                            now,
                        )
                        .await?;
                        let context = presentation.context;
                        if requested
                            .user
                            .as_ref()
                            .is_some_and(|user| user != context.user_id())
                        {
                            return Err(calendar_context_changed().into());
                        }
                        let selected = context.selection();
                        let assignment = selected.assignment();
                        let holding_id = context.holding_id().as_str();
                        let company_id = selected.workspace().company_id.as_str();
                        let directory = read_directory_on_connection(
                            connection,
                            &HoldingDirectoryScope {
                                holding_id: holding_id.into(),
                                binding_id: account.holding_id().as_str().into(),
                                company_id: company_id.into(),
                                scope_holding_id: Some(holding_id.into()),
                                scope_company_id: Some(company_id.into()),
                                assignment_id: assignment.id.as_str().into(),
                                user_id: context.user_id().as_str().into(),
                                role: assignment.role.clone(),
                                assignment_scope: match assignment.scope_kind {
                                    WorkScopeKind::Holding => "holding",
                                    WorkScopeKind::Branch => "branch",
                                    WorkScopeKind::Department => "department",
                                }
                                .into(),
                            },
                            now,
                        )
                        .await?;
                        let finished = clock.now().get();
                        if finished >= context.expires_at() {
                            return Err(calendar_context_changed().into());
                        }
                        workspace.require_current(connection, finished).await?;
                        Ok(directory)
                    })
                })
                .await
                .map_err(business)
        })
    }
}
