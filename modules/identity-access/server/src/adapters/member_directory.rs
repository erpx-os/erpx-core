//! Identity-owned member-directory reads ported from
//! `adapters/member-directory.ts` (`companyDirectoryMemberIds` and
//! `directoryAccounts`).
//!
//! Both statements are the byte-pinned Control/Holding read-plan
//! statements (`pc_member_directory_member_ids`,
//! `pc_user_id_name_email_json`) rendered with PostgreSQL `$n`
//! placeholders for sqlx; bind order and values are validated through
//! the same `control_read_plan::plan` boundary the TypeScript adapter
//! resolves, so an out-of-bound input fails before any SQL runs. The
//! member-ids read runs on the Holding pool (assignment validity is
//! identity-owned, names/emails live on the Control `"user"` table),
//! exactly as the retained adapter receives its `db`/`control`
//! arguments. No HTTP route exists for this read in the identity
//! owner: Organization's member-directory application consumes these
//! ports behind its own route, mirroring `records_principal_search`.
use super::control_read_plan::{PC_MEMBER_DIRECTORY_MEMBER_IDS, PC_USER_ID_NAME_EMAIL_JSON, plan};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Executor, PgConnection, Postgres, Row};

/// `$n` rendering of `SQL_MEMBER_DIRECTORY_MEMBER_IDS` (bind order:
/// company, now, now, include-inactive flag, branch, branch).
pub const MEMBER_IDS_SQL: &str = r#"SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND user_id IS NOT NULL AND ((revoked_at IS NULL AND valid_from<=$2 AND valid_until>$3) OR $4=1) AND ($5::text IS NULL OR scope_kind='holding' OR COALESCE(branch_id,(SELECT branch_id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=scope_node_id))=$6) ORDER BY user_id"#;
/// `$n` rendering of `SQL_USER_ID_NAME_EMAIL_JSON` (bind: JSON id list).
pub const ACCOUNTS_SQL: &str =
    r#"SELECT id,name,email FROM "user" WHERE id IN (SELECT jsonb_array_elements_text($1::jsonb))"#;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MEMBER_DIRECTORY_UNAVAILABLE",
        "The native member directory service is unavailable.",
    )
}

/// One Control account row from `directoryAccounts`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirectoryAccount {
    pub id: String,
    pub name: String,
    pub email: String,
}

/// Bind values for `pc_member_directory_member_ids`, in the retained
/// TS order `[companyId, now, now, includeInactive ? 1 : 0, branchId,
/// branchId]`, validated by the pinned read plan.
pub fn member_ids_binds(
    company_id: &str,
    branch_id: Option<&str>,
    include_inactive: bool,
    now: i64,
) -> Result<Vec<Value>, BusinessError> {
    let branch = branch_id.map_or(Value::Null, |value| json!(value));
    let binds = vec![
        json!(company_id),
        json!(now),
        json!(now),
        json!(i64::from(include_inactive)),
        branch.clone(),
        branch,
    ];
    plan(PC_MEMBER_DIRECTORY_MEMBER_IDS, &binds)?;
    Ok(binds)
}

/// JSON-list bind for `pc_user_id_name_email_json`:
/// `JSON.stringify(ids)` in the retained TS adapter.
pub fn accounts_bind(ids: &[String]) -> Result<String, BusinessError> {
    let encoded = serde_json::to_string(ids).map_err(|_| unavailable())?;
    plan(PC_USER_ID_NAME_EMAIL_JSON, &[json!(encoded)])?;
    Ok(encoded)
}

async fn member_ids_with<'c, E>(
    holding: E,
    company_id: &str,
    branch_id: Option<&str>,
    include_inactive: bool,
    now: i64,
) -> Result<Vec<String>, BusinessError>
where
    E: Executor<'c, Database = Postgres>,
{
    let binds = member_ids_binds(company_id, branch_id, include_inactive, now)?;
    let rows = sqlx::query(MEMBER_IDS_SQL)
        .bind(binds[0].as_str().unwrap_or_default())
        .bind(now)
        .bind(now)
        .bind(i64::from(include_inactive))
        .bind(branch_id)
        .bind(branch_id)
        .fetch_all(holding)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            row.try_get::<String, _>("user_id")
                .map_err(|_| unavailable())
        })
        .collect()
}

