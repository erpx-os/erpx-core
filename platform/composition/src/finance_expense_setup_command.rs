use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::owner_read::{SETTLEMENT_SOURCES, statement as owner_read_statement};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, lock_commercial_authority_sources,
};
use erpx_commerce_server::public::expense_posting_setup as commerce_expense;
use erpx_finance_server::public::finance_expense_mapping_command::{
    ExpenseMappingActor, ExpenseMappingFacts, ExpenseMappingPort, ExpenseMappingResult,
    ExpenseMappingView, SalesDefaultsIdentity as FinanceSalesDefaultsIdentity,
    expense_mapping_view, initialize_expense_mapping,
};
use erpx_finance_server::public::finance_expense_mapping_command_http::{
    FinanceExpenseMappingCommandHttpBackend, FinanceExpenseMappingCommandHttpFuture,
    FinanceExpenseMappingInitializeRequest, FinanceExpenseMappingViewRequest,
};
use erpx_finance_server::public::finance_expense_setup_command::{
    ExpenseSetupActor, ExpenseSetupFacts, ExpenseSourcePort, ExpenseSourceState,
    confirm_expense_prerequisite, create_expense_prerequisite, expense_setup_view,
    lock_finance_expense_setup_command_sources, ExpenseConfirm, ExpenseCreate,
};
use erpx_finance_server::public::finance_expense_setup_command_http::{
    FinanceExpenseSetupCommandHttpBackend, FinanceExpenseSetupCommandHttpFuture,
    FinanceExpenseSetupConfirmationRequest, FinanceExpenseSetupCreateRequest,
    FinanceExpenseSetupViewBundle, FinanceExpenseSetupViewRequest,
};
use erpx_finance_server::public::native_finance_lock_sql::lock_statement as finance_lock_statement;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    command_metadata::project_command_iam,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    queued_command_lock::lock_queued_command_authority,
    selected_command_authority::require_selected_actor_current,
    work_context::WorkScopeKind,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const CAPABILITIES: [&str; 2] = ["people.directory", "people.expenses"];

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_EXPENSE_SETUP_COMMAND_UNAVAILABLE",
        "The expense setup command is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn opt_json_str(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_str)
}

#[derive(Clone, Copy)]
struct ExpenseSetupSources;

impl HoldingWorkSourcePreparation for ExpenseSetupSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_expense_setup_command_sources(c).await?;
            lock_commercial_authority_sources(c).await?;
            lock_queued_command_authority(c).await
        })
    }
}

fn iam_json(current: &AuthorizedWorkContext) -> Result<(String, Value), BusinessError> {
    let iam = serde_json::to_value(project_command_iam(current)?).map_err(|_| unavailable())?;
    let object = iam.as_object().ok_or_else(unavailable)?;
    let field = |key: &str| {
        object
            .get(key)
            .cloned()
            .unwrap_or(serde_json::Value::Null)
            .to_string()
    };
    let mut text = String::from("{");
    text.push_str("\"personUserIds\":");
    text.push_str(&field("personUserIds"));
    text.push_str(",\"emergencyUntil\":");
    text.push_str(&field("emergencyUntil"));
    text.push_str(",\"roleRevision\":");
    text.push_str(&field("roleRevision"));
    text.push_str(",\"identityVersion\":");
    text.push_str(&field("identityVersion"));
    text.push_str(",\"permissions\":");
    text.push_str(&field("permissions"));
    if object.contains_key("hrAppointmentVersion") {
        text.push_str(",\"hrAppointmentVersion\":");
        text.push_str(&field("hrAppointmentVersion"));
    }
    text.push_str(",\"grantablePermissions\":");
    text.push_str(&field("grantablePermissions"));
    text.push_str(",\"principalId\":");
    text.push_str(&field("principalId"));
    text.push_str(",\"personId\":");
    text.push_str(&field("personId"));
    text.push_str(",\"freshUntil\":");
    text.push_str(&field("freshUntil"));
    text.push('}');
    Ok((text, iam))
}

fn scope_kind(assignment: &erpx_identity_access_server::public::work_context::WorkAssignmentFact) -> String {
    match assignment.scope_kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    }
    .to_owned()
}

