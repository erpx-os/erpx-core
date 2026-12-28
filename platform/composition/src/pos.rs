//! Native POS composition HTTP mount. Current Account/Holding authority
//! remains with the selected coordinator; owner ports supply the POS cash
//! movement command facts.
use crate::business_http::BusinessScopeSlugs;
use crate::pos_effects::{PosEffectFlush, flush_pos_effects};
use crate::workspace_query::{Fut, pos::PosEntitlementsPort};
use erpx_commerce_server::public::pos_catalog::{lock_pos_catalog, read_pos_catalog_product};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    current_package_catalogue,
};
use erpx_finance_server::public::FinanceActor;
use erpx_finance_server::public::pos_sources::{
    PosBankTransaction as PosBankSnapshot, finance_party_exists, lock_pos_finance_sources,
    read_open_period_for_date, read_pos_bank_transaction,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_inventory_server::public::availability_read::{
    lock_availability_sources, read_availability,
};
use erpx_organization_server::public::pos_issuer::{
    lock_pos_issuer_source, read_company_display_name,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis,
};
use erpx_pos_server::public::cash_movement::{
    CashMovementActor, CreateCashMovement, PgCashMovementCommand, create_cash_movement,
};
use erpx_pos_server::public::cash_movement_http::{
    CashMovementHttpBackend, CashMovementHttpFuture, CashMovementHttpRequest,
    CashMovementHttpResponse, CashMovementHttpTarget,
};
use erpx_pos_server::public::commands::{
    FinanceAccount, FinanceChart, FinanceFacts, FinanceParty, FinanceWrite,
    PgPosCommandRepository, PosActor, PosBankTransaction as PosDomainBankTransaction,
    PosCatalogProduct as PosCatalogSnapshotProduct, PosCatalogSnapshot, PosCommand,
    PosCommandInput, PosCommandRepository, PosConsumptionPart, PosFinancePort, PosFuture,
    PosHospitalityPort, PosInventoryPort, PosInvoiceAllocationRequest, PosInvoiceRequest,
    PosJournalRequest, PosOrganizationPort, PosPmsPropertyFacts, PosPmsSourceFacts,
    PosReceiptRequest, PosRefundPaymentRequest, PosResult, PosReturnPart, PosSaleMoneyRequest,
    PosStockRow, SettingsSaveInput, execute_pos_command,
};
use erpx_pos_server::public::commands_http::{
    PosCommandHttpBackend, PosCommandHttpFuture, PosCommandHttpRequest, PosCommandHttpResponse,
};
use erpx_pos_server::public::hospitality_pg::PgPosHospitality;
use erpx_pos_server::public::read::{
    PgPosWorkspaceRead, PosReadActor, PosWorkspaceEntitlements, PosWorkspaceQuery, PosWorkspaceTab,
    pos_workspace,
};
use erpx_pos_server::public::read_http::{
    PosWorkspaceHttpBackend, PosWorkspaceHttpFuture, PosWorkspaceHttpRequest,
    PosWorkspaceHttpResponse,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_UNAVAILABLE",
        "The POS workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct PosSources;

impl HoldingWorkSourcePreparation for PosSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PosCommandSources;

impl PosCommandSources {
    pub(crate) fn legacy() -> Self {
        Self
    }

    pub(crate) fn cross_product_locks(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PosScopedCommandSources;

impl PosScopedCommandSources {
    pub(crate) fn split() -> Self {
        Self
    }

    pub(crate) fn cross_product_locks(&self) -> bool {
        false
    }
}

impl HoldingWorkSourcePreparation for PosScopedCommandSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
enum PosPreparation {
    Legacy(PosCommandSources),
    Split(PosScopedCommandSources),
}

impl HoldingWorkSourcePreparation for PosPreparation {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        match self {
            Self::Legacy(sources) => sources.prepare(c),
            Self::Split(sources) => sources.prepare(c),
        }
    }
}

fn split_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SPLIT_PORT_REQUIRED",
        "The split POS port is not bound.",
    )
}

fn split_gate(split: bool) -> Result<(), BusinessError> {
    if split {
        Err(split_error())
    } else {
        Ok(())
    }
}

fn facts_field(row: &Value, field: &str) -> Result<String, Error> {
    row.get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| split_error().into())
}

fn finance_facts_from(
    company: &CompanyId,
    charts: Vec<Value>,
    accounts: Vec<Value>,
    customers: &[erpx_finance_server::public::pos_sources::PosFrontCustomerSource],
) -> Result<FinanceFacts, Error> {
    let mut parsed_charts = Vec::with_capacity(charts.len());
    for chart in &charts {
        parsed_charts.push(FinanceChart {
            id: facts_field(chart, "id")?,
            company_id: company.as_str().to_owned(),
            base_currency: facts_field(chart, "base_currency")?,
            status: facts_field(chart, "status")?,
        });
    }
    let mut parsed_accounts = Vec::with_capacity(accounts.len());
    for account in &accounts {
        let currency = match account.get("currency") {
            Some(Value::Null) => None,
            Some(Value::String(currency)) => Some(currency.clone()),
            _ => return Err(split_error().into()),
        };
        parsed_accounts.push(FinanceAccount {
            id: facts_field(account, "id")?,
            chart_id: facts_field(account, "chart_id")?,
            company_id: company.as_str().to_owned(),
            code: facts_field(account, "code")?,
            category: facts_field(account, "category")?,
            currency,
            control_kind: facts_field(account, "control_kind")?,
            status: "active".to_owned(),
        });
    }
    let parties = customers
        .iter()
        .map(|customer| FinanceParty {
            company_id: company.as_str().to_owned(),
            kind: "customer".to_owned(),
            status: "active".to_owned(),
            name: customer.name.clone(),
            phone: customer.phone.clone(),
            notification_email: customer.notification_email.clone(),
        })
        .collect();
    Ok(FinanceFacts {
        charts: parsed_charts,
        accounts: parsed_accounts,
        parties,
    })
}

async fn scoped_finance_facts(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<FinanceFacts, Error> {
    let finance = erpx_finance_server::public::pos_sources::read_pos_backoffice_finance(
        connection,
        company.as_str(),
        true,
        false,
    )
    .await?;
    let customers = erpx_finance_server::public::pos_sources::read_pos_front_customers(
        connection,
        company.as_str(),
    )
    .await?;
    finance_facts_from(company, finance.charts, finance.accounts, &customers)
}

fn finance_writes_scoped(company: &CompanyId, writes: &[FinanceWrite]) -> Result<(), Error> {
    for write in writes {
        let scoped = match write {
            FinanceWrite::Customer { company: write_company, .. } => write_company == company,
            FinanceWrite::BootstrapAccount {
                company: write_company,
                ..
            } => write_company == company,
        };
        if !scoped {
            return Err(split_error().into());
        }
    }
    Ok(())
}

async fn flush_finance_writes(
    connection: &mut PgConnection,
    company: &CompanyId,
    writes: &[FinanceWrite],
) -> Result<(), Error> {
    finance_writes_scoped(company, writes)?;
    for write in writes {
        match write {
            FinanceWrite::Customer {
                customer_id,
                company: write_company,
                code,
                name,
                currency,
                phone,
                email,
                address_json,
                now,
            } => {
                sqlx::query(
                    "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,phone,notification_email,address_json,created_at,updated_at) \
                     VALUES($1,$2,'customer',$3,$4,$5,'active',$6,$7,$8::jsonb,$9,$10)",
                )
                .bind(customer_id)
                .bind(write_company.as_str())
                .bind(code)
                .bind(name)
                .bind(currency)
                .bind(phone.as_deref())
                .bind(email.as_deref())
                .bind(address_json)
                .bind(now.get())
                .bind(now.get())
                .execute(&mut *connection)
                .await?;
            }
            FinanceWrite::BootstrapAccount {
                account_id,
                chart_id,
                company: write_company,
                code,
                name,
                category,
                currency,
                is_control,
                control_kind,
                now,
            } => {
                sqlx::query(
                    "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
                )
                .bind(account_id)
                .bind(chart_id)
                .bind(write_company.as_str())
                .bind(code)
                .bind(name)
                .bind(category)
                .bind(currency.as_deref())
                .bind(i64::from(*is_control))
                .bind(control_kind)
                .bind(now.get())
                .bind(now.get())
                .execute(&mut *connection)
                .await?;
            }
        }
    }
    Ok(())
}

impl HoldingWorkSourcePreparation for PosCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_pos_finance_sources(c).await.map_err(business)?;
            lock_pos_issuer_source(c).await.map_err(business)?;
            lock_pos_catalog(c).await.map_err(business)?;
            lock_availability_sources(c).await.map_err(business)?;
            Ok(())
        })
    }
}

struct PosSettingsSetup {
    company: CompanyId,
    accounts_json: String,
    currency: String,
    accounts_valid: bool,
    commerce_currency: Option<String>,
}

struct PosPolicyAccountSource {
    company: CompanyId,
    chart: String,
    currency: String,
    account: String,
    valid: bool,
}
struct PosProviderAccountSource {
    company: CompanyId,
    accounts_json: String,
    currency: String,
    valid: bool,
}
pub(crate) struct PosFinanceQueue {
    prepared_company: CompanyId,
    provider_account: Option<PosProviderAccountSource>,
    policy_account: Option<PosPolicyAccountSource>,
    settings_setup: Option<PosSettingsSetup>,
    business_date: String,
    period_open: bool,
    party_exists: bool,
    journals: Vec<PosJournalRequest>,
    receipts: Vec<PosReceiptRequest>,
    invoices: Vec<PosInvoiceRequest>,
    refund_payments: Vec<PosRefundPaymentRequest>,
    sale_money: Vec<PosSaleMoneyRequest>,
    invoice_allocations: Vec<PosInvoiceAllocationRequest>,
    bank: Option<PosBankSnapshot>,
    bank_matches: Vec<(String, String)>,
}
struct PosProductSetup {
    company: CompanyId,
    requested: Vec<String>,
    active: Vec<String>,
}
struct PosWarehouseSetup {
    company: CompanyId,
    warehouse_id: String,
    branch: Option<String>,
}
#[derive(Default)]
struct PosInventoryQueue {
    products_setup: Option<PosProductSetup>,
    price_updates: Vec<(CompanyId, String, i64, i64)>,
    warehouse_setup: Option<PosWarehouseSetup>,
    dates: Vec<(CompanyId, Vec<PosConsumptionPart>, String)>,
    parts: Vec<PosConsumptionPart>,
    returns: Vec<PosReturnPart>,
}

