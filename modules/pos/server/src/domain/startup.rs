//! Native POS startup discovery views.
//!
//! Exact typed projections of the three retained TypeScript reads behind
//! `GET /api/v1/holdings/{holdingSlug}/pos/startup`
//! (`pos/startup/route.ts` runs them in parallel and returns
//! `{data:{prerequisites,mapping,workspace}}`):
//! `posStartupPrerequisites` (Finance owner,
//! `PosStartupPrerequisitesView`), `posPostingSetup` (Commerce owner,
//! `PosPostingSetupView`) and `posStartupWorkspace` (POS owner,
//! `PosStartupWorkspace`). Field names, casing, nullability and the
//! unavailable shapes match those views exactly; authority, purchase,
//! context-key derivation and the cross-owner SQL reads stay with the
//! composition-supplied backend behind `PosStartupHttpBackend`.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrerequisitesUnavailable {
    AuthorityRequired,
    PurchaseRequired,
    HistoryRequiresReview,
}

impl PrerequisitesUnavailable {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthorityRequired => "authority-required",
            Self::PurchaseRequired => "purchase-required",
            Self::HistoryRequiresReview => "history-requires-review",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MappingUnavailable {
    AuthorityRequired,
    PurchaseRequired,
    HistoryRequiresReview,
    SalesDefaultsRequired,
}

impl MappingUnavailable {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthorityRequired => "authority-required",
            Self::PurchaseRequired => "purchase-required",
            Self::HistoryRequiresReview => "history-requires-review",
            Self::SalesDefaultsRequired => "sales-defaults-required",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceUnavailable {
    AuthorityRequired,
    PurchaseRequired,
    PostingSetupRequired,
    UnsupportedExistingMapping,
}

impl WorkspaceUnavailable {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthorityRequired => "authority-required",
            Self::PurchaseRequired => "purchase-required",
            Self::PostingSetupRequired => "posting-setup-required",
            Self::UnsupportedExistingMapping => "unsupported-existing-mapping",
        }
    }
}

/// One active Finance chart choice (`CommercePostingSetupChart`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

/// One active Finance account choice (`CommercePostingSetupAccount`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

/// One Finance posting period (`finance_rd_posting_prereq_periods`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

/// One confirmed Company FX rate (`finance_rd_posting_prereq_fx_rates`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupRate {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

/// `PosStartupPrerequisitesView` (Finance owner read).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrerequisitesView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub context_key: Option<String>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub unsupported_existing_mapping: bool,
    pub charts: Vec<StartupChart>,
    pub accounts: Vec<StartupAccount>,
    pub periods: Vec<StartupPeriod>,
    pub rates: Vec<StartupRate>,
    pub unavailable_reason: Option<PrerequisitesUnavailable>,
}

impl PrerequisitesView {
    pub fn value(&self) -> serde_json::Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "configured": self.configured,
            "contextKey": self.context_key,
            "canCreateChart": self.can_create_chart,
            "canCreateAccount": self.can_create_account,
            "canCreatePeriod": self.can_create_period,
            "canConfirmRate": self.can_confirm_rate,
            "unsupportedExistingMapping": self.unsupported_existing_mapping,
            "charts": self.charts.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name, "baseCurrency": row.base_currency,
            })).collect::<Vec<_>>(),
            "accounts": self.accounts.iter().map(|row| serde_json::json!({
                "id": row.id, "chartId": row.chart_id, "code": row.code, "name": row.name,
                "category": row.category, "currency": row.currency, "controlKind": row.control_kind,
            })).collect::<Vec<_>>(),
            "periods": self.periods.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name, "startDate": row.start_date,
                "endDate": row.end_date, "state": row.state, "version": row.version,
            })).collect::<Vec<_>>(),
            "rates": self.rates.iter().map(|row| serde_json::json!({
                "id": row.id, "currency": row.currency, "effectiveDate": row.effective_date,
                "currencyPerUsd": row.currency_per_usd, "confirmedAt": row.confirmed_at,
            })).collect::<Vec<_>>(),
            "unavailableReason": self.unavailable_reason.map(|reason| reason.as_str()),
        })
    }

    /// The retained `unavailable(companyId, reason)` shape.
    pub fn unavailable(company_id: String, reason: PrerequisitesUnavailable) -> Self {
        Self {
            company_id,
            available: false,
            configured: None,
            context_key: None,
            can_create_chart: false,
            can_create_account: false,
            can_create_period: false,
            can_confirm_rate: false,
            unsupported_existing_mapping: false,
            charts: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            rates: Vec::new(),
            unavailable_reason: Some(reason),
        }
    }
}

