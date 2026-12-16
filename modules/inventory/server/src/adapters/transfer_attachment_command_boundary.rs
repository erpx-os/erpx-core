//! Owner-local PG port of the transfer attachment command
//! boundary: exact Rust port of `transferAttachmentCommandBoundary`
//! (`adapters/transfer-attachment-purchases.ts:33-54`), executed on
//! the caller's already-open connection in retained order.
//!
//! The boundary is two-phase, mirroring the TS statement object:
//! `transfer_attachment_boundary_begin` executes the `before`
//! sequence (per-unique-scope purchase boundaries, then per-scope
//! guards) and returns a handle; the caller runs its business
//! writes; `transfer_attachment_boundary_after` executes the
//! `after` sequence (finance deferred-effects flush first, guards,
//! purchase finishes, then per-boundary assertion cleanups).
//! Disabled mode (or no scopes) yields no handle and no work,
//! exactly like the TS `undefined` boundary.
//!
//! Inventory-owned steps execute here verbatim from registered
//! plans: transfer/transit row locks and the assignment row lock
//! (`FOR SHARE` reads), owner/authority guard assertions staged
//! through the ports (the workflow `command_assertions` insert),
//! and assertion clearing (the retained verbatim
//! `DELETE FROM command_assertions WHERE command_id=?`). Cross-owner
//! steps arrive through [`TransferAttachmentCommandBoundaryPorts`]
//! (Commercial purchase boundaries, Identity/Workflow authority
//! guards, finance deferred-effects flush). Every default fails
//! loud. A guard denial surfaces as the assertion check violation
//! (`23514`, detail carrying the `transfer-file-` key/step);
//! [`transfer_attachment_failure`] maps it to the retained
//! `409 TRANSFER_ATTACHMENT_CHANGED` for composition to apply.
//!
//! Composition binding contract: build one
//! [`TransferAttachmentBoundaryScope`] per retained Files unit
//! transfer/transit attachment (witness scope from
//! `transfer_attachment_purchase_scope_pg` paired with its actor),
//! call `transfer_attachment_boundary_begin` before its business
//! writes and `transfer_attachment_boundary_after` before commit,
//! supplying one ports binding (Commercial boundary begin/finish/
//! cleanup, Identity/Workflow `workContextGuards` +
//! `iamMutationGuards`, the workflow assertion insert over the
//! registered guard conditions, and the finance deferred-effects
//! flush).
use crate::adapters::flow_purchase_guard::{InventoryEnforcementMode, InventoryFlowActor};
use crate::adapters::native_command_sql::{
    GUARD_TRANSFER_AUTHORITY, GUARD_TRANSFER_FILE_OWNER, GUARD_TRANSIT_AUTHORITY,
    GUARD_TRANSIT_FILE_OWNER, LOCK_ASSIGNMENT_ROW, LOCK_TRANSFER_ATTACHMENT_TRANSFER,
    LOCK_TRANSFER_ATTACHMENT_TRANSIT, guard_statement, lock_statement,
};
use crate::adapters::transfer_attachment_purchase::{
    TransferAttachmentPurchaseScope, TransferPurchaseTargetKind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this boundary port.
pub const CONTRACT_VERSION: &str = "inventory.transfer-attachment-command-boundary.v1";

fn boundary_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_TRANSFER_ATTACHMENT_PURCHASE_UNAVAILABLE",
        "The transfer attachment purchase gate is unavailable.",
    )
}

/// One boundary input: a retained witness scope paired with the
/// actor that authorized it (TS scopes carry their actor; the
/// witness scope itself stays actor-free).
#[derive(Clone, Debug)]
pub struct TransferAttachmentBoundaryScope {
    pub scope: TransferAttachmentPurchaseScope,
    pub actor: InventoryFlowActor,
}

/// Cross-owner boundary ports bound by composition. Every default
/// fails loud; nothing fabricates a lock, guard, or assertion.
pub trait TransferAttachmentCommandBoundaryPorts: Send + Sync {
    /// Commercial purchase boundary `before` half for one unique
    /// scope (company purchase locks plus the enforced guard;
    /// shadow: locks only). Composition binds the landed
    /// Commercial boundary `begin`.
    fn purchase_boundary_begin<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _key: &'a str,
        _mode: InventoryEnforcementMode,
        _scope: &'a TransferAttachmentPurchaseScope,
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
        _mode: InventoryEnforcementMode,
        _scope: &'a TransferAttachmentPurchaseScope,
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
}

