//! Owner-local order-flow reads for Workflow flow resolution (`order`).
//!
//! Exact Rust port of the read half of the retained TypeScript
//! `requireCommerceFlowHistory` + `commerceDocumentFlow`
//! (`adapters/workflow-purchases.ts`, `adapters/purchase-boundary.ts`,
//! `adapters/record-purchases.ts`) and of the commerce facts the retained
//! `definitions()` order branch consumes (`has_service_lines` via
//! `readServiceOrder`, pending/ready/stock-GL fulfillment witnesses):
//!
//! 1. commerce package-enforcement mode (disabled admits with no access
//!    fact and no source check, exactly like the retained early return);
//! 2. the scoped purchase source (`RD_PURCHASE_SOURCE_ORDER`): more than
//!    one row is `409 COMMERCE_SOURCE_AMBIGUOUS`, no row is
//!    `404 FLOW_NOT_FOUND`, and a company/branch/department mismatch is
//!    the retained scoped `404 ORDER_NOT_FOUND`;
//! 3. the retained `commerce.read` permission fact and the current
//!    assignment scope (`RD_PURCHASE_SCOPE_ALLOWED`) —
//!    `403 COMMERCE_ACCESS_CHANGED`;
//! 4. the kind capability's `history` purpose via the composition-bound
//!    [`CommercePurchaseAccessPort`] — an enforced denial is the
//!    catalogue decision code with the retained message.
//!
//! The decoration inputs are the returned access fact plus the record's
//! `kind`/`state`: retained `canAct` is
//! `(draft|submitted OR quote+confirmed) ? newWork : settleExisting`
//! ([`commerce_flow_can_act`]); a granted history fact (step 4) is
//! exactly the retained `commerceWorkAccess` history precondition, so
//! the decoration's separate work-access re-read is folded into the
//! guard, as in the retained guard-then-decorate order.
//!
//! Every statement is reused from the registered Commerce read plans
//! (`native_commerce_read_sql::read_statement`) or the lane-14 document
//! plan (`native_lane_14::statement_for`/`render`); no SQL literal is
//! duplicated here. The retained current-authority command-assertion
//! batches (`workContextGuards`/`iamMutationGuards`) are write-path
//! assertions and stay with the retained command boundary, exactly as
//! in the Inventory/People-Workforce flow-guard ports. Reads run on the
//! caller's connection; this module opens none and commits nothing.
use crate::adapters::native_commerce_read_sql::{
    RD_FLOW_DEFINITIONS_READY, RD_FLOW_DEFINITIONS_STOCK_GL, RD_FLOW_FULFILLMENT_PENDING,
    RD_FLOW_SERVICE_ORDER, RD_PURCHASE_SCOPE_ALLOWED, RD_PURCHASE_SOURCE_ORDER, read_statement,
};
use crate::adapters::native_lane_14::domain::{expected_columns, unavailable};
use crate::adapters::native_lane_14::{LaneKind, render, statement_for};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_workflow_server::public::flow_resolution::FlowResolutionActor;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, Column, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the retained guard reads. Composition projects its
/// authorized context onto these fields; `has_commerce_read` is the
/// retained `hasPermission(actor, "commerce.read")` result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceFlowActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_commerce_read: bool,
}

/// The enforced-history denial codes of the Commercial catalogue
/// decision (`purchasedCapability`), carried as static codes because
/// `BusinessError.code` is `&'static str`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommerceHistoryDenial {
    PackageRequired,
    PackageDraining,
    PackageInactive,
    DependencyRequired,
}

impl CommerceHistoryDenial {
    pub fn as_code(&self) -> &'static str {
        match self {
            CommerceHistoryDenial::PackageRequired => "PACKAGE_REQUIRED",
            CommerceHistoryDenial::PackageDraining => "PACKAGE_DRAINING",
            CommerceHistoryDenial::PackageInactive => "PACKAGE_INACTIVE",
            CommerceHistoryDenial::DependencyRequired => "DEPENDENCY_REQUIRED",
        }
    }
}

