//! Finance routing facts only. Neither source ownership nor present authority.
//! Composition must supply the actual trusted Files-backed Workflow witness,
//! acquire all owner locks before snapshot, and revalidate after deferred work.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::record_origin::{
    CurrentFieldPaymentRouting, FieldAttachmentRoutingSource,
};
use sqlx::{Connection, PgConnection};
type Error = PgTransactionError<BusinessError>;
type Unit = ((String, i32, String, String, String), String, Vec<i64>);

/// Retained owner fences, in global acquisition order. The coordinator owns
/// that order across owners and retries the whole unit on 55P03.
const FINANCE_ROUTING_LOCK_SQL: [&str; 3] = [
    "LOCK TABLE public.finance_invoices IN SHARE MODE NOWAIT",
    "LOCK TABLE public.finance_allocations IN SHARE MODE NOWAIT",
    "LOCK TABLE public.finance_journals IN SHARE MODE NOWAIT",
];
const ROUTING_IDENTITY_SQL: &str = "SELECT (SELECT count(DISTINCT relation)=3 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND granted AND mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock') AND relation IN ('public.finance_invoices'::regclass,'public.finance_allocations'::regclass,'public.finance_journals'::regclass)),NOT (row_security_active('public.finance_invoices'::regclass) OR row_security_active('public.finance_allocations'::regclass) OR row_security_active('public.finance_journals'::regclass)),current_setting('search_path')";
const ROUTING_RELATION_IDS_SQL: &str = "SELECT unnest(ARRAY['public.finance_invoices'::regclass::oid::bigint,'public.finance_allocations'::regclass::oid::bigint,'public.finance_journals'::regclass::oid::bigint])";
const ROUTING_UNIT_SQL: &str = "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text,current_user::text";
const RECEIPT_FROM_SQL: &str = "FROM payment_receipts r JOIN public.finance_invoices i ON i.id=r.invoice_id WHERE i.source_type='field_service'";
const ALLOCATION_FROM_SQL: &str = "FROM file_ancestry r JOIN public.finance_allocations a ON a.payment_id=r.target JOIN public.finance_invoices i ON i.id=a.invoice_id WHERE r.kind='finance_payment' AND i.source_type='field_service'";
const JOURNAL_FROM_SQL: &str = "FROM file_ancestry r JOIN public.finance_journals j ON j.id=r.target WHERE r.kind='finance_journal' AND j.source_type='field_service_parts'";
const DIRECT_SET_PATH_SQL: &str = "r.path='direct-set'";
const DIRECT_PATHS_SQL: &str = "r.path IN ('direct-set','direct-upload','direct-upload-set')";
const SOURCE_ATTACHMENT_PATH_SQL: &str = "r.path='source-attachment'";
const SOURCE_PATHS_SQL: &str = "r.path IN ('source-attachment','source-upload','source-upload-set','linked-set','linked-upload','linked-upload-set')";
const GLOBAL_PAYMENT_FINANCE_CTE_SQL: &str = "finance_field_service_invoices AS (SELECT i.id FROM public.finance_invoices i WHERE i.source_type='field_service'), finance_field_payment_allocations AS (SELECT a.payment_id, a.invoice_id FROM public.finance_allocations a JOIN public.finance_invoices i ON i.id=a.invoice_id WHERE i.source_type='field_service')";
const GLOBAL_JOURNAL_FINANCE_CTE_SQL: &str = "finance_field_service_journals AS (SELECT j.id FROM public.finance_journals j WHERE j.source_type='field_service_parts')";

