//! Owner-local PG port of the Finance attachment purchase scope
//! witness: exact Rust port of `financeAttachmentPurchaseScopes`
//! and `authorizeFinanceAttachmentPurchase`
//! (`adapters/attachment-purchases.ts`), the post-scope purchase
//! witness the Files adapter runs after its content-authority
//! policy for Finance targets (notably `supplier_bill` and
//! `invoice_payment`).
//!
//! Order is verbatim TypeScript: initial-journal detection and
//! the disabled-mode bypass come first; journal/payment/refund/
//! supplier-batch targets resolve through the landed
//! document-history gate (`require_finance_document_history`),
//! with the supplier-batch image witness read after the gate;
//! `supplier_bill`/`invoice_payment` fall back to that gate only
//! when the base capability code is not granted, and only a
//! sales/inventory/service substitution replaces the scope;
//! `finance_tax_identity` and `finance_asset` pick the first
//! granted capability from their candidate lists; group targets
//! append their registered group company scopes. The authorize
//! witness then re-runs current authority and checks every scope
//! (`history` for reads, the scope's own purpose otherwise,
//! enforced when the scope is strict).
//!
//! Cross-owner pieces arrive through
//! [`FinanceAttachmentPurchasePorts`] (which extends the landed
//! document-history ports): Commercial purchased-access reads and
//! checks, package mode, current-authority guards, and the
//! Finance reference-capability list. Defaults fail loud; nothing
//! invents a purchase or authority outcome. Group purchase
//! sources are owner-local registered plan reads executed here
//! verbatim. This module does not implement the command-boundary
//! lock/batch witness (`financeAttachmentCommandBoundary`), which
//! stays composition's locus.
use crate::adapters::document_history::{
    CommerceProof, FinanceCapabilityPurpose, FinanceDocumentHistoryActor,
    FinanceDocumentHistoryPorts, FinanceDocumentKind, FinanceEnforcementMode,
    require_finance_document_history,
};
use crate::adapters::native_finance_read_sql::{
    FINANCE_RD_DOCUMENT_INITIAL_STOCK_MARKED, FINANCE_RD_GROUP_EDITION_CONTENT,
    FINANCE_RD_GROUP_ENTITY_IDS, FINANCE_RD_GROUP_PURCHASE_ACQUISITION_ROW,
    FINANCE_RD_GROUP_PURCHASE_INTERCOMPANY_COMPANIES, FINANCE_RD_GROUP_PURCHASE_OWNERSHIP_ROW,
    FINANCE_RD_GROUP_PURCHASE_PAIR_COMPANIES, RD_SUPPLIER_BATCH_IMAGE, read_statement,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Actor projection for the purchase witness: the landed
/// document-history actor plus the Holding identity the group
/// purchase plans bind. Composition maps its retained
/// selected-work actor onto both fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceAttachmentPurchaseActor {
    pub holding_id: String,
    pub history: FinanceDocumentHistoryActor,
}

impl FinanceAttachmentPurchaseActor {
    pub fn company_id(&self) -> &str {
        &self.history.company_id
    }
}

/// Document scope carried by substituted purchase scopes
/// (TypeScript `document:{kind,id,commerceProof}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceAttachmentDocumentScope {
    pub kind: FinanceDocumentKind,
    pub id: String,
    pub commerce_proof: Option<CommerceProof>,
}

/// One purchase scope (TypeScript `FinanceAttachmentPurchase`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceAttachmentPurchaseScope {
    pub company_id: String,
    pub capability: String,
    pub purpose: FinanceCapabilityPurpose,
    pub actor: Option<FinanceAttachmentPurchaseActor>,
    pub document: Option<FinanceAttachmentDocumentScope>,
    pub supplier_batch_witness: Option<String>,
    pub strict_purchase: bool,
}

/// Attachment operation for the authorize witness (TypeScript
/// `AttachmentOperation` wire spellings).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceAttachmentOperation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl FinanceAttachmentOperation {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }

    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }
}

