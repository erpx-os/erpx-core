//! Finance owns candidate enumeration; outer composition retains each source.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::PgConnection;

/// Retained bounded read: at most 10,000 candidates (the TS transport
/// validator rejects `data.length > 10000`); fetch one extra row to
/// prove overflow.
const FIELD_WORK_LIMIT: usize = 10000;

const CANDIDATES_SQL: &str = "SELECT kind,id FROM (SELECT 'invoice'::text kind,i.id FROM finance_invoices i WHERE i.company_id=$1 AND erpx_finance_field_invoice_owned(i.id,i.company_id) UNION ALL SELECT 'journal'::text kind,j.id FROM finance_journals j WHERE j.company_id=$1 AND erpx_finance_field_journal_owned(j.id,j.company_id)) candidates ORDER BY kind,id LIMIT 10001";

fn limit_error() -> PgTransactionError<BusinessError> {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_WORK_LIMIT",
        "The financial Work contribution exceeds its bounded read.",
    )
    .into()
}

fn bounded(
    rows: Vec<(String, String)>,
) -> Result<Vec<(String, String)>, PgTransactionError<BusinessError>> {
    if rows.len() > FIELD_WORK_LIMIT {
        return Err(limit_error());
    }
    Ok(rows)
}

pub async fn field_financial_work_candidates(
    c: &mut PgConnection,
    company: &CompanyId,
) -> Result<Vec<(String, String)>, PgTransactionError<BusinessError>> {
    let rows: Vec<(String, String)> = sqlx::query_as(CANDIDATES_SQL)
        .bind(company.as_str())
        .fetch_all(c)
        .await?;
    bounded(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_work_candidates_sql_pins_company_owned_union_order_and_bound() {
        assert_eq!(
            CANDIDATES_SQL,
            "SELECT kind,id FROM (SELECT 'invoice'::text kind,i.id FROM finance_invoices i WHERE i.company_id=$1 AND erpx_finance_field_invoice_owned(i.id,i.company_id) UNION ALL SELECT 'journal'::text kind,j.id FROM finance_journals j WHERE j.company_id=$1 AND erpx_finance_field_journal_owned(j.id,j.company_id)) candidates ORDER BY kind,id LIMIT 10001"
        );
        assert_eq!(CANDIDATES_SQL.matches("$1").count(), 2);
        assert_eq!(FIELD_WORK_LIMIT, 10000);
    }

    #[test]
    fn field_work_bounded_allows_limit_and_rejects_limit_plus_one() {
        let at_limit: Vec<(String, String)> = (0..FIELD_WORK_LIMIT)
            .map(|n| ("invoice".into(), format!("inv-{n}")))
            .collect();
        let kept = bounded(at_limit).unwrap();
        assert_eq!(kept.len(), FIELD_WORK_LIMIT);
        assert_eq!(kept[0], ("invoice".into(), "inv-0".into()));

        let over: Vec<(String, String)> = (0..=FIELD_WORK_LIMIT)
            .map(|n| ("journal".into(), format!("jrn-{n}")))
            .collect();
        match bounded(over) {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "FINANCE_WORK_LIMIT");
                assert_eq!(
                    error.message,
                    "The financial Work contribution exceeds its bounded read."
                );
            }
            other => panic!("expected FINANCE_WORK_LIMIT, got {:?}", other.map(|_| "ok")),
        }
    }

    #[test]
    fn field_work_bounded_passes_small_rows_through_in_order() {
        let rows = vec![
            ("invoice".into(), "a".into()),
            ("invoice".into(), "b".into()),
            ("journal".into(), "c".into()),
        ];
        assert_eq!(bounded(rows.clone()).unwrap(), rows);
        assert!(bounded(Vec::new()).unwrap().is_empty());
    }
}
