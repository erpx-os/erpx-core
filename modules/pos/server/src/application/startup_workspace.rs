//! POS startup workspace assembler.
//!
//! Native successor of the retained TypeScript `posStartupWorkspace`
//! (`modules/pos/server/src/adapters/startup.ts`): role selection priority,
//! department gate, leases, queued-authority re-reads, production-module
//! gate, enforced purchases, master-choice/organization/settings/register
//! reads, conditional Finance master + bootstrap reads, compatibility and
//! `can*` derivations, and the startup context key. Every cross-owner or
//! transactional effect is a composition-supplied port in this module;
//! this owner only orders the gates, derives the view and hashes the raw
//! read rows. Composition binds the ports (the settings/registers port
//! fits the pool-backed `PgStartupFactsRead`; see `public/startup_workspace`).
use crate::domain::startup::{
    PostingConfiguration, StartupBankAccount, StartupBranch, StartupProduct, StartupRegister,
    StartupWarehouse, StartupWorkspaceView, WorkspaceUnavailable, valid_workspace,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use std::future::Future;

/// The three enforced capabilities, in retained evaluation order.
pub const CAPABILITIES: [&str; 3] = ["pos.sales", "inventory.stock-core", "finance.pos-posting"];

/// One selected startup role (`permission()` in the retained adapter).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupRole {
    InventoryPrepare,
    PosConfigure,
    AccountingApprove,
    AccountingPrepare,
}

impl StartupRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InventoryPrepare => "inventory.prepare",
            Self::PosConfigure => "pos.configure",
            Self::AccountingApprove => "pos.accounting.approve",
            Self::AccountingPrepare => "pos.accounting.prepare",
        }
    }
}

/// Current work context for the startup read. `permissions` are the already
/// resolved effective permissions (catalog availability/scope/role fallback
/// stays with the session port, as in the other POS slices); `authority` and
/// `iam` are carried whole because the retained authority image hashes them.
#[derive(Clone, Debug, Default)]
pub struct StartupWorkspaceActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<serde_json::Value>,
    pub iam: Option<serde_json::Value>,
    pub permissions: Vec<String>,
}

impl StartupWorkspaceActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Retained `permission(actor)` priority: inventory, then POS configure,
/// then accounting approve, then accounting prepare. First match wins.
pub fn permission(actor: &StartupWorkspaceActor) -> Option<StartupRole> {
    if actor.has("inventory.read") && actor.has("inventory.prepare") {
        Some(StartupRole::InventoryPrepare)
    } else if actor.has("pos.read") && actor.has("pos.configure") {
        Some(StartupRole::PosConfigure)
    } else if actor.has("finance.read") && actor.has("pos.accounting.approve") {
        Some(StartupRole::AccountingApprove)
    } else if actor.has("finance.read") && actor.has("pos.accounting.prepare") {
        Some(StartupRole::AccountingPrepare)
    } else {
        None
    }
}

/// TS `actor.authority` rendered in TS insertion order
/// `{sessionId,revision,assignmentVersion}` (`native-account-context.ts`).
/// `serde_json::Map` sorts keys alphabetically without `preserve_order`,
/// so the object is rendered field by field, never via `to_string`
/// (finance `json_authority` precedent). Non-object values render verbatim.
fn authority_json(value: &Option<serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::Object(fields)) => {
            let session = match fields.get("sessionId") {
                Some(serde_json::Value::String(session)) => json_string(session),
                _ => "null".to_owned(),
            };
            let number = |key: &str| match fields.get(key) {
                Some(serde_json::Value::Number(number)) => number.to_string(),
                _ => "null".to_owned(),
            };
            format!(
                "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
                session,
                number("revision"),
                number("assignmentVersion")
            )
        }
        Some(other) => other.to_string(),
        None => "null".to_owned(),
    }
}

/// TS `actor.iam` rendered in `createIamAuthority` insertion order
/// (`authority.ts:35`) with `queuedAssignmentVersion` appended last
/// (`queued-command-authority.ts:33`): `personUserIds, emergencyUntil,
/// roleRevision, identityVersion, permissions, hrAppointmentVersion?,
/// grantablePermissions, principalId, personId, freshUntil,
/// queuedAssignmentVersion?`. Mandatory fields render explicit `null`
/// when absent; the two optional-tail fields are omitted when absent
/// (TS `undefined`-drop, matching `CommandIamProjection`). Non-object
/// values render verbatim.
fn iam_json(value: &Option<serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::Object(fields)) => {
            let field = |key: &str| {
                fields
                    .get(key)
                    .cloned()
                    .unwrap_or(serde_json::Value::Null)
                    .to_string()
            };
            let mut parts = vec![
                format!("\"personUserIds\":{}", field("personUserIds")),
                format!("\"emergencyUntil\":{}", field("emergencyUntil")),
                format!("\"roleRevision\":{}", field("roleRevision")),
                format!("\"identityVersion\":{}", field("identityVersion")),
                format!("\"permissions\":{}", field("permissions")),
            ];
            if let Some(hr) = fields.get("hrAppointmentVersion") {
                parts.push(format!("\"hrAppointmentVersion\":{hr}"));
            }
            parts.push(format!(
                "\"grantablePermissions\":{}",
                field("grantablePermissions")
            ));
            parts.push(format!("\"principalId\":{}", field("principalId")));
            parts.push(format!("\"personId\":{}", field("personId")));
            parts.push(format!("\"freshUntil\":{}", field("freshUntil")));
            if let Some(queued) = fields.get("queuedAssignmentVersion") {
                parts.push(format!("\"queuedAssignmentVersion\":{queued}"));
            }
            format!("{{{}}}", parts.join(","))
        }
        Some(other) => other.to_string(),
        None => "null".to_owned(),
    }
}

