//! Converted pins from the TS read-tail r35/r27 dedupe suites for the
//! retained Manufacturing finance journal owner source: the three
//! `manufacturingSumSelect` balance subqueries and the sole exported
//! `journal` statement, byte-identical to the TS-rendered SQL.
use erpx_manufacturing_server::public::finance_record_sources::{
    JOURNAL_SQL, journal_owner_exists_sql, manufacturing_journal_select, manufacturing_sum_select,
};

const DEBIT: &str =
    "(SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)";
const CREDIT: &str =
    "(SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)";
const COST: &str = "(SELECT sum(amount_minor) FROM manufacturing_cost_movements movement WHERE movement.company_id=posting.company_id AND movement.order_id=production.id AND movement.source_type='production_event' AND movement.source_id=event.id AND movement.journal_id=journal.id)";

/// TS-rendered oracle: `manufacturingJournalSelect("posting.company_id,posting.journal_id id")`.
const EXPECTED_JOURNAL: &str = concat!(
    "SELECT posting.company_id,posting.journal_id id FROM manufacturing_order_postings posting\n",
    " JOIN manufacturing_orders production ON production.id=posting.order_id AND production.company_id=posting.company_id AND production.version>=posting.source_order_version\n",
    " JOIN planning_recommendations recommendation ON recommendation.id=production.recommendation_id\n",
    " JOIN planning_scenarios scenario ON scenario.id=recommendation.scenario_id AND scenario.company_id=production.company_id AND scenario.branch_id=production.branch_id AND scenario.warehouse_id=production.warehouse_id AND scenario.specification_id=production.specification_id AND scenario.specification_version=production.specification_version AND scenario.status='released'\n",
    " JOIN manufacturing_specifications specification ON specification.id=production.specification_id AND specification.company_id=production.company_id\n",
    " JOIN manufacturing_order_events event ON event.order_id=production.id AND event.version=posting.source_order_version AND event.actor_id=posting.created_by AND event.id='mfg-event-'||substring(posting.id FROM length('mfg-posting-')+1)\n",
    " JOIN command_receipts receipt ON receipt.command_id=substring(posting.id FROM length('mfg-posting-')+1) AND receipt.record_id=production.id AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=production.company_id AND receipt.operation='manufacturing.order.'||event.action\n",
    " JOIN manufacturing_accounting_profiles profile ON profile.id=posting.profile_id AND profile.company_id=posting.company_id AND profile.version>=posting.profile_version\n",
    " JOIN finance_journals journal ON journal.id=posting.journal_id AND journal.company_id=posting.company_id AND journal.chart_id=profile.chart_id AND journal.currency=posting.currency AND journal.currency=profile.currency AND journal.source_type='manufacturing_'||posting.phase AND journal.source_id=production.id AND journal.status='posted'\n",
    " WHERE posting.amount_minor>0 AND event.action=CASE posting.phase WHEN 'issue' THEN 'issue' WHEN 'report' THEN 'report' WHEN 'output' THEN 'pass-qc' ELSE 'scrap' END\n",
    " AND (event.details_json::jsonb->>'expectedVersion')::bigint=posting.source_order_version-1\n",
    " AND (SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=posting.amount_minor AND (SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=posting.amount_minor\n",
    " AND (SELECT sum(amount_minor) FROM manufacturing_cost_movements movement WHERE movement.company_id=posting.company_id AND movement.order_id=production.id AND movement.source_type='production_event' AND movement.source_id=event.id AND movement.journal_id=journal.id)=posting.amount_minor",
);

#[test]
fn sum_select_renders_all_three_balance_subqueries_byte_identically() {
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
            " FROM manufacturing_cost_movements movement WHERE movement.company_id=posting.company_id AND movement.order_id=production.id AND movement.source_type='production_event' AND movement.source_id=event.id AND movement.journal_id=journal.id",
        ),
        COST
    );
}

#[test]
fn journal_sql_matches_ts_rendered_oracle_byte_for_byte() {
    assert_eq!(JOURNAL_SQL, EXPECTED_JOURNAL);
    assert_eq!(
        manufacturing_journal_select("posting.company_id,posting.journal_id id"),
        EXPECTED_JOURNAL
    );
    for oracle in [DEBIT, CREDIT, COST] {
        assert!(JOURNAL_SQL.contains(oracle), "missing {oracle}");
    }
    assert!(JOURNAL_SQL.contains("JOIN finance_journals journal ON journal.id=posting.journal_id"));
    assert_eq!(JOURNAL_SQL.matches("(SELECT sum(").count(), 3);
}

#[test]
fn owner_exists_sql_matches_finance_root_owner_wrap() {
    let sql = journal_owner_exists_sql("SELECT id,company_id FROM finance_journals d");
    assert!(sql.starts_with("EXISTS(SELECT 1 FROM (SELECT id,company_id FROM finance_journals d) root JOIN (SELECT posting.company_id,posting.journal_id id FROM manufacturing_order_postings posting"));
    assert!(sql.ends_with(
        ") owner_source ON owner_source.id=root.id AND owner_source.company_id=root.company_id)"
    ));
    assert!(!sql.to_uppercase().contains("FOR UPDATE"));
}
