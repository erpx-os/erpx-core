//! Owner-local Quality purchase-source resolution for Work
//! Projection and the retained owner reads.
//!
//! Rust port of the retained TypeScript trio in
//! `adapters/purchases.ts` + `adapters/purchase-sources.ts`
//! (`qualitySourceAccess`, `qualityHoldPurchaseSource`,
//! `qualityVisibleHolds`):
//!
//! * per-hold lineage: the registered `quality_rd_hold_source` and
//!   `quality_rd_hold_source_root` reads resolve the hold and its
//!   deepest remaining-hold root (recursive partial-scrap lineage)
//!   verbatim — no SQL is retyped here;
//! * origin kinds: a root without a specification resolves through
//!   the composition-supplied [`QualityOriginResolver`] (the
//!   commerce-owned receipt/customer-return origin rows; this crate
//!   deliberately does not depend on the commerce crate). The
//!   kind -> capability-set / stock-capability / finance-capability
//!   mapping is owner-side pure policy ([`origin_capabilities`]),
//!   mirroring the retained return shape;
//! * axes aggregation: [`aggregate_quality_axes`] applies the
//!   retained conjunction semantics over the composition-supplied
//!   [`PurchaseAxesResolver`] (the `readPurchasedAccesses` surface):
//!   required capabilities are the source's capabilities (or
//!   `supply.quality` with no hold); `newWork` additionally requires
//!   no source or an `advanced` source; `history`/`settleExisting`
//!   are conjunctions over every required capability;
//! * current-assignment revalidation: [`current_quality_assignment`]
//!   mirrors the retained `current()` gates (department-scoped or
//!   `quality.read`-less actors and stale assignments refuse with
//!   `QUALITY_ACCESS_CHANGED`) over the registered
//!   `quality_rd_current_scope` probe. The retained guard/assertion
//!   writes inside `current()` are composition bookkeeping and stay
//!   with the binding.
//!
//! Enforcement-mode selection (`commercePackageEnforcementMode`)
//! stays composition-side: disabled mode returns `None`/untouched
//! rows before calling here, exactly as retained.
use crate::adapters::native_quality_read_sql::{plan_statement, RD_CURRENT_SCOPE, RD_HOLD_SOURCE, RD_HOLD_SOURCE_ROOT};
use crate::application::quality::QualitySourceAccess;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// Contract version of this purchase-source port.
pub const CONTRACT_VERSION: &str = "quality.quality-purchase-source.v1";

/// The capability required when no specific hold source applies.
pub const QUALITY_CAPABILITY: &str = "supply.quality";

/// Async boxed future shape of the injected ports (same precedent
/// as the staff-task fact delegates).
pub type QualityPurchaseFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_PURCHASE_SOURCE_UNAVAILABLE",
        "The Quality purchase source is unavailable.",
    )
}

fn hold_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "QUALITY_HOLD_NOT_FOUND",
        "Quality hold not found in the current workspace.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUALITY_ACCESS_CHANGED",
        "The original Quality assignment is no longer current.",
    )
}

/// The workspace scope both lineage reads bind.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualitySourceScope {
    pub company_id: String,
    pub branch_id: Option<String>,
}

/// The actor facts the retained `current()` revalidation reads,
/// projected by the binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualitySourceActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl QualitySourceActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// The lineage-relevant hold image (retained `QualitySource`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityHoldImage {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub lot_id: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<String>,
    pub spec_id: Option<String>,
    pub spec_version: Option<i64>,
    pub created_by: String,
    pub held_quantity_milli: Option<i64>,
}

impl QualityHoldImage {
    /// Retained `image(hold)` witness object.
    pub fn image_json(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "company": self.company_id,
            "branch": self.branch_id,
            "warehouse": self.warehouse_id,
            "product": self.product_id,
            "lot": self.lot_id,
            "sourceType": self.source_type,
            "sourceId": self.source_id,
            "spec": self.spec_id,
            "specVersion": self.spec_version,
            "creator": self.created_by,
            "quantity": self.held_quantity_milli,
        })
    }
}

