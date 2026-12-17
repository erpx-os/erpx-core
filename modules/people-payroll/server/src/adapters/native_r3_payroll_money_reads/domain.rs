//! Pure types, access decisions and error mapping for the native R3 payroll
//! money reads. No `sqlx`, no `axum`, no I/O: PostgreSQL execution lives in
//! `postgres`, transport in `http`.
//!
//! The access decisions mirror the retained TypeScript applications:
//! `payroll-payslips.ts` `currentAccess`, `people-payroll.ts`
//! `payrollAdvancePage`, and `payroll-recoveries.ts` `payrollRecoveryPage`.
//! The live grant re-checks (`activeGrant`, `readCurrentPermissionEffect`)
//! are identity-access reads that stay with composition; this slice trusts
//! the gateway-injected context headers exactly like the sibling R3 slices.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};

/// Gateway-injected work context for one money read (mirrors the R3 slices).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl MoneyActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn company_scoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
}

/// One row of `listPayslips` after the retained mapping. Field order is the
/// TypeScript object order and is pinned by the HTTP payload test.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PayslipListItem {
    pub id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    #[serde(rename = "runRevision")]
    pub run_revision: i64,
    #[serde(rename = "payDate")]
    pub pay_date: String,
    pub currency: String,
    #[serde(rename = "grossMinor")]
    pub gross_minor: i64,
    #[serde(rename = "deductionsMinor")]
    pub deductions_minor: i64,
    #[serde(rename = "netMinor")]
    pub net_minor: i64,
    #[serde(rename = "sourceDigest")]
    pub source_digest: String,
    pub checksum: String,
    #[serde(rename = "issuedAt")]
    pub issued_at: i64,
    #[serde(rename = "employeeName")]
    pub employee_name: String,
}

/// Payment projection joined into `getPayslip`; keys stay snake_case because
/// the retained route returns the driver row unchanged.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PayslipPayment {
    pub status: String,
    pub settled_at: Option<String>,
    pub batch_status: String,
}

/// `getPayslip` body: `{id, checksum, snapshot, payment}`.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct PayslipDetail {
    pub id: String,
    pub checksum: String,
    pub snapshot: serde_json::Value,
    pub payment: Option<PayslipPayment>,
}

/// Retained recovery policy (`domain/payroll-recoveries.ts`), byte-pinned.
pub const RECOVERY_POLICY_JSON: &str = r#"{"version":"TH-recovery-2026-10-03-r1","observedOn":"2026-10-03","effectiveFrom":"2026-01-01","effectiveTo":"2026-12-31","currency":"THB","individualDeductionBps":1000,"aggregateNonStatutoryDeductionBps":2000,"requireSpecificEmployeeAgreement":true,"requireIndependentLawfulBasisReview":true,"automaticTaxRefund":false,"automaticContributionRefund":false,"sources":[{"url":"https://www.mol.go.th/wp-content/uploads/sites/2/1998/01/Labour_Protection_Act_BE2541.pdf","sections":"76–77","page":26,"evidenceKind":"official-web-PDF-text-observed; raw PDF bytes unavailable to direct network client"},{"url":"https://ratchakitcha.soc.go.th/documents/89818.pdf","sha256":"fc778c72608f6cf31dbc160d328653f7611e5f814f01c3c8e2c8750b010f662b","evidenceKind":"Gazette amendment 9/2568 downloaded and visually reviewed; amendments do not alter sections 76–77"}]}"#;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_MONEY_READS_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_MONEY_READS_UNAVAILABLE",
        "The native People Payroll money-read service is unavailable.",
    )
}

pub fn payslip_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYSLIP_NOT_FOUND",
        "The retained employee payslip was not found.",
    )
}

pub fn payslip_checksum_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYSLIP_EXPORT_CHECKSUM_INVALID",
        "The retained payslip bytes failed their issued checksum.",
    )
}

pub fn advance_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAYROLL_ADVANCE_READ_FORBIDDEN",
        "Payroll advance access is not available for this role.",
    )
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn recovery_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYROLL_RECOVERY_NOT_FOUND",
        "Your retained specific recovery agreement is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_MONEY_READS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Mirrors `currentAccess`: company-scoped `payroll.read` widens only when
/// `own_only` is false; otherwise `self.requests` is required and reads are
/// own-only. Denial is the retained 404, never a 403.
pub fn payslip_broad(actor: &MoneyActor, own_only: bool) -> Result<bool, BusinessError> {
    let broad_permission = !own_only && actor.has("payroll.read") && actor.company_scoped();
    let needed = if broad_permission {
        "payroll.read"
    } else {
        "self.requests"
    };
    if !actor.has(needed) {
        return Err(payslip_not_found());
    }
    Ok(broad_permission)
}

