//! Minimal read source; no post/reviewer, period-open or active-account policy.
//! Foreign-owner and secondary-book admission remains explicitly unsupported.
use crate::adapters::postgres_manual_draft_provenance::{
    CurrentManualDraftProvenance, inspect_manual_draft_provenance_with_limit,
    lock_manual_draft_provenance,
};
use crate::{application::journal::FinanceActor, public::journal_detail::*};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId, UserId};
use erpx_workflow_server::public::record_origin::{
    PgRecordOrigin, RecordOriginRequest, lock_record_origin_sources, read_record_origin_with_limit,
    verify_record_origin,
};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::{Connection, PgConnection};
type Error = PgTransactionError<BusinessError>;
const BYTE_LIMIT: usize = 2 * 1024 * 1024;
const ROW_LIMIT: usize = 10_000;
const HEADER: &str = "SELECT jsonb_build_object('id',j.id,'company_id',j.company_id,'chart_id',j.chart_id,'currency',j.currency,'source_type',j.source_type,'source_id',j.source_id,'created_by',j.created_by,'journal_number',j.journal_number,'is_opening',j.is_opening)::text FROM finance_journals j WHERE j.company_id=$1 AND j.id=$2 FOR SHARE OF j";
fn source_header(row: &FinanceLedgerRow) -> Result<FinanceLedgerRow, Error> {
    [
        "id",
        "company_id",
        "chart_id",
        "currency",
        "source_type",
        "source_id",
        "created_by",
        "journal_number",
        "is_opening",
    ]
    .into_iter()
    .map(|key| Ok((key.into(), row.get(key).ok_or_else(denied)?.clone())))
    .collect()
}