/// The purchased-access subset the flow decoration consumes
/// (`undefined` in TS when enforcement is disabled).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommercePurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    /// The catalogue denial code when `history` is denied; composition
    /// maps the Commercial decision code onto this closed set.
    pub history_denial: Option<CommerceHistoryDenial>,
}

/// Retained commerce enforcement modes (`ERPX_COMMERCE_PACKAGE_ENFORCEMENT`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommerceEnforcementMode {
    Disabled,
    Shadow,
    Enforced,
}

/// Commercial purchase facts bound by composition: per-capability
/// new-work/settle-existing/history decisions for one company at `now`,
/// exactly the retained `readPurchasedAccesses` result (shadow admits
/// every purpose without denying). Composition binds the Commercial
/// catalogue reader here; this crate carries no Commercial dependency.
pub trait CommercePurchaseAccessPort: Send + Sync {
    fn purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: CommerceEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, CommercePurchasedAccess>, BusinessError>;
}

/// Retained `commerceKindCapability`: quote → sales.quotes, sales →
/// sales.orders, everything else (purchase) → supply.purchasing.
pub fn commerce_kind_capability(kind: &str) -> &'static str {
    match kind {
        "quote" => "sales.quotes",
        "sales" => "sales.orders",
        _ => "supply.purchasing",
    }
}

/// Retained decoration new-work predicate (`commerceWorkAccess`):
/// draft/submitted, or a confirmed quote.
pub fn commerce_flow_new_work(kind: &str, state: &str) -> bool {
    state == "draft" || state == "submitted" || (kind == "quote" && state == "confirmed")
}

/// Retained `commerceDocumentFlow` can-act result for one access fact:
/// disabled enforcement (`None`) leaves the view unchanged; otherwise
/// new-work states need `new_work` and all other states need
/// `settle_existing`. The history precondition is enforced by
/// [`require_order_flow_read`], exactly as the retained guard runs
/// before the retained decoration.
pub fn commerce_flow_can_act(
    access: Option<&CommercePurchasedAccess>,
    kind: &str,
    state: &str,
) -> bool {
    match access {
        None => true,
        Some(access) => {
            if commerce_flow_new_work(kind, state) {
                access.new_work
            } else {
                access.settle_existing
            }
        }
    }
}

/// Whether the retained decoration zeroes `canManage` for this item.
pub fn commerce_flow_manage_blocked(
    access: Option<&CommercePurchasedAccess>,
    kind: &str,
    state: &str,
) -> bool {
    !commerce_flow_can_act(access, kind, state)
}

/// The order record subset the retained `definitions()` order branch
/// and the decoration consume, from the lane-14 document plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceOrderFlowRecord {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub kind: String,
    pub state: String,
    pub version: i64,
    pub created_by: String,
}

/// The commerce facts of one `order` flow item. `record: None` (absent
/// or foreign-company id) mirrors the retained flow-record read: no
/// service-line witness and no fulfillment witnesses are read.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommerceOrderFlowFacts {
    pub record: Option<CommerceOrderFlowRecord>,
    pub has_service_lines: bool,
    pub fulfillment_pending: bool,
    pub fulfillment_ready: bool,
    pub fulfillment_stock_gl: bool,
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

fn statement_sql(kind: &str) -> String {
    let statement = read_statement(kind).expect("commerce order-flow statement must be registered");
    numbered(statement.sql)
}

/// Retained `commercePackageEnforcementMode` mirror (same shape as the
/// other owner resolvers: unknown values fail closed with the
/// configuration code, non-disabled modes require the local environment).
fn commerce_enforcement_mode() -> Result<CommerceEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .ok()
        .as_deref()
        .unwrap_or("disabled")
    {
        "disabled" => CommerceEnforcementMode::Disabled,
        "shadow" => CommerceEnforcementMode::Shadow,
        "enforced" => CommerceEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != CommerceEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMMERCE_ACCESS_CHANGED",
        "Choose a current authorized Commerce work role.",
    )
}

struct SourceRow {
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    kind: String,
}

