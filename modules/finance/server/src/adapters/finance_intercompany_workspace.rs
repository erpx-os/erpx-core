//! Native Finance intercompany workspace read for
//! `GET .../finance/intercompany` and `GET .../finance/group-entities`
//! (the TS catch-all serves both paths from the same arm).
//!
//! Owner successor of the TS chain in
//! `adapters/finance-intercompany.ts`: `intercompanyWorkspace` gates
//! the read with `withFinancePurchasedRead` on the `finance.advanced`
//! capability (history purpose, non-shared) and the application layer
//! additionally requires `finance.read` on a Holding-scoped assignment.
//! The workspace aggregates the registered plans
//! `finance_rd_intercompany_workspace` (or its `_enforced` variant when
//! package enforcement is enforced, exactly like the TS
//! `groupHistoryPredicate` selection),
//! `finance_rd_intercompany_workspace_entities` and
//! `finance_rd_intercompany_available_companies`
//! (`native_finance_read_sql.rs`) exactly like the TS `workspace` port
//! returned them, then derives `canWrite`/`canApprove`/`canPay` and
//! `statusCounts` like the TS application layer. Each plan executes
//! verbatim on the caller's serializable unit; only the `?`
//! placeholder is renumbered to Postgres `$1` form. The composition
//! backend witnesses the permission, Holding-scope, enforcement-mode
//! and `finance.advanced` purchase facts and supplies them through
//! [`IntercompanyReadFacts`]; this module rechecks them before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::{Connection, PgConnection};
use std::collections::BTreeMap;

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_INTERCOMPANY_WORKSPACE, FINANCE_RD_INTERCOMPANY_WORKSPACE_ENFORCED,
    RD_INTERCOMPANY_AVAILABLE_COMPANIES, RD_INTERCOMPANY_WORKSPACE_ENTITIES, read_statement,
};

type Error = PgTransactionError<BusinessError>;

/// Permission, purchase, Holding-scope and enforcement facts for the
/// intercompany workspace. `history_enforced` is the TS
/// `groupHistoryPredicate` witness: true only when the Finance package
/// enforcement mode is `enforced`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IntercompanyReadFacts {
    pub read: ReadFacts,
    pub holding_scoped: bool,
    pub history_enforced: bool,
    pub can_write: bool,
    pub can_approve: bool,
    pub can_pay: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_INTERCOMPANY_WORKSPACE_UNAVAILABLE",
        "The Finance intercompany workspace is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Snapshot lock for the tables the workspace plans scan. SHARE mode
/// matches the sibling owner reads (no writer ownership is taken); the
/// enforced history variant additionally scans the package grant
/// tables.
pub async fn lock_finance_intercompany_workspace_sources(
    c: &mut PgConnection,
    history_enforced: bool,
) -> Result<(), Error> {
    serializable(c).await?;
    let sql = if history_enforced {
        "LOCK TABLE finance_intercompany_transactions,finance_group_entities,organization_nodes,company_package_grants,company_package_history_rights IN SHARE MODE"
    } else {
        "LOCK TABLE finance_intercompany_transactions,finance_group_entities,organization_nodes IN SHARE MODE"
    };
    sqlx::query(sql).execute(c).await?;
    Ok(())
}

fn valid_holding(holding: &str) -> Result<(), Error> {
    if holding.is_empty() || holding.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

fn valid_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// TS gate order: `finance.read` (route), then the `finance.advanced`
/// purchased read (history purpose), then Holding scope
/// (`holdingActor` in the application layer). When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` in the TypeScript adapter.
pub fn finance_intercompany_workspace_authorized(
    facts: &IntercompanyReadFacts,
) -> Result<(), Error> {
    if !facts.read.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if !facts.read.enforcement_disabled && !facts.read.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    if !facts.holding_scoped {
        return Err(forbidden(
            "HOLDING_FINANCE_REQUIRED",
            "Intercompany finance requires a Holding-scoped Finance assignment.",
        ));
    }
    Ok(())
}

/// The TS `groupHistoryPredicate` plan selection: the enforced
/// history variant only in enforced package-enforcement mode.
fn transactions_plan(history_enforced: bool) -> &'static str {
    if history_enforced {
        FINANCE_RD_INTERCOMPANY_WORKSPACE_ENFORCED
    } else {
        FINANCE_RD_INTERCOMPANY_WORKSPACE
    }
}

/// TS `statusCounts` reduce: count transactions per `status` value; a
/// missing or non-text status lands on the `undefined` key, exactly
/// like the TypeScript object-key coercion.
fn status_counts(transactions: &[Value]) -> Value {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for row in transactions {
        let status = row
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("undefined");
        *counts.entry(status.to_owned()).or_default() += 1;
    }
    let mut object = Map::new();
    for (status, count) in counts {
        object.insert(status, Value::from(count));
    }
    Value::Object(object)
}

/// Renumber plan `?` placeholders to Postgres `$n`. The workspace plans
/// carry one bind and no `?` inside string literals (the enforced
/// variant's only `?` is its Holding bind), so a positional rewrite is
/// exact.
fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

/// Execute a plan whose binds are all text (or null).
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
}