fn denied() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "JOURNAL_NOT_FOUND",
        "Journal not found.",
    )
    .into()
}
fn limit() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "JOURNAL_DETAIL_SOURCE_LIMIT",
        "The journal exceeds this bounded read.",
    )
    .into()
}
async fn witness(c: &mut PgConnection) -> Result<(String, i32, String, String), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("JOURNAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("JOURNAL_SERIALIZABLE_TRANSACTION_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
pub async fn lock_journal_detail_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("JOURNAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    lock_record_origin_sources(c).await?;
    // Utility-only before IAM's first snapshot. These retained absence/source
    // fences also cover new editions/lines/book relationships, not just rows.
    sqlx::query("LOCK TABLE finance_journals,finance_journal_lines,finance_manual_draft_editions,finance_accounts,finance_charts,finance_book_postings,finance_book_rules IN SHARE MODE").execute(&mut *c).await?;
    lock_manual_draft_provenance(c, false).await?;
    Ok(())
}
pub(super) struct Budget {
    pub(super) bytes: usize,
    pub(super) rows: usize,
}
pub(super) async fn rows(
    c: &mut PgConnection,
    sql: &str,
    company: &str,
    id: &str,
    budget: &mut Budget,
) -> Result<Vec<FinanceLedgerRow>, Error> {
    let guarded = format!(
        "WITH requested AS MATERIALIZED ({sql}), measured AS(SELECT value,row_number()OVER() ordinal,octet_length(value)::bigint bytes FROM requested bounded(value)),admitted AS(SELECT value,ordinal,bytes,sum(bytes)OVER(ORDER BY ordinal)total FROM measured)SELECT CASE WHEN bytes>262144 OR total>$3 THEN NULL ELSE value END FROM admitted ORDER BY ordinal"
    );
    let mut stream = sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(guarded))
        .bind(company)
        .bind(id)
        .bind(i64::try_from(BYTE_LIMIT.saturating_sub(budget.bytes)).map_err(|_| limit())?)
        .fetch(c);
    let mut result = Vec::new();
    while let Some(raw) = stream.try_next().await? {
        let raw = raw.ok_or_else(limit)?;
        budget.bytes = budget.bytes.checked_add(raw.len()).ok_or_else(limit)?;
        budget.rows += 1;
        if budget.bytes > BYTE_LIMIT || budget.rows > ROW_LIMIT {
            return Err(limit());
        }
        let value: std::collections::BTreeMap<String, Value> =
            serde_json::from_str(&raw).map_err(|_| denied())?;
        let mut row = FinanceLedgerRow::new();
        for (k, v) in value {
            row.insert(
                k,
                match v {
                    Value::String(s) => FinanceLedgerValue::Text(s),
                    Value::Null => FinanceLedgerValue::Null,
                    Value::Number(n) => FinanceLedgerValue::Integer(FinanceReadInteger::new(
                        n.as_i64().ok_or_else(limit)?,
                    )?),
                    _ => return Err(limit()),
                },
            );
        }
        result.push(row);
    }
    Ok(result)
}
fn text<'a>(row: &'a FinanceLedgerRow, key: &str) -> Result<&'a str, Error> {
    match row.get(key) {
        Some(FinanceLedgerValue::Text(v)) => Ok(v),
        _ => Err(denied()),
    }
}
fn integer(row: &FinanceLedgerRow, key: &str) -> Result<i64, Error> {
    match row.get(key) {
        Some(FinanceLedgerValue::Integer(v)) => Ok(v.get()),
        _ => Err(denied()),
    }
}
async fn payload(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<FinanceJournalDetail, Error> {
    let mut budget = Budget { bytes: 0, rows: 0 };
    let mut headers=rows(c,"SELECT to_jsonb(j)::text FROM finance_journals j JOIN finance_charts h ON h.id=j.chart_id AND h.company_id=j.company_id WHERE j.company_id=$1 AND j.id=$2 FOR SHARE OF j,h",actor.company_id.as_str(),id,&mut budget).await?;
    if headers.len() != 1 {
        return Err(denied());
    }
    let journal = headers.remove(0);
    let corrupt: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id LEFT JOIN finance_accounts a ON a.id=l.account_id WHERE j.company_id=$1 AND j.id=$2 AND (a.id IS NULL OR a.company_id<>j.company_id OR a.chart_id<>j.chart_id))").bind(actor.company_id.as_str()).bind(id).fetch_one(&mut *c).await?;
    if corrupt {
        return Err(denied());
    }
    let lines=rows(c,"SELECT (to_jsonb(l)||jsonb_build_object('code',a.code,'name',a.name))::text FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id JOIN finance_accounts a ON a.id=l.account_id AND a.company_id=j.company_id AND a.chart_id=j.chart_id WHERE j.company_id=$1 AND j.id=$2 ORDER BY l.ordinal LIMIT 10001 FOR SHARE OF l,a,j",actor.company_id.as_str(),id,&mut budget).await?;
    let history=rows(c,"SELECT to_jsonb(h)::text FROM finance_manual_draft_editions h WHERE h.company_id=$1 AND h.journal_id=$2 ORDER BY h.journal_version LIMIT 10001 FOR SHARE OF h",actor.company_id.as_str(),id,&mut budget).await?;
    Ok(FinanceJournalDetail {
        journal,
        lines,
        history,
    })
}
pub struct CurrentJournalDetail {
    actor: FinanceActor,
    id: String,
    transaction: (String, i32, String, String),
    detail: FinanceJournalDetail,
    origins: Vec<PgRecordOrigin>,
    manual_provenance: Vec<CurrentManualDraftProvenance>,
    ancestors: Vec<FinanceLedgerRow>,
}
impl CurrentJournalDetail {
    pub fn detail(&self) -> &FinanceJournalDetail {
        &self.detail
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if witness(c).await? != self.transaction {
            return Err(denied());
        }
        for origin in &self.origins {
            verify_record_origin(c, origin).await?;
        }
        for origin in &self.manual_provenance {
            origin.require_current(c).await?;
        }
        let mut budget = Budget { bytes: 0, rows: 0 };
        for ancestor in &self.ancestors {
            let fresh = rows(
                c,
                HEADER,
                self.actor.company_id.as_str(),
                text(ancestor, "id")?,
                &mut budget,
            )
            .await?;
            if fresh.as_slice() != std::slice::from_ref(ancestor) {
                return Err(denied());
            }
        }
        if payload(c, &self.actor, &self.id).await? != self.detail {
            return Err(denied());
        }
        Ok(())
    }
}

