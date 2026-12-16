//! PostgreSQL adapter for the native Records request-preview people read.
//!
//! The legal-names statement is the people-payroll owner read
//! `people_payroll_rd_records_request_legal_names_any` (its Rust-owned SQL
//! lives in the people-payroll crate), bound here exactly as the retained
//! `RequestPreviewPeoplePayrollFacts` reader bound it: company, then the
//! comma-joined step user ids. This is the only place in the migrated
//! preview path that holds the statement text, mirroring
//! `adapters::self_service::read_next_shift`. An empty id list short-
//! circuits without a query, as the retained application did.

use crate::domain::request_preview::{NamedPerson, unavailable};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection, Row};

/// Retained owner-read token for this statement.
pub const LEGAL_NAMES_KIND: &str = "people_payroll_rd_records_request_legal_names_any";

/// Legal-names statement: `$1` company, `$2` comma-joined user ids.
pub const LEGAL_NAMES_SQL: &str = "SELECT user_id,legal_name FROM hr_people \
 WHERE company_id=$1 AND merged_into_id IS NULL AND user_id = ANY(string_to_array($2::text,','))";

/// Bind values for the legal-names read, in statement order.
pub fn legal_names_binds(company_id: &str, user_ids: &[String]) -> (String, String) {
    (company_id.to_owned(), user_ids.join(","))
}

/// Read legal names for the given users in one company. An empty id
/// list returns no rows without touching the connection.
pub async fn read_named_route_people(
    connection: &mut PgConnection,
    company_id: &str,
    user_ids: &[String],
) -> Result<Vec<NamedPerson>, BusinessError> {
    if user_ids.is_empty() {
        return Ok(Vec::new());
    }
    let (company, ids) = legal_names_binds(company_id, user_ids);
    let rows = sqlx::query(AssertSqlSafe(LEGAL_NAMES_SQL))
        .bind(company)
        .bind(ids)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(NamedPerson {
                user_id: row.try_get("user_id").map_err(|_| unavailable())?,
                legal_name: row.try_get("legal_name").map_err(|_| unavailable())?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_matches_the_owner_read_with_two_binds() {
        assert_eq!(LEGAL_NAMES_KIND, "people_payroll_rd_records_request_legal_names_any");
        assert_eq!(
            LEGAL_NAMES_SQL,
            "SELECT user_id,legal_name FROM hr_people \
 WHERE company_id=$1 AND merged_into_id IS NULL AND user_id = ANY(string_to_array($2::text,','))"
        );
        assert!(LEGAL_NAMES_SQL.contains("merged_into_id IS NULL"));
        assert!(!LEGAL_NAMES_SQL.contains('?'));
        assert!(!LEGAL_NAMES_SQL.contains('{'));
    }

    #[test]
    fn binds_join_ids_in_order_without_dedup() {
        let (company, ids) =
            legal_names_binds("c1", &["u2".to_owned(), "u1".to_owned(), "u2".to_owned()]);
        assert_eq!(company, "c1");
        assert_eq!(ids, "u2,u1,u2");
        assert_eq!(legal_names_binds("c1", &[]), ("c1".to_owned(), String::new()));
    }
}
