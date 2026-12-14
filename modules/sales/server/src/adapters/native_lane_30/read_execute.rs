//! Bounded Rust execution for the Sales notification read family, the
//! purchase-authority read family, the bounded customer-followup
//! presenter family (evidence `LIMIT 1`, profile followups `LIMIT 30`,
//! customer followup heads `DISTINCT ON (party_id)` over a directory
//! page), the executive followup-search family (`LIMIT ?`,
//! schema-capped), the followup-list family (cursor `LIMIT ?`
//! paged adapter-side at the 500-row transport cap), the
//! followup-history family (recipients/events cursors with
//! `LIMIT ?`, paged adapter-side at the 500-row transport cap) and the
//! followup-filter family (joined-id `ANY` bind chunked
//! adapter-side at 500 ids per execute), the pricing-resolver
//! family (active-list `LIMIT 1` reads; items filtered to the ordered
//! products by a joined-id `ANY` bind) and the price-list family
//! (cursor `LIMIT ?` paged adapter-side at 500 over this pool on
//! every handle) and the calendar followup family
//! (cursor `LIMIT ?` paged adapter-side at 500 honoring the packet total).
//!
//! The allow-listed kinds resolve to the exact owner statements in
//! `native_sales_read_sql`; this module executes them on the Holding pool
//! and returns typed JSON rows. No SQL, kind or projection is accepted from
//! the wire beyond the allow-list: an unlisted kind, a bind-count mismatch
//! or a non-scalar bind fails closed. Callers of these families open their own
//! autocommit handle today and run no write on that unit before the read, so
//! pool execution observes the same committed state; caller-unit reads
//! (composed fragments, guards and settlement facts) stay on
//! `command-plan` elsewhere.

use crate::adapters::native_sales_read_sql::{NativeSalesReadStatement, read_statement};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Arguments, Column, Row, TypeInfo};
use std::future::Future;
use std::pin::Pin;

pub type SalesReadExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<serde_json::Value>, BusinessError>> + Send + 'a>>;

/// Executes one allow-listed owner read and returns its rows as JSON values.
pub trait SalesReadExecute: Send + Sync {
    fn execute<'a>(
        &'a self,
        kind: &'a str,
        values: Vec<serde_json::Value>,
    ) -> SalesReadExecuteFuture<'a>;
}

