//! Owner-local transfer/transit attachment purchase witness for
//! Files operations.
//!
//! Rust port of the retained TypeScript witness chain
//! (`adapters/transfer-attachment-purchases.ts` +
//! `requireTransferPurchasedRead` in `adapters/transfer-purchases.ts`),
//! which the retained Files dispatcher runs **after** the generic
//! attachment scope decision and before returning the scope:
//!
//! 1. purchase scope (`transferAttachmentPurchaseScope`): target
//!    types `stock_transfer` / `inventory_transfer` route to the
//!    transfer plans, `inventory_transit` to the transit plans; any
//!    other type, or disabled commerce enforcement, yields no
//!    witness (`None`, no reads). Otherwise the registered
//!    attachment-image plan for the kind (binds `[id, companyId]`)
//!    must resolve — absent is `404 ATTACHMENT_TARGET_NOT_FOUND`.
//!    The scope purpose is `new-work` for `dispatch_evidence`,
//!    otherwise `settle-existing` (the boundary/locks purpose).
//! 2. authorize half (`authorizeTransferAttachmentPurchase`): the
//!    retained `requireTransferPurchasedRead` recheck runs first —
//!    current-assignment (`403 TRANSFER_ACCESS_CHANGED`, three
//!    retained messages in order: department, missing
//!    `inventory.read`, stale assignment via the registered
//!    `INVENTORY_RD_TRANSFER_SCOPE_ALLOWED` probe), then the
//!    `supply.transfers` `history` gate (`403 PACKAGE_REQUIRED`,
//!    retained transfers message), then the scoped purchase-source
//!    read for the kind (`404 TRANSFER_NOT_FOUND` /
//!    `TRANSIT_NOT_FOUND`). Finally the single capability check at
//!    the authorize purpose: reads take `history`, writes take
//!    `new-work` for `dispatch_evidence` and `settle-existing`
//!    otherwise; a denial surfaces as `403 PACKAGE_REQUIRED` with
//!    the retained `checkPurchasedCapability` message (the
//!    draining/inactive/dependency code split stays
//!    composition-side, exactly as in `landed_cost_attachment_purchase`).
//!
//! Unlike the landed-cost witness, the TS authorize half never
//! reads the image plan — the witness belongs to the scope/locks
//! path. To keep the landed-cost port shape (authorize returns the
//! scope composition retains for locks/boundary), this port reads
//! the witness only after every check passes; on that path the
//! purchase-source read has already proved the row exists in the
//! Company, so the image read cannot miss, and the TS error order
//! (recheck → history → source → capability) is preserved exactly.
//!
//! Unbound composition fails loud: bind
//! [`UnavailableTransferPurchaseAccessPort`] only as the explicit
//! unbound default; it errors `INVENTORY_PURCHASE_ACCESS_UNAVAILABLE`
//! instead of admitting. Row/assignment locks, owner/authority
//! boundary guards over the returned witness, and the
//! `23514 transfer-file-` failure mapping stay composition-side,
//! exactly as retained.
//!
//! Composition binding contract: after the Files generic scope
//! decision allows for `stock_transfer` / `inventory_transfer` /
//! `inventory_transit`, call
//! [`authorize_transfer_attachment_purchase_pg`] on the same
//! connection/transaction (mode resolved by composition; disabled
//! skips with `Ok(None)`), and call
//! [`transfer_attachment_purchase_scope_pg`] where the retained
//! service path stages locks/boundary scopes.
use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::native_command_sql::{
    INVENTORY_RD_TRANSFER_SCOPE_ALLOWED, RD_TRANSFER_ATTACHMENT_IMAGE, RD_TRANSFER_PURCHASE_SOURCE,
    RD_TRANSIT_ATTACHMENT_IMAGE, RD_TRANSIT_PURCHASE_SOURCE,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this purchase-witness port.
pub const CONTRACT_VERSION: &str = "inventory.transfer-attachment-purchase.v1";

/// The single capability this witness checks.
pub const TRANSFER_ATTACHMENT_CAPABILITY: &str = "supply.transfers";

/// Warehouse movement kind a target type routes to (retained
/// `TransferPurchaseTarget.kind`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferPurchaseTargetKind {
    Transfer,
    Transit,
}