/// Company-scoped journal existence check: the retained TS
/// `journalDetail` row-or-404 outcome without its payload. The
/// `finance_rd_ledger_journal` plan binds `[id, companyId]` with no
/// source-type restriction, so any journal in the actor's Company
/// exists here — manual, payroll-posted, system, secondary-book or
/// reversal. Unlike [`read_journal_detail`] this applies no
/// ancestry/provenance fence and reads no lines, charts or history.
/// Purchase/authority admission stays the caller's, as with
/// `read_journal_detail`; missing or foreign journals fail with the
/// same `JOURNAL_NOT_FOUND` business error as the detail read.
pub async fn require_journal_exists_on(
    connection: &mut PgConnection,
    actor: &FinanceActor,
    id: &RecordId,
) -> Result<(), Error> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_journals j WHERE j.company_id=$1 AND j.id=$2)",
    )
    .bind(actor.company_id.as_str())
    .bind(id.as_str())
    .fetch_one(&mut *connection)
    .await?;
    if exists { Ok(()) } else { Err(denied()) }
}
pub async fn read_journal_detail(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &RecordId,
) -> Result<CurrentJournalDetail, Error> {
    let transaction = witness(c).await?;
    let detail = payload(c, actor, id.as_str()).await?;
    let mut ancestors = Vec::new();
    let mut current = source_header(&detail.journal)?;
    let mut ancestry_budget = Budget { bytes: 0, rows: 0 };
    let mut seen = std::collections::BTreeSet::new();
    let mut origins = Vec::new();
    let mut manual_provenance = Vec::new();
    let mut origin_bytes = 0usize;
    for depth in 0..=100 {
        let current_id = text(&current, "id")?.to_owned();
        if !seen.insert(current_id.clone()) {
            return Err(denied());
        }
        let secondary: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_book_postings WHERE secondary_journal_id=$1) OR EXISTS(SELECT 1 FROM finance_book_rules WHERE company_id=$2 AND secondary_chart_id=$3 AND status='approved')",
        )
        .bind(&current_id).bind(actor.company_id.as_str()).bind(text(&current,"chart_id")?)
        .fetch_one(&mut *c)
        .await?;
        if secondary {
            return Err(denied());
        }
        let kind = text(&current, "source_type")?;
        let reversal = kind == "reversal";
        let root = !reversal;
        let manual_root = root
            && kind == "manual"
            && current.get("source_id") == Some(&FinanceLedgerValue::Null)
            && integer(&current, "is_opening")? == 0;
        let opening_root = root
            && depth == 0
            && kind == "opening_import"
            && text(&current, "source_id")? == text(&current, "chart_id")?
            && integer(&current, "is_opening")? == 1;
        if root && !manual_root && !opening_root {
            ancestors.push(current.clone());
            break;
        }
        let key = current_id
            .strip_prefix(if root { "journal-" } else { "reversal-" })
            .filter(|v| !v.is_empty())
            .ok_or_else(denied)?;
        let parent = if root {
            current_id.as_str()
        } else {
            text(&current, "source_id")?
        };
        if manual_root {
            let proof = inspect_manual_draft_provenance_with_limit(
                c,
                &actor.company_id,
                &current_id,
                (4 * 1024 * 1024_usize).saturating_sub(origin_bytes),
            )
            .await?;
            origin_bytes = origin_bytes
                .checked_add(proof.retained_text_bytes())
                .filter(|n| *n <= 4 * 1024 * 1024)
                .ok_or_else(limit)?;
            let _ = origin_bytes;
            manual_provenance.push(proof);
            ancestors.push(current.clone());
            break;
        }
        let receipt_limit = (4 * 1024 * 1024_usize)
            .saturating_sub(origin_bytes)
            .saturating_sub(
                key.len()
                    + parent.len()
                    + actor.company_id.as_str().len()
                    + text(&current, "created_by")?.len()
                    + 1024,
            );
        let origin = read_record_origin_with_limit(
            c,
            RecordOriginRequest {
                command_key: key.into(),
                operation: if root {
                    "finance.journal.create"
                } else {
                    "finance.journal.reverse"
                }
                .into(),
                record_id: parent.into(),
                creator_user_id: UserId::new(text(&current, "created_by")?)?,
                company_id: actor.company_id.clone(),
            },
            receipt_limit,
        )
        .await?
        .ok_or_else(denied)?;
        origin_bytes = origin_bytes
            .checked_add(origin.retained_text_bytes())
            .ok_or_else(limit)?;
        if origin_bytes > 4 * 1024 * 1024 || origin.result().as_str().chars().count() > 16384 {
            return Err(limit());
        }
        let result: Value = serde_json::from_str(origin.result().as_str()).map_err(|_| denied())?;
        if root {
            if result["id"] != current_id
                || result["number"] != format!("J-{key}")
                || result["status"] != "draft"
                || result["version"] != 1
                || text(&current, "journal_number")? != format!("J-{key}")
            {
                return Err(denied());
            }
        } else if result["reversalJournalId"] != current_id
            || result["reversedJournalId"] != parent
            || text(&current, "journal_number")? != format!("REV-{key}")
        {
            return Err(denied());
        }
        origins.push(origin);
        ancestors.push(current.clone());
        if root {
            break;
        }
        if depth == 100 {
            return Err(limit());
        }
        let mut headers = rows(
            c,
            HEADER,
            actor.company_id.as_str(),
            parent,
            &mut ancestry_budget,
        )
        .await?;
        current = headers.pop().ok_or_else(denied)?;
        if text(&current, "chart_id")? != text(&detail.journal, "chart_id")?
            || text(&current, "currency")? != text(&detail.journal, "currency")?
        {
            return Err(denied());
        }
    }
    // All ancestry stays Finance-owned and is rechecked by retained table/tuple
    // sources; no foreign label can select a capability or permission.
    Ok(CurrentJournalDetail {
        actor: actor.clone(),
        id: id.as_str().into(),
        transaction,
        detail,
        origins,
        manual_provenance,
        ancestors,
    })
}