fn setup_actor(
    current: &AuthorizedWorkContext,
) -> Result<ExpenseSetupActor, BusinessError> {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    let (iam_text, iam_value) = iam_json(current)?;
    Ok(ExpenseSetupActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        session_id: current.session_id().as_str().to_owned(),
        revision: selection.revision(),
        assignment_version: assignment.version,
        authority: None,
        iam: Some(iam_value),
        iam_json: iam_text,
        company_id: workspace.company_id.as_str().to_owned(),
        holding_id: current.holding_id().as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        scope_kind: scope_kind(assignment),
        scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().to_owned())
            .unwrap_or_default(),
    })
}

fn mapping_actor(current: &AuthorizedWorkContext) -> ExpenseMappingActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    ExpenseMappingActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        scope_kind: scope_kind(assignment),
    }
}

fn identity_string(current: &AuthorizedWorkContext) -> Result<String, BusinessError> {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    let (iam_text, _) = iam_json(current)?;
    Ok(format!(
        "[{},{},{},{},{},{},{},null,{}]",
        json_str(current.holding_id().as_str()),
        json_str(workspace.company_id.as_str()),
        opt_json_str(
            &workspace
                .branch_id
                .as_ref()
                .map(|id| id.as_str().to_owned())
        ),
        opt_json_str(
            &workspace
                .department_id
                .as_ref()
                .map(|id| id.as_str().to_owned())
        ),
        json_str(current.user_id().as_str()),
        json_str(assignment.id.as_str()),
        json_str(&assignment.role),
        iam_text,
    ))
}

async fn purchase_flags(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<(bool, bool), Error> {
    if mode != PackageEnforcementMode::Enforced {
        return Ok((true, true));
    }
    let inspection = PgCompanyPurchaseReader::new(
        holding.clone(),
        company.clone(),
        &mut *c,
        catalogue,
    )
    .inspect(
        &PurchaseRequest {
            capabilities: CAPABILITIES.iter().map(|v| (*v).to_owned()).collect(),
            purpose,
            mode: PackageEnforcementMode::Enforced,
        },
        now,
    )
    .await?;
    let flag = |capability: &str| {
        inspection
            .access
            .iter()
            .find(|access| access.capability == capability)
            .is_some_and(|access| access.allowed_by_mode)
    };
    Ok((flag(CAPABILITIES[0]), flag(CAPABILITIES[1])))
}

async fn inspect_witness(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<Option<PurchaseWitness>, Error> {
    let inspection = PgCompanyPurchaseReader::new(
        holding.clone(),
        company.clone(),
        &mut *c,
        catalogue,
    )
    .inspect(
        &PurchaseRequest {
            capabilities: CAPABILITIES.iter().map(|v| (*v).to_owned()).collect(),
            purpose,
            mode: PackageEnforcementMode::Enforced,
        },
        now,
    )
    .await?;
    Ok(Some(inspection.require_allowed()?.clone()))
}

async fn revalidate_witness(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    witness: &PurchaseWitness,
    now: TimestampMillis,
) -> Result<(), Error> {
    PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
        .revalidate(witness, now)
        .await?
        .require_allowed()?;
    Ok(())
}

async fn assert_modules(c: &mut PgConnection, company_id: &str) -> Result<(), Error> {
    for module in ["people_payroll", "finance"] {
        assert_production_module_enabled_pg(c, company_id, module).await?;
    }
    Ok(())
}

struct ExpensePorts<'a> {
    current: &'a AuthorizedWorkContext,
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    clock: &'a (dyn Clock + Send + Sync),
    mode: PackageEnforcementMode,
}

impl ExpensePorts<'_> {
    fn now(&self) -> TimestampMillis {
        self.clock.now()
    }

    async fn authority_recheck(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_selected_actor_current(c, self.current, self.now().get()).await?;
        assert_modules(c, self.company.as_str()).await
    }
}

