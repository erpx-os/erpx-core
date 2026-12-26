//! Owner-local PG implementation of the Finance document-history
//! capability gate: exact Rust port of
//! `requireFinanceDocumentHistory` (`adapters/document-purchases.ts`)
//! on the caller's already-open connection.
//!
//! Order is verbatim TypeScript: an initial-physical-stock journal
//! marker forces enforced mode; `disabled` mode returns the base
//! capability with `canSettle: true` before any authority work;
//! otherwise current Finance authority is required first, then the
//! four initial-stock journal branches (capability lists checked
//! enforced, fixed owner guard plan, exact `404 JOURNAL_NOT_FOUND`
//! messages), then the purchased-access snapshot decides — direct
//! base grant early-returns, otherwise foundations are tried in
//! TS order, each gated on its granted code plus a registered
//! document-history owner plan row (`finance_rd_document_history_*`,
//! binds `[id, company_id]`, commerce-proof variants included) —
//! then the selected capability and any additional capabilities
//! are checked, and the outcome carries `canSettle` from the base
//! access.
//!
//! The cross-owner pieces stay behind
//! [`FinanceDocumentHistoryPorts`], bound by composition: package
//! enforcement mode, purchased-access reads and capability checks
//! (Commercial owner — finance takes no Commercial dependency
//! here), and current-authority guards (Identity/Workflow). Every
//! default fails loud; nothing invents a purchase or authority
//! outcome. All owner-plan SQL is the crate's registered native
//! read plans (`native_finance_read_sql`), renumbered `?` -> `$n`;
//! no statement text is retyped here.
use crate::adapters::native_finance_read_sql::*;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;
use std::collections::BTreeMap;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Finance document kinds the gate routes (TypeScript
/// `FinanceDocumentKind`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceDocumentKind {
    Invoice,
    Journal,
    Payment,
    Refund,
    SupplierBatch,
}

impl FinanceDocumentKind {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "invoice" => Some(Self::Invoice),
            "journal" => Some(Self::Journal),
            "payment" => Some(Self::Payment),
            "refund" => Some(Self::Refund),
            "supplier-batch" => Some(Self::SupplierBatch),
            _ => None,
        }
    }

    /// Base capability (`finance.banking` for payment kinds,
    /// otherwise `finance.accounting`).
    pub fn base_capability(self) -> &'static str {
        match self {
            Self::Payment | Self::Refund | Self::SupplierBatch => "finance.banking",
            Self::Invoice | Self::Journal => "finance.accounting",
        }
    }
}

/// Capability purpose (TypeScript `CapabilityPurpose` wire
/// spellings).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceCapabilityPurpose {
    NewWork,
    SettleExisting,
    History,
}

impl FinanceCapabilityPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NewWork => "new-work",
            Self::SettleExisting => "settle-existing",
            Self::History => "history",
        }
    }
}

/// Package enforcement mode (Commercial-owned decision, mirrored
/// here so composition can map its mode without a dependency).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceEnforcementMode {
    Disabled,
    Shadow,
    Enforced,
}

/// Commerce ownership proof variant (TypeScript `CommerceProof`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommerceProof {
    Ordinary,
    Retained,
}

/// Actor projection the gate consumes: identity/company for plan
/// binds, assignment fields for the current-authority port, and
/// the current effective permission list for the pure
/// `finance.read` check (`requireFinanceCurrentAuthority`'s first
/// step). Composition maps its retained selected-work actor here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceDocumentHistoryActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl FinanceDocumentHistoryActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Per-capability decision codes (wire spellings, e.g. `GRANTED`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancePurchaseCodes {
    pub new_work: String,
    pub settle_existing: String,
    pub history: String,
}

impl FinancePurchaseCodes {
    pub fn granted(&self, purpose: FinanceCapabilityPurpose) -> bool {
        let code = match purpose {
            FinanceCapabilityPurpose::NewWork => &self.new_work,
            FinanceCapabilityPurpose::SettleExisting => &self.settle_existing,
            FinanceCapabilityPurpose::History => &self.history,
        };
        code == "GRANTED"
    }
}

/// One capability's purchased-access snapshot (Commercial
/// `PurchasedAccess` mirror).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancePurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
    pub codes: FinancePurchaseCodes,
}

/// Gate outcome (TypeScript return shape).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceDocumentHistoryOutcome {
    pub capability: &'static str,
    pub can_settle: bool,
    pub additional_capabilities: Vec<&'static str>,
    pub commerce_proof: Option<CommerceProof>,
}

/// Foundation capabilities in exact TypeScript fallback order.
pub const FINANCE_DOCUMENT_FOUNDATIONS: [&str; 10] = [
    "finance.pos-posting",
    "finance.hotel-posting",
    "finance.asset-recognition",
    "finance.asset-disposal",
    "people.payroll",
    "finance.sales-posting",
    "finance.inventory-valuation",
    "assets.parts-costs",
    "finance.production-costing",
    "finance.service-invoice",
];

const SERVICE_INITIAL_CAPABILITIES: [&str; 3] = [
    "service.orders",
    "service.parts-assets",
    "finance.service-invoice",
];
const POS_INITIAL_CAPABILITIES: [&str; 3] =
    ["pos.sales", "inventory.stock-core", "finance.pos-posting"];
const MANUFACTURING_INITIAL_CAPABILITIES: [&str; 4] = [
    "manufacturing.materials",
    "manufacturing.costs",
    "inventory.stock-core",
    "finance.production-costing",
];
const SALES_INITIAL_CAPABILITIES: [&str; 3] = [
    "sales.orders",
    "inventory.stock-core",
    "finance.sales-posting",
];

fn history_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_DOCUMENT_HISTORY_UNAVAILABLE",
        "The Finance document history gate is unavailable.",
    )
}

/// Cross-owner gates bound by composition. Every default fails
/// loud: an unbound gate can never pass, skip, or fabricate an
/// outcome.
pub trait FinanceDocumentHistoryPorts: Sync {
    /// Package enforcement mode for the company (Commercial
    /// configuration read; the connection is unused by TS).
    fn enforcement_mode<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, FinanceEnforcementMode, BusinessError> {
        Box::pin(async move { Err(history_unavailable().into()) })
    }