impl PosInventoryPort for PosInventoryQueue {
    fn update_catalog_price<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
        price_minor: i64,
        expected_version: i64,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.price_updates.push((
                company.clone(),
                product_id.to_owned(),
                price_minor,
                expected_version,
            ));
            Ok(())
        })
    }

    fn setup_products<'a>(
        &'a mut self,
        company: &'a CompanyId,
        ids: &'a [String],
    ) -> PosFuture<'a, Vec<String>> {
        Box::pin(async move {
            let setup = self.products_setup.as_ref().ok_or_else(|| {
                BusinessError::invalid(
                    "POS_SETUP_SOURCES_REQUIRED",
                    "Product setup sources are unavailable.",
                )
            })?;
            if &setup.company != company || setup.requested != ids {
                return Err(BusinessError::invalid(
                    "POS_SOURCE_INVALID",
                    "Review the current product setup source.",
                ));
            }
            Ok(setup.active.clone())
        })
    }
    fn setup_warehouse<'a>(
        &'a mut self,
        company: &'a CompanyId,
        warehouse: &'a str,
    ) -> PosFuture<'a, Option<String>> {
        Box::pin(async move {
            let setup = self.warehouse_setup.as_ref().ok_or_else(|| {
                BusinessError::invalid(
                    "POS_SETUP_SOURCES_REQUIRED",
                    "Warehouse setup sources are unavailable.",
                )
            })?;
            if &setup.company != company || setup.warehouse_id != warehouse {
                return Err(BusinessError::invalid(
                    "POS_SOURCE_INVALID",
                    "Review the current warehouse setup source.",
                ));
            }
            Ok(setup.branch.clone())
        })
    }
    fn require_consumption_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        parts: &'a [PosConsumptionPart],
        date: &'a str,
    ) -> PosFuture<'a, ()> {
        self.dates
            .push((company.clone(), parts.to_vec(), date.to_owned()));
        Box::pin(async { Ok(()) })
    }
    fn queue_consumption<'a>(&'a mut self, parts: &'a [PosConsumptionPart]) -> PosFuture<'a, i64> {
        Box::pin(async move {
            self.parts.extend_from_slice(parts);
            Ok(parts.iter().map(|part| part.expected_value_minor).sum())
        })
    }

    fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.returns.extend_from_slice(parts);
            Ok(())
        })
    }
}

impl PosFinanceQueue {
    pub(crate) fn stripe_receipt(
        company: CompanyId,
        business_date: String,
        period_open: bool,
    ) -> Self {
        Self {
            prepared_company: company,
            provider_account: None,
            policy_account: None,
            settings_setup: None,
            business_date,
            period_open,
            party_exists: false,
            journals: vec![],
            receipts: vec![],
            invoices: vec![],
            refund_payments: vec![],
            sale_money: vec![],
            invoice_allocations: vec![],
            bank: None,
            bank_matches: vec![],
        }
    }
    pub(crate) async fn flush_stripe<C: Clock + Sync>(
        &self,
        connection: &mut PgConnection,
        clock: &C,
        actor: &FinanceActor,
    ) -> Result<(), Error> {
        flush_pos_effects(
            connection,
            clock,
            actor,
            PosEffectFlush {
                journals: &self.journals,
                receipts: &self.receipts,
                refund_payments: &self.refund_payments,
                sale_money: &self.sale_money,
                ..PosEffectFlush::empty()
            },
        )
        .await
    }
}
impl PosFinancePort for PosFinanceQueue {
    fn validate_provider_account<'a>(
        &'a mut self,
        company: &'a CompanyId,
        accounts: &'a str,
        currency: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            let source = self.provider_account.as_ref().ok_or_else(|| {
                BusinessError::invalid(
                    "POS_STRIPE_FINANCE_SOURCE_REQUIRED",
                    "The Stripe clearing account needs Finance validation.",
                )
            })?;
            if &source.company != company
                || source.accounts_json != accounts
                || source.currency != currency
                || !source.valid
            {
                return Err(BusinessError::invalid(
                    "POS_ACCOUNT_INVALID",
                    "Choose an active Stripe clearing account in the bill's Company chart and currency.",
                ));
            }
            Ok(())
        })
    }
    fn validate_service_policy_account<'a>(
        &'a mut self,
        company: &'a CompanyId,
        chart: &'a str,
        currency: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            let source = self.policy_account.as_ref().ok_or_else(|| {
                BusinessError::invalid(
                    "POS_POLICY_FINANCE_SOURCE_REQUIRED",
                    "The gratuity revenue account needs Finance validation.",
                )
            })?;
            if &source.company != company
                || source.chart != chart
                || source.currency != currency
                || source.account != account
            {
                return Err(BusinessError::invalid(
                    "POS_SOURCE_INVALID",
                    "Review the current pricing policy source.",
                ));
            }
            if !source.valid {
                return Err(BusinessError::invalid(
                    "POS_SERVICE_CHARGE_ACCOUNT_INVALID",
                    "Choose an active revenue account in the Company chart and currency.",
                ));
            }
            Ok(())
        })
    }
    fn validate_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        input: &'a SettingsSaveInput,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            let setup = self.settings_setup.as_ref().ok_or_else(|| {
                BusinessError::invalid(
                    "POS_SETUP_SOURCES_REQUIRED",
                    "POS setup sources are unavailable.",
                )
            })?;
            if &setup.company != company
                || setup.accounts_json != input.accounts_json
                || setup.currency != input.currency
            {
                return Err(BusinessError::invalid(
                    "POS_SOURCE_INVALID",
                    "Review the current POS setup sources.",
                ));
            }
            if !setup.accounts_valid {
                return Err(BusinessError::invalid(
                    "POS_ACCOUNT_INVALID",
                    "Choose active accounts in the Company chart and currency.",
                ));
            }
            if setup.commerce_currency.as_deref() != Some(input.currency.as_str()) {
                return Err(BusinessError::invalid(
                    "POS_CURRENCY_MISMATCH",
                    "POS currency must match Commerce.",
                ));
            }
            Ok(())
        })
    }

    fn open_period<'a>(&'a mut self, company: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async move {
            if company == &self.prepared_company && date == self.business_date && self.period_open {
                Ok(())
            } else {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POS_PERIOD_CLOSED",
                    "Open the Finance period for this business date.",
                ))
            }
        })
    }

    /// Reserve the deterministic Finance journal identity from the POS posting
    /// source key. The actual owner write runs on the same serializable
    /// transaction after the POS command has inserted its posting receipt.
    fn post_journal<'a>(
        &'a mut self,
        request: &'a PosJournalRequest,
    ) -> PosFuture<'a, Option<String>> {
        Box::pin(async move {
            // The Finance owner resolves the open period for the journal's
            // own business date inside the same transaction; this port only
            // reserves the deterministic journal identity and exact draft.
            let journal_id = format!("journal-{}", request.source_key);
            self.journals.push(request.clone());
            Ok(Some(journal_id))
        })
    }

    fn party_exists<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { Ok(self.party_exists) })
    }

    /// Retain the exact receipt facts; the Finance owner writes them on the
    /// same transaction after the POS command returns.
    fn record_receipt<'a>(&'a mut self, request: &'a PosReceiptRequest) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.receipts.push(request.clone());
            Ok(())
        })
    }

    fn record_invoice<'a>(&'a mut self, request: &'a PosInvoiceRequest) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.invoices.push(request.clone());
            Ok(())
        })
    }

    fn bank_transaction<'a>(
        &'a mut self,
        _: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosDomainBankTransaction>> {
        Box::pin(async move {
            Ok(self.bank.as_ref().filter(|bank| bank.id == id).map(|bank| {
                PosDomainBankTransaction {
                    id: bank.id.clone(),
                    version: bank.version,
                    match_status: bank.match_status.clone(),
                    bank_account: bank.bank_account.clone(),
                    currency: bank.currency.clone(),
                    amount_minor: bank.amount_minor,
                    external_id: bank.external_id.clone(),
                    transaction_date: bank.transaction_date.clone(),
                }
            }))
        })
    }

    fn attach_bank_payment<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        finance_payment_id: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.bank_matches.push((
                bank_transaction_id.to_owned(),
                finance_payment_id.to_owned(),
            ));
            Ok(())
        })
    }

    fn record_refund_payment<'a>(
        &'a mut self,
        request: &'a PosRefundPaymentRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.refund_payments.push(request.clone());
            Ok(())
        })
    }

    fn capture_sale_money<'a>(&'a mut self, request: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.sale_money.push(request.clone());
            Ok(())
        })
    }

    fn allocate_invoice<'a>(
        &'a mut self,
        request: &'a PosInvoiceAllocationRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.invoice_allocations.push(request.clone());
            Ok(())
        })
    }
}

struct PosHospitalitySnapshot {
    hotel: bool,
    days: Vec<(String, String, String, bool)>,
    room_charge: Option<(String, bool)>,
    properties: Vec<(String, Option<PosPmsPropertyFacts>)>,
    sources: Vec<(String, String, Option<PosPmsSourceFacts>)>,
}

impl PosHospitalityPort for PosHospitalitySnapshot {
    fn hotel_day_open<'a>(
        &'a mut self,
        _: &'a CompanyId,
        property_id: &'a str,
        branch_id: &'a str,
        date: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move {
            for (property, branch, day, open) in &self.days {
                if property == property_id && branch == branch_id && day == date {
                    return Ok(*open);
                }
            }
            if self.hotel {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_HOSPITALITY_PORT_REQUIRED",
                    "The PMS hospitality port is not mounted.",
                ));
            }
            Ok(true)
        })
    }

    fn room_charge_exists<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move {
            if let Some((sale, exists)) = &self.room_charge {
                if sale == sale_id {
                    return Ok(*exists);
                }
            }
            if self.hotel {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_HOSPITALITY_PORT_REQUIRED",
                    "The PMS hospitality port is not mounted.",
                ));
            }
            Ok(false)
        })
    }

    fn pms_property<'a>(
        &'a mut self,
        _: &'a CompanyId,
        property_id: &'a str,
    ) -> PosFuture<'a, Option<PosPmsPropertyFacts>> {
        Box::pin(async move {
            for (property, facts) in &self.properties {
                if property == property_id {
                    return Ok(facts.clone());
                }
            }
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_ROOM_CHARGE_SOURCE_REQUIRED",
                "The hotel property facts need native PMS validation.",
            ))
        })
    }

    fn pms_source_property<'a>(
        &'a mut self,
        _: &'a CompanyId,
        source_key: &'a str,
        branch_id: &'a str,
    ) -> PosFuture<'a, Option<PosPmsSourceFacts>> {
        Box::pin(async move {
            for (key, branch, facts) in &self.sources {
                if key == source_key && branch == branch_id {
                    return Ok(facts.clone());
                }
            }
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_ROOM_CHARGE_SOURCE_REQUIRED",
                "The linked hotel charge needs native PMS validation.",
            ))
        })
    }
}

struct PosOrganizationSnapshot(Option<String>);

impl PosOrganizationPort for PosOrganizationSnapshot {
    fn issuer_name<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, String> {
        Box::pin(async move {
            self.0.clone().ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_SPLIT_PORT_REQUIRED",
                    "The split POS organization port is not bound.",
                )
            })
        })
    }
}

#[derive(Clone)]
pub struct PosConfiguration {
    holding: HoldingId,
    company: CompanyId,
    stripe_realm: Option<erpx_pos_server::public::stripe::StripeRealm>,
}

impl PosConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            company,
            stripe_realm: None,
        }
    }

    pub fn with_stripe_realm(
        mut self,
        realm: erpx_pos_server::public::stripe::StripeRealm,
    ) -> Result<Self, BusinessError> {
        realm.validate()?;
        if realm.holding_id != self.holding.as_str() || realm.company_id != self.company.as_str() {
            return Err(scope());
        }
        self.stripe_realm = Some(realm);
        Ok(self)
    }
    pub fn company(&self) -> &CompanyId {
        &self.company
    }

    pub(crate) fn holding(&self) -> &HoldingId {
        &self.holding
    }
}