/// The stored Commerce posting mapping (`CommercePostingSetupConfiguration`,
/// the `commerce_rd_posting_mapping_state` row).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostingConfiguration {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
}

impl PostingConfiguration {
    pub fn value(&self) -> serde_json::Value {
        serde_json::json!({
            "chartId": self.chart_id,
            "currency": self.currency,
            "receivableAccountId": self.receivable_account_id,
            "payableAccountId": self.payable_account_id,
            "revenueAccountId": self.revenue_account_id,
            "inventoryAccountId": self.inventory_account_id,
            "clearingAccountId": self.clearing_account_id,
            "cogsAccountId": self.cogs_account_id,
            "inputTaxAccountId": self.input_tax_account_id,
            "outputTaxAccountId": self.output_tax_account_id,
            "cashAccountId": self.cash_account_id,
        })
    }
}

/// Expected reviewed sales posting defaults (`{id, version}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpectedSalesDefaults {
    pub id: String,
    pub version: i64,
}

/// `PosPostingSetupView` (Commerce owner read).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostingSetupView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub version: Option<i64>,
    pub can_configure: bool,
    pub context_key: Option<String>,
    pub configuration: Option<PostingConfiguration>,
    pub charts: Vec<StartupChart>,
    pub accounts: Vec<StartupAccount>,
    pub expected_sales_defaults: Option<ExpectedSalesDefaults>,
    pub requires_approved_defaults: bool,
    pub unsupported_existing_mapping: bool,
    pub unavailable_reason: Option<MappingUnavailable>,
}

impl PostingSetupView {
    pub fn value(&self) -> serde_json::Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "configured": self.configured,
            "version": self.version,
            "canConfigure": self.can_configure,
            "contextKey": self.context_key,
            "configuration": self.configuration.as_ref().map(PostingConfiguration::value),
            "charts": self.charts.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name, "baseCurrency": row.base_currency,
            })).collect::<Vec<_>>(),
            "accounts": self.accounts.iter().map(|row| serde_json::json!({
                "id": row.id, "chartId": row.chart_id, "code": row.code, "name": row.name,
                "category": row.category, "currency": row.currency, "controlKind": row.control_kind,
            })).collect::<Vec<_>>(),
            "expectedSalesDefaults": self.expected_sales_defaults.as_ref().map(|row| {
                serde_json::json!({"id": row.id, "version": row.version})
            }),
            "requiresApprovedDefaults": self.requires_approved_defaults,
            "unsupportedExistingMapping": self.unsupported_existing_mapping,
            "unavailableReason": self.unavailable_reason.map(|reason| reason.as_str()),
        })
    }

    /// The retained `unavailable(companyId, reason)` shape.
    pub fn unavailable(company_id: String, reason: MappingUnavailable) -> Self {
        Self {
            company_id,
            available: false,
            configured: None,
            version: None,
            can_configure: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            requires_approved_defaults: false,
            unsupported_existing_mapping: false,
            unavailable_reason: Some(reason),
        }
    }
}

/// One POS bank account choice offered for bootstrap.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupBankAccount {
    pub id: String,
    pub code: String,
    pub name: String,
}

/// One Company branch choice (`financeStarterOrganizationNodes` branch rows).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupBranch {
    pub id: String,
    pub name: String,
}