/// Retained 8-element authority image (no `holdingId`): compact JSON of
/// `[companyId, branchId, departmentId, userId, assignmentId, role,
/// authority ?? null, iam ?? null]`. Nested `authority`/`iam` objects are
/// hand-rendered in TS insertion order, so the bytes match the retained
/// `JSON.stringify` in any `serde_json` build.
pub fn authority_image(actor: &StartupWorkspaceActor) -> String {
    format!(
        "[{},{},{},{},{},{},{},{}]",
        json_string(&actor.company_id),
        option_string(actor.branch_id.as_deref()),
        option_string(actor.department_id.as_deref()),
        json_string(&actor.user_id),
        json_string(&actor.assignment_id),
        json_string(&actor.role),
        authority_json(&actor.authority),
        iam_json(&actor.iam),
    )
}

/// Retained `samePerson(actor, userId)`: the actor's own user id, or any id
/// in `iam.personUserIds`.
pub fn same_person(actor: &StartupWorkspaceActor, user_id: Option<&str>) -> bool {
    let Some(user_id) = user_id else {
        return false;
    };
    if actor.user_id == user_id {
        return true;
    }
    actor
        .iam
        .as_ref()
        .and_then(|iam| iam.get("personUserIds"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(user_id)))
}

/// Raw Commerce warehouse row (`commerce_rd_pos_startup_warehouses`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawWarehouse {
    pub id: String,
    pub branch_id: String,
    pub code: String,
    pub name: String,
    pub status: String,
    pub version: i64,
}

/// Raw Commerce product row (`commerce_rd_pos_startup_products`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawProduct {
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

/// Raw master choices. `mapping` is the `commerce_rd_posting_mapping_state`
/// row in its camelCase field set (see [`PostingConfiguration`]).
#[derive(Clone, Debug, PartialEq)]
pub struct MasterChoices {
    pub warehouses: Vec<RawWarehouse>,
    pub products: Vec<RawProduct>,
    pub mapping: Option<PostingConfiguration>,
}

/// Raw Organization node row (`finance_starter_organization_nodes`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawOrgNode {
    pub id: String,
    pub kind: String,
    pub display_name: String,
}

/// POS settings prepared state (`pos_core_keyed_settings_prepared_state`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceSettings {
    pub version: i64,
    pub accounting_prepared_by: Option<String>,
    pub accounting_approved_by: Option<String>,
}

/// POS-owned startup facts: settings prepared state plus registers.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFacts {
    pub settings: Option<WorkspaceSettings>,
    pub registers: Vec<StartupRegister>,
}

/// One enforced purchase verdict (`readPurchasedAccesses`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PurchasedAccess {
    pub history: bool,
    pub new_work: bool,
    pub revision: String,
}

/// Enforced purchase verdicts for [`CAPABILITIES`], in capability order.
#[derive(Clone, Debug, PartialEq)]
pub struct PurchasedAccesses {
    pub pos_sales: PurchasedAccess,
    pub inventory_stock_core: PurchasedAccess,
    pub finance_pos_posting: PurchasedAccess,
}

impl PurchasedAccesses {
    fn all(&self) -> [&PurchasedAccess; 3] {
        [
            &self.pos_sales,
            &self.inventory_stock_core,
            &self.finance_pos_posting,
        ]
    }

    pub fn all_history(&self) -> bool {
        self.all().iter().all(|access| access.history)
    }

    pub fn all_new_work(&self) -> bool {
        self.all().iter().all(|access| access.new_work)
    }

    pub fn revisions(&self) -> [&str; 3] {
        [
            self.pos_sales.revision.as_str(),
            self.inventory_stock_core.revision.as_str(),
            self.finance_pos_posting.revision.as_str(),
        ]
    }
}

/// Effective Finance settings row joined to its chart (fields the retained
/// read compares). Absent when no joined settings row exists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectiveFinance {
    pub chart_id: String,
    pub currency: String,
    pub base_currency: String,
}

/// `posStartupMasterFinanceSource` result: effective row plus source image.
#[derive(Clone, Debug, PartialEq)]
pub struct FinanceMasterSource {
    pub effective: Option<EffectiveFinance>,
    pub image: String,
}

/// `posStartupBootstrapFinanceReferences` result.
#[derive(Clone, Debug, PartialEq)]
pub struct BootstrapRefs {
    pub ready: bool,
    pub bank_accounts: Vec<StartupBankAccount>,
    pub image: String,
}

pub type StartupWorkspaceFuture<'a, T, E> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Composition-supplied transactional effects and owner reads. Every method
/// runs on the caller's retained Holding unit in the retained order:
/// leases, queued authority, production modules, enforced purchases, reads,
/// then the queued/module/purchase drift rechecks.
pub trait StartupWorkspacePorts: Send {
    type Error: From<BusinessError> + Send;

    /// Startup read leases (purchase, master-choice, POS-source and Finance
    /// SHARE locks, queued-command authority and scheduled-feature sources).
    fn leases<'a>(&'a mut self, company: &'a str) -> StartupWorkspaceFuture<'a, (), Self::Error>;

    /// Re-resolve the queued command authority for `needed`.
    fn require_queued_authority<'a>(
        &'a mut self,
        actor: &'a StartupWorkspaceActor,
        needed: StartupRole,
    ) -> StartupWorkspaceFuture<'a, StartupWorkspaceActor, Self::Error>;

    /// Assert production modules `pos`, `inventory` and `finance` enabled.
    fn assert_production_modules<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<'a, (), Self::Error>;

    /// Enforced purchase verdicts for [`CAPABILITIES`].
    fn read_purchases<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<'a, PurchasedAccesses, Self::Error>;

    /// Enforced purchase `history` drift recheck; throws on drift.
    fn check_purchases<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<'a, (), Self::Error>;

    /// Master choices: warehouses/products (`commerce_rd_pos_startup_*`,
    /// branch binds the incoming actor branch) and the posting mapping.
    fn master_choices<'a>(
        &'a mut self,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> StartupWorkspaceFuture<'a, MasterChoices, Self::Error>;

    /// Organization nodes (`finance_starter_organization_nodes`).
    fn organization_nodes<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<'a, Vec<RawOrgNode>, Self::Error>;

    /// Settings prepared state + registers (fits `PgStartupFactsRead`).
    fn startup_facts<'a>(
        &'a mut self,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> StartupWorkspaceFuture<'a, WorkspaceFacts, Self::Error>;

    /// Conditional Finance master source (mapping present only).
    fn finance_master_source<'a>(
        &'a mut self,
        company: &'a str,
        chart_id: &'a str,
        currency: &'a str,
    ) -> StartupWorkspaceFuture<'a, FinanceMasterSource, Self::Error>;

    /// Conditional bootstrap Finance references (mapping present only).
    fn bootstrap_refs<'a>(
        &'a mut self,
        company: &'a str,
        mapping: &'a PostingConfiguration,
    ) -> StartupWorkspaceFuture<'a, BootstrapRefs, Self::Error>;
}