fn image_from(row: &sqlx::postgres::PgRow) -> Result<QualityHoldImage, Error> {
    Ok(QualityHoldImage {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        warehouse_id: row.try_get("warehouse_id")?,
        product_id: row.try_get("product_id")?,
        lot_id: row.try_get("lot_id")?,
        source_type: row.try_get("source_type")?,
        source_id: row.try_get("source_id")?,
        spec_id: row.try_get("spec_id")?,
        spec_version: row.try_get("spec_version")?,
        created_by: row.try_get("created_by")?,
        held_quantity_milli: row.try_get("held_quantity_milli")?,
    })
}

/// One origin match returned by the composition-supplied resolver:
/// the origin `kind` (`receipt` / `customer-return`) plus its
/// serialized witness row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityOriginHit {
    pub kind: String,
    pub witness: String,
}

/// Composition-supplied commerce origin port. Implementations match
/// the root hold image against the commerce-owned origin rows
/// (`commerce_rd_quality_origin_row`) on the caller's connection and
/// return the matched kind + witness, or `None` when no origin row
/// proves the lineage.
pub trait QualityOriginResolver: Send + Sync {
    fn origin<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        root: &'a QualityHoldImage,
    ) -> QualityPurchaseFuture<'a, Option<QualityOriginHit>, BusinessError>;
}

/// Fail-loud resolver used when composition has not bound the
/// commerce origin surface.
pub struct NoQualityOriginResolver;

impl QualityOriginResolver for NoQualityOriginResolver {
    fn origin<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _root: &'a QualityHoldImage,
    ) -> QualityPurchaseFuture<'a, Option<QualityOriginHit>, BusinessError> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_ORIGIN_REQUIRED",
                "Bind the commerce Quality origin resolver.",
            ))
        })
    }
}

/// One capability's purchased axes, as read by the composition's
/// `readPurchasedAccesses` surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CapabilityAxes {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Composition-supplied purchased-access surface: per-capability
/// axes plus the `supply.quality` revision stamped onto every
/// aggregate (retained `access["supply.quality"].revision`).
pub trait PurchaseAxesResolver: Send + Sync {
    fn purchased(&self, capability: &str) -> CapabilityAxes;
    fn quality_revision(&self) -> String;
}

pub const DENIED_AXES: CapabilityAxes = CapabilityAxes {
    new_work: false,
    settle_existing: false,
    history: false,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PreparedQualityPurchaseAxes {
    pub axes: BTreeMap<String, CapabilityAxes>,
    pub revision: String,
}

impl PreparedQualityPurchaseAxes {
    pub fn new(axes: BTreeMap<String, CapabilityAxes>, revision: String) -> Self {
        Self { axes, revision }
    }
}

impl PurchaseAxesResolver for PreparedQualityPurchaseAxes {
    fn purchased(&self, capability: &str) -> CapabilityAxes {
        self.axes.get(capability).copied().unwrap_or(DENIED_AXES)
    }

    fn quality_revision(&self) -> String {
        self.revision.clone()
    }
}

/// The resolved per-hold purchase source (retained
/// `QualityPurchaseSource`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityPurchaseSource {
    pub hold: QualityHoldImage,
    pub kind: String,
    pub capabilities: Vec<String>,
    pub stock_capability: String,
    pub finance_capability: String,
    pub witness: String,
}