const ADVANCED_TARGETS: [&str; 9] = [
    "finance_book_adjustment",
    "finance_instrument",
    "finance_instrument_run",
    "finance_group_report",
    "finance_ownership_interest",
    "finance_acquisition",
    "finance_intercompany_pair",
    "finance_lease",
    "finance_loan",
];
const BANKING_TARGETS: [&str; 7] = [
    "finance_bank_match_group",
    "finance_bank_statement",
    "finance_bank_transaction",
    "finance_payment",
    "finance_refund_obligation",
    "finance_supplier_batch",
    "invoice_payment",
];
const ACCOUNTING_TARGETS: [&str; 15] = [
    "finance_billing_correction",
    "finance_business_bill",
    "finance_plan_edition",
    "finance_book_rule",
    "finance_collection_case",
    "finance_business_contract",
    "finance_recognition_run",
    "finance_asset_policy",
    "finance_asset_policy_run",
    "finance_journal",
    "finance_accrual_schedule",
    "finance_asset",
    "finance_tax_identity",
    "finance_revenue_contract",
    "supplier_bill",
];

/// Base capability per Files target type (TypeScript
/// `financeAttachmentCapability`), in TS precedence order —
/// note `finance_collection_case` resolves to
/// `finance.receivables` before the accounting set, and the
/// accounting set above therefore never wins for it.
pub fn finance_attachment_capability(target_type: &str) -> Option<&'static str> {
    if ADVANCED_TARGETS.contains(&target_type) {
        Some("finance.advanced")
    } else if BANKING_TARGETS.contains(&target_type) {
        Some("finance.banking")
    } else if target_type == "finance_period" {
        Some("finance.close")
    } else if target_type == "finance_collection_case" {
        Some("finance.receivables")
    } else if ACCOUNTING_TARGETS.contains(&target_type) {
        Some("finance.accounting")
    } else {
        None
    }
}

fn purchase_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ATTACHMENT_PURCHASE_UNAVAILABLE",
        "The Finance attachment purchase gate is unavailable.",
    )
}

/// Ports bound by composition on top of the landed
/// document-history ports. The reference-capability list
/// (`financeReferenceCapabilities`: `finance.accounting` plus
/// every `finance.*` capability included by a Commercial package
/// definition) is Commercial catalogue data — finance takes no
/// Commercial dependency here, so composition supplies it; the
/// default fails loud rather than guessing the list.
pub trait FinanceAttachmentPurchasePorts: FinanceDocumentHistoryPorts {
    fn finance_reference_capabilities(&self) -> Result<Vec<&'static str>, BusinessError> {
        Err(purchase_unavailable())
    }
}

fn plan_sql(kind: &str) -> String {
    let statement = read_statement(kind)
        .expect("finance attachment purchase read statement must be registered");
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

async fn plan_scalar_text(
    c: &mut PgConnection,
    kind: &str,
    binds: &[&str],
) -> TxResult<Option<String>> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(plan_sql(kind)));
    for bind in binds {
        query = query.bind(*bind);
    }
    let row = query.fetch_optional(&mut *c).await?;
    Ok(row.and_then(|row| {
        row.try_get::<Option<String>, _>(0)
            .ok()
            .flatten()
            .filter(|value| !value.is_empty())
    }))
}

/// Dedupe-preserving company scope projection
/// (`groupCompanyPurchases`): non-empty strings, first-seen order,
/// always `finance.accounting` at `history` purpose, no actor.
fn group_company_scopes(companies: &[String]) -> Vec<FinanceAttachmentPurchaseScope> {
    let mut seen: Vec<&str> = Vec::new();
    let mut scopes = Vec::new();
    for company in companies {
        if company.is_empty() || seen.contains(&company.as_str()) {
            continue;
        }
        seen.push(company);
        scopes.push(FinanceAttachmentPurchaseScope {
            company_id: company.clone(),
            capability: "finance.accounting".to_owned(),
            purpose: FinanceCapabilityPurpose::History,
            actor: None,
            document: None,
            supplier_batch_witness: None,
            strict_purchase: false,
        });
    }
    scopes
}

/// Parse a retained group edition's company sources (TS
/// `groupEditionPurchases` validation): at least two entities,
/// every `companyId` a non-empty string, else
/// `409 GROUP_PURCHASE_SOURCE_INVALID`. Malformed JSON is mapped
/// to the same invalid-source denial.
fn parse_group_edition_companies(content_json: &str) -> Result<Vec<String>, BusinessError> {
    let invalid = || {
        BusinessError::new(
            FailureKind::Conflict,
            "GROUP_PURCHASE_SOURCE_INVALID",
            "The retained edition's Company sources are invalid.",
        )
    };
    let value: serde_json::Value = serde_json::from_str(content_json).map_err(|_| invalid())?;
    let entities = value
        .get("entities")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(invalid)?;
    if entities.len() < 2 {
        return Err(invalid());
    }
    let mut companies = Vec::new();
    for entity in entities {
        match entity.get("companyId").and_then(serde_json::Value::as_str) {
            Some(company_id) if !company_id.is_empty() => companies.push(company_id.to_owned()),
            _ => return Err(invalid()),
        }
    }
    Ok(companies)
}