impl TransferPurchaseTargetKind {
    /// Retained `target.kind` wire spelling.
    pub fn wire(self) -> &'static str {
        match self {
            Self::Transfer => "transfer",
            Self::Transit => "transit",
        }
    }

    fn image_kind(self) -> &'static str {
        match self {
            Self::Transfer => RD_TRANSFER_ATTACHMENT_IMAGE,
            Self::Transit => RD_TRANSIT_ATTACHMENT_IMAGE,
        }
    }

    fn source_kind(self) -> &'static str {
        match self {
            Self::Transfer => RD_TRANSFER_PURCHASE_SOURCE,
            Self::Transit => RD_TRANSIT_PURCHASE_SOURCE,
        }
    }

    fn not_found(self) -> BusinessError {
        BusinessError::new(
            FailureKind::NotFound,
            match self {
                Self::Transfer => "TRANSFER_NOT_FOUND",
                Self::Transit => "TRANSIT_NOT_FOUND",
            },
            "This warehouse movement is unavailable in the current workspace.",
        )
    }
}

/// Pure target routing (retained `kind(type)`): transfers accept
/// both spellings; transit is its own kind; anything else is
/// outside this family and falls through.
pub fn target_kind(target_type: &str) -> Option<TransferPurchaseTargetKind> {
    match target_type {
        "stock_transfer" | "inventory_transfer" => Some(TransferPurchaseTargetKind::Transfer),
        "inventory_transit" => Some(TransferPurchaseTargetKind::Transit),
        _ => None,
    }
}

/// Attachment operation, mirroring the TypeScript
/// `AttachmentOperation` union. Only read-vs-non-read is consulted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferAttachmentOperation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl TransferAttachmentOperation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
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
}

/// Capability purpose (retained `CapabilityPurpose` subset this
/// witness uses).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferAttachmentPurpose {
    NewWork,
    SettleExisting,
    History,
}

impl TransferAttachmentPurpose {
    /// Retained `CapabilityPurpose` wire spelling.
    pub fn wire(self) -> &'static str {
        match self {
            Self::NewWork => "new-work",
            Self::SettleExisting => "settle-existing",
            Self::History => "history",
        }
    }

    /// Scope purpose (locks/boundary): `dispatch_evidence` takes
    /// `new-work`, every other purpose `settle-existing` — reads
    /// included, exactly as retained.
    pub fn scope_for_purpose_key(purpose_key: &str) -> Self {
        if purpose_key == "dispatch_evidence" {
            Self::NewWork
        } else {
            Self::SettleExisting
        }
    }

    /// Authorize-check purpose: reads take `history`; writes take
    /// the scope purpose above.
    pub fn authorize_for(operation: TransferAttachmentOperation, purpose_key: &str) -> Self {
        if operation.is_read() {
            Self::History
        } else {
            Self::scope_for_purpose_key(purpose_key)
        }
    }

    fn granted(self, axes: &InventoryPurchasedAccess) -> bool {
        match self {
            Self::NewWork => axes.new_work,
            Self::SettleExisting => axes.settle_existing,
            Self::History => axes.history,
        }
    }
}

/// The resolved witness scope (retained
/// `TransferAttachmentPurchase`: company, capability, scope
/// purpose, target and the movement image witness composition
/// feeds to its locks/boundary guards).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferAttachmentPurchaseScope {
    pub company_id: String,
    pub capability: &'static str,
    pub purpose: TransferAttachmentPurpose,
    pub target_kind: TransferPurchaseTargetKind,
    pub target_id: String,
    pub witness: String,
}

/// Fail-loud purchase-access port used when composition has not
/// bound the Commercial catalogue reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableTransferPurchaseAccessPort;

impl InventoryPurchaseAccessPort for UnavailableTransferPurchaseAccessPort {
    fn purchased_accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _capabilities: &'a [&'a str],
        _mode: InventoryEnforcementMode,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "INVENTORY_PURCHASE_ACCESS_UNAVAILABLE",
                "Bind the inventory purchase-access port.",
            )
            .into())
        })
    }
}

fn witness_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The original warehouse movement is unavailable.",
    )
}

fn access_changed(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "TRANSFER_ACCESS_CHANGED", message)
}

fn history_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Warehouse transfers require the Supply purchase or retained history.",
    )
}

fn package_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This package does not permit the requested work.",
    )
}