impl ExpenseSourcePort for ExpensePorts<'_> {
    fn expense_source<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ExpenseSourceState, Error>> + Send + 'a>> {
        Box::pin(async move {
            let state = commerce_expense::expense_prerequisite_source(connection, company_id)
                .await?;
            Ok(ExpenseSourceState {
                configured: state.configured,
                mapping_valid: state.mapping_valid,
                chart_id: state.chart_id,
                currency: state.currency,
                defaults_json: state.defaults_json,
                history: state.history,
                defaults_required: state.defaults_required,
                image: state.image,
            })
        })
    }

    fn authority_stamp<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExpenseSetupActor,
        permission: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, Error>> + Send + 'a>> {
        Box::pin(async move {
            if actor.scope_kind != "holding"
                || actor.branch_id.is_some()
                || actor.department_id.is_some()
            {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "COMPANY_FINANCE_REQUIRED",
                    "Use a current Company Finance assignment for Expense prerequisites.",
                )
                .into());
            }
            self.current.require_permission("finance.read")?;
            self.current.require_permission(permission)?;
            self.authority_recheck(connection).await?;
            let stamp = identity_string(self.current)?;
            Ok(stamp)
        })
    }

    fn source_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>> {
        Box::pin(async move { commerce_expense::expense_source_locks(connection).await })
    }
}

