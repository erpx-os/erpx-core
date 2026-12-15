//! Pure types, access decisions and error mapping for the native R3 payroll
//! tail reads. No `sqlx`, no `axum`, no I/O: PostgreSQL execution lives in
//! `postgres`, transport in `http`.
//!
//! The access decisions and obligation assembly mirror the retained
//! TypeScript applications: `payroll-statutory.ts` `thaiPayrollConfiguration`
//! and `companyScope`, `people-payroll.ts` `payrollPostingOptions`,
//! `payrollCostAssignments`, `getPayrollSchedule` (in `payroll-readiness.ts`),
//! `getPayrollReviewFile`, `getPaymentFile`, `peopleSummary` (scope triple,
//! runs visibility, `canManagePeople`), and `payroll-remittance.ts`
//! `getPayrollLiabilities`/`obligation`. The live grant re-checks
//! (`authorize`) are identity-access reads that stay with composition; this
//! slice trusts the gateway-injected context headers exactly like the
//! sibling R3 slices.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};

/// Gateway-injected work context for one tail read (mirrors the R3 slices).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TailActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl TailActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn company_scoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
}

/// Retained `authorize(actor, permission)` denial.
pub fn require_permission(actor: &TailActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// `scopeRead` bind triple (`adapters/people-payroll.ts:444-447`): company,
/// the narrowest scope kind, and that scope's id (department wins over
/// branch, branch over company).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SummaryScope {
    pub company_id: String,
    pub kind: &'static str,
    pub id: String,
}

pub fn summary_scope(actor: &TailActor) -> SummaryScope {
    let (kind, id) = if let Some(department) = &actor.department_id {
        ("department", department.clone())
    } else if let Some(branch) = &actor.branch_id {
        ("branch", branch.clone())
    } else {
        ("company", actor.company_id.clone())
    };
    SummaryScope {
        company_id: actor.company_id.clone(),
        kind,
        id,
    }
}

/// `canManagePeople` (`domain/people-directory.ts:33-35`).
pub fn can_manage_people(actor: &TailActor) -> bool {
    actor.has("people.manage")
}

/// Open payroll runs are counted only for a company-scoped actor holding
/// `payroll.read` (`application/people-payroll.ts:706`). The retained
/// wrapper additionally strips `payroll.read` when `people.payroll`
/// history is not purchased; like the sibling tail reads this slice omits
/// the purchase port and trusts the gateway permissions.
pub fn summary_runs_visible(actor: &TailActor) -> bool {
    actor.company_scoped() && actor.has("payroll.read")
}

/// `peopleSummary` result; field order is the retained object order
/// (`application/people-payroll.ts:709`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct SummaryDto {
    pub people: i64,
    pub active: i64,
    pub contractors: i64,
    #[serde(rename = "payrollRuns")]
    pub payroll_runs: i64,
    #[serde(rename = "pendingLeave")]
    pub pending_leave: i64,
}

/// Retained company-scope gate; the message differs per retained endpoint.
pub fn require_company_scope(
    actor: &TailActor,
    message: &'static str,
) -> Result<(), BusinessError> {
    if actor.company_scoped() {
        Ok(())
    } else {
        Err(company_scope_required(message))
    }
}

/// `getPayrollSchedule` result; field order is the retained object order.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ScheduleDto {
    pub id: String,
    pub frequency: String,
    pub timezone: String,
    pub currency: String,
    pub enabled: bool,
    #[serde(rename = "payDelayDays")]
    pub pay_delay_days: i64,
    #[serde(rename = "anchorDate")]
    pub anchor_date: Option<String>,
    pub version: i64,
}

/// Posted payroll run joined to its accrual journal (`PostedRun`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostedRun {
    pub id: String,
    pub version: i64,
    pub currency: String,
    pub period_end: String,
    pub chart_id: String,
    pub journal_id: String,
}

/// One statutory obligation (`Obligation`); field order is retained.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Obligation {
    pub kind: String,
    #[serde(rename = "accountId")]
    pub account_id: Option<String>,
    #[serde(rename = "accruedMinor")]
    pub accrued_minor: i64,
    #[serde(rename = "remittedMinor")]
    pub remitted_minor: i64,
    #[serde(rename = "outstandingMinor")]
    pub outstanding_minor: i64,
}

/// Retained remittance kinds and journal descriptions (domain order).
pub const LIABILITY_KINDS: [(&str, &str); 2] = [
    ("withholding_tax", "Payroll tax"),
    ("social_security", "Payroll social security"),
];

const MAX_SAFE_MINOR: i64 = 9_007_199_254_740_991;

