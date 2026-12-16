//! Pure domain facts for the native CRM calendar lead-facts read.
//!
//! This is the owner slice behind
//! `GET /api/v1/holdings/{holdingSlug}/crm/calendar-lead-facts`. It is a
//! read only: composition retains the Account session, selected
//! Company/branch/department scope, current IAM authority, the
//! `sales.crm` purchase enforcement facts and the serializable owner
//! unit; this module enforces the live actor, the bounded wire facts and
//! every owner row before presentation.
//!
//! Purchase tier selection mirrors the retired TypeScript
//! `crmLeadProjectionScope` dispatch (and the `enforced` port parameter in
//! `application::workspace_detail`): when `sales.crm` enforcement is not
//! active the base statement runs with no purchase binds; when enforced,
//! a `commerce.read` actor runs the scoped statement and any other actor
//! runs the denied statement, both with the assignment/user/role binds.
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde::Serialize;

const ID_LIMIT: usize = 200;
const TEXT_LIMIT: usize = 2_000;
const SCOPES_LIMIT: usize = 2_048;
const LIMIT_CEILING: i64 = 1_000_000;

/// Current selected work context and composition-supplied purchase facts
/// of the reader. The domain never mints a user, Company, permission or
/// purchase entitlement.
#[derive(Clone, Debug)]
pub struct CalendarLeadFactsActor {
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
pub enum CalendarLeadFactsTier {
    /// Enforcement inactive: base statement, no purchase binds.
    Unenforced,
    /// Enforcement active and `commerce.read` granted: scoped statement.
    Scoped,
    /// Enforcement active without `commerce.read`: denied statement.
    Denied,
}

impl CalendarLeadFactsActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// The calendar read requires only a live work context: the retired
    /// TypeScript adapter had no permission or module gate of its own
    /// (the Work calendar application returned no rows without
    /// `commerce.read`), and the purchase tier below carries the
    /// enforced-mode distinction as data, not as a rejection.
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
    pub fn tier(&self) -> CalendarLeadFactsTier {
        if !self.purchase_enforced {
            CalendarLeadFactsTier::Unenforced
        } else if self.has("commerce.read") {
            CalendarLeadFactsTier::Scoped
        } else {
            CalendarLeadFactsTier::Denied
        }
    }
}

pub(crate) fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_CALENDAR_LEAD_FACTS_REQUEST_INVALID",
        "Use one bounded CRM calendar lead-facts read.",
    )
}

pub(crate) fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_CALENDAR_LEAD_FACTS_SOURCE_INVALID",
        "The current CRM calendar lead-facts source is invalid.",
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

/// Calendar ownership filter carried on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarLeadFactsMode {
    Mine,
    Team,
}

impl CalendarLeadFactsMode {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "mine" => Ok(Self::Mine),
            "team" => Ok(Self::Team),
            _ => Err(request_invalid()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mine => "mine",
            Self::Team => "team",
        }
    }
}

/// One bounded calendar lead-facts query. Field-for-field the retired
/// TypeScript `read1` facts: Company, optional branch/department scope,
/// the JSON scope-id list, the `[from, to)` window, ownership mode, the
/// reader, the optional person filter, the title search and the limit.
#[derive(Clone, Debug, PartialEq)]
pub struct CalendarLeadFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_ids: String,
    pub from: String,
    pub to: String,
    pub mode: CalendarLeadFactsMode,
    pub user_id: String,
    pub person_id: Option<String>,
    pub search: String,
    pub limit: i64,
}

/// Validate the bounded wire facts. The Company match against the actor
/// is the application's check; everything here is shape only.
pub fn validate_calendar_lead_facts(facts: &CalendarLeadFacts) -> Result<(), BusinessError> {
    if !valid_id(&facts.company_id)
        || !valid_optional_id(facts.branch_id.as_deref())
        || !valid_optional_id(facts.department_id.as_deref())
        || facts.scope_ids.is_empty()
        || !valid_text(&facts.scope_ids, SCOPES_LIMIT)
        || !valid_id(&facts.from)
        || !valid_id(&facts.to)
        || !valid_id(&facts.user_id)
        || !valid_optional_id(facts.person_id.as_deref())
        || !valid_text(&facts.search, TEXT_LIMIT)
        || !(0..=LIMIT_CEILING).contains(&facts.limit)
    {
        return Err(request_invalid());
    }
    Ok(())
}

