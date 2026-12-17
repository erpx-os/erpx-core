use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub email: String,
    pub job_title: String,
    pub branch: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub state: String,
    pub net_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPage {
    pub items: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPage {
    pub items: Vec<Run>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveBalance {
    pub id: String,
    pub code: String,
    pub name: String,
    pub tracked: bool,
    pub available: f64,
    pub reserved: f64,
    pub used: f64,
    pub accrued: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveItem {
    pub id: String,
    pub number: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub units: Option<f64>,
    pub days: i64,
    pub state: String,
    pub leave_type_name: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveHoliday {
    pub date: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveSummary {
    pub setup_required: bool,
    pub setup_message: Option<String>,
    pub policy_id: Option<String>,
    pub policy_name: String,
    pub policy_version: i64,
    pub balances: Vec<LeaveBalance>,
    pub upcoming: Vec<LeaveItem>,
    pub pending: Vec<LeaveItem>,
    pub history: Vec<LeaveItem>,
    pub holidays: Vec<LeaveHoliday>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeavePreviewRequest {
    pub leave_type_id: String,
    pub start_date: String,
    pub end_date: String,
    pub start_segment: String,
    pub end_segment: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveDay {
    pub date: String,
    pub segment: String,
    pub units: f64,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveAccount {
    pub year: i64,
    pub units: f64,
    pub available: f64,
    pub reserved: f64,
    pub used: f64,
    pub accrued: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveApprover {
    pub stage: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeavePreview {
    pub units: f64,
    pub days: Vec<LeaveDay>,
    pub accounts: Vec<LeaveAccount>,
    pub balance_before: Option<f64>,
    pub balance_after: Option<f64>,
    pub can_submit: bool,
    pub blockers: Vec<String>,
    pub evidence_required: bool,
    pub evidence_due_stage: String,
    pub evidence_note: String,
    pub evidence: Value,
    pub policy_id: String,
    pub policy_name: String,
    pub policy_version: i64,
    pub leave_type_id: String,
    pub leave_type_name: String,
    pub tracked: bool,
    pub approvers: Vec<LeaveApprover>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveCreate {
    pub leave_type_id: String,
    pub start_date: String,
    pub end_date: String,
    pub start_segment: String,
    pub end_segment: String,
    pub handover_note: String,
    pub days: i64,
    pub calculated_units: f64,
    pub policy_version_id: String,
    pub evidence: Value,
    pub submit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCreated {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveDetail {
    pub id: String,
    pub number: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub units: Option<f64>,
    pub days: i64,
    pub state: String,
    pub cancellation_state: Option<String>,
    pub decision_note: Option<String>,
    pub version: i64,
    pub permitted_actions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCancel {
    pub id: String,
    pub reason: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCancelled {
    pub id: String,
    pub state: String,
    pub cancellation_state: Option<String>,
    pub version: i64,
}

pub const LEAVE_DECIDE_ACTIONS: [&str; 6] = [
    "approve",
    "reject",
    "override_approve",
    "override_reject",
    "approve_cancellation",
    "reject_cancellation",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCommand {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCommanded {
    pub id: String,
    pub state: String,
    pub cancellation_state: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeDetails {
    pub mode: String,
    pub start_local: String,
    pub end_local: String,
    pub timezone: String,
    pub break_minutes: i64,
    pub reason: String,
    pub late_explanation: String,
    pub roster_shift_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeItem {
    pub id: String,
    pub state: String,
    pub minutes: i64,
    pub version: i64,
    pub details: OvertimeDetails,
    pub decision_note: String,
    pub permitted_actions: Vec<String>,
    pub can_decide: bool,
    pub can_override: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimePage {
    pub items: Vec<OvertimeItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimePreviewRequest {
    pub details: OvertimeDetails,
    pub actual: bool,
    pub id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeReviewer {
    pub stage: String,
    pub user_id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OvertimePreview {
    pub details: OvertimeDetails,
    pub starts_at: i64,
    pub ends_at: i64,
    pub minutes: i64,
    pub hours: f64,
    pub blockers: Vec<String>,
    pub can_submit: bool,
    pub reviewers: Vec<OvertimeReviewer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCreated {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCommand {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub note: String,
    pub override_decision: bool,
    pub details: Option<OvertimeDetails>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCommanded {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileFields {
    pub name: String,
    pub email: String,
    pub work_email: String,
    pub phone: String,
    pub work_phone: String,
    pub job_title: String,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub end_date: String,
    pub level_name: String,
    pub engagement_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonProfile {
    pub person_id: String,
    pub engagement_id: String,
    pub tabs: Vec<String>,
    pub fields: Option<ProfileFields>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipItem {
    pub id: String,
    pub run_id: String,
    pub run_revision: i64,
    pub pay_date: String,
    pub currency: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub net_minor: i64,
    pub source_digest: String,
    pub checksum: String,
    pub issued_at: i64,
    pub employee_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipPage {
    pub items: Vec<PayslipItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipComponent {
    pub label: String,
    pub kind: String,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipDetail {
    pub id: String,
    pub checksum: String,
    pub company_name: String,
    pub employee_name: String,
    pub job_title: String,
    pub run_id: String,
    pub run_revision: i64,
    pub run_version: i64,
    pub run_mode: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub journal_id: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub net_minor: i64,
    pub statutory: bool,
    pub statutory_adapter_id: Option<String>,
    pub statutory_source_digest: Option<String>,
    pub source_digest: String,
    pub components: Vec<PayslipComponent>,
    pub payment_status: Option<String>,
    pub payment_settled_at: Option<String>,
    pub payment_batch_status: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitPlan {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub coverage_type: String,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub required_eligibility_code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitWindow {
    pub id: String,
    pub name: String,
    pub opens_on: String,
    pub closes_on: String,
    pub effective_on: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitDependent {
    pub id: String,
    pub person_id: String,
    pub name: String,
    pub relationship: String,
    pub birth_date: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitElection {
    pub id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub plan_id: String,
    pub plan_name: String,
    pub employee_name: String,
    pub plan_version: i64,
    pub window_id: String,
    pub window_version: i64,
    pub coverage_type: String,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub status: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BenefitWorkspace {
    pub actor_id: String,
    pub can_write: bool,
    pub can_review: bool,
    pub can_manage_documents: bool,
    pub work_context: String,
    pub plans: Vec<BenefitPlan>,
    pub windows: Vec<BenefitWindow>,
    pub dependents: Vec<BenefitDependent>,
    pub elections: Vec<BenefitElection>,
    pub purchase: Option<BenefitPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitDetailElection {
    pub id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub plan_id: String,
    pub plan_name: String,
    pub employee_name: String,
    pub plan_version: i64,
    pub plan_current_version: i64,
    pub plan_status: String,
    pub window_id: String,
    pub window_version: i64,
    pub coverage_type: String,
    pub dependent_ids: Vec<String>,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub status: String,
    pub created_by: String,
    pub submitted_by: Option<String>,
    pub provider_reference: Option<String>,
    pub acknowledged_by: Option<String>,
    pub released_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitEvent {
    pub id: String,
    pub election_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitPayrollInput {
    pub id: String,
    pub election_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub source_election_version: i64,
    pub status: String,
    pub released_by: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BenefitDetail {
    pub election: BenefitDetailElection,
    pub history: Vec<BenefitEvent>,
    pub payroll: Option<BenefitPayrollInput>,
    pub can_review: bool,
    pub can_manage_documents: bool,
    pub is_owner: bool,
    pub actor_id: String,
    pub can_write: bool,
    pub work_context: String,
    pub purchase: Option<BenefitPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeopleError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PeopleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeopleError::Unauthorized => write!(f, "unauthorized"),
            PeopleError::NotFound => write!(f, "not found"),
            PeopleError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PeopleError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PeopleError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PeopleError>> + Send + 'a>>;

pub trait PeoplePort: Send + Sync {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage>;
    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>>;
    fn get_person_profile<'a>(&'a self, _person_id: &'a str) -> Fut<'a, PersonProfile> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person profile is unavailable".into(),
            ))
        })
    }
    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage>;
    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>>;
    fn get_leave_summary<'a>(&'a self) -> Fut<'a, LeaveSummary> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave summary is unavailable".into(),
            ))
        })
    }
    fn preview_leave<'a>(&'a self, _req: &'a LeavePreviewRequest) -> Fut<'a, LeavePreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave preview is unavailable".into(),
            ))
        })
    }
    fn create_leave<'a>(&'a self, _req: &'a LeaveCreate, _key: &'a str) -> Fut<'a, LeaveCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave create is unavailable".into(),
            ))
        })
    }
    fn get_leave<'a>(&'a self, _id: &'a str) -> Fut<'a, LeaveDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave detail is unavailable".into(),
            ))
        })
    }
    fn cancel_leave<'a>(&'a self, _req: &'a LeaveCancel, _key: &'a str) -> Fut<'a, LeaveCancelled> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave cancel is unavailable".into(),
            ))
        })
    }
    fn decide_leave<'a>(
        &'a self,
        _req: &'a LeaveCommand,
        _key: &'a str,
    ) -> Fut<'a, LeaveCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave decision is unavailable".into(),
            ))
        })
    }
    fn list_overtime<'a>(&'a self) -> Fut<'a, OvertimePage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime list is unavailable".into(),
            ))
        })
    }
    fn get_overtime<'a>(&'a self, _id: &'a str) -> Fut<'a, OvertimeItem> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime detail is unavailable".into(),
            ))
        })
    }
    fn preview_overtime<'a>(
        &'a self,
        _req: &'a OvertimePreviewRequest,
    ) -> Fut<'a, OvertimePreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime preview is unavailable".into(),
            ))
        })
    }
    fn create_overtime<'a>(
        &'a self,
        _details: &'a OvertimeDetails,
        _key: &'a str,
    ) -> Fut<'a, OvertimeCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime create is unavailable".into(),
            ))
        })
    }
    fn command_overtime<'a>(
        &'a self,
        _req: &'a OvertimeCommand,
        _key: &'a str,
    ) -> Fut<'a, OvertimeCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime command is unavailable".into(),
            ))
        })
    }
    fn list_payslips<'a>(&'a self) -> Fut<'a, PayslipPage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payslip list is unavailable".into(),
            ))
        })
    }
    fn list_run_payslips<'a>(&'a self, _run_id: &'a str) -> Fut<'a, PayslipPage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "run payslip list is unavailable".into(),
            ))
        })
    }
    fn get_payslip<'a>(&'a self, _id: &'a str) -> Fut<'a, PayslipDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payslip detail is unavailable".into(),
            ))
        })
    }
    fn get_payslip_export<'a>(&'a self, _id: &'a str) -> Fut<'a, String> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payslip export is unavailable".into(),
            ))
        })
    }
    fn get_benefits<'a>(&'a self, _personal: bool) -> Fut<'a, BenefitWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "benefits workspace is unavailable".into(),
            ))
        })
    }
    fn get_benefit_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, BenefitDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "benefit detail is unavailable".into(),
            ))
        })
    }
}

pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let year: i32 = value[..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..].parse().unwrap_or(0);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    day >= 1 && day <= max
}

fn days_from_civil(date: &str) -> i64 {
    let mut year: i64 = date[..4].parse().unwrap_or(0);
    let month: i64 = date[5..7].parse().unwrap_or(0);
    let day: i64 = date[8..].parse().unwrap_or(0);
    if month <= 2 {
        year -= 1;
    }
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn date_span(start: &str, end: &str) -> Option<i64> {
    if !valid_date(start) || !valid_date(end) {
        return None;
    }
    Some(days_from_civil(end) - days_from_civil(start))
}

pub fn segment_ok(value: &str) -> bool {
    matches!(value, "full" | "first_half" | "second_half")
}

pub fn key_ok(key: &str) -> bool {
    valid_command_key(key)
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpPeoplePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpPeoplePort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
            out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
            if let Some(branch) = context.branch() {
                out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
            }
            if let Some(department) = context.department() {
                out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
            }
        }
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send_headers_with(&self, extra: &[(String, String)]) -> Vec<(String, String)> {
        let mut out = self.send_headers();
        out.retain(|(name, _)| {
            !extra
                .iter()
                .any(|(seen, _)| seen.eq_ignore_ascii_case(name))
        });
        out.extend(extra.iter().cloned());
        out
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        self.send_with(suffix, &[])
    }

    fn send_with(
        &self,
        suffix: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers_with(extra))
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, PeopleError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_with(
        &self,
        suffix: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, PeopleError> {
        self.send_with(suffix, extra)
            .map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, PeopleError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, PeopleError> {
        if self.slug.is_empty() {
            return Err(PeopleError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            if !key_ok(key) {
                return Err(PeopleError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        data_of(&reply.body)?;
        Ok(reply)
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), PeopleError> {
        if id.is_empty() {
            return Err(PeopleError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(PeopleError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn person_raw(&self, id: &str) -> Result<Option<Value>, PeopleError> {
        self.check_record(id, "person id is required")?;
        let suffix = format!("/people/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PERSON_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let raw = data
            .get("person")
            .ok_or_else(|| PeopleError::Unavailable("missing person".into()))?;
        Ok(Some(raw.clone()))
    }
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl FetchError {
    fn into_error(self) -> PeopleError {
        match self {
            FetchError::Transport(message) => PeopleError::Unavailable(message),
            FetchError::Invalid(message) => PeopleError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => PeopleError::Unauthorized,
                404 => PeopleError::NotFound,
                400 | 422 => PeopleError::Invalid(message),
                _ => PeopleError::Unavailable(message),
            },
        }
    }
}

fn id_of(row: &Value) -> Option<String> {
    let id = row.get("id")?.as_str()?;
    if id.is_empty() {
        None
    } else {
        Some(id.to_owned())
    }
}

fn req_str(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.as_str().map(str::to_owned)
}

fn opt_str(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => Some(String::new()),
        _ => None,
    }
}

fn net_of(row: &Value) -> Option<Option<i64>> {
    if let Some(value) = row.get("net_payable_minor") {
        match value {
            Value::Null => {}
            Value::Number(number) => return number.as_i64().map(Some),
            _ => return None,
        }
    }
    match row.get("totals_json") {
        Some(Value::Null) => {
            if row.get("net_payable_minor").is_some() {
                Some(None)
            } else {
                None
            }
        }
        Some(Value::String(text)) => {
            let totals: Value = serde_json::from_str(text).ok()?;
            if !totals.is_object() {
                return None;
            }
            match totals.get("net") {
                None => Some(None),
                Some(Value::Number(number)) => number.as_i64().map(Some),
                Some(_) => None,
            }
        }
        _ => None,
    }
}

fn person_list_of(row: &Value) -> Option<Person> {
    let legal = opt_str(row, "legal_name")?;
    let preferred = opt_str(row, "preferred_name")?;
    Some(Person {
        id: id_of(row)?,
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email")?,
        job_title: opt_str(row, "job_title")?,
        branch: opt_str(row, "branch_name")?,
        state: opt_str(row, "status")?,
    })
}

fn person_detail_of(row: &Value) -> Option<Person> {
    let id = id_of(row)?;
    if row.get("legal_name").is_none()
        && row.get("pay_group_id").is_some()
        && row.get("engagement_version").is_some()
        && row.get("currency").is_some()
    {
        return Some(Person {
            id,
            name: String::new(),
            email: String::new(),
            job_title: String::new(),
            branch: String::new(),
            state: String::new(),
        });
    }
    let legal = opt_str(row, "legal_name")?;
    let preferred = opt_str(row, "preferred_name")?;
    Some(Person {
        id,
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email")?,
        job_title: opt_str(row, "job_title")?,
        branch: opt_str(row, "branch_id")?,
        state: opt_str(row, "status")?,
    })
}

fn query_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn profile_fields_of(row: &Value) -> Option<ProfileFields> {
    let legal = opt_str(row, "legal_name")?;
    let preferred = opt_str(row, "preferred_name")?;
    Some(ProfileFields {
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email").unwrap_or_default(),
        work_email: opt_str(row, "work_email").unwrap_or_default(),
        phone: opt_str(row, "phone").unwrap_or_default(),
        work_phone: opt_str(row, "work_phone").unwrap_or_default(),
        job_title: opt_str(row, "job_title").unwrap_or_default(),
        worker_type: opt_str(row, "worker_type").unwrap_or_default(),
        employment_type: opt_str(row, "employment_type").unwrap_or_default(),
        start_date: opt_str(row, "start_date").unwrap_or_default(),
        end_date: opt_str(row, "end_date").unwrap_or_default(),
        level_name: opt_str(row, "level_name").unwrap_or_default(),
        engagement_status: opt_str(row, "engagement_status").unwrap_or_default(),
    })
}

fn person_profile_of(
    data: &Value,
    person_id: &str,
    engagement_id: &str,
) -> Option<PersonProfile> {
    let selection = data.get("selection")?;
    if req_str(selection, "kind")? != "person" || req_str(selection, "id")? != engagement_id {
        return None;
    }
    if req_str(data, "tab")? != "Profile" {
        return None;
    }
    let tab_rows = data.get("tabs")?.as_array()?;
    if tab_rows.is_empty() || tab_rows.len() > 8 {
        return None;
    }
    let mut tabs = Vec::new();
    for row in tab_rows {
        let tab = row.as_str()?;
        if tab.is_empty() || tab.len() > 40 {
            return None;
        }
        tabs.push(tab.to_owned());
    }
    if !tabs.iter().any(|tab| tab == "Profile") {
        return None;
    }
    let fields = match data.get("privatePerson") {
        None | Some(Value::Null) => None,
        Some(private) if private.is_object() => match private.get("person") {
            None | Some(Value::Null) => None,
            Some(person) if person.is_object() => {
                if let Some(seen) = person.get("engagement_id").and_then(Value::as_str) {
                    if seen != engagement_id {
                        return None;
                    }
                }
                if let Some(seen) = person.get("id").and_then(Value::as_str) {
                    if seen != person_id {
                        return None;
                    }
                }
                profile_fields_of(person)
            }
            _ => return None,
        },
        _ => return None,
    };
    Some(PersonProfile {
        person_id: person_id.to_owned(),
        engagement_id: engagement_id.to_owned(),
        tabs,
        fields,
    })
}

fn run_of(row: &Value) -> Option<Run> {
    let period_start = req_str(row, "period_start")?;
    let period_end = req_str(row, "period_end")?;
    let pay_date = req_str(row, "pay_date")?;
    if !valid_date(&period_start)
        || !valid_date(&period_end)
        || !valid_date(&pay_date)
        || period_end < period_start
    {
        return None;
    }
    Some(Run {
        id: id_of(row)?,
        period_start,
        period_end,
        pay_date,
        currency: req_str(row, "currency")?,
        state: req_str(row, "status")?,
        net_minor: net_of(row)?,
    })
}

fn data_of(body: &str) -> Result<Value, PeopleError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PeopleError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PeopleError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(data: &'a Value, label: &str) -> Result<&'a Vec<Value>, PeopleError> {
    data.as_array()
        .ok_or_else(|| PeopleError::Unavailable(format!("missing {label} list")))
}

fn num_of(row: &Value, key: &str) -> Option<f64> {
    row.get(key)?.as_f64()
}

fn opt_num(row: &Value, key: &str) -> Option<Option<f64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(_)) => row.get(key)?.as_f64().map(Some),
        _ => None,
    }
}

fn opt_text_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        _ => None,
    }
}

fn items_of(data: &Value, key: &str) -> Option<Vec<LeaveItem>> {
    match data.get(key) {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(rows)) => rows.iter().map(leave_item_of).collect(),
        _ => None,
    }
}

fn leave_item_of(row: &Value) -> Option<LeaveItem> {
    let start = req_str(row, "start_date")?;
    if !valid_date(&start) {
        return None;
    }
    let state = req_str(row, "state")?;
    if id_of(row).is_none() || state.trim().is_empty() {
        return None;
    }
    Some(LeaveItem {
        id: id_of(row)?,
        number: req_str(row, "number").unwrap_or_default(),
        start_date: start,
        end_date: opt_text_of(row, "end_date")?,
        units: opt_num(row, "calculated_units")?,
        days: row.get("days")?.as_i64()?,
        state,
        leave_type_name: opt_text_of(row, "leave_type_name")?,
        version: row.get("version").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn leave_summary_of(data: &Value) -> Option<LeaveSummary> {
    let balances_value = data.get("balances")?.as_array()?;
    let mut balances = Vec::new();
    for row in balances_value {
        let kind = row.get("type")?;
        let id = id_of(kind)?;
        let name = req_str(kind, "name")?;
        if name.trim().is_empty() {
            return None;
        }
        balances.push(LeaveBalance {
            id,
            code: req_str(kind, "code")?,
            name,
            tracked: kind.get("tracked")?.as_bool()?,
            available: num_of(row, "available")?,
            reserved: num_of(row, "reserved")?,
            used: num_of(row, "used")?,
            accrued: num_of(row, "accrued")?,
        });
    }
    let (policy_id, policy_name, policy_version) = match data.get("policy") {
        None | Some(Value::Null) => (None, String::new(), 0),
        Some(policy) => (
            Some(id_of(policy)?),
            req_str(policy, "name").unwrap_or_default(),
            policy.get("version").and_then(Value::as_i64).unwrap_or(0),
        ),
    };
    let mut holidays = Vec::new();
    match data.get("holidays") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                let date = req_str(row, "holiday_date")?;
                if !valid_date(&date) {
                    return None;
                }
                holidays.push(LeaveHoliday {
                    date,
                    name: req_str(row, "name").unwrap_or_default(),
                });
            }
        }
        _ => return None,
    }
    Some(LeaveSummary {
        setup_required: data.get("setupRequired")?.as_bool()?,
        setup_message: opt_text_of(data, "setupMessage")?,
        policy_id,
        policy_name,
        policy_version,
        balances,
        upcoming: items_of(data, "upcoming")?,
        pending: items_of(data, "pending")?,
        history: items_of(data, "history")?,
        holidays,
    })
}

fn leave_preview_of(data: &Value, want: &LeavePreviewRequest) -> Option<LeavePreview> {
    let units = num_of(data, "units")?;
    if !units.is_finite() || units <= 0.0 || units > 366.0 {
        return None;
    }
    let day_rows = data.get("days")?.as_array()?;
    if day_rows.is_empty() || day_rows.len() > 366 {
        return None;
    }
    let mut days = Vec::new();
    let mut total = 0.0;
    for row in day_rows {
        let date = req_str(row, "date")?;
        let segment = req_str(row, "segment")?;
        let day_units = num_of(row, "units")?;
        if !valid_date(&date) || !segment_ok(&segment) || day_units <= 0.0 {
            return None;
        }
        total += day_units;
        days.push(LeaveDay {
            date,
            segment,
            units: day_units,
            source: req_str(row, "source")?,
        });
    }
    if (total - units).abs() > 0.001 {
        return None;
    }
    let kind = data.get("leaveType")?;
    let leave_type_id = id_of(kind)?;
    if leave_type_id != want.leave_type_id {
        return None;
    }
    let policy = data.get("policy")?;
    let evidence = data.get("evidence")?.clone();
    if !evidence.is_object() {
        return None;
    }
    let mut accounts = Vec::new();
    for row in data.get("accounts")?.as_array()? {
        accounts.push(LeaveAccount {
            year: row.get("year")?.as_i64()?,
            units: num_of(row, "units")?,
            available: num_of(row, "available")?,
            reserved: num_of(row, "reserved")?,
            used: num_of(row, "used")?,
            accrued: num_of(row, "accrued")?,
        });
    }
    let mut blockers = Vec::new();
    for item in data.get("blockers")?.as_array()? {
        blockers.push(item.as_str()?.to_owned());
    }
    let mut approvers = Vec::new();
    for row in data.get("approverRoute")?.as_array()? {
        approvers.push(LeaveApprover {
            stage: req_str(row, "stage")?,
            name: req_str(row, "name")?,
        });
    }
    Some(LeavePreview {
        units,
        days,
        accounts,
        balance_before: opt_num(data, "balanceBefore")?,
        balance_after: opt_num(data, "balanceAfter")?,
        can_submit: data.get("canSubmit")?.as_bool()?,
        blockers,
        evidence_required: data.get("evidenceRequired")?.as_bool()?,
        evidence_due_stage: evidence
            .get("dueStage")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        evidence_note: req_str(data, "evidenceNote").unwrap_or_default(),
        evidence,
        policy_id: id_of(policy)?,
        policy_name: req_str(policy, "name")?,
        policy_version: policy.get("version")?.as_i64()?,
        leave_type_id,
        leave_type_name: req_str(kind, "name")?,
        tracked: kind.get("tracked")?.as_bool()?,
        approvers,
    })
}

fn leave_detail_of(data: &Value, want_id: &str) -> Option<LeaveDetail> {
    if id_of(data)? != want_id {
        return None;
    }
    let start = req_str(data, "start_date")?;
    if !valid_date(&start) {
        return None;
    }
    let end_date = opt_text_of(data, "end_date")?;
    if let Some(end) = &end_date {
        if !valid_date(end) || end < &start {
            return None;
        }
    }
    let state = req_str(data, "state")?;
    if state.trim().is_empty() {
        return None;
    }
    let version = data.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    let mut permitted_actions = Vec::new();
    let rows = data.get("permittedActions")?.as_array()?;
    if rows.len() > 16 {
        return None;
    }
    for row in rows {
        let action = row.as_str()?;
        if !matches!(
            action,
            "save"
                | "submit"
                | "cancel"
                | "approve"
                | "reject"
                | "override_approve"
                | "override_reject"
                | "approve_cancellation"
                | "reject_cancellation"
        ) {
            return None;
        }
        permitted_actions.push(action.to_owned());
    }
    Some(LeaveDetail {
        id: want_id.to_owned(),
        number: req_str(data, "number").unwrap_or_default(),
        start_date: start,
        end_date,
        units: opt_num(data, "calculated_units")?,
        days: data.get("days")?.as_i64()?,
        state,
        cancellation_state: opt_text_of(data, "cancellation_state")?,
        decision_note: opt_text_of(data, "decision_note")?,
        version,
        permitted_actions,
    })
}

pub fn valid_local_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
    {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        let mut number = 0usize;
        for &byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            number = number * 10 + usize::from(byte - b'0');
        }
        Some(number)
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) = (
        digits(0..4),
        digits(5..7),
        digits(8..10),
        digits(11..13),
        digits(14..16),
    ) else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    hour <= 23 && minute <= 59 && (1..=days_in_month).contains(&day)
}

pub const OVERTIME_ACTIONS: [&str; 9] = [
    "save",
    "submit",
    "authorize",
    "actuals",
    "verify",
    "approve",
    "return",
    "reject",
    "withdraw",
];

fn check_overtime_details(details: &OvertimeDetails) -> Result<(), PeopleError> {
    if !matches!(details.mode.as_str(), "advance" | "retrospective") {
        return Err(PeopleError::Invalid("Choose when this overtime happens.".into()));
    }
    if !valid_local_time(&details.start_local) || !valid_local_time(&details.end_local) {
        return Err(PeopleError::Invalid("Use valid start and end times.".into()));
    }
    if details.end_local <= details.start_local {
        return Err(PeopleError::Invalid("End must be after start.".into()));
    }
    if details.timezone.trim().is_empty() || details.timezone.len() > 80 {
        return Err(PeopleError::Invalid("Choose a valid time zone.".into()));
    }
    let reason_len = details.reason.trim().len();
    if !(3..=2048).contains(&reason_len) {
        return Err(PeopleError::Invalid("Give a reason of at least 3 characters.".into()));
    }
    if details.late_explanation.trim().len() > 2048 {
        return Err(PeopleError::Invalid("Explanation is too long.".into()));
    }
    if !(0..=1439).contains(&details.break_minutes) {
        return Err(PeopleError::Invalid("Use a valid break length.".into()));
    }
    if let Some(shift) = &details.roster_shift_id {
        if shift.len() > 180 {
            return Err(PeopleError::Invalid("Use a valid roster shift.".into()));
        }
    }
    Ok(())
}

fn overtime_minutes_ok(starts_at: i64, ends_at: i64, break_minutes: i64, minutes: i64) -> bool {
    if ends_at <= starts_at || !(0..=1439).contains(&break_minutes) {
        return false;
    }
    let elapsed_ms = ends_at - starts_at;
    if elapsed_ms % 60_000 != 0 {
        return false;
    }
    let elapsed = elapsed_ms / 60_000;
    if elapsed <= 0 || elapsed > 1440 || break_minutes >= elapsed {
        return false;
    }
    minutes == elapsed - break_minutes && (1..=1440).contains(&minutes)
}

fn overtime_details_of(data: &Value) -> Option<OvertimeDetails> {
    let roster = match data.get("rosterShiftId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.is_empty() => None,
        Some(Value::String(value)) if value.len() <= 180 => Some(value.clone()),
        _ => return None,
    };
    let break_minutes = data.get("breakMinutes")?.as_i64()?;
    if !(0..=1439).contains(&break_minutes) {
        return None;
    }
    let details = OvertimeDetails {
        mode: req_str(data, "mode")?,
        start_local: req_str(data, "startLocal")?,
        end_local: req_str(data, "endLocal")?,
        timezone: req_str(data, "timezone")?,
        break_minutes,
        reason: req_str(data, "reason")?,
        late_explanation: req_str(data, "lateExplanation").unwrap_or_default(),
        roster_shift_id: roster,
    };
    if !matches!(details.mode.as_str(), "advance" | "retrospective")
        || !valid_local_time(&details.start_local)
        || !valid_local_time(&details.end_local)
        || details.end_local <= details.start_local
        || details.timezone.is_empty()
        || details.timezone.len() > 80
        || !(3..=2048).contains(&details.reason.trim().len())
        || details.late_explanation.trim().len() > 2048
    {
        return None;
    }
    Some(details)
}

fn overtime_item_of(row: &Value) -> Option<OvertimeItem> {
    let id = id_of(row)?;
    let state = req_str(row, "state")?;
    if state.trim().is_empty() {
        return None;
    }
    let starts_at = row.get("starts_at")?.as_i64()?;
    let ends_at = row.get("ends_at")?.as_i64()?;
    let minutes = row.get("minutes")?.as_i64()?;
    let break_minutes = row.get("break_minutes")?.as_i64()?;
    if !overtime_minutes_ok(starts_at, ends_at, break_minutes, minutes) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    let details = overtime_details_of(&row.get("details")?.clone())?;
    let own = OvertimeDetails {
        mode: req_str(row, "mode")?,
        start_local: req_str(row, "start_local")?,
        end_local: req_str(row, "end_local")?,
        timezone: req_str(row, "timezone")?,
        break_minutes,
        reason: req_str(row, "reason")?,
        late_explanation: req_str(row, "late_explanation")?,
        roster_shift_id: match row.get("roster_shift_id") {
            Some(Value::Null) | None => None,
            Some(Value::String(value)) => Some(value.clone()),
            _ => return None,
        },
    };
    if own != details {
        return None;
    }
    let mut permitted_actions = Vec::new();
    let actions = row.get("permittedActions")?.as_array()?;
    if actions.len() > OVERTIME_ACTIONS.len() {
        return None;
    }
    for action in actions {
        let action = action.as_str()?;
        if !OVERTIME_ACTIONS.contains(&action) || permitted_actions.iter().any(|seen| seen == action) {
            return None;
        }
        permitted_actions.push(action.to_owned());
    }
    let approval = row.get("approval")?;
    if !approval.is_object() {
        return None;
    }
    let can_decide = match approval.get("canDecide") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        _ => return None,
    };
    let can_override = match approval.get("canOverride") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        _ => return None,
    };
    if !row.get("handoff").is_some_and(|value| value.is_object() || value.is_null()) {
        return None;
    }
    Some(OvertimeItem {
        id,
        state,
        minutes,
        version,
        details,
        decision_note: req_str(row, "decision_note")?,
        permitted_actions,
        can_decide,
        can_override,
    })
}

fn overtime_preview_of(data: &Value, want: &OvertimePreviewRequest) -> Option<OvertimePreview> {
    let details = overtime_details_of(data)?;
    if details != want.details {
        return None;
    }
    let starts_at = data.get("startsAt")?.as_i64()?;
    let ends_at = data.get("endsAt")?.as_i64()?;
    let minutes = data.get("minutes")?.as_i64()?;
    if !overtime_minutes_ok(starts_at, ends_at, details.break_minutes, minutes) {
        return None;
    }
    let hours = data.get("hours")?.as_f64()?;
    if !hours.is_finite() || (hours - minutes as f64 / 60.0).abs() > 0.001 {
        return None;
    }
    let mut blockers = Vec::new();
    for item in data.get("blockers")?.as_array()? {
        blockers.push(item.as_str()?.to_owned());
    }
    let mut reviewers = Vec::new();
    for item in data.get("reviewers")?.as_array()? {
        if !item.is_object() {
            return None;
        }
        reviewers.push(OvertimeReviewer {
            stage: req_str(item, "stage")?,
            user_id: req_str(item, "userId")?,
            name: req_str(item, "name")?,
        });
    }
    Some(OvertimePreview {
        details,
        starts_at,
        ends_at,
        minutes,
        hours,
        blockers,
        can_submit: data.get("canSubmit")?.as_bool()?,
        reviewers,
    })
}

fn overtime_body(details: &OvertimeDetails) -> String {
    serde_json::json!({
        "mode": details.mode,
        "startLocal": details.start_local,
        "endLocal": details.end_local,
        "timezone": details.timezone,
        "breakMinutes": details.break_minutes,
        "reason": details.reason,
        "lateExplanation": details.late_explanation,
        "rosterShiftId": details.roster_shift_id,
    })
    .to_string()
}

fn check_leave_dates(
    leave_type_id: &str,
    start: &str,
    end: &str,
    start_segment: &str,
    end_segment: &str,
) -> Result<(), PeopleError> {
    if leave_type_id.trim().is_empty() || leave_type_id.len() > 180 {
        return Err(PeopleError::Invalid("Choose a leave type.".into()));
    }
    if !valid_date(start) || !valid_date(end) {
        return Err(PeopleError::Invalid("Use valid leave dates.".into()));
    }
    if end < start {
        return Err(PeopleError::Invalid(
            "End date must be on or after the start date.".into(),
        ));
    }
    match date_span(start, end) {
        Some(span) if span <= 365 => {}
        _ => {
            return Err(PeopleError::Invalid(
                "A request can cover at most 366 calendar dates.".into(),
            ));
        }
    }
    if !segment_ok(start_segment) || !segment_ok(end_segment) {
        return Err(PeopleError::Invalid("Choose a valid day portion.".into()));
    }
    Ok(())
}

fn payslip_item_of(row: &Value) -> Option<PayslipItem> {
    let run_id = req_str(row, "runId")?;
    if run_id.is_empty() {
        return None;
    }
    let run_revision = row.get("runRevision")?.as_i64()?;
    if run_revision < 1 {
        return None;
    }
    let pay_date = req_str(row, "payDate")?;
    if !valid_date(&pay_date) {
        return None;
    }
    let currency = req_str(row, "currency")?;
    if currency.trim().is_empty() {
        return None;
    }
    let gross_minor = row.get("grossMinor")?.as_i64()?;
    let deductions_minor = row.get("deductionsMinor")?.as_i64()?;
    let net_minor = row.get("netMinor")?.as_i64()?;
    if gross_minor.checked_sub(deductions_minor) != Some(net_minor) {
        return None;
    }
    let source_digest = req_str(row, "sourceDigest")?;
    let checksum = req_str(row, "checksum")?;
    if source_digest.is_empty() || checksum.is_empty() {
        return None;
    }
    let issued_at = row.get("issuedAt")?.as_i64()?;
    if issued_at < 0 {
        return None;
    }
    Some(PayslipItem {
        id: id_of(row)?,
        run_id,
        run_revision,
        pay_date,
        currency,
        gross_minor,
        deductions_minor,
        net_minor,
        source_digest,
        checksum,
        issued_at,
        employee_name: req_str(row, "employeeName")?,
    })
}

fn payslip_components_of(snapshot: &Value) -> Option<Vec<PayslipComponent>> {
    let result = snapshot.get("result")?;
    if !result.is_object() {
        return None;
    }
    let explanation = match result.get("explanation") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(value) if value.is_object() => value,
        _ => return None,
    };
    let rows = match explanation.get("components") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::Array(rows)) => rows,
        _ => return None,
    };
    if rows.len() > 1024 {
        return None;
    }
    let mut components = Vec::new();
    for row in rows {
        if !row.is_object() {
            return None;
        }
        let included = match row.get("includedInTotals") {
            None | Some(Value::Null) | Some(Value::Bool(true)) => true,
            Some(Value::Bool(false)) => false,
            _ => return None,
        };
        if !included {
            continue;
        }
        components.push(PayslipComponent {
            label: req_str(row, "label")?,
            kind: req_str(row, "kind")?,
            amount_minor: row.get("amountMinor")?.as_i64()?,
        });
    }
    Some(components)
}

