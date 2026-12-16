//! Owner-local PG port of the Finance attachment command
//! boundary: exact Rust port of `financeAttachmentCommandBoundary`
//! (`adapters/attachment-purchases.ts:81-100`) plus the
//! `financeDocumentSourceGuards` it stages
//! (`adapters/document-purchases.ts:158-162`), executed on the
//! caller's already-open connection in retained order.
//!
//! The boundary is two-phase, mirroring the TS statement object:
//! `finance_attachment_boundary_begin` executes the `before`
//! sequence (per-scope purchase boundaries in deduped/sorted
//! order, then per-actor authority, then per-document source
//! guards) and returns a handle; the caller runs its business
//! writes; `finance_attachment_boundary_after` executes the
//! `after` sequence (deferred-effects flush first, authority,
//! source guards, purchase finishes, then assertion cleanups).
//! Disabled mode (or no scopes) yields no handle and no work,
//! exactly like the TS `undefined` boundary.
//!
//! Finance-owned steps execute here verbatim from registered
//! plans: assignment row locks, document row locks, sales-prepare
//! locks, and the deferred-effects flush (landed
//! `finance_deferred_effects`). Cross-owner steps arrive through
//! [`FinanceAttachmentCommandBoundaryPorts`] (which extends the
//! landed purchase/document-history ports): Commercial purchase
//! boundary begin/finish/cleanup, Identity/Workflow authority
//! guards, workflow assertion inserts, and per-owner source
//! locks. Every default fails loud. Assertion clearing is the
//! retained verbatim `DELETE FROM command_assertions WHERE
//! command_id=?` executed directly.
use crate::adapters::attachment_purchase_scopes::{
    FinanceAttachmentPurchaseActor, FinanceAttachmentPurchasePorts, FinanceAttachmentPurchaseScope,
};
use crate::adapters::document_history::{
    CommerceProof, FinanceCapabilityPurpose, FinanceDocumentHistoryActor, FinanceDocumentKind,
    FinanceEnforcementMode,
};
use crate::adapters::finance_deferred_effects::flush_finance_deferred_effects;
use crate::adapters::native_finance_lock_sql::{
    FINANCE_LOCK_ASSIGNMENTS_ROWS, FINANCE_LOCK_DOCUMENT_INVOICE_ROWS,
    FINANCE_LOCK_DOCUMENT_JOURNAL_ROWS, FINANCE_LOCK_DOCUMENT_PAYMENT_ROWS,
    FINANCE_LOCK_DOCUMENT_REFUND_ROWS, FINANCE_LOCK_DOCUMENT_SUPPLIER_BATCH_ROWS,
    FINANCE_LOCK_SALES_INVOICE_PREPARE_ROWS, lock_statement,
};
use crate::adapters::native_finance_read_sql::*;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Assertion condition source for [`FinanceAttachmentCommandBoundaryPorts::assert_plan`]:
/// a registered read plan (condition = plan SQL) or a registered
/// finance guard condition fragment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceAssertionPlan {
    Read(&'static str),
    Guard(&'static str),
}

/// Owner source-lock groups staged by `financeDocumentSourceGuards`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceSourceLockGroup {
    FieldService,
    Manufacturing,
    Maintenance,
    Commerce,
    Inventory,
}

fn boundary_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ATTACHMENT_PURCHASE_UNAVAILABLE",
        "The Finance attachment purchase gate is unavailable.",
    )
}

/// Cross-owner boundary ports bound by composition. Every default
/// fails loud; nothing fabricates a lock, guard, or assertion.
pub trait FinanceAttachmentCommandBoundaryPorts: FinanceAttachmentPurchasePorts {
    /// Commercial purchase boundary `before` half for one unique
    /// scope: company purchase locks plus the enforced guard
    /// (shadow: locks only). `mode` is the per-scope mode (strict
    /// purchases are enforced under any global mode). Composition
    /// binds the landed Commercial boundary `begin`.
    fn purchase_boundary_begin<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
        _mode: FinanceEnforcementMode,
        _scope: &'a FinanceAttachmentPurchaseScope,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Commercial purchase boundary `after` half (enforced guard
    /// re-evaluation, shadow observation). Composition binds the
    /// landed `finish` without its cleanup, preserving TS order
    /// (all finishes before all cleanups).
    fn purchase_boundary_finish<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
        _mode: FinanceEnforcementMode,
        _scope: &'a FinanceAttachmentPurchaseScope,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Remove one purchase boundary's transaction-local
    /// assertions (Commercial `cleanup`; shadow is a no-op there).
    fn purchase_boundary_cleanup<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Work-context + IAM mutation guard statements for one actor
    /// and boundary key (Identity/Workflow guard builders,
    /// executed in retained order).
    fn authority_guards<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a FinanceDocumentHistoryActor,
        _key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Insert one workflow command assertion evaluating `plan`
    /// with `binds` (`wf_native_command_assertions_3`:
    /// `[key, step, ...binds, condition_sql]`). A false condition
    /// surfaces as the assertion constraint violation, exactly as
    /// the TS statement batch does.
    fn assert_plan<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
        _step: &'a str,
        _plan: FinanceAssertionPlan,
        _binds: &'a [Option<String>],
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// One owner source-lock group for a document scope
    /// (manufacturing / maintenance / commerce / inventory
    /// finance source read locks).
    fn source_owner_locks<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _group: FinanceSourceLockGroup,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }
}