fn pos_actor(current: &AuthorizedWorkContext) -> Result<CashMovementActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(CashMovementActor {
        user_id: current.user_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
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

pub fn derive_pos_companies(
    finance_reads: &BTreeMap<HoldingId, BTreeSet<CompanyId>>,
) -> BTreeMap<HoldingId, BTreeSet<CompanyId>> {
    finance_reads.clone()
}

fn command_permission(operation: &str) -> &'static str {
    match operation {
        "settings.save" | "accounting.prepare" | "settings.service_policy" => {
            "pos.accounting.prepare"
        }
        "catalog.save"
        | "register.save"
        | "settings.operations"
        | "settings.schedules"
        | "settings.bootstrap"
        | "table.create" => "pos.configure",
        "accounting.approve" => "pos.accounting.approve",
        "sale.approve_discount" | "shift.review" | "cash.approve" | "refund.approve"
        | "refund.reject" => "pos.approve",
        "payment.verify_transfer" => "finance.approve",
        "kitchen.start" | "kitchen.ready" | "kitchen.cancel" => "pos.kitchen",
        _ => "pos.sell",
    }
}

fn workspace_access(finance_mode: bool) -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: (if finance_mode {
            "finance.read"
        } else {
            "pos.read"
        })
        .into(),
        module: Some("pos".into()),
        destination: "pos".into(),
        api: true,
    }
}

pub struct PosService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: PosConfiguration,
    clock: Arc<C>,
    split: bool,
}