/// Retained `transferAttachmentPurchaseScope`: `Ok(None)` outside
/// the transfer/transit family or in disabled enforcement (no
/// reads either way); otherwise the registered image plan for the
/// kind must resolve.
pub async fn transfer_attachment_purchase_scope_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    target_type: &str,
    purpose_key: &str,
    id: &str,
    mode: InventoryEnforcementMode,
) -> TxResult<Option<TransferAttachmentPurchaseScope>> {
    let Some(kind) = target_kind(target_type) else {
        return Ok(None);
    };
    if mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    let witness: Option<String> =
        sqlx::query_scalar(AssertSqlSafe(statement_sql(kind.image_kind()).as_str()))
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(witness) = witness else {
        return Err(witness_missing().into());
    };
    Ok(Some(TransferAttachmentPurchaseScope {
        company_id: actor.company_id.clone(),
        capability: TRANSFER_ATTACHMENT_CAPABILITY,
        purpose: TransferAttachmentPurpose::scope_for_purpose_key(purpose_key),
        target_kind: kind,
        target_id: id.to_owned(),
        witness,
    }))
}

async fn require_transfer_current(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
) -> TxResult<()> {
    if actor.department_id.is_some() {
        return Err(access_changed("Choose a current inventory assignment.").into());
    }
    if !actor.has_inventory_read {
        return Err(access_changed("Choose a current authorized warehouse assignment.").into());
    }
    let allowed: bool = sqlx::query_scalar(AssertSqlSafe(
        statement_sql(INVENTORY_RD_TRANSFER_SCOPE_ALLOWED).as_str(),
    ))
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .bind(&actor.role)
    .bind("inventory.read")
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .fetch_one(&mut *connection)
    .await?;
    if !allowed {
        return Err(
            access_changed("The original warehouse assignment is no longer current.").into(),
        );
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub struct TransferAttachmentCtx<'a> {
    pub mode: InventoryEnforcementMode,
    pub now: TimestampMillis,
    pub facts: &'a (dyn InventoryPurchaseAccessPort + 'a),
}