impl ExpenseMappingPort for ExpensePorts<'_> {
    fn snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExpenseMappingActor,
        facts: &'a ExpenseMappingFacts,
    ) -> Pin<Box<dyn Future<Output = Result<ExpenseMappingView, Error>> + Send + 'a>> {
        Box::pin(async move {
            let permission = if facts.has_write_permission {
                "finance.write"
            } else {
                "finance.approve"
            };
            self.current.require_permission("finance.read")?;
            self.current.require_permission(permission)?;
            commerce_expense::expense_source_locks(connection).await?;
            self.authority_recheck(connection).await?;
            let (dir_history, exp_history) = purchase_flags(
                connection,
                self.holding,
                self.company,
                self.catalogue,
                self.mode,
                CapabilityPurpose::History,
                self.now(),
            )
            .await?;
            if !(dir_history && exp_history) {
                return Ok(ExpenseMappingView {
                    company_id: actor.company_id.clone(),
                    available: false,
                    configured: None,
                    version: None,
                    can_configure: false,
                    context_key: None,
                    configuration: None,
                    charts: Vec::new(),
                    accounts: Vec::new(),
                    expected_sales_defaults: None,
                    approved_sales_defaults: None,
                    unavailable_reason: Some("purchase-required".to_owned()),
                });
            }
            let (dir_new, exp_new) = purchase_flags(
                connection,
                self.holding,
                self.company,
                self.catalogue,
                self.mode,
                CapabilityPurpose::NewWork,
                self.now(),
            )
            .await?;
            let new_work = dir_new && exp_new;
            let identity = identity_string(self.current)?;
            let snap = commerce_expense::expense_mapping_snapshot(
                connection,
                &actor.company_id,
                &identity,
                self.current.has_permission("finance.write"),
                new_work,
            )
            .await?;
            self.authority_recheck(connection).await?;
            if self.mode == PackageEnforcementMode::Enforced {
                let witness = inspect_witness(
                    connection,
                    self.holding,
                    self.company,
                    self.catalogue,
                    CapabilityPurpose::History,
                    self.now(),
                )
                .await?;
                if let Some(witness) = witness {
                    revalidate_witness(
                        connection,
                        self.holding,
                        self.company,
                        self.catalogue,
                        &witness,
                        self.now(),
                    )
                    .await?;
                }
            }
            Ok(ExpenseMappingView {
                company_id: actor.company_id.clone(),
                available: true,
                configured: Some(snap.configured),
                version: Some(snap.version),
                can_configure: snap.can_configure,
                context_key: Some(snap.context_key),
                configuration: snap.configuration.map(|config| {
                    erpx_finance_server::public::finance_expense_mapping_command::ExpenseMappingConfiguration {
                        chart_id: config.chart_id,
                        currency: config.currency,
                        receivable_account_id: config.receivable_account_id,
                        payable_account_id: config.payable_account_id,
                        revenue_account_id: config.revenue_account_id,
                        inventory_account_id: config.inventory_account_id,
                        clearing_account_id: config.clearing_account_id,
                        cogs_account_id: config.cogs_account_id,
                        input_tax_account_id: config.input_tax_account_id,
                        output_tax_account_id: config.output_tax_account_id,
                        cash_account_id: config.cash_account_id,
                    }
                }),
                charts: snap
                    .charts
                    .iter()
                    .map(|row| {
                        erpx_finance_server::public::finance_expense_mapping_command::ExpenseMappingChartChoice {
                            id: row.id.clone(),
                            name: row.name.clone(),
                            base_currency: row.base_currency.clone(),
                        }
                    })
                    .collect(),
                accounts: snap
                    .accounts
                    .iter()
                    .map(|row| {
                        erpx_finance_server::public::finance_expense_mapping_command::ExpenseMappingAccountChoice {
                            id: row.id.clone(),
                            chart_id: row.chart_id.clone(),
                            code: row.code.clone(),
                            name: row.name.clone(),
                            category: row.category.clone(),
                            currency: row.currency.clone().unwrap_or_default(),
                            control_kind: row.control_kind.clone(),
                        }
                    })
                    .collect(),
                expected_sales_defaults: snap
                    .expected_sales_defaults
                    .map(|identity| FinanceSalesDefaultsIdentity {
                        id: identity.id,
                        version: identity.version,
                    }),
                approved_sales_defaults: snap.approved_sales_defaults.map(|row| {
                    erpx_finance_server::public::finance_expense_mapping_command::ApprovedSalesDefaults {
                        id: row.id,
                        version: row.version,
                        chart_id: row.chart_id,
                        currency: row.currency,
                        receivable_account_id: row.receivable_account_id,
                        revenue_account_id: row.revenue_account_id,
                        tax_account_id: row.tax_account_id,
                    }
                }),
                unavailable_reason: snap.unavailable_reason,
            })
        })
    }

    fn initialize<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExpenseMappingActor,
        _facts: &'a ExpenseMappingFacts,
        command: &'a erpx_platform_shared_server::public::CommandKey,
        input: &'a erpx_finance_server::public::finance_expense_mapping_command::ExpenseMappingInput,
    ) -> Pin<Box<dyn Future<Output = Result<ExpenseMappingResult, Error>> + Send + 'a>> {
        Box::pin(async move {
            self.current.require_permission("finance.read")?;
            self.current.require_permission("finance.write")?;
            if let Some(sql) = owner_read_statement(SETTLEMENT_SOURCES) {
                sqlx::query(sqlx::AssertSqlSafe(sql))
                    .execute(&mut *connection)
                    .await?;
            }
            commerce_expense::expense_source_write_locks(connection).await?;
            self.authority_recheck(connection).await?;
            let key = command.as_str().to_owned();
            let receipt = commerce_expense::expense_receipt_exists(
                connection,
                &key,
                &actor.user_id,
                &actor.company_id,
            )
            .await?;
            let purpose = if receipt {
                CapabilityPurpose::History
            } else {
                CapabilityPurpose::NewWork
            };
            let witness = if self.mode == PackageEnforcementMode::Enforced {
                inspect_witness(
                    connection,
                    self.holding,
                    self.company,
                    self.catalogue,
                    purpose,
                    self.now(),
                )
                .await?
            } else {
                None
            };
            let commerce_input = commerce_expense::ExpenseMappingInput {
                context_key: input.context_key.clone(),
                reason: input.reason.clone(),
                config: commerce_expense::ExpenseMappingConfig {
                    chart_id: input.chart_id.clone(),
                    currency: input.currency.clone(),
                    receivable_account_id: input.receivable_account_id.clone(),
                    payable_account_id: input.payable_account_id.clone(),
                    revenue_account_id: input.revenue_account_id.clone(),
                    inventory_account_id: input.inventory_account_id.clone(),
                    clearing_account_id: input.clearing_account_id.clone(),
                    cogs_account_id: input.cogs_account_id.clone(),
                    input_tax_account_id: input.input_tax_account_id.clone(),
                    output_tax_account_id: input.output_tax_account_id.clone(),
                    cash_account_id: input.cash_account_id.clone(),
                },
                expected_sales_defaults: input
                    .expected_sales_defaults
                    .clone()
                    .map(|identity| {
                        identity.map(|inner| commerce_expense::SalesDefaultsIdentity {
                            id: inner.id,
                            version: inner.version,
                        })
                    }),
            };
            let identity = identity_string(self.current)?;
            let outcome = commerce_expense::initialize_expense_mapping(
                connection,
                &actor.company_id,
                &actor.user_id,
                &identity,
                &key,
                &commerce_input,
                self.now().get(),
            )
            .await?;
            for kind in [
                "finance_lock_book_projection_immediate",
                "finance_lock_book_projection_deferred",
                "finance_lock_all_constraints_immediate",
            ] {
                let plan = finance_lock_statement(kind).ok_or_else(unavailable)?;
                if plan.bind_count != 0 {
                    return Err(unavailable().into());
                }
                sqlx::query(sqlx::AssertSqlSafe(plan.sql))
                    .execute(&mut *connection)
                    .await?;
            }
            self.authority_recheck(connection).await?;
            if let Some(witness) = &witness {
                revalidate_witness(
                    connection,
                    self.holding,
                    self.company,
                    self.catalogue,
                    witness,
                    self.now(),
                )
                .await?;
            }
            Ok(ExpenseMappingResult {
                id: outcome.id,
                status: outcome.status,
                version: outcome.version,
            })
        })
    }
}