/// Dedicated non-blocking fence; the coordinator owns global order and retries
/// the entire transaction on 55P03. Only canonical public Holding is supported.
pub async fn lock_field_attachment_finance_routing(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_FILE_ROUTING_TRANSACTION_REQUIRED").into());
    }
    for sql in FINANCE_ROUTING_LOCK_SQL {
        sqlx::query(sql)
            .execute(&mut *c)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    Ok(())
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FINANCE_FILE_ROUTING_CHANGED",
        "The Finance file routing source changed.",
    )
    .into()
}
async fn identity(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("FINANCE_FILE_ROUTING_SERIALIZABLE_REQUIRED").into());
    }
    let (held, visible, path): (bool, bool, String) = sqlx::query_as(ROUTING_IDENTITY_SQL)
        .fetch_one(&mut *c)
        .await?;
    if !held {
        return Err(PersistenceError::new("FINANCE_FILE_ROUTING_LOCK_REQUIRED").into());
    }
    if !visible {
        return Err(PersistenceError::new("FINANCE_FILE_ROUTING_RLS_UNSUPPORTED").into());
    }
    let ids: Vec<i64> = sqlx::query_scalar(ROUTING_RELATION_IDS_SQL)
        .fetch_all(&mut *c)
        .await?;
    let unit = sqlx::query_as(ROUTING_UNIT_SQL).fetch_one(c).await?;
    Ok((unit, path, ids))
}
/// Each group distinguishes exact selected-set, all selected-link lineage and
/// all global source lineage. Receipt and allocation branches stay distinct.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PathFlags {
    pub direct_set: bool,
    pub direct: bool,
    pub source_attachment: bool,
    pub source: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceFieldRoutingVector {
    pub payment_receipt: PathFlags,
    pub payment_allocation: PathFlags,
    pub journal: PathFlags,
}
async fn facts<T: FieldAttachmentRoutingSource + ?Sized>(
    c: &mut PgConnection,
    w: &CurrentFieldPaymentRouting<'_, T>,
) -> Result<FinanceFieldRoutingVector, Error> {
    let make = |q: &str| {
        format!(
            "EXISTS(SELECT 1 {} AND {}),EXISTS(SELECT 1 {} AND {}),EXISTS(SELECT 1 {} AND {}),EXISTS(SELECT 1 {} AND {})",
            q,
            DIRECT_SET_PATH_SQL,
            q,
            DIRECT_PATHS_SQL,
            q,
            SOURCE_ATTACHMENT_PATH_SQL,
            q,
            SOURCE_PATHS_SQL
        )
    };
    let sql = format!(
        "{} SELECT {},{},{}",
        w.payment_cte(),
        make(RECEIPT_FROM_SQL),
        make(ALLOCATION_FROM_SQL),
        make(JOURNAL_FROM_SQL)
    );
    let (a, b, c1, d, e, f, g, h, i, j, k, l): (
        bool,
        bool,
        bool,
        bool,
        bool,
        bool,
        bool,
        bool,
        bool,
        bool,
        bool,
        bool,
    ) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(w.selected_link_id())
        .bind(w.company_id())
        .fetch_one(c)
        .await?;
    Ok(FinanceFieldRoutingVector {
        payment_receipt: PathFlags {
            direct_set: a,
            direct: b,
            source_attachment: c1,
            source: d,
        },
        payment_allocation: PathFlags {
            direct_set: e,
            direct: f,
            source_attachment: g,
            source: h,
        },
        journal: PathFlags {
            direct_set: i,
            direct: j,
            source_attachment: k,
            source: l,
        },
    })
}
/// Global marker inputs only; no complete ancestry image or target grant.
pub struct CurrentFinanceFieldRouting<'a, 'b, T: FieldAttachmentRoutingSource + ?Sized> {
    workflow: &'a CurrentFieldPaymentRouting<'b, T>,
    unit: Unit,
    vector: FinanceFieldRoutingVector,
}
pub async fn inspect_finance_field_routing<'a, 'b, T: FieldAttachmentRoutingSource + ?Sized>(
    c: &mut PgConnection,
    workflow: &'a CurrentFieldPaymentRouting<'b, T>,
) -> Result<CurrentFinanceFieldRouting<'a, 'b, T>, Error> {
    let unit = identity(&mut *c).await?;
    workflow.require_current(&mut *c).await?;
    let vector = facts(&mut *c, workflow).await?;
    workflow.require_current(&mut *c).await?;
    if identity(c).await? != unit {
        return Err(changed());
    }
    Ok(CurrentFinanceFieldRouting {
        workflow,
        unit,
        vector,
    })
}
impl<T: FieldAttachmentRoutingSource + ?Sized> CurrentFinanceFieldRouting<'_, '_, T> {
    pub fn vector(&self) -> FinanceFieldRoutingVector {
        self.vector
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if identity(&mut *c).await? != self.unit {
            return Err(changed());
        }
        self.workflow.require_current(&mut *c).await?;
        if facts(&mut *c, self.workflow).await? != self.vector {
            return Err(changed());
        }
        self.workflow.require_current(&mut *c).await?;
        if identity(c).await? != self.unit {
            return Err(changed());
        }
        Ok(())
    }
}