/// Intercompany workspace: the Holding's transactions, active group
/// entities and available companies, with the actor's write/approve/pay
/// capabilities and per-status counts, exactly as the TS application
/// layer assembled them (object keys in the TS port order).
pub async fn read_finance_intercompany_workspace(
    c: &mut PgConnection,
    holding: &str,
    company: &str,
    facts: &IntercompanyReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_holding(holding)?;
    valid_company(company)?;
    finance_intercompany_workspace_authorized(facts)?;
    let transactions = json_rows(
        c,
        transactions_plan(facts.history_enforced),
        &[Some(holding)],
    )
    .await?;
    let entities = json_rows(c, RD_INTERCOMPANY_WORKSPACE_ENTITIES, &[Some(holding)]).await?;
    let available_companies =
        json_rows(c, RD_INTERCOMPANY_AVAILABLE_COMPANIES, &[Some(holding)]).await?;
    let counts = status_counts(&transactions);
    Ok(serde_json::json!({
        "companyId": company,
        "transactions": transactions,
        "entities": entities,
        "availableCompanies": available_companies,
        "canWrite": facts.can_write,
        "canApprove": facts.can_approve,
        "canPay": facts.can_pay,
        "statusCounts": counts,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    fn granted() -> IntercompanyReadFacts {
        IntercompanyReadFacts {
            read: ReadFacts {
                has_permission: true,
                purchased: true,
                enforcement_disabled: false,
            },
            holding_scoped: true,
            history_enforced: false,
            can_write: true,
            can_approve: false,
            can_pay: true,
        }
    }

    #[test]
    fn workspace_plans_resolve_with_one_holding_bind_each() {
        let cases: [(&str, &str); 3] = [
            (
                FINANCE_RD_INTERCOMPANY_WORKSPACE,
                "FROM finance_intercompany_transactions WHERE holding_id=? ORDER BY created_at DESC,id DESC LIMIT 200",
            ),
            (
                FINANCE_RD_INTERCOMPANY_WORKSPACE_ENFORCED,
                "FROM finance_intercompany_transactions WHERE",
            ),
            (
                RD_INTERCOMPANY_WORKSPACE_ENTITIES,
                "FROM finance_group_entities WHERE holding_id=? AND status='active' OR",
            ),
        ];
        for (kind, fragment) in cases {
            let plan = read_statement(kind).unwrap();
            assert_eq!(plan.bind_count, 1, "{kind}");
            assert!(plan.sql.contains(fragment), "{kind}: {}", plan.sql);
            assert_eq!(
                plan.sql.matches('?').count(),
                1,
                "{kind} renumbering must stay positional"
            );
        }
        let plan = read_statement(RD_INTERCOMPANY_AVAILABLE_COMPANIES).unwrap();
        assert_eq!(plan.bind_count, 1);
        assert!(
            plan.sql
                .contains("FROM organization_nodes n WHERE n.kind='company'")
        );
    }

    #[test]
    fn transactions_plan_follows_the_enforcement_mode_witness() {
        assert_eq!(transactions_plan(false), FINANCE_RD_INTERCOMPANY_WORKSPACE);
        assert_eq!(
            transactions_plan(true),
            FINANCE_RD_INTERCOMPANY_WORKSPACE_ENFORCED
        );
    }

    #[test]
    fn status_counts_mirror_the_ts_reduce() {
        let rows = vec![
            serde_json::json!({"status": "matched"}),
            serde_json::json!({"status": "unmatched"}),
            serde_json::json!({"status": "matched"}),
            serde_json::json!({"id": "row-without-status"}),
        ];
        assert_eq!(
            status_counts(&rows),
            serde_json::json!({"matched": 2, "undefined": 1, "unmatched": 1})
        );
        assert_eq!(status_counts(&[]), serde_json::json!({}));
    }

    #[test]
    fn postgres_sql_renumbers_the_single_bind() {
        assert_eq!(
            postgres_sql("SELECT * FROM finance_group_entities WHERE holding_id=?"),
            "SELECT * FROM finance_group_entities WHERE holding_id=$1"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn authorize_requires_permission_then_advanced_purchase_then_holding_scope() {
        let denied = finance_intercompany_workspace_authorized(&IntercompanyReadFacts {
            read: ReadFacts {
                has_permission: false,
                ..granted().read
            },
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_intercompany_workspace_authorized(&IntercompanyReadFacts {
            read: ReadFacts {
                purchased: false,
                ..granted().read
            },
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        let company_scoped = finance_intercompany_workspace_authorized(&IntercompanyReadFacts {
            holding_scoped: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&company_scoped), "HOLDING_FINANCE_REQUIRED");

        assert!(
            finance_intercompany_workspace_authorized(&IntercompanyReadFacts {
                read: ReadFacts {
                    purchased: false,
                    enforcement_disabled: true,
                    ..granted().read
                },
                ..granted()
            })
            .is_ok()
        );
        assert!(finance_intercompany_workspace_authorized(&granted()).is_ok());
    }

    #[test]
    fn validate_scopes_reject_empty_and_overlong_values() {
        assert!(valid_holding("holding-1").is_ok());
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_holding("").unwrap_err()),
            "FINANCE_INTERCOMPANY_WORKSPACE_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_INTERCOMPANY_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"id":"txn-1","status":"unmatched"}"#.to_owned()).unwrap();
        assert_eq!(row.get("status").and_then(Value::as_str), Some("unmatched"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_INTERCOMPANY_WORKSPACE_UNAVAILABLE"
        );
    }
}
