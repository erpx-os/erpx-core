//! Native Finance group-edition workspace read for the TsOnly GET arm
//! of the finance catch-all: `group-editions`.
//!
//! Owner successor of the TS chain in `adapters/finance-group-editions.ts`
//! (`groupExpansionWorkspace`) and `application/finance-group-editions.ts`.
//! The reader re-executes the registered `native_finance_read_sql` plans
//! the TS repository ports bind, in the TS order and with the TS binds:
//! editions, the ownership sub-workspace (ownership, acquisitions,
//! entities), intercompany pairs, charts, periods, accounts, source
//! journal documents and approved calculation runs.
//!
//! Gates mirror the TS wrappers: `finance.read` plus the
//! `finance.advanced` purchased history read
//! (`withFinancePurchasedRead`), then the Holding-scope check
//! (`holdingActor`, 403 `HOLDING_FINANCE_REQUIRED`). The plain or
//! `_enforced` plan variants follow the group-history mode fact
//! (`enforced` is true only in enforced package mode, exactly like
//! the TS `groupHistoryPredicate` comparison). The composition
//! backend witnesses those facts through
//! [`FinanceGroupEditionReadFacts`] and this module rechecks them
//! before reading.
//!
//! Each plan executes verbatim on the caller's serializable unit;
//! only the `?` placeholder is renumbered to Postgres `$n` form (the
//! plans used here carry no `?` inside string literals).
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_GROUP_ACQUISITION_LIST, FINANCE_RD_GROUP_ACQUISITION_LIST_ENFORCED,
    FINANCE_RD_GROUP_EDITION_ACCOUNTS, FINANCE_RD_GROUP_EDITION_ACCOUNTS_ENFORCED,
    FINANCE_RD_GROUP_EDITION_APPROVED_RUNS, FINANCE_RD_GROUP_EDITION_CHARTS,
    FINANCE_RD_GROUP_EDITION_CHARTS_ENFORCED, FINANCE_RD_GROUP_EDITION_JOURNALS,
    FINANCE_RD_GROUP_EDITION_JOURNALS_ENFORCED, FINANCE_RD_GROUP_EDITION_LIST,
    FINANCE_RD_GROUP_EDITION_LIST_ENFORCED, FINANCE_RD_GROUP_EDITION_PERIODS,
    FINANCE_RD_GROUP_EDITION_PERIODS_ENFORCED, FINANCE_RD_GROUP_OWNERSHIP_LIST,
    FINANCE_RD_GROUP_OWNERSHIP_LIST_ENFORCED, FINANCE_RD_INTERCOMPANY_PAIR_WORKSPACE,
    FINANCE_RD_INTERCOMPANY_PAIR_WORKSPACE_ENFORCED, RD_GROUP_ENTITIES_ACTIVE, read_statement,
};

type Error = PgTransactionError<BusinessError>;

/// Permission, purchase and scope facts for the group-edition read.
/// `read.purchased` witnesses the `finance.advanced` history read;
/// `holding_scoped` is the Holding-scope witness; `enforced` selects
/// the enforced plan variants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceGroupEditionReadFacts {
    pub read: ReadFacts,
    pub holding_scoped: bool,
    pub enforced: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_GROUP_EDITION_WORKSPACE_UNAVAILABLE",
        "The Finance group-edition workspace is unavailable.",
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

/// Snapshot lock for the tables the group-edition plans scan.
/// SHARE mode matches the sibling owner reads (no writer ownership).
pub async fn lock_finance_group_edition_workspace_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_group_report_editions,finance_ownership_interests,finance_acquisitions,finance_group_entities,finance_intercompany_document_pairs,finance_charts,finance_periods,finance_accounts,finance_journals,finance_journal_lines,finance_calculation_runs,company_package_grants IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn valid_id(value: &str) -> Result<(), Error> {
    if value.is_empty() || value.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// TS gate order: `finance.read`, then the purchased history read,
/// then the Holding scope. When package enforcement is disabled the
/// purchase fact is ignored, exactly like `withFinancePurchasedRead`
/// in the TypeScript adapters.
fn group_authorized(facts: &FinanceGroupEditionReadFacts) -> Result<(), Error> {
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
            "Group reporting requires Holding Finance authority.",
        ));
    }
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plans used
/// here carry no `?` inside string literals, so a positional rewrite
/// is exact.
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

/// Execute a Finance read plan whose binds are all text (or null).
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let wrapped = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(wrapped));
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