/// One Commerce warehouse choice (`commerce_rd_pos_startup_warehouses`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupWarehouse {
    pub id: String,
    pub branch_id: String,
    pub code: String,
    pub name: String,
    pub status: String,
    pub version: i64,
}

/// One Commerce product choice (`commerce_rd_pos_startup_products`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub item_type: String,
    pub tracking_mode: String,
    pub unit: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub status: String,
    pub version: i64,
}

/// One POS register (`pos_core_startup_registers`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupRegister {
    pub id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub name: String,
    pub mode: String,
    pub active: bool,
    pub version: i64,
}

/// `PosStartupWorkspace` (POS owner read).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupWorkspaceView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub document_currency: Option<String>,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub can_prepare_initial_stock: bool,
    pub can_bootstrap: bool,
    pub can_configure_catalogue: bool,
    pub can_approve_accounting: bool,
    pub configured: Option<bool>,
    pub settings_version: Option<i64>,
    pub accounting_prepared: bool,
    pub accounting_approved: bool,
    pub bank_accounts: Vec<StartupBankAccount>,
    pub branches: Vec<StartupBranch>,
    pub warehouses: Vec<StartupWarehouse>,
    pub products: Vec<StartupProduct>,
    pub registers: Vec<StartupRegister>,
    pub unavailable_reason: Option<WorkspaceUnavailable>,
}

impl StartupWorkspaceView {
    pub fn value(&self) -> serde_json::Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "contextKey": self.context_key,
            "documentCurrency": self.document_currency,
            "canCreateWarehouse": self.can_create_warehouse,
            "canCreateProduct": self.can_create_product,
            "canPrepareInitialStock": self.can_prepare_initial_stock,
            "canBootstrap": self.can_bootstrap,
            "canConfigureCatalogue": self.can_configure_catalogue,
            "canApproveAccounting": self.can_approve_accounting,
            "configured": self.configured,
            "settingsVersion": self.settings_version,
            "accountingPrepared": self.accounting_prepared,
            "accountingApproved": self.accounting_approved,
            "bankAccounts": self.bank_accounts.iter().map(|row| serde_json::json!({
                "id": row.id, "code": row.code, "name": row.name,
            })).collect::<Vec<_>>(),
            "branches": self.branches.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name,
            })).collect::<Vec<_>>(),
            "warehouses": self.warehouses.iter().map(|row| serde_json::json!({
                "id": row.id, "branchId": row.branch_id, "code": row.code, "name": row.name,
                "status": row.status, "version": row.version,
            })).collect::<Vec<_>>(),
            "products": self.products.iter().map(|row| serde_json::json!({
                "id": row.id, "sku": row.sku, "name": row.name, "itemType": row.item_type,
                "trackingMode": row.tracking_mode, "unit": row.unit,
                "priceMinor": row.price_minor, "taxBps": row.tax_bps,
                "status": row.status, "version": row.version,
            })).collect::<Vec<_>>(),
            "registers": self.registers.iter().map(|row| serde_json::json!({
                "id": row.id, "branchId": row.branch_id, "warehouseId": row.warehouse_id,
                "name": row.name, "mode": row.mode, "active": row.active, "version": row.version,
            })).collect::<Vec<_>>(),
            "unavailableReason": self.unavailable_reason.map(|reason| reason.as_str()),
        })
    }

    /// The retained `empty(companyId, unavailableReason)` shape.
    pub fn unavailable(company_id: String, reason: WorkspaceUnavailable) -> Self {
        Self {
            company_id,
            available: false,
            context_key: None,
            document_currency: None,
            can_create_warehouse: false,
            can_create_product: false,
            can_prepare_initial_stock: false,
            can_bootstrap: false,
            can_configure_catalogue: false,
            can_approve_accounting: false,
            configured: None,
            settings_version: None,
            accounting_prepared: false,
            accounting_approved: false,
            bank_accounts: Vec::new(),
            branches: Vec::new(),
            warehouses: Vec::new(),
            products: Vec::new(),
            registers: Vec::new(),
            unavailable_reason: Some(reason),
        }
    }
}

