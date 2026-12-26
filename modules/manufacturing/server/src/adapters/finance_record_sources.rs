//! Rust successor for the former TS `finance-record-sources` journal owner
//! source, whose TS emitters were deleted after the W206 consumer repoint
//! to the native `finance-journal-sources` plan. Text-only emitter plus
//! the owner-existence handler the Finance consumer splices today via
//! `rootOwnerExistsSql(roots, journal, 'owner_source')`; nothing here
//! opens a transaction, locks, or writes.
//! `journal_owner_exists` is exported for composition to mount on its
//! Holding connection; no caller is mounted yet.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// Sum subquery renderer, successor to the deleted TS `manufacturingSumSelect`.
pub fn manufacturing_sum_select(column: &str, tail: &str) -> String {
    format!("(SELECT sum({column}){tail})")
}

/// Journal renderer, successor to the deleted TS `manufacturingJournalSelect`.
pub fn manufacturing_journal_select(columns: &str) -> String {
    format!(
        "SELECT {columns} FROM manufacturing_order_postings posting\n \
         JOIN manufacturing_orders production ON production.id=posting.order_id \
         AND production.company_id=posting.company_id \
         AND production.version>=posting.source_order_version\n \
         JOIN planning_recommendations recommendation ON \
         recommendation.id=production.recommendation_id\n \
         JOIN planning_scenarios scenario ON scenario.id=recommendation.scenario_id \
         AND scenario.company_id=production.company_id \
         AND scenario.branch_id=production.branch_id \
         AND scenario.warehouse_id=production.warehouse_id \
         AND scenario.specification_id=production.specification_id \
         AND scenario.specification_version=production.specification_version \
         AND scenario.status='released'\n \
         JOIN manufacturing_specifications specification \
         ON specification.id=production.specification_id \
         AND specification.company_id=production.company_id\n \
         JOIN manufacturing_order_events event ON event.order_id=production.id \
         AND event.version=posting.source_order_version \
         AND event.actor_id=posting.created_by \
         AND event.id='mfg-event-'||substring(posting.id FROM length('mfg-posting-')+1)\n \
         JOIN command_receipts receipt \
         ON receipt.command_id=substring(posting.id FROM length('mfg-posting-')+1) \
         AND receipt.record_id=production.id AND receipt.actor_id=event.actor_id \
         AND receipt.authority_json::jsonb->>'companyId'=production.company_id \
         AND receipt.operation='manufacturing.order.'||event.action\n \
         JOIN manufacturing_accounting_profiles profile ON profile.id=posting.profile_id \
         AND profile.company_id=posting.company_id AND profile.version>=posting.profile_version\n \
         JOIN finance_journals journal ON journal.id=posting.journal_id \
         AND journal.company_id=posting.company_id AND journal.chart_id=profile.chart_id \
         AND journal.currency=posting.currency AND journal.currency=profile.currency \
         AND journal.source_type='manufacturing_'||posting.phase \
         AND journal.source_id=production.id AND journal.status='posted'\n \
         WHERE posting.amount_minor>0 AND event.action=CASE posting.phase \
         WHEN 'issue' THEN 'issue' WHEN 'report' THEN 'report' \
         WHEN 'output' THEN 'pass-qc' ELSE 'scrap' END\n \
         AND (event.details_json::jsonb->>'expectedVersion')::bigint=\
         posting.source_order_version-1\n \
         AND {}=posting.amount_minor AND {}=posting.amount_minor\n \
         AND {}=posting.amount_minor",
        manufacturing_sum_select(
            "debit_minor",
            " FROM finance_journal_lines WHERE journal_id=journal.id"
        ),
        manufacturing_sum_select(
            "credit_minor",
            " FROM finance_journal_lines WHERE journal_id=journal.id"
        ),
        manufacturing_sum_select(
            "amount_minor",
            " FROM manufacturing_cost_movements movement \
             WHERE movement.company_id=posting.company_id \
             AND movement.order_id=production.id \
             AND movement.source_type='production_event' \
             AND movement.source_id=event.id AND movement.journal_id=journal.id",
        ),
    )
}