pub struct FinanceExpenseSetupCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl FinanceExpenseSetupCommandBackend {
    fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation, CompanyId), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let company = unique_request_header(headers, "x-erpx-context-company")?
            .filter(|value| !value.is_empty() && value.len() <= 200)
            .ok_or_else(scope)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        Ok((
            inbound.into_proof(),
            captured,
            CompanyId::new(company)?,
        ))
    }

    async fn run<T, F>(
        &self,
        host: &str,
        headers: &HeaderMap,
        permission: &str,
        destination: &str,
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
        let (proof, captured, company) = self.session(headers)?;
        let input_company = company.clone();
        let holding = self.holding.clone();
        let clock = self.clock.clone();
        let permission = permission.to_owned();
        let destination = destination.to_owned();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let request = if mutation {
                        captured.resolve()?
                    } else {
                        captured.resolve_read(input_company.clone())?
                    };
                    if request.company_id != input_company {
                        return Err(scope());
                    }
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("finance".into()),
                    destination: destination.into(),
                    api: true,
                },
                ExpenseSetupSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let action = action.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        require_selected_actor_current(c, current, clock.now().get()).await?;
                        action(c, current).await
                    })
                },
            )
            .await
            .map_err(business)
    }

    fn mapping_facts(current: &AuthorizedWorkContext) -> ExpenseMappingFacts {
        ExpenseMappingFacts {
            has_read_permission: current.has_permission("finance.read"),
            has_write_permission: current.has_permission("finance.write"),
            has_approve_permission: current.has_permission("finance.approve"),
        }
    }
}

