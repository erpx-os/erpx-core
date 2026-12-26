//! Owner-local PG port of the count attachment command boundary:
//! exact Rust port of `countAttachmentSourceReadLocks` +
//! `countAttachmentCommandBoundary` (`adapters/count-attachment-
//! purchases.ts`), executed on the caller's already-open connection
//! in retained order.
//!
//! The boundary is two-phase, mirroring the TS statement object:
//! [`count_attachment_boundary_begin`] executes the `before`
//! sequence (per-unique-scope per-capability purchase boundaries —
//! enforced mode for marked witnesses, commerce mode otherwise —
//! then per-scope guards) and returns a handle; the caller runs its
//! business writes; [`count_attachment_boundary_after`] executes
//! the `after` sequence (finance deferred-effects flush first,
//! guards, purchase finishes, then per-boundary assertion
//! cleanups). Disabled mode with no marked witness (or no scopes)
//! yields no handle and no work, exactly like the TS `undefined`
//! boundary.
//!
//! Inventory-owned steps execute here verbatim from registered
//! plans: the count row lock and assignment row lock
//! (`FOR SHARE` reads), the package-grants and count-source locks
//! in [`count_attachment_source_read_locks_pg`], and assertion
//! clearing (the retained verbatim `DELETE FROM command_assertions
//! WHERE command_id=?`). Cross-owner steps arrive through
//! [`CountAttachmentCommandBoundaryPorts`] (Commercial purchase
//! boundaries/locks, Identity/Workflow authority guards, the
//! workflow assertion insert, finance leases/deferred effects,
//! quality source locks). Every default fails loud. A guard denial
//! surfaces as the assertion check violation (`23514`, detail
//! carrying the `count-file-` key/step);
//! [`count_attachment_failure`] maps it to the retained
//! `409 COUNT_ATTACHMENT_CHANGED` for composition to apply.
//!
//! Composition binding contract: build one
//! [`CountAttachmentBoundaryScope`] per retained Files unit count
//! attachment (witness scope from
//! `count_attachment_purchase_scope_pg` paired with its actor),
//! acquire [`count_attachment_source_read_locks_pg`] before the
//! business reads, call `count_attachment_boundary_begin` before
//! its business writes and `count_attachment_boundary_after`
//! before commit, supplying one ports binding (Commercial boundary
//! begin/finish/cleanup + company purchase locks, Identity/Workflow
//! `workContextGuards` + `iamMutationGuards`, the workflow
//! assertion insert over the registered guard conditions, the
//! finance deferred-effects flush, and the per-kind commerce /
//! finance / manufacturing / quality source locks).
use crate::adapters::count_attachment_purchase::CountAttachmentPurchaseScope;
use crate::adapters::flow_purchase_guard::{InventoryEnforcementMode, InventoryFlowActor};
use crate::adapters::marked_count_authority::MarkedCountKind;
use crate::adapters::native_command_sql::{
    GUARD_COUNT_AUTHORITY, GUARD_COUNT_FILE_INITIAL_SOURCE_DEV,
    GUARD_COUNT_FILE_INITIAL_SOURCE_PROD, GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV,
    GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD, GUARD_COUNT_FILE_OWNER,
    GUARD_COUNT_FILE_POS_SOURCE_DEV, GUARD_COUNT_FILE_POS_SOURCE_PROD,
    GUARD_COUNT_FILE_QUALITY_SOURCE, GUARD_COUNT_FILE_SERVICE_SOURCE_DEV,
    GUARD_COUNT_FILE_SERVICE_SOURCE_PROD, LOCK_ASSIGNMENT_ROW, LOCK_COMPANY_PACKAGE_GRANTS,
    LOCK_COUNT_ATTACHMENT_COUNT, LOCK_COUNT_SOURCE_INVENTORY, LOCK_COUNT_SOURCE_INVENTORY_LEDGER,
    LOCK_COUNT_SOURCE_RECEIPTS, guard_statement, lock_statement,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this boundary port.
pub const CONTRACT_VERSION: &str = "inventory.count-attachment-command-boundary.v1";

fn boundary_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_COUNT_ATTACHMENT_PURCHASE_UNAVAILABLE",
        "The count attachment purchase gate is unavailable.",
    )
}

/// One boundary input: a retained witness scope paired with the
/// actor that authorized it (TS scopes carry their actor; the
/// witness scope itself stays actor-free).
#[derive(Clone, Debug)]
pub struct CountAttachmentBoundaryScope {
    pub scope: CountAttachmentPurchaseScope,
    pub actor: InventoryFlowActor,
}

