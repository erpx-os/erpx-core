//! PostgreSQL read adapter for the native CRM attachment-policy slice.
//!
//! This is the only layer in the migrated path that holds or executes SQL.
//! It executes the exact retired owner statements (`?` markers became
//! positional `$n`) on the caller's retained serializable Holding unit and
//! maps the single row to the stable owner type. It never opens a
//! transaction or writes a row. The statements are mechanical positional
//! copies of the registered `crm_rd_attachment_account_policy` and
//! `crm_rd_attachment_opportunity_policy` plans in
//! `native_read_workspace_sql.rs`.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::postgres::PgRow;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Exact retired `crm_rd_attachment_account_policy` literal with positional binds.
pub const ACCOUNT_POLICY_SQL: &str = concat!(
    "SELECT account.company_id,account.version ",
    "FROM crm_accounts account ",
    "WHERE account.id=$1 AND account.company_id=$2 ",
    "AND ($3::text IS NULL OR account.created_by=$4 ",
    "OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id ",
    "AND lead.company_id=account.company_id AND lead.branch_id=$5 ",
    "AND ($6::text IS NULL OR lead.department_id=$7)))",
);

/// Exact retired `crm_rd_attachment_opportunity_policy` literal with
/// positional binds.
pub const OPPORTUNITY_POLICY_SQL: &str = concat!(
    "SELECT l.company_id,l.branch_id,l.department_id,l.owner_id,o.version, ",
    "CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible ",
    "FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id ",
    "WHERE o.id=$1 AND l.company_id=$2 ",
    "AND ($3::text IS NULL OR l.branch_id=$4) ",
    "AND ($5::text IS NULL OR l.department_id=$6)",
);

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_ATTACHMENT_POLICY_REQUEST_INVALID",
        "Use one bounded CRM attachment-policy read.",
    )
}

async fn read_unit(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_ATTACHMENT_POLICY_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CRM_ATTACHMENT_POLICY_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

/// Bounded account attachment-policy facts.
pub struct AccountPolicyFacts<'a> {
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub user_id: &'a str,
    pub department_id: Option<&'a str>,
}

/// The exact retired account attachment-policy row.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountPolicyRow {
    pub company_id: String,
    pub version: i64,
}

/// Bounded opportunity attachment-policy facts.
pub struct OpportunityPolicyFacts<'a> {
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
}

/// The exact retired opportunity attachment-policy row.
#[derive(Clone, Debug, PartialEq)]
pub struct OpportunityPolicyRow {
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub owner_id: String,
    pub version: i64,
    pub owner_eligible: i64,
}

fn account_row(row: &PgRow) -> Result<AccountPolicyRow, Error> {
    Ok(AccountPolicyRow {
        company_id: row.try_get("company_id")?,
        version: row.try_get::<i64, _>("version")?,
    })
}

fn opportunity_row(row: &PgRow) -> Result<OpportunityPolicyRow, Error> {
    Ok(OpportunityPolicyRow {
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        owner_id: row.try_get("owner_id")?,
        version: row.try_get::<i64, _>("version")?,
        owner_eligible: i64::from(row.try_get::<i32, _>("owner_eligible")?),
    })
}

/// CRM-owned attachment-policy rows on the caller's serializable unit.
pub struct PgAttachmentPolicy<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgAttachmentPolicy<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    /// Execute the real account owner statement and map its optional row.
    pub async fn read_account(
        &mut self,
        facts: &AccountPolicyFacts<'_>,
    ) -> Result<Option<AccountPolicyRow>, Error> {
        read_unit(&mut *self.connection).await?;
        if !valid_identifier(facts.target_id)
            || !valid_identifier(facts.company_id)
            || !valid_identifier(facts.user_id)
            || facts.branch_id.is_some_and(|value| !valid_identifier(value))
            || facts.department_id.is_some_and(|value| !valid_identifier(value))
        {
            return Err(request_invalid().into());
        }
        let row = sqlx::query(ACCOUNT_POLICY_SQL)
            .bind(facts.target_id)
            .bind(facts.company_id)
            .bind(facts.branch_id)
            .bind(facts.user_id)
            .bind(facts.branch_id)
            .bind(facts.department_id)
            .bind(facts.department_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        row.as_ref().map(account_row).transpose()
    }

    /// Execute the real opportunity owner statement and map its optional row.
    pub async fn read_opportunity(
        &mut self,
        facts: &OpportunityPolicyFacts<'_>,
    ) -> Result<Option<OpportunityPolicyRow>, Error> {
        read_unit(&mut *self.connection).await?;
        if !valid_identifier(facts.target_id)
            || !valid_identifier(facts.company_id)
            || facts.branch_id.is_some_and(|value| !valid_identifier(value))
            || facts.department_id.is_some_and(|value| !valid_identifier(value))
        {
            return Err(request_invalid().into());
        }
        let row = sqlx::query(OPPORTUNITY_POLICY_SQL)
            .bind(facts.target_id)
            .bind(facts.company_id)
            .bind(facts.branch_id)
            .bind(facts.branch_id)
            .bind(facts.department_id)
            .bind(facts.department_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        row.as_ref().map(opportunity_row).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_statements_are_the_exact_retired_owner_reads() {
        assert!(ACCOUNT_POLICY_SQL.starts_with("SELECT "));
        assert!(ACCOUNT_POLICY_SQL.contains("FROM crm_accounts account"));
        assert_eq!(ACCOUNT_POLICY_SQL.matches('$').count(), 7);
        assert!(OPPORTUNITY_POLICY_SQL.starts_with("SELECT "));
        assert!(OPPORTUNITY_POLICY_SQL.contains("FROM crm_opportunities o JOIN crm_leads l"));
        assert!(OPPORTUNITY_POLICY_SQL.contains("THEN 1 ELSE 0 END owner_eligible"));
        assert_eq!(OPPORTUNITY_POLICY_SQL.matches('$').count(), 6);
        for sql in [ACCOUNT_POLICY_SQL, OPPORTUNITY_POLICY_SQL] {
            let upper = sql.to_ascii_uppercase();
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE", "LOCK TABLE"] {
                assert!(!upper.contains(forbidden), "forbidden {forbidden}");
            }
        }
    }

    #[test]
    fn identifier_guard_matches_the_client_limit() {
        assert!(valid_identifier("account-1"));
        assert!(!valid_identifier(""));
        assert!(!valid_identifier("line\nbreak"));
    }
}