/// Mirrors `obligation` in `payroll-remittance.ts`: at most one nonnegative
/// credit row per journal description, safe-integer totals, nonnegative
/// outstanding balance.
pub fn obligation(
    kind: &str,
    credits: &[(String, i64)],
    remitted_minor: i64,
) -> Result<Obligation, BusinessError> {
    if credits.len() > 1 || credits.iter().any(|(_, amount)| *amount < 0) {
        return Err(liability_ambiguous());
    }
    let accrued_minor = credits.first().map(|(_, amount)| *amount).unwrap_or(0);
    let outstanding_minor = accrued_minor - remitted_minor;
    let safe = [accrued_minor, remitted_minor, outstanding_minor]
        .iter()
        .all(|value| value.unsigned_abs() <= MAX_SAFE_MINOR as u64);
    if !safe || outstanding_minor < 0 {
        return Err(liability_invalid());
    }
    Ok(Obligation {
        kind: kind.to_owned(),
        account_id: credits.first().map(|(account, _)| account.clone()),
        accrued_minor,
        remitted_minor,
        outstanding_minor,
    })
}

/// Retained Thai payroll pack (`thai-payroll-pack.ts` in people-payroll-ui),
/// byte-pinned in retained field order.
pub const THAI_PACK_JSON: &str = r#"{"adapter":"thai-payroll-v1","calculationScope":"monthly-section40(1)-section33","certified":false,"rules":{"countryCode":"TH","currency":"THB","version":"TH-2026-10-02-r1","effectiveFrom":"2026-01-01","effectiveTo":"2026-12-31","standardExpenseRateBps":5000,"standardExpenseCapMinor":10000000,"taxBands":[{"upToMinor":15000000,"rateBps":0},{"upToMinor":30000000,"rateBps":500},{"upToMinor":50000000,"rateBps":1000},{"upToMinor":75000000,"rateBps":1500},{"upToMinor":100000000,"rateBps":2000},{"upToMinor":200000000,"rateBps":2500},{"upToMinor":500000000,"rateBps":3000},{"upToMinor":null,"rateBps":3500}],"socialSecurity":{"employeeRateBps":500,"employerRateBps":500,"minimumWageBaseMinor":165000,"maximumWageBaseMinor":1750000,"roundingUnitMinor":100}},"sources":[{"kind":"withholding_method","url":"https://www.rd.go.th/3558.html","sha256":"541cd5d79114c346ddfd5ffebd8baf3d1745e7da061e366de30297177948bb8a"},{"kind":"employment_expense","url":"https://www.rd.go.th/5937.html","sha256":"7c4b70b52f97b39e371284cdfdcab9f75b56a44b27cadd549bdf9934221e882a"},{"kind":"tax_bands","url":"https://www.rd.go.th/5938.html","sha256":"5ec38d0dbbb7ee5d226ad1a7422aa14ff603dcf29dfc566e47e48bd04bc0a3b4"},{"kind":"sso_wage_base","url":"https://ratchakitcha.soc.go.th/documents/98728.pdf","sha256":"529c7de6cbf8697e4777e1489639b60833131abece6f9bb7e7778c6ad3f6b07b"}]}"#;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_TAIL_READS_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_TAIL_READS_UNAVAILABLE",
        "The native People Payroll tail-read service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_TAIL_READS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn company_scope_required(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_PAYROLL_SCOPE_REQUIRED",
        message,
    )
}

pub fn engagement_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ENGAGEMENT_NOT_FOUND",
        "Engagement not found.",
    )
}

pub fn pay_group_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAY_GROUP_NOT_FOUND",
        "Pay group not found.",
    )
}

pub fn review_export_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYROLL_REVIEW_EXPORT_NOT_FOUND",
        "Payroll review export not found.",
    )
}

pub fn review_export_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYROLL_REVIEW_EXPORT_UNAVAILABLE",
        "Payroll review export is temporarily unavailable.",
    )
}

pub fn payment_file_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYMENT_FILE_NOT_FOUND",
        "Payment export is not available.",
    )
}

pub fn payment_file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYMENT_FILE_UNAVAILABLE",
        "Payment export is temporarily unavailable.",
    )
}

pub fn revision_required() -> BusinessError {
    BusinessError::invalid("REVISION_REQUIRED", "Choose a payroll revision.")
}

pub fn posting_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYROLL_POSTING_MISSING",
        "A posted payroll accrual is required before remitting statutory liabilities.",
    )
}

pub fn liability_ambiguous() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYROLL_LIABILITY_AMBIGUOUS",
        "The statutory liability must have one account and a nonnegative posted balance.",
    )
}

pub fn liability_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYROLL_LIABILITY_INVALID",
        "Statutory liability totals need Finance review.",
    )
}