fn payslip_detail_of(data: &Value, want_id: &str) -> Option<PayslipDetail> {
    if id_of(data)? != want_id {
        return None;
    }
    let checksum = req_str(data, "checksum")?;
    if checksum.is_empty() {
        return None;
    }
    let snapshot = data.get("snapshot")?;
    if !snapshot.is_object() || req_str(snapshot, "schema")? != "payroll.payslip.v1" {
        return None;
    }
    let company = snapshot.get("company")?;
    if !company.is_object() {
        return None;
    }
    let employee = snapshot.get("employee")?;
    if !employee.is_object() {
        return None;
    }
    let run = snapshot.get("run")?;
    if !run.is_object() {
        return None;
    }
    let run_id = req_str(run, "id")?;
    let run_revision = run.get("revision")?.as_i64()?;
    let run_version = run.get("version")?.as_i64()?;
    if run_id.is_empty() || run_revision < 1 || run_version < 1 {
        return None;
    }
    let period_start = req_str(run, "periodStart")?;
    let period_end = req_str(run, "periodEnd")?;
    let pay_date = req_str(run, "payDate")?;
    if !valid_date(&period_start)
        || !valid_date(&period_end)
        || !valid_date(&pay_date)
        || period_end < period_start
    {
        return None;
    }
    let currency = req_str(run, "currency")?;
    let journal_id = req_str(run, "journalId")?;
    if currency.trim().is_empty() || journal_id.is_empty() {
        return None;
    }
    let gross_minor = snapshot.get("grossMinor")?.as_i64()?;
    let deductions_minor = snapshot.get("deductionsMinor")?.as_i64()?;
    let net_minor = snapshot.get("netMinor")?.as_i64()?;
    if gross_minor.checked_sub(deductions_minor) != Some(net_minor) {
        return None;
    }
    let result = snapshot.get("result")?;
    if !result.is_object() {
        return None;
    }
    let (statutory_adapter_id, statutory_source_digest) = match result.get("statutory") {
        None | Some(Value::Null) => (None, None),
        Some(value) if value.is_object() => (
            opt_text_of(value, "adapterId")?,
            opt_text_of(value, "sourceDigest")?,
        ),
        _ => return None,
    };
    let (payment_status, payment_settled_at, payment_batch_status) = match data.get("payment") {
        None | Some(Value::Null) => (None, None, None),
        Some(value) if value.is_object() => (
            Some(req_str(value, "status")?),
            opt_text_of(value, "settled_at")?,
            Some(req_str(value, "batch_status")?),
        ),
        _ => return None,
    };
    Some(PayslipDetail {
        id: want_id.to_owned(),
        checksum,
        company_name: req_str(company, "name")?,
        employee_name: req_str(employee, "name")?,
        job_title: req_str(employee, "jobTitle")?,
        run_id,
        run_revision,
        run_version,
        run_mode: req_str(run, "mode")?,
        period_start,
        period_end,
        pay_date,
        currency,
        journal_id,
        gross_minor,
        deductions_minor,
        net_minor,
        statutory: snapshot.get("statutory")?.as_bool()?,
        statutory_adapter_id,
        statutory_source_digest,
        source_digest: req_str(snapshot, "sourceDigest")?,
        components: payslip_components_of(snapshot)?,
        payment_status,
        payment_settled_at,
        payment_batch_status,
    })
}

