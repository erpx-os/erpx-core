//! Pure domain registry for native Commercial owner reads.
//!
//! The owner-owned usage projections (snapshot/meter/seat) that Billing
//! consumes, the principal-status event base read that the usage projection
//! composes, the Company purchase-facts snapshot that purchase-command
//! decisions consume, and the two package-grant caller-unit lock statements are
//! planned here as exact static SELECTs. The native route returns the registered
//! SELECT for a closed read kind; the TypeScript caller runs it on its own
//! already-open unit and keeps its own filters and locks. No SQL crosses the
//! wire from a caller and no TS fallback exists.
//!
//! The package-grant statements are locks only in the caller's transaction: the
//! owner plans their bytes, but the caller acquires the advisory fence or the
//! revision-anchor row lock on its own unit. The owner never takes either lock.
use erpx_platform_shared_server::public::BusinessError;

pub const OWNER_READ_OPERATION: &str = "commercial.owner-read.v1";

pub const USAGE_SNAPSHOT: &str = "usage.snapshot";
pub const USAGE_METER: &str = "usage.meter";
pub const USAGE_SEAT: &str = "usage.seat";
pub const PRINCIPAL_EVENTS: &str = "principal.events";
/// Company purchase facts consumed by the purchase-command read family.
pub const PURCHASE_FACTS: &str = "purchase.facts";
/// Caller-unit advisory fence for one package key.
pub const PACKAGE_KEY: &str = "package-grants.package-key";
/// Caller-unit revision-anchor row lock before a locking grant read.
pub const REVISION_ANCHOR: &str = "package-grants.revision-anchor";

/// Package-grant reads retired from the TypeScript grant store.
pub const GRANT_HISTORY: &str = "package-grants.history-rights";
pub const GRANT_CURRENT: &str = "package-grants.current-grant";
pub const GRANT_RECEIPT: &str = "package-grants.grant-receipt";
pub const CHANGE_SET_EXISTS: &str = "package-grants.change-set-exists";
pub const CHANGE_SET_RECEIPT: &str = "package-grants.change-set-receipt";
pub const COMPANY_GRANTS: &str = "package-grants.company-grants";
pub const COMPANY_GRANTS_SHARE: &str = "package-grants.company-grants-for-share";
/// Projection reads retired from the usage repositories. The seat
/// snapshot/summary pair is no longer planned here: it carries no
/// caller-unit semantics and executes natively in lane 37 (read-execute).
pub const PRINCIPAL_COVERAGE: &str = "projection.principal-coverage";
pub const SNAPSHOT_HEADER_LOCK: &str = "projection.snapshot-header-lock";
pub const HISTORY_MONTHS: &str = "projection.history-months";

/// Fixed caller-unit lock plans. The bytes live in the owner JSON contract
/// below; the TypeScript callers read the same contract only where an existing
/// synchronous API must return a batchable statement.
pub const WRITER_FENCE: &str = "package-grants.writer-fence";
pub const SETTLEMENT_SOURCES: &str = "package-grants.settlement-sources";
pub const COMPANY_FENCE: &str = "purchase-boundary.company-fence";
pub const HOLDING_SWEEP: &str = "purchase-boundary.holding-sweep";
pub const COMPANY_GRANT_IDS: &str = "purchase-boundary.company-grant-ids";
pub const HOLDING_GRANT_PAIRS: &str = "purchase-boundary.holding-grant-pairs";

const NATIVE_PLANS_JSON: &str = include_str!("../adapters/commercial-native-plans.json");

#[derive(serde::Deserialize)]
struct LockPlans {
    #[serde(rename = "writerFence")]
    writer_fence: String,
    #[serde(rename = "settlementSources")]
    settlement_sources: String,
    #[serde(rename = "companyFence")]
    company_fence: String,
    #[serde(rename = "holdingSweep")]
    holding_sweep: String,
    #[serde(rename = "companyGrantIds")]
    company_grant_ids: String,
    #[serde(rename = "holdingGrantPairs")]
    holding_grant_pairs: String,
}

#[derive(serde::Deserialize)]
struct FragmentPlans {
    #[serde(rename = "purchaseAssertion")]
    purchase_assertion: String,
    #[serde(rename = "purchaseObservation")]
    purchase_observation: String,
    #[serde(rename = "principalEvents")]
    principal_events: String,
}

#[derive(serde::Deserialize)]
struct NativePlans {
    locks: LockPlans,
    fragments: FragmentPlans,
}

static NATIVE_PLANS: std::sync::OnceLock<NativePlans> = std::sync::OnceLock::new();