async fn group_edition_purchases(
    c: &mut PgConnection,
    actor: &FinanceAttachmentPurchaseActor,
    id: &str,
) -> TxResult<Vec<FinanceAttachmentPurchaseScope>> {
    let content = plan_scalar_text(
        c,
        FINANCE_RD_GROUP_EDITION_CONTENT,
        &[id, &actor.holding_id, actor.company_id()],
    )
    .await?;
    let Some(content) = content else {
        return Ok(Vec::new());
    };
    let companies = parse_group_edition_companies(&content)?;
    Ok(group_company_scopes(&companies))
}

async fn registered_group_purchases(
    c: &mut PgConnection,
    actor: &FinanceAttachmentPurchaseActor,
    entity_ids: &[String],
) -> TxResult<Vec<FinanceAttachmentPurchaseScope>> {
    let joined = entity_ids.join(",");
    let rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(FINANCE_RD_GROUP_ENTITY_IDS)))
        .bind(&actor.holding_id)
        .bind(&joined)
        .fetch_all(&mut *c)
        .await?;
    let companies = rows
        .iter()
        .map(|row| {
            row.try_get::<Option<String>, _>("company_id")
                .ok()
                .flatten()
                .unwrap_or_default()
        })
        .collect::<Vec<_>>();
    Ok(group_company_scopes(&companies))
}

async fn group_record_purchases(
    c: &mut PgConnection,
    actor: &FinanceAttachmentPurchaseActor,
    target_type: &str,
    id: &str,
) -> TxResult<Vec<FinanceAttachmentPurchaseScope>> {
    match target_type {
        "finance_ownership_interest" | "finance_acquisition" => {
            let kind = if target_type == "finance_ownership_interest" {
                FINANCE_RD_GROUP_PURCHASE_OWNERSHIP_ROW
            } else {
                FINANCE_RD_GROUP_PURCHASE_ACQUISITION_ROW
            };
            let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(kind)))
                .bind(id)
                .bind(&actor.holding_id)
                .bind(actor.company_id())
                .fetch_optional(&mut *c)
                .await?;
            let Some(row) = row else {
                return Ok(Vec::new());
            };
            let investor: String = row.try_get("investor_entity_id").unwrap_or_default();
            let investee: String = row.try_get("investee_entity_id").unwrap_or_default();
            registered_group_purchases(c, actor, &[investor, investee]).await
        }
        "finance_intercompany_pair" => {
            let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
                FINANCE_RD_GROUP_PURCHASE_PAIR_COMPANIES,
            )))
            .bind(id)
            .bind(&actor.holding_id)
            .fetch_optional(&mut *c)
            .await?;
            let Some(row) = row else {
                return Ok(Vec::new());
            };
            let source: String = row.try_get("source_company_id").unwrap_or_default();
            let target: String = row.try_get("target_company_id").unwrap_or_default();
            Ok(group_company_scopes(&[source, target]))
        }
        _ => Ok(Vec::new()),
    }
}

fn scope_for(
    actor: &FinanceAttachmentPurchaseActor,
    capability: impl Into<String>,
    purpose: FinanceCapabilityPurpose,
    document: Option<FinanceAttachmentDocumentScope>,
    supplier_batch_witness: Option<String>,
    strict_purchase: bool,
) -> FinanceAttachmentPurchaseScope {
    FinanceAttachmentPurchaseScope {
        company_id: actor.company_id().to_owned(),
        capability: capability.into(),
        purpose,
        actor: Some(actor.clone()),
        document,
        supplier_batch_witness,
        strict_purchase,
    }
}

