//! Pure domain facts for the native CRM sales-projection reads.
//!
//! This is the owner slice behind the Sales customer opportunity-count
//! and open-opportunity reads. It is a read only: composition retains
//! the Account session, selected Company/branch/department scope,
//! current IAM authority, the `sales.crm` purchase enforcement facts
//! and the serializable owner unit; this module enforces the live
//! actor, the bounded wire facts and every owner row before
//! presentation.
//!
//! Purchase tier selection mirrors the retired TypeScript
//! `crmLeadProjectionScope` dispatch (exactly as in
//! `domain::calendar_lead_facts`): when `sales.crm` enforcement is not
//! active the base statement runs with no purchase binds; when
//! enforced, a `commerce.read` actor runs the scoped statement and
//! any other actor runs the denied statement, both with the
//! assignment/user/role binds.
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde::Serialize;

const ID_LIMIT: usize = 200;
const TEXT_LIMIT: usize = 2_000;
const CUSTOMERS_LIMIT: usize = 8_192;
const CUSTOMERS_COUNT_LIMIT: usize = 1_024;
const OPEN_LIMIT: usize = 30;

/// Current selected work context and composition-supplied purchase facts
/// of the reader. The domain never mints a user, Company, permission or
/// purchase entitlement.
#[derive(Clone, Debug)]
pub struct SalesProjectionActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub permissions: Vec<String>,
    /// Whether `sales.crm` purchase enforcement is active for the
    /// selected Company, supplied by composition.
    pub purchase_enforced: bool,
    pub assignment_id: String,
    pub role: String,
    pub expires_at: i64,
}

/// The retired statement tier selected from the actor's purchase facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SalesProjectionTier {
    /// Enforcement inactive: base statement, no purchase binds.
    Unenforced,
    /// Enforcement active and `commerce.read` granted: scoped statement.
    Scoped,
    /// Enforcement active without `commerce.read`: denied statement.
    Denied,
}

impl SalesProjectionActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// The sales-projection reads require only a live work context: the
    /// retired TypeScript adapter had no permission or module gate of
    /// its own (the Sales customer application authorised separately),
    /// and the purchase tier below carries the enforced-mode
    /// distinction as data, not as a rejection.
    pub fn require_live(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }

    /// Select the statement tier exactly as the retired adapter did.
    pub fn tier(&self) -> SalesProjectionTier {
        if !self.purchase_enforced {
            SalesProjectionTier::Unenforced
        } else if self.has("commerce.read") {
            SalesProjectionTier::Scoped
        } else {
            SalesProjectionTier::Denied
        }
    }
}

pub(crate) fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_SALES_PROJECTION_REQUEST_INVALID",
        "Use one bounded CRM sales-projection read.",
    )
}

pub(crate) fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_SALES_PROJECTION_SOURCE_INVALID",
        "The current CRM sales-projection source is invalid.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= ID_LIMIT
        && !value.chars().any(char::is_control)
}

fn valid_optional_id(value: Option<&str>) -> bool {
    value.is_none_or(valid_id)
}

fn valid_text(value: &str, limit: usize) -> bool {
    value.encode_utf16().count() <= limit && !value.chars().any(char::is_control)
}

/// Validate the comma-joined customer-id list exactly as it binds the
/// retired counts statement: one to 1,024 non-empty ids without
/// controls or separators inside the joined text bound.
fn valid_customers(value: &str) -> bool {
    if value.is_empty() || !valid_text(value, CUSTOMERS_LIMIT) {
        return false;
    }
    let ids: Vec<&str> = value.split(',').collect();
    ids.len() <= CUSTOMERS_COUNT_LIMIT && ids.iter().all(|id| valid_id(id) && !id.contains(','))
}

fn customer_count(value: &str) -> usize {
    value.split(',').count()
}

/// Bounded opportunity-counts query. Field-for-field the retired
/// TypeScript wire: Company, optional branch/department scope and the
/// comma-joined customer ids.
#[derive(Clone, Debug, PartialEq)]
pub struct SalesOpportunityCounts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub customer_ids: String,
}

/// Bounded open-opportunities query for one customer.
#[derive(Clone, Debug, PartialEq)]
pub struct SalesOpenOpportunities {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub customer_id: String,
}

/// Validate the bounded counts facts. The Company match against the
/// actor is the application's check; everything here is shape only.
pub fn validate_sales_opportunity_counts(
    facts: &SalesOpportunityCounts,
) -> Result<(), BusinessError> {
    if !valid_id(&facts.company_id)
        || !valid_optional_id(facts.branch_id.as_deref())
        || !valid_optional_id(facts.department_id.as_deref())
        || !valid_customers(&facts.customer_ids)
    {
        return Err(request_invalid());
    }
    Ok(())
}

/// Validate the bounded open-opportunities facts.
pub fn validate_sales_open_opportunities(
    facts: &SalesOpenOpportunities,
) -> Result<(), BusinessError> {
    if !valid_id(&facts.company_id)
        || !valid_optional_id(facts.branch_id.as_deref())
        || !valid_optional_id(facts.department_id.as_deref())
        || !valid_id(&facts.customer_id)
    {
        return Err(request_invalid());
    }
    Ok(())
}

/// One opportunity-count row. Field names and JSON types match the
/// retired TypeScript projection exactly.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SalesOpportunityCountRow {
    pub customer_id: String,
    pub count: i64,
}

impl SalesOpportunityCountRow {
    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.customer_id) || self.count < 0 {
            return Err(source_invalid());
        }
        Ok(())
    }
}