/// Bounded Finance-owned payload for an already inspected direct Service target.
/// Cross-owner provenance and authorization remain the composition's responsibility.
pub struct CurrentFieldServiceJournalDetail {
    actor: FinanceActor,
    id: String,
    transaction: (String, i32, String, String),
    detail: FinanceJournalDetail,
    invoice_source: Option<(String, String)>,
    field_finance_link: Option<()>,
}
impl CurrentFieldServiceJournalDetail {
    pub fn detail(&self) -> &FinanceJournalDetail {
        &self.detail
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if witness(c).await? != self.transaction
            || payload(c, &self.actor, &self.id).await? != self.detail
        {
            return Err(denied());
        }
        if let Some(expected) = &self.invoice_source
            && invoice_journal_link(c, &self.actor, &self.id)
                .await?
                .as_ref()
                != Some(expected)
        {
            return Err(denied());
        }
        if self.field_finance_link.is_some()
            && !field_finance_journal_link(c, &self.actor, &self.id).await?
        {
            return Err(denied());
        }
        Ok(())
    }
}
pub async fn read_field_service_journal_detail(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &RecordId,
    target: &crate::public::journal_review::CurrentFieldServicePartsJournalTarget,
) -> Result<CurrentFieldServiceJournalDetail, Error> {
    let facts = target.facts();
    if facts.holding_id != actor.holding_id
        || facts.company_id != actor.company_id
        || facts.journal_id != id.as_str()
    {
        return Err(denied());
    }
    target.require_current(c).await?;
    Ok(CurrentFieldServiceJournalDetail {
        actor: actor.clone(),
        id: id.as_str().into(),
        transaction: witness(c).await?,
        detail: payload(c, actor, id.as_str()).await?,
        invoice_source: None,
        field_finance_link: None,
    })
}