impl<C: Clock + Send + Sync + 'static> PosService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: PosConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            split: false,
        }
    }

    pub fn new_split(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: PosConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            split: true,
            ..Self::new(authorizer, configuration, clock)
        }
    }

    pub(crate) fn split_mode(&self) -> bool {
        self.split
    }

    fn preparation(&self) -> PosPreparation {
        if self.split {
            PosPreparation::Split(PosScopedCommandSources::split())
        } else {
            PosPreparation::Legacy(PosCommandSources::legacy())
        }
    }

    fn require_legacy(&self) -> Result<(), Error> {
        split_gate(self.split).map_err(|error| error.into())
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    pub(crate) fn holding(&self) -> &HoldingId {
        &self.configuration.holding
    }

    pub(crate) fn authorizer(&self) -> &Arc<HoldingWorkAuthorizer> {
        &self.authorizer
    }

    pub(crate) fn clock(&self) -> &Arc<C> {
        &self.clock
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "pos.sell".into(),
            module: Some("pos".into()),
            destination: "pos".into(),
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

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: PosWorkspaceQuery,
    ) -> Result<PosWorkspaceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.require_legacy()?;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                workspace_access(query.finance_mode),
                self.preparation(),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let query = query.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let actor = PosReadActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let now = clock.now();
                        let entitlements =
                            workspace_entitlements(connection, &holding, &company, query.tab, now)
                                .await?;
                        let mut repository = PgPosWorkspaceRead::new(&mut *connection);
                        let data =
                            pos_workspace(&actor, &query, &entitlements, &mut repository, now)
                                .await?
                                .to_wire();
                        let _ = assignment;
                        Ok(PosWorkspaceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn front_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        mut query: PosWorkspaceQuery,
    ) -> Result<erpx_pos_server::public::read::PosFrontWorkspaceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        use erpx_pos_server::public::read::{
            PosFrontExternalSources, PosFrontStockRow, PosFrontWorkspaceHttpResponse,
            pos_front_workspace,
        };
        self.require_legacy()?;
        if query.tab.is_none() {
            query.tab = Some(PosWorkspaceTab::Sale);
        }
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let split = self.split;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                workspace_access(query.finance_mode),
                self.preparation(),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let query = query.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let workspace = current.selection().workspace();
                        let actor = PosReadActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let now = clock.now();
                        split_gate(split)?;
                        let entitlements =
                            workspace_entitlements(connection, &holding, &company, query.tab, now)
                                .await?;
                        let core = {
                            let mut repository = PgPosWorkspaceRead::new(&mut *connection);
                            pos_workspace(&actor, &query, &entitlements, &mut repository, now)
                                .await?
                        };
                        let live =
                            std::env::var("POS_STRIPE_LIVE_ENABLED").as_deref() == Ok("true");
                        let provider = matches!(
                            std::env::var("ERPX_ENVIRONMENT").as_deref(),
                            Ok("local" | "development" | "test")
                        ) || live;
                        let owned = PgPosWorkspaceRead::new(&mut *connection)
                            .front_owned(&actor, &query, provider, live, now)
                            .await?;
                        let ids = owned
                            .catalog
                            .iter()
                            .map(|c| c.product_id.clone())
                            .collect::<Vec<_>>();
                        let products =
                            erpx_commerce_server::public::pos_catalog::read_pos_front_products(
                                connection, &company, &ids,
                            )
                            .await?;
                        let branch = actor.branch_id.as_ref().map(|b| b.as_str());
                        let warehouses =
                            erpx_commerce_server::public::pos_catalog::read_pos_front_warehouses(
                                connection, &company, branch,
                            )
                            .await?;
                        let inventory =
                            read_availability(connection, company.as_str(), branch).await?;
                        let customers =
                            erpx_finance_server::public::pos_sources::read_pos_front_customers(
                                connection,
                                company.as_str(),
                            )
                            .await?;
                        let currency =
                            erpx_commerce_server::public::pos_catalog::read_pos_setup_currency(
                                connection, &company,
                            )
                            .await?;
                        let company_name =
                            read_company_display_name(connection, company.as_str()).await?;
                        let encode = |result: Result<Value, serde_json::Error>| {
                            result.map_err(|_| {
                                BusinessError::new(
                                    FailureKind::Unavailable,
                                    "POS_SOURCE_INVALID",
                                    "The front POS source is unavailable.",
                                )
                            })
                        };
                        let sources = PosFrontExternalSources {
                            products: products.iter().map(|p| p.to_wire()).collect(),
                            warehouses: warehouses.iter().map(|w| w.to_wire()).collect(),
                            customers: customers
                                .iter()
                                .map(|c| encode(serde_json::to_value(c)))
                                .collect::<Result<Vec<_>, _>>()?,
                            stock: inventory
                                .iter()
                                .map(|s| PosFrontStockRow {
                                    warehouse_id: s.warehouse_id.clone(),
                                    product_id: s.product_id.clone(),
                                    quantity_milli: s.quantity_milli,
                                    reserved_milli: s.reserved_milli,
                                    quarantined_milli: s.quarantined_milli,
                                    available_milli: s.available_milli,
                                })
                                .collect(),
                            currency,
                            company_name,
                        };
                        Ok(PosFrontWorkspaceHttpResponse {
                            data: pos_front_workspace(core, owned, sources)?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn create<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: CreateCashMovement,
    ) -> Result<CashMovementHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let command = command.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PosSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pos.sell")?;
                        let actor = pos_actor(current)?;
                        let now = clock.now();
                        let mut repository = PgCashMovementCommand::new(connection);
                        let receipt = create_cash_movement(&actor, &command, &mut repository, now)
                            .await
                            .map_err(|error| match error {
                                PgTransactionError::Business(error) => error,
                                PgTransactionError::Persistence(_) => unavailable(),
                            })?;
                        Ok(CashMovementHttpResponse {
                            data: receipt.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Complete backoffice settings/report read. The current IAM role is
    /// evaluated in the same Holding transaction as every owner source.
    pub async fn backoffice_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: PosWorkspaceQuery,
        finance_mode: bool,
        movement_id: Option<String>,
    ) -> Result<erpx_pos_server::public::read::PosBackofficeWorkspaceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        use erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement;
        use erpx_pos_server::public::read::{PosBackofficeExternalSources, assemble_backoffice};
        self.require_legacy()?;
        let tab = query.tab.ok_or_else(|| {
            BusinessError::invalid("POS_REQUEST_INVALID", "Select settings or reports.")
        })?;
        let required = if finance_mode {
            vec!["finance.read"]
        } else {
            match tab {
                PosWorkspaceTab::Settings => vec![
                    "pos.configure",
                    "pos.accounting.prepare",
                    "pos.accounting.approve",
                    "pos.payments.configure",
                ],
                PosWorkspaceTab::Reports => vec!["pos.reports"],
                _ => {
                    return Err(BusinessError::invalid(
                        "POS_REQUEST_INVALID",
                        "Select settings or reports.",
                    )
                    .into());
                }
            }
        };
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer.execute_with_sources_deferred(host,proof,self.input(input),WorkAuthorizationRequest{permission:WorkPermissionRequirement::AnyOf(required.into_iter().map(str::to_owned).collect()),module:Some("pos".into()),destination:"pos".into(),api:true},self.preparation(),move|connection,current|{
            let holding=holding.clone();let company=company.clone();let clock=clock.clone();let mut query=query.clone();let movement_id=movement_id.clone();Box::pin(async move{
                if current.holding_id()!=&holding||current.selection().workspace().company_id!=company{return Err(scope().into());}
                let workspace=current.selection().workspace();
                let actor=PosReadActor{user_id:current.user_id().as_str().into(),company_id:company.clone(),branch_id:workspace.branch_id.clone(),department_id:workspace.department_id.clone(),permissions:current.command_iam_metadata().permissions.clone(),modules:current.modules().to_vec(),expires_at:current.expires_at()};
                if actor.department_id.is_some(){return Err(BusinessError::new(FailureKind::Forbidden,"POS_BRANCH_REQUIRED","Select a Company or Branch to read POS reports.").into());}
                let branch=actor.branch_id.as_ref().map(|b|b.as_str());
                let accounting=actor.permissions().get("pos.accounting.prepare")==Some(&true)||actor.permissions().get("pos.accounting.approve")==Some(&true);
                let configure=actor.permissions().get("pos.configure")==Some(&true);
                let report=tab==PosWorkspaceTab::Reports;
                let entitlements=workspace_entitlements(connection,&holding,&company,Some(tab),clock.now()).await?;
                if finance_mode {
                    if entitlements.package_enforced && !["finance.accounting","finance.pos-posting"].iter().any(|c|entitlements.purchases().get(*c).and_then(|v|v.get("history")).and_then(Value::as_bool)==Some(true)){return Err(BusinessError::new(FailureKind::Forbidden,"PACKAGE_REQUIRED","This package does not permit POS accounting.").into());}
                }else{entitlements.require_capability(Some(tab))?;}
                let room_charge_sales=if report {erpx_pms_server::public::native_r3_hospitality_setup_properties::read_pos_room_charge_sales(connection,company.as_str(),branch).await?}else{vec![]};
                let mut owned=PgPosWorkspaceRead::new(connection).backoffice_owned_at(&actor,tab,&room_charge_sales,Some(clock.now())).await?;
                if (query.sale_id.is_some()||movement_id.is_some())&&!["pos.read","pos.reports","finance.read"].iter().any(|p|actor.permissions().get(*p)==Some(&true)){return Err(BusinessError::new(FailureKind::Forbidden,"PERMISSION_REQUIRED","A sale-reading duty is required.").into());}
                if query.sale_id.is_none()&& let Some(movement)=movement_id{query.sale_id=PgPosWorkspaceRead::new(connection).movement_sale(&actor,&movement).await?;}
                if query.sale_id.is_some(){
                    let selection=PgPosWorkspaceRead::new(connection).front_owned(&actor,&query,false,false,clock.now()).await?;
                    let sale=selection.sale.ok_or_else(||BusinessError::new(FailureKind::NotFound,"POS_NOT_FOUND","The selected sale is outside this workspace."))?;
                    if owned.registers.iter().any(|r|r["id"]==sale["register_id"]&&!r["property_id"].is_null()){return Err(BusinessError::new(FailureKind::Unavailable,"POS_HOTEL_WORKSPACE_UNAVAILABLE","The selected sale needs the hotel reader.").into());}
                    if current.require_permission("finance.approve").is_ok()
                        && let Some(payment)=selection.payments.iter().find(|p|p["method"]=="transfer"&&p["state"]=="pending"){
                            let accounts:Value=serde_json::from_str(sale["accounts_json"].as_str().ok_or_else(unavailable)?).map_err(|_|unavailable())?;
                            owned.transfer_evidence=erpx_finance_server::public::pos_sources::read_pos_transfer_evidence(connection,company.as_str(),accounts["bank"].as_str().ok_or_else(unavailable)?,sale["currency"].as_str().ok_or_else(unavailable)?,payment["amount_minor"].as_i64().ok_or_else(unavailable)?,payment["reference"].as_str().ok_or_else(unavailable)?,sale["business_date"].as_str().ok_or_else(unavailable)?).await?;
                        }
                    owned.sale=Some(sale);owned.lines=selection.lines;owned.payments=selection.payments;owned.refunds=selection.refunds;owned.receipt=selection.receipt;
                }
                let products=if !report {erpx_commerce_server::public::pos_catalog::read_pos_catalogue_settings_products(connection,&company).await?.iter().map(|p|p.to_wire()).collect()}else{vec![]};
                let warehouses=if !report {erpx_commerce_server::public::pos_catalog::read_pos_front_warehouses(connection,&company,branch).await?.iter().map(|w|w.to_wire()).collect::<Vec<_>>()}else{vec![]};
                let warehouse_names=warehouses.iter().map(|w|(w["id"].as_str().unwrap_or_default(),w["name"].clone())).collect::<std::collections::BTreeMap<_,_>>();
                for register in &mut owned.registers{let name=warehouse_names.get(register["warehouse_id"].as_str().unwrap_or_default()).cloned().unwrap_or(Value::Null);register.as_object_mut().ok_or_else(scope)?.insert("warehouse_name".into(),name);}
                let stock=if !report {read_availability(connection,company.as_str(),branch).await?.iter().map(|s|serde_json::json!({"warehouse_id":s.warehouse_id,"product_id":s.product_id,"quantity_milli":s.quantity_milli,"reserved_milli":s.reserved_milli,"quarantined_milli":s.quarantined_milli,"available_milli":s.available_milli,"quality_held":s.quarantined_milli>0})).collect()}else{vec![]};
                let commerce=if accounting {erpx_commerce_server::public::pos_catalog::read_pos_backoffice_settings(connection,&company).await?}else{None};
                let finance=erpx_finance_server::public::pos_sources::read_pos_backoffice_finance(connection,company.as_str(),accounting,report&&branch.is_none()).await?;
                let hotel_links=if configure&&!report {erpx_pms_server::public::native_r3_hospitality_setup_properties::read_pos_setup_properties(connection,company.as_str(),branch).await?}else{vec![]};
                if hotel_links.len()>100{return Err(BusinessError::new(FailureKind::Unavailable,"POS_WORKSPACE_LIMIT","Too many hotel choices.").into());}
                let branches=if report {erpx_organization_server::public::pos_issuer::read_pos_branches(connection,company.as_str(),branch).await?}else{vec![]};
                let currency=erpx_commerce_server::public::pos_catalog::read_pos_setup_currency(connection,&company).await?;
                let company_name=read_company_display_name(connection,company.as_str()).await?;
                let sources=PosBackofficeExternalSources{products,warehouses,stock,hotel_links,branches,accounts:finance.accounts,charts:finance.charts,bank_accounts:finance.bank_accounts,bank_transactions:finance.bank_transactions,commerce,currency,company_name};
                let data=assemble_backoffice(&actor,tab,owned,sources,entitlements.purchases(),finance_mode)?;
                Ok(erpx_pos_server::public::read::PosBackofficeWorkspaceHttpResponse{data,context:context(current)})
            })
        }).await
    }

    pub async fn day_report<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        branch: String,
        date: String,
    ) -> Result<PosWorkspaceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.require_legacy()?;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                WorkAuthorizationRequest {
                    permission: "pos.reports".into(),
                    module: Some("pos".into()),
                    destination: "pos".into(),
                    api: true,
                },
                self.preparation(),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let branch = branch.clone();
                    let date = date.clone();
                    Box::pin(async move {
                        let workspace = current.selection().workspace();
                        if current.holding_id() != &holding || workspace.company_id != company {
                            return Err(scope().into());
                        }
                        if workspace.department_id.is_some()
                            || workspace
                                .branch_id
                                .as_ref()
                                .is_some_and(|b| b.as_str() != branch)
                        {
                            return Err(BusinessError::new(
                                FailureKind::NotFound,
                                "POS_NOT_FOUND",
                                "Branch is outside the current workspace.",
                            )
                            .into());
                        }
                        let entitlements = workspace_entitlements(
                            connection,
                            &holding,
                            &company,
                            Some(PosWorkspaceTab::Reports),
                            clock.now(),
                        )
                        .await?;
                        if entitlements.package_enforced
                            && !["pos.sales", "finance.accounting", "finance.pos-posting"]
                                .iter()
                                .any(|c| {
                                    entitlements
                                        .purchases()
                                        .get(*c)
                                        .and_then(|v| v.get("history"))
                                        .and_then(Value::as_bool)
                                        == Some(true)
                                })
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "PACKAGE_REQUIRED",
                                "This package does not permit POS reporting.",
                            )
                            .into());
                        }
                        let report = crate::pos_day_close_http::read_current_day_report(
                            connection,
                            company.as_str(),
                            &branch,
                            &date,
                        )
                        .await?;
                        Ok(PosWorkspaceHttpResponse {
                            data: report.value,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn catalogue_settings<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<erpx_pos_server::public::read::PosCatalogueSettingsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.require_legacy()?;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let split = self.split;
        self.authorizer.execute_with_sources_deferred(host,proof,self.input(input),WorkAuthorizationRequest{permission:"pos.configure".into(),module:Some("pos".into()),destination:"pos".into(),api:true},self.preparation(),move|connection,current|{
            let holding=holding.clone();let company=company.clone();Box::pin(async move{
                if current.holding_id()!=&holding||current.selection().workspace().company_id!=company{return Err(scope().into());}
                let workspace=current.selection().workspace();
                if workspace.branch_id.is_some()||workspace.department_id.is_some(){return Err(BusinessError::new(FailureKind::Forbidden,"POS_COMPANY_SETTINGS","Edit the master catalogue from the Company area.").into());}
                let actor=PosReadActor{user_id:current.user_id().as_str().to_owned(),company_id:workspace.company_id.clone(),branch_id:None,department_id:None,permissions:current.command_iam_metadata().permissions.clone(),modules:current.modules().to_vec(),expires_at:current.expires_at()};
                split_gate(split)?;let owned=PgPosWorkspaceRead::new(&mut *connection).catalogue_settings(&actor).await?;
                let products=erpx_commerce_server::public::pos_catalog::read_pos_catalogue_settings_products(connection,&company).await?;
                let data=erpx_pos_server::public::read::assemble_catalogue_settings(company.as_str(),current.user_id().as_str(),owned,products.into_iter().map(|p|serde_json::json!({"id":p.id,"company_id":p.company_id,"sku":p.sku,"name":p.name,"unit":p.unit,"price_minor":p.price_minor,"tax_bps":p.tax_bps,"version":p.version})).collect())?;
                Ok(erpx_pos_server::public::read::PosCatalogueSettingsHttpResponse{data,context:context(current)})
            })
        }).await
    }

    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        command: PosCommand,
    ) -> Result<PosCommandHttpResponse, Error> {
        self.require_legacy()?;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let stripe_realm = self.configuration.stripe_realm.clone();
        let split = self.split;
        let connection_command = matches!(
            command.operation(),
            "connection.create" | "connection.refresh"
        );
        let permission = command_permission(command.operation());
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission:if connection_command {erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::AnyOf(vec!["pos.payments.configure".into(),"finance.approve".into()])}else{permission.into()},
                    module: Some("pos".into()),
                    destination: "pos".into(),
                    api: true,
                },
                self.preparation(),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    let stripe_realm=stripe_realm.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        if !connection_command {current.require_permission(permission)?;}
                        let now = clock.now();
                        let business_date = {
                            let mut repository=PgPosCommandRepository::new(connection);
                            match &command.input {
                                PosCommandInput::Kitchen(input) if command.operation()=="kitchen.start"=>repository.kitchen_fulfillment(&company,&input.id).await.map_err(business)?.ok_or_else(not_found)?.business_date,
                                PosCommandInput::PaymentCreate(input)=>repository.sale(&company,&input.id).await.map_err(business)?.ok_or_else(not_found)?.business_date,
                                PosCommandInput::SaleComplete(input)=>repository.sale(&company,&input.id).await.map_err(business)?.ok_or_else(not_found)?.business_date,
                                PosCommandInput::RefundApprove(input)=>repository.refund_detail(&company,&input.id).await.map_err(business)?.ok_or_else(not_found)?.accounting_date,
                                _=>repository.business_date(&company,now).await.map_err(business)?,
                            }
                        };
                        let period_open = if split {
                            false
                        } else {
                            read_open_period_for_date(connection, company.as_str(), &business_date)
                                .await
                                .map_err(business)?
                                .is_some()
                        };
                        let party = match &command.input {
                            _ if split => false,
                            PosCommandInput::SaleCreate(input) => match &input.party_id {
                                Some(party) => {
                                    finance_party_exists(connection, company.as_str(), party)
                                        .await
                                        .map_err(business)?
                                }
                                None => true,
                            },
                            PosCommandInput::SaleCustomer(input) => match &input.party_id {
                                Some(party) => {
                                    finance_party_exists(connection, company.as_str(), party)
                                        .await
                                        .map_err(business)?
                                }
                                None => true,
                            },
                            _ => true,
                        };
                        let issuer = if split {
                            None
                        } else {
                            Some(
                                read_company_display_name(connection, company.as_str())
                                    .await
                                    .map_err(business)?,
                            )
                        };
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let actor = PosActor {
                            user_id: current.user_id().clone(),
                            holding_id: current.holding_id().clone(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            assignment_id: assignment.id.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let catalog_scope=match &command.input {
                            PosCommandInput::SaleAdd(input)=>{
                                let sale=PgPosCommandRepository::new(connection).sale(&company,&input.id).await.map_err(business)?;
                                sale.map(|sale|(sale.register_id,input.product_id.clone()))
                            }
                            PosCommandInput::SaleUpdateLine(input)=>{
                                let mut snapshot=PgPosCommandRepository::new(connection);
                                let sale=snapshot.sale(&company,&input.id).await.map_err(business)?;
                                match sale {
                                    Some(sale)=>snapshot.sale_line(&sale.id,&input.line_id).await.map_err(business)?.filter(|line|input.modifier_ids.is_some()||input.modifier_selections.is_some()||input.quantity_milli>line.quantity_milli).map(|line|(sale.register_id,line.product_id)),
                                    None=>None,
                                }
                            }
                            _=>None,
                        };
                        let catalog=if split {None} else if let Some((register_id,product_id))=catalog_scope {
                            read_pos_catalog_product(connection,&company,&register_id,&product_id).await.map_err(business)?.map(|product|PosCatalogSnapshot {
                                register_id,product:PosCatalogSnapshotProduct {
                                    schedule_json:product.schedule_json,id:product.id,name:product.name,price_minor:product.price_minor,tax_bps:product.tax_bps,tax_inclusive:product.tax_inclusive,
                                    kind:product.kind,station:product.station,recipe_json:product.recipe_json,modifiers_json:product.modifiers_json,catalog_version:product.catalog_version,
                                }
                            })
                        } else {None};
                        let stock = match &command.input {
                            _ if split => None,
                            PosCommandInput::PaymentCreate(_)
                            | PosCommandInput::SaleComplete(_)
                            | PosCommandInput::Kitchen(_) => {
                                let rows = read_availability(
                                    connection,
                                    company.as_str(),
                                    actor.branch_id.as_ref().map(|branch| branch.as_str()),
                                )
                                .await
                                .map_err(business)?;
                                Some(
                                    rows.into_iter()
                                        .map(|row| Ok::<_,BusinessError>(PosStockRow {
                                            warehouse_id: row.warehouse_id,
                                            product_id: row.product_id,
                                            quantity_milli: row.quantity_milli,
                                            reserved_milli: row.reserved_milli.checked_add(row.quarantined_milli).ok_or_else(||BusinessError::invalid("POS_STOCK_UNAVAILABLE","Review the held stock quantity."))?,
                                            value_minor: row.value_minor,
                                        }))
                                        .collect::<Result<Vec<_>,_>>()?,
                                )
                            }
                            _ => None,
                        };
                        let bank = match &command.input {
                            _ if split => None,
                            PosCommandInput::PaymentVerifyTransfer(input) => {
                                read_pos_bank_transaction(
                                    connection,
                                    company.as_str(),
                                    &input.bank_transaction_id,
                                )
                                .await
                                .map_err(business)?
                            }
                            _ => None,
                        };
                        let hotel = PgPosCommandRepository::new(connection)
                            .company_hotel_registers(&company)
                            .await
                            .map_err(business)?;
                        let mut days = Vec::new();
                        let mut room_charge = None;
                        let mut properties = Vec::new();
                        let mut sources = Vec::new();
                        match &command.input {
                            _ if split => {}
                            PosCommandInput::ShiftOpen(input) => {
                                let register = PgPosCommandRepository::new(connection).register(&company, &input.register_id).await.map_err(business)?;
                                if let Some(register) = register {
                                    if let Some(property_id) = &register.property_id {
                                        let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, property_id, &register.branch_id, &business_date).await?;
                                        days.push((property_id.clone(), register.branch_id.clone(), business_date.clone(), open));
                                    }
                                }
                            }
                            PosCommandInput::SaleCreate(input) => {
                                let shift = PgPosCommandRepository::new(connection).shift(&company, &input.shift_id).await.map_err(business)?;
                                if let Some(shift) = shift {
                                    let register = PgPosCommandRepository::new(connection).register(&company, &shift.register_id).await.map_err(business)?;
                                    if let Some(register) = register {
                                        if let Some(property_id) = &register.property_id {
                                            let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, property_id, &register.branch_id, &business_date).await?;
                                            days.push((property_id.clone(), register.branch_id.clone(), business_date.clone(), open));
                                        }
                                    }
                                }
                            }
                            PosCommandInput::Kitchen(input) => {
                                let fulfillment = PgPosCommandRepository::new(connection).kitchen_fulfillment(&company, &input.id).await.map_err(business)?;
                                if let Some(fulfillment) = fulfillment {
                                    for property_id in &fulfillment.property_ids {
                                        let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, property_id, &fulfillment.branch_id, &fulfillment.business_date).await?;
                                        days.push((property_id.clone(), fulfillment.branch_id.clone(), fulfillment.business_date.clone(), open));
                                    }
                                }
                            }
                            PosCommandInput::RefundRequest(input) => {
                                let sale = PgPosCommandRepository::new(connection).sale(&company, &input.id).await.map_err(business)?;
                                if let Some(sale) = sale {
                                    let exists = PgPosHospitality::new(connection, company.clone()).room_charge_exists(&sale.id).await?;
                                    room_charge = Some((sale.id.clone(), exists));
                                }
                            }
                            PosCommandInput::SaleChargeToRoom(input) => {
                                let sale = PgPosCommandRepository::new(connection).sale(&company, &input.id).await.map_err(business)?;
                                if let Some(sale) = sale {
                                    let register = PgPosCommandRepository::new(connection).register(&company, &sale.register_id).await.map_err(business)?;
                                    if let Some(register) = register {
                                        if let Some(property_id) = &register.property_id {
                                            let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, property_id, &sale.branch_id, &sale.business_date).await?;
                                            days.push((property_id.clone(), sale.branch_id.clone(), sale.business_date.clone(), open));
                                        }
                                    }
                                    let property = PgPosHospitality::new(connection, company.clone()).pms_property(&company, &input.property_id).await?;
                                    properties.push((input.property_id.clone(), property));
                                }
                            }
                            PosCommandInput::RoomChargeReversalRequest(input) => {
                                let sale = PgPosCommandRepository::new(connection).sale(&company, &input.id).await.map_err(business)?;
                                if let Some(sale) = sale {
                                    let source_key = format!("pos:{}:{}", sale.id, sale.id);
                                    let source = PgPosHospitality::new(connection, company.clone()).pms_source_property(&company, &source_key, &sale.branch_id).await?;
                                    sources.push((source_key, sale.branch_id.clone(), source));
                                    let property = PgPosHospitality::new(connection, company.clone()).pms_property(&company, &input.property_id).await?;
                                    properties.push((input.property_id.clone(), property));
                                }
                            }
                            PosCommandInput::RoomChargeReversalReview(input) => {
                                let request = PgPosCommandRepository::new(connection).reversal_request_locked(&input.id).await.map_err(business)?;
                                if let Some(request) = request {
                                    let property = PgPosHospitality::new(connection, company.clone()).pms_property(&company, &request.property_id).await?;
                                    let reversal_date = property.as_ref().map(|property| property.business_date.clone());
                                    properties.push((request.property_id.clone(), property));
                                    if command.operation() == "room_charge_reversal.approve_pms" {
                                        let sale = PgPosCommandRepository::new(connection).sale(&company, &request.sale_id).await.map_err(business)?;
                                        if let Some(sale) = sale {
                                            let source_key = format!("pos:{}:{}", sale.id, sale.id);
                                            let source = PgPosHospitality::new(connection, company.clone()).pms_source_property(&company, &source_key, &sale.branch_id).await?;
                                            sources.push((source_key, sale.branch_id.clone(), source));
                                            let register = PgPosCommandRepository::new(connection).register(&company, &sale.register_id).await.map_err(business)?;
                                            if let Some(register) = register {
                                                if let Some(property_id) = &register.property_id {
                                                    let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, property_id, &sale.branch_id, &business_date).await?;
                                                    days.push((property_id.clone(), sale.branch_id.clone(), business_date.clone(), open));
                                                    if let Some(date) = &reversal_date {
                                                        let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, property_id, &sale.branch_id, date).await?;
                                                        days.push((property_id.clone(), sale.branch_id.clone(), date.clone(), open));
                                                    }
                                                }
                                            }
                                            let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, &request.property_id, &sale.branch_id, &business_date).await?;
                                            days.push((request.property_id.clone(), sale.branch_id.clone(), business_date.clone(), open));
                                            if let Some(date) = &reversal_date {
                                                let open = PgPosHospitality::new(connection, company.clone()).hotel_day_open(&company, &request.property_id, &sale.branch_id, date).await?;
                                                days.push((request.property_id.clone(), sale.branch_id.clone(), date.clone(), open));
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                        let settings_setup = if split { None } else if let PosCommandInput::SettingsSave(input) = &command.input {
                            let accounts: Value = serde_json::from_str(&input.accounts_json).map_err(|_| BusinessError::invalid("POS_ACCOUNT_INVALID", "Review the POS accounts."))?;
                            let chart = accounts.get("chartId").and_then(Value::as_str).ok_or_else(|| BusinessError::invalid("POS_ACCOUNT_INVALID", "Choose the POS chart."))?;
                            let account_ids = accounts.as_object().ok_or_else(|| BusinessError::invalid("POS_ACCOUNT_INVALID", "Choose the POS accounts."))?
                                .iter().filter(|(key, _)| key.as_str() != "chartId")
                                .map(|(_, value)| value.as_str().map(str::to_owned).ok_or_else(|| BusinessError::invalid("POS_ACCOUNT_INVALID", "Choose the POS accounts.")))
                                .collect::<Result<Vec<_>, _>>()?;
                            let accounts_valid = erpx_finance_server::public::pos_setup::validate_pos_setup_accounts(connection, &company, chart, &input.currency, &account_ids).await?;
                            let commerce_currency = erpx_commerce_server::public::pos_catalog::read_pos_setup_currency(connection, &company).await?;
                            Some(PosSettingsSetup { company: company.clone(), accounts_json: input.accounts_json.clone(), currency: input.currency.clone(), accounts_valid, commerce_currency })
                        } else { None };
                        let warehouse_setup = if split { None } else if let PosCommandInput::RegisterSave(input) = &command.input {
                            let branch = erpx_commerce_server::public::pos_catalog::read_pos_setup_warehouse(connection, &company, &input.warehouse_id).await?;
                            Some(PosWarehouseSetup { company: company.clone(), warehouse_id: input.warehouse_id.clone(), branch })
                        } else { None };
                        let products_setup = if split { None } else if let PosCommandInput::CatalogSave(input) = &command.input {
                            let mut requested = input.ingredient_ids.clone(); requested.push(input.product_id.clone()); requested.sort(); requested.dedup();
                            let active = erpx_commerce_server::public::pos_catalog::read_pos_setup_products(connection, &company, &requested).await?;
                            Some(PosProductSetup { company: company.clone(), requested, active })
                        } else { None };
                        let policy_request=match &command.input {
                            _ if split => None,
                            PosCommandInput::SettingsServicePolicy(input) if input.policy.enabled=>{
                                let settings=PgPosCommandRepository::new(connection).settings(&company).await.map_err(business)?.ok_or_else(||BusinessError::invalid("POS_SETUP_REQUIRED","Configure POS before its pricing policy."))?;
                                let accounts:Value=serde_json::from_str(&settings.accounts_json).map_err(|_|BusinessError::invalid("POS_ACCOUNT_INVALID","Review the POS accounts."))?;
                                Some((input.policy.clone(),accounts,settings.currency))
                            },
                            PosCommandInput::SettingsSave(input)=>{
                                let policy=PgPosCommandRepository::new(connection).service_policy(&company).await.map_err(business)?;
                                if policy.enabled{Some((policy,serde_json::from_str(&input.accounts_json).map_err(|_|BusinessError::invalid("POS_ACCOUNT_INVALID","Review the POS accounts."))?,input.currency.clone()))}else{None}
                            },
                            PosCommandInput::SaleCreate(_)|PosCommandInput::AccountingApprove(_)=>{
                                let mut repo=PgPosCommandRepository::new(connection);
                                let policy=repo.service_policy(&company).await.map_err(business)?;
                                if policy.enabled{
                                    let settings=repo.settings(&company).await.map_err(business)?.ok_or_else(||BusinessError::invalid("POS_SETUP_REQUIRED","Configure the POS Company."))?;
                                    Some((policy,serde_json::from_str(&settings.accounts_json).map_err(|_|BusinessError::invalid("POS_ACCOUNT_INVALID","Review the POS accounts."))?,settings.currency))
                                }else{None}
                            },_=>None
                        };
                        let policy_account=if let Some((policy,accounts,currency))=policy_request {
                            let account=policy.revenue_account_id.ok_or_else(||BusinessError::invalid("POS_SERVICE_CHARGE_ACCOUNT_INVALID","Choose the gratuity revenue account."))?;
                            let chart=accounts["chartId"].as_str().ok_or_else(||BusinessError::invalid("POS_ACCOUNT_INVALID","Choose the POS chart."))?.to_owned();
                            let valid=erpx_finance_server::public::pos_setup::validate_pos_service_charge_account(connection,&company,&chart,&currency,&account).await?;
                            Some(PosPolicyAccountSource{company:company.clone(),chart,currency,account,valid})
                        }else{None};
                        let provider_account=if !split && let PosCommandInput::PaymentCreate(input)=&command.input {
                            if matches!(input.method.as_str(),"stripe_card"|"stripe_promptpay") && stripe_realm.is_some() {
                                let sale=PgPosCommandRepository::new(connection).sale(&company,&input.id).await.map_err(business)?.ok_or_else(not_found)?;
                                let accounts:Value=serde_json::from_str(&sale.accounts_json).map_err(|_|BusinessError::invalid("POS_ACCOUNT_INVALID","Review the bill's captured accounts."))?;
                                let chart=accounts["chartId"].as_str().ok_or_else(||BusinessError::invalid("POS_ACCOUNT_INVALID","Choose the bill's Finance chart."))?;
                                let stripe=accounts["stripe"].as_str().ok_or_else(||BusinessError::invalid("POS_ACCOUNT_INVALID","Choose the bill's Stripe clearing account."))?;
                                let valid=erpx_finance_server::public::pos_setup::validate_pos_setup_accounts(connection,&company,chart,&sale.currency,&[stripe.to_owned()]).await?;
                                Some(PosProviderAccountSource{company:company.clone(),accounts_json:sale.accounts_json,currency:sale.currency,valid})
                            }else{None}
                        }else{None};
                        let finance_facts = if split {
                            Some(scoped_finance_facts(connection, &company).await?)
                        } else {
                            None
                        };
                        let mut repository = PgPosCommandRepository::new(connection).with_stripe_realm(stripe_realm).with_stripe_binding(erpx_identity_access_server::public::effective_authority::QueuedWorkBinding::from_current(current).to_json()?);
                        repository = match finance_facts {
                            Some(facts) => repository.with_finance_facts(facts),
                            None => repository.with_legacy_finance(),
                        };
                        let mut finance = PosFinanceQueue {
                            prepared_company:company.clone(),
                            provider_account,
                            policy_account,
                            settings_setup,
                            business_date,
                            period_open,
                            party_exists: party,
                            journals: Vec::new(),
                            receipts: Vec::new(),
                            invoices: Vec::new(),
                            refund_payments: Vec::new(),
                            sale_money: Vec::new(),
                            invoice_allocations: Vec::new(),
                            bank,
                            bank_matches: Vec::new(),
                        };
                        let mut inventory = PosInventoryQueue { warehouse_setup, products_setup, ..PosInventoryQueue::default() };
                        let mut hospitality = PosHospitalitySnapshot { hotel, days, room_charge, properties, sources };
                        let mut organization = PosOrganizationSnapshot(issuer);
                        let result: PosResult = execute_pos_command(
                            &actor,
                            &command,
                            &mut repository,
                            catalog.as_ref(),
                            stock.as_deref(),
                            &mut finance,
                            &mut inventory,
                            &mut hospitality,
                            &mut organization,
                            now,
                        )
                        .await?;
                        let sale_documents=repository.take_sale_documents();
                        let finance_writes=repository.take_finance_writes();
                        drop(repository);
                        flush_finance_writes(connection,&company,&finance_writes).await?;
                        for (company,product_id,price,version) in &inventory.price_updates {
                            if !erpx_commerce_server::public::pos_catalog::update_pos_catalog_price(connection,company,product_id,*price,*version).await.map_err(business)? {
                                return Err(BusinessError::new(FailureKind::Conflict,"POS_CATALOG_CHANGED","The product price changed. Review the current catalogue.").into());
                            }
                        }

                        let finance_actor = FinanceActor {
                            user_id: actor.user_id.clone(),
                            holding_id: actor.holding_id.clone(),
                            company_id: actor.company_id.clone(),
                            assignment_id: actor.assignment_id.clone(),
                        };
                        for (company,parts,date) in &inventory.dates {
                            erpx_inventory_server::public::pos_consumption::require_pos_consumption_date(connection,company.as_str(),&parts.iter().map(|part|erpx_inventory_server::public::pos_consumption::PosConsumptionPart{fulfillment_id:part.fulfillment_id.clone(),warehouse_id:part.warehouse_id.clone(),product_id:part.product_id.clone(),quantity_milli:part.quantity_milli,expected_value_minor:part.expected_value_minor}).collect::<Vec<_>>(),date).await?;
                        }
                        flush_pos_effects(
                            connection,
                            clock.as_ref(),
                            &finance_actor,
                            PosEffectFlush {
                                journals: &finance.journals,
                                receipts: &finance.receipts,
                                invoices: &finance.invoices,
                                sale_documents:&sale_documents,
                                refund_payments: &finance.refund_payments,
                                sale_money: &finance.sale_money,
                                invoice_allocations: &finance.invoice_allocations,
                                bank_matches: &finance.bank_matches,
                                consumption: &inventory.parts,
                                returns: &inventory.returns,
                            },
                        )
                        .await
                        .map_err(business)?;
                        let data=result.to_wire();
                        Ok(PosCommandHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

/// Mirrors the retained `ERPX_POS_PACKAGE_ENFORCEMENT` rollout switch.
pub(crate) fn pos_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw =
        std::env::var("ERPX_POS_PACKAGE_ENFORCEMENT").unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "POS_PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

const POS_PURCHASE_CAPABILITIES: [&str; 12] = [
    "pos.sales",
    "pos.payments",
    "pos.refunds",
    "pos.shifts",
    "pos.restaurant",
    "pos.kitchen",
    "pos.hotel-charge",
    "inventory.stock-core",
    "finance.pos-posting",
    "finance.accounting",
    "finance.hotel-posting",
    "pms.guest-accounts",
];

/// Build the retained purchase projection once per workspace read: three
/// batched inspections (new-work, settle-existing, history) over the same
/// capability set, exactly like `readPurchasedAccesses` in the TS wrapper.
async fn workspace_entitlements(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    _tab: Option<PosWorkspaceTab>,
    now: TimestampMillis,
) -> Result<PosWorkspaceEntitlements, Error> {
    let mode = pos_purchase_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PosWorkspaceEntitlements::default());
    }
    let catalogue = current_package_catalogue()?;
    let mut facts: std::collections::BTreeMap<String, (bool, bool, bool)> =
        POS_PURCHASE_CAPABILITIES
            .iter()
            .map(|capability| ((*capability).to_owned(), (false, false, false)))
            .collect();
    let mut revision = String::new();
    for purpose in [
        CapabilityPurpose::NewWork,
        CapabilityPurpose::SettleExisting,
        CapabilityPurpose::History,
    ] {
        let request = PurchaseRequest {
            capabilities: POS_PURCHASE_CAPABILITIES
                .iter()
                .map(|capability| (*capability).to_owned())
                .collect(),
            purpose,
            mode,
        };
        let mut reader = PgCompanyPurchaseReader::new(
            holding.clone(),
            company.clone(),
            &mut *connection,
            &catalogue,
        );
        let inspection = reader.inspect(&request, now).await?;
        revision = inspection.revision.clone();
        for access in &inspection.access {
            if let Some(entry) = facts.get_mut(&access.capability) {
                match purpose {
                    CapabilityPurpose::NewWork => entry.0 = access.allowed_by_mode,
                    CapabilityPurpose::SettleExisting => entry.1 = access.allowed_by_mode,
                    CapabilityPurpose::History => entry.2 = access.allowed_by_mode,
                }
            }
        }
    }
    let history = |capability: &str| facts.get(capability).map(|entry| entry.2).unwrap_or(false);
    let new_work = |capability: &str| facts.get(capability).map(|entry| entry.0).unwrap_or(false);
    let mut purchases = serde_json::Map::new();
    for (capability, (new_work, settle_existing, history)) in &facts {
        purchases.insert(
            capability.clone(),
            serde_json::json!({
                "newWork": new_work,
                "settleExisting": settle_existing,
                "history": history,
                "revision": revision,
            }),
        );
    }
    Ok(PosWorkspaceEntitlements {
        package_enforced: true,
        sales_history: history("pos.sales"),
        kitchen_history: history("pos.kitchen"),
        shifts_history: history("pos.shifts"),
        room_charge_enabled: new_work("pos.hotel-charge")
            && new_work("pms.guest-accounts")
            && new_work("finance.hotel-posting"),
        purchases: Some(Value::Object(purchases)),
    })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PgPosEntitlementsPort;

impl PgPosEntitlementsPort {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl PosEntitlementsPort for PgPosEntitlementsPort {
    fn entitlements<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding: &'a HoldingId,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> Fut<'a, PosWorkspaceEntitlements> {
        Box::pin(async move {
            workspace_entitlements(connection, holding, company, None, now)
                .await
                .map_err(business)
        })
    }
}

pub struct PosBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<PosService<C>>,
}

impl<C: Clock + Send + Sync + 'static> PosBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<PosService<C>>,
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
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    pub(crate) fn service(&self) -> &Arc<PosService<C>> {
        &self.service
    }

    /// Plain session context (no mutation selection; e.g. the Stripe
    /// OAuth callback redirect carrying only the session cookie).
    pub(crate) fn session_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        self.context(headers)
    }

    /// Mutation context (revision/assignment required), mirroring
    /// `command_context` exactly.
    pub(crate) fn mutation_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        self.command_context(headers)
    }
}