/// Cross-owner boundary ports bound by composition. Every default
/// fails loud; nothing fabricates a lock, guard, or assertion.
pub trait CountAttachmentCommandBoundaryPorts: Send + Sync {
    /// Commercial purchase boundary `before` half for one
    /// (scope, capability) pair in its effective mode (enforced
    /// for marked witnesses — composition resolves the retained
    /// per-capability mode forcing before calling).
    fn purchase_boundary_begin<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
        _mode: InventoryEnforcementMode,
        _scope: &'a CountAttachmentPurchaseScope,
        _capability: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Commercial purchase boundary `after` half (enforced guard
    /// re-evaluation, shadow observation).
    fn purchase_boundary_finish<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
        _mode: InventoryEnforcementMode,
        _scope: &'a CountAttachmentPurchaseScope,
        _capability: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Remove one purchase boundary's transaction-local assertions
    /// (Commercial `cleanup`; shadow is a no-op there).
    fn purchase_boundary_cleanup<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Work-context + IAM mutation guard statements for one actor
    /// and boundary key (retained `workContextGuards` +
    /// `iamMutationGuards`, executed in retained order).
    fn authority_guards<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a InventoryFlowActor,
        _key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Insert one workflow command assertion evaluating the
    /// registered guard condition `guard` with `binds`
    /// (`command_assertions` insert: `[key, step, ...binds]` under
    /// `CASE WHEN (<condition>)`) so a false condition surfaces as
    /// the assertion check violation, exactly as retained.
    fn assert_guard<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
        _step: &'a str,
        _guard: &'static str,
        _binds: &'a [Option<String>],
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Finance deferred-effects flush (retained
    /// `financeDeferredEffectStatements` position: first in
    /// `after`).
    fn finance_deferred_effects<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// First lock of the company's Commercial purchase locks
    /// (retained `companyPurchaseReadLocks` head, executed before
    /// the quality source locks).
    fn company_purchase_lock_first<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Remaining locks of the company's Commercial purchase locks
    /// (retained `companyPurchaseReadLocks` tail, executed after
    /// the quality source locks).
    fn company_purchase_lock_rest<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Quality purchase source read locks (retained
    /// `qualityPurchaseSourceReadLocks`, between the company-lock
    /// heads and tails).
    fn quality_source_read_locks<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Per-kind commerce source locks inside a marked kind's lease
    /// block (retained `*InitialPhysicalStockCommerceLocks`).
    fn kind_commerce_locks<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _kind: MarkedCountKind,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Shared initial-count finance leases closing every kind's
    /// lease block (retained
    /// `initialPhysicalStockCountFinanceLeases`).
    fn kind_finance_leases<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }

    /// Manufacturing-only extra source locks inside its lease block
    /// (retained `manufacturingInitialPhysicalStockSourceLocks`).
    fn manufacturing_source_locks<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(boundary_unavailable().into()) })
    }
}

/// Retained `countFileSourceGuardKind(source, production)`
/// selection: dev/prod guard-condition variants per marked kind.
pub fn count_file_source_guard_kind(kind: MarkedCountKind, production: bool) -> &'static str {
    match (kind, production) {
        (MarkedCountKind::Service, false) => GUARD_COUNT_FILE_SERVICE_SOURCE_DEV,
        (MarkedCountKind::Service, true) => GUARD_COUNT_FILE_SERVICE_SOURCE_PROD,
        (MarkedCountKind::Pos, false) => GUARD_COUNT_FILE_POS_SOURCE_DEV,
        (MarkedCountKind::Pos, true) => GUARD_COUNT_FILE_POS_SOURCE_PROD,
        (MarkedCountKind::Manufacturing, false) => GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV,
        (MarkedCountKind::Manufacturing, true) => GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD,
        (MarkedCountKind::Initial, false) => GUARD_COUNT_FILE_INITIAL_SOURCE_DEV,
        (MarkedCountKind::Initial, true) => GUARD_COUNT_FILE_INITIAL_SOURCE_PROD,
    }
}

/// The marked kind a scope's witness came from, if any (retained
/// per-kind witness fields).
fn scope_marked_kind(scope: &CountAttachmentPurchaseScope) -> Option<MarkedCountKind> {
    if scope.service_witness.is_some() {
        Some(MarkedCountKind::Service)
    } else if scope.pos_witness.is_some() {
        Some(MarkedCountKind::Pos)
    } else if scope.manufacturing_witness.is_some() {
        Some(MarkedCountKind::Manufacturing)
    } else if scope.initial_witness.is_some() {
        Some(MarkedCountKind::Initial)
    } else {
        None
    }
}