async fn purchase_source(connection: &mut PgConnection, id: &str) -> TxResult<Vec<SourceRow>> {
    let rows = sqlx::query(AssertSqlSafe(
        statement_sql(RD_PURCHASE_SOURCE_ORDER).as_str(),
    ))
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            Ok(SourceRow {
                company_id: row.try_get("company_id")?,
                branch_id: row.try_get("branch_id")?,
                department_id: row.try_get("department_id")?,
                kind: row.try_get("kind")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?)
}

async fn scope_allowed(
    connection: &mut PgConnection,
    actor: &CommerceFlowActor,
    source: &SourceRow,
) -> TxResult<bool> {
    Ok(sqlx::query_scalar::<_, bool>(AssertSqlSafe(
        statement_sql(RD_PURCHASE_SCOPE_ALLOWED).as_str(),
    ))
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .bind(&actor.role)
    .bind("commerce.read")
    .bind(&source.company_id)
    .bind(source.branch_id.as_deref())
    .bind(source.department_id.as_deref())
    .fetch_one(&mut *connection)
    .await?)
}

/// Retained `requireCommerceFlowHistory` + decoration access read half
/// for one order record. Composition binds the purchase facts port.
pub async fn require_order_flow_read(
    connection: &mut PgConnection,
    actor: &CommerceFlowActor,
    id: &str,
    now: TimestampMillis,
    facts: &dyn CommercePurchaseAccessPort,
) -> TxResult<Option<CommercePurchasedAccess>> {
    order_flow_read(
        connection,
        actor,
        id,
        now,
        commerce_enforcement_mode()?,
        facts,
    )
    .await
}

async fn order_flow_read(
    connection: &mut PgConnection,
    actor: &CommerceFlowActor,
    id: &str,
    now: TimestampMillis,
    mode: CommerceEnforcementMode,
    facts: &dyn CommercePurchaseAccessPort,
) -> TxResult<Option<CommercePurchasedAccess>> {
    if mode == CommerceEnforcementMode::Disabled {
        return Ok(None);
    }
    let rows = purchase_source(connection, id).await?;
    if rows.len() > 1 {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "COMMERCE_SOURCE_AMBIGUOUS",
            "Reconcile this invoice's actual Commerce sources.",
        )
        .into());
    }
    let Some(source) = rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "FLOW_NOT_FOUND",
            "Workflow document not found in this workspace.",
        )
        .into());
    };
    if source.company_id != actor.company_id
        || actor
            .branch_id
            .as_deref()
            .is_some_and(|branch| source.branch_id.as_deref() != Some(branch))
        || actor
            .department_id
            .as_deref()
            .is_some_and(|department| source.department_id.as_deref() != Some(department))
    {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ORDER_NOT_FOUND",
            "Order not found in this workspace.",
        )
        .into());
    }
    if !actor.has_commerce_read {
        return Err(access_changed().into());
    }
    if !scope_allowed(connection, actor, &source).await? {
        return Err(access_changed().into());
    }
    let capability = commerce_kind_capability(&source.kind);
    let accesses = facts
        .purchased_accesses(connection, &actor.company_id, &[capability], mode, now)
        .await?;
    let access = accesses
        .get(capability)
        .copied()
        .unwrap_or(CommercePurchasedAccess {
            new_work: false,
            settle_existing: false,
            history: false,
            history_denial: Some(CommerceHistoryDenial::PackageRequired),
        });
    if mode == CommerceEnforcementMode::Enforced && !access.history {
        let code = access
            .history_denial
            .unwrap_or(CommerceHistoryDenial::PackageRequired)
            .as_code();
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            code,
            "This package does not permit the requested work.",
        )
        .into());
    }
    Ok(Some(access))
}

async fn witness(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Option<String>],
) -> TxResult<bool> {
    let mut query = sqlx::query_scalar::<_, i32>(AssertSqlSafe(statement_sql(kind).as_str()));
    for bind in binds {
        query = query.bind(bind.clone());
    }
    Ok(query.fetch_optional(&mut *connection).await?.is_some())
}