/// Finance-owned structural link for a generic Field Finance History journal.
/// The selected journal must be an actual payment/reversal journal, a Field
/// invoice journal, or a Field parts journal in the same Company. Field lineage,
/// purchase admission and the retained joined decision remain the composition's
/// responsibility; this only prevents an arbitrary journal payload from being
/// exposed through the generic source port.
async fn field_finance_journal_link(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_journals j WHERE j.company_id=$1 AND j.id=$2 AND (\
         EXISTS(SELECT 1 FROM finance_payments p WHERE p.company_id=j.company_id AND (p.journal_id=j.id OR p.fx_journal_id=j.id))\
         OR EXISTS(SELECT 1 FROM finance_payment_reversals r JOIN finance_payments p ON p.id=r.payment_id AND p.company_id=j.company_id WHERE r.reversal_journal_id=j.id OR r.fx_reversal_journal_id=j.id)\
         OR EXISTS(SELECT 1 FROM finance_invoices i WHERE i.company_id=j.company_id AND i.journal_id=j.id AND i.source_type='field_service')\
         OR (j.source_type='field_service_parts' AND EXISTS(SELECT 1 FROM operational_inventory_consumptions x WHERE x.company_id=j.company_id AND x.journal_id=j.id AND x.source_kind='field_service'))\
         ))",
    )
    .bind(actor.company_id.as_str())
    .bind(id)
    .fetch_one(c)
    .await?)
}
/// Bounded payload for an already inspected generic Field Finance History
/// journal. The caller must retain and revalidate the joined Field decision.
pub async fn read_field_finance_journal_detail(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &RecordId,
) -> Result<CurrentFieldServiceJournalDetail, Error> {
    if !field_finance_journal_link(c, actor, id.as_str()).await? {
        return Err(denied());
    }
    let result = CurrentFieldServiceJournalDetail {
        actor: actor.clone(),
        id: id.as_str().into(),
        transaction: witness(c).await?,
        detail: payload(c, actor, id.as_str()).await?,
        invoice_source: None,
        field_finance_link: Some(()),
    };
    result.require_current(c).await?;
    Ok(result)
}

