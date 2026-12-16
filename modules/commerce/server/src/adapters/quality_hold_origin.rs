//! Commerce PG port for the Quality hold-origin match: the
//! composition-supplied resolver behind the quality crate's
//! `QualityOriginResolver` trait (`quality.quality-purchase-source.v1`).
//!
//! Rust port of retained TS `commerceQualityHoldOrigin`
//! (`modules/commerce/server/src/adapters/quality-purchase-sources.ts`):
//! a specification-less quality hold root whose `source_type` label
//! can prove an origin (`goods_receipt` -> receipt,
//! `customer_return` -> customer-return) is matched against the
//! commerce-owned origin rows through the registered
//! `commerce_rd_quality_origin_row` plan, executed verbatim on the
//! caller's connection. No match resolves `None`, and the quality
//! owner then falls back to its `advanced` source exactly as
//! retained; this port never upgrades a lineage on its own.
//!
//! Dependency note: the commerce crate does not depend on the
//! quality crate (and must not gain the dependency for this port),
//! so the trait itself is not implemented here. Instead
//! [`PgQualityHoldOriginResolver::origin`] carries the identical
//! inherent signature modulo the mirror types below, with the
//! documented 1:1 mapping the composition adapter applies:
//! * `QualityHoldImage` -> [`QualityHoldOriginImage`]: same id /
//!   company / branch / warehouse / product / lot / source fields;
//!   the quality `spec_id`/`spec_version` gate has already run
//!   owner-side before this port is consulted, and
//!   `held_quantity_milli: Option` binds SQL NULL (never matches),
//!   exactly the retained no-row arm.
//! * [`QualityHoldOriginHit`] -> `QualityOriginHit`: `kind` and
//!   `witness` verbatim (witness is the retained `JSON.stringify(row)`
//!   over kind/owner_id/source_id/quantity_milli/value_minor).
//! * `Option<&mut PgConnection>` passes through unchanged; `None`
//!   fails loud (`QUALITY_ORIGIN_CONNECTION_REQUIRED`) because the
//!   caller connection is the transaction boundary.
//!
//! This port takes no locks and opens no transaction: composition
//! acquires the retained source locks (commerce
//! `commerce_lock_quality_sources` via `native_commerce_lock_sql`,
//! plus the quality purchase-source locks) on its Holding
//! connection before resolving, exactly as retained
//! `qualityPurchaseSourceReadLocks` did. It grants no purchase or
//! authority; capability mapping stays quality owner-side.
use crate::adapters::native_commerce_read_sql::{RD_QUALITY_ORIGIN_ROW, read_statement};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Mirror of the quality crate's `QualityHoldImage` fields the
/// origin match binds (see module docs for the 1:1 mapping).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityHoldOriginImage {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub lot_id: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<String>,
    pub created_by: String,
    pub held_quantity_milli: Option<i64>,
}

/// Mirror of the quality crate's `QualityOriginHit`: the matched
/// origin `kind` (`receipt` / `customer-return`) plus its retained
/// serialized witness row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityHoldOriginHit {
    pub kind: String,
    pub witness: String,
}

/// The `commerce_rd_quality_origin_row` result row, fields in
/// SELECT order so the serialized witness is byte-identical to the
/// retained `JSON.stringify(row)`.
#[derive(Clone, Debug, Eq, PartialEq)]
struct OriginRow {
    kind: String,
    owner_id: String,
    source_id: String,
    quantity_milli: i64,
    value_minor: i64,
}

/// Retained kind derivation: only the two provable source labels
/// consult the origin rows; anything else resolves `None` before
/// any query, exactly as TS `commerceQualityHoldOrigin`.
fn origin_kind(source_type: Option<&str>) -> Option<&'static str> {
    match source_type {
        Some("goods_receipt") => Some("receipt"),
        Some("customer_return") => Some("customer-return"),
        _ => None,
    }
}

/// Retained `JSON.stringify(row)` witness in SELECT column order
/// (the commerce crate has no `serde` derive dependency, so the
/// closed row shape is serialized directly with JSON escaping).
fn origin_witness(row: &OriginRow) -> Result<String, Error> {
    let text = |value: &str| serde_json::to_string(value);
    let rendered = (|| {
        Some(format!(
            "{{\"kind\":{},\"owner_id\":{},\"source_id\":{},\"quantity_milli\":{},\"value_minor\":{}}}",
            text(&row.kind).ok()?,
            text(&row.owner_id).ok()?,
            text(&row.source_id).ok()?,
            row.quantity_milli,
            row.value_minor,
        ))
    })();
    rendered.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "QUALITY_ORIGIN_UNAVAILABLE",
            "The Quality origin witness could not be encoded.",
        )
        .into()
    })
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