/// Retained `countAttachmentFailure` mapping: a `23514` check
/// violation whose detail carries a `count-file-` key/step is the
/// retained `409 COUNT_ATTACHMENT_CHANGED`. Composition applies
/// this to raw errors it surfaces; every other error passes
/// through unchanged. Inside the boundary the same mapping is
/// applied at the assert sites ([`map_assert_error`]): the
/// sanitized persistence error carries no detail, and only
/// `count-file-*` assertions execute there, so the site is the
/// detail check.
pub fn count_attachment_failure(
    sql_state: Option<&str>,
    detail: Option<&str>,
) -> Option<BusinessError> {
    if sql_state == Some("23514") && detail.is_some_and(|detail| detail.contains("count-file-")) {
        return Some(BusinessError::new(
            FailureKind::Conflict,
            "COUNT_ATTACHMENT_CHANGED",
            "The physical count source or current file authority changed. Refresh before retrying.",
        ));
    }
    None
}

fn map_assert_error(error: Error) -> Error {
    match &error {
        PgTransactionError::Persistence(persistence)
            if persistence.sql_state() == Some("23514") =>
        {
            count_attachment_failure(Some("23514"), Some("count-file-")).map_or(error, Into::into)
        }
        _ => error,
    }
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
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

fn lock_sql(kind: &str) -> String {
    let statement =
        lock_statement(kind).expect("count attachment boundary lock plan must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} lock plan bind count drift"
    );
    numbered(statement.sql)
}

async fn execute_lock(c: &mut PgConnection, kind: &str, binds: &[&str]) -> TxResult<()> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(lock_sql(kind)));
    for bind in binds {
        query = query.bind(*bind);
    }
    query.execute(&mut *c).await?;
    Ok(())
}

async fn execute_table_lock(c: &mut PgConnection, kind: &str) -> TxResult<()> {
    sqlx::query(sqlx::AssertSqlSafe(lock_sql(kind)))
        .execute(&mut *c)
        .await?;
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

fn dedupe_unique(scopes: &[CountAttachmentBoundaryScope]) -> Vec<CountAttachmentBoundaryScope> {
    // Retained `${companyId}:${targetId}:${purpose}` Map dedupe:
    // first occurrence wins, insertion order preserved.
    let mut unique: Vec<CountAttachmentBoundaryScope> = Vec::new();
    for scope in scopes {
        let duplicate = unique.iter().any(|existing| {
            existing.scope.company_id == scope.scope.company_id
                && existing.scope.target_id == scope.scope.target_id
                && existing.scope.purpose == scope.scope.purpose
        });
        if !duplicate {
            unique.push(scope.clone());
        }
    }
    unique
}

/// Retained `countAttachmentSourceReadLocks`: exact lock order —
/// per-kind blocks (service, POS, manufacturing; each: package-
/// grants lock when any of the three kinds is present, receipts
/// lock, kind inventory lock, kind commerce locks, [manufacturing
/// source locks], finance leases), then company purchase-lock
/// heads (companies sorted), quality source locks, then company
/// purchase-lock tails. No-op for empty scopes or disabled
/// enforcement without any marked witness.
pub async fn count_attachment_source_read_locks_pg<P: CountAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    mode: InventoryEnforcementMode,
    scopes: &[CountAttachmentPurchaseScope],
) -> TxResult<()> {
    if scopes.is_empty()
        || (mode == InventoryEnforcementMode::Disabled
            && !scopes.iter().any(|scope| scope.is_marked()))
    {
        return Ok(());
    }
    let mut companies: Vec<&str> = Vec::new();
    for scope in scopes {
        if !companies.contains(&scope.company_id.as_str()) {
            companies.push(scope.company_id.as_str());
        }
    }
    companies.sort_unstable();
    let package_grants = scopes.iter().any(|scope| {
        scope.service_witness.is_some()
            || scope.pos_witness.is_some()
            || scope.manufacturing_witness.is_some()
    });
    for kind in [
        MarkedCountKind::Service,
        MarkedCountKind::Pos,
        MarkedCountKind::Manufacturing,
    ] {
        let present = scopes
            .iter()
            .any(|scope| scope_marked_kind(scope) == Some(kind));
        if !present {
            continue;
        }
        if package_grants {
            execute_table_lock(c, LOCK_COMPANY_PACKAGE_GRANTS).await?;
        }
        execute_table_lock(c, LOCK_COUNT_SOURCE_RECEIPTS).await?;
        execute_table_lock(
            c,
            if kind == MarkedCountKind::Manufacturing {
                LOCK_COUNT_SOURCE_INVENTORY
            } else {
                LOCK_COUNT_SOURCE_INVENTORY_LEDGER
            },
        )
        .await?;
        ports.kind_commerce_locks(c, kind).await?;
        if kind == MarkedCountKind::Manufacturing {
            ports.manufacturing_source_locks(c).await?;
        }
        ports.kind_finance_leases(c).await?;
    }
    for company_id in &companies {
        ports.company_purchase_lock_first(c, company_id).await?;
    }
    ports.quality_source_read_locks(c).await?;
    for company_id in &companies {
        ports.company_purchase_lock_rest(c, company_id).await?;
    }
    Ok(())
}

