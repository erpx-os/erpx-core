//! Pure types, validation and invariants for the native release-acceptance
//! reads. The TypeScript authority was the repository read family in
//! `adapters/release-acceptance.ts` (`inputFacts`, `row`, `latest`, `reviews`,
//! `evidenceRow`) plus the finance attachment owner read in
//! `adapters/attachments-finance-facts.ts` (`readOwner10`). No SQL and no
//! transport live in this module.

use crate::adapters::release_predicate::ReleaseScopeVersion;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;

pub const MAX_COMPANY: usize = 200;
pub const MAX_ID: usize = 200;
pub const MAX_SLUG: usize = 128;
pub const MAX_REVIEWS: usize = 512;
pub const MAX_TEXT: usize = 16_384;

pub fn valid_company(value: &str) -> bool {
    valid_identifier(value, MAX_COMPANY)
}

pub fn valid_id(value: &str) -> bool {
    valid_identifier(value, MAX_ID)
}

fn valid_identifier(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_SLUG
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub fn valid_text(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= MAX_TEXT && !value.contains('\0')
}

/// The bounded read kinds transported on the one private route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleaseAcceptanceReadKind {
    InputFacts,
    Row,
    Latest,
    Reviews,
    EvidenceRow,
    FinanceOwner,
}

impl ReleaseAcceptanceReadKind {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "input-facts" => Ok(Self::InputFacts),
            "row" => Ok(Self::Row),
            "latest" => Ok(Self::Latest),
            "reviews" => Ok(Self::Reviews),
            "evidence-row" => Ok(Self::EvidenceRow),
            "finance-owner" => Ok(Self::FinanceOwner),
            _ => Err(request_invalid()),
        }
    }
}

/// Release scopes use the exact catalogue version strings the TypeScript
/// repository received; anything else is a malformed private request.
pub fn parse_scope(value: &str) -> Result<ReleaseScopeVersion, BusinessError> {
    match value {
        "thai-hotel-v1-crm-analytics" => Ok(ReleaseScopeVersion::Production),
        "legal-th-operations-v1" => Ok(ReleaseScopeVersion::Legal),
        _ => Err(request_invalid()),
    }
}

#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct RevisionFact {
    pub revision: i64,
}

#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct SetupFact {
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct BranchesFact {
    pub count: i64,
}

#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct CurrencyFact {
    pub compatible: bool,
}

/// Mirrors the retained TypeScript `inputFacts` result shape field for field.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct ReleaseInputFacts {
    pub revision: Option<RevisionFact>,
    pub setup: Option<SetupFact>,
    pub branches: Option<BranchesFact>,
    pub currency: Option<CurrencyFact>,
}

/// Mirrors the retained TypeScript `ReleaseRow` shape field for field.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct ReleaseRow {
    pub id: String,
    pub company_id: String,
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub evidence_sha256: String,
    pub evidence_json: String,
    pub requested_by: String,
    pub version: i64,
    pub revoked_at: Option<i64>,
    pub reason: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Mirrors the retained TypeScript `ReviewRow` shape field for field.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct ReleaseReviewRow {
    pub criterion_id: String,
    pub state: String,
    pub reviewer_id: String,
    pub reason: String,
    pub reviewed_at: i64,
    pub authority_current: bool,
}

#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct ReleaseEvidenceRow {
    pub version: i64,
    pub revoked_at: Option<i64>,
}

/// Mirrors the files-server `Row` projection of the finance attachment read.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct FinanceOwnerRow {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLATFORM_RELEASE_ACCEPTANCE_READ_REQUEST_INVALID",
        "Use one bounded Platform release-acceptance read.",
    )
}

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_RELEASE_ACCEPTANCE_READ_SOURCE_INVALID",
        "The current Platform release-acceptance source is invalid.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_RELEASE_ACCEPTANCE_READ_UNAVAILABLE",
        "The native Platform release-acceptance read is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_scopes_are_exact() {
        for (raw, kind) in [
            ("input-facts", ReleaseAcceptanceReadKind::InputFacts),
            ("row", ReleaseAcceptanceReadKind::Row),
            ("latest", ReleaseAcceptanceReadKind::Latest),
            ("reviews", ReleaseAcceptanceReadKind::Reviews),
            ("evidence-row", ReleaseAcceptanceReadKind::EvidenceRow),
            ("finance-owner", ReleaseAcceptanceReadKind::FinanceOwner),
        ] {
            assert_eq!(ReleaseAcceptanceReadKind::parse(raw).unwrap(), kind);
        }
        assert!(ReleaseAcceptanceReadKind::parse("row;drop").is_err());
        assert!(ReleaseAcceptanceReadKind::parse("").is_err());
        assert_eq!(
            parse_scope("thai-hotel-v1-crm-analytics").unwrap(),
            ReleaseScopeVersion::Production
        );
        assert_eq!(
            parse_scope("legal-th-operations-v1").unwrap(),
            ReleaseScopeVersion::Legal
        );
        assert!(parse_scope("other").is_err());
    }

    #[test]
    fn identifiers_are_bounded() {
        assert!(valid_company("company-001"));
        assert!(valid_id("release:001"));
        assert!(!valid_company(""));
        assert!(!valid_company("x'. DROP"));
        assert!(!valid_id(&"x".repeat(MAX_ID + 1)));
        assert!(valid_slug("acme-1"));
        assert!(!valid_slug("ACME"));
        assert!(valid_text("evidence"));
        assert!(!valid_text("a\0b"));
        assert!(valid_text(&"ก".repeat(MAX_TEXT)));
        assert!(!valid_text(&"ก".repeat(MAX_TEXT + 1)));
        assert!(valid_text(&"😀".repeat(MAX_TEXT)));
    }
}