/// The bounded notification family, purchase-authority family,
/// customer-followup presenter family (evidence and profile followups,
/// both hard-bounded by their statements; followup heads bounded by
/// `DISTINCT ON (o.party_id)` over the finance directory page of at
/// most 30 party ids, so at most 30 rows can return), executive
/// followup-search family (every statement ends `LIMIT ?`; the only
/// caller binds `input.limit + 1` where the executive input schema
/// caps `limit` at 50, so at most 51 rows can return), followup-list
/// family (every statement ends `ORDER BY c.due_date,c.id LIMIT ?`
/// with the executive (due_date,id) cursor predicate; the TS adapters
/// bind page size 500 and loop until a short page, so each execute
/// stays under the transport cap while the complete set is preserved)
/// and followup-filter family (the joined followup-id bind matches
/// `c.id = ANY(string_to_array(?::text,','))`, so one execute returns
/// at most one row per distinct id; the TS caller chunks ids into
/// batches of at most 500, so each execute stays under the transport
/// cap while the complete filtered set is preserved), followup-history
/// family (recipients ends `ORDER BY p.legal_name,c.owner_id LIMIT ?`
/// behind the `(p.legal_name,c.owner_id)>(?,?)` cursor predicate —
/// legal_name TEXT NOT NULL and owner_id the unique tiebreak, first
/// page '' sentinels; events ends `ORDER BY version DESC LIMIT ?`
/// behind the null-guard `version<?` cursor over
/// `UNIQUE(followup_id,version)` — the TS adapters bind page size 500
/// and loop until a short page, so each execute stays under the
/// transport cap while the complete recipient/history sets are
/// preserved) and
/// pricing-resolver family (both active-list statements end `LIMIT 1`;
/// the items statement filters by the ordered products' joined-id
/// `ANY` bind over `UNIQUE(price_list_id,product_id)`, so it returns at
/// most one row per distinct ordered product — at most the order-line
/// count, schema-capped at 20, and the TS caller fails closed above
/// 500 distinct ids) and price-list family (both statements end
/// `LIMIT ?` behind a cursor predicate — NULLS-LAST-safe arms over
/// the nullable `customer_id`, null-guard row-value over
/// `UNIQUE(price_list_id,ordinal)`; the TS facts adapter pages at
/// 500 over this pool on every handle alike) and
/// calendar followup family (every statement ends
/// `ORDER BY c.due_date,c.id LIMIT ?` behind the (due_date,id) cursor
/// predicate; the TS facts adapter binds page size 500 capped by the
/// remaining packet total (legal packet maximum cursor 10000 + limit 200
/// + 1) and loops until a short page or the total is met, so each execute
/// stays under the transport cap while the packet contract holds)
/// migrated from caller-unit plan transport to Rust row transport.
/// Every other registered kind stays plan-only here.
pub const READ_EXECUTE_KINDS: [&str; 46] = [
    "sales_rd_notification_settings",
    "sales_rd_notification_by_fulfillment",
    "sales_rd_notification_source_dev",
    "sales_rd_notification_source_prod",
    "sales_rd_notification_attempt",
    "sales_rd_notification_reconciliation_installed",
    "sales_rd_followup_source_followup",
    "sales_rd_followup_source_order",
    "sales_rd_followup_authority",
    "sales_rd_pricing_scope_read",
    "sales_rd_pricing_scope_sales",
    "sales_rd_pricing_list_active",
    "sales_rd_pricing_list_active_by_id",
    "sales_rd_pricing_items_by_list_products",
    "sales_rd_metric_authority",
    "sales_rd_followup_evidence_true",
    "sales_rd_followup_evidence_purchase_read",
    "sales_rd_followup_evidence_purchase_deny",
    "sales_rd_customer_followups_true",
    "sales_rd_customer_followups_purchase_read",
    "sales_rd_customer_followups_purchase_deny",
    "sales_rd_customer_followup_heads_true",
    "sales_rd_customer_followup_heads_purchase_read",
    "sales_rd_customer_followup_heads_purchase_deny",
    "sales_rd_calendar_followups_true",
    "sales_rd_calendar_followups_purchase_read",
    "sales_rd_calendar_followups_purchase_deny",
    "sales_rd_followup_list_true",
    "sales_rd_followup_list_purchase_read",
    "sales_rd_followup_list_purchase_deny",
    "sales_rd_followup_filter_purchase_read_sales",
    "sales_rd_followup_filter_purchase_read_nosales",
    "sales_rd_followup_filter_purchase_deny_sales",
    "sales_rd_followup_filter_purchase_deny_nosales",
    "sales_rd_price_list_active",
    "sales_rd_price_list_items_active",
    "sales_rd_executive_search_projection",
    "sales_rd_executive_search_projection_cursor",
    "sales_rd_executive_search_projection_query",
    "sales_rd_executive_search_projection_query_cursor",
    "sales_rd_executive_search_source",
    "sales_rd_executive_search_source_cursor",
    "sales_rd_executive_search_source_query",
    "sales_rd_executive_search_source_query_cursor",
    "sales_rd_followup_recipients",
    "sales_rd_followup_events",
];

pub fn is_read_execute_kind(kind: &str) -> bool {
    READ_EXECUTE_KINDS.contains(&kind)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SALES_NATIVE_READ_UNAVAILABLE",
        "The native Sales read is unavailable.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "SALES_READ_REQUEST_INVALID",
        "Use one allow-listed native Sales read.",
    )
}

fn statement_for(
    kind: &str,
    bind_count: usize,
) -> Result<&'static NativeSalesReadStatement, BusinessError> {
    if !is_read_execute_kind(kind) {
        return Err(request_invalid());
    }
    let statement = read_statement(kind).ok_or_else(request_invalid)?;
    if statement.bind_count != bind_count {
        return Err(request_invalid());
    }
    Ok(statement)
}