/// Handle for a begun boundary: everything `after` needs to replay
/// authority/source/purge sequences in retained order.
#[derive(Clone, Debug)]
pub struct FinanceAttachmentBoundary {
    mode: FinanceEnforcementMode,
    scopes: Vec<FinanceAttachmentPurchaseScope>,
    unique_scopes: Vec<FinanceAttachmentPurchaseScope>,
    boundary_keys: Vec<String>,
    actors: Vec<FinanceAttachmentPurchaseActor>,
    key_prefix: String,
}

impl FinanceAttachmentBoundary {
    pub fn mode(&self) -> FinanceEnforcementMode {
        self.mode
    }

    pub fn boundary_keys(&self) -> &[String] {
        &self.boundary_keys
    }
}

fn document_lock_kind(kind: FinanceDocumentKind) -> &'static str {
    match kind {
        FinanceDocumentKind::Invoice => FINANCE_LOCK_DOCUMENT_INVOICE_ROWS,
        FinanceDocumentKind::Journal => FINANCE_LOCK_DOCUMENT_JOURNAL_ROWS,
        FinanceDocumentKind::Payment => FINANCE_LOCK_DOCUMENT_PAYMENT_ROWS,
        FinanceDocumentKind::Refund => FINANCE_LOCK_DOCUMENT_REFUND_ROWS,
        FinanceDocumentKind::SupplierBatch => FINANCE_LOCK_DOCUMENT_SUPPLIER_BATCH_ROWS,
    }
}

/// Owner-guard plan kind per (kind, capability, commerce proof) —
/// exact port of TS `documentOwnerGuardKind`.
pub fn document_owner_guard_kind(
    kind: FinanceDocumentKind,
    capability: &str,
    proof: Option<CommerceProof>,
) -> &'static str {
    use FinanceDocumentKind::*;
    match capability {
        "finance.sales-posting" => {
            if proof == Some(CommerceProof::Ordinary) && kind == Journal {
                FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_SALES_ORDINARY
            } else if proof == Some(CommerceProof::Ordinary) && kind == Payment {
                FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_SALES_ORDINARY
            } else {
                match kind {
                    Invoice => FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_SALES,
                    Journal => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_SALES_DEFAULT,
                    Payment => FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_SALES_DEFAULT,
                    Refund => FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_SALES,
                    SupplierBatch => FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_SALES,
                }
            }
        }
        "finance.inventory-valuation" => {
            if proof == Some(CommerceProof::Ordinary) && kind == Journal {
                FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_INVENTORY_ORDINARY
            } else if proof == Some(CommerceProof::Ordinary) && kind == Payment {
                FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_INVENTORY_ORDINARY
            } else {
                match kind {
                    Invoice => FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_INVENTORY,
                    Journal => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_INVENTORY_DEFAULT,
                    Payment => FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_INVENTORY_DEFAULT,
                    Refund => FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_INVENTORY,
                    SupplierBatch => FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_INVENTORY,
                }
            }
        }
        "finance.pos-posting" => match kind {
            Invoice => FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_POS,
            Journal => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_POS,
            Payment => FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_POS,
            Refund => FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_FALSE,
            SupplierBatch => FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_FALSE,
        },
        "finance.hotel-posting" => match kind {
            Invoice => FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_HOTEL,
            Journal => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_HOTEL,
            Payment => FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_HOTEL,
            Refund => FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_FALSE,
            SupplierBatch => FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_FALSE,
        },
        "finance.service-invoice" => match kind {
            Invoice => FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_SERVICE,
            Journal => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_SERVICE,
            Payment => FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_SERVICE,
            Refund => FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_FALSE,
            SupplierBatch => FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_FALSE,
        },
        _ if kind == Journal => match capability {
            "assets.parts-costs" => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_ASSETS,
            "finance.production-costing" => {
                FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_PRODUCTION_COSTING
            }
            "finance.asset-recognition" => {
                FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_ASSET_RECOGNITION
            }
            "finance.asset-disposal" => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_ASSET_DISPOSAL,
            _ => FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_PAYROLL,
        },
        _ => match kind {
            Refund => FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_FALSE,
            SupplierBatch => FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_FALSE,
            Invoice => FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_FALSE,
            _ => FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_FALSE,
        },
    }
}