/// Fixed global Finance inputs for the 1092 payment marker. The coordinator
/// joins these to the actual Workflow receipt and Files ancestry relations in
/// SQL, preserving their column collations and raw JSON semantics. No Company
/// filter, candidate cap, caller SQL, target authority or purchase is implied.
pub struct CurrentGlobalFieldPaymentFinanceSources {
    unit: Unit,
}
impl CurrentGlobalFieldPaymentFinanceSources {
    /// Comma-separated CTE bodies, to append to trusted owner-supplied WITH.
    /// Re-evaluate the complete composed predicate after effects; this witness
    /// retains identity and fences, not a materialized snapshot of these rows.
    pub fn cte_sql(&self) -> &'static str {
        GLOBAL_PAYMENT_FINANCE_CTE_SQL
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if identity(c).await? != self.unit {
            return Err(changed());
        }
        Ok(())
    }
}
/// Bind after all pre-snapshot locks, including Workflow and Files. Presence
/// of locks cannot prove when they were acquired or a global negative result.
pub async fn inspect_global_field_payment_finance_sources(
    c: &mut PgConnection,
) -> Result<CurrentGlobalFieldPaymentFinanceSources, Error> {
    Ok(CurrentGlobalFieldPaymentFinanceSources {
        unit: identity(c).await?,
    })
}