/// One calendar lead row. Field names and JSON types match the retired
/// TypeScript projection exactly.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CalendarLeadFactsRow {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub status: String,
    pub version: i64,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub owner_name: Option<String>,
}

impl CalendarLeadFactsRow {
    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.id)
            || !valid_text(&self.title, TEXT_LIMIT)
            || !valid_id(&self.due_date)
            || !valid_id(&self.status)
            || self.version < 0
            || !valid_id(&self.branch_id)
            || !valid_optional_id(self.department_id.as_deref())
            || self
                .owner_name
                .as_deref()
                .is_some_and(|value| !valid_text(value, TEXT_LIMIT))
        {
            return Err(source_invalid());
        }
        Ok(())
    }
}

/// Validate every owner row and the SQL `LIMIT` bound before
/// presentation.
pub fn validate_calendar_lead_facts_rows(
    facts: &CalendarLeadFacts,
    rows: Vec<CalendarLeadFactsRow>,
) -> Result<Vec<CalendarLeadFactsRow>, BusinessError> {
    if rows.len() as i64 > facts.limit {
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

    fn actor(purchase_enforced: bool, permissions: &[&str]) -> CalendarLeadFactsActor {
        CalendarLeadFactsActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            purchase_enforced,
            assignment_id: "assignment-1".to_owned(),
            role: "sales_manager".to_owned(),
            expires_at: 500,
        }
    }

    fn facts() -> CalendarLeadFacts {
        CalendarLeadFacts {
            company_id: "company".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            scope_ids: "[\"company\"]".to_owned(),
            from: "2026-01-01".to_owned(),
            to: "2026-02-01".to_owned(),
            mode: CalendarLeadFactsMode::Mine,
            user_id: "user-1".to_owned(),
            person_id: None,
            search: String::new(),
            limit: 50,
        }
    }

    fn row() -> CalendarLeadFactsRow {
        CalendarLeadFactsRow {
            id: "lead-1".to_owned(),
            title: "Lead".to_owned(),
            due_date: "2026-01-15".to_owned(),
            status: "open".to_owned(),
            version: 1,
            branch_id: "branch-1".to_owned(),
            department_id: None,
            owner_name: Some("Owner".to_owned()),
        }
    }

    #[test]
    fn tier_mirrors_the_retired_purchase_dispatch() {
        assert_eq!(actor(false, &[]).tier(), CalendarLeadFactsTier::Unenforced);
        assert_eq!(
            actor(false, &["commerce.read"]).tier(),
            CalendarLeadFactsTier::Unenforced
        );
        assert_eq!(
            actor(true, &["commerce.read"]).tier(),
            CalendarLeadFactsTier::Scoped
        );
        assert_eq!(actor(true, &[]).tier(), CalendarLeadFactsTier::Denied);
    }

    #[test]
    fn facts_validation_accepts_the_bounded_query_and_rejects_the_rest() {
        assert!(validate_calendar_lead_facts(&facts()).is_ok());
        let mut bad = facts();
        bad.limit = -1;
        assert!(validate_calendar_lead_facts(&bad).is_err());
        let mut bad = facts();
        bad.scope_ids = "x".repeat(SCOPES_LIMIT + 1);
        assert!(validate_calendar_lead_facts(&bad).is_err());
        let mut bad = facts();
        bad.search = "line\nbreak".to_owned();
        assert!(validate_calendar_lead_facts(&bad).is_err());
        assert!(CalendarLeadFactsMode::parse("team").is_ok());
        assert!(CalendarLeadFactsMode::parse("all").is_err());
    }

    #[test]
    fn rows_are_validated_against_shape_and_limit() {
        assert_eq!(validate_calendar_lead_facts_rows(&facts(), vec![row()]).map(|rows| rows.len()), Ok(1));
        let mut over = facts();
        over.limit = 0;
        assert!(validate_calendar_lead_facts_rows(&over, vec![row()]).is_err());
        let mut invalid = row();
        invalid.version = -1;
        assert!(validate_calendar_lead_facts_rows(&facts(), vec![invalid]).is_err());
    }

    #[test]
    fn expired_actor_fails_closed() {
        let expired = actor(true, &["commerce.read"]);
        assert!(expired.require_live(TimestampMillis::new(500)).is_err());
        assert!(expired.require_live(TimestampMillis::new(100)).is_ok());
    }
}