/// Rewrite the registry `?` placeholders to Postgres `$n` in order. The
/// allow-listed statements carry no literal `?`; the count check fails
/// closed on any registry drift.
fn positional(sql: &str, bind_count: usize) -> Result<String, BusinessError> {
    if sql.matches('?').count() != bind_count {
        return Err(request_invalid());
    }
    let mut out = String::with_capacity(sql.len() + bind_count * 2);
    let mut ordinal = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            ordinal += 1;
            out.push('$');
            out.push_str(&ordinal.to_string());
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn cell(
    row: &sqlx::postgres::PgRow,
    column: &sqlx::postgres::PgColumn,
) -> Result<serde_json::Value, BusinessError> {
    let name = column.name();
    let value = match column.type_info().name() {
        "BOOL" => row
            .try_get::<Option<bool>, _>(name)
            .map_err(|_| unavailable())?
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null),
        "INT2" => row
            .try_get::<Option<i16>, _>(name)
            .map_err(|_| unavailable())?
            .map(|v| serde_json::Value::from(i64::from(v)))
            .unwrap_or(serde_json::Value::Null),
        "INT4" => row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|v| serde_json::Value::from(i64::from(v)))
            .unwrap_or(serde_json::Value::Null),
        "INT8" => row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| unavailable())?
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null),
        "FLOAT4" | "FLOAT8" => {
            let raw = row
                .try_get::<Option<f64>, _>(name)
                .map_err(|_| unavailable())?;
            raw.and_then(serde_json::Number::from_f64)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null)
        }
        "JSON" | "JSONB" => row
            .try_get::<Option<serde_json::Value>, _>(name)
            .map_err(|_| unavailable())?
            .unwrap_or(serde_json::Value::Null),
        _ => row
            .try_get::<Option<String>, _>(name)
            .map_err(|_| unavailable())?
            .map(serde_json::Value::String)
            .unwrap_or(serde_json::Value::Null),
    };
    Ok(value)
}

const MAX_ROWS: usize = 500;

/// Pg-backed executor over one registered Holding pool. A single read-only
/// unit runs the one allow-listed statement; persistence failures fail
/// closed as unavailable and never fall back to caller-unit execution.
pub struct PgSalesReadExecute {
    pool: DatabasePool,
}