/// Distinct active (or, for managers, all) member user ids of a
/// Company, optionally restricted to a branch scope.
pub async fn company_directory_member_ids(
    holding: &DatabasePool,
    company_id: &str,
    branch_id: Option<&str>,
    include_inactive: bool,
    now: i64,
) -> Result<Vec<String>, BusinessError> {
    member_ids_with(holding.raw(), company_id, branch_id, include_inactive, now).await
}

/// The same read on the caller's already-open Holding transaction.
pub async fn company_directory_member_ids_on(
    holding: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    include_inactive: bool,
    now: i64,
) -> Result<Vec<String>, BusinessError> {
    member_ids_with(&mut *holding, company_id, branch_id, include_inactive, now).await
}

async fn accounts_with<'c, E>(
    control: E,
    ids: &[String],
) -> Result<Vec<DirectoryAccount>, BusinessError>
where
    E: Executor<'c, Database = Postgres>,
{
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let encoded = accounts_bind(ids)?;
    let rows = sqlx::query(ACCOUNTS_SQL)
        .bind(encoded)
        .fetch_all(control)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(DirectoryAccount {
                id: row.try_get("id").map_err(|_| unavailable())?,
                name: row.try_get("name").map_err(|_| unavailable())?,
                email: row.try_get("email").map_err(|_| unavailable())?,
            })
        })
        .collect()
}

/// Accounts for exactly the caller-visible ids; empty input
/// short-circuits without SQL, as in the retained TS adapter.
pub async fn directory_accounts(
    control: &DatabasePool,
    ids: &[String],
) -> Result<Vec<DirectoryAccount>, BusinessError> {
    accounts_with(control.raw(), ids).await
}

/// The same read on the caller's already-open Control transaction.
pub async fn directory_accounts_on(
    control: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<DirectoryAccount>, BusinessError> {
    accounts_with(&mut *control, ids).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::control_read_plan::{
        SQL_MEMBER_DIRECTORY_MEMBER_IDS, SQL_USER_ID_NAME_EMAIL_JSON,
    };

    fn normalized(sql: &str) -> String {
        let mut out = String::new();
        let mut index = 0usize;
        for ch in sql.chars() {
            if ch == '?' {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            } else {
                out.push(ch);
            }
        }
        out
    }

    #[test]
    fn sql_matches_the_pinned_read_plan_statements() {
        assert_eq!(MEMBER_IDS_SQL, normalized(SQL_MEMBER_DIRECTORY_MEMBER_IDS));
        assert_eq!(ACCOUNTS_SQL, normalized(SQL_USER_ID_NAME_EMAIL_JSON));
    }

    #[test]
    fn member_ids_binds_keep_the_retained_order() {
        assert_eq!(
            member_ids_binds("co-1", Some("br-1"), true, 1_700_000_000_000).unwrap(),
            vec![
                json!("co-1"),
                json!(1_700_000_000_000_i64),
                json!(1_700_000_000_000_i64),
                json!(1_i64),
                json!("br-1"),
                json!("br-1"),
            ]
        );
        assert_eq!(
            member_ids_binds("co-1", None, false, 5).unwrap(),
            vec![
                json!("co-1"),
                json!(5_i64),
                json!(5_i64),
                json!(0_i64),
                Value::Null,
                Value::Null,
            ]
        );
    }

    #[test]
    fn out_of_bound_inputs_fail_before_sql() {
        assert!(member_ids_binds("", None, false, 5).is_err());
        assert!(member_ids_binds(&"x".repeat(513), None, false, 5).is_err());
        assert!(member_ids_binds("co-1", Some(""), false, 5).is_err());
        assert!(member_ids_binds("co-1", None, false, -1).is_err());
        assert!(accounts_bind(&vec!["u1".to_owned(), "u2".to_owned()]).is_ok());
        assert_eq!(accounts_bind(&["u1".to_owned()]).unwrap(), r#"["u1"]"#);
        let oversized = vec!["x".repeat(5000)];
        assert!(accounts_bind(&oversized).is_err());
    }
}
