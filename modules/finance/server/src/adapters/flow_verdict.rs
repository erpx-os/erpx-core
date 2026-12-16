//! Owner-local native-branch verdicts for the browser flow brokers
//! (`journal`/`invoice`, retained TS `route.ts` GET lines 27-34).
//!
//! Positive counterparts of the legacy fences in
//! [`super::journal_flow_guard`] / [`super::invoice_flow`]: the
//! broker (composition) selects the native Rust flow unit exactly
//! when these reads say native, and the generic Workflow resolver
//! otherwise (recorded decision D1). Company-scoped plain binds
//! mirror the fence reads; no actor is fabricated here.
//!
//! - Journal: mirrors `field_service_parts_journal_label`
//!   (`postgres_journal_review/field_service_parts.rs`): a missing
//!   journal is `JOURNAL_NOT_FOUND`, an overlong `source_type`
//!   (collapsed to null by the CASE) is
//!   `FINANCE_JOURNAL_SOURCE_UNSUPPORTED`, otherwise native iff
//!   `source_type = 'field_service_parts'`. The transaction
//!   witness and the Inventory consumption guard stay in the
//!   composition unit (`field_journal_flow_is_native`); the
//!   downstream native read re-inspects the target in-unit.
//! - Invoice: mirrors `service_invoice_post_runtime`
//!   (`service_invoice_posting.rs`): a missing invoice (or null
//!   `source_type`) is `INVOICE_NOT_FOUND`, otherwise native iff
//!   `source_type = 'field_service'`.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

const JOURNAL_SQL: &str = "SELECT CASE WHEN octet_length(source_type)<=64 THEN source_type END \
     FROM finance_journals WHERE company_id=$1 AND id=$2 FOR SHARE";
const INVOICE_SQL: &str =
    "SELECT source_type FROM finance_invoices WHERE company_id=$1 AND id=$2 FOR SHARE";

fn journal_native(label: Option<Option<String>>) -> TxResult<bool> {
    match label {
        None => Err(BusinessError::new(
            FailureKind::NotFound,
            "JOURNAL_NOT_FOUND",
            "Journal not found in this company.",
        )
        .into()),
        Some(None) => Err(BusinessError::new(
            FailureKind::Forbidden,
            "FINANCE_JOURNAL_SOURCE_UNSUPPORTED",
            "The actual direct FieldService parts source is unavailable.",
        )
        .into()),
        Some(Some(source)) => Ok(source == "field_service_parts"),
    }
}

fn invoice_native(source: Option<String>) -> TxResult<bool> {
    match source {
        None => Err(BusinessError::new(
            FailureKind::NotFound,
            "INVOICE_NOT_FOUND",
            "Invoice not found.",
        )
        .into()),
        Some(source) => Ok(source == "field_service"),
    }
}

/// Native iff the journal's persisted `source_type` is
/// `field_service_parts` (company-scoped; missing journal 404s).
pub async fn journal_is_native_pg(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<bool> {
    let label: Option<Option<String>> = sqlx::query_scalar(JOURNAL_SQL)
        .bind(company_id)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?;
    journal_native(label)
}

/// Native iff the invoice's persisted `source_type` is
/// `field_service` (company-scoped; missing invoice 404s).
pub async fn invoice_is_native_pg(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<bool> {
    let source: Option<Option<String>> = sqlx::query_scalar(INVOICE_SQL)
        .bind(company_id)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?;
    invoice_native(source.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(error: PgTransactionError<BusinessError>) -> (FailureKind, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code),
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn journal_classify_pins() {
        assert_eq!(journal_native(Some(Some("field_service_parts".into()))).unwrap(), true);
        assert_eq!(journal_native(Some(Some("manual".into()))).unwrap(), false);
        assert_eq!(
            code(journal_native(None).unwrap_err()),
            (FailureKind::NotFound, "JOURNAL_NOT_FOUND")
        );
        assert_eq!(
            code(journal_native(Some(None)).unwrap_err()),
            (FailureKind::Forbidden, "FINANCE_JOURNAL_SOURCE_UNSUPPORTED")
        );
    }

    #[test]
    fn invoice_classify_pins() {
        assert_eq!(invoice_native(Some("field_service".into())).unwrap(), true);
        assert_eq!(invoice_native(Some("commerce_order".into())).unwrap(), false);
        assert_eq!(
            code(invoice_native(None).unwrap_err()),
            (FailureKind::NotFound, "INVOICE_NOT_FOUND")
        );
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod pg_tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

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
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,created_at,updated_at) VALUES \
             ('acct-ar','chart-1','company','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue',NULL,'THB',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Customer One','THB',0,0);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,created_by,created_at,updated_at) VALUES \
             ('journal-manual','company','chart-1','period-1','J1','2026-01-15','THB','manual','draft','creator-user',1,1),\
             ('journal-field','company','chart-1','period-1','J2','2026-01-15','THB','field_service_parts','draft','creator-user',1,1);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,journal_id,version,created_by,approved_by,created_at,updated_at) VALUES \
             ('invoice-sales','company','party-1','receivable','INV-1','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev','commerce_order','order-1','draft',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-field','company','party-1','receivable','INV-2','2026-01-10','2026-02-10','THB',20000,20000,20000,'acct-ar','acct-rev','field_service','order-9','draft',NULL,1,'creator-user',NULL,1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn flow_verdicts() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            assert!(journal_is_native_pg(&mut transaction, "company", "journal-field").await.unwrap());
            assert!(!journal_is_native_pg(&mut transaction, "company", "journal-manual").await.unwrap());
            let foreign = journal_is_native_pg(&mut transaction, "other-co", "journal-field")
                .await
                .unwrap_err();
            match foreign {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "JOURNAL_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            assert!(invoice_is_native_pg(&mut transaction, "company", "invoice-field").await.unwrap());
            assert!(!invoice_is_native_pg(&mut transaction, "company", "invoice-sales").await.unwrap());
            let missing = invoice_is_native_pg(&mut transaction, "company", "invoice-missing")
                .await
                .unwrap_err();
            match missing {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "INVOICE_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