/// The sole exported journal statement (`{ journal }`), rendered with the
/// retained `posting.company_id,posting.journal_id id` projection.
pub const JOURNAL_SQL: &str = "SELECT posting.company_id,posting.journal_id id \
 FROM manufacturing_order_postings posting\n \
 JOIN manufacturing_orders production ON production.id=posting.order_id \
 AND production.company_id=posting.company_id \
 AND production.version>=posting.source_order_version\n \
 JOIN planning_recommendations recommendation ON \
 recommendation.id=production.recommendation_id\n \
 JOIN planning_scenarios scenario ON scenario.id=recommendation.scenario_id \
 AND scenario.company_id=production.company_id \
 AND scenario.branch_id=production.branch_id \
 AND scenario.warehouse_id=production.warehouse_id \
 AND scenario.specification_id=production.specification_id \
 AND scenario.specification_version=production.specification_version \
 AND scenario.status='released'\n \
 JOIN manufacturing_specifications specification \
 ON specification.id=production.specification_id \
 AND specification.company_id=production.company_id\n \
 JOIN manufacturing_order_events event ON event.order_id=production.id \
 AND event.version=posting.source_order_version \
 AND event.actor_id=posting.created_by \
 AND event.id='mfg-event-'||substring(posting.id FROM length('mfg-posting-')+1)\n \
 JOIN command_receipts receipt \
 ON receipt.command_id=substring(posting.id FROM length('mfg-posting-')+1) \
 AND receipt.record_id=production.id AND receipt.actor_id=event.actor_id \
 AND receipt.authority_json::jsonb->>'companyId'=production.company_id \
 AND receipt.operation='manufacturing.order.'||event.action\n \
 JOIN manufacturing_accounting_profiles profile ON profile.id=posting.profile_id \
 AND profile.company_id=posting.company_id AND profile.version>=posting.profile_version\n \
 JOIN finance_journals journal ON journal.id=posting.journal_id \
 AND journal.company_id=posting.company_id AND journal.chart_id=profile.chart_id \
 AND journal.currency=posting.currency AND journal.currency=profile.currency \
 AND journal.source_type='manufacturing_'||posting.phase \
 AND journal.source_id=production.id AND journal.status='posted'\n \
 WHERE posting.amount_minor>0 AND event.action=CASE posting.phase \
 WHEN 'issue' THEN 'issue' WHEN 'report' THEN 'report' \
 WHEN 'output' THEN 'pass-qc' ELSE 'scrap' END\n \
 AND (event.details_json::jsonb->>'expectedVersion')::bigint=\
 posting.source_order_version-1\n \
 AND (SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)\
 =posting.amount_minor \
 AND (SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)\
 =posting.amount_minor\n \
 AND (SELECT sum(amount_minor) FROM manufacturing_cost_movements movement \
 WHERE movement.company_id=posting.company_id AND movement.order_id=production.id \
 AND movement.source_type='production_event' AND movement.source_id=event.id \
 AND movement.journal_id=journal.id)=posting.amount_minor";

/// Mirror of Finance `rootOwnerExistsSql(root, JOURNAL_SQL, 'owner_source')`.
pub fn journal_owner_exists_sql(root_sql: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM ({root_sql}) root JOIN ({JOURNAL_SQL}) owner_source \
         ON owner_source.id=root.id AND owner_source.company_id=root.company_id)"
    )
}

fn posting_owner_sql() -> String {
    format!(
        "SELECT EXISTS(SELECT 1 FROM ({}) actual \
         WHERE actual.posting_id=$2 AND actual.company_id=$1 AND actual.id=$3)",
        manufacturing_journal_select("posting.id posting_id,posting.company_id,posting.journal_id id")
    )
}