fn queued_changed(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", message)
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_SOURCE_INVALID",
        "The POS startup views could not be read back.",
    )
}

/// JavaScript truthiness for an optional string (`!!value`): only a present,
/// non-empty string counts. The retained derivations use it for the
/// accounting preparer/approver ids.
fn truthy(value: Option<&str>) -> bool {
    value.is_some_and(|text| !text.is_empty())
}

/// Assemble the POS startup workspace (`posStartupWorkspace`). Department
/// scope or no selected role returns the `authority-required` empty shape
/// before any port call; a missing enforced purchase `history` returns the
/// `purchase-required` empty shape inside the unit. Queued-authority and
/// purchase drift throw, exactly as the retained adapter throws.
pub async fn pos_startup_workspace<P: StartupWorkspacePorts>(
    actor: &StartupWorkspaceActor,
    ports: &mut P,
) -> Result<StartupWorkspaceView, P::Error> {
    let company = actor.company_id.as_str();
    let needed = permission(actor);
    if actor.department_id.is_some() || needed.is_none() {
        return Ok(StartupWorkspaceView::unavailable(
            actor.company_id.clone(),
            WorkspaceUnavailable::AuthorityRequired,
        ));
    }
    let needed = needed.expect("selected above");
    ports.leases(company).await?;
    let current = ports.require_queued_authority(actor, needed).await?;
    if permission(&current) != Some(needed) {
        return Err(queued_changed("Choose a current POS startup role.").into());
    }
    ports.assert_production_modules(company).await?;
    let access = ports.read_purchases(company).await?;
    if !access.all_history() {
        return Ok(StartupWorkspaceView::unavailable(
            actor.company_id.clone(),
            WorkspaceUnavailable::PurchaseRequired,
        ));
    }
    let choices = ports
        .master_choices(company, actor.branch_id.as_deref())
        .await?;
    let nodes = ports.organization_nodes(company).await?;
    let facts = ports
        .startup_facts(company, actor.branch_id.as_deref())
        .await?;
    let settings = &facts.settings;
    let (finance, bootstrap) = match &choices.mapping {
        Some(mapping) => {
            let finance = ports
                .finance_master_source(company, &mapping.chart_id, &mapping.currency)
                .await?;
            let bootstrap = ports.bootstrap_refs(company, mapping).await?;
            (Some(finance), Some(bootstrap))
        }
        None => (None, None),
    };
    let master_compatible = match (&choices.mapping, &finance) {
        (Some(mapping), Some(source)) => source.effective.as_ref().is_some_and(|effective| {
            effective.chart_id == mapping.chart_id
                && effective.currency == mapping.currency
                && effective.base_currency == mapping.currency
        }),
        _ => false,
    };
    let compatible = master_compatible && bootstrap.as_ref().is_some_and(|refs| refs.ready);
    let active = access.all_new_work();
    let stock = current.has("inventory.read") && current.has("inventory.prepare");
    let pos = current.has("pos.read") && current.has("pos.configure");
    let final_actor = ports.require_queued_authority(actor, needed).await?;
    if authority_image(&current) != authority_image(&final_actor) {
        return Err(queued_changed("The selected POS startup assignment changed.").into());
    }
    ports.assert_production_modules(company).await?;
    ports.check_purchases(company).await?;
    let prepared_by = settings
        .as_ref()
        .and_then(|row| row.accounting_prepared_by.as_deref());
    let approved_by = settings
        .as_ref()
        .and_then(|row| row.accounting_approved_by.as_deref());
    let view = StartupWorkspaceView {
        company_id: actor.company_id.clone(),
        available: true,
        context_key: Some(context_key(&WorkspaceContext {
            current: &current,
            choices: &choices,
            nodes: &nodes,
            settings: settings.as_ref(),
            registers: &facts.registers,
            finance: finance.as_ref(),
            bootstrap: bootstrap.as_ref(),
            access: &access,
        })),
        document_currency: choices.mapping.as_ref().map(|row| row.currency.clone()),
        can_create_warehouse: active && stock && master_compatible,
        can_create_product: active && stock && master_compatible,
        can_prepare_initial_stock: active && needed == StartupRole::InventoryPrepare,
        can_bootstrap: active
            && compatible
            && choices.warehouses.iter().any(|row| row.status == "active")
            && settings.is_none()
            && actor.branch_id.is_none()
            && pos
            && current.has("pos.accounting.prepare")
            && current.has("finance.write"),
        can_configure_catalogue: active && pos && settings.is_some(),
        can_approve_accounting: active
            && actor.branch_id.is_none()
            && truthy(prepared_by)
            && !truthy(approved_by)
            && !same_person(&current, prepared_by)
            && current.has("pos.accounting.approve"),
        configured: Some(settings.is_some()),
        settings_version: settings.as_ref().map(|row| row.version),
        accounting_prepared: truthy(prepared_by),
        accounting_approved: truthy(approved_by),
        bank_accounts: if actor.branch_id.is_none()
            && pos
            && current.has("pos.accounting.prepare")
            && current.has("finance.read")
            && current.has("finance.write")
        {
            bootstrap
                .as_ref()
                .map_or_else(Vec::new, |refs| refs.bank_accounts.clone())
        } else {
            Vec::new()
        },
        branches: if stock {
            nodes
                .iter()
                .filter(|row| {
                    row.kind == "branch"
                        && actor
                            .branch_id
                            .as_deref()
                            .is_none_or(|branch| row.id == branch)
                })
                .map(|row| StartupBranch {
                    id: row.id.clone(),
                    name: row.display_name.clone(),
                })
                .collect()
        } else {
            Vec::new()
        },
        warehouses: choices
            .warehouses
            .iter()
            .map(|row| StartupWarehouse {
                id: row.id.clone(),
                branch_id: row.branch_id.clone(),
                code: row.code.clone(),
                name: row.name.clone(),
                status: row.status.clone(),
                version: row.version,
            })
            .collect(),
        products: choices
            .products
            .iter()
            .map(|row| StartupProduct {
                id: row.id.clone(),
                sku: row.sku.clone(),
                name: row.name.clone(),
                item_type: row.item_type.clone(),
                tracking_mode: row.tracking_mode.clone(),
                unit: row.unit.clone(),
                price_minor: row.price_minor,
                tax_bps: row.tax_bps,
                status: row.status.clone(),
                version: row.version,
            })
            .collect(),
        registers: facts.registers.clone(),
        unavailable_reason: if choices.mapping.is_none() {
            Some(WorkspaceUnavailable::PostingSetupRequired)
        } else if !compatible {
            Some(WorkspaceUnavailable::UnsupportedExistingMapping)
        } else {
            None
        },
    };
    if !valid_workspace(&view, company) {
        return Err(source_invalid().into());
    }
    Ok(view)
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).expect("a Rust string always serializes as JSON")
}