fn lock_sql(kind: &str) -> String {
    let statement =
        lock_statement(kind).expect("finance attachment boundary lock plan must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} lock plan bind count drift"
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

async fn execute_lock(c: &mut PgConnection, kind: &str, binds: &[&str]) -> TxResult<()> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(lock_sql(kind)));
    for bind in binds {
        query = query.bind(*bind);
    }
    query.execute(&mut *c).await?;
    Ok(())
}

async fn clear_command_assertions(c: &mut PgConnection, key: &str) -> TxResult<()> {
    // Retained verbatim clearing statement (workflow
    // command-assertion contract): DELETE FROM command_assertions
    // WHERE command_id=?.
    sqlx::query("DELETE FROM command_assertions WHERE command_id=$1")
        .bind(key)
        .execute(&mut *c)
        .await?;
    Ok(())
}

fn dedupe_unique_sorted(
    scopes: &[FinanceAttachmentPurchaseScope],
) -> Vec<FinanceAttachmentPurchaseScope> {
    let mut unique: Vec<FinanceAttachmentPurchaseScope> = Vec::new();
    for scope in scopes {
        let duplicate = unique.iter().any(|existing| {
            existing.company_id == scope.company_id
                && existing.capability == scope.capability
                && existing.purpose == scope.purpose
        });
        if !duplicate {
            unique.push(scope.clone());
        }
    }
    // Byte-wise (company, capability) order (stable for equal
    // keys) — the deterministic lock order for this boundary.
    unique.sort_by(|left, right| {
        left.company_id
            .cmp(&right.company_id)
            .then_with(|| left.capability.cmp(&right.capability))
    });
    unique
}

/// Per-scope Commercial mode: a strict purchase is enforced even
/// under a global shadow/disabled mode (TS
/// `scope.strictPurchase ? "enforced" : mode`).
fn scope_mode(
    mode: FinanceEnforcementMode,
    scope: &FinanceAttachmentPurchaseScope,
) -> FinanceEnforcementMode {
    if scope.strict_purchase {
        FinanceEnforcementMode::Enforced
    } else {
        mode
    }
}

fn dedupe_actors(scopes: &[FinanceAttachmentPurchaseScope]) -> Vec<FinanceAttachmentPurchaseActor> {
    let mut actors: Vec<FinanceAttachmentPurchaseActor> = Vec::new();
    for scope in scopes {
        if let Some(actor) = &scope.actor {
            if !actors
                .iter()
                .any(|existing| existing.history.assignment_id == actor.history.assignment_id)
            {
                actors.push(actor.clone());
            }
        }
    }
    actors
}

async fn authority_phase<P: FinanceAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    boundary: &FinanceAttachmentBoundary,
    phase: &str,
) -> TxResult<()> {
    for actor in &boundary.actors {
        let key = format!(
            "{}:finance-file-{phase}:{}",
            boundary.key_prefix, actor.history.assignment_id
        );
        execute_lock(
            c,
            FINANCE_LOCK_ASSIGNMENTS_ROWS,
            &[&actor.history.assignment_id, actor.company_id()],
        )
        .await?;
        ports.authority_guards(c, &actor.history, &key).await?;
        ports
            .assert_plan(
                c,
                &key,
                "finance-file-assignment",
                FinanceAssertionPlan::Read(FINANCE_RD_ATTACHMENT_PURCHASE_SCOPE),
                &[
                    Some(actor.history.assignment_id.clone()),
                    Some(actor.history.user_id.clone()),
                    Some(actor.history.role.clone()),
                    Some(actor.company_id().to_owned()),
                    actor.history.branch_id.clone(),
                    actor.history.department_id.clone(),
                ],
            )
            .await?;
        clear_command_assertions(c, &key).await?;
    }
    Ok(())
}