async fn order_record(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<Option<CommerceOrderFlowRecord>> {
    let statement = render(statement_for(LaneKind::Document));
    let row = sqlx::query(AssertSqlSafe(statement.as_str()))
        .bind(company_id)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let names: BTreeSet<&str> = row.columns().iter().map(|column| column.name()).collect();
    if names != expected_columns() {
        return Err(unavailable().into());
    }
    Ok(Some(CommerceOrderFlowRecord {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        kind: row.try_get("kind")?,
        state: row.try_get("state")?,
        version: row.try_get("version")?,
        created_by: row.try_get("created_by")?,
    }))
}

/// The commerce facts of one `order` flow item on the caller's
/// connection, exactly the retained per-item reads: the company-scoped
/// record (lane-14 document plan), `readServiceOrder`, and the
/// pending/ready/stock-GL fulfillment witnesses. Callers run
/// [`require_order_flow_read`] first, as the retained adapter does;
/// the witnesses bind the order id and company id.
pub async fn read_order_flow_facts(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<CommerceOrderFlowFacts> {
    let Some(record) = order_record(connection, company_id, id).await? else {
        return Ok(CommerceOrderFlowFacts::default());
    };
    let order_id = Some(id.to_owned());
    Ok(CommerceOrderFlowFacts {
        has_service_lines: witness(
            connection,
            RD_FLOW_SERVICE_ORDER,
            &[order_id.clone(), Some(company_id.to_owned())],
        )
        .await?,
        fulfillment_pending: witness(
            connection,
            RD_FLOW_FULFILLMENT_PENDING,
            &[order_id.clone(), Some(company_id.to_owned())],
        )
        .await?,
        fulfillment_ready: witness(
            connection,
            RD_FLOW_DEFINITIONS_READY,
            &[order_id.clone(), Some(company_id.to_owned())],
        )
        .await?,
        fulfillment_stock_gl: witness(
            connection,
            RD_FLOW_DEFINITIONS_STOCK_GL,
            &[order_id, Some(company_id.to_owned())],
        )
        .await?,
        record: Some(record),
    })
}

/// Workflow `CommerceOrderFlowFactsPort` binding (adapter shape):
/// the commerce facts read above, projected by composition onto
/// the workflow `OrderFlowFacts` (1:1 field copy) in the trait
/// impl it writes. `None` mirrors the absent-record arm exactly
/// (missing or foreign-company order id); actor branch/department
/// scope does not filter the facts read — the retained
/// `workflowDocument` record read is company-scoped only, and
/// scope enforcement lives in the resolver's purchase guard, as
/// retained. The workflow trait itself cannot be implemented
/// outside the workflow crate today because `OrderFlowFacts` is
/// not re-exported from workflow's public surface (see the public
/// module docs); this inherent method carries the identical
/// inputs/outputs minus the workflow fact type name.
pub struct PgCommerceOrderFlowFacts;

impl PgCommerceOrderFlowFacts {
    /// Read the workflow order facts for one order id under the
    /// actor's company: `None` when the record is absent or
    /// foreign-company, otherwise the commerce facts (whose
    /// `record` is present by construction).
    pub async fn order_facts(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        id: &str,
        _now: TimestampMillis,
    ) -> TxResult<Option<CommerceOrderFlowFacts>> {
        let facts = read_order_flow_facts(connection, &actor.company_id, id).await?;
        Ok(if facts.record.is_none() {
            None
        } else {
            Some(facts)
        })
    }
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
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> CommerceFlowActor {
        CommerceFlowActor {
            user_id: "creator".into(),
            assignment_id: "assignment-creator".into(),
            role: "sales_operator".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            has_commerce_read: true,
        }
    }

    /// Scripted purchase facts: shadow admits every purpose, otherwise
    /// the scripted per-capability access is returned verbatim.
    struct FakeFacts {
        by_capability: BTreeMap<String, CommercePurchasedAccess>,
        calls: Mutex<Vec<(String, String)>>,
    }

    impl FakeFacts {
        fn one(capability: &str, access: CommercePurchasedAccess) -> Self {
            Self {
                by_capability: BTreeMap::from([(capability.to_owned(), access)]),
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl CommercePurchaseAccessPort for FakeFacts {
        fn purchased_accesses<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            company: &'a str,
            capabilities: &'a [&'a str],
            mode: CommerceEnforcementMode,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, BTreeMap<String, CommercePurchasedAccess>, BusinessError> {
            for capability in capabilities {
                self.calls
                    .lock()
                    .unwrap()
                    .push((company.to_owned(), (*capability).to_owned()));
            }
            let scripted = self.by_capability.clone();
            Box::pin(async move {
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        let access = if mode == CommerceEnforcementMode::Shadow {
                            CommercePurchasedAccess {
                                new_work: true,
                                settle_existing: true,
                                history: true,
                                history_denial: None,
                            }
                        } else {
                            scripted
                                .get(*capability)
                                .copied()
                                .unwrap_or(CommercePurchasedAccess {
                                    new_work: false,
                                    settle_existing: false,
                                    history: false,
                                    history_denial: Some(CommerceHistoryDenial::PackageRequired),
                                })
                        };
                        ((*capability).to_owned(), access)
                    })
                    .collect())
            })
        }
    }

    fn granted() -> CommercePurchasedAccess {
        CommercePurchasedAccess {
            new_work: true,
            settle_existing: false,
            history: true,
            history_denial: None,
        }
    }

    #[test]
    fn kind_capability_and_decoration_predicates_match_retained_ts() {
        assert_eq!(commerce_kind_capability("quote"), "sales.quotes");
        assert_eq!(commerce_kind_capability("sales"), "sales.orders");
        assert_eq!(commerce_kind_capability("purchase"), "supply.purchasing");
        // Retained ternary defaults every other kind to purchasing.
        assert_eq!(commerce_kind_capability("unknown"), "supply.purchasing");

        for (kind, state, expected) in [
            ("sales", "draft", true),
            ("sales", "submitted", true),
            ("sales", "confirmed", false),
            ("purchase", "partially_fulfilled", false),
            ("purchase", "fulfilled", false),
            ("quote", "confirmed", true),
            ("quote", "draft", true),
            ("quote", "converted", false),
        ] {
            assert_eq!(
                commerce_flow_new_work(kind, state),
                expected,
                "{kind}/{state}"
            );
        }

        let access = granted();
        // Disabled enforcement leaves the view unchanged.
        assert!(commerce_flow_can_act(None, "sales", "fulfilled"));
        assert!(!commerce_flow_manage_blocked(None, "sales", "fulfilled"));
        // New-work states read new_work; retained states read settle.
        assert!(commerce_flow_can_act(Some(&access), "sales", "draft"));
        assert!(commerce_flow_can_act(Some(&access), "quote", "confirmed"));
        assert!(!commerce_flow_can_act(Some(&access), "sales", "fulfilled"));
        assert!(!commerce_flow_can_act(
            Some(&access),
            "purchase",
            "confirmed"
        ));
        assert!(commerce_flow_manage_blocked(
            Some(&access),
            "sales",
            "fulfilled"
        ));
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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
             ('other-branch','branch','other-branch','Other branch',NULL,'company',NULL,'active',1);\
             INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
             ('company','creator','local:creator','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) VALUES \
             ('assignment-creator','creator','sales_operator','[]','company','branch',0,9000000000000,NULL,'branch','branch','manual');\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) VALUES \
             ('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('warehouse-1','company','branch','WH1','Main warehouse','active',1);\
             INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version,tracking_mode,item_type) VALUES \
             ('product-service','company','SVC-1','Service','each',10000,700,'active',1,'none','service'),\
             ('product-stock','company','STK-1','Stock','each',10000,700,'active',1,'none','stock');\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) VALUES \
             ('order-sales','company','branch',NULL,'sales','SO-1','party-1','warehouse-1','THB','2026-11-01','2026-11-08','','fulfilled',10000,700,NULL,4,'creator',NULL,100,100),\
             ('order-purchase','company','branch',NULL,'purchase','PO-1','party-1','warehouse-1','THB','2026-11-01','2026-11-08','','confirmed',10000,700,NULL,2,'creator',NULL,100,100),\
             ('order-other-branch','company','other-branch',NULL,'sales','SO-9','party-1','warehouse-1','THB','2026-11-01','2026-11-08','','draft',10000,700,NULL,1,'creator',NULL,100,100);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal,list_price_minor,discount_bps,item_type) VALUES \
             ('line-sales','order-sales','product-service','Service',1000,1000,10000,700,10000,700,0,NULL,0,'service'),\
             ('line-purchase','order-purchase','product-stock','Stock',1000,0,10000,700,10000,700,0,NULL,0,'stock'),\
             ('line-other','order-other-branch','product-service','Service',1000,0,10000,700,10000,700,0,NULL,0,'service');\
             INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) VALUES \
             ('chart','company','Chart','THB','active','creator',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period','company','2026-01','2026-01-01','2026-01-31',0);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at) VALUES \
             ('journal-1','company','chart','period','J-1','2026-01-01','THB','draft','creator',0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,journal_id,invoice_id,version) VALUES \
             ('fulf-1','order-sales','F-1','2026-11-02','creator',100,'journal-1',NULL,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn business(
        result: Result<Option<CommercePurchasedAccess>, PgTransactionError<BusinessError>>,
        kind: FailureKind,
        code: &str,
    ) {
        match result.unwrap_err() {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, kind, "{code}");
                assert_eq!(error.code, code);
            }
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[tokio::test]
    async fn order_flow_guard_modes_scope_and_decoration() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(NOW);
            let granted_facts = FakeFacts::one("sales.orders", granted());
            let denied_facts = FakeFacts::one(
                "sales.orders",
                CommercePurchasedAccess {
                    new_work: false,
                    settle_existing: false,
                    history: false,
                    history_denial: Some(CommerceHistoryDenial::PackageDraining),
                },
            );

            // Disabled admits without any source read.
            let access = order_flow_read(
                &mut transaction,
                &actor(),
                "order-missing",
                now,
                CommerceEnforcementMode::Disabled,
                &denied_facts,
            )
            .await
            .unwrap();
            assert_eq!(access, None);

            // Shadow: missing source is FLOW_NOT_FOUND; a foreign-branch
            // source is the retained scoped ORDER_NOT_FOUND.
            business(
                order_flow_read(
                    &mut transaction,
                    &actor(),
                    "order-missing",
                    now,
                    CommerceEnforcementMode::Shadow,
                    &granted_facts,
                )
                .await,
                FailureKind::NotFound,
                "FLOW_NOT_FOUND",
            );
            business(
                order_flow_read(
                    &mut transaction,
                    &actor(),
                    "order-other-branch",
                    now,
                    CommerceEnforcementMode::Shadow,
                    &granted_facts,
                )
                .await,
                FailureKind::NotFound,
                "ORDER_NOT_FOUND",
            );

            // Permissionless and stale-assignment actors are refused
            // with the retained access-changed failure.
            let mut unpermitted = actor();
            unpermitted.has_commerce_read = false;
            business(
                order_flow_read(
                    &mut transaction,
                    &unpermitted,
                    "order-sales",
                    now,
                    CommerceEnforcementMode::Shadow,
                    &granted_facts,
                )
                .await,
                FailureKind::Forbidden,
                "COMMERCE_ACCESS_CHANGED",
            );
            let mut stale = actor();
            stale.assignment_id = "assignment-missing".into();
            business(
                order_flow_read(
                    &mut transaction,
                    &stale,
                    "order-sales",
                    now,
                    CommerceEnforcementMode::Shadow,
                    &granted_facts,
                )
                .await,
                FailureKind::Forbidden,
                "COMMERCE_ACCESS_CHANGED",
            );

            // Enforced denial carries the catalogue decision code.
            business(
                order_flow_read(
                    &mut transaction,
                    &actor(),
                    "order-sales",
                    now,
                    CommerceEnforcementMode::Enforced,
                    &denied_facts,
                )
                .await,
                FailureKind::Forbidden,
                "PACKAGE_DRAINING",
            );

            // Enforced grant: the guard asks for the kind capability
            // and returns its access fact for the decoration inputs.
            let access = order_flow_read(
                &mut transaction,
                &actor(),
                "order-sales",
                now,
                CommerceEnforcementMode::Enforced,
                &granted_facts,
            )
            .await
            .unwrap()
            .expect("enforced grant");
            assert_eq!(access, granted());
            assert!(
                granted_facts
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|call| call == &("company".to_owned(), "sales.orders".to_owned()))
            );
            assert!(commerce_flow_can_act(Some(&access), "sales", "draft"));
            assert!(!commerce_flow_can_act(Some(&access), "sales", "fulfilled"));
            assert!(commerce_flow_manage_blocked(
                Some(&access),
                "sales",
                "fulfilled"
            ));

            // Facts: service lines, pending/ready/stock-GL witnesses.
            let facts = read_order_flow_facts(&mut transaction, "company", "order-sales")
                .await
                .unwrap();
            let record = facts.record.expect("sales order record");
            assert_eq!(record.kind, "sales");
            assert_eq!(record.state, "fulfilled");
            assert_eq!(record.created_by, "creator");
            assert_eq!(record.version, 4);
            assert_eq!(record.branch_id.as_deref(), Some("branch"));
            assert!(facts.has_service_lines);
            assert!(facts.fulfillment_pending);
            assert!(facts.fulfillment_ready);
            assert!(facts.fulfillment_stock_gl);

            // Stock-only purchase order: no service lines, no
            // fulfillment witnesses.
            let facts = read_order_flow_facts(&mut transaction, "company", "order-purchase")
                .await
                .unwrap();
            assert_eq!(facts.record.expect("purchase record").kind, "purchase");
            assert!(!facts.has_service_lines);
            assert!(!facts.fulfillment_pending);
            assert!(!facts.fulfillment_ready);
            assert!(!facts.fulfillment_stock_gl);

            // Missing and foreign-company ids read empty facts.
            for (company, id) in [("company", "order-missing"), ("foreign", "order-sales")] {
                let facts = read_order_flow_facts(&mut transaction, company, id)
                    .await
                    .unwrap();
                assert_eq!(facts, CommerceOrderFlowFacts::default(), "{company}/{id}");
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn flow_actor(company: &str, branch: Option<&str>) -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "creator".into(),
            company_id: company.into(),
            assignment_id: "assignment-creator".into(),
            role: "sales_operator".into(),
            branch_id: branch.map(str::to_owned),
            department_id: None,
            has_inventory_read: false,
            has_commerce_read: true,
            has_leave_evidence_read: false,
            has_authority_context: false,
            permissions: None,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            display_name: None,
        }
    }

    #[tokio::test]
    async fn workflow_trait_facts_option_semantics_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(NOW);
            let port = PgCommerceOrderFlowFacts;

            // Service-lines order with fulfillment witnesses: all true.
            let facts = port
                .order_facts(
                    &mut transaction,
                    &flow_actor("company", Some("branch")),
                    "order-sales",
                    now,
                )
                .await
                .unwrap()
                .expect("sales order facts");
            assert!(facts.has_service_lines);
            assert!(facts.fulfillment_pending);
            assert!(facts.fulfillment_ready);
            assert!(facts.fulfillment_stock_gl);

            // Stock-only purchase order: present, every witness false.
            let facts = port
                .order_facts(
                    &mut transaction,
                    &flow_actor("company", Some("branch")),
                    "order-purchase",
                    now,
                )
                .await
                .unwrap()
                .expect("purchase order facts");
            assert!(!facts.has_service_lines);
            assert!(!facts.fulfillment_pending);
            assert!(!facts.fulfillment_ready);
            assert!(!facts.fulfillment_stock_gl);

            // Other-branch order still reads: the facts read is
            // company-scoped only (guard owns scope enforcement).
            let facts = port
                .order_facts(
                    &mut transaction,
                    &flow_actor("company", Some("branch")),
                    "order-other-branch",
                    now,
                )
                .await
                .unwrap()
                .expect("other-branch order facts");
            assert!(facts.has_service_lines);

            // Absent and foreign-company ids resolve to None.
            assert!(
                port.order_facts(
                    &mut transaction,
                    &flow_actor("company", Some("branch")),
                    "order-missing",
                    now,
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                port.order_facts(
                    &mut transaction,
                    &flow_actor("foreign", Some("branch")),
                    "order-sales",
                    now,
                )
                .await
                .unwrap()
                .is_none()
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
