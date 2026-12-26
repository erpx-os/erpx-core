//! Owner-local landed-cost attachment purchase witness for Files
//! operations.
//!
//! Rust port of the retained TypeScript witness chain
//! (`adapters/landed-cost-attachment-purchases.ts`):
//! `landedCostAttachmentPurchaseScope` + the read half of
//! `authorizeLandedCostAttachmentPurchase`, which the retained
//! Files dispatcher runs **after** the generic attachment scope
//! decision and before returning the scope:
//!
//! 1. purchase scope: outside `landed_cost`, or with commerce
//!    enforcement disabled, there is no witness (`None`, no reads);
//!    otherwise the registered `INVENTORY_RD_LANDED_ATTACHMENT_IMAGE`
//!    plan (binds `[id, companyId]`) must resolve the original
//!    landed-cost receipt image — absent is
//!    `404 ATTACHMENT_TARGET_NOT_FOUND`;
//! 2. current-assignment recheck: the registered
//!    `RD_LANDED_ATTACHMENT_FILE_SCOPE` plan (binds
//!    `[id, companyId, branchId, branchId, departmentId,
//!    assignmentId, userId, role]`, verbatim) must still resolve —
//!    absent is `403 LANDED_COST_ATTACHMENT_CHANGED`. The plan
//!    hardcodes the `inventory.read` role grant and requires a
//!    null department bind, exactly as retained;
//! 3. capability checks in retained order over `supply.advanced-
//!    inventory`, `supply.receiving`, `supply.stock` for the
//!    operation purpose (`history` for reads, `settle-existing`
//!    otherwise) through the composition-supplied
//!    [`InventoryPurchaseAccessPort`]. The port exposes booleans
//!    (shadow admits every purpose inside the port), so a denial
//!    surfaces as `403 PACKAGE_REQUIRED` with the retained
//!    `checkPurchasedCapability` message — the draining/inactive/
//!    dependency code split stays composition-side, exactly as in
//!    `marked_count_authority`.
//!
//! Unbound composition fails loud: bind
//! [`UnavailableInventoryPurchaseAccessPort`] only as the explicit
//! unbound default; it errors `INVENTORY_PURCHASE_ACCESS_UNAVAILABLE`
//! instead of admitting. Source read locks, the command boundary
//! (before/after guards over the returned witness) and the
//! `23514 landed-cost-file-` failure mapping stay composition-side,
//! exactly as retained.
//!
//! Composition binding contract: after the Files generic-descriptor
//! scope decision for a `landed_cost` target allows, call
//! [`authorize_landed_cost_attachment_purchase_pg`] on the same
//! connection/transaction (mode resolved by composition; disabled
//! skips with `Ok(None)`), then retain the returned scope's
//! `witness` for its landed-cost source locks and boundary guards.
use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::native_command_sql::{
    INVENTORY_RD_LANDED_ATTACHMENT_IMAGE, RD_LANDED_ATTACHMENT_FILE_SCOPE,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this purchase-witness port.
pub const CONTRACT_VERSION: &str = "inventory.landed-cost-attachment-purchase.v1";

/// The only target type this witness covers (retained
/// `landedCostAttachmentPurchaseScope` gate).
pub const LANDED_COST_ATTACHMENT_TARGET_TYPE: &str = "landed_cost";

/// The scope's headline capability (retained `capability` field).
pub const LANDED_COST_ATTACHMENT_CAPABILITY: &str = "supply.advanced-inventory";

/// Capabilities checked in retained order for the scope purpose.
pub const LANDED_COST_ATTACHMENT_CAPABILITIES: [&str; 3] = [
    "supply.advanced-inventory",
    "supply.receiving",
    "supply.stock",
];

/// Attachment operation, mirroring the TypeScript
/// `AttachmentOperation` union. Only read-vs-non-read is consulted:
/// reads take the `history` purpose, every other operation takes
/// `settle-existing`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LandedCostAttachmentOperation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl LandedCostAttachmentOperation {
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

/// The capability purpose a check runs at (retained
/// `operation === "read" ? "history" : "settle-existing"`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LandedCostAttachmentPurpose {
    History,
    SettleExisting,
}

impl LandedCostAttachmentPurpose {
    pub fn for_operation(operation: LandedCostAttachmentOperation) -> Self {
        if operation.is_read() {
            Self::History
        } else {
            Self::SettleExisting
        }
    }