async fn setup_facts(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<ExpenseSetupFacts, Error> {
    let (dir_history, exp_history) = purchase_flags(
        c,
        holding,
        company,
        catalogue,
        mode,
        CapabilityPurpose::History,
        now,
    )
    .await?;
    let (dir_new, exp_new) = purchase_flags(
        c,
        holding,
        company,
        catalogue,
        mode,
        CapabilityPurpose::NewWork,
        now,
    )
    .await?;
    Ok(ExpenseSetupFacts {
        has_read_permission: current.has_permission("finance.read"),
        has_write_permission: current.has_permission("finance.write"),
        has_approve_permission: current.has_permission("finance.approve"),
        people_directory_history: dir_history,
        people_directory_new_work: dir_new,
        people_expenses_history: exp_history,
        people_expenses_new_work: exp_new,
        enforcement_disabled: mode == PackageEnforcementMode::Disabled,
    })
}

impl FinanceExpenseSetupCommandHttpBackend for FinanceExpenseSetupCommandBackend {
    fn view<'a>(
        &'a self,
        request: FinanceExpenseSetupViewRequest<'a>,
    ) -> FinanceExpenseSetupCommandHttpFuture<'a, FinanceExpenseSetupViewBundle> {
        Box::pin(async move {
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            self.run(
                request.host,
                request.headers,
                "finance.read",
                "finance/expense-setup",
                false,
                move |c, current| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        let ports = ExpensePorts {
                            current,
                            holding: &holding,
                            company: &company,
                            catalogue: &catalogue,
                            clock: &*clock,
                            mode,
                        };
                        let actor = setup_actor(current)?;
                        let facts = setup_facts(
                            c,
                            current,
                            &holding,
                            &company,
                            &catalogue,
                            mode,
                            clock.now(),
                        )
                        .await?;
                        let prerequisites =
                            expense_setup_view(c, &actor, &facts, &ports).await?;
                        let mactor = mapping_actor(current);
                        let mfacts = Self::mapping_facts(current);
                        let mapping =
                            expense_mapping_view(c, &mactor, &mfacts, Some(&ports)).await?;
                        let mapping_value = serde_json::to_value(&mapping)
                            .map_err(|_| unavailable())?;
                        let context = serde_json::to_value(
                            crate::finance_journal_detail::rendered(current)?,
                        )
                        .map_err(|_| unavailable())?;
                        Ok(FinanceExpenseSetupViewBundle {
                            prerequisites,
                            mapping: mapping_value,
                            context,
                        })
                    })
                },
            )
            .await
        })
    }

    fn create<'a>(
        &'a self,
        request: FinanceExpenseSetupCreateRequest<'a>,
    ) -> FinanceExpenseSetupCommandHttpFuture<'a, Value> {
        Box::pin(async move {
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let permission = if request.kind
                == erpx_finance_server::public::finance_expense_setup_command::ExpenseSetupKind::Rate
            {
                "finance.approve"
            } else {
                "finance.write"
            };
            let key = request.key.clone();
            let kind = request.kind;
            let context_key = request.context_key.to_owned();
            let input = request.input.clone();
            let destination = match kind {
                erpx_finance_server::public::finance_expense_setup_command::ExpenseSetupKind::Chart => "finance/expense-setup/charts",
                erpx_finance_server::public::finance_expense_setup_command::ExpenseSetupKind::Account => "finance/expense-setup/accounts",
                erpx_finance_server::public::finance_expense_setup_command::ExpenseSetupKind::Period => "finance/expense-setup/periods",
                erpx_finance_server::public::finance_expense_setup_command::ExpenseSetupKind::Rate => "finance/expense-setup/rates",
            };
            self.run(
                request.host,
                request.headers,
                permission,
                destination,
                true,
                move |c, current| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let context_key = context_key.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        let ports = ExpensePorts {
                            current,
                            holding: &holding,
                            company: &company,
                            catalogue: &catalogue,
                            clock: &*clock,
                            mode,
                        };
                        let actor = setup_actor(current)?;
                        let facts = setup_facts(
                            c,
                            current,
                            &holding,
                            &company,
                            &catalogue,
                            mode,
                            clock.now(),
                        )
                        .await?;
                        let result = create_expense_prerequisite(
                            c,
                            &actor,
                            &facts,
                            ExpenseCreate {
                                command: &key,
                                context_key_hex: &context_key,
                                input: &input,
                                now: clock.now().get(),
                            },
                            &ports,
                        )
                        .await?;
                        Ok(result)
                    })
                },
            )
            .await
        })
    }

    fn confirm<'a>(
        &'a self,
        request: FinanceExpenseSetupConfirmationRequest<'a>,
    ) -> FinanceExpenseSetupCommandHttpFuture<'a, erpx_finance_server::public::finance_expense_setup_command::ExpenseSetupConfirmationResult> {
        Box::pin(async move {
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let permission = if request.kind
                == erpx_finance_server::public::finance_expense_setup_command::ExpenseSetupKind::Rate
            {
                "finance.approve"
            } else {
                "finance.write"
            };
            let key = request.key.clone();
            let kind = request.kind;
            let context_key = request.context_key.to_owned();
            let input = request.input.clone();
            self.run(
                request.host,
                request.headers,
                permission,
                "finance/expense-setup/confirmations",
                true,
                move |c, current| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let context_key = context_key.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        let ports = ExpensePorts {
                            current,
                            holding: &holding,
                            company: &company,
                            catalogue: &catalogue,
                            clock: &*clock,
                            mode,
                        };
                        let actor = setup_actor(current)?;
                        let facts = setup_facts(
                            c,
                            current,
                            &holding,
                            &company,
                            &catalogue,
                            mode,
                            clock.now(),
                        )
                        .await?;
                        let result = confirm_expense_prerequisite(
                            c,
                            &actor,
                            &facts,
                            ExpenseConfirm {
                                command: &key,
                                kind,
                                context_key_hex: &context_key,
                                input: &input,
                                now: clock.now().get(),
                            },
                            &ports,
                        )
                        .await?;
                        Ok(result)
                    })
                },
            )
            .await
        })
    }
}