fn int_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64()
}

fn bool_of(row: &Value, key: &str) -> Option<bool> {
    row.get(key)?.as_bool()
}

fn word_of(row: &Value, key: &str) -> Option<String> {
    let value = req_str(row, key)?;
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

fn minor_of(row: &Value, key: &str) -> Option<i64> {
    let value = int_of(row, key)?;
    if value < 0 { None } else { Some(value) }
}

fn version_of(row: &Value, key: &str) -> Option<i64> {
    let value = int_of(row, key)?;
    if value < 1 { None } else { Some(value) }
}

fn stamp_of(row: &Value, key: &str) -> Option<i64> {
    minor_of(row, key)
}

fn date_of(row: &Value, key: &str) -> Option<String> {
    let value = req_str(row, key)?;
    if valid_date(&value) {
        Some(value)
    } else {
        None
    }
}

fn currency_ok(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn work_context_ok(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn eff_to_of(row: &Value, key: &str, from: &str) -> Option<Option<String>> {
    match opt_text_of(row, key)? {
        None => Some(None),
        Some(value) if valid_date(&value) && value.as_str() >= from => Some(Some(value)),
        Some(_) => None,
    }
}

fn opt_id_of(row: &Value, key: &str) -> Option<Option<String>> {
    match opt_text_of(row, key)? {
        None => Some(None),
        Some(value) if !value.is_empty() => Some(Some(value)),
        Some(_) => None,
    }
}

fn benefit_plan_of(row: &Value) -> Option<BenefitPlan> {
    word_of(row, "company_id")?;
    let effective_from = date_of(row, "effective_from")?;
    let coverage_type = req_str(row, "coverage_type")?;
    let currency = req_str(row, "currency")?;
    let status = req_str(row, "status")?;
    if !matches!(coverage_type.as_str(), "employee" | "family")
        || !currency_ok(&currency)
        || !matches!(status.as_str(), "draft" | "published" | "rejected" | "retired")
    {
        return None;
    }
    Some(BenefitPlan {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        provider: word_of(row, "provider")?,
        coverage_type,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
        required_eligibility_code: opt_text_of(row, "required_eligibility_code")?,
    })
}

fn benefit_window_of(row: &Value) -> Option<BenefitWindow> {
    word_of(row, "company_id")?;
    let opens_on = date_of(row, "opens_on")?;
    let closes_on = date_of(row, "closes_on")?;
    let status = req_str(row, "status")?;
    if opens_on > closes_on
        || !matches!(status.as_str(), "draft" | "open" | "closed" | "cancelled")
    {
        return None;
    }
    Some(BenefitWindow {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        opens_on,
        closes_on,
        effective_on: date_of(row, "effective_on")?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_dependent_of(row: &Value) -> Option<BenefitDependent> {
    word_of(row, "company_id")?;
    let status = req_str(row, "status")?;
    if !matches!(status.as_str(), "pending" | "verified" | "rejected" | "removed") {
        return None;
    }
    Some(BenefitDependent {
        id: id_of(row)?,
        person_id: word_of(row, "person_id")?,
        name: word_of(row, "name")?,
        relationship: word_of(row, "relationship")?,
        birth_date: date_of(row, "birth_date")?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_election_of(row: &Value) -> Option<BenefitElection> {
    word_of(row, "company_id")?;
    let effective_from = date_of(row, "effective_from")?;
    let coverage_type = req_str(row, "coverage_type")?;
    let currency = req_str(row, "currency")?;
    let status = req_str(row, "status")?;
    if !matches!(coverage_type.as_str(), "employee" | "family")
        || !currency_ok(&currency)
        || !matches!(
            status.as_str(),
            "elected" | "submitted" | "acknowledged" | "released" | "cancelled"
        )
    {
        return None;
    }
    Some(BenefitElection {
        id: id_of(row)?,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        plan_id: word_of(row, "plan_id")?,
        plan_name: word_of(row, "plan_name")?,
        employee_name: word_of(row, "employee_name")?,
        plan_version: version_of(row, "plan_version")?,
        window_id: word_of(row, "window_id")?,
        window_version: version_of(row, "window_version")?,
        coverage_type,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        status,
        version: version_of(row, "version")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_purchase_of(row: &Value) -> Option<Option<BenefitPurchase>> {
    match row.get("purchase") {
        None | Some(Value::Null) => Some(None),
        Some(purchase) if purchase.is_object() => {
            let revision = word_of(purchase, "revision")?;
            Some(Some(BenefitPurchase {
                new_work: bool_of(purchase, "newWork")?,
                settle_existing: bool_of(purchase, "settleExisting")?,
                history: bool_of(purchase, "history")?,
                revision,
            }))
        }
        Some(_) => None,
    }
}

fn benefit_rows<T>(
    data: &Value,
    key: &str,
    limit: usize,
    parse: fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    let rows = data.get(key)?.as_array()?;
    if rows.len() > limit {
        return None;
    }
    rows.iter().map(parse).collect()
}

fn benefit_workspace_of(data: &Value) -> Option<BenefitWorkspace> {
    let work_context = req_str(data, "workContext")?;
    if !work_context_ok(&work_context) {
        return None;
    }
    Some(BenefitWorkspace {
        actor_id: word_of(data, "actorId")?,
        can_write: bool_of(data, "canWrite")?,
        can_review: bool_of(data, "canReview")?,
        can_manage_documents: bool_of(data, "canManageDocuments")?,
        work_context,
        plans: benefit_rows(data, "plans", 500, benefit_plan_of)?,
        windows: benefit_rows(data, "windows", 500, benefit_window_of)?,
        dependents: benefit_rows(data, "dependents", 200, benefit_dependent_of)?,
        elections: benefit_rows(data, "elections", 1_000, benefit_election_of)?,
        purchase: benefit_purchase_of(data)?,
    })
}

fn benefit_detail_election_of(row: &Value) -> Option<BenefitDetailElection> {
    word_of(row, "company_id")?;
    let effective_from = date_of(row, "effective_from")?;
    let coverage_type = req_str(row, "coverage_type")?;
    let currency = req_str(row, "currency")?;
    let status = req_str(row, "status")?;
    if !matches!(coverage_type.as_str(), "employee" | "family")
        || !currency_ok(&currency)
        || !matches!(
            status.as_str(),
            "elected" | "submitted" | "acknowledged" | "released" | "cancelled"
        )
    {
        return None;
    }
    let mut dependent_ids = Vec::new();
    for value in row.get("dependent_ids")?.as_array()? {
        let id = value.as_str()?;
        if id.is_empty() {
            return None;
        }
        dependent_ids.push(id.to_owned());
    }
    Some(BenefitDetailElection {
        id: id_of(row)?,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        plan_id: word_of(row, "plan_id")?,
        plan_name: word_of(row, "plan_name")?,
        employee_name: word_of(row, "employee_name")?,
        plan_version: version_of(row, "plan_version")?,
        plan_current_version: version_of(row, "plan_current_version")?,
        plan_status: word_of(row, "plan_status")?,
        window_id: word_of(row, "window_id")?,
        window_version: version_of(row, "window_version")?,
        coverage_type,
        dependent_ids,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        status,
        created_by: word_of(row, "created_by")?,
        submitted_by: opt_id_of(row, "submitted_by")?,
        provider_reference: opt_text_of(row, "provider_reference")?,
        acknowledged_by: opt_id_of(row, "acknowledged_by")?,
        released_by: opt_id_of(row, "released_by")?,
        version: version_of(row, "version")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_event_of(row: &Value, want_id: &str) -> Option<BenefitEvent> {
    let election_id = word_of(row, "election_id")?;
    if election_id != want_id {
        return None;
    }
    Some(BenefitEvent {
        id: id_of(row)?,
        election_id,
        version: version_of(row, "version")?,
        action: word_of(row, "action")?,
        actor_id: word_of(row, "actor_id")?,
        reason: req_str(row, "reason")?,
        status: word_of(row, "status")?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn benefit_payroll_of(row: &Value, want_id: &str) -> Option<BenefitPayrollInput> {
    word_of(row, "company_id")?;
    let election_id = word_of(row, "election_id")?;
    if election_id != want_id {
        return None;
    }
    let effective_from = date_of(row, "effective_from")?;
    let currency = req_str(row, "currency")?;
    if !currency_ok(&currency) {
        return None;
    }
    Some(BenefitPayrollInput {
        id: id_of(row)?,
        election_id,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        source_election_version: version_of(row, "source_election_version")?,
        status: word_of(row, "status")?,
        released_by: opt_id_of(row, "released_by")?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn benefit_detail_of(data: &Value, want_id: &str) -> Option<BenefitDetail> {
    let election = benefit_detail_election_of(data.get("election")?)?;
    if election.id != want_id {
        return None;
    }
    let history_rows = data.get("history")?.as_array()?;
    if history_rows.len() > 1_000 {
        return None;
    }
    let mut history = Vec::new();
    for row in history_rows {
        history.push(benefit_event_of(row, want_id)?);
    }
    let payroll = match data.get("payroll") {
        None | Some(Value::Null) => None,
        Some(raw) if raw.is_object() => Some(benefit_payroll_of(raw, want_id)?),
        Some(_) => return None,
    };
    let work_context = req_str(data, "workContext")?;
    if !work_context_ok(&work_context) {
        return None;
    }
    Some(BenefitDetail {
        election,
        history,
        payroll,
        can_review: bool_of(data, "canReview")?,
        can_manage_documents: bool_of(data, "canManageDocuments")?,
        is_owner: bool_of(data, "isOwner")?,
        actor_id: word_of(data, "actorId")?,
        can_write: bool_of(data, "canWrite")?,
        work_context,
        purchase: benefit_purchase_of(data)?,
    })
}

impl<T: Transport + Send + Sync> PeoplePort for HttpPeoplePort<T> {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        Box::pin(async move {
            let reply = self.get("/people-payroll/people-list")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "people")?
                .iter()
                .map(|row| {
                    person_list_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed person row".into()))
                })
                .collect::<Result<Vec<Person>, PeopleError>>()?;
            Ok(PersonPage { items })
        })
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        Box::pin(async move {
            let Some(raw) = self.person_raw(id)? else {
                return Ok(None);
            };
            let person = person_detail_of(&raw)
                .ok_or_else(|| PeopleError::Unavailable("malformed person".into()))?;
            if person.id != id {
                return Err(PeopleError::Unavailable("person id mismatch".into()));
            }
            Ok(Some(person))
        })
    }

    fn get_person_profile<'a>(&'a self, person_id: &'a str) -> Fut<'a, PersonProfile> {
        Box::pin(async move {
            let Some(raw) = self.person_raw(person_id)? else {
                return Err(PeopleError::NotFound);
            };
            if id_of(&raw).as_deref() != Some(person_id) {
                return Err(PeopleError::Unavailable("person id mismatch".into()));
            }
            let engagement_id = req_str(&raw, "engagement_id")
                .filter(|value| query_id_ok(value))
                .ok_or_else(|| PeopleError::Unavailable("missing engagement".into()))?;
            let archived = req_str(&raw, "status").as_deref() == Some("archived")
                || req_str(&raw, "engagement_status").as_deref() == Some("ended");
            let mut suffix = format!(
                "/people/explorer-detail?kind=person&id={engagement_id}&tab=Profile"
            );
            if archived {
                suffix.push_str("&archived=true");
            }
            let Some(reply) = self.get_opt(&suffix, &["EXPLORER_ITEM_NOT_FOUND"])? else {
                return Err(PeopleError::NotFound);
            };
            let data = data_of(&reply.body)?;
            person_profile_of(&data, person_id, &engagement_id)
                .ok_or_else(|| PeopleError::Unavailable("malformed person profile".into()))
        })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/runs")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "runs")?
                .iter()
                .map(|row| {
                    run_of(row).ok_or_else(|| PeopleError::Unavailable("malformed run row".into()))
                })
                .collect::<Result<Vec<Run>, PeopleError>>()?;
            Ok(RunPage { items })
        })
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        Box::pin(async move {
            self.check_record(id, "payroll run id is required")?;
            let suffix = format!("/people/payroll/runs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["PAYROLL_RUN_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("run")
                .ok_or_else(|| PeopleError::Unavailable("missing run".into()))?;
            let entry =
                run_of(raw).ok_or_else(|| PeopleError::Unavailable("malformed run".into()))?;
            if entry.id != id {
                return Err(PeopleError::Unavailable("run id mismatch".into()));
            }
            Ok(Some(entry))
        })
    }

    fn get_leave_summary<'a>(&'a self) -> Fut<'a, LeaveSummary> {
        Box::pin(async move {
            let reply = self.get("/leave/summary")?;
            let data = data_of(&reply.body)?;
            leave_summary_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave summary".into()))
        })
    }

    fn preview_leave<'a>(&'a self, req: &'a LeavePreviewRequest) -> Fut<'a, LeavePreview> {
        Box::pin(async move {
            check_leave_dates(
                &req.leave_type_id,
                &req.start_date,
                &req.end_date,
                &req.start_segment,
                &req.end_segment,
            )?;
            let body = serde_json::json!({
                "leaveTypeId": req.leave_type_id,
                "startDate": req.start_date,
                "endDate": req.end_date,
                "startSegment": req.start_segment,
                "endSegment": req.end_segment,
            })
            .to_string();
            let reply = self.post("/leave-requests/preview", &body, None)?;
            let data = data_of(&reply.body)?;
            leave_preview_of(&data, req)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave preview".into()))
        })
    }

    fn create_leave<'a>(&'a self, req: &'a LeaveCreate, key: &'a str) -> Fut<'a, LeaveCreated> {
        Box::pin(async move {
            check_leave_dates(
                &req.leave_type_id,
                &req.start_date,
                &req.end_date,
                &req.start_segment,
                &req.end_segment,
            )?;
            if !(1..=365).contains(&req.days) {
                return Err(PeopleError::Invalid("Use a valid day count.".into()));
            }
            if !req.calculated_units.is_finite()
                || req.calculated_units <= 0.0
                || req.calculated_units > 365.0
            {
                return Err(PeopleError::Invalid("Use a valid day count.".into()));
            }
            if req.policy_version_id.trim().is_empty() || req.policy_version_id.len() > 180 {
                return Err(PeopleError::Invalid(
                    "Review the calculation before sending.".into(),
                ));
            }
            if !req.evidence.is_object() {
                return Err(PeopleError::Invalid(
                    "Review the calculation before sending.".into(),
                ));
            }
            if req.handover_note.chars().count() > 2048 {
                return Err(PeopleError::Invalid(
                    "Handover note is too long.".into(),
                ));
            }
            let body = serde_json::json!({
                "leaveTypeId": req.leave_type_id,
                "startDate": req.start_date,
                "endDate": req.end_date,
                "startSegment": req.start_segment,
                "endSegment": req.end_segment,
                "handoverNote": req.handover_note,
                "days": req.days,
                "calculatedUnits": req.calculated_units,
                "policyVersionId": req.policy_version_id,
                "evidencePolicy": req.evidence,
                "submit": req.submit,
                "saveOnly": !req.submit,
            })
            .to_string();
            let reply = self.post("/leave-requests", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let created = LeaveCreated {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if created.id.trim().is_empty() || created.state.trim().is_empty() || created.version < 1
            {
                return Err(PeopleError::Unavailable("malformed leave result".into()));
            }
            Ok(created)
        })
    }

    fn get_leave<'a>(&'a self, id: &'a str) -> Fut<'a, LeaveDetail> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("leave id is required".into()));
            }
            let suffix = format!("/leave-requests/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            leave_detail_of(&data, id)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave detail".into()))
        })
    }

    fn cancel_leave<'a>(&'a self, req: &'a LeaveCancel, key: &'a str) -> Fut<'a, LeaveCancelled> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("leave id is required".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this request before cancelling.".into(),
                ));
            }
            if req.reason.encode_utf16().count() > 2048 {
                return Err(PeopleError::Invalid("Reason is too long.".into()));
            }
            let body = serde_json::json!({
                "action": "cancel",
                "expectedVersion": req.expected_version,
                "note": req.reason,
            })
            .to_string();
            let suffix = format!("/leave-requests/{}/transition", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            if opt_text_of(&data, "cancellationState").is_none() {
                return Err(PeopleError::Unavailable("malformed cancel result".into()));
            }
            let cancelled = LeaveCancelled {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                cancellation_state: opt_text_of(&data, "cancellationState").flatten(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if cancelled.id != req.id
                || cancelled.state.trim().is_empty()
                || cancelled.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable("malformed cancel result".into()));
            }
            Ok(cancelled)
        })
    }

    fn decide_leave<'a>(
        &'a self,
        req: &'a LeaveCommand,
        key: &'a str,
    ) -> Fut<'a, LeaveCommanded> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("leave id is required".into()));
            }
            if !LEAVE_DECIDE_ACTIONS.contains(&req.action.as_str()) {
                return Err(PeopleError::Invalid("Choose a valid action.".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this request before acting.".into(),
                ));
            }
            if req.note.encode_utf16().count() > 2048 {
                return Err(PeopleError::Invalid("Note is too long.".into()));
            }
            let (suffix, body) = match req.action.as_str() {
                "approve" | "override_approve" => (
                    format!("/leave-requests/{}/approve", escape(&req.id)),
                    serde_json::json!({
                        "expectedVersion": req.expected_version,
                        "note": req.note,
                        "override": req.action == "override_approve",
                    })
                    .to_string(),
                ),
                "reject" | "override_reject" => (
                    format!("/leave-requests/{}/transition", escape(&req.id)),
                    serde_json::json!({
                        "action": "reject",
                        "expectedVersion": req.expected_version,
                        "note": req.note,
                        "override": req.action == "override_reject",
                    })
                    .to_string(),
                ),
                "approve_cancellation" | "reject_cancellation" => (
                    format!("/leave-requests/{}/cancellation-review", escape(&req.id)),
                    serde_json::json!({
                        "decision": if req.action == "approve_cancellation" {
                            "approve"
                        } else {
                            "reject"
                        },
                        "expectedVersion": req.expected_version,
                        "note": req.note,
                    })
                    .to_string(),
                ),
                _ => {
                    return Err(PeopleError::Invalid("Choose a valid action.".into()));
                }
            };
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let cancellation_state = match opt_text_of(&data, "cancellationState") {
                Some(value) => value,
                None => {
                    return Err(PeopleError::Unavailable(
                        "malformed decision result".into(),
                    ));
                }
            };
            let commanded = LeaveCommanded {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                cancellation_state,
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if commanded.id != req.id
                || commanded.state.trim().is_empty()
                || commanded.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed decision result".into(),
                ));
            }
            Ok(commanded)
        })
    }

    fn list_overtime<'a>(&'a self) -> Fut<'a, OvertimePage> {
        Box::pin(async move {
            let reply = self.get("/overtime-requests")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "overtime")?
                .iter()
                .map(|row| {
                    overtime_item_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed overtime row".into()))
                })
                .collect::<Result<Vec<OvertimeItem>, PeopleError>>()?;
            Ok(OvertimePage { items })
        })
    }

    fn get_overtime<'a>(&'a self, id: &'a str) -> Fut<'a, OvertimeItem> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("overtime id is required".into()));
            }
            let suffix = format!("/overtime-requests/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let item = overtime_item_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed overtime detail".into()))?;
            if item.id != id {
                return Err(PeopleError::Unavailable("overtime id mismatch".into()));
            }
            Ok(item)
        })
    }

    fn preview_overtime<'a>(
        &'a self,
        req: &'a OvertimePreviewRequest,
    ) -> Fut<'a, OvertimePreview> {
        Box::pin(async move {
            check_overtime_details(&req.details)?;
            if let Some(exclude) = &req.id {
                if !query_id_ok(exclude) {
                    return Err(PeopleError::Invalid("overtime id is required".into()));
                }
            }
            let mut value = serde_json::from_str::<Value>(&overtime_body(&req.details))
                .map_err(|error| PeopleError::Unavailable(error.to_string()))?;
            value["actual"] = Value::Bool(req.actual);
            value["id"] = match &req.id {
                Some(exclude) => Value::String(exclude.clone()),
                None => Value::Null,
            };
            let reply = self.post("/overtime-requests/preview", &value.to_string(), None)?;
            let data = data_of(&reply.body)?;
            overtime_preview_of(&data, req)
                .ok_or_else(|| PeopleError::Unavailable("malformed overtime preview".into()))
        })
    }

    fn create_overtime<'a>(
        &'a self,
        details: &'a OvertimeDetails,
        key: &'a str,
    ) -> Fut<'a, OvertimeCreated> {
        Box::pin(async move {
            check_overtime_details(details)?;
            let reply = self.post("/overtime-requests", &overtime_body(details), Some(key))?;
            let data = data_of(&reply.body)?;
            let created = OvertimeCreated {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if created.id.trim().is_empty()
                || created.state.trim().is_empty()
                || created.version < 1
            {
                return Err(PeopleError::Unavailable("malformed overtime result".into()));
            }
            Ok(created)
        })
    }

    fn command_overtime<'a>(
        &'a self,
        req: &'a OvertimeCommand,
        key: &'a str,
    ) -> Fut<'a, OvertimeCommanded> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("overtime id is required".into()));
            }
            if !OVERTIME_ACTIONS.contains(&req.action.as_str()) {
                return Err(PeopleError::Invalid("Choose a valid action.".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this request before acting.".into(),
                ));
            }
            if req.note.trim().len() > 2048 {
                return Err(PeopleError::Invalid("Note is too long.".into()));
            }
            if let Some(details) = &req.details {
                check_overtime_details(details)?;
            }
            let mut value = serde_json::json!({
                "action": req.action,
                "expectedVersion": req.expected_version,
                "note": req.note,
                "override": req.override_decision,
            });
            if let Some(details) = &req.details {
                value["details"] =
                    serde_json::from_str(&overtime_body(details)).unwrap_or(Value::Null);
            }
            let suffix = format!("/overtime-requests/{}", escape(&req.id));
            let reply = self.post(&suffix, &value.to_string(), Some(key))?;
            let data = data_of(&reply.body)?;
            let commanded = OvertimeCommanded {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if commanded.id != req.id
                || commanded.state.trim().is_empty()
                || commanded.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable("malformed overtime result".into()));
            }
            Ok(commanded)
        })
    }

    fn list_payslips<'a>(&'a self) -> Fut<'a, PayslipPage> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/payslips")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "payslips")?
                .iter()
                .map(|row| {
                    payslip_item_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed payslip row".into()))
                })
                .collect::<Result<Vec<PayslipItem>, PeopleError>>()?;
            Ok(PayslipPage { items })
        })
    }

    fn list_run_payslips<'a>(&'a self, run_id: &'a str) -> Fut<'a, PayslipPage> {
        Box::pin(async move {
            if !query_id_ok(run_id) {
                return Err(PeopleError::Invalid("payroll run id is required".into()));
            }
            let suffix = format!("/people/payroll/runs/{}/payslips", escape(run_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "payslips")?
                .iter()
                .map(|row| {
                    payslip_item_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed payslip row".into()))
                })
                .collect::<Result<Vec<PayslipItem>, PeopleError>>()?;
            if items.iter().any(|item| item.run_id != run_id) {
                return Err(PeopleError::Unavailable("malformed payslip row".into()));
            }
            Ok(PayslipPage { items })
        })
    }

    fn get_payslip<'a>(&'a self, id: &'a str) -> Fut<'a, PayslipDetail> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("payslip id is required".into()));
            }
            let suffix = format!("/people/payroll/payslips/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            payslip_detail_of(&data, id)
                .ok_or_else(|| PeopleError::Unavailable("malformed payslip detail".into()))
        })
    }

    fn get_payslip_export<'a>(&'a self, id: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("payslip id is required".into()));
            }
            let suffix = format!("/people/payroll/payslips/{}/export", escape(id));
            let reply = self.get(&suffix)?;
            if reply.body.len() > 1_000_000 {
                return Err(PeopleError::Unavailable(
                    "malformed payslip export".into(),
                ));
            }
            let head: String = reply
                .body
                .trim_start()
                .chars()
                .take(15)
                .collect::<String>()
                .to_lowercase();
            if !head.starts_with("<!doctype") && !head.starts_with("<html") {
                return Err(PeopleError::Unavailable(
                    "malformed payslip export".into(),
                ));
            }
            Ok(reply.body)
        })
    }

    fn get_benefits<'a>(&'a self, personal: bool) -> Fut<'a, BenefitWorkspace> {
        Box::pin(async move {
            let extra: Vec<(String, String)> = if personal {
                vec![("x-erpx-benefits-personal".to_owned(), "1".to_owned())]
            } else {
                Vec::new()
            };
            let reply = self.get_with("/benefits", &extra)?;
            let data = data_of(&reply.body)?;
            benefit_workspace_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed benefits workspace".into()))
        })
    }

    fn get_benefit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, BenefitDetail> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("benefit id is required".into()));
            }
            let suffix = format!("/benefits/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            benefit_detail_of(&data, id)
                .ok_or_else(|| PeopleError::Unavailable("malformed benefit detail".into()))
        })
    }
}