async fn source_phase<P: FinanceAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    boundary: &FinanceAttachmentBoundary,
    phase: &str,
) -> TxResult<()> {
    for (index, scope) in boundary.scopes.iter().enumerate() {
        let (Some(document), Some(_actor)) = (&scope.document, &scope.actor) else {
            continue;
        };
        // TS: base-capability scopes emit no owner guards, but a
        // supplier-batch witness still emits its guard + cleanup.
        let owner_guards = scope.capability != document.kind.base_capability();
        if !owner_guards && scope.supplier_batch_witness.is_none() {
            continue;
        }
        let key = format!(
            "{}:finance-file-source-{phase}:{index}",
            boundary.key_prefix
        );
        if owner_guards {
            if scope.capability == "finance.production-costing" {
                ports
                    .source_owner_locks(c, FinanceSourceLockGroup::Manufacturing)
                    .await?;
            }
            if scope.capability == "assets.parts-costs" {
                ports
                    .source_owner_locks(c, FinanceSourceLockGroup::Maintenance)
                    .await?;
            }
            if matches!(
                scope.capability.as_str(),
                "finance.sales-posting" | "finance.inventory-valuation"
            ) {
                ports
                    .source_owner_locks(c, FinanceSourceLockGroup::Commerce)
                    .await?;
            }
            if scope.capability == "finance.inventory-valuation"
                || (document.kind == FinanceDocumentKind::Journal
                    && matches!(
                        scope.capability.as_str(),
                        "finance.sales-posting"
                            | "finance.production-costing"
                            | "finance.pos-posting"
                            | "finance.service-invoice"
                    ))
            {
                ports
                    .source_owner_locks(c, FinanceSourceLockGroup::Inventory)
                    .await?;
            }
            execute_lock(
                c,
                document_lock_kind(document.kind),
                &[&document.id, &scope.company_id],
            )
            .await?;
            if scope.capability == "finance.sales-posting"
                && document.kind == FinanceDocumentKind::Invoice
            {
                execute_lock(c, FINANCE_LOCK_SALES_INVOICE_PREPARE_ROWS, &[&document.id]).await?;
            }
            ports
                .assert_plan(
                    c,
                    &key,
                    "finance-document-owner",
                    FinanceAssertionPlan::Read(document_owner_guard_kind(
                        document.kind,
                        &scope.capability,
                        document.commerce_proof,
                    )),
                    &[Some(document.id.clone()), Some(scope.company_id.clone())],
                )
                .await?;
        }
        if let Some(witness) = &scope.supplier_batch_witness {
            ports
                .assert_plan(
                    c,
                    &key,
                    "finance-supplier-batch-owner",
                    FinanceAssertionPlan::Guard(FINANCE_GUARD_SUPPLIER_BATCH_OWNER),
                    &[
                        Some(document.id.clone()),
                        Some(scope.company_id.clone()),
                        Some(witness.clone()),
                    ],
                )
                .await?;
        }
        clear_command_assertions(c, &key).await?;
    }
    Ok(())
}

/// Begin the attachment command boundary: resolve mode, dedupe +
/// sort scopes, then execute the TS `before` sequence (purchase
/// begins, authority, source guards). Returns `Ok(None)` — no
/// locks taken, no steps executed — when there are no scopes or
/// the mode is disabled without any strict scope, exactly like
/// the TS `undefined` boundary. `key_prefix` must be unique per
/// unit execution (composition supplies its command key/UUID);
/// per-scope keys derive deterministically from it.
pub async fn finance_attachment_boundary_begin<P: FinanceAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    key_prefix: &str,
    scopes: Vec<FinanceAttachmentPurchaseScope>,
) -> TxResult<Option<FinanceAttachmentBoundary>> {
    if scopes.is_empty() {
        return Ok(None);
    }
    let company_id = scopes[0].company_id.clone();
    let mode = ports.enforcement_mode(c, &company_id).await?;
    if mode == FinanceEnforcementMode::Disabled && !scopes.iter().any(|scope| scope.strict_purchase)
    {
        return Ok(None);
    }
    let unique_scopes = dedupe_unique_sorted(&scopes);
    let boundary_keys: Vec<String> = unique_scopes
        .iter()
        .enumerate()
        .map(|(index, _)| format!("{key_prefix}:finance-file-purchase:{index}"))
        .collect();
    let actors = dedupe_actors(&scopes);
    let boundary = FinanceAttachmentBoundary {
        mode,
        scopes,
        unique_scopes,
        boundary_keys,
        actors,
        key_prefix: key_prefix.to_owned(),
    };
    for (scope, key) in boundary.unique_scopes.iter().zip(&boundary.boundary_keys) {
        ports
            .purchase_boundary_begin(c, key, scope_mode(mode, scope), scope)
            .await?;
    }
    authority_phase(c, ports, &boundary, "before").await?;
    source_phase(c, ports, &boundary, "before").await?;
    Ok(Some(boundary))
}