impl FinanceExpenseMappingCommandHttpBackend for FinanceExpenseSetupCommandBackend {
    fn mapping_view<'a>(
        &'a self,
        request: FinanceExpenseMappingViewRequest<'a>,
    ) -> FinanceExpenseMappingCommandHttpFuture<'a, ExpenseMappingView> {
        Box::pin(async move {
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            self.run(
                request.host,
                request.headers,
                "finance.read",
                "finance/expense-setup/mapping",
                false,
                move |c, current| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        let ports = ExpensePorts {
                            current,
                            holding: &holding,
                            company: &company,
                            catalogue: &catalogue,
                            clock: &*clock,
                            mode,
                        };
                        let actor = mapping_actor(current);
                        let facts = Self::mapping_facts(current);
                        expense_mapping_view(c, &actor, &facts, Some(&ports)).await
                    })
                },
            )
            .await
        })
    }

    fn mapping_initialize<'a>(
        &'a self,
        request: FinanceExpenseMappingInitializeRequest<'a>,
    ) -> FinanceExpenseMappingCommandHttpFuture<'a, ExpenseMappingResult> {
        Box::pin(async move {
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let key = request.key.clone();
            let input = request.input.clone();
            self.run(
                request.host,
                request.headers,
                "finance.write",
                "finance/expense-setup/mapping",
                true,
                move |c, current| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        let ports = ExpensePorts {
                            current,
                            holding: &holding,
                            company: &company,
                            catalogue: &catalogue,
                            clock: &*clock,
                            mode,
                        };
                        let actor = mapping_actor(current);
                        let facts = Self::mapping_facts(current);
                        initialize_expense_mapping(c, &actor, &facts, &key, &input, Some(&ports)).await
                    })
                },
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn complete() -> HeaderMap {
        headers(&[
            ("x-erpx-context-company", "co-a"),
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "3"),
        ])
    }

    #[test]
    fn view_resolves_non_mutating_with_expected_selection() {
        let request = CapturedHoldingMutation::capture(&complete(), None, None)
            .resolve_read(CompanyId::new("co-a").unwrap())
            .unwrap();
        assert!(!request.mutation);
        let expected = request.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_id.as_str(), "grant-1");
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn view_company_only_without_selection_stamps_fails_closed() {
        let bare = headers(&[("x-erpx-context-company", "co-a")]);
        let error = CapturedHoldingMutation::capture(&bare, None, None)
            .resolve_read(CompanyId::new("co-a").unwrap())
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let unstamped = CapturedHoldingMutation::capture(&HeaderMap::new(), None, None)
            .resolve_read(CompanyId::new("co-a").unwrap())
            .unwrap();
        assert!(!unstamped.mutation);
        assert!(unstamped.expected.is_none());
    }

    #[test]
    fn view_with_partial_selection_stamps_fails_closed() {
        let partial = headers(&[
            ("x-erpx-context-company", "co-a"),
            ("x-erpx-context-assignment", "grant-1"),
        ]);
        let error = CapturedHoldingMutation::capture(&partial, None, None)
            .resolve_read(CompanyId::new("co-a").unwrap())
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn mutation_resolves_expected_selection() {
        let request = CapturedHoldingMutation::capture(&complete(), None, None)
            .resolve()
            .unwrap();
        assert!(request.mutation);
        let expected = request.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn mutation_without_selection_stamps_fails_closed() {
        let bare = headers(&[("x-erpx-context-company", "co-a")]);
        let error = CapturedHoldingMutation::capture(&bare, None, None)
            .resolve()
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}