/// Finance's global 1097 journal source, separate from Inventory consumption.
/// The caller joins fixed SQL to actual Files-owned ancestry. It retains unit
/// and fences only; rerun the entire joined decision after owner effects.
pub struct CurrentGlobalFieldJournalFinanceSource {
    unit: Unit,
}
impl CurrentGlobalFieldJournalFinanceSource {
    pub fn cte_sql(&self) -> &'static str {
        GLOBAL_JOURNAL_FINANCE_CTE_SQL
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if identity(c).await? != self.unit {
            return Err(changed());
        }
        Ok(())
    }
}
/// Call after every participating owner fence has been acquired pre-snapshot.
/// This cannot certify acquisition timing or current personal authority.
pub async fn inspect_global_field_journal_finance_source(
    c: &mut PgConnection,
) -> Result<CurrentGlobalFieldJournalFinanceSource, Error> {
    Ok(CurrentGlobalFieldJournalFinanceSource {
        unit: identity(c).await?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_unit() -> Unit {
        (
            ("db".into(), 1, "1".into(), "start".into(), "user".into()),
            "public".into(),
            vec![1, 2, 3],
        )
    }

    #[test]
    fn changed_refusal_pins_the_retained_conflict() {
        let PgTransactionError::Business(error) = changed() else {
            panic!("business refusal expected");
        };
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "FINANCE_FILE_ROUTING_CHANGED");
        assert_eq!(error.message, "The Finance file routing source changed.");
    }

    #[test]
    fn lock_sql_pins_the_three_finance_fences_in_order() {
        assert_eq!(
            FINANCE_ROUTING_LOCK_SQL,
            [
                "LOCK TABLE public.finance_invoices IN SHARE MODE NOWAIT",
                "LOCK TABLE public.finance_allocations IN SHARE MODE NOWAIT",
                "LOCK TABLE public.finance_journals IN SHARE MODE NOWAIT",
            ]
        );
    }

    #[test]
    fn identity_sql_pins_locks_rls_and_relation_ids() {
        assert!(ROUTING_IDENTITY_SQL.contains("count(DISTINCT relation)=3 FROM pg_locks"));
        assert!(ROUTING_IDENTITY_SQL.contains(
            "mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock')"
        ));
        for table in [
            "public.finance_invoices",
            "public.finance_allocations",
            "public.finance_journals",
        ] {
            assert!(
                ROUTING_IDENTITY_SQL.contains(&format!("'{table}'::regclass")),
                "{table}"
            );
            assert!(
                ROUTING_IDENTITY_SQL.contains(&format!("row_security_active('{table}'::regclass)")),
                "{table}"
            );
            assert!(
                ROUTING_RELATION_IDS_SQL.contains(&format!("'{table}'::regclass::oid::bigint"))
            );
        }
        assert!(ROUTING_IDENTITY_SQL.contains("),NOT (row_security_active"));
        assert!(ROUTING_IDENTITY_SQL.contains("current_setting('search_path')"));
        // Relation identity is captured in fence order, matching the locks.
        let invoices = ROUTING_RELATION_IDS_SQL.find("finance_invoices").unwrap();
        let allocations = ROUTING_RELATION_IDS_SQL
            .find("finance_allocations")
            .unwrap();
        let journals = ROUTING_RELATION_IDS_SQL.find("finance_journals").unwrap();
        assert!(invoices < allocations && allocations < journals);
        assert_eq!(
            ROUTING_UNIT_SQL,
            "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text,current_user::text"
        );
    }

    #[test]
    fn facts_sql_pins_the_three_retained_from_branches_and_paths() {
        // 1092 receipt branch: Workflow payment_receipts invoice_id is the
        // settlementInvoiceId, joined to a field_service invoice. The receipt
        // CTE itself owns operation, kind and the nine ancestry paths.
        assert_eq!(
            RECEIPT_FROM_SQL,
            "FROM payment_receipts r JOIN public.finance_invoices i ON i.id=r.invoice_id WHERE i.source_type='field_service'"
        );
        // 1092 allocation branch, through each ancestry target as a payment.
        assert_eq!(
            ALLOCATION_FROM_SQL,
            "FROM file_ancestry r JOIN public.finance_allocations a ON a.payment_id=r.target JOIN public.finance_invoices i ON i.id=a.invoice_id WHERE r.kind='finance_payment' AND i.source_type='field_service'"
        );
        // 1097 Finance journal branch only; Inventory consumption is a
        // separate owner witness and is never folded into this vector.
        assert_eq!(
            JOURNAL_FROM_SQL,
            "FROM file_ancestry r JOIN public.finance_journals j ON j.id=r.target WHERE r.kind='finance_journal' AND j.source_type='field_service_parts'"
        );
        assert!(!JOURNAL_FROM_SQL.contains("operational_inventory_consumptions"));
        assert_eq!(DIRECT_SET_PATH_SQL, "r.path='direct-set'");
        assert_eq!(
            DIRECT_PATHS_SQL,
            "r.path IN ('direct-set','direct-upload','direct-upload-set')"
        );
        assert_eq!(SOURCE_ATTACHMENT_PATH_SQL, "r.path='source-attachment'");
        assert_eq!(
            SOURCE_PATHS_SQL,
            "r.path IN ('source-attachment','source-upload','source-upload-set','linked-set','linked-upload','linked-upload-set')"
        );
    }

    #[test]
    fn global_cte_sql_pins_the_1092_and_1097_finance_inputs() {
        let payments = CurrentGlobalFieldPaymentFinanceSources { unit: dummy_unit() };
        assert_eq!(payments.cte_sql(), GLOBAL_PAYMENT_FINANCE_CTE_SQL);
        assert_eq!(
            payments.cte_sql(),
            "finance_field_service_invoices AS (SELECT i.id FROM public.finance_invoices i WHERE i.source_type='field_service'), finance_field_payment_allocations AS (SELECT a.payment_id, a.invoice_id FROM public.finance_allocations a JOIN public.finance_invoices i ON i.id=a.invoice_id WHERE i.source_type='field_service')"
        );
        let journals = CurrentGlobalFieldJournalFinanceSource { unit: dummy_unit() };
        assert_eq!(journals.cte_sql(), GLOBAL_JOURNAL_FINANCE_CTE_SQL);
        assert_eq!(
            journals.cte_sql(),
            "finance_field_service_journals AS (SELECT j.id FROM public.finance_journals j WHERE j.source_type='field_service_parts')"
        );
        // Global inputs carry no Company filter; the selected Company scope
        // stays in the Files ancestry root composed by the coordinator.
        for sql in [payments.cte_sql(), journals.cte_sql()] {
            assert!(!sql.contains("company_id"), "{sql}");
        }
    }

    #[test]
    fn routing_vector_keeps_the_three_branches_distinct() {
        let none = PathFlags {
            direct_set: false,
            direct: false,
            source_attachment: false,
            source: false,
        };
        let vector = FinanceFieldRoutingVector {
            payment_receipt: PathFlags {
                direct_set: true,
                ..none
            },
            payment_allocation: none,
            journal: PathFlags {
                source_attachment: true,
                source: true,
                ..none
            },
        };
        assert!(vector.payment_receipt.direct_set);
        assert_eq!(vector.payment_allocation, none);
        assert!(vector.journal.source_attachment && vector.journal.source);
        let copied = vector;
        assert_eq!(copied, vector);
    }
}