/// Mirrors `payrollAdvancePage`: `payroll.read` is privileged (no scope
/// condition); otherwise `self.requests` scopes to the actor's own rows.
pub fn advance_privileged(actor: &MoneyActor) -> Result<bool, BusinessError> {
    if actor.has("payroll.read") {
        Ok(true)
    } else if actor.has("self.requests") {
        Ok(false)
    } else {
        Err(advance_forbidden())
    }
}

/// Mirrors `payrollRecoveryPage`: broad needs `payroll.read` or
/// `finance.approve` at Company scope; the checked permission follows the
/// retained selection, otherwise `self.requests` with own rows.
pub fn recovery_broad(actor: &MoneyActor) -> Result<bool, BusinessError> {
    let broad =
        (actor.has("payroll.read") || actor.has("finance.approve")) && actor.company_scoped();
    let needed = if broad {
        if actor.has("payroll.read") {
            "payroll.read"
        } else {
            "finance.approve"
        }
    } else {
        "self.requests"
    };
    if !actor.has(needed) {
        return Err(permission_required());
    }
    Ok(broad)
}

/// Bounded identity validation (same rule as the sibling R3 slices). Values
/// travel only as bind parameters; this rejects anything SQL-shaped.
pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// Holding slugs are lowercase path segments only.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str], branch: Option<&str>) -> MoneyActor {
        MoneyActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "payroll".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            branch_id: branch.map(str::to_owned),
            department_id: None,
        }
    }

    #[test]
    fn company_identity_is_bounded() {
        assert!(valid_id("acme-co"));
        assert!(valid_id("comp_1.acme:worker"));
        assert!(!valid_id(""));
        assert!(!valid_id("a b"));
        assert!(!valid_id("x'; DROP TABLE hr_issued_payslips --"));
        assert!(valid_slug("north-star_1"));
        assert!(!valid_slug("Acme"));
    }

    #[test]
    fn payslip_access_mirrors_current_access() {
        // Own-only list always needs self.requests and stays own-scoped.
        assert!(payslip_broad(&actor(&["payroll.read"], None), true).is_err());
        assert_eq!(
            payslip_broad(&actor(&["self.requests"], None), true).unwrap(),
            false
        );
        // Detail path (own_only=false): Company payroll.read widens.
        assert_eq!(
            payslip_broad(&actor(&["payroll.read"], None), false).unwrap(),
            true
        );
        // Branch-scoped payroll.read falls back to own-only self.requests.
        assert_eq!(
            payslip_broad(
                &actor(&["payroll.read", "self.requests"], Some("br-1")),
                false
            )
            .unwrap(),
            false
        );
        assert!(
            payslip_broad(&actor(&["payroll.read"], Some("br-1")), false)
                .unwrap_err()
                .code
                == "PAYSLIP_NOT_FOUND"
        );
    }

    #[test]
    fn advance_and_recovery_access_mirror_retained_pages() {
        assert_eq!(
            advance_privileged(&actor(&["payroll.read"], Some("br-1"))).unwrap(),
            true
        );
        assert_eq!(
            advance_privileged(&actor(&["self.requests"], None)).unwrap(),
            false
        );
        assert_eq!(
            advance_privileged(&actor(&["people.view"], None))
                .unwrap_err()
                .code,
            "PAYROLL_ADVANCE_READ_FORBIDDEN"
        );
        assert_eq!(
            recovery_broad(&actor(&["finance.approve"], None)).unwrap(),
            true
        );
        assert_eq!(
            recovery_broad(&actor(&["payroll.read"], Some("br-1")))
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            recovery_broad(&actor(&["payroll.read", "self.requests"], Some("br-1"))).unwrap(),
            false
        );
    }

    #[test]
    fn identity_bounds_count_unicode_scalars() {
        assert!(valid_id(&"a".repeat(200)));
        assert!(!valid_id(&"a".repeat(201)));
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(!valid_id(&"é".repeat(200)));
        assert!(!valid_slug(&"é".repeat(128)));
    }

    #[test]
    fn recovery_policy_is_the_retained_object() {
        let policy: serde_json::Value = serde_json::from_str(RECOVERY_POLICY_JSON).unwrap();
        assert_eq!(policy["version"], "TH-recovery-2026-10-03-r1");
        assert_eq!(policy["individualDeductionBps"], 1000);
        assert_eq!(policy["sources"][0]["sections"], "76–77");
    }
}