    /// Retained `CapabilityPurpose` wire spelling.
    pub fn wire(self) -> &'static str {
        match self {
            Self::History => "history",
            Self::SettleExisting => "settle-existing",
        }
    }

    fn granted(self, axes: &InventoryPurchasedAccess) -> bool {
        match self {
            Self::History => axes.history,
            Self::SettleExisting => axes.settle_existing,
        }
    }
}

/// The resolved witness scope (retained
/// `LandedCostAttachmentPurchase`: company, headline capability,
/// purpose, target and the receipt image witness composition feeds
/// to its source locks / command-boundary guard).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostAttachmentPurchaseScope {
    pub company_id: String,
    pub capability: &'static str,
    pub purpose: LandedCostAttachmentPurpose,
    pub target_id: String,
    pub witness: String,
}

/// Fail-loud purchase-access port used when composition has not
/// bound the Commercial catalogue reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInventoryPurchaseAccessPort;

impl InventoryPurchaseAccessPort for UnavailableInventoryPurchaseAccessPort {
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
        "The original landed-cost receipt is unavailable.",
    )
}

fn assignment_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LANDED_COST_ATTACHMENT_CHANGED",
        "The original file assignment is unavailable.",
    )
}

fn package_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This package does not permit the requested work.",
    )
}

/// Retained `landedCostAttachmentPurchaseScope`: `Ok(None)` outside
/// `landed_cost` or in disabled enforcement (no reads either way);
/// otherwise the registered receipt-image plan must resolve.
pub async fn landed_cost_attachment_purchase_scope_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    target_type: &str,
    id: &str,
    purpose: LandedCostAttachmentPurpose,
    mode: InventoryEnforcementMode,
) -> TxResult<Option<LandedCostAttachmentPurchaseScope>> {
    if target_type != LANDED_COST_ATTACHMENT_TARGET_TYPE
        || mode == InventoryEnforcementMode::Disabled
    {
        return Ok(None);
    }
    let witness: Option<String> = sqlx::query_scalar(AssertSqlSafe(
        statement_sql(INVENTORY_RD_LANDED_ATTACHMENT_IMAGE).as_str(),
    ))
    .bind(id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(witness) = witness else {
        return Err(witness_missing().into());
    };
    Ok(Some(LandedCostAttachmentPurchaseScope {
        company_id: actor.company_id.clone(),
        capability: LANDED_COST_ATTACHMENT_CAPABILITY,
        purpose,
        target_id: id.to_owned(),
        witness,
    }))
}

#[derive(Clone, Copy)]
pub struct LandedCostCtx<'a> {
    pub mode: InventoryEnforcementMode,
    pub now: TimestampMillis,
    pub facts: &'a (dyn InventoryPurchaseAccessPort + 'a),
}