/// Retained read half of `authorizeTransferAttachmentPurchase`:
/// `requireTransferPurchasedRead` (current assignment → transfers
/// history gate → scoped source read) then the single capability
/// check at the authorize purpose. `Ok(None)` outside the family /
/// in disabled mode so composition falls through exactly as
/// retained; on success returns the witness scope (image read last,
/// after every check — see module docs).
pub async fn authorize_transfer_attachment_purchase_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    target_type: &str,
    purpose_key: &str,
    id: &str,
    operation: TransferAttachmentOperation,
    ctx: TransferAttachmentCtx<'_>,
) -> TxResult<Option<TransferAttachmentPurchaseScope>> {
    let TransferAttachmentCtx { mode, now, facts } = ctx;
    let Some(kind) = target_kind(target_type) else {
        return Ok(None);
    };
    if mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    require_transfer_current(connection, actor).await?;
    let accesses = facts
        .purchased_accesses(
            connection,
            &actor.company_id,
            &[TRANSFER_ATTACHMENT_CAPABILITY],
            mode,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    let axes = accesses
        .get(TRANSFER_ATTACHMENT_CAPABILITY)
        .copied()
        .unwrap_or(denied);
    if !axes.history {
        return Err(history_required().into());
    }
    let source: Option<String> =
        sqlx::query_scalar(AssertSqlSafe(statement_sql(kind.source_kind()).as_str()))
            .bind(id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?;
    if source.is_none() {
        return Err(kind.not_found().into());
    }
    let purpose = TransferAttachmentPurpose::authorize_for(operation, purpose_key);
    if !purpose.granted(&axes) {
        return Err(package_denied().into());
    }
    let witness: Option<String> =
        sqlx::query_scalar(AssertSqlSafe(statement_sql(kind.image_kind()).as_str()))
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(witness) = witness else {
        return Err(witness_missing().into());
    };
    Ok(Some(TransferAttachmentPurchaseScope {
        company_id: actor.company_id.clone(),
        capability: TRANSFER_ATTACHMENT_CAPABILITY,
        purpose: TransferAttachmentPurpose::scope_for_purpose_key(purpose_key),
        target_kind: kind,
        target_id: id.to_owned(),
        witness,
    }))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use TransferAttachmentOperation as Op;
    use TransferAttachmentPurpose as Purpose;
    use sqlx::Connection;

    const NOW: i64 = 1_700_000_000_000;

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

    /// Scripted `supply.transfers` axes; shadow admits every
    /// purpose inside the port, exactly like retained.
    struct FakeFacts {
        axes: InventoryPurchasedAccess,
    }

    impl FakeFacts {
        fn granted() -> Self {
            Self {
                axes: InventoryPurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                },
            }
        }
    }

    impl InventoryPurchaseAccessPort for FakeFacts {
        fn purchased_accesses<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _company: &'a str,
            capabilities: &'a [&'a str],
            mode: InventoryEnforcementMode,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
            let axes = self.axes;
            Box::pin(async move {
                let granted = mode == InventoryEnforcementMode::Shadow;
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        (
                            (*capability).to_owned(),
                            if granted {
                                InventoryPurchasedAccess {
                                    new_work: true,
                                    settle_existing: true,
                                    history: true,
                                }
                            } else {
                                axes
                            },
                        )
                    })
                    .collect())
            })
        }
    }

    fn code(error: Error) -> (FailureKind, String, String) {
        match error {
            PgTransactionError::Business(error) => (
                error.kind,
                error.code.to_string(),
                error.message.to_string(),
            ),
            PgTransactionError::Persistence(error) => {
                panic!("business error must stay business: {error:?}")
            }
        }
    }

    #[test]
    fn family_routing_and_purpose_matrix_match_retained() {
        use TransferPurchaseTargetKind as Kind;
        assert_eq!(target_kind("stock_transfer"), Some(Kind::Transfer));
        assert_eq!(target_kind("inventory_transfer"), Some(Kind::Transfer));
        assert_eq!(target_kind("inventory_transit"), Some(Kind::Transit));
        assert_eq!(target_kind("landed_cost"), None);
        assert_eq!(target_kind("stock_count"), None);
        assert_eq!(Kind::Transfer.wire(), "transfer");
        assert_eq!(Kind::Transit.wire(), "transit");

        // Scope purpose: dispatch_evidence → new-work, else settle.
        assert_eq!(
            Purpose::scope_for_purpose_key("dispatch_evidence"),
            Purpose::NewWork
        );
        assert_eq!(
            Purpose::scope_for_purpose_key("receipt_evidence"),
            Purpose::SettleExisting
        );
        assert_eq!(
            Purpose::scope_for_purpose_key("loss_evidence"),
            Purpose::SettleExisting
        );

        // Authorize purpose: reads always history; writes follow scope.
        assert_eq!(
            Purpose::authorize_for(Op::Read, "dispatch_evidence"),
            Purpose::History
        );
        assert_eq!(
            Purpose::authorize_for(Op::Read, "receipt_evidence"),
            Purpose::History
        );
        assert_eq!(
            Purpose::authorize_for(Op::Bind, "dispatch_evidence"),
            Purpose::NewWork
        );
        assert_eq!(
            Purpose::authorize_for(Op::Publish, "loss_evidence"),
            Purpose::SettleExisting
        );
        assert_eq!(Purpose::NewWork.wire(), "new-work");
        assert_eq!(Purpose::SettleExisting.wire(), "settle-existing");
        assert_eq!(Purpose::History.wire(), "history");
        assert_eq!(TRANSFER_ATTACHMENT_CAPABILITY, "supply.transfers");
        assert_eq!(Op::from_wire("revoke-history"), Some(Op::RevokeHistory));
        assert_eq!(Op::from_wire("delete"), None);
    }

    // Fixture mirrors `transfer_work`/`transit_work` rows: one plain
    // transfer and one transit-mode transfer with its transit child,
    // both branch-1 → branch-1, plus the IAM assignment the
    // scope-allowed probe reads. Rows land inside the rolled-back
    // test transaction.
    const FIXTURE_SQL: &str = "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','counter','Counter',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','counter',1,'[\"inventory.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-1','counter-1','counter','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','one','Branch One','company','branch-1'),\
             ('branch-2','branch','two','Branch Two','company','branch-2');\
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

    #[tokio::test]
    async fn transfer_attachment_witness_end_to_end_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            sqlx::raw_sql(FIXTURE_SQL)
                .execute(&mut *transaction)
                .await
                .unwrap();
            let now = TimestampMillis::new(NOW);
            let granted = FakeFacts::granted();
            let enforced = InventoryEnforcementMode::Enforced;

            // Outside the family and disabled enforcement skip with
            // no reads: unknown ids still resolve to None.
            for (target_type, mode) in [
                ("landed_cost", enforced),
                ("stock_transfer", InventoryEnforcementMode::Disabled),
            ] {
                let authorize = authorize_transfer_attachment_purchase_pg(
                    &mut transaction,
                    &actor(),
                    target_type,
                    "dispatch_evidence",
                    "tr-missing",
                    Op::Read,
                    TransferAttachmentCtx {
                        mode,
                        now,
                        facts: &granted,
                    },
                )
                .await
                .unwrap();
                assert_eq!(authorize, None, "{target_type}");
                let scope = transfer_attachment_purchase_scope_pg(
                    &mut transaction,
                    &actor(),
                    target_type,
                    "dispatch_evidence",
                    "tr-missing",
                    mode,
                )
                .await
                .unwrap();
                assert_eq!(scope, None, "{target_type}");
            }

            // Scope witness: both transfer spellings read the transfer
            // image; transit reads its own; scope purpose follows
            // purposeKey only.
            for (target_type, id, purpose_key, kind, purpose) in [
                (
                    "stock_transfer",
                    "tr-1",
                    "dispatch_evidence",
                    TransferPurchaseTargetKind::Transfer,
                    Purpose::NewWork,
                ),
                (
                    "inventory_transfer",
                    "tr-1",
                    "receipt_evidence",
                    TransferPurchaseTargetKind::Transfer,
                    Purpose::SettleExisting,
                ),
                (
                    "inventory_transit",
                    "tt-1",
                    "loss_evidence",
                    TransferPurchaseTargetKind::Transit,
                    Purpose::SettleExisting,
                ),
            ] {
                let scope = transfer_attachment_purchase_scope_pg(
                    &mut transaction,
                    &actor(),
                    target_type,
                    purpose_key,
                    id,
                    enforced,
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(scope.target_kind, kind, "{target_type}");
                assert_eq!(scope.purpose, purpose, "{target_type}");
                assert_eq!(scope.capability, "supply.transfers");
                assert_eq!(scope.target_id, id);
                assert!(scope.witness.contains(id), "{}", scope.witness);
            }

            // Scope witness miss is the retained 404.
            let error = transfer_attachment_purchase_scope_pg(
                &mut transaction,
                &actor(),
                "stock_transfer",
                "dispatch_evidence",
                "tr-missing",
                enforced,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (
                    FailureKind::NotFound,
                    "ATTACHMENT_TARGET_NOT_FOUND".into(),
                    "The original warehouse movement is unavailable.".into()
                )
            );

            // Authorize happy paths per family/purpose: read takes
            // history (scope purpose stays settle for receipts); a
            // dispatch write takes new-work; scope purpose follows
            // purposeKey, witness is the movement image.
            let read_scope = authorize_transfer_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "inventory_transfer",
                "receipt_evidence",
                "tr-1",
                Op::Read,
                TransferAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &granted,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(read_scope.purpose, Purpose::SettleExisting);
            assert!(read_scope.witness.contains("tr-1"));

            let dispatch_scope = authorize_transfer_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "stock_transfer",
                "dispatch_evidence",
                "tr-1",
                Op::Bind,
                TransferAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &granted,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(dispatch_scope.purpose, Purpose::NewWork);

            let transit_scope = authorize_transfer_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "inventory_transit",
                "receipt_evidence",
                "tt-1",
                Op::Write,
                TransferAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &granted,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(
                transit_scope.target_kind,
                TransferPurchaseTargetKind::Transit
            );

            // Current-assignment recheck, retained messages in order:
            // department, missing permission, stale assignment.
            for (mutated, message) in [
                (
                    {
                        let mut actor = actor();
                        actor.department_id = Some("dept-1".into());
                        actor
                    },
                    "Choose a current inventory assignment.",
                ),
                (
                    {
                        let mut actor = actor();
                        actor.has_inventory_read = false;
                        actor
                    },
                    "Choose a current authorized warehouse assignment.",
                ),
                (
                    {
                        let mut actor = actor();
                        actor.assignment_id = "a-missing".into();
                        actor
                    },
                    "The original warehouse assignment is no longer current.",
                ),
            ] {
                let error = authorize_transfer_attachment_purchase_pg(
                    &mut transaction,
                    &mutated,
                    "stock_transfer",
                    "dispatch_evidence",
                    "tr-1",
                    Op::Read,
                    TransferAttachmentCtx {
                        mode: enforced,
                        now,
                        facts: &granted,
                    },
                )
                .await
                .unwrap_err();
                assert_eq!(
                    code(error),
                    (
                        FailureKind::Forbidden,
                        "TRANSFER_ACCESS_CHANGED".into(),
                        message.to_owned()
                    )
                );
            }

            // History gate wins over the source read: denied history
            // with a missing id still reports PACKAGE_REQUIRED.
            let denied_history = FakeFacts {
                axes: InventoryPurchasedAccess {
                    history: false,
                    ..FakeFacts::granted().axes
                },
            };
            let error = authorize_transfer_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "stock_transfer",
                "dispatch_evidence",
                "tr-missing",
                Op::Read,
                TransferAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &denied_history,
                },
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED".into(),
                    "Warehouse transfers require the Supply purchase or retained history.".into()
                )
            );

            // Scoped source misses carry the per-kind 404 code:
            // unknown id, and a foreign-branch actor (holding
            // assignment passes the probe; branch predicate misses).
            let mut foreign = actor();
            foreign.branch_id = Some("branch-2".into());
            for (target_type, id, mutated, expected_code) in [
                (
                    "stock_transfer",
                    "tr-missing",
                    actor(),
                    "TRANSFER_NOT_FOUND",
                ),
                (
                    "inventory_transit",
                    "tt-missing",
                    actor(),
                    "TRANSIT_NOT_FOUND",
                ),
                (
                    "stock_transfer",
                    "tr-1",
                    foreign.clone(),
                    "TRANSFER_NOT_FOUND",
                ),
            ] {
                let error = authorize_transfer_attachment_purchase_pg(
                    &mut transaction,
                    &mutated,
                    target_type,
                    "dispatch_evidence",
                    id,
                    Op::Read,
                    TransferAttachmentCtx {
                        mode: enforced,
                        now,
                        facts: &granted,
                    },
                )
                .await
                .unwrap_err();
                assert_eq!(
                    code(error),
                    (
                        FailureKind::NotFound,
                        expected_code.to_owned(),
                        "This warehouse movement is unavailable in the current workspace.".into()
                    ),
                    "{target_type} {id}"
                );
            }

            // Capability denial at the authorize purpose: read needs
            // history (already gated above with its own message for
            // the check itself is the same axes — settle below uses
            // the package message), dispatch writes need new-work,
            // other writes need settle-existing.
            for (purpose_key, operation, axes) in [
                (
                    "dispatch_evidence",
                    Op::Bind,
                    InventoryPurchasedAccess {
                        new_work: false,
                        ..FakeFacts::granted().axes
                    },
                ),
                (
                    "receipt_evidence",
                    Op::Write,
                    InventoryPurchasedAccess {
                        settle_existing: false,
                        ..FakeFacts::granted().axes
                    },
                ),
            ] {
                let facts = FakeFacts { axes };
                let error = authorize_transfer_attachment_purchase_pg(
                    &mut transaction,
                    &actor(),
                    "stock_transfer",
                    purpose_key,
                    "tr-1",
                    operation,
                    TransferAttachmentCtx {
                        mode: enforced,
                        now,
                        facts: &facts,
                    },
                )
                .await
                .unwrap_err();
                assert_eq!(
                    code(error),
                    (
                        FailureKind::Forbidden,
                        "PACKAGE_REQUIRED".into(),
                        "This package does not permit the requested work.".into()
                    ),
                    "{purpose_key}"
                );
            }

            // Shadow admits inside the port regardless of grants.
            let denied_all = FakeFacts {
                axes: InventoryPurchasedAccess {
                    new_work: false,
                    settle_existing: false,
                    history: false,
                },
            };
            let scope = authorize_transfer_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "stock_transfer",
                "dispatch_evidence",
                "tr-1",
                Op::Bind,
                TransferAttachmentCtx {
                    mode: InventoryEnforcementMode::Shadow,
                    now,
                    facts: &denied_all,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.target_id, "tr-1");

            // Unbound port fails loud after the recheck passes.
            let error = authorize_transfer_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "stock_transfer",
                "dispatch_evidence",
                "tr-1",
                Op::Bind,
                TransferAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &UnavailableTransferPurchaseAccessPort,
                },
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (
                    FailureKind::Unavailable,
                    "INVENTORY_PURCHASE_ACCESS_UNAVAILABLE".into(),
                    "Bind the inventory purchase-access port.".into()
                )
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