// A book label alone grants nothing. Retain the exact Finance-owned invoice,
// primary journal and (for a projection) immutable book edge in this same unit.
// Current Field lineage and purchase admission remain the composition's duty.
async fn invoice_journal_link(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<Option<(String, String)>, Error> {
    Ok(sqlx::query_as("SELECT i.id,encode(sha256(convert_to(jsonb_build_array(j.id,j.company_id,j.source_type,j.source_id,j.chart_id,j.currency,j.period_id,j.status,j.version,p.id,p.company_id,p.source_type,p.source_id,p.chart_id,p.currency,p.status,p.version,i.id,i.journal_id,i.source_type,i.source_id,i.version,to_jsonb(b),r.id,r.primary_chart_id,r.secondary_chart_id,r.effective_date,r.status,r.version)::text,'UTF8')),'hex') FROM finance_journals j JOIN finance_journals p ON p.id=CASE WHEN j.source_type='book_projection' THEN j.source_id ELSE j.id END AND p.company_id=j.company_id JOIN finance_invoices i ON i.id=p.source_id AND i.journal_id=p.id AND i.company_id=p.company_id AND i.source_type='field_service' LEFT JOIN finance_book_postings b ON b.secondary_journal_id=j.id AND b.primary_journal_id=p.id AND b.company_id=j.company_id LEFT JOIN finance_book_rules r ON r.id=b.rule_id AND r.company_id=j.company_id WHERE j.company_id=$1 AND j.id=$2 AND p.source_type='invoice' AND p.status IN('posted','reversed') AND j.status IN('posted','reversed') AND (j.id=p.id OR (j.source_type='book_projection' AND b.secondary_journal_id=j.id AND j.chart_id=r.secondary_chart_id AND p.chart_id=r.primary_chart_id AND r.effective_date<=p.entry_date AND j.currency=p.currency AND j.period_id=p.period_id)) FOR SHARE OF j,p,i")
        .bind(actor.company_id.as_str()).bind(id).fetch_optional(c).await?)
}
pub async fn read_field_service_invoice_journal_detail(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &RecordId,
) -> Result<Option<(String, CurrentFieldServiceJournalDetail)>, Error> {
    let Some(source) = invoice_journal_link(c, actor, id.as_str()).await? else {
        return Ok(None);
    };
    let result = CurrentFieldServiceJournalDetail {
        actor: actor.clone(),
        id: id.as_str().into(),
        transaction: witness(c).await?,
        detail: payload(c, actor, id.as_str()).await?,
        invoice_source: Some(source.clone()),
        field_finance_link: None,
    };
    result.require_current(c).await?;
    Ok(Some((source.0, result)))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::journal_list::{lock_journal_list_sources, read_journal_list};
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
        migrate_database,
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId};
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
             ('chart-1','company','Main chart','THB','system',0,0),\
             ('chart-foreign','other-company','Foreign chart','THB','system',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31',1),\
             ('period-foreign','other-company','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,created_by,created_at,updated_at) VALUES \
             ('journal-manual','company','chart-1','period-1','J1','2026-01-15','THB','manual','draft','creator-user',1,1),\
             ('journal-nonmanual','company','chart-1','period-1','J2','2026-01-15','THB','field_service_parts','draft','creator-user',1,1),\
             ('journal-foreign','other-company','chart-foreign','period-foreign','J3','2026-01-15','THB','manual','draft','creator-user',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn journal_exists_scope() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let actor = FinanceActor {
                user_id: UserId::new("user-1").unwrap(),
                holding_id: HoldingId::new("holding-1").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                assignment_id: AssignmentId::new("assignment-1").unwrap(),
            };
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Manual and non-manual roots both exist: the detail
            // ancestry fence denies the latter, existence must not.
            for id in ["journal-manual", "journal-nonmanual"] {
                require_journal_exists_on(&mut transaction, &actor, &RecordId::new(id).unwrap())
                    .await
                    .unwrap();
            }
            for id in ["journal-missing", "journal-foreign"] {
                let error = require_journal_exists_on(
                    &mut transaction,
                    &actor,
                    &RecordId::new(id).unwrap(),
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.kind, FailureKind::NotFound);
                        assert_eq!(error.code, "JOURNAL_NOT_FOUND");
                        assert_eq!(error.message, "Journal not found.");
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn journal_detail_cross_chart_line_denied() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            sqlx::raw_sql(
                "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
                 ('chart-cross','company','Cross chart','THB','system',0,0);\
                 INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at) VALUES \
                 ('acct-valid','company','chart-1','1000','Cash','asset','THB',0,'none','active',1,0,0),\
                 ('acct-cross','company','chart-cross','2000','Cross cash','asset','THB',0,'none','active',1,0,0);\
                 INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,created_by,created_at,updated_at) VALUES \
                 ('journal-cross','company','chart-1','period-1','JX1','2026-01-15','THB','manual','posted','creator-user',1,1),\
                 ('journal-valid','company','chart-1','period-1','JX2','2026-01-15','THB','manual','posted','creator-user',1,1),\
                 ('journal-reversal-valid','company','chart-1','period-1','JVX2','2026-01-16','THB','reversal','posted','creator-user',1,1);\
                 INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES \
                 ('line-cross-valid','journal-cross','acct-valid','',100,0,100,0,'{}',0),\
                 ('line-cross-cross','journal-cross','acct-cross','',0,100,0,100,'{}',1),\
                 ('line-valid-debit','journal-valid','acct-valid','',100,0,100,0,'{}',0),\
                 ('line-valid-credit','journal-valid','acct-valid','',0,100,0,100,'{}',1),\
                 ('line-reversal-debit','journal-reversal-valid','acct-valid','',0,100,0,100,'{}',0),\
                 ('line-reversal-credit','journal-reversal-valid','acct-valid','',100,0,100,0,'{}',1);",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let actor = FinanceActor {
                user_id: UserId::new("user-1").unwrap(),
                holding_id: HoldingId::new("holding-1").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                assignment_id: AssignmentId::new("assignment-1").unwrap(),
            };
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_journal_detail_sources(&mut transaction).await.unwrap();
            let error = match payload(&mut transaction, &actor, "journal-cross").await {
                Ok(_) => panic!("cross-chart line detail must be denied"),
                Err(error) => error,
            };
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "JOURNAL_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            for id in ["journal-valid", "journal-reversal-valid"] {
                let detail = payload(&mut transaction, &actor, id).await.unwrap();
                assert_eq!(detail.lines.len(), 2);
                assert_eq!(
                    detail.lines[0].get("code"),
                    Some(&FinanceLedgerValue::Text("1000".to_owned()))
                );
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn system_root_detail_matches_list_and_secondary_stays_denied() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let actor = FinanceActor {
                user_id: UserId::new("user-1").unwrap(),
                holding_id: HoldingId::new("holding-1").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                assignment_id: AssignmentId::new("assignment-1").unwrap(),
            };
            let list_ids = |pool: DatabasePool, chart: &'static str| async move {
                PgUnitOfWork::new(pool.clone())
                    .run(TransactionOptions::default(), move |connection| {
                        Box::pin(async move {
                            lock_journal_list_sources(connection).await?;
                            let list = read_journal_list(
                                connection,
                                "company",
                                Some(chart),
                                "all",
                                None,
                            )
                            .await?;
                            Ok(list
                                .journals
                                .iter()
                                .filter_map(|row| {
                                    row.get("id").and_then(Value::as_str).map(str::to_owned)
                                })
                                .collect::<Vec<_>>())
                        })
                    })
                    .await
                    .unwrap()
            };
            assert!(list_ids(pool.clone(), "chart-1")
                .await
                .iter()
                .any(|id| id == "journal-nonmanual"));
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_journal_detail_sources(&mut transaction).await.unwrap();
            let source = read_journal_detail(
                &mut transaction,
                &actor,
                &RecordId::new("journal-nonmanual").unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(
                source.detail().journal.get("id"),
                Some(&FinanceLedgerValue::Text(
                    "journal-nonmanual".to_owned()
                ))
            );
            source.require_current(&mut transaction).await.unwrap();
            transaction.rollback().await.unwrap();
            sqlx::raw_sql(
                "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
                 ('chart-2','company','Secondary','THB','system',0,0);\
                 INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,created_by,created_at,updated_at) VALUES \
                 ('journal-secondary','company','chart-2','period-1','J4','2026-01-15','THB','manual','draft','creator-user',2,2);\
                 INSERT INTO finance_book_rules(id,company_id,primary_chart_id,secondary_chart_id,effective_date,status,version,prepared_by,reviewed_by,reason,opening_json,opening_hash,opening_period_id,created_at,reviewed_at) VALUES \
                 ('rule-1','company','chart-1','chart-2','2026-01-01','approved',1,'fixture-a','fixture-b','Secondary book','[]','synthetic-opening-hash','period-1',0,0);\
                 INSERT INTO finance_book_postings(primary_journal_id,secondary_journal_id,rule_id,company_id,source_version,created_at) VALUES \
                 ('journal-manual','journal-secondary','rule-1','company',1,0);",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            assert!(list_ids(pool.clone(), "chart-2").await.is_empty());
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_journal_detail_sources(&mut transaction).await.unwrap();
            let error = match read_journal_detail(
                &mut transaction,
                &actor,
                &RecordId::new("journal-secondary").unwrap(),
            )
            .await
            {
                Ok(_) => panic!("secondary journal detail must be denied"),
                Err(error) => error,
            };
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "JOURNAL_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