fn plans() -> &'static NativePlans {
    NATIVE_PLANS.get_or_init(|| {
        serde_json::from_str(NATIVE_PLANS_JSON)
            .expect("commercial native plans contract must be valid JSON")
    })
}

/// Exact retired `billing_usage_snapshots` projection literal.
pub const SQL_USAGE_SNAPSHOT: &str = r#"SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots"#;

/// Exact retired `billing_usage_meters` projection literal.
pub const SQL_USAGE_METER: &str = r#"SELECT "holding_id","month","source_key","company_id","company_name","branch_id","branch_name","meter_kind","funding_source","pricing_status","quantity","input_tokens","output_tokens","average_daily_bytes","active_at_period_end","snapshot_id","request_status","gateway_status","provider","model","units_json","cost_status","verified_cost_satang","cost_evidence_key","cost_reconciled_at","active_from","active_until","byte_milliseconds" FROM billing_usage_meters"#;

/// Exact retired `billing_seat_usage` projection literal.
pub const SQL_USAGE_SEAT: &str = r#"SELECT "holding_id","month","user_key","intervals_json","snapshot_id" FROM billing_seat_usage"#;

/// Exact retired `billing_principal_status_events` base projection. The caller
/// appends its own `effective_at` bound, variable-arity user filter and order.
pub const SQL_PRINCIPAL_EVENTS: &str =
    "SELECT id,user_id,status,effective_at FROM billing_principal_status_events";

/// Exact retired `readCompanyPurchaseFacts` snapshot SELECT. The owner plans
/// both ordered Company binds; the caller executes this on its own transaction
/// and maps the private grant/history rows without any local SQL.
pub const SQL_PURCHASE_FACTS: &str = concat!(
    "SELECT COALESCE((SELECT jsonb_agg(to_jsonb(g) ORDER BY package_id) FROM company_package_grants g WHERE company_id=?),'[]'::jsonb) grants, ",
    "COALESCE((SELECT jsonb_agg(to_jsonb(h) ORDER BY package_id,package_version) FROM company_package_history_rights h WHERE company_id=?),'[]'::jsonb) history"
);

/// Exact retired `packageGrantStore.unit.lock` advisory fence. The caller binds
/// `[commercial.package:<key>]` and acquires it on its own transaction.
pub const SQL_PACKAGE_KEY: &str = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))";

/// Exact retired `batchUnit.all` revision-anchor lock. The caller binds
/// `[companyId]` and reads the row on its own serializable unit so a concurrent
/// insert outside its snapshot is detected.
pub const SQL_REVISION_ANCHOR: &str =
    "SELECT version FROM company_package_revisions WHERE company_id=? FOR UPDATE";

/// Closed owner read kind -> exact static SELECT. The caller owns every bind and
/// executes lock-bearing kinds on its own transaction; the owner never runs them.
pub fn statement(kind: &str) -> Option<&'static str> {
    match kind {
        USAGE_SNAPSHOT => Some(SQL_USAGE_SNAPSHOT),
        USAGE_METER => Some(SQL_USAGE_METER),
        USAGE_SEAT => Some(SQL_USAGE_SEAT),
        PRINCIPAL_EVENTS => Some(SQL_PRINCIPAL_EVENTS),
        PURCHASE_FACTS => Some(SQL_PURCHASE_FACTS),
        PACKAGE_KEY => Some(SQL_PACKAGE_KEY),
        REVISION_ANCHOR => Some(SQL_REVISION_ANCHOR),
        WRITER_FENCE => Some(plans().locks.writer_fence.as_str()),
        SETTLEMENT_SOURCES => Some(plans().locks.settlement_sources.as_str()),
        COMPANY_FENCE => Some(plans().locks.company_fence.as_str()),
        HOLDING_SWEEP => Some(plans().locks.holding_sweep.as_str()),
        COMPANY_GRANT_IDS => Some(plans().locks.company_grant_ids.as_str()),
        HOLDING_GRANT_PAIRS => Some(plans().locks.holding_grant_pairs.as_str()),
        _ => crate::public::native_read::plan(kind).map(|plan| plan.sql),
    }
}

/// A native dynamic shell with a `${predicate}` or `${ids}` placeholder. It is
/// not executable on its own; the owner caller substitutes only the value the
/// versioned capability/projection builder owns.
pub fn fragment(name: &str) -> Option<&'static str> {
    match name {
        "purchase.assertion" => Some(plans().fragments.purchase_assertion.as_str()),
        "purchase.observation" => Some(plans().fragments.purchase_observation.as_str()),
        "projection.principal-events" => Some(plans().fragments.principal_events.as_str()),
        _ => None,
    }
}

pub fn is_owner_read(kind: &str) -> bool {
    statement(kind).is_some()
}