/// Handle for a begun boundary: everything `after` needs to replay
/// the guard sequences and purchase finishes in retained order.
#[derive(Clone, Debug)]
pub struct CountAttachmentCommandBoundary {
    mode: InventoryEnforcementMode,
    production: bool,
    unique_scopes: Vec<CountAttachmentBoundaryScope>,
    boundary_keys: Vec<CountBoundaryKey>,
    key_prefix: String,
}

#[derive(Clone, Debug)]
struct CountBoundaryKey {
    key: String,
    scope_index: usize,
    capability: &'static str,
}

impl CountAttachmentCommandBoundary {
    pub fn mode(&self) -> InventoryEnforcementMode {
        self.mode
    }

    pub fn boundary_keys(&self) -> Vec<&str> {
        self.boundary_keys
            .iter()
            .map(|entry| entry.key.as_str())
            .collect()
    }
}

async fn guards_phase<P: CountAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    boundary: &CountAttachmentCommandBoundary,
    phase: &str,
) -> TxResult<()> {
    for (index, entry) in boundary.unique_scopes.iter().enumerate() {
        let scope = &entry.scope;
        let actor = &entry.actor;
        let key = format!("{}:count-file-{phase}:{index}", boundary.key_prefix);
        execute_lock(
            c,
            LOCK_COUNT_ATTACHMENT_COUNT,
            &[&scope.target_id, &scope.company_id],
        )
        .await?;
        execute_lock(
            c,
            LOCK_ASSIGNMENT_ROW,
            &[&actor.assignment_id, &scope.company_id],
        )
        .await?;
        ports.authority_guards(c, actor, &key).await?;
        let kind_witnesses: [(MarkedCountKind, &Option<String>, &'static str); 4] = [
            (
                MarkedCountKind::Initial,
                &scope.initial_witness,
                "count-file-initial-source",
            ),
            (
                MarkedCountKind::Service,
                &scope.service_witness,
                "count-file-service-source",
            ),
            (
                MarkedCountKind::Pos,
                &scope.pos_witness,
                "count-file-pos-source",
            ),
            (
                MarkedCountKind::Manufacturing,
                &scope.manufacturing_witness,
                "count-file-manufacturing-source",
            ),
        ];
        for (kind, witness, step) in kind_witnesses {
            if let Some(witness) = witness {
                ports
                    .assert_guard(
                        c,
                        &key,
                        step,
                        count_file_source_guard_kind(kind, boundary.production),
                        &[
                            Some(scope.target_id.clone()),
                            Some(scope.company_id.clone()),
                            Some(witness.clone()),
                        ],
                    )
                    .await
                    .map_err(map_assert_error)?;
            }
        }
        if let Some(quality_witness) = &scope.quality_witness {
            ports
                .assert_guard(
                    c,
                    &key,
                    "count-file-quality-source",
                    GUARD_COUNT_FILE_QUALITY_SOURCE,
                    &[
                        Some(scope.target_id.clone()),
                        Some(scope.company_id.clone()),
                        Some(quality_witness.clone()),
                    ],
                )
                .await
                .map_err(map_assert_error)?;
        }
        ports
            .assert_guard(
                c,
                &key,
                "count-file-owner",
                GUARD_COUNT_FILE_OWNER,
                &[
                    Some(scope.target_id.clone()),
                    Some(scope.company_id.clone()),
                    Some(scope.witness.clone()),
                ],
            )
            .await
            .map_err(map_assert_error)?;
        ports
            .assert_guard(
                c,
                &key,
                "count-file-authority",
                GUARD_COUNT_AUTHORITY,
                &[
                    Some(scope.target_id.clone()),
                    Some(scope.company_id.clone()),
                    actor.branch_id.clone(),
                    actor.branch_id.clone(),
                    actor.department_id.clone(),
                    Some(actor.assignment_id.clone()),
                    Some(actor.user_id.clone()),
                    Some(actor.role.clone()),
                    Some(actor.assignment_id.clone()),
                    Some(actor.user_id.clone()),
                    Some(actor.role.clone()),
                ],
            )
            .await
            .map_err(map_assert_error)?;
        clear_command_assertions(c, &key).await?;
    }
    Ok(())
}

/// Begin the count attachment command boundary: execute the TS
/// `before` sequence (per-scope per-capability purchase begins in
/// deduped input order — enforced mode for marked witnesses — then
/// per-scope guards). Returns `Ok(None)` — no locks taken, no port
/// calls — when there are no scopes, or in disabled mode without
/// any marked witness, exactly like the TS `undefined` boundary.
/// `key_prefix` must be unique per unit execution (composition
/// supplies its command key/UUID); per-scope keys derive
/// deterministically from it. `production` selects the dev/prod
/// source-guard condition variants (retained
/// `countFileSourceGuardKind` NODE_ENV choice).
pub async fn count_attachment_boundary_begin<P: CountAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    key_prefix: &str,
    production: bool,
    mode: InventoryEnforcementMode,
    scopes: Vec<CountAttachmentBoundaryScope>,
) -> TxResult<Option<CountAttachmentCommandBoundary>> {
    if scopes.is_empty()
        || (mode == InventoryEnforcementMode::Disabled
            && !scopes.iter().any(|entry| entry.scope.is_marked()))
    {
        return Ok(None);
    }
    let unique_scopes = dedupe_unique(&scopes);
    let mut boundary_keys = Vec::new();
    for (scope_index, entry) in unique_scopes.iter().enumerate() {
        for capability in entry.scope.capabilities() {
            boundary_keys.push(CountBoundaryKey {
                key: format!("{key_prefix}:count-file-purchase:{scope_index}:{capability}"),
                scope_index,
                capability,
            });
        }
    }
    let boundary = CountAttachmentCommandBoundary {
        mode,
        production,
        unique_scopes,
        boundary_keys,
        key_prefix: key_prefix.to_owned(),
    };
    for entry in &boundary.boundary_keys {
        let scope = &boundary.unique_scopes[entry.scope_index].scope;
        ports
            .purchase_boundary_begin(
                c,
                &entry.key,
                if scope.is_marked() {
                    InventoryEnforcementMode::Enforced
                } else {
                    boundary.mode
                },
                scope,
                entry.capability,
            )
            .await?;
    }
    guards_phase(c, ports, &boundary, "before").await?;
    Ok(Some(boundary))
}