/// Resolve purchase scopes for one Files attachment target in
/// exact TypeScript `financeAttachmentPurchaseScopes` order.
/// `purpose` defaults to `settle-existing` at TS call sites that
/// pass an operation-derived purpose (the authorize witness
/// passes `history` for reads).
pub async fn finance_attachment_purchase_scopes<P: FinanceAttachmentPurchasePorts>(
    c: &mut PgConnection,
    ports: &P,
    actor: &FinanceAttachmentPurchaseActor,
    target_type: &str,
    target_id: &str,
    purpose: FinanceCapabilityPurpose,
) -> TxResult<Vec<FinanceAttachmentPurchaseScope>> {
    let Some(mut capability) = finance_attachment_capability(target_type) else {
        return Ok(Vec::new());
    };
    let initial = target_type == "finance_journal"
        && plan_exists(
            c,
            FINANCE_RD_DOCUMENT_INITIAL_STOCK_MARKED,
            target_id,
            actor.company_id(),
        )
        .await?;
    if ports.enforcement_mode(c, actor.company_id()).await? == FinanceEnforcementMode::Disabled
        && !initial
    {
        return Ok(Vec::new());
    }

    if matches!(
        target_type,
        "finance_journal"
            | "finance_payment"
            | "finance_refund_obligation"
            | "finance_supplier_batch"
    ) {
        let kind = match target_type {
            "finance_journal" => FinanceDocumentKind::Journal,
            "finance_refund_obligation" => FinanceDocumentKind::Refund,
            "finance_supplier_batch" => FinanceDocumentKind::SupplierBatch,
            _ => FinanceDocumentKind::Payment,
        };
        let access = require_finance_document_history(
            c,
            ports,
            &actor.history,
            kind,
            target_id,
            purpose,
            false,
        )
        .await?;
        let supplier_batch_witness = if kind == FinanceDocumentKind::SupplierBatch {
            plan_scalar_text(c, RD_SUPPLIER_BATCH_IMAGE, &[target_id, actor.company_id()]).await?
        } else {
            None
        };
        let mut scopes = vec![scope_for(
            actor,
            access.capability,
            purpose,
            Some(FinanceAttachmentDocumentScope {
                kind,
                id: target_id.to_owned(),
                commerce_proof: access.commerce_proof,
            }),
            supplier_batch_witness,
            initial,
        )];
        for extra in access.additional_capabilities {
            scopes.push(scope_for(actor, extra, purpose, None, None, initial));
        }
        return Ok(scopes);
    }

    if target_type == "supplier_bill" || target_type == "invoice_payment" {
        let mode = ports.enforcement_mode(c, actor.company_id()).await?;
        let caps = [capability];
        let purchased = ports
            .read_purchased_accesses(c, mode, actor.company_id(), &caps)
            .await?;
        let base_granted = purchased
            .get(capability)
            .is_some_and(|access| access.codes.granted(purpose));
        if !base_granted {
            let access = require_finance_document_history(
                c,
                ports,
                &actor.history,
                FinanceDocumentKind::Invoice,
                target_id,
                purpose,
                false,
            )
            .await?;
            if matches!(
                access.capability,
                "finance.sales-posting" | "finance.inventory-valuation" | "finance.service-invoice"
            ) {
                let mut scopes = vec![scope_for(
                    actor,
                    access.capability,
                    purpose,
                    Some(FinanceAttachmentDocumentScope {
                        kind: FinanceDocumentKind::Invoice,
                        id: target_id.to_owned(),
                        commerce_proof: access.commerce_proof,
                    }),
                    None,
                    false,
                )];
                for extra in access.additional_capabilities {
                    scopes.push(scope_for(actor, extra, purpose, None, None, false));
                }
                return Ok(scopes);
            }
        }
    }

    if target_type == "finance_tax_identity" {
        let mode = ports.enforcement_mode(c, actor.company_id()).await?;
        let references = ports.finance_reference_capabilities()?;
        let accesses = ports
            .read_purchased_accesses(c, mode, actor.company_id(), &references)
            .await?;
        for candidate in &references {
            if accesses
                .get(*candidate)
                .is_some_and(|access| access.codes.granted(purpose))
            {
                capability = candidate;
                break;
            }
        }
    }

    if target_type == "finance_asset" {
        let mode = ports.enforcement_mode(c, actor.company_id()).await?;
        let candidates: [&'static str; 3] = [
            "finance.accounting",
            "finance.asset-recognition",
            "finance.asset-disposal",
        ];
        let accesses = ports
            .read_purchased_accesses(c, mode, actor.company_id(), &candidates)
            .await?;
        for candidate in candidates {
            if accesses
                .get(candidate)
                .is_some_and(|access| access.codes.granted(purpose))
            {
                capability = candidate;
                break;
            }
        }
    }

    let source = match target_type {
        "finance_group_report" => group_edition_purchases(c, actor, target_id).await?,
        "finance_ownership_interest" | "finance_acquisition" | "finance_intercompany_pair" => {
            group_record_purchases(c, actor, target_type, target_id).await?
        }
        _ => Vec::new(),
    };
    let mut scopes = vec![scope_for(actor, capability, purpose, None, None, false)];
    scopes.extend(source);
    Ok(scopes)
}