    /// Purchased-access snapshot for the requested capabilities
    /// (Commercial `readPurchasedAccesses`). Implementations must
    /// return an entry for every requested capability.
    fn read_purchased_accesses<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _mode: FinanceEnforcementMode,
        _company_id: &'a str,
        _capabilities: &'a [&'static str],
    ) -> PgWorkFuture<'a, BTreeMap<String, FinancePurchasedAccess>, BusinessError> {
        Box::pin(async move { Err(history_unavailable().into()) })
    }

    /// Capability check (Commercial `checkPurchasedCapability`):
    /// disabled passes, shadow observes without throwing, enforced
    /// throws `403 <decision.code>` when not allowed. Errors
    /// propagate unchanged.
    fn check_purchased_capability<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _mode: FinanceEnforcementMode,
        _company_id: &'a str,
        _capability: &'a str,
        _purpose: FinanceCapabilityPurpose,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(history_unavailable().into()) })
    }

    /// Current-authority lock + guards
    /// (`requireFinanceCurrentAuthority` minus its pure
    /// `finance.read` permission step, which this module performs
    /// itself first, exactly where TS does). The default fails
    /// closed with the TS stale-assignment denial.
    fn require_current_authority<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a FinanceDocumentHistoryActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "FINANCE_ACCESS_CHANGED",
                "Choose a current Finance assignment.",
            )
            .into())
        })
    }
}

/// Commerce proofs tried per foundation (TypeScript
/// `commerceProofs`): ordinary then retained only for
/// sales/inventory foundations on journal/payment documents.
pub fn commerce_proofs(kind: FinanceDocumentKind, capability: &str) -> Vec<Option<CommerceProof>> {
    if matches!(
        capability,
        "finance.sales-posting" | "finance.inventory-valuation"
    ) && matches!(
        kind,
        FinanceDocumentKind::Journal | FinanceDocumentKind::Payment
    ) {
        vec![Some(CommerceProof::Ordinary), Some(CommerceProof::Retained)]
    } else {
        vec![None]
    }
}

/// Registered document-history plan kind for a
/// (document kind, foundation capability, commerce proof) triple —
/// exact port of TS `documentHistoryKind`.
pub fn document_history_kind(
    kind: FinanceDocumentKind,
    capability: &str,
    proof: Option<CommerceProof>,
) -> &'static str {
    use FinanceDocumentKind::*;
    match capability {
        "finance.service-invoice" => match kind {
            Invoice => FINANCE_RD_DOCUMENT_HISTORY_INVOICE_SERVICE,
            Journal => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_SERVICE,
            Payment => FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_SERVICE,
            Refund => FINANCE_RD_DOCUMENT_HISTORY_REFUND_FALSE,
            SupplierBatch => FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_FALSE,
        },
        "finance.sales-posting" => {
            if proof == Some(CommerceProof::Ordinary) && kind == Journal {
                FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_SALES_ORDINARY
            } else if proof == Some(CommerceProof::Ordinary) && kind == Payment {
                FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_SALES_ORDINARY
            } else {
                match kind {
                    Invoice => FINANCE_RD_DOCUMENT_HISTORY_INVOICE_SALES,
                    Journal => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_SALES_DEFAULT,
                    Payment => FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_SALES_DEFAULT,
                    Refund => FINANCE_RD_DOCUMENT_HISTORY_REFUND_SALES,
                    SupplierBatch => FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_SALES,
                }
            }
        }
        "finance.inventory-valuation" => {
            if proof == Some(CommerceProof::Ordinary) && kind == Journal {
                FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_INVENTORY_ORDINARY
            } else if proof == Some(CommerceProof::Ordinary) && kind == Payment {
                FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_INVENTORY_ORDINARY
            } else {
                match kind {
                    Invoice => FINANCE_RD_DOCUMENT_HISTORY_INVOICE_INVENTORY,
                    Journal => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_INVENTORY_DEFAULT,
                    Payment => FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_INVENTORY_DEFAULT,
                    Refund => FINANCE_RD_DOCUMENT_HISTORY_REFUND_INVENTORY,
                    SupplierBatch => FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_INVENTORY,
                }
            }
        }
        "assets.parts-costs" => match kind {
            Journal => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSETS,
            Invoice => FINANCE_RD_DOCUMENT_HISTORY_INVOICE_FALSE,
            Payment => FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_FALSE,
            Refund => FINANCE_RD_DOCUMENT_HISTORY_REFUND_FALSE,
            SupplierBatch => FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_FALSE,
        },
        "finance.production-costing" => match kind {
            Journal => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_PRODUCTION_COSTING,
            Invoice => FINANCE_RD_DOCUMENT_HISTORY_INVOICE_FALSE,
            Payment => FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_FALSE,
            Refund => FINANCE_RD_DOCUMENT_HISTORY_REFUND_FALSE,
            SupplierBatch => FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_FALSE,
        },
        _ => {
            if kind == Refund {
                FINANCE_RD_DOCUMENT_HISTORY_REFUND_FALSE
            } else if kind == SupplierBatch {
                FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_FALSE
            } else if capability == "finance.pos-posting" {
                match kind {
                    Invoice => FINANCE_RD_DOCUMENT_HISTORY_INVOICE_POS,
                    Journal => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_POS,
                    _ => FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_POS,
                }
            } else if capability == "finance.hotel-posting" {
                match kind {
                    Invoice => FINANCE_RD_DOCUMENT_HISTORY_INVOICE_HOTEL,
                    Journal => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_HOTEL,
                    _ => FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_HOTEL,
                }
            } else if kind == Journal {
                match capability {
                    "finance.asset-recognition" => {
                        FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSET_RECOGNITION
                    }
                    "finance.asset-disposal" => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSET_DISPOSAL,
                    _ => FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_PAYROLL,
                }
            } else if kind == Invoice {
                FINANCE_RD_DOCUMENT_HISTORY_INVOICE_FALSE
            } else {
                FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_FALSE
            }
        }
    }
}