/// Dynamic kind for the caller-unit principal-events read: values are
/// `[end_ms, user_id, ...]`; the planner expands only the `${ids}` shell
/// placeholder into positional binds, never caller SQL.
pub const PROJECTION_PRINCIPAL_EVENTS_EVAL: &str = "projection.principal-events-eval";

/// Plan one dynamic owner read. Declines every kind it does not own so the
/// mounted backend can fall through to the static registry unchanged.
pub fn plan_dynamic(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    if kind != PROJECTION_PRINCIPAL_EVENTS_EVAL {
        return None;
    }
    if !(2..=64).contains(&values.len()) {
        return None;
    }
    let end = values[0].as_i64()?;
    if !(0..=9007199254740991).contains(&end) {
        return None;
    }
    for id in &values[1..] {
        let id = id.as_str()?;
        if id.is_empty() || id.len() > 200 {
            return None;
        }
    }
    let shell = fragment("projection.principal-events")?;
    if shell.matches("${ids}").count() != 1 {
        return None;
    }
    let placeholders = vec!["?"; values.len() - 1].join(",");
    let sql = shell.replace("${ids}", &placeholders);
    let binds: Vec<serde_json::Value> = values.to_vec();
    if sql.matches('?').count() != binds.len() {
        return None;
    }
    Some((sql, binds))
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCIAL_OWNER_READ_INVALID",
        "Review the Commercial owner read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "COMMERCIAL_OWNER_READ_UNAVAILABLE",
        "The native Commercial service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_registry_of_owner_reads() {
        assert_eq!(
            statement(USAGE_SNAPSHOT),
            Some(
                r#"SELECT "holding_id","month","snapshot_id","refreshed_at","source_count","ai_coverage","storage_coverage","unreconciled_originals","seat_coverage","seat_source_count","active_seat_count","active_seat_observed_at" FROM billing_usage_snapshots"#
            )
        );
        assert_eq!(
            statement(USAGE_METER),
            Some(
                r#"SELECT "holding_id","month","source_key","company_id","company_name","branch_id","branch_name","meter_kind","funding_source","pricing_status","quantity","input_tokens","output_tokens","average_daily_bytes","active_at_period_end","snapshot_id","request_status","gateway_status","provider","model","units_json","cost_status","verified_cost_satang","cost_evidence_key","cost_reconciled_at","active_from","active_until","byte_milliseconds" FROM billing_usage_meters"#
            )
        );
        assert_eq!(
            statement(USAGE_SEAT),
            Some(
                r#"SELECT "holding_id","month","user_key","intervals_json","snapshot_id" FROM billing_seat_usage"#
            )
        );
        assert_eq!(
            statement(PRINCIPAL_EVENTS),
            Some("SELECT id,user_id,status,effective_at FROM billing_principal_status_events")
        );
        assert_eq!(
            statement(PURCHASE_FACTS),
            Some(concat!(
                "SELECT COALESCE((SELECT jsonb_agg(to_jsonb(g) ORDER BY package_id) FROM company_package_grants g WHERE company_id=?),'[]'::jsonb) grants, ",
                "COALESCE((SELECT jsonb_agg(to_jsonb(h) ORDER BY package_id,package_version) FROM company_package_history_rights h WHERE company_id=?),'[]'::jsonb) history"
            ))
        );
        assert_eq!(statement("bogus"), None);
        assert!(is_owner_read(USAGE_METER));
        assert!(is_owner_read(PRINCIPAL_EVENTS));
        assert!(is_owner_read(PURCHASE_FACTS));
        assert!(is_owner_read(PACKAGE_KEY));
        assert!(is_owner_read(REVISION_ANCHOR));
        assert!(!is_owner_read("usage.meter-prune"));
    }

    #[test]
    fn retired_read_tail_kinds_are_owner_planned() {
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
        ] {
            assert_eq!(statement(kind), Some(sql), "{kind}");
            assert!(is_owner_read(kind), "{kind}");
        }
    }

    #[test]
    fn caller_unit_lock_plans_come_from_the_native_contract() {
        for (kind, sql) in [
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
    fn dynamic_shells_keep_only_the_versioned_placeholders() {
        for (name, marker) in [
            ("purchase.assertion", "${predicate}"),
            ("purchase.observation", "${predicate}"),
            ("projection.principal-events", "${ids}"),
        ] {
            let sql = fragment(name).expect("native fragment");
            assert!(sql.contains(marker), "{name}");
            assert_eq!(sql.matches(marker).count(), 1, "{name}");
        }
        assert_eq!(fragment("bogus"), None);
    }

    #[test]
    fn principal_events_eval_expands_only_the_ids_placeholder() {
        let one = plan_dynamic(
            PROJECTION_PRINCIPAL_EVENTS_EVAL,
            &[serde_json::json!(1700000000000i64), serde_json::json!("user-1")],
        )
        .expect("one-id plan");
        assert_eq!(
            one.0,
            "SELECT id,user_id,status,effective_at FROM billing_principal_status_events WHERE effective_at<? AND user_id IN (?)\n    ORDER BY user_id,effective_at,id"
        );
        assert_eq!(one.1.len(), 2);
        let three = plan_dynamic(
            PROJECTION_PRINCIPAL_EVENTS_EVAL,
            &[
                serde_json::json!(1700000000000i64),
                serde_json::json!("user-1"),
                serde_json::json!("user-2"),
                serde_json::json!("user-3"),
            ],
        )
        .expect("three-id plan");
        assert!(three.0.contains("user_id IN (?,?,?)"), "{}", three.0);
        assert_eq!(three.0.matches('?').count(), three.1.len());
        assert_eq!(three.1[0], serde_json::json!(1700000000000i64));
        assert_eq!(three.1[3], serde_json::json!("user-3"));
    }

    #[test]
    fn principal_events_eval_declines_malformed_values() {
        let kind = PROJECTION_PRINCIPAL_EVENTS_EVAL;
        assert_eq!(plan_dynamic(kind, &[serde_json::json!(1)]), None);
        assert_eq!(plan_dynamic(kind, &[]), None);
        assert_eq!(
            plan_dynamic(
                kind,
                &vec![serde_json::json!(1); 65]
            ),
            None
        );
        assert_eq!(
            plan_dynamic(kind, &[serde_json::json!(-1), serde_json::json!("u")]),
            None
        );
        assert_eq!(
            plan_dynamic(kind, &[serde_json::json!(1.5), serde_json::json!("u")]),
            None
        );
        assert_eq!(
            plan_dynamic(kind, &[serde_json::json!(1), serde_json::json!("")]),
            None
        );
        assert_eq!(
            plan_dynamic(kind, &[serde_json::json!(1), serde_json::json!(7)]),
            None
        );
        assert_eq!(
            plan_dynamic("purchase.assertion-eval", &[serde_json::json!(1), serde_json::json!("u")]),
            None
        );
        assert_eq!(plan_dynamic("bogus", &[serde_json::json!(1), serde_json::json!("u")]), None);
    }

    #[test]
    fn package_grant_lock_statements_are_exact_and_caller_owned() {
        let key = statement(PACKAGE_KEY).expect("package-key plan");
        assert_eq!(key, "SELECT pg_advisory_xact_lock(hashtextextended(?,0))");
        assert_eq!(key.len(), 51);
        assert_eq!(key.matches('?').count(), 1);
        assert_eq!(key.matches("pg_advisory_xact_lock").count(), 1);
        assert!(!key.contains("FOR UPDATE"));
        assert!(!key.contains("FOR SHARE"));
        assert!(!key.contains('$'));

        let anchor = statement(REVISION_ANCHOR).expect("revision-anchor plan");
        assert_eq!(
            anchor,
            "SELECT version FROM company_package_revisions WHERE company_id=? FOR UPDATE"
        );
        assert_eq!(anchor.len(), 75);
        assert_eq!(anchor.matches('?').count(), 1);
        assert_eq!(anchor.matches("FOR UPDATE").count(), 1);
        assert!(!anchor.contains("FOR SHARE"));
        assert!(!anchor.contains('$'));
    }

    #[test]
    fn reads_are_select_only_and_call_unit_lock_free() {
        for kind in [USAGE_SNAPSHOT, USAGE_METER, USAGE_SEAT, PRINCIPAL_EVENTS] {
            let sql = statement(kind).expect("owner read kind");
            assert!(sql.trim_start().starts_with("SELECT"), "{kind}");
            assert!(!sql.contains("FOR UPDATE"), "{kind}: caller owns the lock");
            assert!(!sql.contains('$'), "{kind}: no caller binds in owner SQL");
            assert!(!sql.contains('?'), "{kind}: no caller binds in owner SQL");
        }
        // The purchase-facts data read is the sole bound statement: its two
        // Company binds stay in the caller's snapshot, never in request SQL.
        // The two package-grant lock plans are asserted separately above.
        let facts = statement(PURCHASE_FACTS).expect("owner read kind");
        assert!(facts.starts_with("SELECT "));
        assert_eq!(facts.matches('?').count(), 2);
        assert!(!facts.contains("FOR UPDATE"));
        assert!(!facts.contains("FOR SHARE"));
        assert!(!facts.contains('$'));
    }
}