/// Authorize one Files attachment target's Finance purchase
/// witness in exact TypeScript `authorizeFinanceAttachmentPurchase`
/// order: resolve scopes (purpose `history` for reads, otherwise
/// `settle-existing`), no-op when empty, re-run current authority
/// (pure `finance.read` then the bound authority port), then
/// check every scope (enforced when strict, the scope's own
/// purpose except reads which always check `history`).
pub async fn authorize_finance_attachment_purchase<P: FinanceAttachmentPurchasePorts>(
    c: &mut PgConnection,
    ports: &P,
    actor: &FinanceAttachmentPurchaseActor,
    target_type: &str,
    target_id: &str,
    operation: FinanceAttachmentOperation,
) -> TxResult<()> {
    let purpose = if operation.is_read() {
        FinanceCapabilityPurpose::History
    } else {
        FinanceCapabilityPurpose::SettleExisting
    };
    let scopes =
        finance_attachment_purchase_scopes(c, ports, actor, target_type, target_id, purpose)
            .await?;
    if scopes.is_empty() {
        return Ok(());
    }
    let mode = ports.enforcement_mode(c, actor.company_id()).await?;
    if !actor.history.has_permission("finance.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    ports.require_current_authority(c, &actor.history).await?;
    for scope in &scopes {
        ports
            .check_purchased_capability(
                c,
                if scope.strict_purchase {
                    FinanceEnforcementMode::Enforced
                } else {
                    mode
                },
                &scope.company_id,
                &scope.capability,
                if operation.is_read() {
                    FinanceCapabilityPurpose::History
                } else {
                    scope.purpose
                },
            )
            .await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::document_history::{FinancePurchaseCodes, FinancePurchasedAccess};
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::collections::BTreeMap;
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

    #[derive(Default)]
    struct StubPorts {
        mode: Option<FinanceEnforcementMode>,
        accesses: BTreeMap<String, FinancePurchasedAccess>,
        authority_error: Option<BusinessError>,
        references: Vec<&'static str>,
        authority_calls: AtomicUsize,
        check_calls: AtomicUsize,
        access_calls: AtomicUsize,
    }

    impl StubPorts {
        fn with(granted: &[&str]) -> Self {
            let mut accesses = BTreeMap::new();
            for capability in granted {
                accesses.insert((*capability).to_owned(), access(true, true));
            }
            Self {
                mode: Some(FinanceEnforcementMode::Enforced),
                accesses,
                references: vec![
                    "finance.accounting",
                    "finance.receivables",
                    "finance.advanced",
                ],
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
            Box::pin(async move { Ok(self.mode.unwrap_or(FinanceEnforcementMode::Enforced)) })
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

    impl FinanceAttachmentPurchasePorts for StubPorts {
        fn finance_reference_capabilities(&self) -> Result<Vec<&'static str>, BusinessError> {
            Ok(self.references.clone())
        }
    }

    struct DefaultPorts;

    impl FinanceDocumentHistoryPorts for DefaultPorts {}

    impl FinanceAttachmentPurchasePorts for DefaultPorts {}

    fn actor(permissions: &[&str]) -> FinanceAttachmentPurchaseActor {
        FinanceAttachmentPurchaseActor {
            holding_id: "holding-1".into(),
            history: FinanceDocumentHistoryActor {
                user_id: "user-1".into(),
                company_id: "company".into(),
                assignment_id: "assignment-1".into(),
                role: "accountant".into(),
                branch_id: None,
                department_id: None,
                permissions: permissions.iter().map(|value| value.to_string()).collect(),
            },
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn capability_mapping_and_group_edition_parsing_match_typescript() {
        assert_eq!(
            finance_attachment_capability("finance_lease"),
            Some("finance.advanced")
        );
        assert_eq!(
            finance_attachment_capability("invoice_payment"),
            Some("finance.banking")
        );
        assert_eq!(
            finance_attachment_capability("finance_payment"),
            Some("finance.banking")
        );
        assert_eq!(
            finance_attachment_capability("finance_period"),
            Some("finance.close")
        );
        // Collection case resolves to receivables before the accounting set.
        assert_eq!(
            finance_attachment_capability("finance_collection_case"),
            Some("finance.receivables")
        );
        assert_eq!(
            finance_attachment_capability("supplier_bill"),
            Some("finance.accounting")
        );
        assert_eq!(
            finance_attachment_capability("finance_journal"),
            Some("finance.accounting")
        );
        assert_eq!(finance_attachment_capability("dashboard"), None);

        let companies = parse_group_edition_companies(
            r#"{"entities":[{"companyId":"c2"},{"companyId":"c1"},{"companyId":"c2"}]}"#,
        )
        .unwrap();
        assert_eq!(
            companies,
            vec!["c2".to_owned(), "c1".to_owned(), "c2".to_owned()]
        );
        let scopes = group_company_scopes(&companies);
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].company_id, "c2");
        assert_eq!(scopes[0].capability, "finance.accounting");
        assert_eq!(scopes[0].purpose, FinanceCapabilityPurpose::History);
        assert!(scopes[0].actor.is_none());

        for invalid in [
            r#"{"entities":[{"companyId":"only-one"}]}"#,
            r#"{"entities":[{"companyId":"c"},{"companyId":""}]}"#,
            r#"{"entities":[{"companyId":"c"},{"other":1}]}"#,
            r#"{}"#,
            "not-json",
        ] {
            let error = parse_group_edition_companies(invalid).unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict, "{invalid}");
            assert_eq!(error.code, "GROUP_PURCHASE_SOURCE_INVALID");
            assert_eq!(
                error.message,
                "The retained edition's Company sources are invalid."
            );
        }

        // Unbound reference-capability port fails loud.
        let error = DefaultPorts.finance_reference_capabilities().unwrap_err();
        assert_eq!(error.code, "FINANCE_ATTACHMENT_PURCHASE_UNAVAILABLE");

        assert!(FinanceAttachmentOperation::Read.is_read());
        assert_eq!(
            FinanceAttachmentOperation::from_wire("revoke-history"),
            Some(FinanceAttachmentOperation::RevokeHistory)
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
             ('acct-cash','chart-1','company','1000','Cash','asset',NULL,'THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at) VALUES \
             ('invoice-plain','company','party-1','payable','INV-1','2026-01-10','2026-02-10','THB',10000,10000,0,'acct-rev','acct-cash','posted',3,'creator-user',1,1),\
             ('invoice-sales','company','party-1','receivable','INV-2','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev','posted',1,'creator-user',1,1);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES ('company','company','company','Company',NULL,'company',NULL,'active'),('branch','branch','branch','Branch','company','company',NULL,'active');\
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at) VALUES \
             ('sales-order','company','branch','sales','SO-1','party-1','THB','2026-01-01','2026-02-01','','confirmed',20000,0,1,'fixture',0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,invoice_id,version) VALUES \
             ('fulfillment-1','sales-order','F-1','2026-01-02','fixture',0,'invoice-sales',1);\
             INSERT INTO finance_supplier_batches(id,company_id,currency,bank_account_id,planned_date,created_by,created_at,updated_at) VALUES \
             ('batch-1','company','THB','acct-cash','2026-12-01','user-2',1,1);\
             INSERT INTO finance_group_entities(id,holding_id,company_id,reporting_name,functional_currency,status,created_at) VALUES \
             ('entity-a','holding-1','company-a','Company A','THB','active',1),\
             ('entity-b','holding-1','company-b','Company B','THB','active',1);\
             INSERT INTO finance_ownership_interests(id,holding_id,company_id,parent_id,investor_entity_id,investee_entity_id,accounting_method,ownership_bps,voting_bps,control_assessment,effective_from,effective_to,created_by,created_at,updated_at,source_hash,source_json,reason) VALUES \
             ('ownership-1','holding-1','company',NULL,'entity-a','entity-b','subsidiary',6000,6000,'controls','2026-01-01',NULL,'fixture',0,0,'hash','{}','reason');\
             INSERT INTO finance_acquisitions(id,holding_id,company_id,ownership_id,investee_entity_id,acquisition_date,currency,consideration_minor,previous_interest_minor,nci_measurement,nci_minor,identifiable_net_assets_minor,deferred_tax_minor,goodwill_minor,bargain_purchase_minor,cgu_reference,calculation_run_id,created_by,created_at,updated_at,source_hash,source_json,reason,parent_id,parent_version) VALUES \
             ('acquisition-1','holding-1','company','ownership-1','entity-b','2026-01-01','THB',1000,0,'proportionate',0,1000,0,0,0,NULL,NULL,'fixture',0,0,'hash','{}','reason',NULL,NULL);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES ('period-1','company','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,posted_by,created_by,created_at,updated_at) VALUES \
             ('journal-src','company','chart-1','period-1','J-S','2026-01-15','THB','manual','posted','poster','creator',1,1),\
             ('journal-tgt','company','chart-1','period-1','J-T','2026-01-15','THB','manual','posted','poster','creator',1,1);\
             INSERT INTO finance_intercompany_document_pairs(id,holding_id,company_id,reference,source_company_id,source_journal_id,source_account_id,target_company_id,target_journal_id,target_account_id,currency,amount_minor,source_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
             ('pair-1','holding-1','company','REF-1','company-a','journal-src','acct-ar','company-b','journal-tgt','acct-rev','THB',1000,'{}','hash','fixture','reason',0,0);\
             INSERT INTO finance_group_report_editions(id,holding_id,company_id,root_id,edition,start_date,end_date,currency,status,content_json,source_json,result_json,source_hash,export_content,export_sha256,prepared_by,reason,created_at,updated_at) VALUES \
             ('group-1','holding-1','company','group-root',1,'2026-01-01','2026-01-31','THB','draft','{\"entities\":[{\"companyId\":\"company\"},{\"companyId\":\"company-2\"},{\"companyId\":\"company\"}]}','{}','{}','hash-group','','hash','maker-a','Prepare',1,3000);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn purchase_scopes_and_authorize_witness_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let reader = actor(&["finance.read"]);

            // Disabled mode: no scopes, authorize is a no-op.
            let mut ports = StubPorts::with(&["finance.banking"]);
            ports.mode = Some(FinanceEnforcementMode::Disabled);
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "invoice_payment",
                "invoice-plain",
                FinanceCapabilityPurpose::History,
            )
            .await
            .unwrap();
            assert!(scopes.is_empty());
            authorize_finance_attachment_purchase(
                &mut tx,
                &ports,
                &reader,
                "invoice_payment",
                "invoice-plain",
                FinanceAttachmentOperation::Read,
            )
            .await
            .unwrap();
            assert_eq!(ports.authority_calls.load(Ordering::SeqCst), 0);

            // Direct grant: banking scope, no document; authorize
            // rechecks authority then checks the scope.
            let ports = StubPorts::with(&["finance.banking"]);
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "invoice_payment",
                "invoice-plain",
                FinanceCapabilityPurpose::History,
            )
            .await
            .unwrap();
            assert_eq!(scopes.len(), 1);
            assert_eq!(scopes[0].capability, "finance.banking");
            assert!(scopes[0].document.is_none());
            authorize_finance_attachment_purchase(
                &mut tx,
                &ports,
                &reader,
                "invoice_payment",
                "invoice-plain",
                FinanceAttachmentOperation::Read,
            )
            .await
            .unwrap();
            assert_eq!(ports.authority_calls.load(Ordering::SeqCst), 1);
            assert!(ports.check_calls.load(Ordering::SeqCst) >= 1);

            // Substitution: banking denied for settle-existing,
            // sales-posting granted with a real sales history row.
            let ports = StubPorts::with(&["finance.sales-posting"]);
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "invoice_payment",
                "invoice-sales",
                FinanceCapabilityPurpose::SettleExisting,
            )
            .await
            .unwrap();
            assert_eq!(scopes.len(), 1);
            assert_eq!(scopes[0].capability, "finance.sales-posting");
            let document = scopes[0].document.as_ref().unwrap();
            assert_eq!(document.kind, FinanceDocumentKind::Invoice);
            assert_eq!(document.id, "invoice-sales");
            assert_eq!(document.commerce_proof, None);

            // Denied: nothing granted; the gate's check denial
            // surfaces verbatim from authorize.
            let ports = StubPorts::with(&[]);
            let error = business(
                authorize_finance_attachment_purchase(
                    &mut tx,
                    &ports,
                    &reader,
                    "invoice_payment",
                    "invoice-plain",
                    FinanceAttachmentOperation::Bind,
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

            // Current-authority recheck failure: scopes resolve,
            // then the authority port error propagates and no
            // capability check runs.
            let ports = StubPorts {
                authority_error: Some(BusinessError::new(
                    FailureKind::Forbidden,
                    "FINANCE_ACCESS_CHANGED",
                    "Choose a current Finance assignment.",
                )),
                ..StubPorts::with(&["finance.banking"])
            };
            let error = business(
                authorize_finance_attachment_purchase(
                    &mut tx,
                    &ports,
                    &reader,
                    "invoice_payment",
                    "invoice-plain",
                    FinanceAttachmentOperation::Read,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "FINANCE_ACCESS_CHANGED");
            assert_eq!(ports.check_calls.load(Ordering::SeqCst), 0);

            // Supplier batch: document scope carries the image witness.
            let ports = StubPorts::with(&["finance.banking"]);
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "finance_supplier_batch",
                "batch-1",
                FinanceCapabilityPurpose::History,
            )
            .await
            .unwrap();
            assert_eq!(
                scopes[0].document.as_ref().unwrap().kind,
                FinanceDocumentKind::SupplierBatch
            );
            assert!(
                scopes[0]
                    .supplier_batch_witness
                    .as_deref()
                    .is_some_and(|value| !value.is_empty())
            );

            // Tax identity picks the first granted reference capability.
            let ports = StubPorts::with(&["finance.receivables"]);
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "finance_tax_identity",
                "identity-1",
                FinanceCapabilityPurpose::History,
            )
            .await
            .unwrap();
            assert_eq!(scopes[0].capability, "finance.receivables");

            // Group edition appends deduped company scopes after the base.
            let ports = StubPorts::with(&["finance.advanced"]);
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "finance_group_report",
                "group-1",
                FinanceCapabilityPurpose::History,
            )
            .await
            .unwrap();
            assert_eq!(scopes.len(), 3);
            assert_eq!(scopes[0].capability, "finance.advanced");
            assert_eq!(scopes[1].company_id, "company");
            assert_eq!(scopes[2].company_id, "company-2");
            assert!(scopes[1].actor.is_none());

            // Group ownership/acquisition rows resolve entity
            // companies through the registered entity-ids plan.
            let ports = StubPorts::with(&["finance.advanced"]);
            for target_type in ["finance_ownership_interest", "finance_acquisition"] {
                let target_id = if target_type == "finance_ownership_interest" {
                    "ownership-1"
                } else {
                    "acquisition-1"
                };
                let scopes = finance_attachment_purchase_scopes(
                    &mut tx,
                    &ports,
                    &reader,
                    target_type,
                    target_id,
                    FinanceCapabilityPurpose::History,
                )
                .await
                .unwrap();
                assert_eq!(scopes.len(), 3, "{target_type}");
                assert_eq!(scopes[0].capability, "finance.advanced");
                let mut companies: Vec<&str> = scopes
                    .iter()
                    .map(|scope| scope.company_id.as_str())
                    .collect();
                companies.sort_unstable();
                assert_eq!(companies, vec!["company", "company-a", "company-b"]);
                assert!(
                    scopes[1..]
                        .iter()
                        .all(|scope| scope.capability == "finance.accounting"
                            && scope.purpose == FinanceCapabilityPurpose::History
                            && scope.actor.is_none())
                );
            }

            // Group pair row scopes source then target companies.
            let ports = StubPorts::with(&["finance.advanced"]);
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "finance_intercompany_pair",
                "pair-1",
                FinanceCapabilityPurpose::History,
            )
            .await
            .unwrap();
            assert_eq!(scopes.len(), 3);
            assert_eq!(scopes[1].company_id, "company-a");
            assert_eq!(scopes[2].company_id, "company-b");

            // Missing ownership row appends no group scopes.
            let scopes = finance_attachment_purchase_scopes(
                &mut tx,
                &ports,
                &reader,
                "finance_ownership_interest",
                "ownership-missing",
                FinanceCapabilityPurpose::History,
            )
            .await
            .unwrap();
            assert_eq!(scopes.len(), 1);
            assert_eq!(scopes[0].capability, "finance.advanced");

            // Unbound reference-capability port fails loud on tax identity.
            let error = business(
                finance_attachment_purchase_scopes(
                    &mut tx,
                    &DefaultPorts,
                    &reader,
                    "finance_tax_identity",
                    "identity-1",
                    FinanceCapabilityPurpose::History,
                )
                .await
                .unwrap_err(),
            );
            // Unbound mode port fails loud before reference caps are read.
            assert_eq!(error.code, "FINANCE_DOCUMENT_HISTORY_UNAVAILABLE");

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