impl<C: Clock + Send + Sync + 'static> PosBackend<C> {
    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let (proof, mut selection) = self.context(headers)?;
        let revision = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(|| {
                BusinessError::invalid("POS_CONTEXT_REQUIRED", "Use the current work revision.")
            })?
            .parse()
            .map_err(|_| {
                BusinessError::invalid("POS_CONTEXT_REQUIRED", "Use the current work revision.")
            })?;
        let assignment = unique_request_header(headers, "x-erpx-context-assignment")?
            .ok_or_else(|| {
                BusinessError::invalid("POS_CONTEXT_REQUIRED", "Choose the current assignment.")
            })?
            .to_owned();
        let assignment_version =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "POS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?
                .parse()
                .map_err(|_| {
                    BusinessError::invalid(
                        "POS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?;
        selection.mutation = true;
        selection.expected = Some(ExpectedWorkSelection {
            revision,
            assignment_id: AssignmentId::new(assignment)?,
            assignment_version,
        });
        Ok((proof, selection))
    }
}

impl<C: Clock + Send + Sync + 'static> PosCommandHttpBackend for PosBackend<C> {
    fn company_id(&self) -> &str {
        self.service.company().as_str()
    }

    fn execute<'a>(
        &'a self,
        request: PosCommandHttpRequest<'a>,
    ) -> PosCommandHttpFuture<'a, PosCommandHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            self.service
                .command(request.host, proof, selection, request.command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> CashMovementHttpBackend for PosBackend<C> {
    fn company_id(&self) -> &str {
        self.service.company().as_str()
    }

    fn create<'a>(
        &'a self,
        request: CashMovementHttpRequest<'a>,
    ) -> CashMovementHttpFuture<'a, CashMovementHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let key = CommandKey::new(request.key)?;
            let shift_id = RecordId::new(request.shift_id)?;
            let command = CreateCashMovement {
                key,
                shift_id,
                expected_version: request.expected_version,
                amount_minor: request.amount_minor,
                reason: request.reason.to_owned(),
            };
            self.service
                .create(request.host, proof, move || Ok(selection), command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PosWorkspaceHttpBackend for PosBackend<C> {
    fn read_backoffice<'a>(
        &'a self,
        request: erpx_pos_server::public::read::PosBackofficeHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, erpx_pos_server::public::read::PosBackofficeWorkspaceHttpResponse>
    {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .backoffice_workspace(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.query,
                    request.finance_mode,
                    request.movement_id,
                )
                .await
                .map_err(business)
        })
    }
    fn read_day_report<'a>(
        &'a self,
        request: erpx_pos_server::public::read::PosDayReportHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .day_report(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.branch_id,
                    request.business_date,
                )
                .await
                .map_err(business)
        })
    }
    fn read_catalogue<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, erpx_pos_server::public::read::PosCatalogueSettingsHttpResponse>
    {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .catalogue_settings(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }
    fn read_front<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, erpx_pos_server::public::read::PosFrontWorkspaceHttpResponse>
    {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .front_workspace(request.host, proof, move || Ok(selection), request.query)
                .await
                .map_err(business)
        })
    }

    fn company_id(&self) -> &str {
        self.service.company().as_str()
    }

    fn read<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .workspace(request.host, proof, move || Ok(selection), request.query)
                .await
                .map_err(business)
        })
    }
}
#[allow(dead_code)]
fn _router(targets: Vec<CashMovementHttpTarget>) -> Result<axum::Router, BusinessError> {
    erpx_pos_server::public::cash_movement_http::cash_movement_router(targets)
}