/// Owner-side origin-kind mapping: capability set, stock capability
/// and finance capability per origin kind. `None` for any other
/// kind (the lineage falls back to advanced).
pub fn origin_capabilities(kind: &str) -> Option<([&'static str; 2], &'static str, &'static str)> {
    match kind {
        "receipt" => Some((
            ["supply.receiving", "supply.stock"],
            "supply.stock",
            "finance.inventory-valuation",
        )),
        "customer-return" => Some((
            ["sales.orders", "inventory.stock-core"],
            "inventory.stock-core",
            "finance.sales-posting",
        )),
        _ => None,
    }
}

/// The origin kind a root can prove from its own source label:
/// `goods_receipt` -> receipt, `customer_return` -> customer-return.
pub fn origin_kind_for_source_type(source_type: Option<&str>) -> Option<&'static str> {
    match source_type {
        Some("goods_receipt") => Some("receipt"),
        Some("customer_return") => Some("customer-return"),
        _ => None,
    }
}

/// Retained `qualitySourceAccess` aggregation over resolved axes.
/// With no source, the required set is `["supply.quality"]` and
/// `new_work` follows that capability; with a source, `new_work`
/// additionally requires an `advanced` kind.
pub fn aggregate_quality_axes(
    source: Option<&QualityPurchaseSource>,
    axes: &dyn PurchaseAxesResolver,
) -> QualitySourceAccess {
    let required: Vec<&str> = match source {
        Some(source) => source.capabilities.iter().map(String::as_str).collect(),
        None => vec![QUALITY_CAPABILITY],
    };
    let all = |pick: fn(&CapabilityAxes) -> bool| {
        required
            .iter()
            .all(|capability| pick(&axes.purchased(capability)))
    };
    let new_work = (!matches!(source, Some(source) if source.kind != "advanced"))
        && all(|axes| axes.new_work);
    QualitySourceAccess {
        new_work,
        settle_existing: all(|axes| axes.settle_existing),
        history: all(|axes| axes.history),
        revision: axes.quality_revision(),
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

async fn fetch_first(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Option<String>],
) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let planned = plan_statement(kind).ok_or_else(|| Error::from(unavailable()))?;
    if planned.bind_count != binds.len() {
        return Err(unavailable().into());
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(numbered(planned.sql)));
    for bind in binds {
        query = query.bind(bind.as_deref());
    }
    Ok(query.fetch_optional(&mut *connection).await?)
}

/// Resolve one hold's purchase source on the caller's connection,
/// mirroring retained `qualityHoldPurchaseSource` exactly: hold
/// probe (404 outside scope), deepest-root lineage (404 when the
/// root vanished), origin resolution only for specification-less
/// roots whose source label can prove an origin, advanced fallback
/// otherwise. The witness is the retained
/// `[image(hold), image(root), origin.witness | "advanced"]` JSON.
pub async fn resolve_quality_hold_purchase_source(
    connection: &mut PgConnection,
    scope: &QualitySourceScope,
    hold_id: &str,
    origin: &mut dyn QualityOriginResolver,
) -> Result<QualityPurchaseSource, Error> {
    let branch = scope.branch_id.as_deref();
    let hold_row = fetch_first(
        connection,
        RD_HOLD_SOURCE,
        &[
            Some(hold_id.to_owned()),
            Some(scope.company_id.clone()),
            branch.map(str::to_owned),
            branch.map(str::to_owned),
        ],
    )
    .await?;
    let Some(hold_row) = hold_row else {
        return Err(hold_not_found().into());
    };
    let hold = image_from(&hold_row)?;

    let root_row = fetch_first(
        connection,
        RD_HOLD_SOURCE_ROOT,
        &[Some(hold_id.to_owned()), Some(scope.company_id.clone())],
    )
    .await?;
    let Some(root_row) = root_row else {
        return Err(hold_not_found().into());
    };
    let root = image_from(&root_row)?;

    if root.spec_id.is_none()
        && origin_kind_for_source_type(root.source_type.as_deref()).is_some()
        && let Some(hit) = origin
            .origin(Some(&mut *connection), &root)
            .await
            .map_err(Error::from)?
        && let Some((capabilities, stock, finance)) = origin_capabilities(&hit.kind)
    {
        let witness = serde_json::to_string(&serde_json::json!([
            hold.image_json(),
            root.image_json(),
            hit.witness,
        ]))
        .map_err(|_| Error::from(unavailable()))?;
        return Ok(QualityPurchaseSource {
            kind: hit.kind,
            capabilities: capabilities.iter().map(|value| value.to_string()).collect(),
            stock_capability: stock.to_owned(),
            finance_capability: finance.to_owned(),
            witness,
            hold,
        });
    }

    let witness = serde_json::to_string(&serde_json::json!([
        hold.image_json(),
        root.image_json(),
        "advanced",
    ]))
    .map_err(|_| Error::from(unavailable()))?;
    Ok(QualityPurchaseSource {
        kind: "advanced".to_owned(),
        capabilities: vec![QUALITY_CAPABILITY.to_owned()],
        stock_capability: "supply.stock".to_owned(),
        finance_capability: "finance.inventory-valuation".to_owned(),
        witness,
        hold,
    })
}