/// One open-opportunity row. Field names and JSON types match the
/// retired TypeScript projection exactly; every column is NOT NULL in
/// the owner schema.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SalesOpenOpportunityRow {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub stage: String,
    pub close_date: String,
    pub expected_minor: i64,
    pub currency: String,
}

impl SalesOpenOpportunityRow {
    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.id)
            || !valid_text(&self.title, TEXT_LIMIT)
            || !valid_id(&self.due_date)
            || !valid_id(&self.stage)
            || !valid_id(&self.close_date)
            || self.expected_minor < 0
            || !valid_id(&self.currency)
        {
            return Err(source_invalid());
        }
        Ok(())
    }
}

/// Validate every count row and the requested-customer bound before
/// presentation.
pub fn validate_sales_opportunity_count_rows(
    facts: &SalesOpportunityCounts,
    rows: Vec<SalesOpportunityCountRow>,
) -> Result<Vec<SalesOpportunityCountRow>, BusinessError> {
    if rows.len() > customer_count(&facts.customer_ids) {
        return Err(source_invalid());
    }
    for row in &rows {
        row.validate()?;
    }
    Ok(rows)
}

/// Validate every open-opportunity row and the statement `LIMIT 30`
/// bound before presentation.
pub fn validate_sales_open_opportunity_rows(
    rows: Vec<SalesOpenOpportunityRow>,
) -> Result<Vec<SalesOpenOpportunityRow>, BusinessError> {
    if rows.len() > OPEN_LIMIT {
        return Err(source_invalid());
    }
    for row in &rows {
        row.validate()?;
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(purchase_enforced: bool, permissions: &[&str]) -> SalesProjectionActor {
        SalesProjectionActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            purchase_enforced,
            assignment_id: "assignment-1".to_owned(),
            role: "sales_manager".to_owned(),
            expires_at: 500,
        }
    }

    fn counts() -> SalesOpportunityCounts {
        SalesOpportunityCounts {
            company_id: "company".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            customer_ids: "customer-1,customer-2".to_owned(),
        }
    }

    fn open() -> SalesOpenOpportunities {
        SalesOpenOpportunities {
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: Some("dept-1".to_owned()),
            customer_id: "customer-1".to_owned(),
        }
    }

    fn count_row() -> SalesOpportunityCountRow {
        SalesOpportunityCountRow {
            customer_id: "customer-1".to_owned(),
            count: 2,
        }
    }

    fn open_row() -> SalesOpenOpportunityRow {
        SalesOpenOpportunityRow {
            id: "lead-1".to_owned(),
            title: "Deal".to_owned(),
            due_date: "2026-01-15".to_owned(),
            stage: "discovery".to_owned(),
            close_date: "2026-02-01".to_owned(),
            expected_minor: 12500,
            currency: "THB".to_owned(),
        }
    }

    #[test]
    fn tier_mirrors_the_retired_purchase_dispatch() {
        assert_eq!(actor(false, &[]).tier(), SalesProjectionTier::Unenforced);
        assert_eq!(
            actor(false, &["commerce.read"]).tier(),
            SalesProjectionTier::Unenforced
        );
        assert_eq!(
            actor(true, &["commerce.read"]).tier(),
            SalesProjectionTier::Scoped
        );
        assert_eq!(actor(true, &[]).tier(), SalesProjectionTier::Denied);
    }

    #[test]
    fn facts_validation_accepts_the_bounded_queries_and_rejects_the_rest() {
        assert!(validate_sales_opportunity_counts(&counts()).is_ok());
        assert!(validate_sales_open_opportunities(&open()).is_ok());
        let mut bad = counts();
        bad.customer_ids = String::new();
        assert!(validate_sales_opportunity_counts(&bad).is_err());
        let mut bad = counts();
        bad.customer_ids = "customer-1,,customer-2".to_owned();
        assert!(validate_sales_opportunity_counts(&bad).is_err());
        let mut bad = counts();
        bad.customer_ids = "x".repeat(CUSTOMERS_LIMIT + 1);
        assert!(validate_sales_opportunity_counts(&bad).is_err());
        let mut bad = counts();
        bad.branch_id = Some("line\nbreak".to_owned());
        assert!(validate_sales_opportunity_counts(&bad).is_err());
        let mut bad = open();
        bad.customer_id = String::new();
        assert!(validate_sales_open_opportunities(&bad).is_err());
    }

    #[test]
    fn rows_are_validated_against_shape_and_bounds() {
        assert_eq!(
            validate_sales_opportunity_count_rows(&counts(), vec![count_row()])
                .map(|rows| rows.len()),
            Ok(1)
        );
        let mut too_many = counts();
        too_many.customer_ids = "customer-1".to_owned();
        assert!(
            validate_sales_opportunity_count_rows(&too_many, vec![count_row(), count_row()])
                .is_err()
        );
        let mut invalid = count_row();
        invalid.count = -1;
        assert!(validate_sales_opportunity_count_rows(&counts(), vec![invalid]).is_err());
        assert_eq!(
            validate_sales_open_opportunity_rows(vec![open_row()]).map(|rows| rows.len()),
            Ok(1)
        );
        let mut invalid = open_row();
        invalid.expected_minor = -1;
        assert!(validate_sales_open_opportunity_rows(vec![invalid]).is_err());
        let over = (0..=OPEN_LIMIT).map(|_| open_row()).collect();
        assert!(validate_sales_open_opportunity_rows(over).is_err());
    }

    #[test]
    fn expired_actor_fails_closed() {
        let expired = actor(true, &["commerce.read"]);
        assert!(expired.require_live(TimestampMillis::new(500)).is_err());
        assert!(expired.require_live(TimestampMillis::new(100)).is_ok());
    }
}