#[cfg(test)]
mod tests {
    use super::{
        AccountPolicy, Clock, DeviceProof, HoldingWorkAuthorizer, HoldingWorkspaceRequest,
        PosCommand, PosCommandSources,
        PosConfiguration, PosFinanceQueue, PosHospitalitySnapshot, PosInventoryQueue,
        PosOrganizationSnapshot, PosScopedCommandSources, PosService, PosWorkspaceQuery,
        PosWorkspaceTab, business, command_permission, derive_pos_companies, finance_facts_from,
        finance_writes_scoped, split_gate, workspace_access,
    };
    use erpx_identity_access_server::public::account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry,
    };
    use erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement;
    use erpx_identity_access_server::public::HoldingOrigin;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::{
        CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
    };
    use erpx_pos_server::public::commands::{
        FinanceWrite, PosFinancePort, PosHospitalityPort, PosInventoryPort, PosOrganizationPort,
        PosPmsPropertyFacts, PosPmsSourceFacts,
    };
    use std::collections::BTreeSet;

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn snapshot(hotel: bool) -> PosHospitalitySnapshot {
        PosHospitalitySnapshot {
            hotel,
            days: Vec::new(),
            room_charge: None,
            properties: Vec::new(),
            sources: Vec::new(),
        }
    }

    fn granted(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn finance_mode_workspace_access_requires_finance_read() {
        let request = workspace_access(true);
        match &request.permission {
            WorkPermissionRequirement::Exact(permission) => {
                assert_eq!(permission.as_str(), "finance.read")
            }
            other => panic!("finance mode must require exact finance.read, got {other:?}"),
        }
        assert!(
            request
                .permission
                .is_satisfied_by(&granted(&["finance.read"]))
        );
        assert!(!request.permission.is_satisfied_by(&granted(&["pos.read"])));
        assert!(!request.permission.is_satisfied_by(&granted(&[])));
        assert_eq!(request.module.as_deref(), Some("pos"));
        assert_eq!(request.destination, "pos");
        assert!(request.api);
    }

    #[test]
    fn standard_workspace_access_requires_pos_read() {
        let request = workspace_access(false);
        match &request.permission {
            WorkPermissionRequirement::Exact(permission) => {
                assert_eq!(permission.as_str(), "pos.read")
            }
            other => panic!("standard mode must require exact pos.read, got {other:?}"),
        }
        assert!(request.permission.is_satisfied_by(&granted(&["pos.read"])));
        assert!(
            !request
                .permission
                .is_satisfied_by(&granted(&["finance.read"]))
        );
        assert!(!request.permission.is_satisfied_by(&granted(&[])));
        assert_eq!(request.module.as_deref(), Some("pos"));
        assert_eq!(request.destination, "pos");
        assert!(request.api);
    }

    #[test]
    fn settings_bootstrap_requires_configure_at_composition_gate() {
        assert_eq!(command_permission("settings.bootstrap"), "pos.configure");
        assert_eq!(command_permission("shift.open"), "pos.sell");
        assert_eq!(command_permission("settings.save"), "pos.accounting.prepare");
        assert_eq!(command_permission("register.save"), "pos.configure");
    }

    #[test]
    fn derive_pos_companies_mounts_every_finance_read_company() {
        let holding = HoldingId::new("h002").unwrap();
        let reads = std::collections::BTreeMap::from([(
            holding.clone(),
            [
                CompanyId::new("co-1").unwrap(),
                CompanyId::new("co-2").unwrap(),
            ]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        )]);
        let derived = derive_pos_companies(&reads);
        assert_eq!(derived, reads);
        assert_eq!(derived[&holding].len(), 2);
        assert!(derive_pos_companies(&std::collections::BTreeMap::new()).is_empty());
    }

    #[tokio::test]
    async fn non_hotel_snapshot_answers_without_pms_reads() {
        let company = company();
        let mut snapshot = snapshot(false);
        assert!(
            snapshot
                .hotel_day_open(&company, "prop-1", "branch-1", "2026-01-01")
                .await
                .unwrap()
        );
        assert!(!snapshot.room_charge_exists("sale-1").await.unwrap());
    }

    #[tokio::test]
    async fn hotel_day_open_requires_exact_property_branch_and_date() {
        let company = company();
        let mut snapshot = snapshot(true);
        snapshot.days = vec![(
            "prop-1".into(),
            "branch-1".into(),
            "2026-01-01".into(),
            false,
        )];
        assert!(
            !snapshot
                .hotel_day_open(&company, "prop-1", "branch-1", "2026-01-01")
                .await
                .unwrap()
        );
        for (property, branch, date) in [
            ("prop-2", "branch-1", "2026-01-01"),
            ("prop-1", "branch-2", "2026-01-01"),
            ("prop-1", "branch-1", "2026-01-02"),
        ] {
            let error = snapshot
                .hotel_day_open(&company, property, branch, date)
                .await
                .unwrap_err();
            assert_eq!(error.code, "POS_HOSPITALITY_PORT_REQUIRED");
        }
    }

    #[tokio::test]
    async fn hotel_day_open_answers_today_and_reversal_dates_for_same_property() {
        let company = company();
        let mut snapshot = snapshot(true);
        snapshot.days = vec![
            ("prop-1".into(), "branch-1".into(), "2026-01-01".into(), true),
            ("prop-1".into(), "branch-1".into(), "2026-01-03".into(), false),
            ("prop-2".into(), "branch-1".into(), "2026-01-03".into(), true),
        ];
        assert!(
            snapshot
                .hotel_day_open(&company, "prop-1", "branch-1", "2026-01-01")
                .await
                .unwrap()
        );
        assert!(
            !snapshot
                .hotel_day_open(&company, "prop-1", "branch-1", "2026-01-03")
                .await
                .unwrap()
        );
        assert!(
            snapshot
                .hotel_day_open(&company, "prop-2", "branch-1", "2026-01-03")
                .await
                .unwrap()
        );
        let error = snapshot
            .hotel_day_open(&company, "prop-2", "branch-1", "2026-01-01")
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_HOSPITALITY_PORT_REQUIRED");
    }

    #[tokio::test]
    async fn room_charge_exists_matches_exact_sale_and_fails_closed_for_hotel() {
        let mut snapshot = snapshot(true);
        snapshot.room_charge = Some(("sale-1".into(), true));
        assert!(snapshot.room_charge_exists("sale-1").await.unwrap());
        let error = snapshot.room_charge_exists("sale-2").await.unwrap_err();
        assert_eq!(error.code, "POS_HOSPITALITY_PORT_REQUIRED");
    }

    #[tokio::test]
    async fn pms_property_returns_stored_facts_none_and_fails_closed_on_miss() {
        let company = company();
        let mut snapshot = snapshot(true);
        snapshot.properties = vec![
            (
                "prop-1".into(),
                Some(PosPmsPropertyFacts {
                    branch_id: "branch-1".into(),
                    business_date: "2026-01-01".into(),
                    version: 3,
                    state: "open".into(),
                }),
            ),
            ("prop-2".into(), None),
        ];
        assert_eq!(
            snapshot.pms_property(&company, "prop-1").await.unwrap(),
            Some(PosPmsPropertyFacts {
                branch_id: "branch-1".into(),
                business_date: "2026-01-01".into(),
                version: 3,
                state: "open".into(),
            })
        );
        assert_eq!(
            snapshot.pms_property(&company, "prop-2").await.unwrap(),
            None
        );
        let error = snapshot.pms_property(&company, "prop-3").await.unwrap_err();
        assert_eq!(error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
    }

    #[tokio::test]
    async fn pms_source_property_requires_exact_source_and_branch() {
        let company = company();
        let mut snapshot = snapshot(true);
        snapshot.sources = vec![
            (
                "pos:sale-1:sale-1".into(),
                "branch-1".into(),
                Some(PosPmsSourceFacts {
                    property_id: "prop-1".into(),
                }),
            ),
            ("pos:sale-2:sale-2".into(), "branch-1".into(), None),
        ];
        assert_eq!(
            snapshot
                .pms_source_property(&company, "pos:sale-1:sale-1", "branch-1")
                .await
                .unwrap(),
            Some(PosPmsSourceFacts {
                property_id: "prop-1".into(),
            })
        );
        assert_eq!(
            snapshot
                .pms_source_property(&company, "pos:sale-2:sale-2", "branch-1")
                .await
                .unwrap(),
            None
        );
        let error = snapshot
            .pms_source_property(&company, "pos:sale-1:sale-1", "branch-2")
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
    }

    #[tokio::test]
    async fn room_charge_exists_returns_false_for_preloaded_sale_without_charge() {
        let mut snapshot = snapshot(true);
        snapshot.room_charge = Some(("sale-1".into(), false));
        assert!(!snapshot.room_charge_exists("sale-1").await.unwrap());
        let error = snapshot.room_charge_exists("sale-2").await.unwrap_err();
        assert_eq!(error.code, "POS_HOSPITALITY_PORT_REQUIRED");
    }

    #[tokio::test]
    async fn pms_facts_return_stored_hits_for_non_hotel_snapshot() {
        let company = company();
        let mut snapshot = snapshot(false);
        snapshot.properties = vec![(
            "prop-1".into(),
            Some(PosPmsPropertyFacts {
                branch_id: "branch-1".into(),
                business_date: "2026-01-01".into(),
                version: 2,
                state: "open".into(),
            }),
        )];
        snapshot.sources = vec![(
            "pos:sale-1:sale-1".into(),
            "branch-1".into(),
            Some(PosPmsSourceFacts {
                property_id: "prop-1".into(),
            }),
        )];
        assert_eq!(
            snapshot.pms_property(&company, "prop-1").await.unwrap(),
            Some(PosPmsPropertyFacts {
                branch_id: "branch-1".into(),
                business_date: "2026-01-01".into(),
                version: 2,
                state: "open".into(),
            })
        );
        assert_eq!(
            snapshot
                .pms_source_property(&company, "pos:sale-1:sale-1", "branch-1")
                .await
                .unwrap(),
            Some(PosPmsSourceFacts {
                property_id: "prop-1".into(),
            })
        );
    }

    #[tokio::test]
    async fn pms_facts_fail_closed_on_miss_for_non_hotel_snapshot() {
        let company = company();
        let mut snapshot = snapshot(false);
        let error = snapshot.pms_property(&company, "prop-1").await.unwrap_err();
        assert_eq!(error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
        let error = snapshot
            .pms_source_property(&company, "pos:sale-1:sale-1", "branch-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
    }

    #[test]
    fn split_sources_take_no_cross_product_locks() {
        assert!(!PosScopedCommandSources::split().cross_product_locks());
        assert!(PosCommandSources::legacy().cross_product_locks());
    }

    #[tokio::test]
    async fn split_organization_port_fails_closed_without_issuer() {
        let company = company();
        let mut snapshot = PosOrganizationSnapshot(None);
        let error = snapshot.issuer_name(&company).await.unwrap_err();
        assert_eq!(error.code, "POS_SPLIT_PORT_REQUIRED");
    }

    #[tokio::test]
    async fn legacy_organization_port_returns_bound_issuer() {
        let company = company();
        let mut snapshot = PosOrganizationSnapshot(Some("Acme".into()));
        assert_eq!(snapshot.issuer_name(&company).await.unwrap(), "Acme");
    }

    #[tokio::test]
    async fn split_finance_queue_without_sources_fails_closed() {
        let company = company();
        let mut queue = PosFinanceQueue::stripe_receipt(company.clone(), "2026-01-01".into(), false);
        let error = queue.open_period(&company, "2026-01-01").await.unwrap_err();
        assert_eq!(error.code, "POS_PERIOD_CLOSED");
        let error = queue
            .validate_provider_account(&company, "{}", "THB")
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_STRIPE_FINANCE_SOURCE_REQUIRED");
    }

    #[tokio::test]
    async fn split_inventory_queue_without_setup_fails_closed() {
        let company = company();
        let mut queue = PosInventoryQueue::default();
        let error = queue
            .setup_products(&company, &["product-1".into()])
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_SETUP_SOURCES_REQUIRED");
        let error = queue
            .setup_warehouse(&company, "warehouse-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_SETUP_SOURCES_REQUIRED");
    }

    #[test]
    fn split_front_workspace_fails_closed_without_external_port() {
        let error = split_gate(true).unwrap_err();
        assert_eq!(error.code, "POS_SPLIT_PORT_REQUIRED");
    }

    #[test]
    fn split_catalogue_settings_fails_closed_without_external_port() {
        let error = split_gate(true).unwrap_err();
        assert_eq!(error.code, "POS_SPLIT_PORT_REQUIRED");
    }

    #[test]
    fn legacy_front_and_catalogue_gates_allow_bound_reads() {
        assert!(split_gate(false).is_ok());
    }

    #[test]
    fn scoped_finance_facts_bind_company_chart_account_and_party() {
        let company = company();
        let charts = vec![serde_json::json!({
            "id": "chart-1",
            "base_currency": "THB",
            "status": "active",
        })];
        let accounts = vec![serde_json::json!({
            "id": "acct-1",
            "chart_id": "chart-1",
            "code": "1000",
            "category": "asset",
            "currency": null,
            "control_kind": "bank",
        })];
        let customers = vec![erpx_finance_server::public::pos_sources::PosFrontCustomerSource {
            id: "party-1".into(),
            name: "Acme".into(),
            phone: Some("081".into()),
            notification_email: None,
            address_json: "{}".into(),
            version: 1,
        }];
        let facts = match finance_facts_from(&company, charts, accounts, &customers) {
            Ok(facts) => facts,
            Err(error) => panic!("scoped facts must parse, got {}", business(error).code),
        };
        assert_eq!(facts.charts.len(), 1);
        assert_eq!(facts.charts[0].company_id, "company-1");
        assert_eq!(facts.charts[0].base_currency, "THB");
        assert_eq!(facts.accounts.len(), 1);
        assert_eq!(facts.accounts[0].company_id, "company-1");
        assert_eq!(facts.accounts[0].currency, None);
        assert_eq!(facts.accounts[0].status, "active");
        assert_eq!(facts.parties.len(), 1);
        assert_eq!(facts.parties[0].company_id, "company-1");
        assert_eq!(facts.parties[0].kind, "customer");
        assert_eq!(facts.parties[0].status, "active");
    }

    #[test]
    fn scoped_finance_facts_fail_closed_on_malformed_rows() {
        let company = company();
        let charts = vec![serde_json::json!({"id": "chart-1", "status": "active"})];
        let error = match finance_facts_from(&company, charts, vec![], &[]) {
            Ok(_) => panic!("malformed chart must fail closed"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");
        let accounts = vec![serde_json::json!({
            "id": "acct-1",
            "chart_id": "chart-1",
            "code": "1000",
            "category": "asset",
            "currency": 7,
            "control_kind": "bank",
        })];
        let error = match finance_facts_from(&company, vec![], accounts, &[]) {
            Ok(_) => panic!("malformed account must fail closed"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");
    }

    #[test]
    fn finance_writes_require_prepared_company() {
        let company = company();
        let matching = FinanceWrite::Customer {
            customer_id: "party-1".into(),
            company: company.clone(),
            code: "C-1".into(),
            name: "Acme".into(),
            currency: "THB".into(),
            phone: None,
            email: None,
            address_json: "{}".into(),
            now: TimestampMillis::new(1),
        };
        assert!(finance_writes_scoped(&company, &[matching]).is_ok());
        let foreign = FinanceWrite::BootstrapAccount {
            account_id: "acct-1".into(),
            chart_id: "chart-1".into(),
            company: CompanyId::new("company-2").unwrap(),
            code: "1000".into(),
            name: "Cash".into(),
            category: "asset".into(),
            currency: None,
            is_control: false,
            control_kind: "bank".into(),
            now: TimestampMillis::new(1),
        };
        let error = finance_writes_scoped(&company, &[foreign]).unwrap_err();
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");
    }

    struct FixedClock(TimestampMillis);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            self.0
        }
    }

    fn split_service() -> PosService<FixedClock> {
        let pool = || {
            connect_pool_lazy(
                &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                    .unwrap(),
                PoolLimits::default(),
            )
            .unwrap()
        };
        let policy = AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: Vec::new(),
        };
        let registry = ConfiguredHoldingRegistry::new(
            &policy,
            vec![ConfiguredAccountHolding {
                holding_id: HoldingId::new("h001").unwrap(),
                slug: "acme".into(),
                write_binding: "HOLDING_H001_DB".into(),
                read_binding: "HOLDING_H001_READ_DB".into(),
                files_binding: "HOLDING_H001_FILES".into(),
            }],
        )
        .unwrap();
        let authorizer = std::sync::Arc::new(
            HoldingWorkAuthorizer::new(
                pool(),
                pool(),
                HoldingId::new("h001").unwrap(),
                policy,
                std::sync::Arc::new(FixedClock(TimestampMillis::new(1_800_000_000_000))),
                std::sync::Arc::new(registry),
            )
            .unwrap(),
        );
        PosService::new_split(
            authorizer,
            PosConfiguration::new(HoldingId::new("h001").unwrap(), company()),
            std::sync::Arc::new(FixedClock(TimestampMillis::new(1_800_000_000_000))),
        )
    }

    fn split_request() -> HoldingWorkspaceRequest {
        HoldingWorkspaceRequest {
            company_id: company(),
            branch_slug: None,
            department_slug: None,
            expected: None,
            mutation: false,
        }
    }

    fn split_query(tab: PosWorkspaceTab) -> PosWorkspaceQuery {
        PosWorkspaceQuery {
            tab: Some(tab),
            sale_id: None,
            shift_id: None,
            search: String::new(),
            limit: 10,
            cursor: None,
            finance_mode: false,
        }
    }

    #[tokio::test]
    async fn split_routes_fail_closed_without_legacy_fallback() {
        let service = split_service();
        let host = "acme.example.test";

        let error = match service
            .workspace(
                host,
                DeviceProof::default(),
                || Ok(split_request()),
                split_query(PosWorkspaceTab::Sale),
            )
            .await
        {
            Ok(_) => panic!("split workspace must fail closed"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");

        let error = match service
            .front_workspace(
                host,
                DeviceProof::default(),
                || Ok(split_request()),
                split_query(PosWorkspaceTab::Sale),
            )
            .await
        {
            Ok(_) => panic!("split front workspace must fail closed"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");

        let error = match service
            .backoffice_workspace(
                host,
                DeviceProof::default(),
                || Ok(split_request()),
                split_query(PosWorkspaceTab::Reports),
                false,
                None,
            )
            .await
        {
            Ok(_) => panic!("split backoffice workspace must fail closed"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");

        let error = match service
            .day_report(
                host,
                DeviceProof::default(),
                || Ok(split_request()),
                "branch-1".into(),
                "2026-01-01".into(),
            )
            .await
        {
            Ok(_) => panic!("split day report must fail closed"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");

        let error = match service
            .catalogue_settings(host, DeviceProof::default(), || Ok(split_request()))
            .await
        {
            Ok(_) => panic!("split catalogue settings must fail closed"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");

        let command = PosCommand::for_stripe_sale_completion(
            CommandKey::new("command-key-1").unwrap(),
            "sale-1",
            1,
            None,
        )
        .unwrap();
        let error = match service
            .command(host, DeviceProof::default(), split_request(), command)
            .await
        {
            Ok(_) => panic!("split command must fail closed before execution"),
            Err(error) => error,
        };
        assert_eq!(business(error).code, "POS_SPLIT_PORT_REQUIRED");
    }

    #[tokio::test]
    async fn mismatched_company_request_fails_closed_before_authorizer() {
        let service = split_service();
        let foreign = HoldingWorkspaceRequest {
            company_id: CompanyId::new("company-2").unwrap(),
            branch_slug: None,
            department_slug: None,
            expected: None,
            mutation: false,
        };
        let gate = service.input(move || Ok(foreign));
        let error = match gate() {
            Ok(_) => panic!("foreign company must fail closed"),
            Err(error) => error,
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "POS_SCOPE_REQUIRED");
        let gate = service.input(|| Ok(split_request()));
        let request = match gate() {
            Ok(request) => request,
            Err(error) => panic!("configured company must pass the gate, got {}", error.code),
        };
        assert!(request.company_id == company());
        assert!(!request.mutation);
    }

    #[test]
    fn read_only_user_without_pos_sell_fails_sell_gates() {
        let read_only = granted(&["pos.read"]);
        let access = PosService::<FixedClock>::access();
        match &access.permission {
            WorkPermissionRequirement::Exact(permission) => {
                assert_eq!(permission.as_str(), "pos.sell")
            }
            other => panic!("sell access must require exact pos.sell, got {other:?}"),
        }
        assert!(!access.permission.is_satisfied_by(&read_only));
        assert!(!access
            .permission
            .is_satisfied_by(&granted(&["pos.read", "finance.read"])));
        assert!(!access.permission.is_satisfied_by(&granted(&[])));
        assert!(access.permission.is_satisfied_by(&granted(&["pos.sell"])));
        assert_eq!(access.module.as_deref(), Some("pos"));
        assert_eq!(access.destination, "pos");
        assert!(access.api);
        let sell = WorkPermissionRequirement::Exact(command_permission("shift.open").to_owned());
        assert!(!sell.is_satisfied_by(&read_only));
        assert!(sell.is_satisfied_by(&granted(&["pos.sell"])));
    }
}