/// Retained read half of `authorizeLandedCostAttachmentPurchase`:
/// purchase scope first (404 before any assignment verdict), then
/// the current-assignment recheck plan verbatim, then the three
/// capability checks in order at the operation purpose. `Ok(None)`
/// outside `landed_cost` / in disabled mode so composition falls
/// through exactly as retained.
pub async fn authorize_landed_cost_attachment_purchase_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    target_type: &str,
    id: &str,
    operation: LandedCostAttachmentOperation,
    ctx: LandedCostCtx<'_>,
) -> TxResult<Option<LandedCostAttachmentPurchaseScope>> {
    let LandedCostCtx { mode, now, facts } = ctx;
    let purpose = LandedCostAttachmentPurpose::for_operation(operation);
    let Some(scope) =
        landed_cost_attachment_purchase_scope_pg(connection, actor, target_type, id, purpose, mode)
            .await?
    else {
        return Ok(None);
    };
    let current: Option<i32> = sqlx::query_scalar(AssertSqlSafe(
        statement_sql(RD_LANDED_ATTACHMENT_FILE_SCOPE).as_str(),
    ))
    .bind(id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .bind(actor.branch_id.as_deref())
    .bind(actor.department_id.as_deref())
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .bind(&actor.role)
    .fetch_optional(&mut *connection)
    .await?;
    if current.is_none() {
        return Err(assignment_changed().into());
    }
    let accesses = facts
        .purchased_accesses(
            connection,
            &actor.company_id,
            &LANDED_COST_ATTACHMENT_CAPABILITIES,
            mode,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    for capability in LANDED_COST_ATTACHMENT_CAPABILITIES {
        let axes = accesses.get(capability).copied().unwrap_or(denied);
        if !purpose.granted(&axes) {
            return Err(package_denied().into());
        }
    }
    Ok(Some(scope))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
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

    /// Scripted purchase facts keyed by capability; shadow admits
    /// every purpose inside the port, exactly like retained
    /// `readPurchasedAccesses` / `checkPurchasedCapability`.
    struct FakeFacts {
        axes: BTreeMap<String, InventoryPurchasedAccess>,
    }

    impl FakeFacts {
        fn granted() -> Self {
            let axes = |new_work| InventoryPurchasedAccess {
                new_work,
                settle_existing: true,
                history: true,
            };
            Self {
                axes: BTreeMap::from([
                    ("supply.advanced-inventory".to_owned(), axes(true)),
                    ("supply.receiving".to_owned(), axes(true)),
                    ("supply.stock".to_owned(), axes(true)),
                ]),
            }
        }

        fn deny(&mut self, capability: &str, purpose: LandedCostAttachmentPurpose) {
            let axes = self.axes.entry(capability.to_owned()).or_insert_with(|| {
                InventoryPurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                }
            });
            match purpose {
                LandedCostAttachmentPurpose::History => axes.history = false,
                LandedCostAttachmentPurpose::SettleExisting => axes.settle_existing = false,
            }
        }
    }

    impl Default for FakeFacts {
        fn default() -> Self {
            Self::granted()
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
            let scripted = self.axes.clone();
            Box::pin(async move {
                let granted = mode == InventoryEnforcementMode::Shadow;
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        let axes = if granted {
                            InventoryPurchasedAccess {
                                new_work: true,
                                settle_existing: true,
                                history: true,
                            }
                        } else {
                            scripted
                                .get(*capability)
                                .copied()
                                .unwrap_or(InventoryPurchasedAccess {
                                    new_work: false,
                                    settle_existing: false,
                                    history: false,
                                })
                        };
                        ((*capability).to_owned(), axes)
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
    fn purpose_selection_and_capability_order_match_retained() {
        use LandedCostAttachmentOperation as Op;
        use LandedCostAttachmentPurpose as Purpose;
        assert_eq!(Purpose::for_operation(Op::Read), Purpose::History);
        for operation in [
            Op::Write,
            Op::Bind,
            Op::Publish,
            Op::Withdraw,
            Op::Revoke,
            Op::RevokeHistory,
        ] {
            assert_eq!(Purpose::for_operation(operation), Purpose::SettleExisting);
            assert!(!operation.is_read());
        }
        assert_eq!(Purpose::History.wire(), "history");
        assert_eq!(Purpose::SettleExisting.wire(), "settle-existing");
        assert_eq!(
            LANDED_COST_ATTACHMENT_CAPABILITIES,
            [
                "supply.advanced-inventory",
                "supply.receiving",
                "supply.stock"
            ]
        );
        assert_eq!(
            LANDED_COST_ATTACHMENT_CAPABILITY,
            "supply.advanced-inventory"
        );
        assert_eq!(LANDED_COST_ATTACHMENT_TARGET_TYPE, "landed_cost");
        assert_eq!(Op::from_wire("revoke-history"), Some(Op::RevokeHistory));
        assert_eq!(Op::from_wire("delete"), None);
    }

    // Fixture chain mirrors `landed_cost_work` tests (purchase order →
    // fulfillment → landed cost) plus the IAM assignment the
    // file-scope recheck EXISTS probe reads. Rows land inside the
    // rolled-back test transaction.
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
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('ch-1','company','Chart','THB','maker',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
             ('acc-1','ch-1','company','100','Cash','asset',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('sup-1','company','supplier','SUP','Supplier','THB',0,0);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-1','company','branch-1','WH-1','Warehouse One','active',1);\
             INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
             ('prod-1','company','P-1','Widget','pcs',100,0,'active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('ord-1','company','branch-1',NULL,'purchase','PO-1','sup-1','wh-1','THB','2026-11-01','2026-11-10',100,0,'maker',1,1);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES \
             ('ol-1','ord-1','prod-1','Widget',1000,0,100,0,100,0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) VALUES \
             ('ful-1','ord-1','F-1','2026-11-02','maker',1);\
             INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES \
             ('fl-1','ful-1','ol-1',1000,100,100,0);\
             INSERT INTO inventory_landed_costs(id,company_id,branch_id,fulfillment_id,number,cost_date,description,allocation_method,amount_minor,currency,credit_account_id,status,version,created_by,created_at,updated_at) VALUES \
             ('cost-a','company','branch-1','ful-1','LC-A','2026-11-10','Freight','quantity',12345,'THB','acc-1','submitted',1,'creator-a',1,3000);\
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
    async fn landed_cost_attachment_witness_end_to_end_over_postgres() {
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
            use LandedCostAttachmentOperation as Op;

            // Outside the family and disabled enforcement skip with
            // no reads: unknown ids still resolve to None.
            for (target_type, mode) in [
                ("stock_count", enforced),
                ("landed_cost", InventoryEnforcementMode::Disabled),
            ] {
                let scope = authorize_landed_cost_attachment_purchase_pg(
                    &mut transaction,
                    &actor(),
                    target_type,
                    "cost-missing",
                    Op::Read,
                    LandedCostCtx {
                        mode,
                        now,
                        facts: &granted,
                    },
                )
                .await
                .unwrap();
                assert_eq!(scope, None, "{target_type}");
            }

            // Unknown landed cost: witness miss is 404 and wins over
            // any assignment verdict (witness read runs first).
            let mut stale = actor();
            stale.assignment_id = "a-missing".into();
            let error = authorize_landed_cost_attachment_purchase_pg(
                &mut transaction,
                &stale,
                "landed_cost",
                "cost-missing",
                Op::Read,
                LandedCostCtx {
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
                    "ATTACHMENT_TARGET_NOT_FOUND".into(),
                    "The original landed-cost receipt is unavailable.".into()
                )
            );

            // Happy paths: reads take history, writes settle-existing;
            // the scope carries the receipt witness verbatim.
            let scope = authorize_landed_cost_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "landed_cost",
                "cost-a",
                Op::Read,
                LandedCostCtx {
                    mode: enforced,
                    now,
                    facts: &granted,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.company_id, "company");
            assert_eq!(scope.capability, "supply.advanced-inventory");
            assert_eq!(scope.purpose, LandedCostAttachmentPurpose::History);
            assert_eq!(scope.target_id, "cost-a");
            assert!(scope.witness.contains("cost-a"), "{}", scope.witness);

            let scope = authorize_landed_cost_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "landed_cost",
                "cost-a",
                Op::Bind,
                LandedCostCtx {
                    mode: enforced,
                    now,
                    facts: &granted,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.purpose, LandedCostAttachmentPurpose::SettleExisting);

            // Recheck failures: stale assignment, foreign branch and
            // department binds all collapse to the retained 403
            // (the plan requires a null department bind).
            for mutated in [
                {
                    let mut actor = actor();
                    actor.assignment_id = "a-missing".into();
                    actor
                },
                {
                    let mut actor = actor();
                    actor.branch_id = Some("branch-2".into());
                    actor
                },
                {
                    let mut actor = actor();
                    actor.department_id = Some("dept-1".into());
                    actor
                },
            ] {
                let error = authorize_landed_cost_attachment_purchase_pg(
                    &mut transaction,
                    &mutated,
                    "landed_cost",
                    "cost-a",
                    Op::Read,
                    LandedCostCtx {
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
                        "LANDED_COST_ATTACHMENT_CHANGED".into(),
                        "The original file assignment is unavailable.".into()
                    )
                );
            }

            // Capability denial matrix: any of the three capabilities
            // denying the operation purpose refuses with the
            // retained package message.
            for (capability, purpose, operation) in [
                (
                    "supply.receiving",
                    LandedCostAttachmentPurpose::History,
                    Op::Read,
                ),
                (
                    "supply.stock",
                    LandedCostAttachmentPurpose::SettleExisting,
                    Op::Bind,
                ),
                (
                    "supply.advanced-inventory",
                    LandedCostAttachmentPurpose::SettleExisting,
                    Op::Publish,
                ),
            ] {
                let mut facts = FakeFacts::granted();
                facts.deny(capability, purpose);
                let error = authorize_landed_cost_attachment_purchase_pg(
                    &mut transaction,
                    &actor(),
                    "landed_cost",
                    "cost-a",
                    operation,
                    LandedCostCtx {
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
                    "{capability}"
                );
            }

            // Shadow admits inside the port regardless of grants.
            let mut denied = FakeFacts::granted();
            denied.deny("supply.stock", LandedCostAttachmentPurpose::History);
            let scope = authorize_landed_cost_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "landed_cost",
                "cost-a",
                Op::Read,
                LandedCostCtx {
                    mode: InventoryEnforcementMode::Shadow,
                    now,
                    facts: &denied,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.target_id, "cost-a");

            // Unbound port fails loud after the recheck passes.
            let error = authorize_landed_cost_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "landed_cost",
                "cost-a",
                Op::Read,
                LandedCostCtx {
                    mode: enforced,
                    now,
                    facts: &UnavailableInventoryPurchaseAccessPort,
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