/// Bounded identity validation (same rule as the sibling R3 slices). Values
/// travel only as bind parameters; this rejects anything SQL-shaped.
pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// Holding slugs are lowercase path segments only.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str], branch: Option<&str>) -> TailActor {
        TailActor {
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
        assert!(!valid_id(""));
        assert!(!valid_id("a b"));
        assert!(!valid_id("x'; DROP TABLE hr_pay_groups --"));
        assert!(valid_slug("north-star_1"));
        assert!(!valid_slug("Acme"));
    }

    #[test]
    fn permission_and_scope_gates_carry_retained_codes() {
        let scoped = actor(&["payroll.read"], Some("br-1"));
        assert!(require_permission(&scoped, "payroll.read").is_ok());
        assert_eq!(
            require_permission(&scoped, "finance.pay").unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
        let denied = require_company_scope(
            &scoped,
            "Company-wide payroll requires a holding-level assignment.",
        )
        .unwrap_err();
        assert_eq!(denied.code, "COMPANY_PAYROLL_SCOPE_REQUIRED");
        assert_eq!(
            denied.message,
            "Company-wide payroll requires a holding-level assignment."
        );
        assert!(require_company_scope(&actor(&[], None), "x").is_ok());
    }

    #[test]
    fn obligation_mirrors_retained_assembly() {
        let one = obligation("withholding_tax", &[("acct-1".into(), 1000)], 250).unwrap();
        assert_eq!(one.account_id.as_deref(), Some("acct-1"));
        assert_eq!(one.outstanding_minor, 750);
        let none = obligation("social_security", &[], 0).unwrap();
        assert_eq!(none.account_id, None);
        assert_eq!(none.accrued_minor, 0);
        // Two credit rows or a negative row are ambiguous, never summed.
        assert_eq!(
            obligation("withholding_tax", &[("a".into(), 1), ("b".into(), 2)], 0)
                .unwrap_err()
                .code,
            "PAYROLL_LIABILITY_AMBIGUOUS"
        );
        assert_eq!(
            obligation("withholding_tax", &[("a".into(), -1)], 0)
                .unwrap_err()
                .code,
            "PAYROLL_LIABILITY_AMBIGUOUS"
        );
        // Over-remitted balance is invalid.
        assert_eq!(
            obligation("withholding_tax", &[("a".into(), 10)], 11)
                .unwrap_err()
                .code,
            "PAYROLL_LIABILITY_INVALID"
        );
        let body = serde_json::to_string(&one).unwrap();
        assert_eq!(
            body,
            r#"{"kind":"withholding_tax","accountId":"acct-1","accruedMinor":1000,"remittedMinor":250,"outstandingMinor":750}"#
        );
    }

    #[test]
    fn thai_pack_is_the_retained_object() {
        let pack: serde_json::Value = serde_json::from_str(THAI_PACK_JSON).unwrap();
        assert_eq!(pack["adapter"], "thai-payroll-v1");
        assert_eq!(pack["rules"]["version"], "TH-2026-10-02-r1");
        assert_eq!(
            pack["rules"]["taxBands"][7]["upToMinor"],
            serde_json::Value::Null
        );
        assert_eq!(pack["sources"][0]["kind"], "withholding_method");
    }

    #[test]
    fn summary_scope_mirrors_retained_scope_read() {
        let company = actor(&[], None);
        let scope = summary_scope(&company);
        assert_eq!(scope.company_id, "acme-co");
        assert_eq!(scope.kind, "company");
        assert_eq!(scope.id, "acme-co");

        let branch = actor(&[], Some("br-1"));
        let scope = summary_scope(&branch);
        assert_eq!(scope.kind, "branch");
        assert_eq!(scope.id, "br-1");

        let mut both = actor(&[], Some("br-1"));
        both.department_id = Some("dept-1".into());
        let scope = summary_scope(&both);
        assert_eq!(scope.kind, "department");
        assert_eq!(scope.id, "dept-1");
    }

    #[test]
    fn summary_gates_mirror_retained_application() {
        let company = actor(&["payroll.read", "people.manage"], None);
        assert!(can_manage_people(&company));
        assert!(summary_runs_visible(&company));

        let plain = actor(&["people.view"], None);
        assert!(!can_manage_people(&plain));
        assert!(!summary_runs_visible(&plain));

        // Branch- or department-scoped actors never see the runs count,
        // even with payroll.read.
        let branch = actor(&["payroll.read", "people.manage"], Some("br-1"));
        assert!(can_manage_people(&branch));
        assert!(!summary_runs_visible(&branch));
        let mut department = actor(&["payroll.read"], None);
        department.department_id = Some("dept-1".into());
        assert!(!summary_runs_visible(&department));
    }

    #[test]
    fn summary_field_order_is_retained() {
        let dto = SummaryDto {
            people: 10,
            active: 7,
            contractors: 3,
            payroll_runs: 5,
            pending_leave: 9,
        };
        assert_eq!(
            serde_json::to_string(&dto).unwrap(),
            r#"{"people":10,"active":7,"contractors":3,"payrollRuns":5,"pendingLeave":9}"#
        );
    }

    #[test]
    fn schedule_field_order_is_retained() {
        let schedule = ScheduleDto {
            id: "group-1".into(),
            frequency: "monthly".into(),
            timezone: "Asia/Bangkok".into(),
            currency: "THB".into(),
            enabled: true,
            pay_delay_days: 5,
            anchor_date: None,
            version: 3,
        };
        assert_eq!(
            serde_json::to_string(&schedule).unwrap(),
            r#"{"id":"group-1","frequency":"monthly","timezone":"Asia/Bangkok","currency":"THB","enabled":true,"payDelayDays":5,"anchorDate":null,"version":3}"#
        );
    }
}