impl PgSalesReadExecute {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SalesReadExecute for PgSalesReadExecute {
    fn execute<'a>(
        &'a self,
        kind: &'a str,
        values: Vec<serde_json::Value>,
    ) -> SalesReadExecuteFuture<'a> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            let statement = statement_for(kind, values.len())?;
            let sql = positional(statement.sql, values.len())?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let sql = sql.clone();
                let values = values.clone();
                Box::pin(async move {
                    let mut arguments = sqlx::postgres::PgArguments::default();
                    for value in &values {
                        match value {
                            serde_json::Value::Null => arguments
                                .add(Option::<String>::None)
                                .map_err(|_| unavailable())?,
                            serde_json::Value::Bool(flag) => {
                                arguments.add(*flag).map_err(|_| unavailable())?
                            }
                            serde_json::Value::Number(number) => {
                                if let Some(int) = number.as_i64() {
                                    arguments.add(int).map_err(|_| unavailable())?;
                                } else {
                                    arguments
                                        .add(number.as_f64().ok_or_else(unavailable)?)
                                        .map_err(|_| unavailable())?;
                                }
                            }
                            serde_json::Value::String(text) => {
                                arguments.add(text.clone()).map_err(|_| unavailable())?
                            }
                            _ => return Err(request_invalid().into()),
                        }
                    }
                    let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if rows.len() > MAX_ROWS {
                        return Err(unavailable().into());
                    }
                    let mut decoded = Vec::with_capacity(rows.len());
                    for row in &rows {
                        let mut object = serde_json::Map::with_capacity(row.columns().len());
                        for column in row.columns() {
                            object.insert(
                                column.name().to_owned(),
                                cell(row, column)?,
                            );
                        }
                        decoded.push(serde_json::Value::Object(object));
                    }
                    Ok(decoded)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_listed_kinds_resolve_to_single_read_statements() {
        for kind in READ_EXECUTE_KINDS {
            let statement = read_statement(kind).expect("allow-listed kind is registered");
            let upper = statement.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"), "{kind}");
            // Token match, not substring: owner projections legitimately
            // carry column names such as UPDATED_AT, which must not read
            // as an UPDATE statement.
            for word in ["INSERT", "UPDATE", "DELETE"] {
                assert!(
                    !upper
                        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .any(|token| token == word),
                    "{kind} contains {word}"
                );
            }
            assert!(!upper.contains("LOCK TABLE"), "{kind} contains LOCK TABLE");
            assert_eq!(
                statement.sql.matches('?').count(),
                statement.bind_count,
                "{kind} placeholder count"
            );
            assert!(statement_for(kind, statement.bind_count).is_ok(), "{kind}");
            assert!(statement_for(kind, statement.bind_count + 1).is_err(), "{kind}");
        }
    }

    #[test]
    fn presenter_family_kinds_are_hard_bounded() {
        // Evidence reads return at most one row and profile followups at
        // most thirty, so both families sit safely under the 500-row
        // read-execute transport cap with no caller-side pagination change.
        for kind in [
            "sales_rd_followup_evidence_true",
            "sales_rd_followup_evidence_purchase_read",
            "sales_rd_followup_evidence_purchase_deny",
        ] {
            let statement = read_statement(kind).expect("presenter kind is registered");
            assert!(statement.sql.ends_with("LIMIT 1"), "{kind}");
            assert!(is_read_execute_kind(kind), "{kind}");
        }
        for kind in [
            "sales_rd_customer_followups_true",
            "sales_rd_customer_followups_purchase_read",
            "sales_rd_customer_followups_purchase_deny",
        ] {
            let statement = read_statement(kind).expect("presenter kind is registered");
            assert!(statement.sql.ends_with("LIMIT 30"), "{kind}");
            assert!(is_read_execute_kind(kind), "{kind}");
        }
        // The unbounded sibling presenter reads stay plan-only. The
        // executive search projection moved to read-execute in the
        // executive-search family test below (schema-capped LIMIT), the
        // followup heads moved in the heads family test below
        // (directory-page bound), the followup list moved in the list
        // family test below (adapter-paged cursor LIMIT), the
        // recipients/events history reads moved in the history family
        // test below (adapter-paged cursor LIMIT), and the calendar
        // followups moved in the calendar family test below
        // (adapter-paged cursor LIMIT honoring the packet total).
    }

    #[test]
    fn customer_followup_heads_kinds_are_bounded_by_directory_page() {
        // Every heads statement selects `DISTINCT ON (o.party_id)` over
        // the single joined party-id bind, so it returns at most one row
        // per requested party. The only caller passes the finance
        // directory page (PAGE_SIZE 30, truncated before return) or a
        // single profile id, and returns [] for an empty list before
        // any bind is built — at most 30 rows, safely under the
        // 500-row read-execute transport cap.
        for (kind, binds) in [
            ("sales_rd_customer_followup_heads_true", 6),
            ("sales_rd_customer_followup_heads_purchase_read", 13),
            ("sales_rd_customer_followup_heads_purchase_deny", 13),
        ] {
            let statement = read_statement(kind).expect("heads kind is registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(
                statement.sql.contains("SELECT DISTINCT ON (o.party_id)"),
                "{kind}"
            );
            assert!(
                statement
                    .sql
                    .ends_with("ORDER BY o.party_id,c.due_date,c.id"),
                "{kind}"
            );
            assert!(is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, binds).is_ok(), "{kind}");
            assert!(statement_for(kind, binds + 1).is_err(), "{kind}");
        }
        // Recipients and events moved in the history family test
        // below (adapter-paged cursor LIMIT): neither has a schema
        // row bound, so both stay safe only behind the cursor page.
    }

    #[test]
    fn executive_search_family_kinds_are_bounded_by_limit_bind() {
        // Every executive search statement ends in `LIMIT ?`; the sole TS
        // caller binds `input.limit + 1` and the executive input schema
        // caps limit at 50, so no call can return more than 51 rows —
        // safely under the 500-row read-execute transport cap with no
        // caller-side pagination change.
        for (kind, binds) in [
            ("sales_rd_executive_search_projection", 9),
            ("sales_rd_executive_search_projection_cursor", 12),
            ("sales_rd_executive_search_projection_query", 12),
            ("sales_rd_executive_search_projection_query_cursor", 15),
            ("sales_rd_executive_search_source", 13),
            ("sales_rd_executive_search_source_cursor", 16),
            ("sales_rd_executive_search_source_query", 16),
            ("sales_rd_executive_search_source_query_cursor", 19),
        ] {
            let statement = read_statement(kind).expect("executive kind is registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(
                statement.sql.ends_with("ORDER BY c.due_date,c.id LIMIT ?"),
                "{kind}"
            );
            assert!(is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, binds).is_ok(), "{kind}");
            assert!(statement_for(kind, binds + 1).is_err(), "{kind}");
        }
        // Siblings whose LIMIT bind is not schema-capped under the cap,
        // or whose caller runs on an open transaction unit, stay
        // plan-only. The pricing resolver moved to read-execute in the
        // pricing-resolver family test below; calendar moved in the
        // calendar family test below behind its adapter-paged cursor
        // LIMIT (packet cursor+limit+1 can reach 10201, so it stays safe
        // only behind the 500-row page cap there).
        for kind in [
            "sales_rd_package_settlement_sales",
            "sales_rd_package_settlement_ecommerce",
        ] {
            assert!(!is_read_execute_kind(kind), "{kind}");
        }
    }