/// Commerce origin port for the quality purchase-source resolver.
/// Unit struct: all state lives on the caller's connection.
pub struct PgQualityHoldOriginResolver;

impl PgQualityHoldOriginResolver {
    /// Match one hold root image against the commerce origin rows
    /// on the caller's connection (retained
    /// `commerceQualityHoldOrigin`). `Ok(None)` means no origin row
    /// proves the lineage — the quality owner falls back to
    /// `advanced`. Errors propagate as commerce transaction errors;
    /// a missing caller connection fails loud instead of silently
    /// downgrading the lineage.
    pub async fn origin(
        &mut self,
        unit: Option<&mut PgConnection>,
        root: &QualityHoldOriginImage,
    ) -> Result<Option<QualityHoldOriginHit>, Error> {
        let Some(kind) = origin_kind(root.source_type.as_deref()) else {
            return Ok(None);
        };
        let Some(connection) = unit else {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_ORIGIN_CONNECTION_REQUIRED",
                "The Quality origin resolver requires the caller connection.",
            )
            .into());
        };
        let statement = read_statement(RD_QUALITY_ORIGIN_ROW)
            .expect("quality origin row statement must be registered");
        let row = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
            .bind(kind)
            .bind(&root.id)
            .bind(&root.company_id)
            .bind(&root.branch_id)
            .bind(&root.warehouse_id)
            .bind(&root.product_id)
            .bind(root.lot_id.as_deref())
            .bind(root.held_quantity_milli)
            .bind(root.source_id.as_deref())
            .bind(&root.created_by)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let matched = OriginRow {
            kind: row.try_get("kind")?,
            owner_id: row.try_get("owner_id")?,
            source_id: row.try_get("source_id")?,
            quantity_milli: row.try_get("quantity_milli")?,
            value_minor: row.try_get("value_minor")?,
        };
        let witness = origin_witness(&matched)?;
        Ok(Some(QualityHoldOriginHit {
            kind: matched.kind,
            witness,
        }))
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

    fn receipt_image() -> QualityHoldOriginImage {
        QualityHoldOriginImage {
            id: "hold-rec".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            warehouse_id: "warehouse".into(),
            product_id: "product".into(),
            lot_id: Some("lot-1".into()),
            source_type: Some("goods_receipt".into()),
            source_id: Some("alloc-1".into()),
            created_by: "creator".into(),
            held_quantity_milli: Some(2000),
        }
    }

    fn return_image() -> QualityHoldOriginImage {
        QualityHoldOriginImage {
            id: "quality-return-cmd-ret-1-0".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            warehouse_id: "warehouse".into(),
            product_id: "product".into(),
            lot_id: None,
            source_type: Some("customer_return".into()),
            source_id: Some("ret-line-1".into()),
            created_by: "reviewer".into(),
            held_quantity_milli: Some(3000),
        }
    }

    #[tokio::test]
    async fn unprovable_source_and_missing_connection_never_query() {
        let mut resolver = PgQualityHoldOriginResolver;
        // Unknown/absent source labels resolve None before any query.
        for source_type in [None, Some("other_origin"), Some("manual")] {
            let mut image = receipt_image();
            image.source_type = source_type.map(str::to_owned);
            assert_eq!(resolver.origin(None, &image).await.unwrap(), None);
        }
        // A provable label without the caller connection fails loud.
        let error = resolver.origin(None, &receipt_image()).await.unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "QUALITY_ORIGIN_CONNECTION_REQUIRED");
            }
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn witness_serializes_in_retained_column_order() {
        let row = OriginRow {
            kind: "receipt".into(),
            owner_id: "po-1".into(),
            source_id: "alloc-1".into(),
            quantity_milli: 2000,
            value_minor: 1234,
        };
        assert_eq!(
            origin_witness(&row).unwrap(),
            "{\"kind\":\"receipt\",\"owner_id\":\"po-1\",\"source_id\":\"alloc-1\",\"quantity_milli\":2000,\"value_minor\":1234}"
        );
        assert_eq!(origin_kind(Some("goods_receipt")), Some("receipt"));
        assert_eq!(origin_kind(Some("customer_return")), Some("customer-return"));
        assert_eq!(origin_kind(None), None);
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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES\
             ('company','company','company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart-1','company','Chart','THB','creator',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES('debit','chart-1','company','100','Debit','asset',0,0),('credit','chart-1','company','400','Credit','revenue',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) VALUES\
             ('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1);\
             INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('product','company','P1','Product',1000,'none');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse','company','branch','W1','Warehouse');\
             INSERT INTO commerce_stock(warehouse_id,product_id) VALUES('warehouse','product');\
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES\
             ('po-1','company','branch','purchase','PO-1','party-1','warehouse','THB','2026-11-01','2026-11-02',10000,0,'creator',0,0),\
             ('so-1','company','branch','sales','SO-1','party-1','warehouse','THB','2026-11-01','2026-11-02',10000,0,'creator',0,0);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES\
             ('po-line-1','po-1','product','Line',10000,1000,0,10000,0,0),\
             ('so-line-1','so-1','product','Line',10000,1000,0,10000,0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES\
             ('inv-1','company','party-1','receivable','I-1','2026-11-01','2026-11-02','THB',10000,0,10000,10000,'debit','credit','creator',0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,version,invoice_id) VALUES\
             ('po-ful-1','po-1','PF-1','2026-11-01','creator',0,1,NULL),\
             ('so-ful-1','so-1','SF-1','2026-11-01','creator',0,1,'inv-1');\
             INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES\
             ('po-fline-1','po-ful-1','po-line-1',10000,10000,10000,0),\
             ('so-fline-1','so-ful-1','so-line-1',10000,10000,10000,0);\
             INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,created_by,created_at) VALUES\
             ('lot-1','company','product','lot','L1','creator',0);\
             INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,reason,due_date,status,created_by,created_at,updated_at,quantity_scope,version,source_type,source_id,held_quantity_milli) VALUES\
             ('hold-rec','company','branch','warehouse','product','Receipt hold','2026-12-01','held','creator',0,0,'whole',1,'goods_receipt','alloc-1',2000);\
             INSERT INTO inventory_fulfillment_lot_allocations(id,fulfillment_line_id,lot_id,quantity_milli,value_minor,disposition,quality_hold_id) VALUES\
             ('alloc-1','po-fline-1','lot-1',2000,1234,'quarantine','hold-rec');\
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,tax_minor,total_minor,version,requested_by,approved_by,created_at,updated_at) VALUES\
             ('ret-1','company','branch','so-1','so-ful-1','inv-1','customer_return','RET-1','2026-11-02','reason','approved',555,0,555,2,'creator','reviewer',0,0);\
             INSERT INTO commerce_return_lines(id,return_id,fulfillment_line_id,product_id,quantity_milli,value_minor,subtotal_minor,tax_minor,ordinal) VALUES\
             ('ret-line-1','ret-1','so-fline-1','product',3000,555,555,0,0);\
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) VALUES\
             ('cmd-ret-1','commerce.return.approve','reviewer','hash','ret-1','{}','{\"companyId\":\"company\"}',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn receipt_and_customer_return_origins_match_and_misses_resolve_none() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut resolver = PgQualityHoldOriginResolver;

            // Receipt origin hit (purchase allocation quarantined).
            let hit = resolver
                .origin(Some(&mut transaction), &receipt_image())
                .await
                .unwrap()
                .expect("receipt origin");
            assert_eq!(hit.kind, "receipt");
            assert_eq!(
                hit.witness,
                "{\"kind\":\"receipt\",\"owner_id\":\"po-1\",\"source_id\":\"alloc-1\",\"quantity_milli\":2000,\"value_minor\":1234}"
            );

            // Customer-return origin hit (untracked return line;
            // synthesized hold id from the approval receipt).
            let hit = resolver
                .origin(Some(&mut transaction), &return_image())
                .await
                .unwrap()
                .expect("customer-return origin");
            assert_eq!(hit.kind, "customer-return");
            assert_eq!(
                hit.witness,
                "{\"kind\":\"customer-return\",\"owner_id\":\"ret-1\",\"source_id\":\"ret-line-1\",\"quantity_milli\":3000,\"value_minor\":555}"
            );

            // No match: quantity differs from every origin row.
            let mut mismatch = receipt_image();
            mismatch.held_quantity_milli = Some(9999);
            assert_eq!(
                resolver.origin(Some(&mut transaction), &mismatch).await.unwrap(),
                None
            );

            // Foreign company: the company bind scopes the match out.
            let mut foreign = receipt_image();
            foreign.company_id = "other-company".into();
            assert_eq!(
                resolver.origin(Some(&mut transaction), &foreign).await.unwrap(),
                None
            );
            let mut foreign_return = return_image();
            foreign_return.company_id = "other-company".into();
            assert_eq!(
                resolver
                    .origin(Some(&mut transaction), &foreign_return)
                    .await
                    .unwrap(),
                None
            );

            // Return lineage binds source/creator too: wrong approver
            // is a miss, never the other origin kind.
            let mut wrong_creator = return_image();
            wrong_creator.created_by = "creator".into();
            assert_eq!(
                resolver
                    .origin(Some(&mut transaction), &wrong_creator)
                    .await
                    .unwrap(),
                None
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