fn option_string(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_owned(), json_string)
}

fn warehouse_json(row: &RawWarehouse) -> String {
    format!(
        "{{\"id\":{},\"branch_id\":{},\"code\":{},\"name\":{},\"status\":{},\"version\":{}}}",
        json_string(&row.id),
        json_string(&row.branch_id),
        json_string(&row.code),
        json_string(&row.name),
        json_string(&row.status),
        row.version,
    )
}

fn product_json(row: &RawProduct) -> String {
    format!(
        "{{\"id\":{},\"sku\":{},\"name\":{},\"item_type\":{},\"tracking_mode\":{},\"unit\":{},\"price_minor\":{},\"tax_bps\":{},\"status\":{},\"version\":{}}}",
        json_string(&row.id),
        json_string(&row.sku),
        json_string(&row.name),
        json_string(&row.item_type),
        json_string(&row.tracking_mode),
        json_string(&row.unit),
        row.price_minor,
        row.tax_bps,
        json_string(&row.status),
        row.version,
    )
}

/// Mapping row in retained `columns` order with camelCase keys.
fn mapping_json(row: &PostingConfiguration) -> String {
    format!(
        "{{\"chartId\":{},\"currency\":{},\"receivableAccountId\":{},\"payableAccountId\":{},\"revenueAccountId\":{},\"inventoryAccountId\":{},\"clearingAccountId\":{},\"cogsAccountId\":{},\"inputTaxAccountId\":{},\"outputTaxAccountId\":{},\"cashAccountId\":{}}}",
        json_string(&row.chart_id),
        json_string(&row.currency),
        json_string(&row.receivable_account_id),
        json_string(&row.payable_account_id),
        json_string(&row.revenue_account_id),
        json_string(&row.inventory_account_id),
        json_string(&row.clearing_account_id),
        json_string(&row.cogs_account_id),
        json_string(&row.input_tax_account_id),
        json_string(&row.output_tax_account_id),
        json_string(&row.cash_account_id),
    )
}

fn node_json(row: &RawOrgNode) -> String {
    format!(
        "{{\"id\":{},\"kind\":{},\"display_name\":{}}}",
        json_string(&row.id),
        json_string(&row.kind),
        json_string(&row.display_name),
    )
}

fn settings_json(row: &WorkspaceSettings) -> String {
    format!(
        "{{\"version\":{},\"accounting_prepared_by\":{},\"accounting_approved_by\":{}}}",
        row.version,
        option_string(row.accounting_prepared_by.as_deref()),
        option_string(row.accounting_approved_by.as_deref()),
    )
}

fn register_json(row: &StartupRegister) -> String {
    format!(
        "{{\"id\":{},\"branch_id\":{},\"warehouse_id\":{},\"name\":{},\"mode\":{},\"active\":{},\"version\":{}}}",
        json_string(&row.id),
        json_string(&row.branch_id),
        json_string(&row.warehouse_id),
        json_string(&row.name),
        json_string(&row.mode),
        row.active,
        row.version,
    )
}

fn joined(rows: impl Iterator<Item = String>) -> String {
    rows.collect::<Vec<_>>().join(",")
}

/// The retained context-key preimage:
/// `[authorityImage, choices, nodes, settings, registers, financeImage,
/// bootstrapImage, ...capabilityRevisions]`, compact JSON in TS order.
///
/// Byte-fidelity choice: every POS-owned raw row is written by hand in the
/// retained SQL column order (snake_case), the mapping in retained `columns`
/// order (camelCase), and scalars via `serde_json` string escaping, so the
/// bytes match `JSON.stringify` element-for-element. Nested
/// `authority`/`iam` objects inside the authority image are likewise
/// hand-rendered in TS insertion order (`authority_json`/`iam_json`), so
/// keys match the retained implementation in any `serde_json` build.
pub(crate) struct WorkspaceContext<'a> {
    current: &'a StartupWorkspaceActor,
    choices: &'a MasterChoices,
    nodes: &'a [RawOrgNode],
    settings: Option<&'a WorkspaceSettings>,
    registers: &'a [StartupRegister],
    finance: Option<&'a FinanceMasterSource>,
    bootstrap: Option<&'a BootstrapRefs>,
    access: &'a PurchasedAccesses,
}

pub(crate) fn context_preimage(ctx: &WorkspaceContext<'_>) -> String {
    let WorkspaceContext {
        current,
        choices,
        nodes,
        settings,
        registers,
        finance,
        bootstrap,
        access,
    } = *ctx;
    let choices_json = format!(
        "{{\"warehouses\":[{}],\"products\":[{}],\"mapping\":{}}}",
        joined(choices.warehouses.iter().map(warehouse_json)),
        joined(choices.products.iter().map(product_json)),
        choices
            .mapping
            .as_ref()
            .map_or_else(|| "null".to_owned(), mapping_json),
    );
    let revisions = access.revisions();
    format!(
        "[{},{},[{}],{},[{}],{},{},{},{},{}]",
        json_string(&authority_image(current)),
        choices_json,
        joined(nodes.iter().map(node_json)),
        settings.map_or_else(|| "null".to_owned(), settings_json),
        joined(registers.iter().map(register_json)),
        option_string(finance.map(|source| source.image.as_str())),
        option_string(bootstrap.map(|refs| refs.image.as_str())),
        json_string(revisions[0]),
        json_string(revisions[1]),
        json_string(revisions[2]),
    )
}