/// Executes the owner-existence predicate on the caller-owned connection.
pub async fn journal_owner_exists(
    connection: &mut PgConnection,
    root_sql: &str,
) -> Result<bool, Error> {
    let sql = journal_owner_exists_sql(root_sql);
    let exists: bool = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_one(&mut *connection)
        .await?;
    Ok(exists)
}

pub async fn journal_posting_owner_exists(
    connection: &mut PgConnection,
    company_id: &str,
    posting_id: &str,
    journal_id: &str,
) -> Result<bool, Error> {
    let sql = posting_owner_sql();
    let exists: bool = sqlx::query_scalar(AssertSqlSafe(sql))
        .bind(company_id)
        .bind(posting_id)
        .bind(journal_id)
        .fetch_one(&mut *connection)
        .await?;
    Ok(exists)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEBIT: &str =
        "(SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)";
    const CREDIT: &str =
        "(SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)";
    const COST: &str = "(SELECT sum(amount_minor) FROM manufacturing_cost_movements \
 movement WHERE movement.company_id=posting.company_id \
 AND movement.order_id=production.id AND movement.source_type='production_event' \
 AND movement.source_id=event.id AND movement.journal_id=journal.id)";

    #[test]
    fn sum_select_matches_retained_oracles() {
        assert_eq!(
            manufacturing_sum_select(
                "debit_minor",
                " FROM finance_journal_lines WHERE journal_id=journal.id"
            ),
            DEBIT
        );
        assert_eq!(
            manufacturing_sum_select(
                "credit_minor",
                " FROM finance_journal_lines WHERE journal_id=journal.id"
            ),
            CREDIT
        );
        assert_eq!(
            manufacturing_sum_select(
                "amount_minor",
                " FROM manufacturing_cost_movements movement \
                 WHERE movement.company_id=posting.company_id \
                 AND movement.order_id=production.id \
                 AND movement.source_type='production_event' \
                 AND movement.source_id=event.id AND movement.journal_id=journal.id",
            ),
            COST
        );
    }

    #[test]
    fn journal_sql_is_the_rendered_emitter_output() {
        assert_eq!(
            JOURNAL_SQL,
            manufacturing_journal_select("posting.company_id,posting.journal_id id")
        );
        for oracle in [DEBIT, CREDIT, COST] {
            assert!(JOURNAL_SQL.contains(oracle), "missing {oracle}");
        }
        assert!(
            JOURNAL_SQL.contains("JOIN finance_journals journal ON journal.id=posting.journal_id")
        );
        assert_eq!(JOURNAL_SQL.matches("(SELECT sum(").count(), 3);
        assert_eq!(JOURNAL_SQL.matches("SELECT").count(), 4);
    }

    #[test]
    fn owner_exists_sql_wraps_journal_as_owner_source() {
        let sql = journal_owner_exists_sql("SELECT id,company_id FROM finance_journals");
        assert!(sql.starts_with("EXISTS(SELECT 1 FROM (SELECT id,company_id FROM finance_journals) root JOIN (SELECT posting.company_id,posting.journal_id id FROM manufacturing_order_postings posting"));
        assert!(sql.ends_with(
            ") owner_source ON owner_source.id=root.id AND owner_source.company_id=root.company_id)"
        ));
    }

    #[test]
    fn posting_owner_sql_binds_company_posting_and_journal() {
        let sql = posting_owner_sql();
        assert!(sql.starts_with("SELECT EXISTS(SELECT 1 FROM (SELECT posting.id posting_id,posting.company_id,posting.journal_id id FROM manufacturing_order_postings posting"));
        assert!(sql.ends_with(
            ") actual WHERE actual.posting_id=$2 AND actual.company_id=$1 AND actual.id=$3)"
        ));
        for frozen in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE"] {
            assert!(!sql.to_uppercase().contains(frozen), "found {frozen}");
        }
    }

    #[test]
    fn statements_are_read_only() {
        let upper = JOURNAL_SQL.to_uppercase();
        for forbidden in [
            "INSERT",
            "DELETE",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
        ] {
            assert!(!upper.contains(forbidden), "found {forbidden}");
        }
    }
}