/// Exact `GET .../pos/startup` envelope: `{data:{prerequisites,mapping,workspace}}`.
pub fn startup_value(
    prerequisites: &PrerequisitesView,
    mapping: &PostingSetupView,
    workspace: &StartupWorkspaceView,
) -> serde_json::Value {
    serde_json::json!({
        "data": {
            "prerequisites": prerequisites.value(),
            "mapping": mapping.value(),
            "workspace": workspace.value(),
        }
    })
}

fn valid_context_key(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|key| {
        key.chars().count() == 64
            && key
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn valid_currency(value: &str) -> bool {
    value.chars().count() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn valid_charts(charts: &[StartupChart]) -> bool {
    charts.iter().all(|row| !row.id.is_empty())
}

fn valid_accounts(accounts: &[StartupAccount]) -> bool {
    accounts
        .iter()
        .all(|row| !row.id.is_empty() && !row.chart_id.is_empty())
}

/// Retained-shape guard for one backend prerequisites view: the view belongs
/// to the dispatched Company and keeps the available/unavailable invariants
/// the TypeScript read guarantees.
pub(crate) fn valid_prerequisites(view: &PrerequisitesView, company: &str) -> bool {
    if view.company_id != company || !valid_context_key(&view.context_key) {
        return false;
    }
    if !valid_charts(&view.charts) || !valid_accounts(&view.accounts) {
        return false;
    }
    if view.periods.iter().any(|row| row.id.is_empty())
        || view.rates.iter().any(|row| row.id.is_empty())
    {
        return false;
    }
    if view.available {
        view.configured.is_some()
            && view.context_key.is_some()
            && matches!(
                view.unavailable_reason,
                None | Some(PrerequisitesUnavailable::HistoryRequiresReview)
            )
            && (view.unavailable_reason.is_none() || view.configured == Some(false))
    } else {
        view.configured.is_none()
            && view.context_key.is_none()
            && !view.can_create_chart
            && !view.can_create_account
            && !view.can_create_period
            && !view.can_confirm_rate
            && !view.unsupported_existing_mapping
            && view.charts.is_empty()
            && view.accounts.is_empty()
            && view.periods.is_empty()
            && view.rates.is_empty()
            && view.unavailable_reason.is_some()
    }
}

/// Retained-shape guard for one backend mapping view.
pub(crate) fn valid_mapping(view: &PostingSetupView, company: &str) -> bool {
    if view.company_id != company || !valid_context_key(&view.context_key) {
        return false;
    }
    if !valid_charts(&view.charts) || !valid_accounts(&view.accounts) {
        return false;
    }
    if let Some(configuration) = &view.configuration
        && (!valid_currency(&configuration.currency)
            || [
                &configuration.chart_id,
                &configuration.receivable_account_id,
                &configuration.payable_account_id,
                &configuration.revenue_account_id,
                &configuration.inventory_account_id,
                &configuration.clearing_account_id,
                &configuration.cogs_account_id,
                &configuration.input_tax_account_id,
                &configuration.output_tax_account_id,
                &configuration.cash_account_id,
            ]
            .iter()
            .any(|id| id.is_empty()))
    {
        return false;
    }
    if let Some(expected) = &view.expected_sales_defaults
        && (expected.id.is_empty() || expected.version < 1)
    {
        return false;
    }
    if view.available {
        let version_matches = match view.configured {
            Some(true) => view.version == Some(1) && view.configuration.is_some(),
            Some(false) => view.version == Some(0) && view.configuration.is_none(),
            None => false,
        };
        version_matches
            && view.context_key.is_some()
            && matches!(
                view.unavailable_reason,
                None | Some(MappingUnavailable::HistoryRequiresReview)
                    | Some(MappingUnavailable::SalesDefaultsRequired)
            )
            && (view.configured != Some(true) || view.unavailable_reason.is_none())
    } else {
        view.configured.is_none()
            && view.version.is_none()
            && !view.can_configure
            && view.context_key.is_none()
            && view.configuration.is_none()
            && view.charts.is_empty()
            && view.accounts.is_empty()
            && view.expected_sales_defaults.is_none()
            && !view.requires_approved_defaults
            && !view.unsupported_existing_mapping
            && view.unavailable_reason.is_some()
    }
}

/// Retained-shape guard for one backend workspace view.
pub(crate) fn valid_workspace(view: &StartupWorkspaceView, company: &str) -> bool {
    if view.company_id != company || !valid_context_key(&view.context_key) {
        return false;
    }
    if view
        .document_currency
        .as_ref()
        .is_some_and(|currency| !valid_currency(currency))
    {
        return false;
    }
    if view.bank_accounts.iter().any(|row| row.id.is_empty())
        || view.branches.iter().any(|row| row.id.is_empty())
        || view.warehouses.iter().any(|row| row.id.is_empty())
        || view.products.iter().any(|row| row.id.is_empty())
        || view.registers.iter().any(|row| row.id.is_empty())
    {
        return false;
    }
    if view.available {
        let settings_matches = match view.configured {
            Some(true) => view.settings_version.is_some(),
            Some(false) => view.settings_version.is_none(),
            None => false,
        };
        settings_matches
            && view.context_key.is_some()
            && matches!(
                view.unavailable_reason,
                None | Some(WorkspaceUnavailable::PostingSetupRequired)
                    | Some(WorkspaceUnavailable::UnsupportedExistingMapping)
            )
    } else {
        view.context_key.is_none()
            && view.document_currency.is_none()
            && !view.can_create_warehouse
            && !view.can_create_product
            && !view.can_prepare_initial_stock
            && !view.can_bootstrap
            && !view.can_configure_catalogue
            && !view.can_approve_accounting
            && view.configured.is_none()
            && view.settings_version.is_none()
            && !view.accounting_prepared
            && !view.accounting_approved
            && view.bank_accounts.is_empty()
            && view.branches.is_empty()
            && view.warehouses.is_empty()
            && view.products.is_empty()
            && view.registers.is_empty()
            && view.unavailable_reason.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn prerequisites_available() -> PrerequisitesView {
        PrerequisitesView {
            company_id: "company".to_owned(),
            available: true,
            configured: Some(false),
            context_key: Some(KEY.to_owned()),
            can_create_chart: true,
            can_create_account: true,
            can_create_period: true,
            can_confirm_rate: false,
            unsupported_existing_mapping: false,
            charts: vec![StartupChart {
                id: "chart-1".to_owned(),
                name: "Main".to_owned(),
                base_currency: "THB".to_owned(),
            }],
            accounts: vec![StartupAccount {
                id: "acc-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                currency: "THB".to_owned(),
                control_kind: "bank".to_owned(),
            }],
            periods: vec![StartupPeriod {
                id: "per-1".to_owned(),
                name: "2027".to_owned(),
                start_date: "2027-01-01".to_owned(),
                end_date: "2027-12-31".to_owned(),
                state: "open".to_owned(),
                version: 2,
            }],
            rates: vec![StartupRate {
                id: "rate-1".to_owned(),
                currency: "THB".to_owned(),
                effective_date: "2027-01-01".to_owned(),
                currency_per_usd: "36.5".to_owned(),
                confirmed_at: 1767225600000,
            }],
            unavailable_reason: None,
        }
    }

    fn mapping_available() -> PostingSetupView {
        PostingSetupView {
            company_id: "company".to_owned(),
            available: true,
            configured: Some(true),
            version: Some(1),
            can_configure: false,
            context_key: Some(KEY.to_owned()),
            configuration: Some(PostingConfiguration {
                chart_id: "chart-1".to_owned(),
                currency: "THB".to_owned(),
                receivable_account_id: "acc-1".to_owned(),
                payable_account_id: "acc-2".to_owned(),
                revenue_account_id: "acc-3".to_owned(),
                inventory_account_id: "acc-4".to_owned(),
                clearing_account_id: "acc-5".to_owned(),
                cogs_account_id: "acc-6".to_owned(),
                input_tax_account_id: "acc-7".to_owned(),
                output_tax_account_id: "acc-8".to_owned(),
                cash_account_id: "acc-9".to_owned(),
            }),
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: Some(ExpectedSalesDefaults {
                id: "defaults".to_owned(),
                version: 3,
            }),
            requires_approved_defaults: false,
            unsupported_existing_mapping: false,
            unavailable_reason: None,
        }
    }

    fn workspace_available() -> StartupWorkspaceView {
        StartupWorkspaceView {
            company_id: "company".to_owned(),
            available: true,
            context_key: Some(KEY.to_owned()),
            document_currency: Some("THB".to_owned()),
            can_create_warehouse: true,
            can_create_product: true,
            can_prepare_initial_stock: false,
            can_bootstrap: false,
            can_configure_catalogue: false,
            can_approve_accounting: false,
            configured: Some(false),
            settings_version: None,
            accounting_prepared: false,
            accounting_approved: false,
            bank_accounts: vec![StartupBankAccount {
                id: "bank-1".to_owned(),
                code: "001".to_owned(),
                name: "Main bank".to_owned(),
            }],
            branches: vec![StartupBranch {
                id: "branch-1".to_owned(),
                name: "HQ".to_owned(),
            }],
            warehouses: vec![StartupWarehouse {
                id: "wh-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                code: "WH1".to_owned(),
                name: "Store".to_owned(),
                status: "active".to_owned(),
                version: 2,
            }],
            products: vec![StartupProduct {
                id: "prod-1".to_owned(),
                sku: "SKU-1".to_owned(),
                name: "Rice".to_owned(),
                item_type: "goods".to_owned(),
                tracking_mode: "stock".to_owned(),
                unit: "piece".to_owned(),
                price_minor: 1250,
                tax_bps: 700,
                status: "active".to_owned(),
                version: 4,
            }],
            registers: vec![StartupRegister {
                id: "reg-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                warehouse_id: "wh-1".to_owned(),
                name: "Front".to_owned(),
                mode: "restaurant".to_owned(),
                active: true,
                version: 2,
            }],
            unavailable_reason: None,
        }
    }

    #[test]
    fn unavailable_shapes_match_retained_ts() {
        let prerequisites = PrerequisitesView::unavailable(
            "company".into(),
            PrerequisitesUnavailable::PurchaseRequired,
        );
        assert_eq!(
            prerequisites.value(),
            serde_json::json!({
                "companyId": "company", "available": false, "configured": null,
                "contextKey": null, "canCreateChart": false, "canCreateAccount": false,
                "canCreatePeriod": false, "canConfirmRate": false,
                "unsupportedExistingMapping": false, "charts": [], "accounts": [],
                "periods": [], "rates": [], "unavailableReason": "purchase-required",
            })
        );
        let mapping =
            PostingSetupView::unavailable("company".into(), MappingUnavailable::AuthorityRequired);
        assert_eq!(
            mapping.value(),
            serde_json::json!({
                "companyId": "company", "available": false, "configured": null, "version": null,
                "canConfigure": false, "contextKey": null, "configuration": null,
                "charts": [], "accounts": [], "expectedSalesDefaults": null,
                "requiresApprovedDefaults": false, "unsupportedExistingMapping": false,
                "unavailableReason": "authority-required",
            })
        );
        let workspace = StartupWorkspaceView::unavailable(
            "company".into(),
            WorkspaceUnavailable::PostingSetupRequired,
        );
        assert_eq!(
            workspace.value(),
            serde_json::json!({
                "companyId": "company", "available": false, "contextKey": null,
                "documentCurrency": null, "canCreateWarehouse": false,
                "canCreateProduct": false, "canPrepareInitialStock": false,
                "canBootstrap": false, "canConfigureCatalogue": false,
                "canApproveAccounting": false, "configured": null, "settingsVersion": null,
                "accountingPrepared": false, "accountingApproved": false, "bankAccounts": [],
                "branches": [], "warehouses": [], "products": [], "registers": [],
                "unavailableReason": "posting-setup-required",
            })
        );
    }

    #[test]
    fn available_values_keep_retained_field_names() {
        let value = startup_value(
            &prerequisites_available(),
            &mapping_available(),
            &workspace_available(),
        );
        assert_eq!(value.as_object().unwrap().len(), 1);
        let data = &value["data"];
        assert_eq!(data.as_object().unwrap().len(), 3);
        assert_eq!(data["prerequisites"]["charts"][0]["baseCurrency"], "THB");
        assert_eq!(data["prerequisites"]["accounts"][0]["controlKind"], "bank");
        assert_eq!(data["prerequisites"]["periods"][0]["version"], 2);
        assert_eq!(data["prerequisites"]["rates"][0]["currencyPerUsd"], "36.5");
        assert_eq!(
            data["prerequisites"]["rates"][0]["confirmedAt"],
            1767225600000i64
        );
        assert_eq!(data["mapping"]["configuration"]["cashAccountId"], "acc-9");
        assert_eq!(data["mapping"]["version"], 1);
        assert_eq!(data["mapping"]["expectedSalesDefaults"]["version"], 3);
        assert_eq!(data["workspace"]["warehouses"][0]["branchId"], "branch-1");
        assert_eq!(data["workspace"]["products"][0]["priceMinor"], 1250);
        assert_eq!(data["workspace"]["products"][0]["taxBps"], 700);
        assert_eq!(data["workspace"]["registers"][0]["warehouseId"], "wh-1");
        assert_eq!(data["workspace"]["registers"][0]["active"], true);
    }

    #[test]
    fn validators_accept_available_and_unavailable_views() {
        assert!(valid_prerequisites(&prerequisites_available(), "company"));
        assert!(valid_mapping(&mapping_available(), "company"));
        assert!(valid_workspace(&workspace_available(), "company"));
        assert!(valid_prerequisites(
            &PrerequisitesView::unavailable(
                "company".into(),
                PrerequisitesUnavailable::AuthorityRequired
            ),
            "company"
        ));
        assert!(valid_mapping(
            &PostingSetupView::unavailable("company".into(), MappingUnavailable::PurchaseRequired),
            "company"
        ));
        assert!(valid_workspace(
            &StartupWorkspaceView::unavailable(
                "company".into(),
                WorkspaceUnavailable::AuthorityRequired
            ),
            "company"
        ));
    }

    #[test]
    fn validators_reject_company_context_and_shape_drift() {
        let mut wrong_company = prerequisites_available();
        wrong_company.company_id = "other".to_owned();
        assert!(!valid_prerequisites(&wrong_company, "company"));
        let mut bad_key = mapping_available();
        bad_key.context_key = Some("not-hex".to_owned());
        assert!(!valid_mapping(&bad_key, "company"));
        let mut bad_reason = workspace_available();
        bad_reason.unavailable_reason = Some(WorkspaceUnavailable::AuthorityRequired);
        assert!(!valid_workspace(&bad_reason, "company"));
        let mut bad_version = mapping_available();
        bad_version.version = Some(0);
        assert!(!valid_mapping(&bad_version, "company"));
        let mut bad_settings = workspace_available();
        bad_settings.configured = Some(true);
        assert!(!valid_workspace(&bad_settings, "company"));
        let mut bad_unavailable = PrerequisitesView::unavailable(
            "company".into(),
            PrerequisitesUnavailable::AuthorityRequired,
        );
        bad_unavailable.can_create_chart = true;
        assert!(!valid_prerequisites(&bad_unavailable, "company"));
    }
}