/// Finish a begun boundary in exact TS `after` order: deferred
/// effects flush first, then authority, source guards, purchase
/// finishes, and finally per-boundary assertion cleanups. Shadow
/// observation is internal to the bound purchase finish (TS
/// `observe` telemetry only), so this layer adds no read here.
pub async fn finance_attachment_boundary_after<P: FinanceAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    boundary: &FinanceAttachmentBoundary,
) -> TxResult<()> {
    flush_finance_deferred_effects(c).await?;
    authority_phase(c, ports, boundary, "after").await?;
    source_phase(c, ports, boundary, "after").await?;
    for (scope, key) in boundary.unique_scopes.iter().zip(&boundary.boundary_keys) {
        ports
            .purchase_boundary_finish(c, key, scope_mode(boundary.mode, scope), scope)
            .await?;
    }
    for key in &boundary.boundary_keys {
        ports.purchase_boundary_cleanup(c, key).await?;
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
    use crate::adapters::attachment_purchase_scopes::FinanceAttachmentDocumentScope;
    use crate::adapters::document_history::{
        FinanceDocumentHistoryPorts, FinanceEnforcementMode as Mode, FinancePurchasedAccess,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct StubPorts {
        mode: Option<Mode>,
        accesses: BTreeMap<String, FinancePurchasedAccess>,
        log: Mutex<Vec<String>>,
        modes: Mutex<Vec<String>>,
        assert_error: Option<BusinessError>,
        begin_error: Option<BusinessError>,
    }

    impl StubPorts {
        fn new(mode: Mode) -> Self {
            Self {
                mode: Some(mode),
                ..Default::default()
            }
        }

        fn note(&self, event: String) {
            self.log.lock().unwrap().push(event);
        }

        fn events(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }

        fn modes(&self) -> Vec<String> {
            self.modes.lock().unwrap().clone()
        }

        fn note_mode(&self, phase: &str, capability: &str, mode: Mode) {
            self.modes
                .lock()
                .unwrap()
                .push(format!("{phase}:{capability}:{mode:?}"));
        }
    }

    impl FinanceDocumentHistoryPorts for StubPorts {
        fn enforcement_mode<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, Mode, BusinessError> {
            Box::pin(async move { Ok(self.mode.unwrap_or(Mode::Enforced)) })
        }

        fn read_purchased_accesses<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _mode: Mode,
            _company_id: &'a str,
            capabilities: &'a [&'static str],
        ) -> PgWorkFuture<'a, BTreeMap<String, FinancePurchasedAccess>, BusinessError> {
            Box::pin(async move {
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        (
                            (*capability).to_owned(),
                            self.accesses.get(*capability).cloned().unwrap_or(
                                FinancePurchasedAccess {
                                    new_work: false,
                                    settle_existing: false,
                                    history: false,
                                    revision: "test".into(),
                                    codes:
                                        crate::adapters::document_history::FinancePurchaseCodes {
                                            new_work: "PACKAGE_REQUIRED".into(),
                                            settle_existing: "PACKAGE_REQUIRED".into(),
                                            history: "PACKAGE_REQUIRED".into(),
                                        },
                                },
                            ),
                        )
                    })
                    .collect())
            })
        }

        fn check_purchased_capability<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _mode: Mode,
            _company_id: &'a str,
            _capability: &'a str,
            _purpose: FinanceCapabilityPurpose,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Ok(()) })
        }

        fn require_current_authority<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a FinanceDocumentHistoryActor,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Ok(()) })
        }
    }

    fn granted_access() -> FinancePurchasedAccess {
        FinancePurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
            revision: "test".into(),
            codes: crate::adapters::document_history::FinancePurchaseCodes {
                new_work: "GRANTED".into(),
                settle_existing: "GRANTED".into(),
                history: "GRANTED".into(),
            },
        }
    }

    impl FinanceAttachmentPurchasePorts for StubPorts {
        fn finance_reference_capabilities(&self) -> Result<Vec<&'static str>, BusinessError> {
            Ok(vec!["finance.accounting"])
        }
    }

    impl FinanceAttachmentCommandBoundaryPorts for StubPorts {
        fn purchase_boundary_begin<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
            mode: FinanceEnforcementMode,
            scope: &'a FinanceAttachmentPurchaseScope,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note_mode("begin", &scope.capability, mode);
                self.note(format!("begin:{}:{}", scope.company_id, scope.capability));
                let _ = key;
                match &self.begin_error {
                    Some(error) => Err(error.clone().into()),
                    None => Ok(()),
                }
            })
        }

        fn purchase_boundary_finish<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
            mode: FinanceEnforcementMode,
            scope: &'a FinanceAttachmentPurchaseScope,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note_mode("finish", &scope.capability, mode);
                self.note(format!("finish:{}:{}", scope.company_id, scope.capability));
                let _ = key;
                Ok(())
            })
        }

        fn purchase_boundary_cleanup<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("cleanup:{key}"));
                Ok(())
            })
        }

        fn authority_guards<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            actor: &'a FinanceDocumentHistoryActor,
            key: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("authority-guards:{}:{}", actor.assignment_id, key));
                Ok(())
            })
        }

        fn assert_plan<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
            step: &'a str,
            plan: FinanceAssertionPlan,
            _binds: &'a [Option<String>],
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                let plan_name = match plan {
                    FinanceAssertionPlan::Read(kind) => kind,
                    FinanceAssertionPlan::Guard(kind) => kind,
                };
                self.note(format!("assert:{step}:{plan_name}:{key}"));
                match &self.assert_error {
                    Some(error) => Err(error.clone().into()),
                    None => Ok(()),
                }
            })
        }

        fn source_owner_locks<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            group: FinanceSourceLockGroup,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("source-locks:{group:?}"));
                Ok(())
            })
        }
    }

    struct DefaultPorts;

    impl FinanceDocumentHistoryPorts for DefaultPorts {}

    impl FinanceAttachmentPurchasePorts for DefaultPorts {}

    impl FinanceAttachmentCommandBoundaryPorts for DefaultPorts {}

    fn actor() -> FinanceAttachmentPurchaseActor {
        FinanceAttachmentPurchaseActor {
            holding_id: "holding-1".into(),
            history: FinanceDocumentHistoryActor {
                user_id: "user-1".into(),
                company_id: "company".into(),
                assignment_id: "assignment-1".into(),
                role: "accountant".into(),
                branch_id: None,
                department_id: None,
                permissions: vec!["finance.read".into()],
            },
        }
    }

    fn scope(
        capability: &str,
        purpose: FinanceCapabilityPurpose,
        document: Option<FinanceAttachmentDocumentScope>,
    ) -> FinanceAttachmentPurchaseScope {
        FinanceAttachmentPurchaseScope {
            company_id: "company".into(),
            capability: capability.into(),
            purpose,
            actor: Some(actor()),
            document,
            supplier_batch_witness: None,
            strict_purchase: false,
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn owner_guard_kind_mapping_matches_typescript() {
        use FinanceDocumentKind::*;
        assert_eq!(
            document_owner_guard_kind(
                Journal,
                "finance.sales-posting",
                Some(CommerceProof::Ordinary)
            ),
            FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_SALES_ORDINARY
        );
        assert_eq!(
            document_owner_guard_kind(
                Payment,
                "finance.inventory-valuation",
                Some(CommerceProof::Retained)
            ),
            FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_INVENTORY_DEFAULT
        );
        assert_eq!(
            document_owner_guard_kind(Invoice, "finance.pos-posting", None),
            FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_POS
        );
        assert_eq!(
            document_owner_guard_kind(Refund, "finance.service-invoice", None),
            FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_FALSE
        );
        assert_eq!(
            document_owner_guard_kind(Journal, "people.payroll", None),
            FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_PAYROLL
        );
        assert_eq!(
            document_owner_guard_kind(Invoice, "assets.parts-costs", None),
            FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_FALSE
        );
        assert_eq!(
            document_owner_guard_kind(Journal, "assets.parts-costs", None),
            FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_ASSETS
        );
    }

    #[test]
    fn strict_scope_mode_is_enforced_under_shadow_and_disabled() {
        let mut strict = scope("finance.banking", FinanceCapabilityPurpose::History, None);
        strict.strict_purchase = true;
        let plain = scope("finance.banking", FinanceCapabilityPurpose::History, None);
        assert_eq!(scope_mode(Mode::Disabled, &strict), Mode::Enforced);
        assert_eq!(scope_mode(Mode::Shadow, &strict), Mode::Enforced);
        assert_eq!(scope_mode(Mode::Enforced, &strict), Mode::Enforced);
        assert_eq!(scope_mode(Mode::Disabled, &plain), Mode::Disabled);
        assert_eq!(scope_mode(Mode::Shadow, &plain), Mode::Shadow);
        assert_eq!(scope_mode(Mode::Enforced, &plain), Mode::Enforced);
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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES ('company','company','company','Company',NULL,'company',NULL,'active');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES ('*','accountant','Accountant',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES ('*','accountant',1,'[\"finance.read\"]','[]','[\"holding\"]','fixture',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES ('assignment-1','user-1','accountant','[]','company',0,9000000000000,1,'holding');\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES ('party-1','company','customer','C-1','Customer One','THB',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,created_at,updated_at) VALUES \
             ('acct-ar','chart-1','company','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue',NULL,'THB',0,0),\
             ('acct-cash','chart-1','company','1000','Cash','asset',NULL,'THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at) VALUES \
             ('invoice-sales','company','party-1','receivable','INV-1','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev','posted',3,'creator-user',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn command_boundary_order_locks_and_flush_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let reader = actor();

            // Empty scopes and disabled mode both yield no boundary.
            let ports = StubPorts::new(Mode::Enforced);
            assert!(
                finance_attachment_boundary_begin(&mut tx, &ports, "cmd-empty", Vec::new())
                    .await
                    .unwrap()
                    .is_none()
            );
            let mut disabled = StubPorts::new(Mode::Disabled);
            disabled.accesses.insert("finance.banking".into(), granted_access());
            assert!(
                finance_attachment_boundary_begin(
                    &mut tx,
                    &disabled,
                    "cmd-disabled",
                    vec![scope("finance.banking", FinanceCapabilityPurpose::History, None)],
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(disabled.events().is_empty());

            // Unbound purchase port fails loud at the first begin.
            let error = business(
                finance_attachment_boundary_begin(
                    &mut tx,
                    &DefaultPorts,
                    "cmd-default",
                    vec![scope("finance.banking", FinanceCapabilityPurpose::History, None)],
                )
                .await
                .unwrap_err(),
            );
            // Unbound mode port fails loud before any purchase begin.
            assert_eq!(error.code, "FINANCE_DOCUMENT_HISTORY_UNAVAILABLE");

            // Full order: sorted unique begins, authority, source;
            // duplicate banking scope collapses.
            let ports = StubPorts::new(Mode::Enforced);
            let scopes = vec![
                scope(
                    "finance.sales-posting",
                    FinanceCapabilityPurpose::SettleExisting,
                    Some(FinanceAttachmentDocumentScope {
                        kind: FinanceDocumentKind::Invoice,
                        id: "invoice-sales".into(),
                        commerce_proof: None,
                    }),
                ),
                scope("finance.banking", FinanceCapabilityPurpose::History, None),
                scope("finance.banking", FinanceCapabilityPurpose::History, None),
            ];
            let boundary = finance_attachment_boundary_begin(&mut tx, &ports, "cmd-1", scopes)
                .await
                .unwrap()
                .unwrap();
            let before = ports.events();
            assert_eq!(before[0], "begin:company:finance.banking");
            assert_eq!(before[1], "begin:company:finance.sales-posting");
            assert!(before.iter().any(|event| event.starts_with("authority-guards:assignment-1:cmd-1:finance-file-before:")));
            assert!(before.iter().any(|event| event == "source-locks:Commerce"));
            assert!(before.iter().any(|event| event.contains("assert:finance-document-owner:finance_rd_document_owner_guard_invoice_sales:cmd-1:finance-file-source-before:0")));

            // Document row lock is held on this backend after begin.
            let locks: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_locks WHERE locktype='relation' AND relation='finance_invoices'::regclass AND granted",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert!(locks >= 1, "expected finance_invoices lock held, got {locks}");

            // After: flush (no events), authority, source, finishes
            // in sorted order, then cleanups in key order.
            let mark = ports.events().len();
            finance_attachment_boundary_after(&mut tx, &ports, &boundary)
                .await
                .unwrap();
            let after = &ports.events()[mark..];
            let finish_banking = after.iter().position(|event| event == "finish:company:finance.banking").unwrap();
            let finish_sales = after.iter().position(|event| event == "finish:company:finance.sales-posting").unwrap();
            let cleanup_first = after.iter().position(|event| event == "cleanup:cmd-1:finance-file-purchase:0").unwrap();
            assert!(finish_banking < finish_sales && finish_sales < cleanup_first);
            assert!(after.iter().any(|event| event.starts_with("authority-guards:assignment-1:cmd-1:finance-file-after:")));

            // Flush ordering vs guard failure: a deferred violation
            // surfaces at flush before any after-phase port step.
            // Fresh transaction: the first after() left constraints
            // IMMEDIATE in the old unit, which would fire the probe
            // at INSERT instead of at flush.
            tx.rollback().await.unwrap();
            drop(connection);
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let ports = StubPorts::new(Mode::Enforced);
            let boundary = finance_attachment_boundary_begin(
                &mut tx,
                &ports,
                "cmd-2",
                vec![scope("finance.banking", FinanceCapabilityPurpose::History, None)],
            )
            .await
            .unwrap()
            .unwrap();
            sqlx::raw_sql(
                "CREATE TEMP TABLE boundary_probe(id INT PRIMARY KEY);\
                 CREATE FUNCTION boundary_probe_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'boundary-probe-violation'; END $$;\
                 CREATE CONSTRAINT TRIGGER boundary_probe_c AFTER INSERT ON boundary_probe DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION boundary_probe_fail();",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query("INSERT INTO boundary_probe(id) VALUES(1)")
                .execute(&mut *tx)
                .await
                .unwrap();
            let mark = ports.events().len();
            let error = finance_attachment_boundary_after(&mut tx, &ports, &boundary).await.unwrap_err();
            match &error {
                PgTransactionError::Persistence(persistence) => {
                    assert_eq!(persistence.sql_state().as_deref(), Some("P0001"), "{persistence:?}");
                }
                PgTransactionError::Business(error) => panic!("flush violation must stay persistence, got {error:?}"),
            }
            assert_eq!(ports.events().len(), mark, "no after-phase port step may run before flush");
            tx.rollback().await.unwrap();

            // Guard denial: assertion port error in source phase
            // propagates and stops the before sequence.
            drop(connection);
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let ports = StubPorts {
                assert_error: Some(BusinessError::new(
                    FailureKind::Conflict,
                    "FINANCE_DOCUMENT_SOURCE_CHANGED",
                    "The original Finance document source changed before posting committed. Refresh its owner workflow.",
                )),
                ..StubPorts::new(Mode::Enforced)
            };
            let error = business(
                finance_attachment_boundary_begin(
                    &mut tx,
                    &ports,
                    "cmd-3",
                    vec![scope(
                        "finance.sales-posting",
                        FinanceCapabilityPurpose::SettleExisting,
                        Some(FinanceAttachmentDocumentScope {
                            kind: FinanceDocumentKind::Invoice,
                            id: "invoice-sales".into(),
                            commerce_proof: None,
                        }),
                    )],
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "FINANCE_DOCUMENT_SOURCE_CHANGED");
            tx.rollback().await.unwrap();
            let _ = reader;
        })
        .await;
    }

    #[tokio::test]
    async fn command_boundary_strict_witness_and_service_source_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;

            // Disabled + strict scope still opens a boundary; the
            // strict scope begins/finishes enforced while the plain
            // scope keeps the global disabled mode. A base-capability
            // supplier-batch scope emits only its witness guard.
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let ports = StubPorts::new(Mode::Disabled);
            let mut strict = scope("finance.banking", FinanceCapabilityPurpose::History, None);
            strict.strict_purchase = true;
            let mut witness_scope = scope(
                "finance.banking",
                FinanceCapabilityPurpose::SettleExisting,
                Some(FinanceAttachmentDocumentScope {
                    kind: FinanceDocumentKind::SupplierBatch,
                    id: "batch-1".into(),
                    commerce_proof: None,
                }),
            );
            witness_scope.supplier_batch_witness = Some("wit-1".into());
            let boundary = finance_attachment_boundary_begin(
                &mut tx,
                &ports,
                "cmd-strict",
                vec![strict, witness_scope],
            )
            .await
            .unwrap()
            .expect("strict scope must open a boundary under disabled mode");
            let modes = ports.modes();
            assert!(
                modes.contains(&"begin:finance.banking:Enforced".to_owned()),
                "{modes:?}"
            );
            assert!(
                modes.contains(&"begin:finance.banking:Disabled".to_owned()),
                "{modes:?}"
            );
            let events = ports.events();
            assert!(
                events.iter().any(|event| event.contains(
                    "assert:finance-supplier-batch-owner:finance_guard_supplier_batch_owner"
                )),
                "{events:?}"
            );
            assert!(
                !events
                    .iter()
                    .any(|event| event.contains("finance-document-owner")),
                "{events:?}"
            );
            assert!(
                !events
                    .iter()
                    .any(|event| event.starts_with("source-locks:")),
                "{events:?}"
            );
            finance_attachment_boundary_after(&mut tx, &ports, &boundary)
                .await
                .unwrap();
            let modes = ports.modes();
            assert!(
                modes.contains(&"finish:finance.banking:Enforced".to_owned()),
                "{modes:?}"
            );
            assert!(
                modes.contains(&"finish:finance.banking:Disabled".to_owned()),
                "{modes:?}"
            );
            tx.rollback().await.unwrap();
            drop(connection);

            // Service-invoice source guards take no field-service
            // lock (none exists in the TS guards); the owner guard
            // assertion still runs.
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let ports = StubPorts::new(Mode::Enforced);
            let _boundary = finance_attachment_boundary_begin(
                &mut tx,
                &ports,
                "cmd-service",
                vec![scope(
                    "finance.service-invoice",
                    FinanceCapabilityPurpose::SettleExisting,
                    Some(FinanceAttachmentDocumentScope {
                        kind: FinanceDocumentKind::Invoice,
                        id: "invoice-sales".into(),
                        commerce_proof: None,
                    }),
                )],
            )
            .await
            .unwrap()
            .unwrap();
            let events = ports.events();
            assert!(
                !events
                    .iter()
                    .any(|event| event == "source-locks:FieldService"),
                "{events:?}"
            );
            assert!(
                events.iter().any(|event| event.contains(
                    "assert:finance-document-owner:finance_rd_document_owner_guard_invoice_service"
                )),
                "{events:?}"
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