/// Handle for a begun boundary: everything `after` needs to replay
/// the guard sequences in retained order.
#[derive(Clone, Debug)]
pub struct TransferAttachmentCommandBoundary {
    mode: InventoryEnforcementMode,
    unique_scopes: Vec<TransferAttachmentBoundaryScope>,
    boundary_keys: Vec<String>,
    key_prefix: String,
}

impl TransferAttachmentCommandBoundary {
    pub fn mode(&self) -> InventoryEnforcementMode {
        self.mode
    }

    pub fn boundary_keys(&self) -> &[String] {
        &self.boundary_keys
    }
}

/// Row-lock plan kind per target kind (retained `rowLock`).
pub fn transfer_row_lock_kind(kind: TransferPurchaseTargetKind) -> &'static str {
    match kind {
        TransferPurchaseTargetKind::Transfer => LOCK_TRANSFER_ATTACHMENT_TRANSFER,
        TransferPurchaseTargetKind::Transit => LOCK_TRANSFER_ATTACHMENT_TRANSIT,
    }
}

/// Owner-guard plan kind per target kind (retained `ownerGuard`).
pub fn transfer_owner_guard_kind(kind: TransferPurchaseTargetKind) -> &'static str {
    match kind {
        TransferPurchaseTargetKind::Transfer => GUARD_TRANSFER_FILE_OWNER,
        TransferPurchaseTargetKind::Transit => GUARD_TRANSIT_FILE_OWNER,
    }
}

/// Authority-guard plan kind per target kind (retained
/// `authorityGuard`).
pub fn transfer_authority_guard_kind(kind: TransferPurchaseTargetKind) -> &'static str {
    match kind {
        TransferPurchaseTargetKind::Transfer => GUARD_TRANSFER_AUTHORITY,
        TransferPurchaseTargetKind::Transit => GUARD_TRANSIT_AUTHORITY,
    }
}

/// Retained `transferAttachmentFailure` mapping: a `23514` check
/// violation whose detail carries a `transfer-file-` key/step is
/// the retained `409 TRANSFER_ATTACHMENT_CHANGED`. Composition
/// applies this to raw errors it surfaces; every other error
/// passes through unchanged. Inside the boundary the same mapping
/// is applied at the assert sites ([`map_assert_error`]): the
/// sanitized persistence error carries no detail, and only
/// `transfer-file-*` assertions execute there, so the site is the
/// detail check.
pub fn transfer_attachment_failure(
    sql_state: Option<&str>,
    detail: Option<&str>,
) -> Option<BusinessError> {
    if sql_state == Some("23514") && detail.is_some_and(|detail| detail.contains("transfer-file-"))
    {
        return Some(BusinessError::new(
            FailureKind::Conflict,
            "TRANSFER_ATTACHMENT_CHANGED",
            "The warehouse movement or current file authority changed. Refresh before retrying.",
        ));
    }
    None
}