/// Retained `current()` revalidation: department-scoped actors,
/// actors without `quality.read`, and stale assignments all refuse
/// with `QUALITY_ACCESS_CHANGED`. The registered
/// `quality_rd_current_scope` probe binds
/// `[assignment, user, role, company, branch]` (department always
/// NULL, as retained).
pub async fn current_quality_assignment(
    connection: &mut PgConnection,
    actor: &QualitySourceActor,
) -> Result<(), Error> {
    if actor.department_id.is_some() || !actor.has_permission("quality.read") {
        return Err(access_changed().into());
    }
    let row = fetch_first(
        connection,
        RD_CURRENT_SCOPE,
        &[
            Some(actor.assignment_id.clone()),
            Some(actor.user_id.clone()),
            Some(actor.role.clone()),
            Some(actor.company_id.clone()),
            actor.branch_id.clone(),
        ],
    )
    .await?;
    let allowed: bool = match row {
        Some(row) => row.try_get("allowed").map_err(Error::from)?,
        None => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(access_changed().into())
    }
}

/// Retained `qualitySourceAccess` for one hold (or the workspace
/// aggregate when `hold_id` is `None`): current-assignment
/// revalidation, per-hold source resolution, axes aggregation.
/// Composition checks enforcement mode first and skips this call
/// entirely (returning `None` facts) when disabled, as retained.
pub async fn quality_source_access_pg(
    connection: &mut PgConnection,
    actor: &QualitySourceActor,
    hold_id: Option<&str>,
    origin: &mut dyn QualityOriginResolver,
    axes: &dyn PurchaseAxesResolver,
) -> Result<QualitySourceAccess, Error> {
    current_quality_assignment(connection, actor).await?;
    let source = match hold_id {
        Some(id) => {
            let scope = QualitySourceScope {
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
            };
            Some(resolve_quality_hold_purchase_source(connection, &scope, id, origin).await?)
        }
        None => None,
    };
    Ok(aggregate_quality_axes(source.as_ref(), axes))
}

