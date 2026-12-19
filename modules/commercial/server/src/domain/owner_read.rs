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

/// Dynamic kind planning the generic purchased-capability predicate fragment:
/// values are `[companyExpr, capability, purpose, nowExpr]`, where the two
/// expressions are code-owned identifiers validated below (never request SQL).
/// The planner owns catalogue rendering and returns the byte-exact fragment
/// with no binds, exactly as the retained TypeScript builder renders it;
/// a capability outside the catalogue plans `FALSE`, as the builder does.
pub const PURCHASE_CAPABILITY_PREDICATE_EVAL: &str = "purchase.capability-predicate-eval";

/// Plan one dynamic owner read. Declines every kind it does not own so the
/// mounted backend can fall through to the static registry unchanged.
pub fn plan_dynamic(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    if kind == PURCHASE_CAPABILITY_PREDICATE_EVAL {
        return plan_capability_predicate(values);
    }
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
        if id.is_empty() || id.chars().count() > 200 {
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

fn predicate_catalogue() -> &'static crate::domain::packages::CommercialCatalogue {
    static CATALOGUE: std::sync::OnceLock<crate::domain::packages::CommercialCatalogue> =
        std::sync::OnceLock::new();
    CATALOGUE.get_or_init(|| {
        crate::domain::packages::CommercialCatalogue::parse_json(include_str!(
            "../../resources/packages.v1.json"
        ))
        .expect("checked-in commercial catalogue contract must parse")
    })
}

/// The retained builder's identifier grammar:
/// `^[a-z_][a-z_0-9]*(\.[a-z_][a-z_0-9]*)?$`, bounded so a planned fragment
/// can never carry request SQL.
fn valid_sql_identifier(expr: &str) -> bool {
    fn segment(value: &str) -> bool {
        let mut chars = value.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    }
    !expr.is_empty()
        && expr.chars().count() <= 200
        && match expr.split_once('.') {
            Some((head, tail)) => !tail.contains('.') && segment(head) && segment(tail),
            None => segment(expr),
        }
}

fn sql_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Byte-exact Rust port of the retained TypeScript `packageSourceProbe`
/// (`adapters/commercial-read-tail-r10-sources.ts`). All five arguments are
/// code-owned fragments, never request input; the caller keeps its own
/// bind/prepare. Pure read-only subquery: no writes and no locks.
pub fn package_source_probe(
    source: &str,
    alias: &str,
    clause: &str,
    version_predicate: &str,
    tail: &str,
) -> String {
    format!("EXISTS(SELECT 1 FROM {source} {alias} WHERE {clause}{version_predicate}{tail})")
}

fn source_projection(source: &str, company: &str, predicate: &str) -> String {
    format!(
        "SELECT package_id,package_version FROM {source} WHERE company_id={company} AND {predicate}"
    )
}

/// Byte-exact port of the retained TypeScript `purchasedCapabilityPredicate`
/// over caller-supplied code-owned identifier expressions. Package ids and
/// versions render as literals exactly as the builder renders them, so the
/// fragment carries no binds.
fn render_capability_predicate(
    company: &str,
    capability: &str,
    purpose: &str,
    now: &str,
) -> String {
    use crate::domain::packages::PackageDefinition;
    let catalogue = predicate_catalogue();
    let definitions: &[PackageDefinition] = catalogue.definitions();
    let candidates: Vec<&PackageDefinition> = definitions
        .iter()
        .filter(|definition| {
            definition
                .visible_capabilities
                .iter()
                .chain(&definition.included_capabilities)
                .any(|value| value == capability)
        })
        .collect();
    if candidates.is_empty() {
        return "FALSE".to_owned();
    }
    let versions_of = |id: &str| -> String {
        definitions
            .iter()
            .filter(|definition| definition.id == id)
            .map(|definition| definition.version.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let render_candidate = |definition: &PackageDefinition| -> String {
        let mut out = String::from("(");
        if purpose == "history" {
            let sources = format!(
                "{}\n      UNION {}",
                source_projection(
                    "company_package_grants",
                    company,
                    &format!("starts_at<={now} AND state<>'inactive'"),
                ),
                source_projection(
                    "company_package_history_rights",
                    company,
                    &format!(
                        "retained_at<={now}\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''"
                    ),
                ),
            );
            out.push_str(&package_source_probe(
                &format!("({sources})"),
                "purchase",
                &format!(
                    "purchase.package_id={} AND purchase.package_version",
                    sql_literal(&definition.id)
                ),
                &format!("={}", definition.version),
                "",
            ));
            for dependency in &definition.dependencies {
                out.push_str(" AND ");
                out.push_str(&package_source_probe(
                    &format!("({sources})"),
                    "parent",
                    &format!(
                        "parent.package_id={} AND parent.package_version",
                        sql_literal(dependency)
                    ),
                    &format!(" IN ({})", versions_of(dependency)),
                    "",
                ));
            }
        } else {
            let available = |alias: &str| -> String {
                let mut text = format!("{alias}.starts_at<={now}");
                if purpose == "new-work" {
                    text.push_str(&format!(
                        " AND {alias}.state='active' AND ({alias}.ends_at IS NULL OR {alias}.ends_at>{now})"
                    ));
                } else {
                    text.push_str(&format!(" AND {alias}.state<>'inactive'"));
                }
                text
            };
            out.push_str(&package_source_probe(
                "company_package_grants",
                "purchase",
                &format!(
                    "purchase.company_id={company} AND purchase.package_id={} AND purchase.package_version",
                    sql_literal(&definition.id)
                ),
                &format!("={}", definition.version),
                &format!(" AND {}", available("purchase")),
            ));
            for dependency in &definition.dependencies {
                out.push_str(" AND ");
                out.push_str(&package_source_probe(
                    "company_package_grants",
                    "parent",
                    &format!(
                        "parent.company_id={company} AND parent.package_id={} AND parent.package_version",
                        sql_literal(dependency)
                    ),
                    &format!(" IN ({})", versions_of(dependency)),
                    &format!(" AND {}", available("parent")),
                ));
            }
        }
        out.push(')');
        out
    };
    format!(
        "({})",
        candidates
            .iter()
            .map(|definition| render_candidate(definition))
            .collect::<Vec<_>>()
            .join(" OR ")
    )
}

/// Plan `purchase.capability-predicate-eval`. Values are
/// `[companyExpr, capability, purpose, nowExpr]`; malformed identifiers,
/// unknown purposes and non-string values fail closed (`None`).
fn plan_capability_predicate(
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    if values.len() != 4 {
        return None;
    }
    let company = values[0].as_str()?;
    let capability = values[1].as_str()?;
    let purpose = values[2].as_str()?;
    let now = values[3].as_str()?;
    if !valid_sql_identifier(company) || !valid_sql_identifier(now) {
        return None;
    }
    if capability.is_empty() || capability.chars().count() > 200 {
        return None;
    }
    if !matches!(purpose, "history" | "new-work" | "settle-existing") {
        return None;
    }
    Some((
        render_capability_predicate(company, capability, purpose, now),
        Vec::new(),
    ))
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
            &[
                serde_json::json!(1700000000000i64),
                serde_json::json!("user-1"),
            ],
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
        assert_eq!(plan_dynamic(kind, &vec![serde_json::json!(1); 65]), None);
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
            plan_dynamic(
                "purchase.assertion-eval",
                &[serde_json::json!(1), serde_json::json!("u")]
            ),
            None
        );
        assert_eq!(
            plan_dynamic("bogus", &[serde_json::json!(1), serde_json::json!("u")]),
            None
        );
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
    fn capability_predicate_eval_matches_typescript_renders() {
        use sha2::{Digest, Sha256};
        // sha256 of the retained TypeScript purchasedCapabilityPredicate
        // output for each census combo (companyExpr, capability, purpose, nowExpr).
        let cases: [(&str, &str, &str, &str, &str); 7] = [
            (
                "scope.company_id",
                "support.tickets",
                "history",
                "scope.now",
                "a6369107d723466a94f4736e0865a0f9f2e21aa939d64db8688a723ed2cec2a6",
            ),
            (
                "scope.company_id",
                "support.tickets",
                "new-work",
                "scope.now",
                "169da8e75ceb2f8ce531d7808d8804ac0cb4c874a5381ecf2bb1cebf0892fe1a",
            ),
            (
                "purchase_scope.company_id",
                "support.tickets",
                "settle-existing",
                "purchase_scope.now",
                "eefeb017a4a67636b3498720072e74543edb0d6c92b20ea6bd99ae1bf148f2a4",
            ),
            (
                "t.company_id",
                "inventory.stock-core",
                "history",
                "inv_clock.now_ms",
                "4946cde4eaa0cb21152deb0aaca190117db95bc045083c171d6768df4199f44a",
            ),
            (
                "actual_disposal.company_id",
                "sales.orders",
                "new-work",
                "count_clock.now_ms",
                "43a6d03571b6f41201bd954e5eba829626b26b904e3dc2a013a015ceb8bcbc8c",
            ),
            (
                "s.company_id",
                "bogus.capability",
                "history",
                "s.now",
                "4e523a5ae5b4636c75901b79fafbd3912e41dc7987414e688b09d4b436ff22b3",
            ),
            (
                "company_id",
                "finance.accounting",
                "history",
                "finance_notice_clock.now_ms",
                "830272e8b3d611f703ab519017eb901c8683efce7aed2a3856328c25c269a13f",
            ),
        ];
        for (company, capability, purpose, now, sha) in cases {
            let values = vec![
                serde_json::json!(company),
                serde_json::json!(capability),
                serde_json::json!(purpose),
                serde_json::json!(now),
            ];
            let (sql, binds) = plan_dynamic(PURCHASE_CAPABILITY_PREDICATE_EVAL, &values)
                .unwrap_or_else(|| panic!("{capability} {purpose} plan"));
            assert!(
                binds.is_empty(),
                "{capability} {purpose}: fragment carries no binds"
            );
            assert!(!sql.contains(';'), "{capability} {purpose}");
            assert_eq!(
                hex::encode(Sha256::digest(sql.as_bytes())),
                sha,
                "{capability} {purpose}"
            );
        }
        // Unknown capability renders FALSE exactly as the TS builder does.
        let unknown = plan_dynamic(
            PURCHASE_CAPABILITY_PREDICATE_EVAL,
            &[
                serde_json::json!("s.company_id"),
                serde_json::json!("bogus.capability"),
                serde_json::json!("history"),
                serde_json::json!("s.now"),
            ],
        )
        .expect("unknown capability plan");
        assert_eq!(unknown, ("FALSE".to_owned(), Vec::new()));
    }

    #[test]
    fn capability_predicate_eval_declines_malformed_values() {
        let plan =
            |values: &[serde_json::Value]| plan_dynamic(PURCHASE_CAPABILITY_PREDICATE_EVAL, values);
        for bad_company in [
            "company_id;DROP TABLE support_tickets",
            "scope.company_id OR true",
            "Scope.company_id",
            "1scope.company_id",
            "a.b.c",
            "scope..company_id",
            "",
        ] {
            assert_eq!(
                plan(&[
                    serde_json::json!(bad_company),
                    serde_json::json!("support.tickets"),
                    serde_json::json!("history"),
                    serde_json::json!("scope.now"),
                ]),
                None,
                "company {bad_company:?}"
            );
        }
        for bad_now in ["now OR true", "scope.now; SELECT 1", "scope.*", ""] {
            assert_eq!(
                plan(&[
                    serde_json::json!("scope.company_id"),
                    serde_json::json!("support.tickets"),
                    serde_json::json!("history"),
                    serde_json::json!(bad_now),
                ]),
                None,
                "now {bad_now:?}"
            );
        }
        assert_eq!(
            plan(&[
                serde_json::json!("scope.company_id"),
                serde_json::json!("support.tickets"),
                serde_json::json!("bogus"),
                serde_json::json!("scope.now"),
            ]),
            None
        );
        assert_eq!(
            plan(&[
                serde_json::json!("scope.company_id"),
                serde_json::json!(""),
                serde_json::json!("history"),
                serde_json::json!("scope.now"),
            ]),
            None
        );
        assert_eq!(plan(&[serde_json::json!(1)]), None);
        assert_eq!(
            plan(&[
                serde_json::json!("scope.company_id"),
                serde_json::json!("support.tickets"),
                serde_json::json!("history"),
                serde_json::json!(7),
            ]),
            None
        );
        assert_eq!(plan_dynamic("purchase.capability-predicate", &[]), None);
    }

    #[test]
    fn package_source_probe_matches_typescript_renders() {
        // Generic render pinned by tests/unit/commercial/read-tail-r10-dedupe.test.ts.
        assert_eq!(
            package_source_probe(
                "company_package_grants",
                "purchase",
                "purchase.company_id=scope.company_id AND purchase.package_id='support.tickets' AND purchase.package_version",
                "=3",
                " AND scope.now>=0 AND state='active'",
            ),
            "EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=scope.company_id AND purchase.package_id='support.tickets' AND purchase.package_version=3 AND scope.now>=0 AND state='active')"
        );
        // History purchase + parent shapes (purchased-capability-sql.ts:21,23):
        // subquery source, version equality, IN-list, empty tail.
        let sources = "(SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=s.now AND state<>'inactive')";
        assert_eq!(
            package_source_probe(
                sources,
                "purchase",
                "purchase.package_id='support.tickets' AND purchase.package_version",
                "=3",
                "",
            ),
            "EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=s.now AND state<>'inactive') purchase WHERE purchase.package_id='support.tickets' AND purchase.package_version=3)"
        );
        assert_eq!(
            package_source_probe(
                sources,
                "parent",
                "parent.package_id='support.tickets' AND parent.package_version",
                " IN (1,3)",
                "",
            ),
            "EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=s.now AND state<>'inactive') parent WHERE parent.package_id='support.tickets' AND parent.package_version IN (1,3))"
        );
        // Current purchase + parent shapes (purchased-capability-sql.ts:29,31):
        // company predicate, version equality/IN-list, availability tail.
        assert_eq!(
            package_source_probe(
                "company_package_grants",
                "purchase",
                "purchase.company_id=s.company_id AND purchase.package_id='support.tickets' AND purchase.package_version",
                "=3",
                " AND purchase.starts_at<=s.now AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>s.now)",
            ),
            "EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=s.company_id AND purchase.package_id='support.tickets' AND purchase.package_version=3 AND purchase.starts_at<=s.now AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>s.now))"
        );
        assert_eq!(
            package_source_probe(
                "company_package_grants",
                "parent",
                "parent.company_id=s.company_id AND parent.package_id='support.tickets' AND parent.package_version",
                " IN (1,3)",
                " AND parent.starts_at<=s.now AND parent.state<>'inactive'",
            ),
            "EXISTS(SELECT 1 FROM company_package_grants parent WHERE parent.company_id=s.company_id AND parent.package_id='support.tickets' AND parent.package_version IN (1,3) AND parent.starts_at<=s.now AND parent.state<>'inactive')"
        );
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