fn map_assert_error(error: Error) -> Error {
    match &error {
        PgTransactionError::Persistence(persistence)
            if persistence.sql_state() == Some("23514") =>
        {
            transfer_attachment_failure(Some("23514"), Some("transfer-file-"))
                .map_or(error, Into::into)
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
        lock_statement(kind).expect("transfer attachment boundary lock plan must be registered");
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

fn dedupe_unique(
    scopes: &[TransferAttachmentBoundaryScope],
) -> Vec<TransferAttachmentBoundaryScope> {
    // Retained `${companyId}:${kind}:${id}:${purpose}` Map dedupe:
    // first occurrence wins, insertion order preserved.
    let mut unique: Vec<TransferAttachmentBoundaryScope> = Vec::new();
    for scope in scopes {
        let duplicate = unique.iter().any(|existing| {
            existing.scope.company_id == scope.scope.company_id
                && existing.scope.target_kind == scope.scope.target_kind
                && existing.scope.target_id == scope.scope.target_id
                && existing.scope.purpose == scope.scope.purpose
        });
        if !duplicate {
            unique.push(scope.clone());
        }
    }
    unique
}

async fn guards_phase<P: TransferAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    boundary: &TransferAttachmentCommandBoundary,
    phase: &str,
) -> TxResult<()> {
    for (index, entry) in boundary.unique_scopes.iter().enumerate() {
        let scope = &entry.scope;
        let actor = &entry.actor;
        let key = format!("{}:transfer-file-{phase}:{index}", boundary.key_prefix);
        execute_lock(
            c,
            transfer_row_lock_kind(scope.target_kind),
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
        ports
            .assert_guard(
                c,
                &key,
                "transfer-file-owner",
                transfer_owner_guard_kind(scope.target_kind),
                &[
                    Some(scope.target_id.clone()),
                    Some(scope.company_id.clone()),
                    Some(scope.witness.clone()),
                ],
            )
            .await
            .map_err(map_assert_error)?;
        let mut authority_binds = vec![
            Some(scope.target_id.clone()),
            Some(scope.target_id.clone()),
            Some(scope.company_id.clone()),
            actor.branch_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
        ];
        for _ in 0..4 {
            authority_binds.push(Some(actor.assignment_id.clone()));
            authority_binds.push(Some(actor.user_id.clone()));
            authority_binds.push(Some(actor.role.clone()));
        }
        ports
            .assert_guard(
                c,
                &key,
                "transfer-file-authority",
                transfer_authority_guard_kind(scope.target_kind),
                &authority_binds,
            )
            .await
            .map_err(map_assert_error)?;
        clear_command_assertions(c, &key).await?;
    }
    Ok(())
}

/// Begin the transfer attachment command boundary: execute the TS
/// `before` sequence (purchase begins in deduped input order, then
/// per-scope guards). Returns `Ok(None)` — no locks taken, no port
/// calls — when there are no scopes or the mode is disabled,
/// exactly like the TS `undefined` boundary. `key_prefix` must be
/// unique per unit execution (composition supplies its command
/// key/UUID); per-scope keys derive deterministically from it.
pub async fn transfer_attachment_boundary_begin<P: TransferAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    key_prefix: &str,
    mode: InventoryEnforcementMode,
    scopes: Vec<TransferAttachmentBoundaryScope>,
) -> TxResult<Option<TransferAttachmentCommandBoundary>> {
    if scopes.is_empty() || mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    let unique_scopes = dedupe_unique(&scopes);
    let boundary_keys: Vec<String> = unique_scopes
        .iter()
        .enumerate()
        .map(|(index, _)| format!("{key_prefix}:transfer-file-purchase:{index}"))
        .collect();
    let boundary = TransferAttachmentCommandBoundary {
        mode,
        unique_scopes,
        boundary_keys,
        key_prefix: key_prefix.to_owned(),
    };
    for (entry, key) in boundary.unique_scopes.iter().zip(&boundary.boundary_keys) {
        ports
            .purchase_boundary_begin(c, key, mode, &entry.scope)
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
pub async fn transfer_attachment_boundary_after<P: TransferAttachmentCommandBoundaryPorts>(
    c: &mut PgConnection,
    ports: &P,
    boundary: &TransferAttachmentCommandBoundary,
) -> TxResult<()> {
    ports.finance_deferred_effects(c).await?;
    guards_phase(c, ports, boundary, "after").await?;
    for (entry, key) in boundary.unique_scopes.iter().zip(&boundary.boundary_keys) {
        ports
            .purchase_boundary_finish(c, key, boundary.mode, &entry.scope)
            .await?;
    }
    for key in &boundary.boundary_keys {
        ports.purchase_boundary_cleanup(c, key).await?;
    }
    Ok(())
}

/// The registered guard condition fragment a bound `assert_guard`
/// port evaluates, kept adjacent to the boundary so the mapping
/// stays owner-side.
pub fn transfer_guard_condition(guard: &str) -> Option<&'static str> {
    guard_statement(guard).map(|statement| statement.condition)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::native_command_sql::guard_statement;
    use crate::adapters::transfer_attachment_purchase::transfer_attachment_purchase_scope_pg;
    use sqlx::Connection;
    use std::sync::Mutex;

    #[derive(Default)]
    struct StubPorts {
        log: Mutex<Vec<String>>,
    }

    impl StubPorts {
        fn note(&self, event: String) {
            self.log.lock().unwrap().push(event);
        }

        fn events(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl TransferAttachmentCommandBoundaryPorts for StubPorts {
        fn purchase_boundary_begin<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
            _mode: InventoryEnforcementMode,
            scope: &'a TransferAttachmentPurchaseScope,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!(
                    "begin:{}:{}:{}",
                    scope.company_id,
                    scope.target_kind.wire(),
                    scope.target_id
                ));
                let _ = key;
                Ok(())
            })
        }

        fn purchase_boundary_finish<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            key: &'a str,
            _mode: InventoryEnforcementMode,
            scope: &'a TransferAttachmentPurchaseScope,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.note(format!(
                    "finish:{}:{}:{}",
                    scope.company_id,
                    scope.target_kind.wire(),
                    scope.target_id
                ));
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
                // Mirror the composition workflow assertion
                // executor: INSERT ... CASE WHEN (condition).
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
    }

    struct DefaultPorts;

    impl TransferAttachmentCommandBoundaryPorts for DefaultPorts {}

    fn actor() -> InventoryFlowActor {
        InventoryFlowActor {
            user_id: "counter-1".into(),
            assignment_id: "a-1".into(),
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
        use TransferPurchaseTargetKind as Kind;
        assert_eq!(
            transfer_row_lock_kind(Kind::Transfer),
            LOCK_TRANSFER_ATTACHMENT_TRANSFER
        );
        assert_eq!(
            transfer_row_lock_kind(Kind::Transit),
            LOCK_TRANSFER_ATTACHMENT_TRANSIT
        );
        assert_eq!(
            transfer_owner_guard_kind(Kind::Transfer),
            GUARD_TRANSFER_FILE_OWNER
        );
        assert_eq!(
            transfer_owner_guard_kind(Kind::Transit),
            GUARD_TRANSIT_FILE_OWNER
        );
        assert_eq!(
            transfer_authority_guard_kind(Kind::Transfer),
            GUARD_TRANSFER_AUTHORITY
        );
        assert_eq!(
            transfer_authority_guard_kind(Kind::Transit),
            GUARD_TRANSIT_AUTHORITY
        );
        assert_eq!(
            guard_statement(GUARD_TRANSFER_AUTHORITY)
                .unwrap()
                .bind_count,
            18
        );
        assert_eq!(
            guard_statement(GUARD_TRANSIT_FILE_OWNER)
                .unwrap()
                .bind_count,
            3
        );
        assert_eq!(lock_statement(LOCK_ASSIGNMENT_ROW).unwrap().bind_count, 2);

        let mapped = transfer_attachment_failure(
            Some("23514"),
            Some("Failing row contains (transfer-file-before:abc, transfer-file-owner, 0)"),
        )
        .unwrap();
        assert_eq!(mapped.kind, FailureKind::Conflict);
        assert_eq!(mapped.code, "TRANSFER_ATTACHMENT_CHANGED");
        assert_eq!(
            mapped.message,
            "The warehouse movement or current file authority changed. Refresh before retrying."
        );
        assert!(transfer_attachment_failure(Some("23514"), Some("unrelated")).is_none());
        assert!(transfer_attachment_failure(Some("23505"), Some("transfer-file-")).is_none());
        assert!(transfer_attachment_failure(None, None).is_none());
    }

    // Fixture mirrors `transfer_attachment_purchase` tests (one plain
    // transfer, one transit-mode transfer + transit child, holding
    // assignment). The role also grants inventory.prepare so the
    // authority guard's read+prepare conjunction passes.
    const FIXTURE_SQL: &str = "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','counter','Counter',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','counter',1,'[\"inventory.read\",\"inventory.prepare\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-1','counter-1','counter','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','one','Branch One','company','branch-1');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-1','company','branch-1','WH-1','Warehouse One','active',1),\
             ('wh-2','company','branch-1','WH-2','Warehouse Two','active',1);\
             INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at) VALUES \
             ('tr-1','company','wh-1','wh-2','branch-1','branch-1',1,1,'TR-1','2026-11-01','Move stock','draft',1,100,'counter-1','counter-1',NULL,'direct',1,1),\
             ('tr-2','company','wh-1','wh-2','branch-1','branch-1',1,1,'TR-2','2026-11-01','Move stock','submitted',1,100,'counter-1','counter-1','counter-1','transit',1,1);\
             INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,dispatched_by,version,created_at,updated_at) VALUES \
             ('tt-1','tr-2','company','wh-1','wh-2','branch-1','branch-1','in_transit','2026-11-10','THB','chart-1','inv-1','counter-1','counter-1','counter-1',1,1,1);\
";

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

    async fn boundary_scope(
        c: &mut PgConnection,
        target_type: &str,
        purpose_key: &str,
        id: &str,
    ) -> TransferAttachmentBoundaryScope {
        let scope = transfer_attachment_purchase_scope_pg(
            c,
            &actor(),
            target_type,
            purpose_key,
            id,
            InventoryEnforcementMode::Enforced,
        )
        .await
        .unwrap()
        .unwrap();
        TransferAttachmentBoundaryScope {
            scope,
            actor: actor(),
        }
    }

    #[tokio::test]
    async fn transfer_boundary_order_locks_and_guards_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::raw_sql(FIXTURE_SQL).execute(&mut *tx).await.unwrap();
            let enforced = InventoryEnforcementMode::Enforced;

            // Empty scopes and disabled mode both yield no boundary
            // and never touch the ports.
            let ports = StubPorts::default();
            assert!(
                transfer_attachment_boundary_begin(&mut tx, &ports, "cmd-empty", enforced, Vec::new())
                    .await
                    .unwrap()
                    .is_none()
            );
            let scope = boundary_scope(&mut tx, "stock_transfer", "dispatch_evidence", "tr-1").await;
            assert!(
                transfer_attachment_boundary_begin(
                    &mut tx,
                    &ports,
                    "cmd-disabled",
                    InventoryEnforcementMode::Disabled,
                    vec![scope.clone()],
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(ports.events().is_empty());

            // Unbound ports fail loud at the first purchase begin.
            let error = business(
                transfer_attachment_boundary_begin(
                    &mut tx,
                    &DefaultPorts,
                    "cmd-default",
                    enforced,
                    vec![scope.clone()],
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "INVENTORY_TRANSFER_ATTACHMENT_PURCHASE_UNAVAILABLE");

            // Full order: deduped purchase begins in input order,
            // then guards (row locks run as real plan SQL — asserted
            // via pg_locks below); duplicate transfer scope collapses.
            let transit_scope =
                boundary_scope(&mut tx, "inventory_transit", "receipt_evidence", "tt-1").await;
            let ports = StubPorts::default();
            let boundary = transfer_attachment_boundary_begin(
                &mut tx,
                &ports,
                "cmd-1",
                enforced,
                vec![scope.clone(), transit_scope.clone(), scope.clone()],
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(boundary.boundary_keys().len(), 2);
            let before = ports.events();
            assert_eq!(before[0], "begin:company:transfer:tr-1");
            assert_eq!(before[1], "begin:company:transit:tt-1");
            assert!(before
                .iter()
                .any(|event| event.starts_with("authority-guards:a-1:cmd-1:transfer-file-before:")));
            assert!(before.iter().any(|event| event.contains("assert:transfer-file-owner:inventory_guard_transfer_file_owner:")));
            assert!(before.iter().any(|event| event.contains("assert:transfer-file-authority:inventory_guard_transfer_authority:")));
            assert!(before.iter().any(|event| event.contains("assert:transfer-file-owner:inventory_guard_transit_file_owner:")));

            // Row locks are held on this backend after begin.
            for relation in ["inventory_transfers", "inventory_transit", "assignments"] {
                let locks: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM pg_locks WHERE locktype='relation' AND relation=$1::regclass AND granted",
                )
                .bind(relation)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
                assert!(locks >= 1, "expected {relation} lock held, got {locks}");
            }
            // Guard assertions were inserted and cleared in-phase.
            let assertions: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM command_assertions WHERE command_id LIKE 'cmd-1:%'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(assertions, 0);

            // After: flush first, guards, finishes in scope order,
            // then cleanups in key order.
            let mark = ports.events().len();
            transfer_attachment_boundary_after(&mut tx, &ports, &boundary)
                .await
                .unwrap();
            let after = &ports.events()[mark..];
            assert_eq!(after[0], "flush");
            let finish_transfer = after
                .iter()
                .position(|event| event == "finish:company:transfer:tr-1")
                .unwrap();
            let finish_transit = after
                .iter()
                .position(|event| event == "finish:company:transit:tt-1")
                .unwrap();
            let cleanup_first = after
                .iter()
                .position(|event| event == "cleanup:cmd-1:transfer-file-purchase:0")
                .unwrap();
            assert!(finish_transfer < finish_transit && finish_transit < cleanup_first);
            assert!(after
                .iter()
                .any(|event| event.starts_with("authority-guards:a-1:cmd-1:transfer-file-after:")));

            // Guard denial: a tampered witness fails the owner
            // assertion insert with the retained 23514 shape, and
            // the failure mapping yields the retained 409.
            let mut tampered = scope.clone();
            tampered.scope.witness = "bogus-witness".into();
            let ports = StubPorts::default();
            let error = transfer_attachment_boundary_begin(
                &mut tx,
                &ports,
                "cmd-denied",
                enforced,
                vec![tampered],
            )
            .await
            .unwrap_err();
            let mapped = business(error);
            assert_eq!(mapped.kind, FailureKind::Conflict);
            assert_eq!(mapped.code, "TRANSFER_ATTACHMENT_CHANGED");
            assert_eq!(
                mapped.message,
                "The warehouse movement or current file authority changed. Refresh before retrying."
            );

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