fn plan_sql(kind: &str) -> String {
    let statement =
        read_statement(kind).expect("finance document history read statement must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    let mut out = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0_usize;
    for ch in statement.sql.chars() {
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

async fn plan_exists(
    c: &mut PgConnection,
    kind: &str,
    id: &str,
    company_id: &str,
) -> TxResult<bool> {
    let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(kind)))
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(row.is_some())
}

async fn check_all<P: FinanceDocumentHistoryPorts>(
    c: &mut PgConnection,
    ports: &P,
    company_id: &str,
    capabilities: &[&'static str],
    purpose: FinanceCapabilityPurpose,
) -> TxResult<()> {
    for capability in capabilities {
        ports
            .check_purchased_capability(
                c,
                FinanceEnforcementMode::Enforced,
                company_id,
                capability,
                purpose,
            )
            .await?;
    }
    Ok(())
}

fn journal_not_found(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "JOURNAL_NOT_FOUND", message)
}

/// Run the Finance document-history capability gate in exact
/// TypeScript order. `purpose` defaults to `history` at call
/// sites that mirror TS defaults; `strict_purchase` mirrors TS
/// `strictPurchase` (forces enforced from the start).
pub async fn require_finance_document_history<P: FinanceDocumentHistoryPorts>(
    c: &mut PgConnection,
    ports: &P,
    actor: &FinanceDocumentHistoryActor,
    kind: FinanceDocumentKind,
    id: &str,
    purpose: FinanceCapabilityPurpose,
    strict_purchase: bool,
) -> TxResult<FinanceDocumentHistoryOutcome> {
    let base = kind.base_capability();
    let initial = kind == FinanceDocumentKind::Journal
        && plan_exists(
            c,
            FINANCE_RD_DOCUMENT_INITIAL_STOCK_MARKED,
            id,
            &actor.company_id,
        )
        .await?;
    let mode = if strict_purchase || initial {
        FinanceEnforcementMode::Enforced
    } else {
        ports.enforcement_mode(c, &actor.company_id).await?
    };
    if mode == FinanceEnforcementMode::Disabled {
        return Ok(FinanceDocumentHistoryOutcome {
            capability: base,
            can_settle: true,
            additional_capabilities: Vec::new(),
            commerce_proof: None,
        });
    }
    // requireFinanceCurrentAuthority: pure finance.read first.
    if !actor.has_permission("finance.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    ports.require_current_authority(c, actor).await?;

    if initial {
        if plan_exists(
            c,
            FINANCE_RD_SERVICE_INITIAL_STOCK_JOURNAL_MARKED,
            id,
            &actor.company_id,
        )
        .await?
        {
            check_all(
                c,
                ports,
                &actor.company_id,
                &SERVICE_INITIAL_CAPABILITIES,
                purpose,
            )
            .await?;
            if !plan_exists(
                c,
                FINANCE_RD_DOCUMENT_SERVICE_STOCK_GUARD,
                id,
                &actor.company_id,
            )
            .await?
            {
                return Err(journal_not_found(
                    "The original Service physical Count journal is unavailable.",
                )
                .into());
            }
            return Ok(FinanceDocumentHistoryOutcome {
                capability: "finance.service-invoice",
                can_settle: false,
                additional_capabilities: SERVICE_INITIAL_CAPABILITIES
                    .iter()
                    .copied()
                    .filter(|capability| *capability != "finance.service-invoice")
                    .collect(),
                commerce_proof: None,
            });
        }
        if plan_exists(
            c,
            FINANCE_RD_POS_INITIAL_STOCK_JOURNAL_MARKED,
            id,
            &actor.company_id,
        )
        .await?
        {
            check_all(
                c,
                ports,
                &actor.company_id,
                &POS_INITIAL_CAPABILITIES,
                purpose,
            )
            .await?;
            if !plan_exists(
                c,
                FINANCE_RD_DOCUMENT_POS_STOCK_GUARD,
                id,
                &actor.company_id,
            )
            .await?
            {
                return Err(journal_not_found(
                    "The original POS physical Count journal is unavailable.",
                )
                .into());
            }
            return Ok(FinanceDocumentHistoryOutcome {
                capability: "finance.pos-posting",
                can_settle: false,
                additional_capabilities: POS_INITIAL_CAPABILITIES
                    .iter()
                    .copied()
                    .filter(|capability| *capability != "finance.pos-posting")
                    .collect(),
                commerce_proof: None,
            });
        }
        if plan_exists(
            c,
            FINANCE_RD_MANUFACTURING_INITIAL_STOCK_JOURNAL_MARKED,
            id,
            &actor.company_id,
        )
        .await?
        {
            check_all(
                c,
                ports,
                &actor.company_id,
                &MANUFACTURING_INITIAL_CAPABILITIES,
                purpose,
            )
            .await?;
            if !plan_exists(
                c,
                FINANCE_RD_DOCUMENT_MANUFACTURING_STOCK_GUARD,
                id,
                &actor.company_id,
            )
            .await?
            {
                return Err(journal_not_found(
                    "The original Manufacturing physical Count journal is unavailable.",
                )
                .into());
            }
            return Ok(FinanceDocumentHistoryOutcome {
                capability: "finance.production-costing",
                can_settle: false,
                additional_capabilities: MANUFACTURING_INITIAL_CAPABILITIES
                    .iter()
                    .copied()
                    .filter(|capability| *capability != "finance.production-costing")
                    .collect(),
                commerce_proof: None,
            });
        }
        check_all(
            c,
            ports,
            &actor.company_id,
            &SALES_INITIAL_CAPABILITIES,
            purpose,
        )
        .await?;
        if !plan_exists(
            c,
            FINANCE_RD_DOCUMENT_SALES_STOCK_GUARD,
            id,
            &actor.company_id,
        )
        .await?
        {
            return Err(journal_not_found(
                "The original Initial Physical Stock Count journal is unavailable.",
            )
            .into());
        }
        return Ok(FinanceDocumentHistoryOutcome {
            capability: "finance.sales-posting",
            can_settle: false,
            additional_capabilities: vec!["sales.orders", "inventory.stock-core"],
            commerce_proof: None,
        });
    }

    let mut wanted: Vec<&'static str> = vec![base];
    wanted.extend(FINANCE_DOCUMENT_FOUNDATIONS);
    let accesses = ports
        .read_purchased_accesses(c, mode, &actor.company_id, &wanted)
        .await?;
    let granted = |capability: &str| {
        accesses
            .get(capability)
            .is_some_and(|access| access.codes.granted(purpose))
    };
    let base_access = accesses.get(base);
    if granted(base) {
        return Ok(FinanceDocumentHistoryOutcome {
            capability: base,
            can_settle: base_access.is_some_and(|access| access.settle_existing),
            additional_capabilities: Vec::new(),
            commerce_proof: None,
        });
    }

    let mut capability: &'static str = base;
    let mut commerce_proof: Option<CommerceProof> = None;
    'foundations: for foundation in FINANCE_DOCUMENT_FOUNDATIONS {
        if !granted(foundation) {
            continue;
        }
        for proof in commerce_proofs(kind, foundation) {
            if plan_exists(
                c,
                document_history_kind(kind, foundation, proof),
                id,
                &actor.company_id,
            )
            .await?
            {
                capability = foundation;
                commerce_proof = proof;
                break 'foundations;
            }
        }
    }
    ports
        .check_purchased_capability(c, mode, &actor.company_id, capability, purpose)
        .await?;

    // additionalCapabilities (non-initial path): service.parts-assets
    // for a service-invoice journal with a parts journal source.
    let mut additional: Vec<&'static str> = Vec::new();
    if capability == "finance.service-invoice"
        && kind == FinanceDocumentKind::Journal
        && plan_exists(
            c,
            FINANCE_RD_DOCUMENT_SERVICE_PARTS_JOURNAL,
            id,
            &actor.company_id,
        )
        .await?
    {
        additional.push("service.parts-assets");
    }
    for extra in &additional {
        ports
            .check_purchased_capability(c, mode, &actor.company_id, extra, purpose)
            .await?;
    }

    Ok(FinanceDocumentHistoryOutcome {
        capability,
        can_settle: base_access.is_some_and(|access| access.settle_existing),
        additional_capabilities: additional,
        commerce_proof,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn access(granted: bool, settle_existing: bool) -> FinancePurchasedAccess {
        let code = |ok: bool| {
            if ok {
                "GRANTED".to_owned()
            } else {
                "PACKAGE_REQUIRED".to_owned()
            }
        };
        FinancePurchasedAccess {
            new_work: granted,
            settle_existing,
            history: granted,
            revision: "test".into(),
            codes: FinancePurchaseCodes {
                new_work: code(granted),
                settle_existing: code(settle_existing),
                history: code(granted),
            },
        }
    }

    /// Stub ports mimicking Commercial semantics: shadow never
    /// throws on check; enforced throws the decision code.
    #[derive(Default)]
    struct StubPorts {
        mode: Option<FinanceEnforcementMode>,
        accesses: BTreeMap<String, FinancePurchasedAccess>,
        authority_error: Option<BusinessError>,
        mode_calls: AtomicUsize,
        access_calls: AtomicUsize,
        check_calls: AtomicUsize,
        authority_calls: AtomicUsize,
        last_capabilities: std::sync::Mutex<Vec<String>>,
    }

    impl StubPorts {
        fn with(granted: &[&str], settle_existing: bool) -> Self {
            let mut accesses = BTreeMap::new();
            for capability in granted {
                accesses.insert((*capability).to_owned(), access(true, settle_existing));
            }
            Self {
                mode: Some(FinanceEnforcementMode::Enforced),
                accesses,
                ..Default::default()
            }
        }
    }

    impl FinanceDocumentHistoryPorts for StubPorts {
        fn enforcement_mode<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, FinanceEnforcementMode, BusinessError> {
            Box::pin(async move {
                self.mode_calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.mode.unwrap_or(FinanceEnforcementMode::Enforced))
            })
        }

        fn read_purchased_accesses<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _mode: FinanceEnforcementMode,
            _company_id: &'a str,
            capabilities: &'a [&'static str],
        ) -> PgWorkFuture<'a, BTreeMap<String, FinancePurchasedAccess>, BusinessError> {
            Box::pin(async move {
                self.access_calls.fetch_add(1, Ordering::SeqCst);
                *self.last_capabilities.lock().unwrap() = capabilities
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect();
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        (
                            (*capability).to_owned(),
                            self.accesses
                                .get(*capability)
                                .cloned()
                                .unwrap_or_else(|| access(false, false)),
                        )
                    })
                    .collect())
            })
        }

        fn check_purchased_capability<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            mode: FinanceEnforcementMode,
            _company_id: &'a str,
            capability: &'a str,
            purpose: FinanceCapabilityPurpose,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.check_calls.fetch_add(1, Ordering::SeqCst);
                if mode == FinanceEnforcementMode::Disabled {
                    return Ok(());
                }
                let granted = self
                    .accesses
                    .get(capability)
                    .is_some_and(|value| value.codes.granted(purpose));
                if mode == FinanceEnforcementMode::Enforced && !granted {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PACKAGE_REQUIRED",
                        "This package does not permit the requested work.",
                    )
                    .into());
                }
                Ok(())
            })
        }

        fn require_current_authority<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a FinanceDocumentHistoryActor,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.authority_calls.fetch_add(1, Ordering::SeqCst);
                match &self.authority_error {
                    Some(error) => Err(error.clone().into()),
                    None => Ok(()),
                }
            })
        }
    }

    struct DefaultPorts;

    impl FinanceDocumentHistoryPorts for DefaultPorts {}

    fn actor(permissions: &[&str]) -> FinanceDocumentHistoryActor {
        FinanceDocumentHistoryActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            assignment_id: "assignment-1".into(),
            role: "accountant".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn kind_purpose_and_history_plan_mapping_match_typescript() {
        assert_eq!(
            FinanceDocumentKind::Invoice.base_capability(),
            "finance.accounting"
        );
        assert_eq!(
            FinanceDocumentKind::Journal.base_capability(),
            "finance.accounting"
        );
        assert_eq!(
            FinanceDocumentKind::Payment.base_capability(),
            "finance.banking"
        );
        assert_eq!(
            FinanceDocumentKind::Refund.base_capability(),
            "finance.banking"
        );
        assert_eq!(
            FinanceDocumentKind::SupplierBatch.base_capability(),
            "finance.banking"
        );
        assert_eq!(FinanceCapabilityPurpose::History.as_str(), "history");
        assert_eq!(
            FinanceCapabilityPurpose::SettleExisting.as_str(),
            "settle-existing"
        );

        // Commerce proofs only for sales/inventory on journal/payment.
        assert_eq!(
            commerce_proofs(FinanceDocumentKind::Journal, "finance.sales-posting"),
            vec![Some(CommerceProof::Ordinary), Some(CommerceProof::Retained)]
        );
        assert_eq!(
            commerce_proofs(FinanceDocumentKind::Invoice, "finance.sales-posting"),
            vec![None]
        );
        assert_eq!(
            commerce_proofs(FinanceDocumentKind::Payment, "finance.pos-posting"),
            vec![None]
        );

        use FinanceDocumentKind::*;
        // Service-invoice kinds.
        assert_eq!(
            document_history_kind(Invoice, "finance.service-invoice", None),
            FINANCE_RD_DOCUMENT_HISTORY_INVOICE_SERVICE
        );
        assert_eq!(
            document_history_kind(Refund, "finance.service-invoice", None),
            FINANCE_RD_DOCUMENT_HISTORY_REFUND_FALSE
        );
        // Sales ordinary variants only for journal/payment.
        assert_eq!(
            document_history_kind(
                Journal,
                "finance.sales-posting",
                Some(CommerceProof::Ordinary)
            ),
            FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_SALES_ORDINARY
        );
        assert_eq!(
            document_history_kind(
                Payment,
                "finance.sales-posting",
                Some(CommerceProof::Retained)
            ),
            FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_SALES_DEFAULT
        );
        assert_eq!(
            document_history_kind(
                Invoice,
                "finance.inventory-valuation",
                Some(CommerceProof::Ordinary)
            ),
            FINANCE_RD_DOCUMENT_HISTORY_INVOICE_INVENTORY
        );
        // Refund/supplier short-circuit before pos/hotel.
        assert_eq!(
            document_history_kind(Refund, "finance.pos-posting", None),
            FINANCE_RD_DOCUMENT_HISTORY_REFUND_FALSE
        );
        assert_eq!(
            document_history_kind(SupplierBatch, "finance.hotel-posting", None),
            FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_FALSE
        );
        // Journal fallthroughs.
        assert_eq!(
            document_history_kind(Journal, "finance.asset-disposal", None),
            FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSET_DISPOSAL
        );
        assert_eq!(
            document_history_kind(Journal, "people.payroll", None),
            FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_PAYROLL
        );
        assert_eq!(
            document_history_kind(Invoice, "people.payroll", None),
            FINANCE_RD_DOCUMENT_HISTORY_INVOICE_FALSE
        );
        assert_eq!(
            document_history_kind(Journal, "assets.parts-costs", None),
            FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSETS
        );
        assert_eq!(
            document_history_kind(Payment, "assets.parts-costs", None),
            FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_FALSE
        );
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Customer One','THB',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,created_at,updated_at) VALUES \
             ('acct-ar','chart-1','company','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue',NULL,'THB',0,0),\
             ('acct-inv','chart-1','company','1000','Inventory','asset',NULL,'THB',0,0),\
             ('acct-var','chart-1','company','5400','Variance','expense',NULL,'THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at) VALUES \
             ('invoice-plain','company','party-1','payable','INV-1','2026-01-10','2026-02-10','THB',10000,10000,0,'acct-rev','acct-ar','posted',3,'creator-user',1,1),\
             ('invoice-pos','company','party-1','payable','INV-2','2026-01-10','2026-02-10','THB',10000,10000,0,'acct-rev','acct-ar','posted',1,'creator-user',1,1);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES ('company','company','company','Company',NULL,'company',NULL,'active'),('b1','branch','b1','Branch 1','company','company',NULL,'active');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status) VALUES ('pos-wh-1','company','b1','POSW1','Main','active');\
             INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES ('product-initial','company','P-INIT','Initial product',100,'none');\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES ('company','chart-1','THB','acct-inv','acct-inv','acct-inv','acct-inv','acct-inv','acct-inv','acct-inv','acct-inv','acct-inv');\
             INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active) VALUES ('pos-reg-1','company','b1','pos-wh-1','Alpha','retail',true);\
             INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor) VALUES ('pos-shift-1','pos-reg-1','company','b1','fixture',0,0);\
             INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,created_by,created_at,updated_at,accounts_json,invoice_id) VALUES ('pos-sale-1','company','b1','pos-reg-1','pos-shift-1','S-1','THB','2026-09-02','fixture',0,0,'{}','invoice-pos');\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,posted_by,created_by,created_at,updated_at) VALUES \
             ('journal-initial','company','chart-1','period-1','J-INIT','2026-01-15','THB','stock_count','posted','poster-user','creator-user',1,1);\
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,journal_id,created_by,prepared_by,created_at,updated_at) VALUES \
             ('count-initial','company','b1','pos-wh-1','CNT-INIT','2026-01-15','Opening physical count','posted',1,0,'journal-initial','maker','maker',1,1);\
             INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,unit_cost_minor,ordinal) VALUES \
             ('line-initial','count-initial','product-initial',1,'Opening physical count','pcs',0,0,0,0,0,NULL,1);\
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES \
             ('goods-setup-initial','commerce.sales-goods-posting-setup.initialize','maker','hash-goods-initial','company',jsonb_build_object('id','company','status','configured','version','1')::text,1000,'{\"companyId\":\"company\"}'),\
             ('initial','inventory.count.create','maker','hash-count-initial','count-initial',jsonb_build_object('id','count-initial','status','draft','version',1,'_initialPhysicalStockCount',jsonb_build_object('kind','initial-physical-stock-count','countId','count-initial','companyId','company','warehouseId','pos-wh-1','branchId','b1','productId','product-initial','countCommandId','initial','goodsSetupCommandId','goods-setup-initial','goodsSetupRequestHash','hash-goods-initial','chartId','chart-1','inventoryAccountId','acct-inv','varianceAccountId','acct-var','currency','THB'))::text,1000,'{\"companyId\":\"company\"}');\
             INSERT INTO inventory_initial_physical_stock_sources(count_id,company_id,branch_id,warehouse_id,product_id,count_command_id,goods_setup_command_id,chart_id,inventory_account_id,variance_account_id,currency,proof_json,created_by,created_at) VALUES \
             ('count-initial','company','b1','pos-wh-1','product-initial','initial','goods-setup-initial','chart-1','acct-inv','acct-var','THB',jsonb_build_object('kind','initial-physical-stock-count','countId','count-initial','companyId','company','warehouseId','pos-wh-1','branchId','b1','productId','product-initial','countCommandId','initial','goodsSetupCommandId','goods-setup-initial','goodsSetupRequestHash','hash-goods-initial','chartId','chart-1','inventoryAccountId','acct-inv','varianceAccountId','acct-var','currency','THB'),'maker',1000);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn document_history_direct_substitution_denied_and_modes_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let reader = actor(&["finance.read"]);
            let history = FinanceCapabilityPurpose::History;

            // Disabled mode returns base before authority/access work.
            let ports = StubPorts {
                mode: Some(FinanceEnforcementMode::Disabled),
                ..Default::default()
            };
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &actor(&[]),
                FinanceDocumentKind::Invoice,
                "invoice-plain",
                history,
                false,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.accounting");
            assert!(outcome.can_settle);
            assert_eq!(ports.authority_calls.load(Ordering::SeqCst), 0);
            assert_eq!(ports.access_calls.load(Ordering::SeqCst), 0);

            // Unbound ports fail loud at the mode read.
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &DefaultPorts,
                    &reader,
                    FinanceDocumentKind::Invoice,
                    "invoice-plain",
                    history,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "FINANCE_DOCUMENT_HISTORY_UNAVAILABLE");

            // finance.read pure check precedes the authority port.
            let ports = StubPorts::with(&["finance.accounting"], true);
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &actor(&[]),
                    FinanceDocumentKind::Invoice,
                    "invoice-plain",
                    history,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "PERMISSION_REQUIRED");
            assert_eq!(ports.authority_calls.load(Ordering::SeqCst), 0);

            // Authority port errors propagate unchanged.
            let ports = StubPorts {
                authority_error: Some(BusinessError::new(
                    FailureKind::Forbidden,
                    "FINANCE_ACCESS_CHANGED",
                    "Choose a current Finance assignment.",
                )),
                ..StubPorts::with(&["finance.accounting"], true)
            };
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &reader,
                    FinanceDocumentKind::Invoice,
                    "invoice-plain",
                    history,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "FINANCE_ACCESS_CHANGED");

            // Direct base grant early-returns: no capability check,
            // canSettle from the base access, all foundations read.
            let ports = StubPorts::with(&["finance.accounting"], true);
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &reader,
                FinanceDocumentKind::Invoice,
                "invoice-plain",
                history,
                false,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.accounting");
            assert!(outcome.can_settle);
            assert_eq!(ports.check_calls.load(Ordering::SeqCst), 0);
            assert_eq!(ports.last_capabilities.lock().unwrap().len(), 11);

            // Substitution: base denied, POS foundation granted and
            // the invoice-pos history plan row exists.
            let ports = StubPorts::with(&["finance.pos-posting"], false);
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &reader,
                FinanceDocumentKind::Invoice,
                "invoice-pos",
                history,
                false,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.pos-posting");
            assert!(!outcome.can_settle);
            assert_eq!(outcome.commerce_proof, None);
            assert!(ports.check_calls.load(Ordering::SeqCst) >= 1);

            // Denied: nothing granted and no substitution applies;
            // the check port's commercial denial surfaces verbatim.
            let ports = StubPorts::with(&[], false);
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &reader,
                    FinanceDocumentKind::Invoice,
                    "invoice-plain",
                    history,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "PACKAGE_REQUIRED");
            assert_eq!(
                error.message,
                "This package does not permit the requested work."
            );

            // Shadow mode: denied codes select no substitution and
            // the check observes without throwing (base passes).
            let mut ports = StubPorts::with(&[], false);
            ports.mode = Some(FinanceEnforcementMode::Shadow);
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &reader,
                FinanceDocumentKind::Invoice,
                "invoice-plain",
                history,
                false,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.accounting");
            assert!(!outcome.can_settle);

            // Strict purchase forces enforced mode without reading
            // the configured mode (TS ternary): a disabled stub
            // still runs authority and the enforced direct return.
            let mut ports = StubPorts::with(&["finance.accounting"], true);
            ports.mode = Some(FinanceEnforcementMode::Disabled);
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &reader,
                FinanceDocumentKind::Invoice,
                "invoice-plain",
                history,
                true,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.accounting");
            assert!(outcome.can_settle);
            assert_eq!(ports.mode_calls.load(Ordering::SeqCst), 0);
            assert_eq!(ports.authority_calls.load(Ordering::SeqCst), 1);

            // Strict purchase with nothing granted denies through
            // the enforced capability check despite disabled mode.
            let mut ports = StubPorts::with(&[], false);
            ports.mode = Some(FinanceEnforcementMode::Disabled);
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &reader,
                    FinanceDocumentKind::Invoice,
                    "invoice-plain",
                    history,
                    true,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "PACKAGE_REQUIRED");
            assert_eq!(ports.mode_calls.load(Ordering::SeqCst), 0);

            // Payment kinds base on finance.banking; the direct
            // grant early-returns with banking first in the read.
            let ports = StubPorts::with(&["finance.banking"], true);
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &reader,
                FinanceDocumentKind::Payment,
                "invoice-plain",
                history,
                false,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.banking");
            assert!(outcome.can_settle);
            assert_eq!(ports.check_calls.load(Ordering::SeqCst), 0);
            {
                let wanted = ports.last_capabilities.lock().unwrap();
                assert_eq!(wanted.len(), 11);
                assert_eq!(wanted[0], "finance.banking");
            }

            // Journal direct grant: the initial-stock marker read
            // misses and the base grant early-returns.
            let ports = StubPorts::with(&["finance.accounting"], false);
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &reader,
                FinanceDocumentKind::Journal,
                "invoice-plain",
                history,
                false,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.accounting");
            assert!(!outcome.can_settle);

            // Purpose selects the decision code: history granted
            // but settle-existing denied cannot take the direct
            // return for settle-existing, and canSettle still
            // reads the base access flag for history.
            let mut ports = StubPorts::with(&["finance.accounting"], true);
            ports.accesses.insert(
                "finance.accounting".to_owned(),
                FinancePurchasedAccess {
                    new_work: false,
                    settle_existing: false,
                    history: true,
                    revision: "test".into(),
                    codes: FinancePurchaseCodes {
                        new_work: "PACKAGE_REQUIRED".into(),
                        settle_existing: "PACKAGE_REQUIRED".into(),
                        history: "GRANTED".into(),
                    },
                },
            );
            let outcome = require_finance_document_history(
                &mut tx,
                &ports,
                &reader,
                FinanceDocumentKind::Invoice,
                "invoice-plain",
                history,
                false,
            )
            .await
            .unwrap();
            assert_eq!(outcome.capability, "finance.accounting");
            assert!(!outcome.can_settle);
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &reader,
                    FinanceDocumentKind::Invoice,
                    "invoice-plain",
                    FinanceCapabilityPurpose::SettleExisting,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "PACKAGE_REQUIRED");

            // Initial sales journal: authority runs first, then
            // the enforced sales capability list, then the fixed
            // owner guard answers 404 when its proof is absent.
            let ports = StubPorts::with(&[], false);
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &reader,
                    FinanceDocumentKind::Journal,
                    "journal-initial",
                    history,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "PACKAGE_REQUIRED");
            assert_eq!(ports.authority_calls.load(Ordering::SeqCst), 1);
            assert_eq!(ports.mode_calls.load(Ordering::SeqCst), 0);

            let ports = StubPorts::with(
                &[
                    "sales.orders",
                    "inventory.stock-core",
                    "finance.sales-posting",
                ],
                false,
            );
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &reader,
                    FinanceDocumentKind::Journal,
                    "journal-initial",
                    history,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "JOURNAL_NOT_FOUND");
            assert_eq!(
                error.message,
                "The original Initial Physical Stock Count journal is unavailable."
            );

            // A marked initial journal forces enforced mode even
            // when the configured mode is disabled: no disabled
            // early return and no mode read.
            let mut ports = StubPorts::with(
                &[
                    "sales.orders",
                    "inventory.stock-core",
                    "finance.sales-posting",
                ],
                false,
            );
            ports.mode = Some(FinanceEnforcementMode::Disabled);
            let error = business(
                require_finance_document_history(
                    &mut tx,
                    &ports,
                    &reader,
                    FinanceDocumentKind::Journal,
                    "journal-initial",
                    history,
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "JOURNAL_NOT_FOUND");
            assert_eq!(ports.mode_calls.load(Ordering::SeqCst), 0);
            assert_eq!(ports.authority_calls.load(Ordering::SeqCst), 1);

            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn kind_wire_spellings_match_typescript_union() {
        use FinanceDocumentKind::*;
        assert_eq!(FinanceDocumentKind::from_wire("invoice"), Some(Invoice));
        assert_eq!(FinanceDocumentKind::from_wire("journal"), Some(Journal));
        assert_eq!(FinanceDocumentKind::from_wire("payment"), Some(Payment));
        assert_eq!(FinanceDocumentKind::from_wire("refund"), Some(Refund));
        assert_eq!(
            FinanceDocumentKind::from_wire("supplier-batch"),
            Some(SupplierBatch)
        );
        for unknown in [
            "supplier_batch",
            "Invoice",
            "INVOICE",
            "",
            "invoices",
            " invoice",
        ] {
            assert_eq!(FinanceDocumentKind::from_wire(unknown), None, "{unknown:?}");
        }
        assert_eq!(SupplierBatch.base_capability(), "finance.banking");
    }

    #[test]
    fn purpose_spellings_and_granted_codes_match_typescript() {
        use FinanceCapabilityPurpose::*;
        assert_eq!(NewWork.as_str(), "new-work");
        assert_eq!(SettleExisting.as_str(), "settle-existing");
        assert_eq!(History.as_str(), "history");
        // TS compares the decision code to the exact string "GRANTED".
        let codes = FinancePurchaseCodes {
            new_work: "GRANTED".into(),
            settle_existing: "PACKAGE_REQUIRED".into(),
            history: "granted".into(),
        };
        assert!(codes.granted(NewWork));
        assert!(!codes.granted(SettleExisting));
        assert!(!codes.granted(History));
        let empty = FinancePurchaseCodes {
            new_work: String::new(),
            settle_existing: String::new(),
            history: String::new(),
        };
        assert!(!empty.granted(History));
    }

    #[test]
    fn foundations_match_typescript_order() {
        assert_eq!(
            FINANCE_DOCUMENT_FOUNDATIONS,
            [
                "finance.pos-posting",
                "finance.hotel-posting",
                "finance.asset-recognition",
                "finance.asset-disposal",
                "people.payroll",
                "finance.sales-posting",
                "finance.inventory-valuation",
                "assets.parts-costs",
                "finance.production-costing",
                "finance.service-invoice",
            ]
        );
    }

    #[test]
    fn commerce_proofs_match_typescript() {
        use FinanceDocumentKind::*;
        let both = vec![Some(CommerceProof::Ordinary), Some(CommerceProof::Retained)];
        for capability in ["finance.sales-posting", "finance.inventory-valuation"] {
            assert_eq!(commerce_proofs(Journal, capability), both, "{capability}");
            assert_eq!(commerce_proofs(Payment, capability), both, "{capability}");
            for kind in [Invoice, Refund, SupplierBatch] {
                assert_eq!(
                    commerce_proofs(kind, capability),
                    vec![None],
                    "{capability}"
                );
            }
        }
        for capability in [
            "finance.pos-posting",
            "finance.hotel-posting",
            "finance.service-invoice",
            "people.payroll",
        ] {
            for kind in [Invoice, Journal, Payment, Refund, SupplierBatch] {
                assert_eq!(
                    commerce_proofs(kind, capability),
                    vec![None],
                    "{capability}"
                );
            }
        }
    }

    #[test]
    fn document_history_kind_matches_typescript_for_every_combination() {
        use FinanceDocumentKind::*;
        // Expected plan kinds in [Invoice, Journal, Payment, Refund,
        // SupplierBatch] order for the default (non-ordinary) proof,
        // transcribed from `documentHistoryKind` in
        // `document-purchases.ts`.
        let defaults: &[(&str, [&str; 5])] = &[
            (
                "finance.service-invoice",
                [
                    "finance_rd_document_history_invoice_service",
                    "finance_rd_document_history_journal_service",
                    "finance_rd_document_history_payment_service",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.sales-posting",
                [
                    "finance_rd_document_history_invoice_sales",
                    "finance_rd_document_history_journal_sales_default",
                    "finance_rd_document_history_payment_sales_default",
                    "finance_rd_document_history_refund_sales",
                    "finance_rd_document_history_supplier_batch_sales",
                ],
            ),
            (
                "finance.inventory-valuation",
                [
                    "finance_rd_document_history_invoice_inventory",
                    "finance_rd_document_history_journal_inventory_default",
                    "finance_rd_document_history_payment_inventory_default",
                    "finance_rd_document_history_refund_inventory",
                    "finance_rd_document_history_supplier_batch_inventory",
                ],
            ),
            (
                "assets.parts-costs",
                [
                    "finance_rd_document_history_invoice_false",
                    "finance_rd_document_history_journal_assets",
                    "finance_rd_document_history_payment_false",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.production-costing",
                [
                    "finance_rd_document_history_invoice_false",
                    "finance_rd_document_history_journal_production_costing",
                    "finance_rd_document_history_payment_false",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.pos-posting",
                [
                    "finance_rd_document_history_invoice_pos",
                    "finance_rd_document_history_journal_pos",
                    "finance_rd_document_history_payment_pos",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.hotel-posting",
                [
                    "finance_rd_document_history_invoice_hotel",
                    "finance_rd_document_history_journal_hotel",
                    "finance_rd_document_history_payment_hotel",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.asset-recognition",
                [
                    "finance_rd_document_history_invoice_false",
                    "finance_rd_document_history_journal_asset_recognition",
                    "finance_rd_document_history_payment_false",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.asset-disposal",
                [
                    "finance_rd_document_history_invoice_false",
                    "finance_rd_document_history_journal_asset_disposal",
                    "finance_rd_document_history_payment_false",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "people.payroll",
                [
                    "finance_rd_document_history_invoice_false",
                    "finance_rd_document_history_journal_payroll",
                    "finance_rd_document_history_payment_false",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.accounting",
                [
                    "finance_rd_document_history_invoice_false",
                    "finance_rd_document_history_journal_payroll",
                    "finance_rd_document_history_payment_false",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
            (
                "finance.unknown",
                [
                    "finance_rd_document_history_invoice_false",
                    "finance_rd_document_history_journal_payroll",
                    "finance_rd_document_history_payment_false",
                    "finance_rd_document_history_refund_false",
                    "finance_rd_document_history_supplier_batch_false",
                ],
            ),
        ];
        let kinds = [Invoice, Journal, Payment, Refund, SupplierBatch];
        for (capability, expected) in defaults {
            for (kind, want) in kinds.iter().zip(expected.iter()) {
                assert_eq!(
                    document_history_kind(*kind, capability, None),
                    *want,
                    "{capability} {kind:?} default"
                );
                assert_eq!(
                    document_history_kind(*kind, capability, Some(CommerceProof::Retained)),
                    *want,
                    "{capability} {kind:?} retained"
                );
                let ordinary_overridden = matches!(
                    *capability,
                    "finance.sales-posting" | "finance.inventory-valuation"
                ) && matches!(*kind, Journal | Payment);
                if !ordinary_overridden {
                    assert_eq!(
                        document_history_kind(*kind, capability, Some(CommerceProof::Ordinary)),
                        *want,
                        "{capability} {kind:?} ordinary"
                    );
                }
            }
        }
        assert_eq!(
            document_history_kind(
                Journal,
                "finance.sales-posting",
                Some(CommerceProof::Ordinary)
            ),
            "finance_rd_document_history_journal_sales_ordinary"
        );
        assert_eq!(
            document_history_kind(
                Payment,
                "finance.sales-posting",
                Some(CommerceProof::Ordinary)
            ),
            "finance_rd_document_history_payment_sales_ordinary"
        );
        assert_eq!(
            document_history_kind(
                Journal,
                "finance.inventory-valuation",
                Some(CommerceProof::Ordinary)
            ),
            "finance_rd_document_history_journal_inventory_ordinary"
        );
        assert_eq!(
            document_history_kind(
                Payment,
                "finance.inventory-valuation",
                Some(CommerceProof::Ordinary)
            ),
            "finance_rd_document_history_payment_inventory_ordinary"
        );
    }

    #[test]
    fn gate_plan_sql_renumbers_every_registered_statement() {
        use FinanceDocumentKind::*;
        let mut kinds: std::collections::BTreeSet<&'static str> = Default::default();
        for kind in [Invoice, Journal, Payment, Refund, SupplierBatch] {
            for capability in FINANCE_DOCUMENT_FOUNDATIONS
                .iter()
                .copied()
                .chain(["finance.accounting", "finance.banking"])
            {
                for proof in [
                    None,
                    Some(CommerceProof::Ordinary),
                    Some(CommerceProof::Retained),
                ] {
                    kinds.insert(document_history_kind(kind, capability, proof));
                }
            }
        }
        kinds.extend([
            FINANCE_RD_DOCUMENT_INITIAL_STOCK_MARKED,
            FINANCE_RD_SERVICE_INITIAL_STOCK_JOURNAL_MARKED,
            FINANCE_RD_POS_INITIAL_STOCK_JOURNAL_MARKED,
            FINANCE_RD_MANUFACTURING_INITIAL_STOCK_JOURNAL_MARKED,
            FINANCE_RD_DOCUMENT_SERVICE_STOCK_GUARD,
            FINANCE_RD_DOCUMENT_POS_STOCK_GUARD,
            FINANCE_RD_DOCUMENT_MANUFACTURING_STOCK_GUARD,
            FINANCE_RD_DOCUMENT_SALES_STOCK_GUARD,
            FINANCE_RD_DOCUMENT_SERVICE_PARTS_JOURNAL,
        ]);
        assert!(kinds.len() >= 40, "plan census shrank: {}", kinds.len());
        for kind in kinds {
            let statement =
                read_statement(kind).unwrap_or_else(|| panic!("{kind} must be registered"));
            assert_eq!(statement.bind_count, 2, "{kind}");
            let sql = plan_sql(kind);
            assert!(
                !sql.contains('?'),
                "{kind} keeps an unrenumbered placeholder"
            );
            assert!(
                sql.contains("$1") && sql.contains("$2"),
                "{kind} renumbering"
            );
            assert!(!sql.contains("$3"), "{kind} renumbering");
        }
    }

    #[test]
    fn actor_permission_check_is_exact_match() {
        assert!(actor(&["finance.read"]).has_permission("finance.read"));
        assert!(!actor(&["finance.read"]).has_permission("finance.write"));
        assert!(!actor(&[]).has_permission("finance.read"));
        assert!(!actor(&["finance.read "]).has_permission("finance.read"));
    }
}