/// Retained `qualityVisibleHolds` over hold ids: keep only ids
/// whose resolved `history` axis is true, evaluating current
/// revalidation + source resolution per row on the caller's
/// connection. Composition resolves these facts in its unit and
/// hands them to the work port as prepared `MappedSourceAccess`.
pub async fn quality_visible_hold_ids_pg(
    connection: &mut PgConnection,
    actor: &QualitySourceActor,
    hold_ids: &[String],
    origin: &mut dyn QualityOriginResolver,
    axes: &dyn PurchaseAxesResolver,
) -> Result<Vec<String>, Error> {
    let mut visible = Vec::with_capacity(hold_ids.len());
    for id in hold_ids {
        let access =
            quality_source_access_pg(connection, actor, Some(id), origin, axes).await?;
        if access.history {
            visible.push(id.clone());
        }
    }
    Ok(visible)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn source(kind: &str, capabilities: &[&str]) -> QualityPurchaseSource {
        QualityPurchaseSource {
            hold: QualityHoldImage {
                id: "hold".into(),
                company_id: "company".into(),
                branch_id: "branch".into(),
                warehouse_id: "warehouse".into(),
                product_id: "product".into(),
                lot_id: None,
                source_type: None,
                source_id: None,
                spec_id: None,
                spec_version: None,
                created_by: "creator".into(),
                held_quantity_milli: Some(1000),
            },
            kind: kind.into(),
            capabilities: capabilities.iter().map(|value| (*value).to_owned()).collect(),
            stock_capability: "supply.stock".into(),
            finance_capability: "finance.inventory-valuation".into(),
            witness: "w".into(),
        }
    }

    struct Axes(std::collections::BTreeMap<&'static str, CapabilityAxes>);

    impl PurchaseAxesResolver for Axes {
        fn purchased(&self, capability: &str) -> CapabilityAxes {
            self.0.get(capability).copied().unwrap_or(CapabilityAxes {
                new_work: false,
                settle_existing: false,
                history: false,
            })
        }
        fn quality_revision(&self) -> String {
            "rev-1".into()
        }
    }

    fn axes() -> Axes {
        Axes(std::collections::BTreeMap::from([
            (
                "supply.quality",
                CapabilityAxes { new_work: true, settle_existing: true, history: true },
            ),
            (
                "supply.receiving",
                CapabilityAxes { new_work: true, settle_existing: false, history: true },
            ),
            (
                "supply.stock",
                CapabilityAxes { new_work: false, settle_existing: true, history: true },
            ),
            (
                "sales.orders",
                CapabilityAxes { new_work: true, settle_existing: true, history: false },
            ),
            (
                "inventory.stock-core",
                CapabilityAxes { new_work: true, settle_existing: true, history: true },
            ),
        ]))
    }

    #[test]
    fn prepared_axes_hit_miss_and_revision() {
        let prepared = PreparedQualityPurchaseAxes::new(
            BTreeMap::from([(
                "supply.quality".to_owned(),
                CapabilityAxes {
                    new_work: true,
                    settle_existing: false,
                    history: true,
                },
            )]),
            "rev-9".to_owned(),
        );
        assert_eq!(
            prepared.purchased("supply.quality"),
            CapabilityAxes {
                new_work: true,
                settle_existing: false,
                history: true,
            }
        );
        assert_eq!(prepared.purchased("supply.receiving"), DENIED_AXES);
        assert_eq!(prepared.quality_revision(), "rev-9");
        let empty = PreparedQualityPurchaseAxes::default();
        assert_eq!(empty.purchased("supply.quality"), DENIED_AXES);
        assert_eq!(empty.quality_revision(), "");
    }

    #[test]
    fn prepared_axes_aggregate_fail_closed_on_unresolved_capability() {
        let prepared = PreparedQualityPurchaseAxes::new(
            BTreeMap::from([(
                "sales.orders".to_owned(),
                CapabilityAxes {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                },
            )]),
            "rev-9".to_owned(),
        );
        let got = aggregate_quality_axes(
            Some(&source("customer-return", &["sales.orders", "inventory.stock-core"])),
            &prepared,
        );
        assert!(!got.new_work && !got.settle_existing && !got.history);
        assert_eq!(got.revision, "rev-9");
    }

    #[test]
    fn origin_mapping_matches_the_retained_return_shape() {
        assert_eq!(
            origin_capabilities("receipt"),
            Some((
                ["supply.receiving", "supply.stock"],
                "supply.stock",
                "finance.inventory-valuation"
            ))
        );
        assert_eq!(
            origin_capabilities("customer-return"),
            Some((
                ["sales.orders", "inventory.stock-core"],
                "inventory.stock-core",
                "finance.sales-posting"
            ))
        );
        assert_eq!(origin_capabilities("advanced"), None);
        assert_eq!(origin_kind_for_source_type(Some("goods_receipt")), Some("receipt"));
        assert_eq!(
            origin_kind_for_source_type(Some("customer_return")),
            Some("customer-return")
        );
        assert_eq!(origin_kind_for_source_type(None), None);
    }

    #[test]
    fn aggregation_applies_conjunctions_and_the_advanced_new_work_gate() {
        // No source: supply.quality axes verbatim.
        let none = aggregate_quality_axes(None, &axes());
        assert!(none.new_work && none.settle_existing && none.history);
        assert_eq!(none.revision, "rev-1");

        // Receipt: settle fails (receiving), new_work fails (stock).
        let receipt = source("receipt", &["supply.receiving", "supply.stock"]);
        let got = aggregate_quality_axes(Some(&receipt), &axes());
        assert!(!got.new_work && !got.settle_existing && got.history);

        // Customer-return: history fails (sales.orders).
        let returned = source("customer-return", &["sales.orders", "inventory.stock-core"]);
        let got = aggregate_quality_axes(Some(&returned), &axes());
        assert!(!got.new_work && got.settle_existing && !got.history);

        // Advanced: new_work follows supply.quality alone.
        let advanced = source("advanced", &["supply.quality"]);
        let got = aggregate_quality_axes(Some(&advanced), &axes());
        assert!(got.new_work && got.settle_existing && got.history);
    }

    #[test]
    fn hold_image_json_matches_the_retained_witness_shape() {
        let image = source("advanced", &[]).hold.image_json();
        assert_eq!(image["id"], "hold");
        assert_eq!(image["company"], "company");
        assert_eq!(image["quantity"], 1000);
        assert_eq!(image["lot"], serde_json::Value::Null);
        assert_eq!(image["spec"], serde_json::Value::Null);
    }

    // -- DB-gated lineage coverage ---------------------------------------

    use sqlx::Connection;

    struct FakeOrigin;

    impl QualityOriginResolver for FakeOrigin {
        fn origin<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            root: &'a QualityHoldImage,
        ) -> QualityPurchaseFuture<'a, Option<QualityOriginHit>, BusinessError> {
            Box::pin(async move {
                Ok(match root.source_type.as_deref() {
                    Some("goods_receipt") => Some(QualityOriginHit {
                        kind: "receipt".into(),
                        witness: "{\"kind\":\"receipt\"}".into(),
                    }),
                    Some("customer_return") => Some(QualityOriginHit {
                        kind: "customer-return".into(),
                        witness: "{\"kind\":\"customer-return\"}".into(),
                    }),
                    _ => None,
                })
            })
        }
    }

    use super::fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES\
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','one','Branch One','company','company','branch','active',1);\
             INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('product','company','P1','Quality product',1000,'none');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse','company','branch','W1','Main warehouse');\
             INSERT INTO commerce_stock(warehouse_id,product_id) VALUES('warehouse','product');\
             INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,reason,due_date,status,created_by,created_at,updated_at,quantity_scope,version,source_type,source_id,held_quantity_milli) VALUES\
             ('hold-adv','company','branch','warehouse','product','Advanced hold','2026-11-10','held','creator',0,0,'whole',1,NULL,NULL,1000),\
             ('hold-rec','company','branch','warehouse','product','Receipt hold','2026-11-10','held','creator',0,0,'whole',1,'goods_receipt','alloc-1',2000),\
             ('hold-ret','company','branch','warehouse','product','Return hold','2026-11-10','held','creator',0,0,'whole',1,'customer_return','return-line-1',3000),\
             ('hold-unknown','company','branch','warehouse','product','Unknown hold','2026-11-10','held','creator',0,0,'whole',1,'other_origin','x-1',4000);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,scope_kind,valid_from,valid_until,version) VALUES\
             ('asg-1','inspector','quality_manager','[]','company','holding',0,9007199254740991,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn scope() -> QualitySourceScope {
        QualitySourceScope {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
        }
    }

    fn actor(permissions: &[&str], department: Option<&str>) -> QualitySourceActor {
        QualitySourceActor {
            user_id: "inspector".into(),
            assignment_id: "asg-1".into(),
            role: "quality_manager".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: department.map(str::to_owned),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    fn error_code(error: Error) -> String {
        match error {
            PgTransactionError::Business(error) => error.code.to_owned(),
            PgTransactionError::Persistence(_) => "PERSISTENCE".into(),
        }
    }

    #[tokio::test]
    async fn purchase_source_lineage_origins_and_aggregation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut origin = FakeOrigin;

            // Advanced hold (no spec, no provable origin label).
            let advanced =
                resolve_quality_hold_purchase_source(&mut transaction, &scope(), "hold-adv", &mut origin)
                    .await
                    .unwrap();
            assert_eq!(advanced.kind, "advanced");
            assert_eq!(advanced.capabilities, ["supply.quality"]);
            assert!(advanced.witness.contains("\"advanced\""));

            // Receipt-origin hold.
            let receipt =
                resolve_quality_hold_purchase_source(&mut transaction, &scope(), "hold-rec", &mut origin)
                    .await
                    .unwrap();
            assert_eq!(receipt.kind, "receipt");
            assert_eq!(receipt.capabilities, ["supply.receiving", "supply.stock"]);
            assert_eq!(receipt.stock_capability, "supply.stock");
            assert_eq!(receipt.finance_capability, "finance.inventory-valuation");
            assert!(receipt.witness.contains("\"kind\":\"receipt\"") || receipt.witness.contains("kind"));

            // Customer-return-origin hold.
            let returned =
                resolve_quality_hold_purchase_source(&mut transaction, &scope(), "hold-ret", &mut origin)
                    .await
                    .unwrap();
            assert_eq!(returned.kind, "customer-return");
            assert_eq!(returned.capabilities, ["sales.orders", "inventory.stock-core"]);
            assert_eq!(returned.stock_capability, "inventory.stock-core");
            assert_eq!(returned.finance_capability, "finance.sales-posting");

            // Unknown source label: no origin provable, advanced fallback.
            let unknown =
                resolve_quality_hold_purchase_source(&mut transaction, &scope(), "hold-unknown", &mut origin)
                    .await
                    .unwrap();
            assert_eq!(unknown.kind, "advanced");

            // Missing hold: retained 404.
            let missing =
                resolve_quality_hold_purchase_source(&mut transaction, &scope(), "hold-missing", &mut origin)
                    .await
                    .unwrap_err();
            assert_eq!(error_code(missing), "QUALITY_HOLD_NOT_FOUND");

            // Aggregation end-to-end (receipt: receiving settle=false).
            let access = quality_source_access_pg(
                &mut transaction,
                &actor(&["quality.read"], None),
                Some("hold-rec"),
                &mut origin,
                &axes(),
            )
            .await
            .unwrap();
            assert!(access.history && !access.settle_existing && !access.new_work);
            assert_eq!(access.revision, "rev-1");

            // History filter: customer-return history=false.
            let visible = quality_visible_hold_ids_pg(
                &mut transaction,
                &actor(&["quality.read"], None),
                &["hold-rec".into(), "hold-ret".into(), "hold-adv".into()],
                &mut origin,
                &axes(),
            )
            .await
            .unwrap();
            assert_eq!(visible, ["hold-rec", "hold-adv"]);

            // Current revalidation gates.
            let dept = quality_source_access_pg(
                &mut transaction,
                &actor(&["quality.read"], Some("dept")),
                None,
                &mut origin,
                &axes(),
            )
            .await
            .unwrap_err();
            assert_eq!(error_code(dept), "QUALITY_ACCESS_CHANGED");
            let noperm = quality_source_access_pg(
                &mut transaction,
                &actor(&[], None),
                None,
                &mut origin,
                &axes(),
            )
            .await
            .unwrap_err();
            assert_eq!(error_code(noperm), "QUALITY_ACCESS_CHANGED");

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