fn context_key(ctx: &WorkspaceContext<'_>) -> String {
    let digest = Sha256::digest(context_preimage(ctx).as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    fn actor(permissions: &[&str]) -> StartupWorkspaceActor {
        StartupWorkspaceActor {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            user_id: "user-1".into(),
            assignment_id: "asg-1".into(),
            role: "manager".into(),
            authority: None,
            iam: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn grants() -> PurchasedAccesses {
        let access = |revision: &str| PurchasedAccess {
            history: true,
            new_work: true,
            revision: revision.to_owned(),
        };
        PurchasedAccesses {
            pos_sales: access("r1"),
            inventory_stock_core: access("r2"),
            finance_pos_posting: access("r3"),
        }
    }

    fn mapping() -> PostingConfiguration {
        PostingConfiguration {
            chart_id: "chart-1".into(),
            currency: "THB".into(),
            receivable_account_id: "acc-receivable".into(),
            payable_account_id: "acc-payable".into(),
            revenue_account_id: "acc-revenue".into(),
            inventory_account_id: "acc-inventory".into(),
            clearing_account_id: "acc-clearing".into(),
            cogs_account_id: "acc-cogs".into(),
            input_tax_account_id: "acc-input-tax".into(),
            output_tax_account_id: "acc-output-tax".into(),
            cash_account_id: "acc-cash".into(),
        }
    }

    fn warehouse(status: &str) -> RawWarehouse {
        RawWarehouse {
            id: "wh-1".into(),
            branch_id: "branch-1".into(),
            code: "WH1".into(),
            name: "Store".into(),
            status: status.into(),
            version: 2,
        }
    }

    fn product() -> RawProduct {
        RawProduct {
            id: "prod-1".into(),
            sku: "SKU-1".into(),
            name: "Rice".into(),
            item_type: "goods".into(),
            tracking_mode: "stock".into(),
            unit: "piece".into(),
            price_minor: 1250,
            tax_bps: 700,
            status: "active".into(),
            version: 4,
        }
    }

    fn register() -> StartupRegister {
        StartupRegister {
            id: "reg-1".into(),
            branch_id: "branch-1".into(),
            warehouse_id: "wh-1".into(),
            name: "Front".into(),
            mode: "restaurant".into(),
            active: true,
            version: 2,
        }
    }

    fn finance() -> FinanceMasterSource {
        FinanceMasterSource {
            effective: Some(EffectiveFinance {
                chart_id: "chart-1".into(),
                currency: "THB".into(),
                base_currency: "THB".into(),
            }),
            image: "[{\"chart_id\":\"chart-1\"},null]".into(),
        }
    }

    fn bootstrap() -> BootstrapRefs {
        BootstrapRefs {
            ready: true,
            bank_accounts: vec![StartupBankAccount {
                id: "bank-1".into(),
                code: "001".into(),
                name: "Main bank".into(),
            }],
            image: "[\"chart-source\",[]]".into(),
        }
    }

    struct Fake {
        log: Vec<String>,
        queued: VecDeque<StartupWorkspaceActor>,
        access: PurchasedAccesses,
        choices: MasterChoices,
        nodes: Vec<RawOrgNode>,
        facts: WorkspaceFacts,
        finance: Option<FinanceMasterSource>,
        bootstrap: Option<BootstrapRefs>,
        check_error: Option<BusinessError>,
    }

    impl Fake {
        fn new(current: StartupWorkspaceActor) -> Self {
            Self {
                log: Vec::new(),
                queued: VecDeque::from([current.clone(), current]),
                access: grants(),
                choices: MasterChoices {
                    warehouses: vec![warehouse("active")],
                    products: vec![product()],
                    mapping: None,
                },
                nodes: vec![RawOrgNode {
                    id: "branch-1".into(),
                    kind: "branch".into(),
                    display_name: "HQ".into(),
                }],
                facts: WorkspaceFacts {
                    settings: None,
                    registers: vec![register()],
                },
                finance: Some(finance()),
                bootstrap: Some(bootstrap()),
                check_error: None,
            }
        }
    }

    impl StartupWorkspacePorts for Fake {
        type Error = BusinessError;

        fn leases<'a>(
            &'a mut self,
            _company: &'a str,
        ) -> StartupWorkspaceFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.log.push("leases".into());
                Ok(())
            })
        }

        fn require_queued_authority<'a>(
            &'a mut self,
            _actor: &'a StartupWorkspaceActor,
            needed: StartupRole,
        ) -> StartupWorkspaceFuture<'a, StartupWorkspaceActor, Self::Error> {
            Box::pin(async move {
                self.log.push(format!("queued:{}", needed.as_str()));
                Ok(self.queued.pop_front().expect("scripted queued actors"))
            })
        }

        fn assert_production_modules<'a>(
            &'a mut self,
            _company: &'a str,
        ) -> StartupWorkspaceFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.log.push("modules".into());
                Ok(())
            })
        }

        fn read_purchases<'a>(
            &'a mut self,
            _company: &'a str,
        ) -> StartupWorkspaceFuture<'a, PurchasedAccesses, Self::Error> {
            Box::pin(async move {
                self.log.push("purchases".into());
                Ok(self.access.clone())
            })
        }

        fn check_purchases<'a>(
            &'a mut self,
            _company: &'a str,
        ) -> StartupWorkspaceFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.log.push("check".into());
                match self.check_error.take() {
                    Some(error) => Err(error),
                    None => Ok(()),
                }
            })
        }

        fn master_choices<'a>(
            &'a mut self,
            _company: &'a str,
            branch: Option<&'a str>,
        ) -> StartupWorkspaceFuture<'a, MasterChoices, Self::Error> {
            Box::pin(async move {
                self.log.push(format!("choices:{}", branch.unwrap_or("-")));
                Ok(self.choices.clone())
            })
        }

        fn organization_nodes<'a>(
            &'a mut self,
            _company: &'a str,
        ) -> StartupWorkspaceFuture<'a, Vec<RawOrgNode>, Self::Error> {
            Box::pin(async move {
                self.log.push("nodes".into());
                Ok(self.nodes.clone())
            })
        }

        fn startup_facts<'a>(
            &'a mut self,
            _company: &'a str,
            branch: Option<&'a str>,
        ) -> StartupWorkspaceFuture<'a, WorkspaceFacts, Self::Error> {
            Box::pin(async move {
                self.log.push(format!("facts:{}", branch.unwrap_or("-")));
                Ok(self.facts.clone())
            })
        }

        fn finance_master_source<'a>(
            &'a mut self,
            _company: &'a str,
            chart_id: &'a str,
            currency: &'a str,
        ) -> StartupWorkspaceFuture<'a, FinanceMasterSource, Self::Error> {
            Box::pin(async move {
                self.log.push(format!("finance:{chart_id}:{currency}"));
                Ok(self.finance.clone().expect("scripted finance source"))
            })
        }

        fn bootstrap_refs<'a>(
            &'a mut self,
            _company: &'a str,
            mapping: &'a PostingConfiguration,
        ) -> StartupWorkspaceFuture<'a, BootstrapRefs, Self::Error> {
            Box::pin(async move {
                self.log.push(format!("bootstrap:{}", mapping.chart_id));
                Ok(self.bootstrap.clone().expect("scripted bootstrap refs"))
            })
        }
    }

    fn run(
        actor: &StartupWorkspaceActor,
        fake: &mut Fake,
    ) -> Result<StartupWorkspaceView, BusinessError> {
        sqlx::test_block_on(pos_startup_workspace(actor, fake))
    }

    #[test]
    fn department_and_no_role_return_authority_required_without_ports() {
        let mut department = actor(&["pos.read", "pos.configure"]);
        department.department_id = Some("dept-1".into());
        let mut fake = Fake::new(department.clone());
        let view = run(&department, &mut fake).unwrap();
        assert!(!view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(WorkspaceUnavailable::AuthorityRequired)
        );
        assert_eq!(view.context_key, None);
        assert!(fake.log.is_empty());

        let roleless = actor(&["pos.read"]);
        let mut fake = Fake::new(roleless.clone());
        let view = run(&roleless, &mut fake).unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(WorkspaceUnavailable::AuthorityRequired)
        );
        assert!(fake.log.is_empty());
    }

    #[test]
    fn permission_priority_inventory_pos_approve_prepare() {
        let all = [
            "inventory.read",
            "inventory.prepare",
            "pos.read",
            "pos.configure",
            "finance.read",
            "pos.accounting.approve",
            "pos.accounting.prepare",
        ];
        assert_eq!(
            permission(&actor(&all)),
            Some(StartupRole::InventoryPrepare)
        );
        let pos_and_finance = [
            "pos.read",
            "pos.configure",
            "finance.read",
            "pos.accounting.approve",
            "pos.accounting.prepare",
        ];
        assert_eq!(
            permission(&actor(&pos_and_finance)),
            Some(StartupRole::PosConfigure)
        );
        let approve_and_prepare = [
            "finance.read",
            "pos.accounting.approve",
            "pos.accounting.prepare",
        ];
        assert_eq!(
            permission(&actor(&approve_and_prepare)),
            Some(StartupRole::AccountingApprove)
        );
        assert_eq!(
            permission(&actor(&["finance.read", "pos.accounting.prepare"])),
            Some(StartupRole::AccountingPrepare)
        );
        assert_eq!(permission(&actor(&["inventory.read"])), None);
    }

    #[test]
    fn queued_role_change_throws_choose_current_role() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let current = actor(&["inventory.read", "inventory.prepare"]);
        let mut fake = Fake::new(current);
        let error = run(&incoming, &mut fake).unwrap_err();
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.message, "Choose a current POS startup role.");
        assert_eq!(fake.log, ["leases", "queued:pos.configure"]);
    }

    #[test]
    fn missing_purchase_history_returns_purchase_required_empty() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let mut fake = Fake::new(incoming.clone());
        fake.access.pos_sales.history = false;
        let view = run(&incoming, &mut fake).unwrap();
        assert!(!view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(WorkspaceUnavailable::PurchaseRequired)
        );
        assert_eq!(view.context_key, None);
        assert_eq!(
            fake.log,
            ["leases", "queued:pos.configure", "modules", "purchases"]
        );
    }

    #[test]
    fn unconfigured_mapping_is_available_with_posting_setup_required() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let mut fake = Fake::new(incoming.clone());
        let view = run(&incoming, &mut fake).unwrap();
        assert!(view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(WorkspaceUnavailable::PostingSetupRequired)
        );
        assert_eq!(view.document_currency, None);
        assert!(!view.can_create_warehouse && !view.can_create_product);
        assert!(!view.can_prepare_initial_stock && !view.can_bootstrap);
        assert_eq!(view.configured, Some(false));
        assert_eq!(view.settings_version, None);
        assert!(view.branches.is_empty());
        assert_eq!(view.warehouses.len(), 1);
        assert_eq!(view.warehouses[0].version, 2);
        assert_eq!(view.products[0].price_minor, 1250);
        assert_eq!(view.registers.len(), 1);
        let key = view.context_key.as_deref().unwrap();
        assert_eq!(key.chars().count(), 64);
        assert!(!fake.log.iter().any(|entry| entry.starts_with("finance:")));
        assert!(!fake.log.iter().any(|entry| entry.starts_with("bootstrap:")));
        assert_eq!(fake.log.last().map(String::as_str), Some("check"));
    }

    #[test]
    fn authority_image_has_eight_elements_without_holding() {
        let mut imaged = actor(&[]);
        imaged.branch_id = Some("branch-1".into());
        imaged.authority = Some(serde_json::json!({
            "sessionId": "session-1", "revision": 2, "assignmentVersion": 3,
        }));
        imaged.iam = Some(serde_json::json!({"personUserIds": ["user-2"]}));
        // TS insertion order, never BTree-sorted: authority is
        // `{sessionId,revision,assignmentVersion}`; sparse iam renders
        // mandatory fields as explicit null (optional tails omitted).
        assert_eq!(
            authority_image(&imaged),
            "[\"company\",\"branch-1\",null,\"user-1\",\"asg-1\",\"manager\",\
             {\"sessionId\":\"session-1\",\"revision\":2,\"assignmentVersion\":3},\
             {\"personUserIds\":[\"user-2\"],\"emergencyUntil\":null,\"roleRevision\":null,\
             \"identityVersion\":null,\"permissions\":null,\"grantablePermissions\":null,\
             \"principalId\":null,\"personId\":null,\"freshUntil\":null}]"
        );
        let bare = actor(&[]);
        assert_eq!(
            authority_image(&bare),
            "[\"company\",null,null,\"user-1\",\"asg-1\",\"manager\",null,null]"
        );
    }

    #[test]
    fn context_key_matches_ts_pin() {
        // Packet §3.2 canonical actor and empty reads, revisions r1/r2/r3.
        let mut current = actor(&[]);
        current.company_id = "company-1".into();
        current.user_id = "user-1".into();
        current.assignment_id = "asg-1".into();
        current.role = "manager".into();
        current.authority = Some(serde_json::json!({
            "sessionId": "sess-1", "revision": 7, "assignmentVersion": 4,
        }));
        current.iam = Some(serde_json::json!({
            "personUserIds": ["user-1"],
            "emergencyUntil": serde_json::Value::Null,
            "roleRevision": 3,
            "identityVersion": 2,
            "permissions": ["finance.read", "finance.write"],
            "grantablePermissions": ["finance.read", "finance.write"],
            "principalId": "local:user-1",
            "personId": serde_json::Value::Null,
            "freshUntil": serde_json::Value::Null,
            "queuedAssignmentVersion": 5,
        }));
        let choices = MasterChoices {
            warehouses: vec![],
            products: vec![],
            mapping: None,
        };
        assert_eq!(
            context_key(&WorkspaceContext {
                current: &current,
                choices: &choices,
                nodes: &[],
                settings: None,
                registers: &[],
                finance: None,
                bootstrap: None,
                access: &grants(),
            }),
            "ce7337d1f7615de76861bac8fdd730aba142e00eff032a243ac30dc1406b65ed"
        );
        // Present hrAppointmentVersion lands between permissions and
        // grantablePermissions (TS order).
        let mut with_hr = current;
        with_hr.iam.as_mut().unwrap()["hrAppointmentVersion"] = serde_json::json!(9);
        assert!(authority_image(&with_hr).contains(
            "\"permissions\":[\"finance.read\",\"finance.write\"],\
             \"hrAppointmentVersion\":9,\"grantablePermissions\""
        ));
    }

    #[test]
    fn context_preimage_matches_retained_byte_layout() {
        let current = actor(&[]);
        let choices = MasterChoices {
            warehouses: vec![warehouse("active")],
            products: vec![product()],
            mapping: None,
        };
        let nodes = vec![RawOrgNode {
            id: "branch-1".into(),
            kind: "branch".into(),
            display_name: "HQ".into(),
        }];
        let registers = vec![register()];
        let expected = r##"["[\"company\",null,null,\"user-1\",\"asg-1\",\"manager\",null,null]",{"warehouses":[{"id":"wh-1","branch_id":"branch-1","code":"WH1","name":"Store","status":"active","version":2}],"products":[{"id":"prod-1","sku":"SKU-1","name":"Rice","item_type":"goods","tracking_mode":"stock","unit":"piece","price_minor":1250,"tax_bps":700,"status":"active","version":4}],"mapping":null},[{"id":"branch-1","kind":"branch","display_name":"HQ"}],null,[{"id":"reg-1","branch_id":"branch-1","warehouse_id":"wh-1","name":"Front","mode":"restaurant","active":true,"version":2}],null,null,"r1","r2","r3"]"##;
        assert_eq!(
            context_preimage(&WorkspaceContext {
                current: &current,
                choices: &choices,
                nodes: &nodes,
                settings: None,
                registers: &registers,
                finance: None,
                bootstrap: None,
                access: &grants(),
            }),
            expected
        );
    }

    fn configured_fake(current: StartupWorkspaceActor) -> Fake {
        let mut fake = Fake::new(current);
        fake.choices.mapping = Some(mapping());
        fake
    }

    #[test]
    fn compatible_mapping_enables_bootstrap_and_bank_accounts() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let current = actor(&[
            "pos.read",
            "pos.configure",
            "pos.accounting.prepare",
            "finance.read",
            "finance.write",
        ]);
        let mut fake = configured_fake(current);
        let view = run(&incoming, &mut fake).unwrap();
        assert!(view.available);
        assert_eq!(view.unavailable_reason, None);
        assert_eq!(view.document_currency.as_deref(), Some("THB"));
        assert!(view.can_bootstrap);
        assert!(!view.can_configure_catalogue);
        assert_eq!(view.bank_accounts.len(), 1);
        assert_eq!(view.bank_accounts[0].id, "bank-1");
        assert!(fake.log.iter().any(|entry| entry == "finance:chart-1:THB"));
        assert!(fake.log.iter().any(|entry| entry == "bootstrap:chart-1"));
        assert_eq!(
            fake.log.iter().filter(|entry| *entry == "modules").count(),
            2
        );
        assert_eq!(
            fake.log
                .iter()
                .filter(|entry| entry.starts_with("queued:"))
                .count(),
            2
        );
    }

    #[test]
    fn accounting_approve_needs_other_person_and_company_scope() {
        let incoming = actor(&["finance.read", "pos.accounting.approve"]);
        let mut current = actor(&["finance.read", "pos.accounting.approve"]);
        current.user_id = "approver".into();
        let mut fake = configured_fake(current.clone());
        fake.facts.settings = Some(WorkspaceSettings {
            version: 3,
            accounting_prepared_by: Some("maker".into()),
            accounting_approved_by: None,
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert!(view.can_approve_accounting);
        assert!(!view.can_bootstrap);
        assert_eq!(view.configured, Some(true));
        assert_eq!(view.settings_version, Some(3));
        assert!(view.accounting_prepared && !view.accounting_approved);
        assert!(view.bank_accounts.is_empty());

        // The preparer themselves cannot approve.
        let mut fake = configured_fake(current.clone());
        fake.facts.settings = Some(WorkspaceSettings {
            version: 3,
            accounting_prepared_by: Some("approver".into()),
            accounting_approved_by: None,
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert!(!view.can_approve_accounting);

        // Neither can another user id resolving to the same person.
        let mut linked = current.clone();
        linked.iam = Some(serde_json::json!({"personUserIds": ["maker"]}));
        let mut fake = configured_fake(linked);
        fake.facts.settings = Some(WorkspaceSettings {
            version: 3,
            accounting_prepared_by: Some("maker".into()),
            accounting_approved_by: None,
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert!(!view.can_approve_accounting);

        // Already approved blocks a second approval.
        let mut fake = configured_fake(current);
        fake.facts.settings = Some(WorkspaceSettings {
            version: 3,
            accounting_prepared_by: Some("maker".into()),
            accounting_approved_by: Some("other-approver".into()),
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert!(!view.can_approve_accounting);
        assert!(view.accounting_approved);
    }

    #[test]
    fn incompatible_effective_currency_is_unsupported_existing_mapping() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let mut fake = configured_fake(incoming.clone());
        fake.finance = Some(FinanceMasterSource {
            effective: Some(EffectiveFinance {
                chart_id: "chart-1".into(),
                currency: "THB".into(),
                base_currency: "USD".into(),
            }),
            image: "img".into(),
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert!(view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(WorkspaceUnavailable::UnsupportedExistingMapping)
        );
        assert!(!view.can_create_warehouse && !view.can_bootstrap);

        // No joined effective row is likewise incompatible.
        let mut fake = configured_fake(incoming.clone());
        fake.finance = Some(FinanceMasterSource {
            effective: None,
            image: "img".into(),
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(WorkspaceUnavailable::UnsupportedExistingMapping)
        );

        // Effective match but bootstrap not ready is likewise incompatible.
        let mut fake = configured_fake(incoming.clone());
        fake.bootstrap = Some(BootstrapRefs {
            ready: false,
            bank_accounts: Vec::new(),
            image: "img".into(),
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(WorkspaceUnavailable::UnsupportedExistingMapping)
        );
        assert!(!view.can_bootstrap);
    }

    #[test]
    fn catalogue_needs_pos_pair_and_settings() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let mut fake = configured_fake(incoming.clone());
        fake.facts.settings = Some(WorkspaceSettings {
            version: 1,
            accounting_prepared_by: None,
            accounting_approved_by: None,
        });
        let view = run(&incoming, &mut fake).unwrap();
        assert!(view.can_configure_catalogue);
        assert!(!view.can_bootstrap);
    }

    #[test]
    fn branch_scope_binds_choices_and_registers_and_filters_branches() {
        let mut incoming = actor(&["inventory.read", "inventory.prepare"]);
        incoming.branch_id = Some("branch-1".into());
        let mut fake = configured_fake(incoming.clone());
        fake.access.pos_sales.new_work = false;
        fake.nodes = vec![
            RawOrgNode {
                id: "branch-1".into(),
                kind: "branch".into(),
                display_name: "HQ".into(),
            },
            RawOrgNode {
                id: "branch-2".into(),
                kind: "branch".into(),
                display_name: "Other".into(),
            },
            RawOrgNode {
                id: "dept-1".into(),
                kind: "department".into(),
                display_name: "Kitchen".into(),
            },
        ];
        let view = run(&incoming, &mut fake).unwrap();
        assert_eq!(view.branches.len(), 1);
        assert_eq!(view.branches[0].id, "branch-1");
        assert_eq!(view.branches[0].name, "HQ");
        assert!(!view.can_prepare_initial_stock);
        assert!(!view.can_create_warehouse);
        assert!(fake.log.iter().any(|entry| entry == "choices:branch-1"));
        assert!(fake.log.iter().any(|entry| entry == "facts:branch-1"));
        assert!(
            fake.log
                .iter()
                .any(|entry| entry == "queued:inventory.prepare")
        );

        // With new work granted the same branch actor can stock and create
        // masters, but bootstrap and bank accounts stay company-only.
        let mut fake = configured_fake(incoming.clone());
        let view = run(&incoming, &mut fake).unwrap();
        assert!(view.can_prepare_initial_stock);
        assert!(view.can_create_warehouse && view.can_create_product);
        assert!(!view.can_bootstrap);
        assert!(view.bank_accounts.is_empty());
    }

    #[test]
    fn second_queued_authority_drift_throws_assignment_changed() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let mut drifted = incoming.clone();
        drifted.assignment_id = "asg-2".into();
        let mut fake = Fake::new(incoming.clone());
        fake.queued = VecDeque::from([incoming.clone(), drifted]);
        let error = run(&incoming, &mut fake).unwrap_err();
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            error.message,
            "The selected POS startup assignment changed."
        );
        assert_eq!(
            fake.log.last().map(String::as_str),
            Some("queued:pos.configure")
        );
        assert!(!fake.log.iter().any(|entry| entry == "check"));
    }

    #[test]
    fn purchase_drift_recheck_throws_from_port() {
        let incoming = actor(&["pos.read", "pos.configure"]);
        let mut fake = Fake::new(incoming.clone());
        fake.check_error = Some(BusinessError::new(
            FailureKind::Forbidden,
            "PURCHASE_REQUIRED",
            "This package does not permit the requested POS workspace.",
        ));
        let error = run(&incoming, &mut fake).unwrap_err();
        assert_eq!(error.code, "PURCHASE_REQUIRED");
        assert_eq!(fake.log.last().map(String::as_str), Some("check"));
    }
}