/// Group-edition workspace (`group-editions`): the Holding's editions
/// for the selected Company, the ownership sub-workspace, pairs,
/// charts, closed periods, accounts, source journal documents and
/// approved consolidation runs, exactly as the TS
/// `groupExpansionWorkspace` returned them. The plain or enforced
/// plan variants follow `facts.enforced`.
pub async fn read_finance_group_edition_workspace(
    c: &mut PgConnection,
    holding_id: &str,
    company: &str,
    facts: &FinanceGroupEditionReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_id(holding_id)?;
    valid_id(company)?;
    group_authorized(facts)?;
    let editions_kind = if facts.enforced {
        FINANCE_RD_GROUP_EDITION_LIST_ENFORCED
    } else {
        FINANCE_RD_GROUP_EDITION_LIST
    };
    let editions = json_rows(c, editions_kind, &[Some(holding_id), Some(company)]).await?;
    let ownership_kind = if facts.enforced {
        FINANCE_RD_GROUP_OWNERSHIP_LIST_ENFORCED
    } else {
        FINANCE_RD_GROUP_OWNERSHIP_LIST
    };
    let ownership = json_rows(c, ownership_kind, &[Some(holding_id), Some(company)]).await?;
    let acquisitions_kind = if facts.enforced {
        FINANCE_RD_GROUP_ACQUISITION_LIST_ENFORCED
    } else {
        FINANCE_RD_GROUP_ACQUISITION_LIST
    };
    let acquisitions = json_rows(c, acquisitions_kind, &[Some(holding_id), Some(company)]).await?;
    let entities = json_rows(c, RD_GROUP_ENTITIES_ACTIVE, &[Some(holding_id)]).await?;
    let pairs_kind = if facts.enforced {
        FINANCE_RD_INTERCOMPANY_PAIR_WORKSPACE_ENFORCED
    } else {
        FINANCE_RD_INTERCOMPANY_PAIR_WORKSPACE
    };
    let pairs = json_rows(c, pairs_kind, &[Some(holding_id), Some(company)]).await?;
    let charts_kind = if facts.enforced {
        FINANCE_RD_GROUP_EDITION_CHARTS_ENFORCED
    } else {
        FINANCE_RD_GROUP_EDITION_CHARTS
    };
    let charts = json_rows(c, charts_kind, &[Some(holding_id)]).await?;
    let periods_kind = if facts.enforced {
        FINANCE_RD_GROUP_EDITION_PERIODS_ENFORCED
    } else {
        FINANCE_RD_GROUP_EDITION_PERIODS
    };
    let periods = json_rows(c, periods_kind, &[Some(holding_id)]).await?;
    let accounts_kind = if facts.enforced {
        FINANCE_RD_GROUP_EDITION_ACCOUNTS_ENFORCED
    } else {
        FINANCE_RD_GROUP_EDITION_ACCOUNTS
    };
    let accounts = json_rows(c, accounts_kind, &[Some(holding_id)]).await?;
    let documents_kind = if facts.enforced {
        FINANCE_RD_GROUP_EDITION_JOURNALS_ENFORCED
    } else {
        FINANCE_RD_GROUP_EDITION_JOURNALS
    };
    let documents = json_rows(c, documents_kind, &[Some(holding_id)]).await?;
    let calculations = json_rows(
        c,
        FINANCE_RD_GROUP_EDITION_APPROVED_RUNS,
        &[Some(holding_id), Some(company)],
    )
    .await?;
    Ok(serde_json::json!({
        "editions": editions,
        "ownership": ownership,
        "acquisitions": acquisitions,
        "entities": entities,
        "pairs": pairs,
        "charts": charts,
        "periods": periods,
        "accounts": accounts,
        "documents": documents,
        "calculations": calculations,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(
        has_permission: bool,
        purchased: bool,
        enforcement_disabled: bool,
    ) -> FinanceGroupEditionReadFacts {
        FinanceGroupEditionReadFacts {
            read: ReadFacts {
                has_permission,
                purchased,
                enforcement_disabled,
            },
            holding_scoped: true,
            enforced: false,
        }
    }

    fn code(error: &Error) -> &'static str {
        match error {
            PgTransactionError::Business(business) => business.code,
            other => panic!("expected business error, got {other:?}"),
        }
    }

    #[test]
    fn gate_order_permission_then_purchase_then_holding() {
        let denied = group_authorized(&facts(false, false, false)).unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");
        let denied = group_authorized(&facts(true, false, false)).unwrap_err();
        assert_eq!(code(&denied), "PACKAGE_REQUIRED");
        assert!(group_authorized(&facts(true, false, true)).is_ok());
        assert!(group_authorized(&facts(true, true, false)).is_ok());
        let mut unscoped = facts(true, true, false);
        unscoped.holding_scoped = false;
        let denied = group_authorized(&unscoped).unwrap_err();
        assert_eq!(code(&denied), "HOLDING_FINANCE_REQUIRED");
        let mut enforced = facts(true, true, false);
        enforced.enforced = true;
        assert!(group_authorized(&enforced).is_ok());
    }

    #[test]
    fn plan_binds_match_registered_statements() {
        for (kind, binds) in [
            (FINANCE_RD_GROUP_EDITION_LIST, 2),
            (FINANCE_RD_GROUP_EDITION_LIST_ENFORCED, 2),
            (FINANCE_RD_GROUP_OWNERSHIP_LIST, 2),
            (FINANCE_RD_GROUP_OWNERSHIP_LIST_ENFORCED, 2),
            (FINANCE_RD_GROUP_ACQUISITION_LIST, 2),
            (FINANCE_RD_GROUP_ACQUISITION_LIST_ENFORCED, 2),
            (RD_GROUP_ENTITIES_ACTIVE, 1),
            (FINANCE_RD_INTERCOMPANY_PAIR_WORKSPACE, 2),
            (FINANCE_RD_INTERCOMPANY_PAIR_WORKSPACE_ENFORCED, 2),
            (FINANCE_RD_GROUP_EDITION_CHARTS, 1),
            (FINANCE_RD_GROUP_EDITION_CHARTS_ENFORCED, 1),
            (FINANCE_RD_GROUP_EDITION_PERIODS, 1),
            (FINANCE_RD_GROUP_EDITION_PERIODS_ENFORCED, 1),
            (FINANCE_RD_GROUP_EDITION_ACCOUNTS, 1),
            (FINANCE_RD_GROUP_EDITION_ACCOUNTS_ENFORCED, 1),
            (FINANCE_RD_GROUP_EDITION_JOURNALS, 1),
            (FINANCE_RD_GROUP_EDITION_JOURNALS_ENFORCED, 1),
            (FINANCE_RD_GROUP_EDITION_APPROVED_RUNS, 2),
        ] {
            let plan = read_statement(kind).unwrap_or_else(|| panic!("{kind} registered"));
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(
                plan.sql.matches('?').count(),
                binds,
                "{kind} placeholders outside literals"
            );
        }
    }
}
