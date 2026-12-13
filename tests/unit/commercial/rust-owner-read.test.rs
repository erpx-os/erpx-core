use erpx_commercial_server::public::owner_read::{
    CHANGE_SET_EXISTS, CHANGE_SET_RECEIPT, COMPANY_FENCE, COMPANY_GRANT_IDS, COMPANY_GRANTS,
    COMPANY_GRANTS_SHARE, GRANT_CURRENT, GRANT_HISTORY, GRANT_RECEIPT, HISTORY_MONTHS,
    HOLDING_GRANT_PAIRS, HOLDING_SWEEP, OWNER_READ_OPERATION, PRINCIPAL_COVERAGE, PRINCIPAL_EVENTS,
    SETTLEMENT_SOURCES, SNAPSHOT_HEADER_LOCK,
    SQL_PRINCIPAL_EVENTS, SQL_USAGE_METER, SQL_USAGE_SEAT, SQL_USAGE_SNAPSHOT, USAGE_METER,
    USAGE_SEAT, USAGE_SNAPSHOT, WRITER_FENCE, fragment, is_owner_read, statement,
};

#[test]
fn registry_returns_the_retired_owner_selects() {
    assert_eq!(OWNER_READ_OPERATION, "commercial.owner-read.v1");
    assert_eq!(statement(USAGE_SNAPSHOT), Some(SQL_USAGE_SNAPSHOT));
    assert_eq!(statement(USAGE_METER), Some(SQL_USAGE_METER));
    assert_eq!(statement(USAGE_SEAT), Some(SQL_USAGE_SEAT));
    assert_eq!(statement(PRINCIPAL_EVENTS), Some(SQL_PRINCIPAL_EVENTS));

    assert_eq!(
        SQL_USAGE_SNAPSHOT,
        r#"SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots"#
    );
    assert_eq!(
        SQL_USAGE_METER,
        r#"SELECT "holding_id","month","source_key","company_id","company_name","branch_id","branch_name","meter_kind","funding_source","pricing_status","quantity","input_tokens","output_tokens","average_daily_bytes","active_at_period_end","snapshot_id","request_status","gateway_status","provider","model","units_json","cost_status","verified_cost_satang","cost_evidence_key","cost_reconciled_at","active_from","active_until","byte_milliseconds" FROM billing_usage_meters"#
    );
    assert_eq!(
        SQL_USAGE_SEAT,
        r#"SELECT "holding_id","month","user_key","intervals_json","snapshot_id" FROM billing_seat_usage"#
    );
    assert_eq!(
        SQL_PRINCIPAL_EVENTS,
        "SELECT id,user_id,status,effective_at FROM billing_principal_status_events"
    );
}

#[test]
fn closed_kind_set_rejects_writes_and_unknown_kinds() {
    for kind in [USAGE_SNAPSHOT, USAGE_METER, USAGE_SEAT, PRINCIPAL_EVENTS] {
        assert!(is_owner_read(kind));
    }
    for kind in [
        "bogus",
        "usage.snapshot-ensure",
        "usage.snapshot-finish",
        "usage.meter-prune",
        "usage.seat-prune",
    ] {
        assert!(!is_owner_read(kind));
        assert_eq!(statement(kind), None);
    }
}

#[test]
fn owner_selects_keep_filters_and_locks_with_the_caller() {
    for kind in [USAGE_SNAPSHOT, USAGE_METER, USAGE_SEAT, PRINCIPAL_EVENTS] {
        let sql = statement(kind).expect("registered read kind");
        assert!(sql.trim_start().starts_with("SELECT"), "{kind}");
        assert!(!sql.contains("FOR UPDATE"), "{kind}: caller owns the lock");
        assert!(!sql.contains('$'), "{kind}: caller owns the binds");
        assert!(!sql.contains('?'), "{kind}: caller owns the binds");
    }
}

#[test]
fn retired_read_tail_and_lock_kinds_are_owner_planned() {
    for (kind, sql) in [
        (
            GRANT_HISTORY,
            "SELECT * FROM company_package_history_rights WHERE company_id=? ORDER BY package_id,package_version",
        ),
        (
            GRANT_CURRENT,
            "SELECT * FROM company_package_grants WHERE company_id=? AND package_id=?",
        ),
        (
            GRANT_RECEIPT,
            "SELECT request_hash,after_json FROM company_package_grant_events WHERE id=?",
        ),
        (
            CHANGE_SET_EXISTS,
            "SELECT 1 FROM company_package_change_sets WHERE id=?",
        ),
        (
            CHANGE_SET_RECEIPT,
            "SELECT request_hash,result_json FROM company_package_change_sets WHERE id=?",
        ),
        (
            COMPANY_GRANTS,
            "SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id",
        ),
        (
            COMPANY_GRANTS_SHARE,
            "SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id FOR SHARE",
        ),
        (
            PRINCIPAL_COVERAGE,
            "SELECT since_at FROM billing_principal_status_coverage WHERE singleton=TRUE",
        ),
        (
            SNAPSHOT_HEADER_LOCK,
            "SELECT refreshed_at FROM billing_usage_snapshots WHERE holding_id=? AND month=? FOR UPDATE",
        ),
        (
            HISTORY_MONTHS,
            "SELECT month FROM billing_usage_snapshots WHERE holding_id=?",
        ),
        (
            WRITER_FENCE,
            "LOCK TABLE company_package_grants IN ROW EXCLUSIVE MODE",
        ),
        (
            SETTLEMENT_SOURCES,
            "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE",
        ),
        (
            COMPANY_FENCE,
            "SELECT pg_advisory_xact_lock(hashtextextended(?,0))",
        ),
        (
            HOLDING_SWEEP,
            "SELECT pg_advisory_xact_lock(hashtextextended('commercial.package:company:'||company_id,0)) FROM (SELECT DISTINCT company_id FROM company_package_grants ORDER BY company_id) companies",
        ),
        (
            COMPANY_GRANT_IDS,
            "SELECT package_id FROM company_package_grants WHERE company_id=? ORDER BY package_id FOR SHARE",
        ),
        (
            HOLDING_GRANT_PAIRS,
            "SELECT company_id,package_id FROM company_package_grants ORDER BY company_id,package_id FOR SHARE",
        ),
    ] {
        assert_eq!(statement(kind), Some(sql), "{kind}");
        assert!(is_owner_read(kind), "{kind}");
    }
}

#[test]
fn dynamic_shells_keep_only_versioned_placeholders() {
    for (name, marker) in [
        ("purchase.assertion", "${predicate}"),
        ("purchase.observation", "${predicate}"),
        ("projection.principal-events", "${ids}"),
    ] {
        let sql = fragment(name).expect("native fragment");
        assert_eq!(sql.matches(marker).count(), 1, "{name}");
    }
    assert_eq!(fragment("bogus"), None);
}