    #[test]
    fn followup_list_family_kinds_are_bounded_by_limit_bind() {
        // Every followup-list statement ends in
        // `ORDER BY c.due_date,c.id LIMIT ?` behind the executive
        // (due_date,id) cursor predicate. The two TS adapters bind
        // page size 500 and loop on the last row's (due_date,id) until
        // a short page, so each execute returns at most 500 rows —
        // safely under the transport cap — while the complete-set
        // contracts (workspace rows, work items, today ids) hold.
        // First page binds '' sentinels: due_date is TEXT NOT NULL and
        // id is a non-empty primary key, so every row satisfies
        // `due_date>'' OR (due_date='' AND id>'')`.
        for (kind, binds) in [
            ("sales_rd_followup_list_true", 13),
            ("sales_rd_followup_list_purchase_read", 20),
            ("sales_rd_followup_list_purchase_deny", 20),
        ] {
            let statement = read_statement(kind).expect("list kind is registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(
                statement.sql.ends_with("ORDER BY c.due_date,c.id LIMIT ?"),
                "{kind}"
            );
            assert!(
                statement
                    .sql
                    .contains("(c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY"),
                "{kind}"
            );
            assert!(is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, binds).is_ok(), "{kind}");
            assert!(statement_for(kind, binds + 1).is_err(), "{kind}");
        }
    }

    #[test]
    fn calendar_followups_family_kinds_are_bounded_by_limit_bind() {
        // Every calendar followup statement ends in
        // `ORDER BY c.due_date,c.id LIMIT ?` behind the same
        // (due_date,id) cursor predicate as the followup-list family.
        // The packet total reaching this read is cursor+limit+1
        // (schema maxima 10000+200+1), so the statement has no schema
        // row bound: the TS facts adapter binds page size 500 capped
        // by the remaining packet total and loops on the last row's
        // (due_date,id) until a short page or the total is met, so
        // each execute returns at most 500 rows — safely under the
        // transport cap — while the packet contract (order, total,
        // short-page end) holds. First page binds '' sentinels:
        // due_date is TEXT NOT NULL and id is the primary key, so
        // every row satisfies
        // `due_date>'' OR (due_date='' AND id>'')`.
        for (kind, binds) in [
            ("sales_rd_calendar_followups_true", 19),
            ("sales_rd_calendar_followups_purchase_read", 26),
            ("sales_rd_calendar_followups_purchase_deny", 26),
        ] {
            let statement = read_statement(kind).expect("calendar kind is registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(
                statement.sql.ends_with("ORDER BY c.due_date,c.id LIMIT ?"),
                "{kind}"
            );
            assert!(
                statement
                    .sql
                    .contains("(c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY"),
                "{kind}"
            );
            assert!(is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, binds).is_ok(), "{kind}");
            assert!(statement_for(kind, binds + 1).is_err(), "{kind}");
        }
    }

    #[test]
    fn followup_filter_family_kinds_are_bounded_by_chunked_bind() {
        // Every followup-filter statement selects by the single
        // joined followup-id bind (`c.id = ANY(string_to_array(...))`),
        // so one execute returns at most one row per distinct id in
        // that bind. The sole TS caller chunks the deduped ids into
        // batches of at most 500 and merges the rows by id, so each
        // execute returns at most 500 rows — safely under the
        // transport cap — while ids outside the purchase scope stay
        // absent exactly as the uncapped read left them out.
        for (kind, binds) in [
            ("sales_rd_followup_filter_purchase_read_sales", 13),
            ("sales_rd_followup_filter_purchase_read_nosales", 13),
            ("sales_rd_followup_filter_purchase_deny_sales", 13),
            ("sales_rd_followup_filter_purchase_deny_nosales", 13),
        ] {
            let statement = read_statement(kind).expect("filter kind is registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(
                statement
                    .sql
                    .contains("c.id = ANY(string_to_array(?::text,','))"),
                "{kind}"
            );
            assert!(is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, binds).is_ok(), "{kind}");
            assert!(statement_for(kind, binds + 1).is_err(), "{kind}");
        }
    }

    #[test]
    fn pricing_resolver_family_kinds_are_hard_bounded() {
        // Both active-list statements end `LIMIT 1`, so each returns at
        // most one row. The items statement filters by the ordered
        // products' joined-id bind over
        // `UNIQUE(price_list_id,product_id)`, so it returns at most one
        // row per distinct ordered product (order lines are
        // schema-capped at 20; the TS caller fails closed above 500
        // distinct ids) — safely under the transport cap with no
        // pagination. The unfiltered items kind retired from READS in
        // family 12 (see the `only_owner_read_kinds_are_registered`
        // oracle in `native_sales_read_sql`).
        for (kind, binds) in [
            ("sales_rd_pricing_list_active", 6),
            ("sales_rd_pricing_list_active_by_id", 6),
        ] {
            let statement = read_statement(kind).expect("pricing kind is registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(statement.sql.ends_with("LIMIT 1"), "{kind}");
            assert!(is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, binds).is_ok(), "{kind}");
            assert!(statement_for(kind, binds + 1).is_err(), "{kind}");
        }
        let kind = "sales_rd_pricing_items_by_list_products";
        let statement = read_statement(kind).expect("pricing kind is registered");
        assert_eq!(statement.bind_count, 2, "{kind}");
        assert!(
            statement
                .sql
                .contains("product_id=ANY(string_to_array(?::text,','))"),
            "{kind}"
        );
        assert!(statement.sql.ends_with("ORDER BY ordinal,id"), "{kind}");
        assert!(is_read_execute_kind(kind), "{kind}");
        assert!(statement_for(kind, 2).is_ok(), "{kind}");
        assert!(statement_for(kind, 3).is_err(), "{kind}");
        assert!(!is_read_execute_kind("sales_rd_pricing_items_by_list"));
        assert!(read_statement("sales_rd_pricing_items_by_list").is_none(), "{kind}");
    }

    #[test]
    fn followup_source_scope_fragments_and_guard_stay_plan_only_by_exemption() {
        // Family-12 classification (retire.sales.next-read-family-12):
        // the six followup source-scope clauses are fragments, not
        // statements — bind_count 0 with 7 caller-bound placeholders
        // spliced into the records/staff/inbox surfaces — so they can
        // never execute standalone here. The guard is a
        // composition-internal existence check whose sole production
        // caller is `followup_point_gate` in platform/composition.
        // All seven stay registered plan-only on command-plan; adding
        // any of them to READ_EXECUTE_KINDS would offer a fragment or
        // a caller-unit guard to pool execution.
        for kind in [
            "sales_rd_followup_source_scope_records_read",
            "sales_rd_followup_source_scope_records_deny",
            "sales_rd_followup_source_scope_staff_read",
            "sales_rd_followup_source_scope_staff_deny",
            "sales_rd_followup_source_scope_inbox_read",
            "sales_rd_followup_source_scope_inbox_deny",
        ] {
            let statement = read_statement(kind).expect("fragment kind is registered");
            assert_eq!(statement.bind_count, 0, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), 7, "{kind}");
            assert!(!is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, 0).is_err(), "{kind}");
            assert!(statement_for(kind, 1).is_err(), "{kind}");
            assert!(statement_for(kind, 7).is_err(), "{kind}");
        }
        let guard = read_statement("sales_rd_followup_guard").expect("guard kind is registered");
        assert_eq!(guard.bind_count, 1);
        assert_eq!(guard.sql.matches('?').count(), 1);
        assert_eq!(guard.sql.len(), 43);
        assert!(!is_read_execute_kind("sales_rd_followup_guard"));
        assert!(statement_for("sales_rd_followup_guard", 0).is_err());
        assert!(statement_for("sales_rd_followup_guard", 1).is_err());
        assert!(statement_for("sales_rd_followup_guard", 2).is_err());
    }

    #[test]
    fn package_settlement_kinds_stay_plan_only_by_exemption() {
        // S4 exemption (retire.sales.plan-package-settlement): both
        // settlement statements are unbounded company-wide UNION ALL
        // fact sets (no LIMIT, ORDER BY kind,id) whose sole caller
        // runs inside the locked settlement transaction and must see
        // own-writes under held source locks. Pool execution here
        // would lose both, and the 500-row cap above would truncate
        // facts feeding the revision hash. They stay on caller-unit
        // plan transport until an in-transaction native transport
        // exists (S3); a hard LIMIT is never acceptable.
        for kind in [
            "sales_rd_package_settlement_sales",
            "sales_rd_package_settlement_ecommerce",
        ] {
            let statement = read_statement(kind).expect("settlement kind is registered");
            assert_eq!(statement.bind_count, 1, "{kind}");
            assert!(statement.sql.ends_with("ORDER BY kind,id"), "{kind}");
            assert!(
                !statement.sql.to_ascii_uppercase().contains("LIMIT"),
                "{kind}"
            );
            assert!(!is_read_execute_kind(kind), "{kind}");
            assert!(statement_for(kind, 1).is_err(), "{kind}");
            assert!(statement_for(kind, 0).is_err(), "{kind}");
            assert!(statement_for(kind, 2).is_err(), "{kind}");
        }
    }

    #[test]
    fn price_list_family_kinds_are_bounded_by_limit_bind() {
        // Both price statements end in a cursor `LIMIT ?`; the TS
        // facts adapter binds page size 500 and loops on the last
        // row's cursor until a short page (over this pool on every
        // handle, the locked-editor transaction arm included), so
        // each execute returns at most 500 rows — safely
        // under the transport cap — while the complete-set contracts
        // hold. Lists: nullable `customer_id` sorts NULLS LAST, so
        // the arm predicate admits null-customer rows only behind
        // the non-null rows (`IS NOT DISTINCT FROM` tie-break plus
        // the IS NULL arm); order gains the `id` tiebreak. Items:
        // NOT NULL columns over `UNIQUE(price_list_id,ordinal)`, so
        // the null guard gives the first page and the row-value
        // compare advances; `ordinal` needs no numeric sentinel.
        let lists = read_statement("sales_rd_price_list_active").expect("list kind is registered");
        assert_eq!(lists.bind_count, 7);
        assert!(
            lists
                .sql
                .ends_with("ORDER BY customer_id NULLS LAST,name,id LIMIT ?")
        );
        assert!(
            lists.sql.contains(
                "(customer_id>? OR (customer_id IS NOT DISTINCT FROM ? AND (name,id)>(?,?)) OR (customer_id IS NULL AND ?::text IS NOT NULL)) ORDER BY"
            )
        );
        assert!(is_read_execute_kind("sales_rd_price_list_active"));
        assert!(statement_for("sales_rd_price_list_active", 7).is_ok());
        assert!(statement_for("sales_rd_price_list_active", 8).is_err());
        let items =
            read_statement("sales_rd_price_list_items_active").expect("items kind is registered");
        assert_eq!(items.bind_count, 5);
        assert!(
            items
                .sql
                .ends_with("ORDER BY i.price_list_id,i.ordinal LIMIT ?")
        );
        assert!(
            items
                .sql
                .contains("(?::text IS NULL OR (i.price_list_id,i.ordinal)>(?,?)) ORDER BY")
        );
        assert!(is_read_execute_kind("sales_rd_price_list_items_active"));
        assert!(statement_for("sales_rd_price_list_items_active", 5).is_ok());
        assert!(statement_for("sales_rd_price_list_items_active", 6).is_err());
    }

    #[test]
    fn followup_history_family_kinds_are_bounded_by_limit_bind() {
        // Neither statement has a schema row bound (events per
        // followup grow unboundedly through reassign; recipients span
        // every eligible user in the company), so both moved only
        // behind adapter-paged cursor LIMIT binds: the TS adapters
        // bind page size 500 and loop until a short page, so each
        // execute returns at most 500 rows — safely under the
        // transport cap — while the complete recipient/history sets
        // are preserved. Recipients: legal_name TEXT NOT NULL with
        // owner_id as the unique tiebreak, so the row-value cursor
        // is total and first page binds '' sentinels. Events:
        // UNIQUE(followup_id,version) makes version DESC total; the
        // separate null-guard bind keeps the numeric cursor
        // never-null on the first page.
        let recipients = read_statement("sales_rd_followup_recipients").expect("recipients kind is registered");
        assert_eq!(recipients.bind_count, 11);
        assert!(
            recipients
                .sql
                .ends_with("AND (p.legal_name,c.owner_id)>(?,?) ORDER BY p.legal_name,c.owner_id LIMIT ?")
        );
        assert!(is_read_execute_kind("sales_rd_followup_recipients"));
        assert!(statement_for("sales_rd_followup_recipients", 11).is_ok());
        assert!(statement_for("sales_rd_followup_recipients", 12).is_err());
        assert!(statement_for("sales_rd_followup_recipients", 8).is_err());
        let events = read_statement("sales_rd_followup_events").expect("events kind is registered");
        assert_eq!(events.bind_count, 4);
        assert!(
            events
                .sql
                .ends_with("ORDER BY version DESC LIMIT ?")
        );
        assert!(
            events
                .sql
                .contains("AND (?::text IS NULL OR version<?) ORDER BY")
        );
        assert!(is_read_execute_kind("sales_rd_followup_events"));
        assert!(statement_for("sales_rd_followup_events", 4).is_ok());
        assert!(statement_for("sales_rd_followup_events", 5).is_err());
        assert!(statement_for("sales_rd_followup_events", 1).is_err());
    }

    #[test]
    fn unlisted_registered_kind_is_rejected() {
        // Registered for caller-unit plan transport, but outside these
        // families: row execution must refuse it.
        assert!(read_statement("sales_rd_package_settlement_sales").is_some());
        assert!(statement_for("sales_rd_package_settlement_sales", 1).is_err());
        assert!(statement_for("sales_rd_notification_settings_extra", 1).is_err());
    }

    #[test]
    fn positional_rewrites_placeholders_in_order() {
        assert_eq!(
            positional("a=? AND b=? AND c=?", 3).unwrap(),
            "a=$1 AND b=$2 AND c=$3"
        );
        assert_eq!(positional("SELECT 1", 0).unwrap(), "SELECT 1");
        assert!(positional("a=?", 2).is_err());
        assert!(positional("a=? AND b=?", 1).is_err());
    }
}