/// Finish a begun boundary in exact TS `after` order: finance
/// deferred-effects flush first, then per-scope guards, purchase
/// finishes, and finally per-boundary assertion cleanups. Shadow
/// observation is internal to the bound purchase finish (TS
/// `observe` telemetry only), so this layer adds no read here.
pub async fn count_attachment_boundary_after<P: CountAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    boundary: &CountAttachmentCommandBoundary,
) -> TxResult<()> {
    ports.finance_deferred_effects(c).await?;
    guards_phase(c, ports, boundary, "after").await?;
    for entry in &boundary.boundary_keys {
        let scope = &boundary.unique_scopes[entry.scope_index].scope;
        ports
            .purchase_boundary_finish(
                c,
                &entry.key,
                if scope.is_marked() {
                    InventoryEnforcementMode::Enforced
                } else {
                    boundary.mode
                },
                scope,
                entry.capability,
            )
            .await?;
    }
    for entry in &boundary.boundary_keys {
        ports.purchase_boundary_cleanup(c, &entry.key).await?;
    }
    Ok(())
}

/// The registered guard condition fragment a bound `assert_guard`
/// port evaluates, kept adjacent to the boundary so the mapping
/// stays owner-side.
pub fn count_guard_condition(guard: &str) -> Option<&'static str> {
    guard_statement(guard).map(|statement| statement.condition)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::count_attachment_purchase::{
        CountAttachmentCtx, CountAttachmentPurpose, count_attachment_purchase_scope_pg,
    };
    use crate::adapters::flow_purchase_guard::{
        InventoryPurchaseAccessPort, InventoryPurchasedAccess,
    };
    use crate::adapters::marked_count_authority::MarkedCountAuthorityPort;
    use crate::adapters::native_command_sql::{guard_statement, lock_statement};
    use erpx_platform_shared_server::public::TimestampMillis;
    use sqlx::Connection;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct StubPorts {
        log: Mutex<Vec<String>>,
        execute_guards: bool,
    }

    impl StubPorts {
        fn note(&self, event: String) {
            self.log.lock().unwrap().push(event);
        }

        fn events(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl CountAttachmentCommandBoundaryPorts for StubPorts {
        fn purchase_boundary_begin<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
            mode: InventoryEnforcementMode,
            scope: &'a CountAttachmentPurchaseScope,
            capability: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!(
                    "begin:{scope_company}:{capability}:{mode:?}:{key}",
                    scope_company = scope.company_id
                ));
                Ok(())
            })
        }

        fn purchase_boundary_finish<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
            mode: InventoryEnforcementMode,
            scope: &'a CountAttachmentPurchaseScope,
            capability: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!(
                    "finish:{}:{capability}:{mode:?}:{key}",
                    scope.company_id
                ));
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
            actor: &'a InventoryFlowActor,
            key: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("authority-guards:{}:{key}", actor.assignment_id));
                Ok(())
            })
        }

        fn assert_guard<'a>(
            &'a self,
            c: &'a mut PgConnection,
            key: &'a str,
            step: &'a str,
            guard: &'static str,
            binds: &'a [Option<String>],
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("assert:{step}:{guard}:{key}"));
                if self.execute_guards {
                    // Mirror the composition workflow assertion
                    // executor: INSERT ... CASE WHEN (condition).
                    // Condition binds start at $3 (after key/step).
                    let statement = guard_statement(guard).expect("registered guard condition");
                    let mut condition = String::with_capacity(statement.condition.len() + 8);
                    let mut index = 2_usize;
                    for ch in statement.condition.chars() {
                        if ch == '?' {
                            index += 1;
                            condition.push('$');
                            condition.push_str(&index.to_string());
                        } else {
                            condition.push(ch);
                        }
                    }
                    let sql = format!(
                        "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
                    );
                    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(key).bind(step);
                    for bind in binds {
                        query = query.bind(bind.as_deref());
                    }
                    query.execute(&mut *c).await?;
                }
                Ok(())
            })
        }

        fn finance_deferred_effects<'a>(
            &'a self,
            _c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note("flush".to_owned());
                Ok(())
            })
        }

        fn company_purchase_lock_first<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            company_id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("company-first:{company_id}"));
                Ok(())
            })
        }

        fn company_purchase_lock_rest<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            company_id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("company-rest:{company_id}"));
                Ok(())
            })
        }

        fn quality_source_read_locks<'a>(
            &'a self,
            _c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note("quality-locks".to_owned());
                Ok(())
            })
        }

        fn kind_commerce_locks<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            kind: MarkedCountKind,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!("kind-commerce:{kind:?}"));
                Ok(())
            })
        }

        fn kind_finance_leases<'a>(
            &'a self,
            _c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note("kind-finance".to_owned());
                Ok(())
            })
        }

        fn manufacturing_source_locks<'a>(
            &'a self,
            _c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note("manufacturing-locks".to_owned());
                Ok(())
            })
        }
    }

    struct DefaultPorts;

    impl CountAttachmentCommandBoundaryPorts for DefaultPorts {}

    struct GrantedFacts;

    impl InventoryPurchaseAccessPort for GrantedFacts {
        fn purchased_accesses<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _company: &'a str,
            capabilities: &'a [&'a str],
            _mode: InventoryEnforcementMode,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
            Box::pin(async move {
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        (
                            (*capability).to_owned(),
                            InventoryPurchasedAccess {
                                new_work: true,
                                settle_existing: true,
                                history: true,
                            },
                        )
                    })
                    .collect())
            })
        }
    }

    struct AllowAuthority;

    impl MarkedCountAuthorityPort for AllowAuthority {
        fn require_marked_authority<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a InventoryFlowActor,
            _kind: MarkedCountKind,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Ok(()) })
        }
    }

    fn actor() -> InventoryFlowActor {
        InventoryFlowActor {
            user_id: "count-user".into(),
            assignment_id: "a-count".into(),
            role: "counter".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            has_inventory_read: true,
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn guard_kind_mapping_and_failure_mapping_match_retained() {
        for (kind, dev, prod) in [
            (
                MarkedCountKind::Service,
                GUARD_COUNT_FILE_SERVICE_SOURCE_DEV,
                GUARD_COUNT_FILE_SERVICE_SOURCE_PROD,
            ),
            (
                MarkedCountKind::Pos,
                GUARD_COUNT_FILE_POS_SOURCE_DEV,
                GUARD_COUNT_FILE_POS_SOURCE_PROD,
            ),
            (
                MarkedCountKind::Manufacturing,
                GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV,
                GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD,
            ),
            (
                MarkedCountKind::Initial,
                GUARD_COUNT_FILE_INITIAL_SOURCE_DEV,
                GUARD_COUNT_FILE_INITIAL_SOURCE_PROD,
            ),
        ] {
            assert_eq!(count_file_source_guard_kind(kind, false), dev);
            assert_eq!(count_file_source_guard_kind(kind, true), prod);
            assert_eq!(guard_statement(dev).unwrap().bind_count, 3);
        }
        assert_eq!(
            guard_statement(GUARD_COUNT_FILE_OWNER).unwrap().bind_count,
            3
        );
        assert_eq!(
            guard_statement(GUARD_COUNT_FILE_QUALITY_SOURCE)
                .unwrap()
                .bind_count,
            3
        );
        assert_eq!(
            guard_statement(GUARD_COUNT_AUTHORITY).unwrap().bind_count,
            11
        );
        assert_eq!(
            lock_statement(LOCK_COUNT_ATTACHMENT_COUNT)
                .unwrap()
                .bind_count,
            2
        );
        assert_eq!(lock_statement(LOCK_ASSIGNMENT_ROW).unwrap().bind_count, 2);
        assert_eq!(
            lock_statement(LOCK_COMPANY_PACKAGE_GRANTS)
                .unwrap()
                .bind_count,
            0
        );

        let mapped = count_attachment_failure(
            Some("23514"),
            Some("Failing row contains (count-file-before:abc, count-file-owner, 0)"),
        )
        .unwrap();
        assert_eq!(mapped.kind, FailureKind::Conflict);
        assert_eq!(mapped.code, "COUNT_ATTACHMENT_CHANGED");
        assert_eq!(
            mapped.message,
            "The physical count source or current file authority changed. Refresh before retrying."
        );
        assert!(count_attachment_failure(Some("23514"), Some("unrelated")).is_none());
        assert!(count_attachment_failure(Some("23505"), Some("count-file-")).is_none());
        assert!(count_attachment_failure(None, None).is_none());
        assert!(count_guard_condition(GUARD_COUNT_AUTHORITY).is_some());
    }

    const FIXTURE_SQL: &str = "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','counter','Counter',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','counter',1,'[\"inventory.read\",\"inventory.prepare\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-count','count-user','counter','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
             ('wh-1','company','branch-1','WH1','Main warehouse');\
             INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES \
             ('prod-1','company','P1','Widget',100,'none');\
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES \
             ('count-plain','company','branch-1','wh-1','C0','2026-01-01','Audit','draft','count-user','count-user',1,1);\
             INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,ordinal) VALUES \
             ('line-plain','count-plain','prod-1',1,'Widget','each',0,0,0,0,0,0)";

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = erpx_platform_runtime_server::public::postgres::load_migrations(
            &root,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        erpx_platform_runtime_server::public::postgres::migrate_database(
            pool,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
            &files,
        )
        .await
        .unwrap();
    }

    async fn boundary_scope(c: &mut PgConnection) -> CountAttachmentBoundaryScope {
        let scope = count_attachment_purchase_scope_pg(
            c,
            &actor(),
            "stock_count",
            "count-plain",
            CountAttachmentPurpose::SettleExisting,
            CountAttachmentCtx {
                mode: InventoryEnforcementMode::Enforced,
                now: TimestampMillis::new(1_700_000_000_000),
                facts: &GrantedFacts,
                authority: &AllowAuthority,
            },
        )
        .await
        .unwrap()
        .unwrap();
        CountAttachmentBoundaryScope {
            scope,
            actor: actor(),
        }
    }

    #[tokio::test]
    async fn count_boundary_order_locks_guards_and_denials_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::raw_sql(FIXTURE_SQL).execute(&mut *tx).await.unwrap();
            let enforced = InventoryEnforcementMode::Enforced;
            let scope = boundary_scope(&mut tx).await;

            // Empty scopes and disabled-without-marked yield no
            // boundary and never touch the ports.
            let ports = StubPorts::default();
            assert!(
                count_attachment_boundary_begin(&mut tx, &ports, "cmd-empty", false, enforced, Vec::new())
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                count_attachment_boundary_begin(
                    &mut tx,
                    &ports,
                    "cmd-disabled",
                    false,
                    InventoryEnforcementMode::Disabled,
                    vec![scope.clone()],
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(ports.events().is_empty());

            // Disabled mode with a marked witness still runs the
            // boundary (recording-only stub: guard conditions are
            // not evaluated in this sub-case).
            let mut marked_scope = scope.clone();
            marked_scope.scope.service_witness = Some("svc".into());
            let ports = StubPorts::default();
            let marked_boundary = count_attachment_boundary_begin(
                &mut tx,
                &ports,
                "cmd-marked",
                false,
                InventoryEnforcementMode::Disabled,
                vec![marked_scope],
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(marked_boundary.boundary_keys().len(), 1);
            assert!(ports
                .events()
                .iter()
                .any(|event| event.contains("begin:company:supply.counts:Enforced:")));

            // Unbound ports fail loud at the first purchase begin.
            let error = business(
                count_attachment_boundary_begin(&mut tx, &DefaultPorts, "cmd-default", false, enforced, vec![scope.clone()])
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "INVENTORY_COUNT_ATTACHMENT_PURCHASE_UNAVAILABLE");

            // Source read locks: standard scope takes company heads,
            // quality locks, company tails (no kind blocks); the
            // inventory table locks are owner-executed.
            let ports = StubPorts::default();
            count_attachment_source_read_locks_pg(&mut tx, &ports, enforced, std::slice::from_ref(&scope.scope))
                .await
                .unwrap();
            assert_eq!(
                ports.events(),
                ["company-first:company", "quality-locks", "company-rest:company"]
            );

            // Disabled source locks are a no-op without a marked
            // witness; an initial-only witness is marked (company
            // locks + quality locks, but no kind lease blocks, as
            // retained) even in disabled mode.
            let ports = StubPorts::default();
            count_attachment_source_read_locks_pg(
                &mut tx,
                &ports,
                InventoryEnforcementMode::Disabled,
                std::slice::from_ref(&scope.scope),
            )
            .await
            .unwrap();
            assert!(ports.events().is_empty());
            let mut initial_scope = scope.clone();
            initial_scope.scope.initial_witness = Some("initial-proof".into());
            count_attachment_source_read_locks_pg(
                &mut tx,
                &ports,
                InventoryEnforcementMode::Disabled,
                std::slice::from_ref(&initial_scope.scope),
            )
            .await
            .unwrap();
            assert_eq!(
                ports.events(),
                ["company-first:company", "quality-locks", "company-rest:company"]
            );

            // Marked kind blocks run in retained service -> POS ->
            // manufacturing order (owner table locks execute here:
            // package grants, receipts, per-kind inventory/ledger),
            // then company heads, quality locks, company tails.
            let mut service_scope = scope.clone();
            service_scope.scope.service_witness = Some("svc-proof".into());
            let mut manufacturing_scope = scope.clone();
            manufacturing_scope.scope.manufacturing_witness = Some("manuf-proof".into());
            let ports = StubPorts::default();
            count_attachment_source_read_locks_pg(
                &mut tx,
                &ports,
                enforced,
                &[service_scope.scope.clone(), manufacturing_scope.scope.clone()],
            )
            .await
            .unwrap();
            assert_eq!(
                ports.events(),
                [
                    "kind-commerce:Service",
                    "kind-finance",
                    "kind-commerce:Manufacturing",
                    "manufacturing-locks",
                    "kind-finance",
                    "company-first:company",
                    "quality-locks",
                    "company-rest:company",
                ]
            );
            for relation in [
                "company_package_grants",
                "command_receipts",
                "inventory_ledger",
                "inventory_counts",
            ] {
                let locks: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM pg_locks WHERE locktype='relation' AND relation=$1::regclass AND granted",
                )
                .bind(relation)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
                assert!(locks >= 1, "expected {relation} lock held, got {locks}");
            }

            // Full order with executing guards; duplicate scope
            // collapses to one boundary.
            let ports = StubPorts { execute_guards: true, ..StubPorts::default() };
            let boundary = count_attachment_boundary_begin(
                &mut tx,
                &ports,
                "cmd-1",
                false,
                enforced,
                vec![scope.clone(), scope.clone()],
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(boundary.boundary_keys().len(), 1);
            let before = ports.events();
            assert!(before[0].starts_with("begin:company:supply.counts:Enforced:"));
            assert!(before
                .iter()
                .any(|event| event.starts_with("authority-guards:a-count:cmd-1:count-file-before:")));
            assert!(before
                .iter()
                .any(|event| event.contains("assert:count-file-owner:inventory_guard_count_file_owner:")));
            assert!(before
                .iter()
                .any(|event| event.contains("assert:count-file-authority:inventory_guard_count_authority:")));

            // Row locks are held on this backend after begin.
            for relation in ["inventory_counts", "assignments"] {
                let locks: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM pg_locks WHERE locktype='relation' AND relation=$1::regclass AND granted",
                )
                .bind(relation)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
                assert!(locks >= 1, "expected {relation} lock held, got {locks}");
            }
            let assertions: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM command_assertions WHERE command_id LIKE 'cmd-1:%'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(assertions, 0);

            let mark = ports.events().len();
            count_attachment_boundary_after(&mut tx, &ports, &boundary)
                .await
                .unwrap();
            let after = &ports.events()[mark..];
            assert_eq!(after[0], "flush");
            assert!(after
                .iter()
                .any(|event| event.starts_with("authority-guards:a-count:cmd-1:count-file-after:")));
            let finish_at = after
                .iter()
                .position(|event| event.starts_with("finish:company:supply.counts:Enforced:"))
                .unwrap();
            let cleanup_at = after
                .iter()
                .position(|event| event.starts_with("cleanup:cmd-1:count-file-purchase:"))
                .unwrap();
            assert!(finish_at < cleanup_at);

            // Guard denial: a tampered witness fails the owner
            // assertion with the retained 409 mapping. The failed
            // begin aborts this transaction, so it runs last.
            let mut tampered = scope.clone();
            tampered.scope.witness = "bogus-witness".into();
            let ports = StubPorts { execute_guards: true, ..StubPorts::default() };
            let error = business(
                count_attachment_boundary_begin(&mut tx, &ports, "cmd-denied", false, enforced, vec![tampered])
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "COUNT_ATTACHMENT_CHANGED");
            assert_eq!(
                error.message,
                "The physical count source or current file authority changed. Refresh before retrying."
            );

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
