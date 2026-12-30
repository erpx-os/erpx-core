use std::sync::Arc;

use dioxus::prelude::*;
use erpx_people_product_ui::{
    AccessEntry, AdvanceList, AdvanceRecord, BenefitRecordSection, BenefitsEnrollmentsList,
    BenefitsList, ClearanceRecord,
    HireHandoffList, HireHandoffRecord, EngagementSetup, EvaluationGraph, EvaluationList, ExplorerList, HoldingTemplatesList,
    HttpPeoplePort, LeaveAdmin,
    LeaveList,
    LifecycleManage, LifecycleOpen, MoveReview, MyBenefitsList, OrgDraftList, OrgDraftRecord, OvertimeList,
    PayrollDashboard,
    PayrollMappings, PayrollMonthRecord, PayrollMonthRow, PayrollPosting, PayrollSettings,
    PayslipList, PayslipRecord,
    PeopleHome, PeopleMove, PeopleError, PeoplePort, Person, PersonPage, PersonList, Run,
    RunPage,
    RecoveryList, RecoveryRecord,
    CompanyRecord, PersonExplorerRecord, RosterList, RunList, RunPayslipList,
    UsersAccessOrganizations,
    UsersAccessRoles, UsersAccessTeams, UsersAccessUsers, move_review_supported, payroll_month_ok,
};
use erpx_people_product_ui::screens::{
    BenefitPlanRecordSection, EvaluationCriteria, EvaluationCycles, HrSettingsSection,
    OrgDraftReviewRecord, PersonRecordSection,
    RunRecordSection,
    UsersAccessLanding, View,
    error_line, overtime_minutes_text, overtime_range, port_scope as current_scope, scoped_view,
};
use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap,
    current_option, go, landing_path, launch_path, pick_still_valid, role_query, roles_revoked,
    visible_options,
};
use crate::select::{Gate, gate, record_section_from_raw, record_section_query_ok};

#[derive(Clone)]
struct Port(Arc<dyn PeoplePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    People,
    Person,
    Runs,
    Run,
    Leave,
    Overtime,
    Payslips,
    RunPayslips,
    Payslip,
    Benefits,
    MyBenefits,
    Benefit,
    LeaveAdmin,
    LifecycleOpen,
    LifecycleManage,
    HoldingTemplates,
    EvaluationGraph,
    EvaluationCycles,
    EvaluationCriteria,
    Enrollments,
    BenefitPlan,
    Clearances,
    Clearance,
    HireHandoffs,
    HireHandoff,
    PayrollMonth,
    PayrollDashboard,
    Recoveries,
    Recovery,
    AccessLanding,
    AccessUsers,
    AccessRoles,
    AccessTeams,
    AccessOrganizations,
    MoveReview,
    Move,
    EngagementSetup,
    PayrollMappings,
    Advances,
    Advance,
    PayrollSettings,
    PayrollPosting,
    Roster,
    Explorer,
    OrgDrafts,
    HrSettings,
    RoleChoice,
    Company,
    PersonExplorer,
    EvaluationList,
    OrgDraftRecord,
    OrgDraftReview,
}

impl Screen {
    fn all() -> [Screen; 53] {
        [
            Screen::Home,
            Screen::People,
            Screen::Person,
            Screen::Runs,
            Screen::Run,
            Screen::Leave,
            Screen::Overtime,
            Screen::Payslips,
            Screen::RunPayslips,
            Screen::Payslip,
            Screen::Benefits,
            Screen::MyBenefits,
            Screen::Benefit,
            Screen::LeaveAdmin,
            Screen::LifecycleOpen,
            Screen::LifecycleManage,
            Screen::HoldingTemplates,
            Screen::EvaluationGraph,
            Screen::EvaluationCycles,
            Screen::EvaluationCriteria,
            Screen::Enrollments,
            Screen::BenefitPlan,
            Screen::Clearances,
            Screen::Clearance,
            Screen::HireHandoffs,
            Screen::HireHandoff,
            Screen::PayrollMonth,
            Screen::PayrollDashboard,
            Screen::Recoveries,
            Screen::Recovery,
            Screen::AccessLanding,
            Screen::AccessUsers,
            Screen::AccessRoles,
            Screen::AccessTeams,
            Screen::AccessOrganizations,
            Screen::MoveReview,
            Screen::Move,
            Screen::EngagementSetup,
            Screen::PayrollMappings,
            Screen::Advances,
            Screen::Advance,
            Screen::PayrollSettings,
            Screen::PayrollPosting,
            Screen::Roster,
            Screen::Explorer,
            Screen::OrgDrafts,
            Screen::HrSettings,
            Screen::RoleChoice,
            Screen::Company,
            Screen::PersonExplorer,
            Screen::EvaluationList,
            Screen::OrgDraftRecord,
            Screen::OrgDraftReview,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "people-home",
            Screen::People => "people-list",
            Screen::Person => "people-person",
            Screen::Runs => "people-runs",
            Screen::Run => "people-run",
            Screen::Leave => "people-leave",
            Screen::Overtime => "people-overtime",
            Screen::Payslips => "people-payslips",
            Screen::RunPayslips => "people-run-payslips",
            Screen::Payslip => "people-payslip",
            Screen::Benefits => "people-benefits",
            Screen::MyBenefits => "people-my-benefits",
            Screen::Benefit => "people-benefit",
            Screen::LeaveAdmin => "people-leave-admin",
            Screen::LifecycleOpen => "people-lifecycle-open",
            Screen::LifecycleManage => "people-lifecycle-manage",
            Screen::HoldingTemplates => "people-holding-templates",
            Screen::EvaluationGraph => "people-evaluation-graph",
            Screen::EvaluationCycles => "people-evaluation-cycles",
            Screen::EvaluationCriteria => "people-evaluation-criteria",
            Screen::Enrollments => "people-enrollments",
            Screen::BenefitPlan => "people-benefit-plan",
            Screen::Clearances => "people-clearances",
            Screen::Clearance => "people-clearance",
            Screen::HireHandoffs => "people-hire-handoffs",
            Screen::HireHandoff => "people-hire-handoff",
            Screen::PayrollMonth => "people-payroll-month",
            Screen::PayrollDashboard => "people-payroll-dashboard",
            Screen::Recoveries => "people-payroll-recoveries",
            Screen::Recovery => "people-payroll-recovery",
            Screen::AccessLanding => "people-access-landing",
            Screen::AccessUsers => "people-access-users",
            Screen::AccessRoles => "people-access-roles",
            Screen::AccessTeams => "people-access-teams",
            Screen::AccessOrganizations => "people-access-organizations",
            Screen::MoveReview => "people-move-review",
            Screen::Move => "people-move",
            Screen::EngagementSetup => "people-engagement-setup",
            Screen::PayrollMappings => "people-payroll-mappings",
            Screen::Advances => "people-payroll-advances",
            Screen::Advance => "people-payroll-advance",
            Screen::PayrollSettings => "people-payroll-settings",
            Screen::PayrollPosting => "people-payroll-posting",
            Screen::Roster => "people-roster",
            Screen::Explorer => "people-directory-explorer",
            Screen::OrgDrafts => "people-org-drafts",
            Screen::HrSettings => "people-hr-settings",
            Screen::RoleChoice => "people-work-role",
            Screen::Company => "people-company",
            Screen::PersonExplorer => "people-person-explorer",
            Screen::EvaluationList => "people-evaluation-list",
            Screen::OrgDraftRecord => "people-org-draft-record",
            Screen::OrgDraftReview => "people-org-draft-review",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::People => "People",
            Screen::Person => "Person",
            Screen::Runs => "Payroll runs",
            Screen::Run => "Payroll run",
            Screen::Leave => "Leave",
            Screen::Overtime => "Overtime",
            Screen::Payslips => "Payslips",
            Screen::RunPayslips => "Run payslips",
            Screen::Payslip => "Payslip",
            Screen::Benefits => "Benefits",
            Screen::MyBenefits => "My benefits",
            Screen::Benefit => "Benefit",
            Screen::LeaveAdmin => "Leave admin",
            Screen::LifecycleOpen => "Lifecycle open",
            Screen::LifecycleManage => "Lifecycle manage",
            Screen::HoldingTemplates => "Holding templates",
            Screen::EvaluationGraph => "Evaluation graph",
            Screen::EvaluationCycles => "Evaluation cycles",
            Screen::EvaluationCriteria => "Evaluation criteria",
            Screen::Enrollments => "Enrollments",
            Screen::BenefitPlan => "Benefit plan",
            Screen::Clearances => "Clearance checks",
            Screen::Clearance => "Clearance",
            Screen::HireHandoffs => "Hire handoffs",
            Screen::HireHandoff => "Hire handoff",
            Screen::PayrollMonth => "Payroll month",
            Screen::PayrollDashboard => "Payroll dashboard",
            Screen::Recoveries => "Payroll recoveries",
            Screen::Recovery => "Payroll recovery",
            Screen::AccessLanding => "Access landing",
            Screen::AccessUsers => "Access users",
            Screen::AccessRoles => "Access roles",
            Screen::AccessTeams => "Access teams",
            Screen::AccessOrganizations => "Access organizations",
            Screen::MoveReview => "Move review",
            Screen::Move => "Move item",
            Screen::EngagementSetup => "Engagement setup",
            Screen::PayrollMappings => "Payroll account mappings",
            Screen::Advances => "Payroll advances",
            Screen::Advance => "Payroll advance",
            Screen::PayrollSettings => "Payroll settings",
            Screen::PayrollPosting => "Payroll posting",
            Screen::Roster => "Roster",
            Screen::Explorer => "Directory explorer",
            Screen::OrgDrafts => "Organization drafts",
            Screen::HrSettings => "HR settings",
            Screen::RoleChoice => "Work role",
            Screen::Company => "Company",
            Screen::PersonExplorer => "Person explorer",
            Screen::EvaluationList => "Evaluation list",
            Screen::OrgDraftRecord => "Organization draft",
            Screen::OrgDraftReview => "Organization draft review",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 180
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn month_ok(text: &str) -> bool {
    payroll_month_ok(text.trim())
}

fn benefit_section_ok(section: &str) -> bool {
    section == "overview"
}

fn benefit_section(section: &str) -> Option<&'static str> {
    benefit_section_ok(section).then_some("overview")
}

fn benefit_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn benefit_plan_section_ok(section: &str) -> bool {
    section == "overview"
}

fn benefit_plan_section(section: &str) -> Option<&'static str> {
    benefit_plan_section_ok(section).then_some("overview")
}

fn benefit_plan_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn benefit_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded
        && decoded != "."
        && decoded != ".."
        && !matches!(decoded.as_str(), "enrollments" | "mine" | "plans" | "records")
        && id_ok(&decoded))
    .then_some(decoded)
}

fn person_section_ok(section: &str) -> bool {
    matches!(section, "profile" | "work" | "pay" | "access")
}

fn person_section(section: &str) -> Option<&'static str> {
    person_section_ok(section).then_some(match section {
        "work" => "work",
        "pay" => "pay",
        "access" => "access",
        _ => "profile",
    })
}

fn person_query_ok(raw: &str, section: &str) -> bool {
    match record_section_from_raw(raw, &["profile", "work", "pay", "access"]) {
        Ok(Some(query)) => query == section,
        Ok(None) => true,
        Err(()) => false,
    }
}

fn person_explorer_section(section: &str) -> Option<&'static str> {
    Some(match section {
        "profile" | "history" | "working-time" => "profile",
        "employment" => "work",
        "compensation" => "pay",
        _ => return None,
    })
}

fn person_explorer_raw_section(section: &str) -> Option<&'static str> {
    person_explorer_section(section).map(|_| match section {
        "employment" => "employment",
        "compensation" => "compensation",
        "history" => "history",
        "working-time" => "working-time",
        _ => "profile",
    })
}

fn person_explorer_query_ok(raw: &str, section: &str) -> bool {
    match record_section_from_raw(
        raw,
        &[
            "profile",
            "work",
            "pay",
            "access",
            "employment",
            "compensation",
            "history",
            "working-time",
        ],
    ) {
        Ok(Some(query)) => {
            person_explorer_section(&query).or_else(|| person_section(&query)) == Some(section)
        }
        Ok(None) => true,
        Err(()) => false,
    }
}

fn clearance_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn hire_handoff_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn payslip_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn run_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn roster_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn level_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn level_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn level_section_ok(section: &str) -> bool {
    section == "overview" || section == "positions"
}

fn company_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn company_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn company_section_ok(section: &str) -> bool {
    matches!(
        section,
        "overview" | "people" | "positions" | "changes" | "settings"
    )
}

fn company_section(section: &str) -> Option<&'static str> {
    company_section_ok(section).then_some(match section {
        "people" => "people",
        "positions" => "positions",
        "changes" => "changes",
        "settings" => "settings",
        _ => "overview",
    })
}

fn position_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn position_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn position_section_ok(section: &str) -> bool {
    matches!(
        section,
        "overview" | "people" | "compensation" | "history" | "working-time"
    )
}

fn branch_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn branch_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn branch_section_ok(section: &str) -> bool {
    matches!(
        section,
        "overview" | "people" | "positions" | "changes" | "settings"
    )
}

fn team_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn team_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn team_section_ok(section: &str) -> bool {
    matches!(section, "overview" | "people" | "positions" | "approvals")
}

fn users_access_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn evaluation_cycles_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn evaluation_graph_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn evaluation_criteria_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn evaluation_list_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn organization_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn department_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn department_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn department_section_ok(section: &str) -> bool {
    matches!(section, "overview" | "people" | "positions" | "approvals")
}

fn unassigned_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn unassigned_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn unassigned_section_ok(section: &str) -> bool {
    matches!(section, "overview" | "positions")
}

fn person_list_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn directory_index_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn directory_status_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn org_draft_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn move_review_ok(kind: &str, id: &str, target_kind: &str, target_id: &str) -> bool {
    id_ok(kind)
        && id_ok(id)
        && id_ok(target_kind)
        && id_ok(target_id)
        && move_review_supported(kind.trim(), target_kind.trim())
}

fn move_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn payroll_month_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn payroll_month_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && month_ok(&decoded))
        .then_some(decoded)
}

fn payroll_currency_ok(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn payroll_month_currency(raw: &str) -> Option<Option<String>> {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Some(None);
    };
    let mut currency = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(key_raw)?;
        if key != "currency" {
            continue;
        }
        if currency.is_some() {
            return None;
        }
        let value = pct_decode(value_raw)?;
        if !payroll_currency_ok(&value) {
            return None;
        }
        currency = Some(value);
    }
    Some(currency)
}

fn payroll_month_entry(id: String, raw: &str) -> Entry {
    match payroll_month_currency(raw) {
        Some(currency) => Entry::Link(Link::PayrollMonth(id, currency)),
        None => Entry::Unavailable,
    }
}

fn payroll_month_rows_for_currency(
    rows: Vec<PayrollMonthRow>,
    currency: &Option<String>,
) -> Vec<PayrollMonthRow> {
    let Some(currency) = currency else {
        return rows;
    };
    rows.into_iter()
        .filter(|row| &row.currency == currency)
        .take(1)
        .collect()
}

struct PayrollMonthCurrencyPort {
    inner: Arc<dyn PeoplePort>,
    currency: Option<String>,
}

impl PeoplePort for PayrollMonthCurrencyPort {
    fn scope_stamp(&self) -> String {
        self.inner.scope_stamp()
    }

    fn list_people<'a>(&'a self) -> erpx_people_product_ui::port::Fut<'a, PersonPage> {
        self.inner.list_people()
    }

    fn get_person<'a>(
        &'a self,
        id: &'a str,
    ) -> erpx_people_product_ui::port::Fut<'a, Option<Person>> {
        self.inner.get_person(id)
    }

    fn list_runs<'a>(&'a self) -> erpx_people_product_ui::port::Fut<'a, RunPage> {
        self.inner.list_runs()
    }

    fn get_run<'a>(
        &'a self,
        id: &'a str,
    ) -> erpx_people_product_ui::port::Fut<'a, Option<Run>> {
        self.inner.get_run(id)
    }

    fn get_payroll_month<'a>(
        &'a self,
        month: &'a str,
    ) -> erpx_people_product_ui::port::Fut<'a, Vec<PayrollMonthRow>> {
        let inner = self.inner.clone();
        let currency = self.currency.clone();
        Box::pin(async move {
            let rows = inner.get_payroll_month(month).await?;
            Ok(payroll_month_rows_for_currency(rows, &currency))
        })
    }
}

fn runs_has_cursor(raw: &str) -> bool {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return false;
    };
    query.split('&').any(|pair| {
        let key = pair.split('=').next().unwrap_or_default();
        pct_decode(key).map_or(!key.is_empty(), |key| key == "cursor")
    })
}

fn payroll_runs_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"]) && !runs_has_cursor(raw)
}

fn payroll_dashboard_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"]) && !runs_has_cursor(raw)
}

fn recoveries_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn advances_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn payroll_settings_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn payroll_posting_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn payroll_posting_holding_only(context: &erpx_client::Context) -> bool {
    context.branch().is_none() && context.department().is_none()
}

fn lifecycle_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn hr_settings_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn leave_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn overtime_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn overtime_shift_ok(raw: &str) -> bool {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return true;
    };
    let mut shift: Option<String> = None;
    for pair in query.split('&') {
        let (name_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_key(name_raw) != "shift" {
            continue;
        }
        if shift.is_some() {
            return false;
        }
        let Some(value) = pct_decode(value_raw) else {
            return false;
        };
        shift = Some(value);
    }
    shift.map_or(true, |value| {
        value.trim() == value && value != "." && value != ".." && id_ok(&value)
    })
}

fn overtime_shift(raw: &str) -> Option<String> {
    let bare = raw.split('#').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query)?;
    let mut shift: Option<String> = None;
    for pair in query.split('&') {
        let (name_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_key(name_raw) != "shift" {
            continue;
        }
        if shift.is_some() {
            return None;
        }
        shift = Some(pct_decode(value_raw)?);
    }
    shift.filter(|value| value.trim() == value && value != "." && value != ".." && id_ok(value))
}

fn overtime_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

fn leave_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded
        && decoded != "."
        && decoded != ".."
        && decoded != "new"
        && id_ok(&decoded))
        .then_some(decoded)
}

fn drafts_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn pct_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(pct_hex)?;
            let low = bytes.get(index + 2).copied().and_then(pct_hex)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn pct_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn move_review_params(raw: &str) -> Option<(String, String, String, String)> {
    let bare = raw.split('#').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query)?;
    let mut kind = None;
    let mut id = None;
    let mut target_kind = None;
    let mut target_id = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(key_raw)?;
        let value = pct_decode(value_raw)?;
        let slot = match key.as_str() {
            "kind" => &mut kind,
            "id" => &mut id,
            "targetKind" => &mut target_kind,
            "targetId" => &mut target_id,
            _ => continue,
        };
        if slot.is_some() {
            return None;
        }
        slot.replace(value);
    }
    let kind = kind?;
    let id = id?;
    let target_kind = target_kind?;
    let target_id = target_id?;
    if kind.trim() != kind
        || id.trim() != id
        || target_kind.trim() != target_kind
        || target_id.trim() != target_id
    {
        return None;
    }
    move_review_ok(&kind, &id, &target_kind, &target_id)
        .then_some((kind, id, target_kind, target_id))
}

fn move_ok(kind: &str, id: &str) -> bool {
    matches!(kind, "person" | "position" | "department") && id_ok(id)
}

fn move_open_ok(kind: &str, id: &str) -> bool {
    kind.trim() == "position" && move_ok(kind.trim(), id)
}

fn move_screen(kind: &str) -> Screen {
    if kind == "position" {
        Screen::Move
    } else {
        Screen::MoveReview
    }
}

fn move_params(raw: &str) -> Option<(String, String)> {
    let bare = raw.split('#').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query)?;
    let mut kind = None;
    let mut id = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(key_raw)?;
        let value = pct_decode(value_raw)?;
        let slot = match key.as_str() {
            "kind" => &mut kind,
            "id" => &mut id,
            _ => continue,
        };
        if slot.is_some() {
            return None;
        }
        slot.replace(value);
    }
    let kind = kind?;
    let id = id?;
    if kind.trim() != kind || id.trim() != id {
        return None;
    }
    move_ok(&kind, &id).then_some((kind, id))
}

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn tenant_key(context: &erpx_client::Context, user: Option<&str>) -> String {
    let mut key = String::new();
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp(&mut key, context.branch().unwrap_or_default());
    stamp(&mut key, context.department().unwrap_or_default());
    stamp(&mut key, user.unwrap_or_default());
    key
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PortScope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> PortScope {
    PortScope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Person(String, &'static str),
    Run(String, &'static str),
    Payslip(String),
    Overtime(String),
    Leave(String),
    Benefit(String, &'static str),
    BenefitPlan(String, &'static str),
    Clearance(String),
    HireHandoff(String),
    PayrollMonth(String, Option<String>),
    Advance(String),
    Recovery(String),
    HrSettings(String),
    MoveReview(String, String, String, String),
    Move(String, String),
    RoleChoice(RoleEntry),
    Company(String, &'static str),
    PersonExplorer(String, &'static str),
    OrgDraftRecord(String),
    OrgDraftReview(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    List(Screen),
    Link(Link),
    Unavailable,
}

fn company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.len() <= 128
        && company.trim() == company
        && !company.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn decode_key(value: &str) -> String {
    pct_decode(&value.replace('+', " ")).unwrap_or_default()
}

fn query_param(raw: &str, key: &str) -> Option<String> {
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_key(name) == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct_decode(value)?);
        }
    }
    found
}

fn login_next(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return Some(raw.to_owned());
    }
    query_param(raw, "next").filter(|value| !value.is_empty())
}

fn login_expired(raw: Option<&str>) -> Option<bool> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return None;
    }
    (query_param(raw, "reason").as_deref() == Some("sign_in")).then_some(true)
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn has_credential_param(value: &str) -> bool {
    let query = match value
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
    {
        Some((_, query)) => query,
        None => return false,
    };
    query.split('&').any(|pair| {
        let name = decode_key(pair.split('=').next().unwrap_or(pair));
        let name = name.trim();
        ["code", "state", "token", "session_token", "error", "_rsc"]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
    })
}

fn account_login_href(next: Option<String>) -> String {
    let origin = crate::select::ACCOUNT_ORIGIN;
    match next.filter(|value| {
        if !erpx_ui::valid_return_path(value) || has_credential_param(value) {
            return false;
        }
        let Some(decoded) = pct_decode(
            value
                .split('#')
                .next()
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default(),
        ) else {
            return false;
        };
        decoded != "/login"
            && !matches!(
                decoded.split('/').nth(1),
                Some("sso" | "api" | "login" | "product-entry")
            )
    }) {
        Some(next) => format!("{origin}/login?next={}", pct_encode(&next)),
        None => format!("{origin}/login"),
    }
}

fn launch_params(raw: &str) -> Option<(String, String)> {
    if raw.contains('#') {
        return None;
    }
    let query = raw.split_once('?').map(|(_, query)| query)?;
    let mut company = None;
    let mut next = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return None;
        }
        let (key_raw, value_raw) = pair.split_once('=')?;
        let key = pct_decode(key_raw)?;
        let value = pct_decode(value_raw)?;
        match key.as_str() {
            "companyId" if company.is_none() => company = Some(value),
            "next" if next.is_none() => next = Some(value),
            _ => return None,
        }
    }
    let company = company?;
    if !company_ok(&company) {
        return None;
    }
    let next = next?;
    if next.is_empty()
        || next.len() > 2048
        || next.trim() != next
        || next.contains('\\')
        || next.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    Some((company, next))
}

fn launch_entry(slug: &str, raw: &str) -> Entry {
    let Some((_, next)) = launch_params(raw) else {
        return Entry::Unavailable;
    };
    let path = next.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[2] != slug
        || parts[3..]
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return Entry::Unavailable;
    }
    match entry_for(slug, Some(next)) {
        Entry::Nav => Entry::List(Screen::Home),
        other => other,
    }
}

fn launch_denied(raw: Option<&str>, company: &str) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    if raw.split(['?', '#']).next() != Some("/launch") {
        return false;
    }
    launch_params(raw).map_or(true, |(bound, _)| bound != company)
}

fn role_entry_for(slug: &str, raw: &str) -> Entry {
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query);
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if role.next.split('/').nth(2) != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn work_role_path_bad(path: &str) -> bool {
    let bytes = path.as_bytes();
    let mut at = 0;
    while at + 2 < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap_or_default();
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                if value == 0x2f || value == 0x5c || value < 0x20 {
                    return true;
                }
            }
        }
        at += 1;
    }
    false
}

fn work_role_from(slug: &str, encoded: &str) -> Option<String> {
    if encoded.is_empty() || encoded.len() > 2000 {
        return None;
    }
    let decoded = pct_decode(encoded)?;
    if decoded.is_empty()
        || decoded.len() > 2000
        || decoded.bytes().any(|byte| byte <= 0x20 || byte == 0x7f)
        || !decoded.starts_with("/holdings/")
    {
        return None;
    }
    let path = decoded.split(['?', '#']).next().unwrap_or_default();
    if path.contains('\\') || work_role_path_bad(path) {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 3 || parts[0] != "" || parts[1] != "holdings" || parts[2] != slug {
        return None;
    }
    if parts[3..]
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return None;
    }
    Some(decoded)
}

fn work_role_entry_for(slug: &str, raw: &str) -> Entry {
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query);
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let mut found: Option<String> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = pct_decode(key_raw) else {
            return Entry::Unavailable;
        };
        if key != "from" {
            continue;
        }
        if found.is_some() {
            return Entry::Unavailable;
        }
        let Some(next) = work_role_from(slug, value_raw) else {
            return Entry::Unavailable;
        };
        found = Some(next);
    }
    let Some(next) = found else {
        return Entry::Unavailable;
    };
    Entry::Link(Link::RoleChoice(RoleEntry {
        company: String::new(),
        next,
        changed: false,
    }))
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path == "/launch" {
        return launch_entry(slug, &raw);
    }
    if path == "/choose-work-role" || path.starts_with("/choose-work-role/") {
        if path != "/choose-work-role" {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, &raw);
    }
    if path == "/work-role" || path.starts_with("/work-role/") {
        if path != "/work-role" {
            return Entry::Unavailable;
        }
        return work_role_entry_for(slug, &raw);
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, &raw);
        }
        let access = entry_for_holding_users_access(path, slug, &raw);
        if access != Entry::Nav {
            return access;
        }
        let benefits = entry_for_holding_benefits(path, slug, &raw);
        if benefits != Entry::Nav {
            return benefits;
        }
        let cycles = entry_for_holding_evaluation_cycles(path, slug, &raw);
        if cycles != Entry::Nav {
            return cycles;
        }
        let graph = entry_for_holding_evaluation_graph(path, slug, &raw);
        if graph != Entry::Nav {
            return graph;
        }
        let criteria = entry_for_holding_evaluation_criteria(path, slug, &raw);
        if criteria != Entry::Nav {
            return criteria;
        }
        let evaluation_list = entry_for_holding_evaluation_list(path, slug, &raw);
        if evaluation_list != Entry::Nav {
            return evaluation_list;
        }
        let review = entry_for_holding_move_review(path, slug, &raw);
        if review != Entry::Nav {
            return review;
        }
        let mov = entry_for_holding_move(path, slug, &raw);
        if mov != Entry::Nav {
            return mov;
        }
        let payroll_month = entry_for_holding_payroll_month(path, slug, &raw);
        if payroll_month != Entry::Nav {
            return payroll_month;
        }
        let clearance = entry_for_holding_clearance(path, slug, &raw);
        if clearance != Entry::Nav {
            return clearance;
        }
        let hire_handoff = entry_for_holding_hire_handoff(path, slug, &raw);
        if hire_handoff != Entry::Nav {
            return hire_handoff;
        }
        let payslip = entry_for_holding_payslip(path, slug, &raw);
        if payslip != Entry::Nav {
            return payslip;
        }
        let payroll_dashboard = entry_for_holding_payroll_dashboard(path, slug, &raw);
        if payroll_dashboard != Entry::Nav {
            return payroll_dashboard;
        }
        let recoveries = entry_for_holding_payroll_recoveries(path, slug, &raw);
        if recoveries != Entry::Nav {
            return recoveries;
        }
        let advances = entry_for_holding_payroll_advances(path, slug, &raw);
        if advances != Entry::Nav {
            return advances;
        }
        let payroll_settings = entry_for_holding_payroll_settings(path, slug, &raw);
        if payroll_settings != Entry::Nav {
            return payroll_settings;
        }
        let payroll_runs = entry_for_holding_payroll_runs(path, slug, &raw);
        if payroll_runs != Entry::Nav {
            return payroll_runs;
        }
        let lifecycle = entry_for_holding_lifecycle(path, slug, &raw);
        if lifecycle != Entry::Nav {
            return lifecycle;
        }
        let hr_settings = entry_for_holding_hr_settings(path, slug, &raw);
        if hr_settings != Entry::Nav {
            return hr_settings;
        }
        let drafts = entry_for_holding_org_drafts(path, slug, &raw);
        if drafts != Entry::Nav {
            return drafts;
        }
        let organization = entry_for_holding_organization(path, slug, &raw);
        if organization != Entry::Nav {
            return organization;
        }
        let leave = entry_for_holding_leave(path, slug, &raw);
        if leave != Entry::Nav {
            return leave;
        }
        let people_payroll = entry_for_holding_people_payroll(path, slug, &raw);
        if people_payroll != Entry::Nav {
            return people_payroll;
        }
        let overtime = entry_for_holding_overtime(path, slug, &raw);
        if overtime != Entry::Nav {
            return overtime;
        }
        let level = entry_for_holding_directory_level(path, slug, &raw);
        if level != Entry::Nav {
            return level;
        }
        let company = entry_for_holding_directory_company(path, slug, &raw);
        if company != Entry::Nav {
            return company;
        }
        let position = entry_for_holding_directory_position(path, slug, &raw);
        if position != Entry::Nav {
            return position;
        }
        let team = entry_for_holding_directory_team(path, slug, &raw);
        if team != Entry::Nav {
            return team;
        }
        let branch = entry_for_holding_directory_branch(path, slug, &raw);
        if branch != Entry::Nav {
            return branch;
        }
        let department = entry_for_holding_directory_department(path, slug, &raw);
        if department != Entry::Nav {
            return department;
        }
        let unassigned = entry_for_holding_directory_unassigned(path, slug, &raw);
        if unassigned != Entry::Nav {
            return unassigned;
        }
        let person_list = entry_for_holding_directory_person_list(path, slug, &raw);
        if person_list != Entry::Nav {
            return person_list;
        }
        let directory_index = entry_for_holding_directory_index(path, slug, &raw);
        if directory_index != Entry::Nav {
            return directory_index;
        }
        let directory_status = entry_for_holding_directory_status(path, slug, &raw);
        if directory_status != Entry::Nav {
            return directory_status;
        }
        let person = entry_for_holding_directory_person(path, slug, &raw);
        if person != Entry::Nav {
            return person;
        }
        let org_index = entry_for_holding_org_index(path, slug);
        if org_index != Entry::Nav {
            return org_index;
        }
        let profiles = entry_for_holding_profiles(path, slug, &raw);
        if profiles != Entry::Nav {
            return profiles;
        }
        return entry_for_holding_roster(path, slug, &raw);
    }
    if !slug.is_empty() && matches!(path, "" | "/") {
        return root_benefits_entry(&raw);
    }
    if !path.starts_with("/people/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "people" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[0] == "" && parts[1] == "people" && parts[2] == slug {
        return match parts[3] {
            "clearance" if clearance_query_ok(&raw) => Entry::List(Screen::Clearances),
            "hire-handoff" if hire_handoff_query_ok(&raw) => Entry::List(Screen::HireHandoffs),
            "roster" if roster_query_ok(&raw) => Entry::List(Screen::Roster),
            "users-access" if users_access_query_ok(&raw) => Entry::List(Screen::AccessLanding),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() == 7 && parts[0] == "" && parts[1] == "people" && parts[2] == slug {
        let id = parts[5];
        if parts[3] == "@record"
            && parts[4] == "benefit"
            && id.trim() == id
            && id_ok(id)
            && benefit_query_ok(&raw)
        {
            if let Some(section) = benefit_section(parts[6]) {
                return Entry::Link(Link::Benefit(id.to_owned(), section));
            }
        }
        return Entry::Unavailable;
    }
    if parts.len() == 6 && parts[0] == "" && parts[1] == "people" && parts[2] == slug {
        if parts[3] == "@record" {
            let id = parts[5];
            if parts[4] == "benefit"
                && id.trim() == id
                && id_ok(id)
                && benefit_query_ok(&raw)
            {
                return Entry::Link(Link::Benefit(id.to_owned(), "overview"));
            }
            return Entry::Unavailable;
        }
        let id = parts[4];
        if parts[3] == "benefit"
            && id.trim() == id
            && id_ok(id)
            && benefit_query_ok(&raw)
        {
            if let Some(section) = benefit_section(parts[5]) {
                return Entry::Link(Link::Benefit(id.to_owned(), section));
            }
        }
        return Entry::Unavailable;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "people" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "person" => Entry::Link(Link::Person(id.to_owned(), "profile")),
        "run" if run_query_ok(&raw) => Entry::Link(Link::Run(id.to_owned(), "overview")),
        "payslip" if payslip_query_ok(&raw) => Entry::Link(Link::Payslip(id.to_owned())),
        "benefit" if benefit_query_ok(&raw) => Entry::Link(Link::Benefit(id.to_owned(), "overview")),
        "benefit-plan" => Entry::Link(Link::BenefitPlan(id.to_owned(), "overview")),
        "clearance" if clearance_query_ok(&raw) => Entry::Link(Link::Clearance(id.to_owned())),
        "hire-handoff" if hire_handoff_query_ok(&raw) => Entry::Link(Link::HireHandoff(id.to_owned())),
        "payroll-month" if month_ok(id) && payroll_month_query_ok(&raw) => {
            payroll_month_entry(id.to_owned(), &raw)
        }
        "users-access" if users_access_query_ok(&raw) => match id {
            "users" => Entry::List(Screen::AccessUsers),
            "roles" => Entry::List(Screen::AccessRoles),
            "teams" => Entry::List(Screen::AccessTeams),
            "organizations" => Entry::List(Screen::AccessOrganizations),
            _ => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn roster_scope_ok(parts: &[&str]) -> bool {
    let parts = match parts.last() {
        Some(&"@record") => &parts[..parts.len() - 1],
        _ => parts,
    };
    let ok = |part: &str| match pct_decode(part) {
        Some(decoded) => {
            decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded)
        }
        None => false,
    };
    match parts {
        [] => true,
        ["branches", id] => ok(id),
        ["departments", id] => ok(id),
        ["branches", branch, "departments", department] => ok(branch) && ok(department),
        _ => false,
    }
}

fn entry_for_holding_org_index(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.len() != org + 1 {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    Entry::Nav
}

fn entry_for_holding_profiles(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let index = parts.iter().rposition(|part| *part == "profiles");
    let Some(index) = index.filter(|index| *index >= 3) else {
        return Entry::Nav;
    };
    if parts.len() == index + 1 {
        if parts[2] != slug {
            return Entry::Unavailable;
        }
        if !roster_scope_ok(&parts[3..index]) {
            return Entry::Unavailable;
        }
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..index]) {
        return Entry::Unavailable;
    }
    match &parts[index + 1..] {
        [id] if id.trim() == *id && id_ok(id) && person_query_ok(raw, "profile") => {
            Entry::Link(Link::Person(id.to_string(), "profile"))
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_roster(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"roster") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 3 || !roster_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Roster)
}

fn entry_for_holding_directory_level(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"level")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !level_query_ok(raw) {
        return Entry::Unavailable;
    }
    let detail_ok = match &parts[org + 4..] {
        [] => true,
        [id] => level_segment_id(id).is_some(),
        [id, section] => level_segment_id(id).is_some() && level_section_ok(section),
        _ => false,
    };
    if !detail_ok {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_company(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"company")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !company_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 4..] {
        [] => Entry::List(Screen::Explorer),
        [id] => match company_segment_id(id) {
            Some(id) => Entry::Link(Link::Company(id, "overview")),
            None => Entry::Unavailable,
        },
        [id, section] => match (company_segment_id(id), company_section(section)) {
            (Some(id), Some(section)) => Entry::Link(Link::Company(id, section)),
            _ => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_directory_position(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"position")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !position_query_ok(raw) {
        return Entry::Unavailable;
    }
    let detail_ok = match &parts[org + 4..] {
        [] => true,
        [id] => position_segment_id(id).is_some(),
        [id, section] => position_segment_id(id).is_some() && position_section_ok(section),
        _ => false,
    };
    if !detail_ok {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_team(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"team")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !team_query_ok(raw) {
        return Entry::Unavailable;
    }
    let detail_ok = match &parts[org + 4..] {
        [] => true,
        [id] => team_segment_id(id).is_some(),
        [id, section] => team_segment_id(id).is_some() && team_section_ok(section),
        _ => false,
    };
    if !detail_ok {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_branch(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"branch")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !branch_query_ok(raw) {
        return Entry::Unavailable;
    }
    let detail_ok = match &parts[org + 4..] {
        [] => true,
        [id] => branch_segment_id(id).is_some(),
        [id, section] => branch_segment_id(id).is_some() && branch_section_ok(section),
        _ => false,
    };
    if !detail_ok {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_department(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"department")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !department_query_ok(raw) {
        return Entry::Unavailable;
    }
    let detail_ok = match &parts[org + 4..] {
        [] => true,
        [id] => department_segment_id(id).is_some(),
        [id, section] => department_segment_id(id).is_some() && department_section_ok(section),
        _ => false,
    };
    if !detail_ok {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_unassigned(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"unassigned")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !unassigned_query_ok(raw) {
        return Entry::Unavailable;
    }
    let detail_ok = match &parts[org + 4..] {
        [] => true,
        [id] => unassigned_segment_id(id).is_some(),
        [id, section] => unassigned_segment_id(id).is_some() && unassigned_section_ok(section),
        _ => false,
    };
    if !detail_ok {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_person_list(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"directory")
        || parts.get(org + 3) != Some(&"person")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    match &parts[org + 3..] {
        ["person"] => {
            if person_list_query_ok(raw) {
                Entry::List(Screen::Explorer)
            } else {
                Entry::Unavailable
            }
        }
        ["person", id] => {
            if id.trim() == *id && id_ok(id) && person_explorer_query_ok(raw, "profile") {
                Entry::Link(Link::PersonExplorer(id.to_string(), "profile"))
            } else {
                Entry::Unavailable
            }
        }
        _ => Entry::Nav,
    }
}

fn entry_for_holding_directory_index(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"directory") {
        return Entry::Nav;
    }
    if parts.len() != org + 3 {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !directory_index_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_status(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"directory") {
        return Entry::Nav;
    }
    if !matches!(parts.get(org + 3), Some(&"current") | Some(&"archived")) {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 4 || !directory_status_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_directory_person(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"directory") {
        return Entry::Nav;
    }
    let Some(&id) = parts.get(org + 3) else {
        return Entry::Nav;
    };
    if id == "person" && parts.len() >= org + 6 {
        if parts[2] != slug {
            return Entry::Unavailable;
        }
        if !roster_scope_ok(&parts[3..org]) {
            return Entry::Unavailable;
        }
        return match &parts[org + 3..] {
            ["person", id, section] => match person_explorer_raw_section(section) {
                Some(raw_section)
                    if id.trim() == *id
                        && id_ok(id)
                        && person_explorer_query_ok(
                            raw,
                            person_explorer_section(section).unwrap_or_default(),
                        ) =>
                {
                    Entry::Link(Link::PersonExplorer(id.to_string(), raw_section))
                }
                _ => Entry::Unavailable,
            },
            _ => Entry::Unavailable,
        };
    }
    if matches!(
        id,
        "branch"
            | "person"
            | "position"
            | "department"
            | "unassigned"
            | "current"
            | "team"
            | "level"
            | "levels"
            | "archived"
            | "company"
    ) {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    match &parts[org + 3..] {
        [id] => {
            if id.trim() == *id && id_ok(id) && person_query_ok(raw, "profile") {
                Entry::Link(Link::Person(id.to_string(), "profile"))
            } else {
                Entry::Unavailable
            }
        }
        [id, section] => match person_section(section) {
            Some(section) if id.trim() == *id && id_ok(id) && person_query_ok(raw, section) => {
                Entry::Link(Link::Person(id.to_string(), section))
            }
            _ => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_users_access(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"users-access") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !users_access_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 3..] {
        [] => Entry::List(Screen::AccessLanding),
        ["users"] => Entry::List(Screen::AccessUsers),
        ["roles"] => Entry::List(Screen::AccessRoles),
        ["teams"] => Entry::List(Screen::AccessTeams),
        ["organizations"] => Entry::List(Screen::AccessOrganizations),
        _ => Entry::Unavailable,
    }
}

fn root_benefits_entry(raw: &str) -> Entry {
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query);
    let Some(query) = query else {
        return Entry::Nav;
    };
    let mut found: Option<Option<String>> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = pct_decode(key_raw) else {
            return Entry::Unavailable;
        };
        if key != "product" {
            continue;
        }
        if found.is_some() {
            return Entry::Unavailable;
        }
        found = Some(pct_decode(value_raw));
    }
    match found {
        Some(Some(value)) if value == "benefits" => {
            if benefit_query_ok(raw) {
                Entry::List(Screen::Benefits)
            } else {
                Entry::Unavailable
            }
        }
        Some(Some(_)) => Entry::Nav,
        Some(None) => Entry::Unavailable,
        None => Entry::Nav,
    }
}

fn entry_for_holding_benefits(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"benefits") {
        return Entry::Nav;
    }
    if pct_decode(parts[2]).as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !benefit_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 2..] {
        [] => Entry::List(Screen::Benefits),
        ["enrollments"] => Entry::List(Screen::Enrollments),
        ["plans"] => Entry::List(Screen::Benefits),
        ["mine"] => Entry::List(Screen::MyBenefits),
        ["records", "benefit_plan", id] => match benefit_plan_segment_id(id) {
            Some(id) => Entry::Link(Link::BenefitPlan(id, "overview")),
            None => Entry::Unavailable,
        },
        ["records", "benefit_plan", id, section] => {
            match (benefit_plan_segment_id(id), benefit_plan_section(section)) {
                (Some(id), Some(section)) => Entry::Link(Link::BenefitPlan(id, section)),
                _ => Entry::Unavailable,
            }
        }
        ["records", ..] | ["enrollments", ..] | ["plans", ..] | ["mine", ..] => {
            Entry::Unavailable
        }
        [id] => match benefit_segment_id(id) {
            Some(id) => Entry::Link(Link::Benefit(id, "overview")),
            None => Entry::Unavailable,
        },
        [id, section] => {
            match (benefit_segment_id(id), benefit_section(section)) {
                (Some(id), Some(section)) => Entry::Link(Link::Benefit(id, section)),
                _ => Entry::Unavailable,
            }
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_evaluation_cycles(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"evaluation")
        || parts.get(org + 3) != Some(&"cycles")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 4 || !evaluation_cycles_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::EvaluationCycles)
}

fn entry_for_holding_evaluation_graph(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"evaluation")
        || parts.get(org + 3) != Some(&"graph")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 4 || !evaluation_graph_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::EvaluationGraph)
}

fn entry_for_holding_evaluation_criteria(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"evaluation")
        || parts.get(org + 3) != Some(&"criteria")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 4 || !evaluation_criteria_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::EvaluationCriteria)
}

fn entry_for_holding_evaluation_list(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"evaluation") {
        return Entry::Nav;
    }
    let tail = &parts[org + 3..];
    if !matches!(tail.first(), None | Some(&"") | Some(&"table") | Some(&"individual")) {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !matches!(tail, [] | ["table"] | ["individual"]) || !evaluation_list_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::EvaluationList)
}

fn entry_for_holding_organization(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"organization") {
        return Entry::Nav;
    }
    if parts.get(org + 3) == Some(&"drafts") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 3 || !organization_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_move_review(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"move")
        || parts.get(org + 3) != Some(&"review")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 4 || !move_query_ok(raw) {
        return Entry::Unavailable;
    }
    match move_review_params(raw) {
        Some((kind, id, target_kind, target_id)) => {
            Entry::Link(Link::MoveReview(kind, id, target_kind, target_id))
        }
        None => Entry::Unavailable,
    }
}

fn entry_for_holding_move(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"move") {
        return Entry::Nav;
    }
    if parts.len() != org + 3 && !(parts.len() == org + 4 && parts.get(org + 3) == Some(&"")) {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 3 || !move_query_ok(raw) {
        return Entry::Unavailable;
    }
    match move_params(raw) {
        Some((kind, id)) => Entry::Link(Link::Move(kind, id)),
        None => Entry::Unavailable,
    }
}

fn entry_for_holding_payroll_month(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"payroll")
        || parts.get(org + 3) != Some(&"records")
        || parts.get(org + 4) != Some(&"payroll_month")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !payroll_month_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 5..] {
        [id] => match payroll_month_segment_id(id) {
            Some(id) => payroll_month_entry(id, raw),
            None => Entry::Unavailable,
        },
        [id, section] if *section == "overview" => match payroll_month_segment_id(id) {
            Some(id) => payroll_month_entry(id, raw),
            None => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_clearance(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"clearance") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !clearance_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 3..] {
        [] => Entry::List(Screen::Clearances),
        [id] if id.trim() == *id && id_ok(id) => Entry::Link(Link::Clearance(id.to_string())),
        [id, section] if id.trim() == *id && id_ok(id) && *section == "overview" => {
            Entry::Link(Link::Clearance(id.to_string()))
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_hire_handoff(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"hire-handoffs") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !hire_handoff_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 3..] {
        [] => Entry::List(Screen::HireHandoffs),
        [id] if id.trim() == *id && id_ok(id) => {
            Entry::Link(Link::HireHandoff(id.to_string()))
        }
        [id, section] if id.trim() == *id && id_ok(id) && *section == "overview" => {
            Entry::Link(Link::HireHandoff(id.to_string()))
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_payslip(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people") || parts.get(org + 2) != Some(&"payslips") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !payslip_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 3..] {
        [] => Entry::List(Screen::Payslips),
        [id] if id.trim() == *id && id_ok(id) => Entry::Link(Link::Payslip(id.to_string())),
        [id, section] if id.trim() == *id && id_ok(id) && *section == "overview" => {
            Entry::Link(Link::Payslip(id.to_string()))
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_payroll_runs(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    let tail = parts.get(org + 3).copied();
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"payroll")
        || !matches!(tail, Some("runs" | "history"))
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !payroll_runs_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 4..] {
        [] => Entry::List(Screen::Runs),
        [..] if tail == Some("history") => Entry::Unavailable,
        [id] if id.trim() == *id && id_ok(id) => {
            Entry::Link(Link::Run(id.to_string(), "overview"))
        }
        [id, section] if id.trim() == *id && id_ok(id) && *section == "overview" => {
            Entry::Link(Link::Run(id.to_string(), "overview"))
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_payroll_dashboard(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"payroll")
        || parts.get(org + 3) != Some(&"dashboard")
    {
        return Entry::Nav;
    }
    if parts.len() != org + 4 {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !payroll_dashboard_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::PayrollDashboard)
}

fn entry_for_holding_payroll_recoveries(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"payroll")
        || parts.get(org + 3) != Some(&"recoveries")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !recoveries_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 4..] {
        [] => Entry::List(Screen::Recoveries),
        [id] if id.trim() == *id && id_ok(id) => {
            Entry::Link(Link::Recovery(id.to_string()))
        }
        [id, section] if id.trim() == *id && id_ok(id) && *section == "overview" => {
            Entry::Link(Link::Recovery(id.to_string()))
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_payroll_advances(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"payroll")
        || parts.get(org + 3) != Some(&"advances")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !advances_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 4..] {
        [] => Entry::List(Screen::Advances),
        [id] if id.trim() == *id && id_ok(id) => {
            Entry::Link(Link::Advance(id.to_string()))
        }
        [id, section] if id.trim() == *id && id_ok(id) && *section == "overview" => {
            Entry::Link(Link::Advance(id.to_string()))
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_payroll_settings(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"payroll")
        || parts.get(org + 3) != Some(&"settings")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    match &parts[org + 4..] {
        [] if payroll_settings_query_ok(raw) => Entry::List(Screen::PayrollSettings),
        ["posting"] if payroll_posting_query_ok(raw) => Entry::List(Screen::PayrollPosting),
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_lifecycle(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"hr-settings")
        || parts.get(org + 3) != Some(&"lifecycle")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if parts.len() != org + 4 || !lifecycle_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::LifecycleManage)
}

fn entry_for_holding_hr_settings(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"hr-settings")
    {
        return Entry::Nav;
    }
    if parts.len() != org + 3 {
        if parts.len() == org + 4
            && matches!(parts.get(org + 3), Some(&"leave") | Some(&"pay-groups") | Some(&"levels") | Some(&"templates") | Some(&"calendars"))
        {
            if parts[2] != slug
                || !roster_scope_ok(&parts[3..org])
                || !hr_settings_query_ok(raw)
            {
                return Entry::Unavailable;
            }
            return Entry::Link(Link::HrSettings(parts[org + 3].to_owned()));
        }
        return match parts.get(org + 3) {
            Some(&"") if parts.len() == org + 4 => Entry::Unavailable,
            _ => Entry::Nav,
        };
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !hr_settings_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::HrSettings)
}

fn entry_for_holding_overtime(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 {
        return Entry::Nav;
    }
    let (tail, detail_only): (&[&str], bool) = match &parts[3..] {
        ["overtime", tail @ ..] => (tail, false),
        ["@record", "overtime", tail @ ..] => (tail, true),
        _ => return Entry::Nav,
    };
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !overtime_query_ok(raw) || !overtime_shift_ok(raw) {
        return Entry::Unavailable;
    }
    if overtime_shift(raw).is_some() {
        return Entry::Unavailable;
    }
    match tail {
        [] if !detail_only => Entry::List(Screen::Overtime),
        [id] => match overtime_segment_id(id) {
            Some(id) => Entry::Link(Link::Overtime(id)),
            None => Entry::Unavailable,
        },
        [id, section] if *section == "overview" => match overtime_segment_id(id) {
            Some(id) => Entry::Link(Link::Overtime(id)),
            None => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_leave(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(1) != Some(&"holdings") || parts.get(3) != Some(&"leave") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    match &parts[3..] {
        ["leave"] | ["leave", "new"] if leave_query_ok(raw) => Entry::List(Screen::Leave),
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_people_payroll(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(1) != Some(&"holdings") {
        return Entry::Nav;
    }
    let Some(tasks) = (3..parts.len().saturating_sub(1))
        .rev()
        .find(|&index| parts[index] == "tasks" && parts[index + 1] == "people_payroll")
    else {
        return Entry::Nav;
    };
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    let scope = &parts[3..tasks];
    if !roster_scope_ok(scope) {
        return Entry::Unavailable;
    }
    let detail_only = scope.last() == Some(&"@record");
    if !leave_query_ok(raw) {
        return Entry::Unavailable;
    }
    let tail = &parts[tasks + 2..];
    let id = match tail {
        [] => Some(None),
        [id] => leave_segment_id(id).map(Some),
        [id, section] if *section == "overview" => leave_segment_id(id).map(Some),
        _ => None,
    };
    let Some(id) = id else {
        return Entry::Unavailable;
    };
    match (id, detail_only) {
        (_, false) => Entry::List(Screen::Leave),
        (None, true) => Entry::Unavailable,
        (Some(id), true) => Entry::Link(Link::Leave(id)),
    }
}

fn entry_for_holding_org_drafts(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"people")
        || parts.get(org + 2) != Some(&"organization")
        || parts.get(org + 3) != Some(&"drafts")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    match parts.len() {
        len if len == org + 4 => {
            if drafts_query_ok(raw) {
                Entry::List(Screen::OrgDrafts)
            } else {
                Entry::Unavailable
            }
        }
        len if len == org + 5 => {
            match (org_draft_segment_id(parts[org + 4]), drafts_query_ok(raw)) {
                (Some(id), true) => Entry::Link(Link::OrgDraftRecord(id)),
                _ => Entry::Unavailable,
            }
        }
        len if len == org + 6 && parts.get(org + 5) == Some(&"review") => {
            match (org_draft_segment_id(parts[org + 4]), drafts_query_ok(raw)) {
                (Some(id), true) => Entry::Link(Link::OrgDraftReview(id)),
                _ => Entry::Unavailable,
            }
        }
        _ => Entry::Unavailable,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::List(list) => Some((*list, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Person(..) => Screen::Person,
                Link::Run(..) => Screen::Run,
                Link::Payslip(_) => Screen::Payslip,
                Link::Overtime(_) => Screen::Overtime,
                Link::Benefit(..) => Screen::Benefit,
                Link::BenefitPlan(..) => Screen::BenefitPlan,
                Link::Clearance(_) => Screen::Clearance,
                Link::HireHandoff(_) => Screen::HireHandoff,
                Link::PayrollMonth(..) => Screen::PayrollMonth,
                Link::Advance(_) => Screen::Advance,
                Link::Recovery(_) => Screen::Recovery,
                Link::HrSettings(_) => Screen::HrSettings,
                Link::MoveReview(..) => Screen::MoveReview,
                Link::Move(kind, _) => move_screen(kind),
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Company(..) => Screen::Company,
                Link::PersonExplorer(..) => Screen::PersonExplorer,
                Link::OrgDraftRecord(_) => Screen::OrgDraftRecord,
                Link::OrgDraftReview(_) => Screen::OrgDraftReview,
                Link::Leave(_) => Screen::Leave,
            },
            Some(link.clone()),
        )),
    }
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_PEOPLE_ROUTE") {
            return Some(route);
        }
        if let Some(route) = synthesized_route(slug) {
            return Some(route);
        }
        crate::select::standalone_section_route(crate::select::Product::People)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_PEOPLE_PERSON_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/person/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PEOPLE_RUN_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/run/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PEOPLE_PAYSLIP_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/payslip/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PEOPLE_BENEFIT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/benefit/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PEOPLE_BENEFIT_PLAN_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/benefit-plan/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PEOPLE_CLEARANCE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/clearance/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PEOPLE_HIRE_HANDOFF_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/hire-handoff/{id}"));
    }
    crate::select::setting("ERPX_PEOPLE_PAYROLL_MONTH")
        .and_then(|value| clean_id(&value))
        .filter(|id| month_ok(id))
        .map(|id| format!("/people/{slug}/payroll-month/{id}"))
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    PeopleHome(port.0, slug)
}

#[component]
fn PeopleView(port: Port, slug: String) -> Element {
    PersonList(port.0, slug)
}

fn person_id_for_user(items: &[AccessEntry], user_id: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for item in items {
        if item.user_id.as_deref() != Some(user_id) {
            continue;
        }
        let Some(person_id) = item.person_id.as_deref() else {
            continue;
        };
        if person_id.trim() != person_id || !id_ok(person_id) {
            continue;
        }
        match &found {
            None => found = Some(person_id.to_owned()),
            Some(existing) if existing == person_id => {}
            Some(_) => return None,
        }
    }
    found
}

async fn resolve_person_id(port: &Arc<dyn PeoplePort>, id: &str) -> Option<String> {
    if let Ok(Some(person)) = port.get_person(id).await {
        if person.id == id {
            return Some(id.to_owned());
        }
    }
    let Ok(meta) = port.get_access_metadata().await else {
        return None;
    };
    if meta.root.trim().is_empty() {
        return None;
    }
    let mut cursor = String::new();
    let mut seen: Vec<String> = Vec::new();
    let mut exhausted = false;
    for _ in 0..100 {
        let page = port
            .list_access_entries(&meta.root, "", &cursor)
            .await
            .ok()?;
        for item in &page.items {
            if item.user_id.as_deref() == Some(id) {
                if let Some(person_id) = person_id_for_user(std::slice::from_ref(item), id) {
                    if !seen.contains(&person_id) {
                        seen.push(person_id);
                    }
                }
            }
        }
        if seen.len() > 1 {
            return None;
        }
        match page.next_cursor {
            Some(next) if !next.is_empty() && next != cursor => cursor = next,
            _ => {
                exhausted = true;
                break;
            }
        }
    }
    if !exhausted {
        return None;
    }
    let person_id = seen.into_iter().next()?;
    match port.get_person(&person_id).await {
        Ok(Some(person)) if person.id == person_id => Some(person_id),
        _ => None,
    }
}

#[component]
fn PersonView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    let scope_now = current_scope(&port.0);
    let mut held = use_signal(|| (scope_now, port.0.clone()));
    let (seen_scope, seen_port) = (*held.peek()).clone();
    if seen_scope != scope_now || !Arc::ptr_eq(&seen_port, &port.0) {
        held.set((scope_now, port.0.clone()));
    }
    let want = id.clone();
    let resolved = use_resource(move || {
        let want = want.clone();
        async move {
            let (fetched, source) = (*held.read()).clone();
            (fetched, resolve_person_id(&source, &want).await)
        }
    });
    match &*resolved.read() {
        Some((tag, Some(person_id))) if *tag == scope_now => {
            PersonRecordSection(port.0, slug, person_id.clone(), section.to_owned())
        }
        Some((tag, None)) if *tag == scope_now => rsx! {
            div { class: "ppl-root",
                section { class: "ppl-card", aria_label: "Person record",
                    p { class: "ppl-muted", role: "alert", "Person not found" }
                    a { class: "ppl-btn ppl-btn-ghost", href: "/holdings/{slug}/people-organization/people/directory", "Back to people" }
                }
            }
        },
        _ => rsx! {
            div { class: "ppl-root",
                section { class: "ppl-card", aria_label: "Person record",
                    p { class: "ppl-muted", "Loading…" }
                }
            }
        },
    }
}

#[component]
fn RunsView(port: Port, slug: String) -> Element {
    RunList(port.0, slug)
}

#[component]
fn PayrollDashboardView(port: Port, slug: String) -> Element {
    PayrollDashboard(port.0, slug)
}

#[component]
fn RunView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    RunRecordSection(port.0, slug, id, section.to_owned())
}

#[component]
fn LeaveRecordView(port: Port, slug: String, id: String) -> Element {
    let _ = &slug;
    let scope_now = current_scope(&port.0);
    let mut held = use_signal(|| (scope_now, port.0.clone()));
    let (seen_scope, seen_port) = (*held.peek()).clone();
    if seen_scope != scope_now || !Arc::ptr_eq(&seen_port, &port.0) {
        held.set((scope_now, port.0.clone()));
    }
    let want = id.clone();
    let detail = use_resource(move || {
        let want = want.clone();
        async move {
            let (fetched, source) = (*held.read()).clone();
            (fetched, source.get_leave(&want).await)
        }
    });
    let got = detail.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    match scoped_view((*got).as_ref(), scope_now) {
        View::Ready(item) if item.id == id => {
            let end = item.end_date.clone().unwrap_or_else(|| item.start_date.clone());
            let units = item
                .units
                .map_or_else(|| item.days.to_string(), |units| units.to_string());
            let status = if item.cancellation_state.as_deref() == Some("pending_review") {
                "Cancellation in review".to_owned()
            } else {
                item.state.replace('_', " ")
            };
            let note = item.decision_note.clone().unwrap_or_default();
            rsx! {
                section { class: "ppl-card ppl-detail", aria_label: "Leave request",
                    h2 { class: "ppl-h2", "Leave request" }
                    dl { class: "ppl-fields",
                        div { class: "ppl-field", dt { "Number" } dd { "{item.number}" } }
                        div { class: "ppl-field", dt { "Status" } dd { "{status}" } }
                        div { class: "ppl-field", dt { "First day" } dd { "{item.start_date}" } }
                        div { class: "ppl-field", dt { "Last day" } dd { "{end}" } }
                        div { class: "ppl-field", dt { "Calculated working days" } dd { "{units}" } }
                        if !note.trim().is_empty() {
                            div { class: "ppl-field", dt { "Decision reason" } dd { "{note}" } }
                        }
                    }
                    p { class: "ppl-muted", "Manage this request below." }
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Refresh"
                    }
                }
            }
        }
        View::Ready(_) | View::Fail(PeopleError::NotFound) => rsx! {
            section { class: "ppl-card", aria_label: "Leave request unavailable",
                h2 { class: "ppl-h2", "Leave request unavailable" }
                p { class: "ppl-muted", "This leave request is unavailable. It may not exist or belong to another workspace." }
            }
        },
        View::Fail(PeopleError::Unauthorized) => rsx! {
            section { class: "ppl-card", aria_label: "Leave request unavailable",
                h2 { class: "ppl-h2", "Leave request unavailable" }
                p { class: "ppl-muted", "{error_line(&PeopleError::Unauthorized)}" }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        },
        View::Fail(_) => rsx! {
            section { class: "ppl-card", aria_label: "Leave request unavailable",
                h2 { class: "ppl-h2", "Leave request unavailable" }
                p { class: "ppl-muted", "This leave request could not be loaded. It may belong to another workspace." }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        },
        View::Wait => rsx! {
            section { class: "ppl-card", aria_label: "Leave request",
                h2 { class: "ppl-h2", "Leave request" }
                p { class: "ppl-muted", "Loading…" }
            }
        },
    }
}

#[component]
fn LeaveView(port: Port, slug: String, id: String) -> Element {
    rsx! {
        if !id.is_empty() && id != "new" && id_ok(&id) {
            LeaveRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
        }
        { LeaveList(port.0, slug) }
    }
}

#[component]
fn OvertimeRecordView(port: Port, slug: String, id: String) -> Element {
    let _ = &slug;
    let scope_now = current_scope(&port.0);
    let mut held = use_signal(|| (scope_now, port.0.clone()));
    let (seen_scope, seen_port) = (*held.peek()).clone();
    if seen_scope != scope_now || !Arc::ptr_eq(&seen_port, &port.0) {
        held.set((scope_now, port.0.clone()));
    }
    let want = id.clone();
    let detail = use_resource(move || {
        let want = want.clone();
        async move {
            let (fetched, source) = (*held.read()).clone();
            (fetched, source.get_overtime(&want).await)
        }
    });
    let got = detail.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    match scoped_view((*got).as_ref(), scope_now) {
        View::Ready(item) if item.id == id => rsx! {
            section { class: "ppl-card ppl-detail", aria_label: "Overtime request",
                h2 { class: "ppl-h2", "Overtime request" }
                dl { class: "ppl-fields",
                    div { class: "ppl-field", dt { "When" } dd { "{overtime_range(item)}" } }
                    div { class: "ppl-field", dt { "Mode" } dd { "{item.details.mode}" } }
                    div { class: "ppl-field", dt { "Time zone" } dd { "{item.details.timezone}" } }
                    div { class: "ppl-field", dt { "Duration" } dd { "{overtime_minutes_text(item.minutes)}" } }
                    div { class: "ppl-field", dt { "Break" } dd { "{item.details.break_minutes} min" } }
                    div { class: "ppl-field", dt { "Reason" } dd { "{item.details.reason}" } }
                    if !item.details.late_explanation.trim().is_empty() {
                        div { class: "ppl-field", dt { "Explanation" } dd { "{item.details.late_explanation}" } }
                    }
                    div { class: "ppl-field", dt { "State" } dd { "{item.state}" } }
                    if !item.decision_note.trim().is_empty() {
                        div { class: "ppl-field", dt { "Decision note" } dd { "{item.decision_note}" } }
                    }
                }
                p { class: "ppl-muted", "Manage this request below." }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Refresh"
                }
            }
        },
        View::Ready(_) | View::Fail(PeopleError::NotFound) => rsx! {
            section { class: "ppl-card", aria_label: "Overtime request unavailable",
                h2 { class: "ppl-h2", "Overtime request unavailable" }
                p { class: "ppl-muted", "This overtime request is unavailable. It may not exist or belong to another workspace." }
            }
        },
        View::Fail(PeopleError::Unauthorized) => rsx! {
            section { class: "ppl-card", aria_label: "Overtime request unavailable",
                h2 { class: "ppl-h2", "Overtime request unavailable" }
                p { class: "ppl-muted", "{error_line(&PeopleError::Unauthorized)}" }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        },
        View::Fail(_) => rsx! {
            section { class: "ppl-card", aria_label: "Overtime request unavailable",
                h2 { class: "ppl-h2", "Overtime request unavailable" }
                p { class: "ppl-muted", "This overtime request could not be loaded. It may belong to another workspace." }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        },
        View::Wait => rsx! {
            section { class: "ppl-card", aria_label: "Overtime request",
                h2 { class: "ppl-h2", "Overtime request" }
                p { class: "ppl-muted", "Loading…" }
            }
        },
    }
}

#[component]
fn OvertimeView(port: Port, slug: String, id: String) -> Element {
    rsx! {
        if !id.is_empty() && id != "new" && id_ok(&id) {
            OvertimeRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
        }
        { OvertimeList(port.0, slug) }
    }
}

#[component]
fn PayslipsView(port: Port, slug: String) -> Element {
    PayslipList(port.0, slug)
}

#[component]
fn RunPayslipsView(port: Port, slug: String, run_id: String) -> Element {
    RunPayslipList(port.0, slug, run_id)
}

#[component]
fn PayslipView(port: Port, slug: String, id: String) -> Element {
    PayslipRecord(port.0, slug, id)
}

#[component]
fn BenefitsView(port: Port, slug: String) -> Element {
    BenefitsList(port.0, slug)
}

#[component]
fn MyBenefitsView(port: Port, slug: String) -> Element {
    MyBenefitsList(port.0, slug)
}

#[component]
fn BenefitView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    BenefitRecordSection(port.0, slug, id, section.to_owned())
}

#[component]
fn LeaveAdminView(port: Port, slug: String) -> Element {
    LeaveAdmin(port.0, slug)
}

#[component]
fn LifecycleOpenView(port: Port, slug: String) -> Element {
    LifecycleOpen(port.0, slug)
}

#[component]
fn LifecycleManageView(port: Port, slug: String) -> Element {
    LifecycleManage(port.0, slug)
}

#[component]
fn HrSettingsView(port: Port, slug: String, section: String) -> Element {
    HrSettingsSection(port.0, slug, section)
}

#[component]
fn OrgDraftsView(port: Port, slug: String) -> Element {
    OrgDraftList(port.0, slug)
}

#[component]
fn OrgDraftRecordView(port: Port, slug: String, id: String) -> Element {
    OrgDraftRecord(port.0, slug, id)
}

#[component]
fn OrgDraftReviewView(port: Port, slug: String, id: String) -> Element {
    OrgDraftReviewRecord(port.0, slug, id)
}

#[component]
fn HoldingTemplatesView(port: Port, slug: String) -> Element {
    HoldingTemplatesList(port.0, slug)
}

#[component]
fn EvaluationGraphView(port: Port, slug: String) -> Element {
    EvaluationGraph(port.0, slug)
}

#[component]
fn EvaluationCyclesView(port: Port, slug: String) -> Element {
    EvaluationCycles(port.0, slug)
}

#[component]
fn EvaluationCriteriaView(port: Port, slug: String) -> Element {
    EvaluationCriteria(port.0, slug)
}

#[component]
fn EvaluationListView(port: Port, slug: String) -> Element {
    EvaluationList(port.0, slug)
}

#[component]
fn EnrollmentsView(port: Port, slug: String) -> Element {
    BenefitsEnrollmentsList(port.0, slug)
}

#[component]
fn BenefitPlanView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    BenefitPlanRecordSection(port.0, slug, id, section.to_owned())
}

#[component]
fn CompanyView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    CompanyRecord(port.0, slug, id, section.to_owned())
}

#[component]
fn PersonExplorerView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    PersonExplorerRecord(port.0, slug, id, section.to_owned())
}

#[component]
fn ClearanceView(port: Port, slug: String, id: String) -> Element {
    ClearanceRecord(port.0, slug, id)
}

#[component]
fn HireHandoffsView(port: Port, slug: String) -> Element {
    HireHandoffList(port.0, slug)
}

#[component]
fn HireHandoffView(port: Port, slug: String, id: String) -> Element {
    HireHandoffRecord(port.0, slug, id)
}

#[component]
fn PayrollMonthView(port: Port, slug: String, id: String, currency: Option<String>) -> Element {
    let inner = port.0.clone();
    let seeded = use_signal(move || -> Arc<dyn PeoplePort> {
        Arc::new(PayrollMonthCurrencyPort { inner, currency })
    });
    PayrollMonthRecord(seeded.read().clone(), slug, id)
}

#[component]
fn MoveReviewView(
    port: Port,
    slug: String,
    kind: String,
    id: String,
    target_kind: String,
    target_id: String,
) -> Element {
    MoveReview(port.0, slug, kind, id, target_kind, target_id)
}

#[component]
fn PeopleMoveView(port: Port, slug: String, kind: String, id: String) -> Element {
    PeopleMove(port.0, slug, kind, id)
}

#[component]
fn AccessLandingView(port: Port, slug: String) -> Element {
    UsersAccessLanding(port.0, slug)
}

#[component]
fn AccessUsersView(port: Port, slug: String) -> Element {
    UsersAccessUsers(port.0, slug)
}

#[component]
fn AccessRolesView(port: Port, slug: String) -> Element {
    UsersAccessRoles(port.0, slug)
}

#[component]
fn AccessTeamsView(port: Port, slug: String) -> Element {
    UsersAccessTeams(port.0, slug)
}

#[component]
fn AccessOrganizationsView(port: Port, slug: String) -> Element {
    UsersAccessOrganizations(port.0, slug)
}

#[component]
fn EngagementSetupView(port: Port, slug: String) -> Element {
    EngagementSetup(port.0, slug)
}

#[component]
fn PayrollMappingsView(port: Port, slug: String) -> Element {
    PayrollMappings(port.0, slug)
}

#[component]
fn RecoveriesView(port: Port, slug: String) -> Element {
    RecoveryList(port.0, slug)
}

#[component]
fn AdvancesView(port: Port, slug: String) -> Element {
    AdvanceList(port.0, slug)
}

#[component]
fn AdvanceView(port: Port, slug: String, id: String) -> Element {
    AdvanceRecord(port.0, slug, id)
}

#[component]
fn RecoveryView(port: Port, slug: String, id: String) -> Element {
    RecoveryRecord(port.0, slug, id)
}

#[component]
fn PayrollSettingsView(port: Port, slug: String) -> Element {
    rsx! {
        { PayrollSettings(port.0.clone(), slug.clone()) }
        { PayrollMappings(port.0, slug) }
    }
}

#[component]
fn PayrollPostingView(port: Port, slug: String) -> Element {
    PayrollPosting(port.0, slug)
}

#[component]
fn RosterView(port: Port, slug: String) -> Element {
    RosterList(port.0, slug)
}

#[component]
fn ExplorerView(port: Port, slug: String) -> Element {
    ExplorerList(port.0, slug)
}

fn lookup(
    title: &str,
    placeholder: &str,
    mut text: Signal<String>,
    mut opened: Signal<Option<String>>,
    clear: Option<Signal<Option<String>>>,
    valid: fn(&str) -> bool,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "ppl-root",
            section { class: "ppl-card", aria_label: "{title}",
                h2 { class: "ppl-h", "{title}" }
                div { class: "ppl-form-actions",
                    input {
                        class: "ppl-input",
                        type: "text",
                        value: "{value}",
                        placeholder: "{placeholder}",
                        aria_label: "{placeholder}",
                        oninput: move |evt| text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = text.read().trim().to_owned();
                                if valid(&query) {
                                    opened.set(Some(query));
                                    if let Some(mut clear) = clear {
                                        clear.set(None);
                                    }
                                }
                            }
                        },
                    }
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        type: "button",
                        disabled: !valid(&value),
                        onclick: move |_| {
                            let query = text.read().trim().to_owned();
                            if valid(&query) {
                                opened.set(Some(query));
                                if let Some(mut clear) = clear {
                                    clear.set(None);
                                }
                            }
                        },
                        "Open"
                    }
                }
            }
        }
    }
}

fn sign_in_required(raw: Option<String>) -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let next = login_next(raw.as_deref());
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "ppl-root",
                erpx_ui::Login {
                    port: port,
                    next: next,
                    forgot_href: None,
                    verify_href: None,
                    session_expired: expired,
                }
            }
        },
        None => {
            let href = account_login_href(next);
            rsx! {
                div { class: "ppl-root",
                    section { class: "ppl-card", aria_label: "People sign in required",
                        h2 { class: "ppl-h", "Sign in required" }
                        p { class: "ppl-muted", "Sign in and choose a company workspace to open People." }
                        a { class: "ppl-btn", href: "{href}", "Sign in to Account" }
                    }
                }
            }
        }
    }
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

#[component]
fn RoleChoiceView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let confirm_port = port.0.clone();
    let confirm_company = company.clone();
    let confirm_next = next.clone();
    let mut epoch = use_signal(|| 0u64);
    let mut pick = use_signal(|| None::<RoleOption>);
    let mut revision = use_signal(|| 0i64);
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let company_key = company.clone();
    let next_key = confirm_next.clone();
    let mut sent = use_signal(|| None::<String>);
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
            if held_pick.is_none() && sent.read().is_none() {
                let next = next_key.clone();
                if let Some(option) = current_option(list, &company_key) {
                    if landing_path(&company_key, &next, &option.href)
                        == launch_path(&company_key, &next)
                    {
                        let path = launch_path(&company_key, &next);
                        sent.set(Some(path.clone()));
                        go(&path);
                    }
                }
            }
        }
    });
    let shown_options = match &got {
        Some(Ok(list)) => visible_options(list, &company),
        _ => Vec::new(),
    };
    let revoked = match &got {
        Some(Ok(list)) => roles_revoked(list, &company),
        _ => false,
    };
    let stamp = match &got {
        Some(Ok(list)) => list.revision,
        _ => 0,
    };
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "ppl-root",
            section { class: "ppl-card", aria_label: "Choose a work role",
                h2 { class: "ppl-h", "Choose a work role" }
                p { class: "ppl-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "ppl-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "ppl-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "ppl-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "ppl-muted", role: "alert", "{error}" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "ppl-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}",
                                strong { "{option.label}" }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        pick.set(Some(option.clone()));
                                        failure.set(String::new());
                                        done.set(None);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
                if let Some(option) = &selected {
                    strong { "{option.label}" }
                    if let Some(path) = done.read().clone() {
                        a { class: "ppl-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "ppl-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next = *epoch.read();
                                    epoch.set(next.wrapping_add(1));
                                    pick.set(None);
                                    return;
                                }
                                failure.set(String::new());
                                match confirm_port.select(&picked.id, picked.version, *revision.read()) {
                                    Ok(_) => {
                                        let path = launch_path(&confirm_company, &confirm_next);
                                        go(&path);
                                        done.set(Some(path));
                                    }
                                    Err(RoleError::Conflict(_)) => {
                                        failure.set(CHANGED.to_owned());
                                        let next = *epoch.read();
                                        epoch.set(next.wrapping_add(1));
                                        pick.set(None);
                                    }
                                    Err(_) => failure.set(FAIL.to_owned()),
                                }
                            },
                            "Use this role"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn PeopleStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("PEOPLE");
    let fallback = crate::select::context("PEOPLE");
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required(raw);
    }
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let opened = gate(held_context);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &stand.headers,
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut port_memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn PeoplePort>>)
    });
    let mut role_memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn RolePort>>)
    });
    let Gate::Open(context) = opened else {
        return sign_in_required(raw);
    };
    let tenant = tenant_key(&context, held_user.as_deref());
    let scope = scoped.expect("open gate carries a port scope");
    let current = port_memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpPeoplePort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = held_user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn PeoplePort> = Arc::new(http);
        port_memo.set((Some(scope.clone()), Some(built)));
    }
    let port: Arc<dyn PeoplePort> = port_memo
        .read()
        .clone()
        .1
        .expect("memoized people port");
    let role_current = role_memo.read().clone();
    if role_current.0.as_ref() != Some(&scope) || role_current.1.is_none() {
        let built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            scope.context.company().to_owned(),
            erpx_ui::live_transport(),
        ));
        role_memo.set((Some(scope.clone()), Some(built)));
    }
    let role_port: Arc<dyn RolePort> =
        role_memo.read().clone().1.expect("memoized people role port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let entry = if launch_denied(raw.as_deref(), scope.context.company()) {
        Entry::Unavailable
    } else {
        entry
    };
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Person(..)) => Screen::Person,
        Entry::Link(Link::Run(..)) => Screen::Run,
        Entry::Link(Link::Payslip(_)) => Screen::Payslip,
        Entry::Link(Link::Overtime(_)) => Screen::Overtime,
        Entry::Link(Link::Benefit(..)) => Screen::Benefit,
        Entry::Link(Link::BenefitPlan(..)) => Screen::BenefitPlan,
        Entry::Link(Link::Clearance(_)) => Screen::Clearance,
        Entry::Link(Link::HireHandoff(_)) => Screen::HireHandoff,
        Entry::Link(Link::PayrollMonth(..)) => Screen::PayrollMonth,
        Entry::Link(Link::Advance(_)) => Screen::Advance,
        Entry::Link(Link::Recovery(_)) => Screen::Recovery,
        Entry::Link(Link::HrSettings(_)) => Screen::HrSettings,
        Entry::Link(Link::MoveReview(..)) => Screen::MoveReview,
        Entry::Link(Link::Move(kind, _)) => move_screen(kind),
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Company(..)) => Screen::Company,
        Entry::Link(Link::PersonExplorer(..)) => Screen::PersonExplorer,
        Entry::Link(Link::OrgDraftRecord(_)) => Screen::OrgDraftRecord,
        Entry::Link(Link::OrgDraftReview(_)) => Screen::OrgDraftReview,
        Entry::Link(Link::Leave(_)) => Screen::Leave,
        Entry::List(list) => *list,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_person = match &entry {
        Entry::Link(Link::Person(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_person_section = match &entry {
        Entry::Link(Link::Person(_, section)) => *section,
        _ => "profile",
    };
    let linked_company = match &entry {
        Entry::Link(Link::Company(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_company_section = match &entry {
        Entry::Link(Link::Company(_, section)) => *section,
        _ => "overview",
    };
    let linked_person_explorer = match &entry {
        Entry::Link(Link::PersonExplorer(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_person_explorer_section = match &entry {
        Entry::Link(Link::PersonExplorer(_, section)) => *section,
        _ => "profile",
    };
    let linked_org_draft = match &entry {
        Entry::Link(Link::OrgDraftRecord(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_org_draft_review = match &entry {
        Entry::Link(Link::OrgDraftReview(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_run = match &entry {
        Entry::Link(Link::Run(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_run_section = match &entry {
        Entry::Link(Link::Run(_, section)) => *section,
        _ => "overview",
    };
    let linked_payslip = match &entry {
        Entry::Link(Link::Payslip(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_overtime = match &entry {
        Entry::Link(Link::Overtime(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_leave = match &entry {
        Entry::Link(Link::Leave(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_benefit = match &entry {
        Entry::Link(Link::Benefit(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_benefit_section = match &entry {
        Entry::Link(Link::Benefit(_, section)) => *section,
        _ => "overview",
    };
    let linked_benefit_plan = match &entry {
        Entry::Link(Link::BenefitPlan(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_benefit_plan_section = match &entry {
        Entry::Link(Link::BenefitPlan(_, section)) => *section,
        _ => "overview",
    };
    let linked_clearance = match &entry {
        Entry::Link(Link::Clearance(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_hire_handoff = match &entry {
        Entry::Link(Link::HireHandoff(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_payroll_month = match &entry {
        Entry::Link(Link::PayrollMonth(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_payroll_currency = match &entry {
        Entry::Link(Link::PayrollMonth(_, currency)) => currency.clone(),
        _ => None,
    };
    let linked_advance = match &entry {
        Entry::Link(Link::Advance(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_recovery = match &entry {
        Entry::Link(Link::Recovery(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_hr_settings = match &entry {
        Entry::Link(Link::HrSettings(section)) => section.clone(),
        _ => String::new(),
    };
    let linked_move_review = match &entry {
        Entry::Link(Link::MoveReview(kind, id, target_kind, target_id)) => {
            Some((kind.clone(), id.clone(), target_kind.clone(), target_id.clone()))
        }
        _ => None,
    };
    let linked_move = match &entry {
        Entry::Link(Link::Move(kind, id)) => Some((kind.clone(), id.clone())),
        _ => None,
    };
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let role_stamp = match &role_now {
        Some(role) => format!("{}-{}-{}", role.company, role.next, role.changed),
        None => String::new(),
    };
    let mut screen = use_signal(|| linked_screen);
    let mut person_text = use_signal(|| linked_person.clone().unwrap_or_default());
    let mut person_id = use_signal(|| linked_person.clone());
    let mut person_section = use_signal(|| linked_person_section);
    let mut company_text = use_signal(|| linked_company.clone().unwrap_or_default());
    let mut company_id = use_signal(|| linked_company.clone());
    let mut company_section = use_signal(|| linked_company_section);
    let mut person_explorer_text = use_signal(|| linked_person_explorer.clone().unwrap_or_default());
    let mut person_explorer_id = use_signal(|| linked_person_explorer.clone());
    let mut person_explorer_section = use_signal(|| linked_person_explorer_section);
    let mut org_draft_text = use_signal(|| linked_org_draft.clone().unwrap_or_default());
    let mut org_draft_id = use_signal(|| linked_org_draft.clone());
    let mut org_draft_review_text =
        use_signal(|| linked_org_draft_review.clone().unwrap_or_default());
    let mut org_draft_review_id = use_signal(|| linked_org_draft_review.clone());
    let mut run_text = use_signal(|| linked_run.clone().unwrap_or_default());
    let mut run_id = use_signal(|| linked_run.clone());
    let mut run_section = use_signal(|| linked_run_section);
    let run_payslips_text = use_signal(String::new);
    let run_payslips_id = use_signal(|| None::<String>);
    let mut payslip_text = use_signal(|| linked_payslip.clone().unwrap_or_default());
    let mut payslip_id = use_signal(|| linked_payslip.clone());
    let mut overtime_id = use_signal(|| linked_overtime.clone());
    let mut leave_id = use_signal(|| linked_leave.clone());
    let mut benefit_text = use_signal(|| linked_benefit.clone().unwrap_or_default());
    let mut benefit_id = use_signal(|| linked_benefit.clone());
    let mut benefit_section = use_signal(|| linked_benefit_section);
    let mut benefit_plan_text = use_signal(|| linked_benefit_plan.clone().unwrap_or_default());
    let mut benefit_plan_id = use_signal(|| linked_benefit_plan.clone());
    let mut benefit_plan_section = use_signal(|| linked_benefit_plan_section);
    let mut clearance_text = use_signal(|| linked_clearance.clone().unwrap_or_default());
    let mut clearance_id = use_signal(|| linked_clearance.clone());
    let mut hire_handoff_text = use_signal(|| linked_hire_handoff.clone().unwrap_or_default());
    let mut hire_handoff_id = use_signal(|| linked_hire_handoff.clone());
    let mut payroll_month_text = use_signal(|| linked_payroll_month.clone().unwrap_or_default());
    let mut payroll_month_id = use_signal(|| linked_payroll_month.clone());
    let mut payroll_currency = use_signal(|| linked_payroll_currency.clone());
    let mut advance_text = use_signal(|| linked_advance.clone().unwrap_or_default());
    let mut advance_id = use_signal(|| linked_advance.clone());
    let mut recovery_text = use_signal(|| linked_recovery.clone().unwrap_or_default());
    let mut recovery_id = use_signal(|| linked_recovery.clone());
    let mut hr_settings_section = use_signal(|| linked_hr_settings.clone());
    let mut move_kind_text = use_signal(|| {
        linked_move_review
            .as_ref()
            .map(|held| held.0.clone())
            .or_else(|| linked_move.as_ref().map(|held| held.0.clone()))
            .unwrap_or_default()
    });
    let mut move_id_text = use_signal(|| {
        linked_move_review
            .as_ref()
            .map(|held| held.1.clone())
            .or_else(|| linked_move.as_ref().map(|held| held.1.clone()))
            .unwrap_or_default()
    });
    let mut move_target_kind_text = use_signal(|| {
        linked_move_review
            .as_ref()
            .map(|held| held.2.clone())
            .unwrap_or_default()
    });
    let mut move_target_id_text = use_signal(|| {
        linked_move_review
            .as_ref()
            .map(|held| held.3.clone())
            .unwrap_or_default()
    });
    let mut move_review_held = use_signal(|| linked_move_review.clone());
    let mut move_held = use_signal(|| linked_move.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                if target == Screen::Overtime && link.is_none() {
                    overtime_id.set(None);
                }
                if target == Screen::Leave && link.is_none() {
                    leave_id.set(None);
                }
                if target == Screen::HrSettings
                    && !matches!(link, Some(Link::HrSettings(_)))
                {
                    hr_settings_section.set(String::new());
                }
                match link {
                    Some(Link::Person(id, section)) => {
                        person_text.set(id.clone());
                        person_id.set(Some(id));
                        person_section.set(section);
                    }
                    Some(Link::Company(id, section)) => {
                        company_text.set(id.clone());
                        company_id.set(Some(id));
                        company_section.set(section);
                    }
                    Some(Link::PersonExplorer(id, section)) => {
                        person_explorer_text.set(id.clone());
                        person_explorer_id.set(Some(id));
                        person_explorer_section.set(section);
                    }
                    Some(Link::OrgDraftRecord(id)) => {
                        org_draft_text.set(id.clone());
                        org_draft_id.set(Some(id));
                    }
                    Some(Link::OrgDraftReview(id)) => {
                        org_draft_review_text.set(id.clone());
                        org_draft_review_id.set(Some(id));
                    }
                    Some(Link::Run(id, section)) => {
                        run_text.set(id.clone());
                        run_id.set(Some(id));
                        run_section.set(section);
                    }
                    Some(Link::Payslip(id)) => {
                        payslip_text.set(id.clone());
                        payslip_id.set(Some(id));
                    }
                    Some(Link::Overtime(id)) => {
                        overtime_id.set(Some(id));
                    }
                    Some(Link::Leave(id)) => {
                        leave_id.set(Some(id));
                    }
                    Some(Link::Benefit(id, section)) => {
                        benefit_text.set(id.clone());
                        benefit_id.set(Some(id));
                        benefit_section.set(section);
                    }
                    Some(Link::BenefitPlan(id, section)) => {
                        benefit_plan_text.set(id.clone());
                        benefit_plan_id.set(Some(id));
                        benefit_plan_section.set(section);
                    }
                    Some(Link::Clearance(id)) => {
                        clearance_text.set(id.clone());
                        clearance_id.set(Some(id));
                    }
                    Some(Link::HireHandoff(id)) => {
                        hire_handoff_text.set(id.clone());
                        hire_handoff_id.set(Some(id));
                    }
                    Some(Link::PayrollMonth(id, currency)) => {
                        payroll_month_text.set(id.clone());
                        payroll_month_id.set(Some(id));
                        payroll_currency.set(currency.clone());
                    }
                    Some(Link::Advance(id)) => {
                        advance_text.set(id.clone());
                        advance_id.set(Some(id));
                    }
                    Some(Link::Recovery(id)) => {
                        recovery_text.set(id.clone());
                        recovery_id.set(Some(id));
                    }
                    Some(Link::HrSettings(section)) => {
                        hr_settings_section.set(section.clone());
                    }
                    Some(Link::MoveReview(kind, id, target_kind, target_id)) => {
                        move_kind_text.set(kind.clone());
                        move_id_text.set(id.clone());
                        move_target_kind_text.set(target_kind.clone());
                        move_target_id_text.set(target_id.clone());
                        move_review_held.set(Some((kind, id, target_kind, target_id)));
                    }
                    Some(Link::Move(kind, id)) => {
                        move_kind_text.set(kind.clone());
                        move_id_text.set(id.clone());
                        move_held.set(Some((kind, id)));
                        move_review_held.set(None::<(String, String, String, String)>);
                    }
                    Some(Link::RoleChoice(_)) => {}
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_person = person_id.read().clone();
    let open_person_section = *person_section.read();
    let open_company = company_id.read().clone();
    let open_company_section = *company_section.read();
    let open_person_explorer = person_explorer_id.read().clone();
    let open_org_draft = org_draft_id.read().clone();
    let open_org_draft_review = org_draft_review_id.read().clone();
    let open_person_explorer_section = *person_explorer_section.read();
    let open_run = run_id.read().clone();
    let open_run_section = *run_section.read();
    let open_run_payslips = run_payslips_id.read().clone();
    let open_payslip = payslip_id.read().clone();
    let open_overtime = overtime_id.read().clone();
    let open_leave = leave_id.read().clone();
    let open_benefit = benefit_id.read().clone();
    let open_benefit_section = *benefit_section.read();
    let open_benefit_plan = benefit_plan_id.read().clone();
    let open_benefit_plan_section = *benefit_plan_section.read();
    let open_clearance = clearance_id.read().clone();
    let open_hire_handoff = hire_handoff_id.read().clone();
    let open_payroll_month = payroll_month_id.read().clone();
    let open_payroll_currency = payroll_currency.read().clone();
    let open_advance = advance_id.read().clone();
    let open_recovery = recovery_id.read().clone();
    let open_hr_settings_section = hr_settings_section.read().clone();
    let open_move_review = move_review_held.read().clone();
    let open_move = move_held.read().clone();
    let move_kind = move_kind_text.read().clone();
    let move_id = move_id_text.read().clone();
    let move_target_kind = move_target_kind_text.read().clone();
    let move_target_id = move_target_id_text.read().clone();
    let move_review_gate = move_review_ok(&move_kind, &move_id, &move_target_kind, &move_target_id);
    let move_gate = move_open_ok(&move_kind, &move_id);
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "ppl-root",
                section { class: "ppl-card", aria_label: "People record link unavailable",
                    h2 { class: "ppl-h", "Record link unavailable" }
                    p { class: "ppl-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}-{tenant}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::People => rsx! {
            div { key: "{active.key()}-{tenant}",
                PeopleView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Person => rsx! {
            { lookup("Person", "Person ID", person_text, person_id, None, id_ok) }
            if let Some(id) = &open_person {
                div { key: "people-person-{id}-{tenant}",
                    PersonView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_person_section }
                }
            }
        },
        Screen::Runs => rsx! {
            div { key: "{active.key()}-{tenant}",
                RunsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PayrollDashboard => rsx! {
            div { key: "{active.key()}-{tenant}",
                PayrollDashboardView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Run => rsx! {
            { lookup("Payroll run", "Run ID", run_text, run_id, None, id_ok) }
            if let Some(id) = &open_run {
                div { key: "people-run-{id}-{tenant}",
                    RunView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_run_section }
                }
            }
        },
        Screen::Leave => rsx! {
            div { key: "{active.key()}-{open_leave.as_deref().unwrap_or_default()}-{tenant}",
                LeaveView { port: view.clone(), slug: slug.clone(), id: open_leave.clone().unwrap_or_default() }
            }
        },
        Screen::Overtime => rsx! {
            div { key: "{active.key()}-{open_overtime.as_deref().unwrap_or_default()}-{tenant}",
                OvertimeView { port: view.clone(), slug: slug.clone(), id: open_overtime.clone().unwrap_or_default() }
            }
        },
        Screen::Payslips => rsx! {
            div { key: "{active.key()}-{tenant}",
                PayslipsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RunPayslips => rsx! {
            { lookup("Run payslips", "Run ID", run_payslips_text, run_payslips_id, None, id_ok) }
            if let Some(id) = &open_run_payslips {
                div { key: "people-run-payslips-{id}-{tenant}",
                    RunPayslipsView { port: view.clone(), slug: slug.clone(), run_id: id.clone() }
                }
            }
        },
        Screen::Payslip => rsx! {
            { lookup("Payslip", "Payslip ID", payslip_text, payslip_id, None, id_ok) }
            if let Some(id) = &open_payslip {
                div { key: "people-payslip-{id}-{tenant}",
                    PayslipView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Benefits => rsx! {
            div { key: "{active.key()}-{tenant}",
                BenefitsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::MyBenefits => rsx! {
            div { key: "{active.key()}-{tenant}",
                MyBenefitsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Benefit => rsx! {
            { lookup("Benefit", "Benefit election ID", benefit_text, benefit_id, None, id_ok) }
            if let Some(id) = &open_benefit {
                if id_ok(id) {
                    div { key: "people-benefit-{id}-{tenant}",
                        BenefitView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_benefit_section }
                    }
                }
            }
        },
        Screen::LeaveAdmin => rsx! {
            div { key: "{active.key()}-{tenant}",
                LeaveAdminView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::LifecycleOpen => rsx! {
            div { key: "{active.key()}-{tenant}",
                LifecycleOpenView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::LifecycleManage => rsx! {
            div { key: "{active.key()}-{tenant}",
                LifecycleManageView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::HrSettings => rsx! {
            div { key: "people-hr-settings-{open_hr_settings_section}-{tenant}",
                HrSettingsView { port: view.clone(), slug: slug.clone(), section: open_hr_settings_section.clone() }
            }
        },
        Screen::RoleChoice => rsx! {
            div { key: "{Screen::RoleChoice.key()}-{tenant}-{role_stamp}",
                match &role_now {
                    Some(role) if role.company.is_empty() || role.company == scope.context.company() => rsx! {
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: if role.company.is_empty() { scope.context.company().to_owned() } else { role.company.clone() }, next: role.next.clone(), changed: role.changed }
                    },
                    _ => rsx! {
                        section { class: "ppl-card", aria_label: "People work role link unavailable",
                            h2 { class: "ppl-h", "Work role link unavailable" }
                            p { class: "ppl-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    },
                }
            }
        },
        Screen::OrgDrafts => rsx! {
            div { key: "{active.key()}-{tenant}",
                OrgDraftsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::OrgDraftRecord => rsx! {
            { lookup("Organization draft", "Draft ID", org_draft_text, org_draft_id, None, id_ok) }
            if let Some(id) = &open_org_draft {
                div { key: "people-org-draft-record-{id}-{tenant}",
                    OrgDraftRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::OrgDraftReview => rsx! {
            { lookup("Organization draft review", "Draft ID", org_draft_review_text, org_draft_review_id, None, id_ok) }
            if let Some(id) = &open_org_draft_review {
                div { key: "people-org-draft-review-{id}-{tenant}",
                    OrgDraftReviewView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::HoldingTemplates => rsx! {
            div { key: "{active.key()}-{tenant}",
                HoldingTemplatesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::EvaluationGraph => rsx! {
            div { key: "{active.key()}-{tenant}",
                EvaluationGraphView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::EvaluationCycles => rsx! {
            div { key: "{active.key()}-{tenant}",
                EvaluationCyclesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::EvaluationCriteria => rsx! {
            div { key: "{active.key()}-{tenant}",
                EvaluationCriteriaView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::EvaluationList => rsx! {
            div { key: "{active.key()}-{tenant}",
                EvaluationListView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Enrollments => rsx! {
            div { key: "{active.key()}-{tenant}",
                EnrollmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::BenefitPlan => rsx! {
            { lookup("Benefit plan", "Benefit plan ID", benefit_plan_text, benefit_plan_id, None, id_ok) }
            if let Some(id) = &open_benefit_plan {
                div { key: "people-benefit-plan-{id}-{tenant}",
                    BenefitPlanView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_benefit_plan_section }
                }
            }
        },
        Screen::Clearances => rsx! {
            { lookup("Clearance checks", "Clearance case ID", clearance_text, clearance_id, None, id_ok) }
            if let Some(id) = &open_clearance {
                div { key: "people-clearance-{id}-{tenant}",
                    ClearanceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Clearance => rsx! {
            { lookup("Clearance", "Clearance case ID", clearance_text, clearance_id, None, id_ok) }
            if let Some(id) = &open_clearance {
                div { key: "people-clearance-{id}-{tenant}",
                    ClearanceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::HireHandoffs => rsx! {
            div { key: "{active.key()}-{tenant}",
                HireHandoffsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::HireHandoff => rsx! {
            { lookup("Hire handoff", "Handoff ID", hire_handoff_text, hire_handoff_id, None, id_ok) }
            if let Some(id) = &open_hire_handoff {
                div { key: "people-hire-handoff-{id}-{tenant}",
                    HireHandoffView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PayrollMonth => rsx! {
            { lookup("Payroll month", "Payroll month (YYYY-MM)", payroll_month_text, payroll_month_id, Some(payroll_currency), month_ok) }
            if let Some(id) = &open_payroll_month {
                if month_ok(id) {
                    div { key: "people-payroll-month-{id}-{tenant}-{open_payroll_currency.as_deref().unwrap_or_default()}",
                        PayrollMonthView { port: view.clone(), slug: slug.clone(), id: id.clone(), currency: open_payroll_currency.clone() }
                    }
                }
            }
        },
        Screen::AccessLanding => rsx! {
            div { key: "{active.key()}-{tenant}",
                AccessLandingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AccessUsers => rsx! {
            div { key: "{active.key()}-{tenant}",
                AccessUsersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AccessRoles => rsx! {
            div { key: "{active.key()}-{tenant}",
                AccessRolesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AccessTeams => rsx! {
            div { key: "{active.key()}-{tenant}",
                AccessTeamsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AccessOrganizations => rsx! {
            div { key: "{active.key()}-{tenant}",
                AccessOrganizationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::MoveReview => rsx! {
            div { class: "ppl-root",
                section { class: "ppl-card", aria_label: "Move review",
                    h2 { class: "ppl-h", "Move review" }
                    div { class: "ppl-form-actions",
                        input {
                            class: "ppl-input",
                            type: "text",
                            value: "{move_kind}",
                            placeholder: "Move kind",
                            aria_label: "Move kind",
                            oninput: move |evt| move_kind_text.set(evt.value()),
                        }
                        input {
                            class: "ppl-input",
                            type: "text",
                            value: "{move_id}",
                            placeholder: "Move ID",
                            aria_label: "Move ID",
                            oninput: move |evt| move_id_text.set(evt.value()),
                        }
                        input {
                            class: "ppl-input",
                            type: "text",
                            value: "{move_target_kind}",
                            placeholder: "Target kind",
                            aria_label: "Target kind",
                            oninput: move |evt| move_target_kind_text.set(evt.value()),
                        }
                        input {
                            class: "ppl-input",
                            type: "text",
                            value: "{move_target_id}",
                            placeholder: "Target ID",
                            aria_label: "Target ID",
                            oninput: move |evt| move_target_id_text.set(evt.value()),
                        }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            type: "button",
                            disabled: !move_review_gate,
                            onclick: move |_| {
                                let kind = move_kind_text.read().trim().to_owned();
                                let id = move_id_text.read().trim().to_owned();
                                let target_kind = move_target_kind_text.read().trim().to_owned();
                                let target_id = move_target_id_text.read().trim().to_owned();
                                if move_review_ok(&kind, &id, &target_kind, &target_id) {
                                    move_review_held.set(Some((kind, id, target_kind, target_id)));
                                }
                            },
                            "Open"
                        }
                    }
                }
            }
            if let Some((kind, id, target_kind, target_id)) = &open_move_review {
                if move_review_ok(kind, id, target_kind, target_id) {
                    div { key: "people-move-review-{kind}-{id}-{target_kind}-{target_id}-{tenant}",
                        MoveReviewView {
                            port: view.clone(),
                            slug: slug.clone(),
                            kind: kind.clone(),
                            id: id.clone(),
                            target_kind: target_kind.clone(),
                            target_id: target_id.clone(),
                        }
                    }
                }
            }
        },
        Screen::Move => rsx! {
            div { class: "ppl-root",
                section { class: "ppl-card", aria_label: "Move item",
                    h2 { class: "ppl-h", "Move item" }
                    div { class: "ppl-form-actions",
                        input {
                            class: "ppl-input",
                            type: "text",
                            value: "{move_kind}",
                            placeholder: "Move kind",
                            aria_label: "Move kind",
                            oninput: move |evt| move_kind_text.set(evt.value()),
                        }
                        input {
                            class: "ppl-input",
                            type: "text",
                            value: "{move_id}",
                            placeholder: "Move ID",
                            aria_label: "Move ID",
                            oninput: move |evt| move_id_text.set(evt.value()),
                        }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            type: "button",
                            disabled: !move_gate,
                            onclick: move |_| {
                                let kind = move_kind_text.read().trim().to_owned();
                                let id = move_id_text.read().trim().to_owned();
                                if move_open_ok(&kind, &id) {
                                    move_held.set(Some((kind, id)));
                                }
                            },
                            "Open"
                        }
                    }
                }
            }
            if let Some((kind, id)) = &open_move {
                if move_open_ok(kind, id) {
                    div { key: "people-move-{kind}-{id}-{tenant}",
                        PeopleMoveView {
                            port: view.clone(),
                            slug: slug.clone(),
                            kind: kind.clone(),
                            id: id.clone(),
                        }
                    }
                }
            }
        },
        Screen::EngagementSetup => rsx! {
            div { key: "{active.key()}-{tenant}",
                EngagementSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PayrollMappings => rsx! {
            div { key: "{active.key()}-{tenant}",
                PayrollMappingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Advances => rsx! {
            div { key: "{active.key()}-{tenant}",
                AdvancesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Advance => rsx! {
            { lookup("Payroll advance", "Advance ID", advance_text, advance_id, None, id_ok) }
            if let Some(id) = &open_advance {
                if id_ok(id) {
                    div { key: "people-payroll-advance-{id}-{tenant}",
                        AdvanceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::PayrollSettings => rsx! {
            div { key: "{active.key()}-{tenant}",
                PayrollSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PayrollPosting => rsx! {
            if payroll_posting_holding_only(&scope.context) {
                div { key: "{active.key()}-{tenant}",
                    PayrollPostingView { port: view.clone(), slug: slug.clone() }
                }
            } else {
                div { class: "ppl-root",
                    section { class: "ppl-card", aria_label: "Payroll posting unavailable",
                        h2 { class: "ppl-h", "Payroll posting unavailable" }
                        p { class: "ppl-muted", "Payroll posting setup requires Company scope. Switch to the holding workspace to continue." }
                    }
                }
            }
        },
        Screen::Recoveries => rsx! {
            div { key: "{active.key()}-{tenant}",
                RecoveriesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Recovery => rsx! {
            { lookup("Payroll recovery", "Recovery ID", recovery_text, recovery_id, None, id_ok) }
            if let Some(id) = &open_recovery {
                if id_ok(id) {
                    div { key: "people-payroll-recovery-{id}-{tenant}",
                        RecoveryView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::Roster => rsx! {
            div { key: "{active.key()}-{tenant}",
                RosterView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Explorer => rsx! {
            div { key: "{active.key()}-{tenant}",
                ExplorerView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Company => rsx! {
            { lookup("Company", "Company ID", company_text, company_id, None, id_ok) }
            if let Some(id) = &open_company {
                div { key: "people-company-{id}-{tenant}",
                    CompanyView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_company_section }
                }
            }
        },
        Screen::PersonExplorer => rsx! {
            { lookup("Person explorer", "Person ID", person_explorer_text, person_explorer_id, None, id_ok) }
            if let Some(id) = &open_person_explorer {
                div { key: "people-person-explorer-{id}-{tenant}",
                    PersonExplorerView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_person_explorer_section }
                }
            }
        },
    };
    rsx! {
        nav { class: "ppl-form-actions", aria_label: "People screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "ppl-btn" } else { "ppl-btn ppl-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AccessEntry, Arc, Entry, Gate, Link, PayrollMonthRow, PeopleError, PeoplePort, Person,
        PersonPage, Run, RunPage, Screen, benefit_plan_section, benefit_plan_section_ok,
        benefit_plan_segment_id, benefit_query_ok, benefit_segment_id,
        benefit_section, benefit_section_ok, clean_id,
        clearance_query_ok, drafts_query_ok, entry_for, evaluation_criteria_query_ok, evaluation_cycles_query_ok, evaluation_graph_query_ok, evaluation_list_query_ok, follow, gate,
        hire_handoff_query_ok, hr_settings_query_ok, id_ok,
        leave_query_ok, level_query_ok, level_section_ok, level_segment_id, lifecycle_query_ok,
        overtime_query_ok,
        move_ok,
        move_open_ok, move_params,
        move_query_ok,
        move_screen,
        move_review_params,
        month_ok,
        payroll_currency_ok, payroll_dashboard_query_ok, payroll_month_currency,
        payroll_month_query_ok, payroll_month_rows_for_currency, payroll_month_segment_id,
        payroll_runs_query_ok,
        advances_query_ok, payroll_posting_holding_only, payroll_posting_query_ok,
        payroll_settings_query_ok,
        recoveries_query_ok,
        payslip_query_ok, run_query_ok,
        company_section, person_explorer_query_ok, person_explorer_raw_section,
        branch_query_ok, company_query_ok, company_segment_id, company_section_ok,
        position_query_ok, position_segment_id, position_section_ok,
        person_explorer_section,
        person_id_for_user, person_query_ok, person_section, person_section_ok, resolve_person_id,
        account_login_href, launch_denied, launch_entry, launch_params, login_expired, login_next,
        login_path, port_scope, roster_query_ok,
        team_query_ok, team_section_ok, team_segment_id, tenant_key, users_access_query_ok,
        organization_query_ok, department_query_ok, department_section_ok, department_segment_id,
        unassigned_query_ok, unassigned_section_ok, unassigned_segment_id,
        person_list_query_ok, directory_index_query_ok, directory_status_query_ok, org_draft_segment_id,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 53);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn payroll_month_lookup_requires_yyyy_mm() {
        assert!(month_ok("2026-01"));
        assert!(month_ok(" 2026-12 "));
        assert!(!month_ok("2026-00"));
        assert!(!month_ok("2026-13"));
        assert!(!month_ok("2026-1"));
        assert!(!month_ok("26-01"));
        assert!(!month_ok("person-1"));
        assert!(!month_ok(""));
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("person-1"));
        assert!(id_ok("  person-1  "));
        assert!(id_ok("run:2026.01_1"));
        assert!(id_ok(&"x".repeat(180)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("person\n1"));
        assert!(!id_ok("person 1"));
        assert!(!id_ok("person/1"));
        assert!(!id_ok(&"x".repeat(181)));
        assert_eq!(clean_id("  person-1  ").as_deref(), Some("person-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("person 1"), None);
        assert_eq!(clean_id(&"x".repeat(181)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/people/acme/person/person-1".to_owned())),
            Entry::Link(Link::Person("person-1".to_owned(), "profile"))
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/run/run-1".to_owned())),
            Entry::Link(Link::Run("run-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/payslip/payslip-1".to_owned())),
            Entry::Link(Link::Payslip("payslip-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/person/person-1?tab=pay".to_owned())
            ),
            Entry::Link(Link::Person("person-1".to_owned(), "profile"))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/people/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/people/other/person/person-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/person/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/person".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/people//acme/person/person-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/person/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/people/acme/run/{}", "x".repeat(181)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn same_window_navigation_follows_the_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/people/acme/person/person-1".to_owned()));
        let second = entry_for("acme", Some("/people/acme/run/run-2?tab=pay".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((Screen::Run, Some(Link::Run("run-2".to_owned(), "overview"))))
        );
        let next_person = entry_for("acme", Some("/people/acme/person/person-2".to_owned()));
        assert_eq!(
            follow(&first, &next_person),
            Some((Screen::Person, Some(Link::Person("person-2".to_owned(), "profile"))))
        );
        let payslip = entry_for("acme", Some("/people/acme/payslip/payslip-2".to_owned()));
        assert_eq!(
            follow(&second, &payslip),
            Some((Screen::Payslip, Some(Link::Payslip("payslip-2".to_owned()))))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/people/other/person/person-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Person, Some(Link::Person("person-1".to_owned(), "profile"))))
        );
    }

    #[test]
    fn benefit_plan_clearance_and_payroll_month_links_open_typed_records() {
        let benefit = entry_for("acme", Some("/people/acme/benefit/benefit-1".to_owned()));
        assert_eq!(benefit, Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview")));
        let plan = entry_for(
            "acme",
            Some("/people/acme/benefit-plan/plan-1?tab=overview".to_owned()),
        );
        assert_eq!(
            plan,
            Entry::Link(Link::BenefitPlan("plan-1".to_owned(), "overview"))
        );
        let clearance = entry_for(
            "acme",
            Some("/people/acme/clearance/clearance-1".to_owned()),
        );
        assert_eq!(clearance, Entry::Link(Link::Clearance("clearance-1".to_owned())));
        let month = entry_for(
            "acme",
            Some("/people/acme/payroll-month/2026-01".to_owned()),
        );
        assert_eq!(month, Entry::Link(Link::PayrollMonth("2026-01".to_owned(), None)));
        assert_eq!(
            follow(&benefit, &plan),
            Some((
                Screen::BenefitPlan,
                Some(Link::BenefitPlan("plan-1".to_owned(), "overview"))
            ))
        );
        assert_eq!(
            follow(&plan, &clearance),
            Some((Screen::Clearance, Some(Link::Clearance("clearance-1".to_owned()))))
        );
        assert_eq!(
            follow(&clearance, &month),
            Some((Screen::PayrollMonth, Some(Link::PayrollMonth("2026-01".to_owned(), None))))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&month, &root), Some((Screen::Home, None)));
        assert_eq!(
            entry_for("acme", Some("/people/acme/payroll-month/2026-13".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/payroll-month/person-1".to_owned())),
            Entry::Unavailable
        );
        let foreign = entry_for("acme", Some("/people/other/benefit/benefit-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&benefit, &foreign), None);
        assert_eq!(
            follow(&foreign, &benefit),
            Some((Screen::Benefit, Some(Link::Benefit("benefit-1".to_owned(), "overview"))))
        );
    }

    #[test]
    fn clearance_destination_index_is_distinct_from_detail_binding() {
        assert_ne!(Screen::Clearances.key(), Screen::Clearance.key());
        assert_ne!(Screen::Clearances.label(), Screen::Clearance.label());
        let index = entry_for("acme", Some("/people/acme/clearance".to_owned()));
        assert_eq!(index, Entry::List(Screen::Clearances));
        for raw in [
            "/people/acme/clearance?tab=pay",
            "/people/acme/clearance?recordSection=overview",
            "/people/acme/clearance?section=overview#top",
            "/people/acme/clearance?%72ecordSection=overview",
            "/people/acme/clearance?recordSection=%6fverview",
        ] {
            assert!(clearance_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Clearances),
                "{raw}"
            );
        }
        let detail = entry_for(
            "acme",
            Some("/people/acme/clearance/clearance-1".to_owned()),
        );
        assert_eq!(detail, Entry::Link(Link::Clearance("clearance-1".to_owned())));
        assert_eq!(
            follow(&Entry::Nav, &index),
            Some((Screen::Clearances, None))
        );
        assert_eq!(follow(&index, &index), None);
        assert_eq!(
            follow(&index, &detail),
            Some((Screen::Clearance, Some(Link::Clearance("clearance-1".to_owned()))))
        );
        assert_eq!(
            follow(&detail, &index),
            Some((Screen::Clearances, None))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&index, &root), Some((Screen::Home, None)));
        for rejected in [
            "/people/acme/clearance?recordSection=history",
            "/people/acme/clearance?section=",
            "/people/acme/clearance?recordSection=%zz",
            "/people/acme/clearance?recordSection=overview&section=overview",
            "/people/acme/clearance/clearance-1?recordSection=history",
            "/people/acme/clearance/clearance-1?%72ecordSection=history",
            "/people/acme/clearance/clearance-1?section=%68istory",
            "/people/other/clearance",
            "/people/other/clearance/clearance-1",
            "/people/acme/clearances",
            "/people/acme/clearance/",
            "/people/acme/clearance/clearance-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert!(!clearance_query_ok(
            "/people/acme/clearance?recordSection=history"
        ));
        assert!(!clearance_query_ok(
            "/people/acme/clearance/clearance-1?section=%68istory"
        ));
        let foreign = entry_for("acme", Some("/people/other/clearance".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&index, &foreign), None);
        assert_eq!(
            follow(&foreign, &index),
            Some((Screen::Clearances, None))
        );
        assert_eq!(follow(&index, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn clearance_query_ok(raw: &str) -> bool"));
        assert_eq!(
            production.matches("record_section_query_ok(raw, &[\"overview\"])").count(),
            35
        );
        assert!(production.contains("Entry::List(Screen::Clearances)"));
        assert!(production.contains("ClearanceRecord(port.0, slug, id)"));
        assert!(production.contains("people-clearances"));
        assert!(production.contains("\"Clearance checks\""));
    }

    #[test]
    fn benefit_links_accept_only_the_default_overview_section_and_fail_closed() {
        assert!(benefit_section_ok("overview"));
        assert!(!benefit_section_ok(""));
        assert!(!benefit_section_ok("history"));
        assert!(!benefit_section_ok("Overview"));
        assert!(!benefit_section_ok(" overview"));
        assert_eq!(benefit_section("overview"), Some("overview"));
        assert_eq!(benefit_section(""), None);
        assert_eq!(benefit_section("history"), None);
        assert_eq!(benefit_section("Overview"), None);
        assert_eq!(benefit_section(" overview"), None);
        assert!(benefit_query_ok("/people/acme/benefit/benefit-1"));
        assert!(benefit_query_ok("/people/acme/benefit/benefit-1?recordSection=overview"));
        assert!(benefit_query_ok("/people/acme/benefit/benefit-1?section=overview#top"));
        assert!(!benefit_query_ok("/people/acme/benefit/benefit-1?recordSection=history"));
        assert!(!benefit_query_ok("/people/acme/benefit/benefit-1?section="));
        assert!(benefit_query_ok("/people/acme/benefit/benefit-1?%72ecordSection=overview"));
        assert!(benefit_query_ok("/people/acme/benefit/benefit-1?recordSection=%6fverview"));
        assert!(!benefit_query_ok("/people/acme/benefit/benefit-1?%72ecordSection=history"));
        assert!(!benefit_query_ok("/people/acme/benefit/benefit-1?section=%68istory"));
        assert!(!benefit_query_ok("/people/acme/benefit/benefit-1?recordSection=%zz"));
        let bare = entry_for("acme", Some("/people/acme/benefit/benefit-1".to_owned()));
        let sectioned =
            entry_for("acme", Some("/people/acme/benefit/benefit-1/overview".to_owned()));
        assert_eq!(bare, Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview")));
        assert_eq!(sectioned, bare);
        assert_eq!(follow(&bare, &sectioned), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/benefit/benefit-1?%72ecordSection=overview".to_owned())
            ),
            bare
        );
        let queried = entry_for(
            "acme",
            Some("/people/acme/benefit/benefit-2/overview?recordSection=overview".to_owned()),
        );
        assert_eq!(
            follow(&bare, &queried),
            Some((Screen::Benefit, Some(Link::Benefit("benefit-2".to_owned(), "overview"))))
        );
        for rejected in [
            "/people/acme/benefit/benefit-1/history",
            "/people/acme/benefit/benefit-1/documents",
            "/people/acme/benefit/benefit-1/Overview",
            "/people/acme/benefit/benefit-1/ overview",
            "/people/acme/benefit/benefit-1/",
            "/people/acme/benefit/benefit-1/overview/extra",
            "/people/acme/benefit//overview",
            "/people/acme/benefit/has space/overview",
            "/people/other/benefit/benefit-1/overview",
            "/people/other/benefit/benefit-1",
            "/people/acme/person/person-1/overview",
            "/people/acme/benefit/benefit-1?recordSection=history",
            "/people/acme/benefit/benefit-1/overview?section=history",
            "/people/acme/benefit/benefit-1?%72ecordSection=history",
            "/people/acme/benefit/benefit-1/overview?%72ecordSection=history",
            "/people/acme/benefit/benefit-1?record%53ection=history",
            "/people/acme/benefit/benefit-1?%73ection=history",
            "/people/acme/benefit/benefit-1?section=%68istory",
            "/people/acme/benefit/benefit-1?%72ecordSection=%68istory",
            "/people/acme/benefit/benefit-1?recordSection=%zz",
            "/people/acme/benefit/benefit-1?recordSection=over+view",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/people/acme/benefit/{}/overview", "x".repeat(181)))
            ),
            Entry::Unavailable
        );
        let foreign = entry_for("acme", Some("/people/other/benefit/benefit-1/overview".to_owned()));
        assert_eq!(follow(&sectioned, &foreign), None);
        assert_eq!(
            follow(&foreign, &sectioned),
            Some((Screen::Benefit, Some(Link::Benefit("benefit-1".to_owned(), "overview"))))
        );
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("BenefitRecordSection(port.0, slug, id, section.to_owned())"));
        assert!(!production.contains("BenefitRecord(port.0, slug, id)"));
        assert!(production.contains("people-benefit-{id}-{tenant}"));
        assert!(production.contains("if id_ok(id) {"));
    }

    #[test]
    fn benefit_links_reject_repeated_section_keys_even_when_encoded_or_agreeing() {
        for raw in [
            "/people/acme/benefit/benefit-1?recordSection=overview&recordSection=overview",
            "/people/acme/benefit/benefit-1?recordSection=overview&section=overview",
            "/people/acme/benefit/benefit-1?section=overview&%73ection=overview",
            "/people/acme/benefit/benefit-1?recordSection=overview&record%53ection=overview",
            "/people/acme/benefit/benefit-1/overview?section=overview&recordSection=overview",
        ] {
            assert!(!benefit_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(benefit_query_ok(
            "/people/acme/benefit/benefit-1?section=overview"
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/benefit/benefit-1?%73ection=overview".to_owned())
            ),
            Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview"))
        );
    }

    #[test]
    fn benefit_at_record_routes_thread_overview_and_reject_invalid_sections() {
        assert_eq!(benefit_section("overview"), Some("overview"));
        assert_eq!(benefit_section("history"), None);
        assert_eq!(benefit_section(""), None);
        let plain_bare = entry_for("acme", Some("/people/acme/benefit/benefit-1".to_owned()));
        let plain_sectioned =
            entry_for("acme", Some("/people/acme/benefit/benefit-1/overview".to_owned()));
        let at_bare =
            entry_for("acme", Some("/people/acme/@record/benefit/benefit-1".to_owned()));
        let at_sectioned = entry_for(
            "acme",
            Some("/people/acme/@record/benefit/benefit-1/overview".to_owned()),
        );
        let want = Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview"));
        assert_eq!(plain_bare, want);
        assert_eq!(plain_sectioned, want);
        assert_eq!(at_bare, want);
        assert_eq!(at_sectioned, want);
        assert_eq!(follow(&plain_bare, &at_bare), None);
        assert_eq!(follow(&at_sectioned, &plain_sectioned), None);
        assert_eq!(
            follow(&Entry::Nav, &at_sectioned),
            Some((
                Screen::Benefit,
                Some(Link::Benefit("benefit-1".to_owned(), "overview"))
            ))
        );
        for raw in [
            "/people/acme/@record/benefit/benefit-1?recordSection=overview",
            "/people/acme/@record/benefit/benefit-1/overview?section=overview#top",
            "/people/acme/@record/benefit/benefit-1?%72ecordSection=overview",
            "/people/acme/@record/benefit/benefit-2/overview?recordSection=%6fverview",
        ] {
            assert!(benefit_query_ok(raw), "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/people/acme/@record/benefit/benefit-2/overview?recordSection=%6fverview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Benefit("benefit-2".to_owned(), "overview"))
        );
        for rejected in [
            "/people/acme/@record/benefit/benefit-1/history",
            "/people/acme/@record/benefit/benefit-1/documents",
            "/people/acme/@record/benefit/benefit-1/Overview",
            "/people/acme/@record/benefit/benefit-1/ overview",
            "/people/acme/@record/benefit/benefit-1/",
            "/people/acme/@record/benefit/benefit-1/overview/extra",
            "/people/acme/@record/benefit//overview",
            "/people/acme/@record/benefit/has space/overview",
            "/people/acme/@record/benefit/benefit-1/%6fverview",
            "/people/other/@record/benefit/benefit-1",
            "/people/other/@record/benefit/benefit-1/overview",
            "/people/acme/@record/person/person-1",
            "/people/acme/@record/benefit",
            "/people/acme/@record",
            "/people/acme/@record/benefit/benefit-1?recordSection=history",
            "/people/acme/@record/benefit/benefit-1/overview?section=history",
            "/people/acme/@record/benefit/benefit-1?%72ecordSection=history",
            "/people/acme/@record/benefit/benefit-1?section=%68istory",
            "/people/acme/@record/benefit/benefit-1?recordSection=%zz",
            "/people/acme/@record/benefit/benefit-1?section=",
            "/people/acme/@record/benefit/benefit-1?recordSection=overview&section=overview",
            "/people/acme/@record/benefit/benefit-1/overview?section=overview&%73ection=overview",
            "/people/acme/benefit/benefit-1/%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/people/acme/@record/benefit/{}/overview",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/people/acme/@record/benefit/{}", "x".repeat(181)))
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/people/other/@record/benefit/benefit-1/overview".to_owned()),
        );
        assert_eq!(follow(&at_sectioned, &foreign), None);
        assert_eq!(
            follow(&foreign, &at_sectioned),
            Some((
                Screen::Benefit,
                Some(Link::Benefit("benefit-1".to_owned(), "overview"))
            ))
        );
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("BenefitRecordSection(port.0, slug, id, section.to_owned())"));
        assert!(production.contains("section: open_benefit_section"));
        assert!(production.contains("benefit_section.set(section)"));
        assert!(production.contains("\"@record\""));
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_people_fetch() {
        let source = include_str!("people.rs");
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let resolved = mount.find("resolve_context").expect("resolved context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpPeoplePort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < resolved && resolved < gate_at && gate_at < port && port < view);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".ok()\n        .flatten()"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("sign_in_required(raw)"));
        assert_eq!(mount.matches("crate::select::use_bound_context(&stand)").count(), 1);
        assert!(!mount.contains("live_context"));
        let shared = include_str!("select.rs");
        let bound_at = shared.find("fn bound_value").expect("bound value");
        let bound_rest = &shared[bound_at..];
        let bound_end = bound_rest.find("pub(crate) fn use_bound_context").expect("bound fn");
        let bound_value_body = &bound_rest[..bound_end];
        assert!(bound_value_body.contains("cached.company != current.company"));
        assert!(bound_value_body.contains("(None, None, true)"));
        let use_at = shared
            .find("pub(crate) fn use_bound_context")
            .expect("use bound context");
        let use_rest = &shared[use_at..];
        let use_end = use_rest
            .find("#[cfg(target_arch = \"wasm32\")]")
            .expect("bound end");
        let use_body = &use_rest[..use_end];
        assert!(
            use_body.contains("live_context(&initial.base, &initial.slug, &initial.headers)")
        );
        assert!(use_body.contains("bound_value(&cached.0, &current, &cached.1)"));
        assert!(mount.contains("tenant_key(&context, held_user.as_deref())"));
        assert_eq!(Screen::all().len(), 53);
        assert_eq!(mount.matches("key: \"{active.key()}-{tenant}\"").count(), 31);
        assert!(mount.contains("Screen::EvaluationCriteria => rsx!"));
        assert!(mount.contains("people-hr-settings-{open_hr_settings_section}-{tenant}"));
        assert_eq!(mount.matches("-{tenant}\"").count(), 51);
        assert!(mount.contains("people-payroll-recovery-{id}-{tenant}"));
        assert!(mount.contains("people-org-draft-review-{id}-{tenant}"));
        assert!(mount.contains("key: \"{Screen::RoleChoice.key()}-{tenant}-{role_stamp}\""));
    }

    #[test]
    fn tenant_key_changes_on_any_scope_stamp_and_omits_the_proof() {
        let base =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let same =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        assert_eq!(tenant_key(&base, None), tenant_key(&same, None));
        assert_eq!(
            tenant_key(&base, Some("u-1")),
            tenant_key(&same, Some("u-1"))
        );
        assert_ne!(
            tenant_key(&base, Some("u-1")),
            tenant_key(&base, Some("u-2"))
        );
        assert_ne!(tenant_key(&base, None), tenant_key(&base, Some("u-1")));
        for changed in [
            erpx_client::Context::new("co-other", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-9", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 5, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 3, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("west".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("fin".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
        ] {
            assert_ne!(tenant_key(&base, None), tenant_key(&changed, None));
        }
        let proof_a = base.clone().with_proof("proof-a".to_owned());
        let proof_b = base.clone().with_proof("proof-b".to_owned());
        assert_eq!(tenant_key(&proof_a, None), tenant_key(&proof_b, None));
    }

    #[test]
    fn person_view_hides_resolution_from_previous_scope() {
        let source = include_str!("people.rs");
        let start = source.find("fn PersonView").expect("person view");
        let rest = &source[start..];
        let end = rest.find("fn RunsView").expect("runs view");
        let view = &rest[..end];
        assert!(view.contains("let scope_now = current_scope(&port.0);"));
        assert!(view.contains("if seen_scope != scope_now || !Arc::ptr_eq(&seen_port, &port.0)"));
        assert!(view.contains("let (fetched, source) = (*held.read()).clone();"));
        assert!(view.contains("(fetched, resolve_person_id(&source, &want).await)"));
        assert!(view.contains("Some((tag, Some(person_id))) if *tag == scope_now"));
        assert!(view.contains("Some((tag, None)) if *tag == scope_now"));
        assert!(!view.contains("let source = port.0.clone();"));
    }

    #[test]
    fn port_scope_stable_until_actor_scope_session_or_slug_changes() {
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let headers = vec![
            ("cookie".to_owned(), "session-secret".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        let session = vec![
            ("cookie".to_owned(), "session-next".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &session,
                &context,
                Some("u-1"),
            )
        );
        let host = vec![
            ("cookie".to_owned(), "session-secret".to_owned()),
            ("host".to_owned(), "north.example".to_owned()),
        ];
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &host, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "northstar",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2"),
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        for changed in [
            erpx_client::Context::new("co-other", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-9", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 5, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 3, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("west".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("fin".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
            context.clone().with_module("people"),
            context.clone().with_destination("people"),
            context.clone().with_proof("proof-1".to_owned()),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1"),
                )
            );
        }
        let proof = context.clone().with_proof("proof-1".to_owned());
        assert_eq!(tenant_key(&context, None), tenant_key(&proof, None));
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &proof,
                Some("u-1"),
            )
        );
        let source = include_str!("people.rs");
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(
            "port_scope(\n            &stand.base,\n            &stand.slug,\n            &stand.headers,\n            context,\n            held_user.as_deref(),\n        )"
        ));
        assert_eq!(mount.matches("HttpPeoplePort::new").count(), 1);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains("current.0.as_ref() != Some(&scope) || current.1.is_none()"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(!mount.contains("let port: Arc<dyn PeoplePort> = Arc::new(http);"));
        let memo_at = mount.find("let mut port_memo").expect("port memo");
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("gate");
        assert!(memo_at < gate_at);
    }

    #[test]
    fn context_switch_prefers_live_and_fails_closed_when_stamps_contest() {
        let live =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let agreeing =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        assert_eq!(
            crate::select::resolve_context(Some(live.clone()), Some(agreeing), false),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            crate::select::resolve_context(None, Some(live.clone()), false),
            Ok(Some(live.clone()))
        );
        for contested in [
            erpx_client::Context::new("co-other", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-9", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 5, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
        ] {
            let resolved =
                crate::select::resolve_context(Some(contested), Some(live.clone()), false);
            assert_eq!(resolved, Err(()));
            assert_eq!(gate(resolved.ok().flatten()), Gate::SignInRequired);
        }
        let Gate::Open(open) = gate(
            crate::select::resolve_context(Some(live.clone()), Some(live), false)
                .ok()
                .flatten(),
        ) else {
            panic!("agreeing context switch must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn denied_people_session_never_falls_back_to_the_env_context() {
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let forbidden = Err(erpx_client::HttpError::Status {
            status: 403,
            code: "HTTP_ERROR".to_owned(),
            message: "denied".to_owned(),
        });
        let denied = crate::select::bootstrap_result_denied(&forbidden, None, false, false);
        assert!(denied);
        let resolved = crate::select::resolve_context(None, Some(fallback.clone()), denied);
        assert_eq!(resolved, Err(()));
        assert_eq!(gate(resolved.ok().flatten()), Gate::SignInRequired);
        assert_eq!(
            crate::select::resolve_context(
                Some(fallback.clone()),
                Some(fallback.clone()),
                true
            ),
            Err(())
        );
        let offline = Err(erpx_client::HttpError::Transport(
            "connection refused".to_owned(),
        ));
        let denied = crate::select::bootstrap_result_denied(&offline, None, false, false);
        assert!(!denied);
        assert_eq!(
            crate::select::resolve_context(None, Some(fallback.clone()), denied),
            Ok(Some(fallback))
        );
    }

    #[test]
    fn changed_bound_context_discards_agreeing_live_and_user_before_gate() {
        let former =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let Gate::Open(open) = gate(
            crate::select::resolve_context(Some(former.clone()), Some(former.clone()), false)
                .ok()
                .flatten(),
        ) else {
            panic!("unchanged agreeing context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        let former_tenant = tenant_key(&former, None);
        let (held_context, held_user, denied): (
            Option<erpx_client::Context>,
            Option<String>,
            bool,
        ) = (None, None, true);
        assert_eq!(held_user, None);
        let resolved = crate::select::resolve_context(held_context, Some(former.clone()), denied);
        assert_eq!(resolved, Err(()));
        assert_eq!(gate(resolved.ok().flatten()), Gate::SignInRequired);
        let switched =
            erpx_client::Context::new("co-other", "as-9", 5, 3, Some("west".to_owned()), Some("fin".to_owned()))
                .expect("context");
        let Gate::Open(open) = gate(
            crate::select::resolve_context(Some(switched.clone()), Some(switched.clone()), false)
                .ok()
                .flatten(),
        ) else {
            panic!("fresh agreeing context must open the gate");
        };
        assert_eq!(open.company(), "co-other");
        assert_eq!(open.assignment(), "as-9");
        assert_eq!(open.revision(), 5);
        assert_eq!(open.assignment_version(), 3);
        assert_ne!(tenant_key(&switched, None), former_tenant);
    }

    #[test]
    fn second_window_route_opens_its_own_links_and_rejects_the_first_window() {
        assert_eq!(
            entry_for(
                "northstar",
                Some("/people/northstar/person/person-9".to_owned())
            ),
            Entry::Link(Link::Person("person-9".to_owned(), "profile"))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/people/northstar/run/run-9?tab=pay".to_owned())
            ),
            Entry::Link(Link::Run("run-9".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/people/acme/person/person-9".to_owned())
            ),
            Entry::Unavailable
        );
        let northstar =
            erpx_client::Context::new("co-northstar", "as-3", 1, 1, Some("field".to_owned()), None)
                .expect("context");
        let acme =
            erpx_client::Context::new("co-acme", "as-3", 1, 1, Some("field".to_owned()), None).expect("context");
        assert_eq!(
            crate::select::resolve_context(Some(northstar.clone()), Some(acme), false),
            Err(())
        );
        let Gate::Open(open) = gate(
            crate::select::resolve_context(Some(northstar.clone()), Some(northstar), false)
                .ok()
                .flatten(),
        ) else {
            panic!("second window agreeing context must open the gate");
        };
        assert_eq!(open.company(), "co-northstar");
        assert_eq!(open.branch(), Some("field"));
    }

    #[test]
    fn holding_people_roster_route_opens_authorized_workspace_list_and_fails_closed_elsewhere() {
        assert_eq!(Screen::Roster.key(), "people-roster");
        assert_eq!(Screen::Roster.label(), "Roster");
        assert_ne!(Screen::Roster.key(), Screen::People.key());
        let holding = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/roster".to_owned()),
        );
        assert_eq!(holding, Entry::List(Screen::Roster));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/roster".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::Roster));
        let short = entry_for("acme", Some("/people/acme/roster".to_owned()));
        assert_eq!(short, Entry::List(Screen::Roster));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/roster".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::Roster));
        assert_eq!(follow(&holding, &branched), None);
        assert_eq!(follow(&branched, &holding), None);
        assert_eq!(follow(&holding, &pane), None);
        assert_eq!(follow(&pane, &short), None);
        assert_eq!(
            follow(&Entry::Nav, &holding),
            Some((Screen::Roster, None))
        );
        assert_eq!(follow(&holding, &holding), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&holding, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/roster?view=week&request=req-1",
            "/holdings/acme/people-organization/people/roster?recordSection=overview",
            "/holdings/acme/people-organization/people/roster?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/roster?view=week#top",
            "/people/acme/roster?tab=pay",
            "/holdings/acme/branches/main/people-organization/people/roster",
            "/holdings/acme/departments/ops/people-organization/people/roster",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/roster",
            "/holdings/acme/branches/main/@record/people-organization/people/roster",
            "/holdings/acme/people-organization/people/roster?department=operations&week=2026-09-28&view=mine&request=request-1&filter=leave&filter=shift",
            "/people/acme/roster?view=mine",
            "/people/acme/roster?department=operations&week=2026-09-28",
        ] {
            assert!(roster_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Roster),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/roster",
            "/holdings/other/@record/people-organization/people/roster",
            "/holdings/ACME/people-organization/people/roster",
            "/people/other/roster",
            "/holdings/acme/people-organization/people/roster/extra",
            "/holdings/acme/people-organization/people/roster/",
            "/holdings/acme/@record/people-organization/people/roster/extra",
            "/people/acme/roster/extra",
            "/people/acme/roster/roster-1",
            "/holdings/acme/people-organization/people/roster?recordSection=history",
            "/holdings/acme/people-organization/people/roster?%72ecordSection=history",
            "/holdings/acme/people-organization/people/roster?section=%68istory",
            "/holdings/acme/people-organization/people/roster?recordSection=%zz",
            "/holdings/acme/people-organization/people/roster?recordSection=overview&section=overview",
            "/people/acme/roster?recordSection=history",
            "/holdings/other/branches/main/people-organization/people/roster",
            "/holdings/acme/branches//people-organization/people/roster",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/roster",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/roster",
            "/holdings/acme/branches/main/branches/other/people-organization/people/roster",
            "/holdings/acme/foo/people-organization/people/roster",
            "/holdings/acme/branches/main/people-organization/people/roster/extra",
            "/holdings/acme/branches/main/people-organization/people/roster?recordSection=history",
            "/holdings/acme/branches/../people-organization/people/roster",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!roster_query_ok(
            "/holdings/acme/people-organization/people/roster?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/acme/people-organization/people",
            "/holdings/acme/people-organization/people/rosters",
            "/holdings/acme/other/people/roster",
            "/holdings/other/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/people-organization/people/rosters",
            "/holdings/acme/branches/main/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/other/people/roster",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/roster".to_owned()),
        );
        assert_eq!(follow(&holding, &foreign), None);
        assert_eq!(
            follow(&foreign, &holding),
            Some((Screen::Roster, None))
        );
        assert_eq!(follow(&holding, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn roster_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"branches\""));
        assert!(production.contains("\"departments\""));
        assert!(production.contains("entry_for_holding_roster(path, slug, &raw)"));
        assert!(production.contains("if parts[2] != slug {"));
        assert!(production.contains("Entry::List(Screen::Roster)"));
        assert!(production.contains("RosterList(port.0, slug)"));
        assert!(production.contains("people-roster"));
        assert!(production.contains("\"Roster\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let roster_at = mount.find("RosterView").expect("roster view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < roster_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_people_directory_level_route_opens_explorer_and_fails_closed_elsewhere() {
        assert_eq!(Screen::Explorer.key(), "people-directory-explorer");
        assert_eq!(Screen::Explorer.label(), "Directory explorer");
        assert_ne!(Screen::Explorer.key(), Screen::People.key());
        assert_ne!(Screen::Explorer.key(), Screen::Roster.key());
        let holding = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/level".to_owned()),
        );
        assert_eq!(holding, Entry::List(Screen::Explorer));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/directory/level".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::Explorer));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/directory/level".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::Explorer));
        assert_eq!(follow(&holding, &branched), None);
        assert_eq!(follow(&branched, &holding), None);
        assert_eq!(follow(&holding, &pane), None);
        assert_eq!(
            follow(&Entry::Nav, &holding),
            Some((Screen::Explorer, None))
        );
        assert_eq!(follow(&holding, &holding), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&holding, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/directory/level?view=internal",
            "/holdings/acme/people-organization/people/directory/level?recordSection=overview",
            "/holdings/acme/people-organization/people/directory/level?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/directory/level?view=internal#top",
            "/holdings/acme/branches/main/people-organization/people/directory/level",
            "/holdings/acme/departments/ops/people-organization/people/directory/level",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/directory/level",
            "/holdings/acme/branches/main/@record/people-organization/people/directory/level",
            "/holdings/acme/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/people-organization/people/directory/level/lvl-1?view=internal",
            "/holdings/acme/people-organization/people/directory/level/lvl-1?recordSection=overview",
            "/holdings/acme/@record/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/branches/main/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/departments/ops/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/branches/main/@record/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/people-organization/people/directory/level/lvl-1/overview",
            "/holdings/acme/people-organization/people/directory/level/lvl-1/positions",
            "/holdings/acme/branches/main/people-organization/people/directory/level/lvl-1/overview",
            "/holdings/acme/branches/main/people-organization/people/directory/level/lvl-1/positions",
        ] {
            assert!(level_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Explorer),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/directory/level",
            "/holdings/other/@record/people-organization/people/directory/level",
            "/holdings/ACME/people-organization/people/directory/level",
            "/holdings/acme/people-organization/people/directory/level/lvl-1/extra",
            "/holdings/acme/people-organization/people/directory/level/",
            "/holdings/other/people-organization/people/directory/level/lvl-1",
            "/holdings/ACME/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/people-organization/people/directory/level/lvl-1/",
            "/holdings/acme/people-organization/people/directory/level/lvl-1?recordSection=history",
            "/holdings/acme/people-organization/people/directory/level/has space",
            "/holdings/acme/people-organization/people/directory/level/%2e%2e",
            "/holdings/acme/branches/../people-organization/people/directory/level/lvl-1",
            "/holdings/acme/people-organization/people/directory/level?recordSection=history",
            "/holdings/acme/people-organization/people/directory/level?%72ecordSection=history",
            "/holdings/acme/people-organization/people/directory/level?section=%68istory",
            "/holdings/acme/people-organization/people/directory/level?recordSection=%zz",
            "/holdings/acme/people-organization/people/directory/level?recordSection=overview&section=overview",
            "/holdings/other/branches/main/people-organization/people/directory/level",
            "/holdings/acme/branches//people-organization/people/directory/level",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/level",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/directory/level",
            "/holdings/acme/branches/main/branches/other/people-organization/people/directory/level",
            "/holdings/acme/foo/people-organization/people/directory/level",
            "/holdings/acme/branches/main/people-organization/people/directory/level/lvl-1/extra",
            "/holdings/acme/branches/main/people-organization/people/directory/level?recordSection=history",
            "/holdings/acme/branches/../people-organization/people/directory/level",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!level_query_ok(
            "/holdings/acme/people-organization/people/directory/level?recordSection=history"
        ));
        assert!(level_section_ok("overview"));
        assert!(level_section_ok("positions"));
        assert!(!level_section_ok("extra"));
        assert_eq!(level_segment_id("lvl-1"), Some("lvl-1".to_owned()));
        assert_eq!(level_segment_id(".."), None);
        assert_eq!(level_segment_id("%2e%2e"), None);
        assert_eq!(level_segment_id("has space"), None);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/directory/level/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/acme/people-organization/people",
            "/holdings/acme/people-organization/people/directory/levels",
            "/holdings/acme/people-organization/people/levels",
            "/holdings/acme/people-organization/other/directory/level",
            "/holdings/other/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/other/directory/level",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/person/person-1".to_owned())
            ),
            Entry::Link(Link::Person("person-1".to_owned(), "profile"))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/directory/level".to_owned()),
        );
        assert_eq!(follow(&holding, &foreign), None);
        assert_eq!(
            follow(&foreign, &holding),
            Some((Screen::Explorer, None))
        );
        assert_eq!(follow(&holding, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn level_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn level_segment_id(text: &str) -> Option<String>"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("entry_for_holding_directory_level(path, slug, &raw)"));
        assert!(production.contains("\"directory\""));
        assert!(production.contains("\"level\""));
        assert!(production.contains("if parts[2] != slug {"));
        assert_eq!(production.matches("Entry::List(Screen::Explorer)").count(), 11);
        assert!(production.contains("ExplorerList(port.0, slug)"));
        assert_eq!(production.matches("ExplorerList(port.0, slug)").count(), 1);
        assert!(production.contains("people-directory-explorer"));
        assert!(production.contains("\"Directory explorer\""));
        assert!(!production.contains("get_explorer_detail"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let explorer_at = mount.find("ExplorerView").expect("explorer view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < explorer_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_people_directory_company_route_opens_explorer_and_fails_closed_elsewhere() {
        for section in ["overview", "people", "positions", "changes", "settings"] {
            assert!(company_section_ok(section), "{section}");
        }
        for section in ["", "history", "compensation", "working-time", "extra"] {
            assert!(!company_section_ok(section), "{section}");
        }
        assert_eq!(company_segment_id("company-1"), Some("company-1".to_owned()));
        assert_eq!(company_segment_id(".."), None);
        assert_eq!(company_segment_id("%2e%2e"), None);
        assert_eq!(company_segment_id("has space"), None);
        let holding = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/company".to_owned()),
        );
        assert_eq!(holding, Entry::List(Screen::Explorer));
        assert_eq!(follow(&Entry::Nav, &holding), Some((Screen::Explorer, None)));
        assert_eq!(follow(&holding, &holding), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&holding, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/@record/people-organization/people/directory/company",
            "/holdings/acme/branches/main/people-organization/people/directory/company",
            "/holdings/acme/departments/ops/people-organization/people/directory/company",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/directory/company",
            "/holdings/acme/branches/main/@record/people-organization/people/directory/company",
            "/holdings/acme/people-organization/people/directory/company?view=internal",
            "/holdings/acme/people-organization/people/directory/company?recordSection=overview",
            "/holdings/acme/people-organization/people/directory/company?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/directory/company?view=internal#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Explorer),
                "{raw}"
            );
        }
        for (raw, section) in [
            ("/holdings/acme/people-organization/people/directory/company/company-1", "overview"),
            ("/holdings/acme/people-organization/people/directory/company/company-1/overview", "overview"),
            ("/holdings/acme/people-organization/people/directory/company/company-1/people", "people"),
            ("/holdings/acme/people-organization/people/directory/company/company-1/positions", "positions"),
            ("/holdings/acme/people-organization/people/directory/company/company-1/changes", "changes"),
            ("/holdings/acme/people-organization/people/directory/company/company-1/settings", "settings"),
            ("/holdings/acme/branches/main/people-organization/people/directory/company/company-1/settings", "settings"),
        ] {
            let detail = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(
                detail,
                Entry::Link(Link::Company("company-1".to_owned(), section)),
                "{raw}"
            );
            assert_eq!(
                follow(&holding, &detail),
                Some((Screen::Company, Some(Link::Company("company-1".to_owned(), section)))),
                "{raw}"
            );
        }
        assert_eq!(company_section("people"), Some("people"));
        assert_eq!(company_section("history"), None);
        for raw in [
            "/holdings/other/people-organization/people/directory/company",
            "/holdings/ACME/people-organization/people/directory/company",
            "/holdings/acme/people-organization/people/directory/company/company-1/extra",
            "/holdings/acme/people-organization/people/directory/company/company-1/history",
            "/holdings/acme/people-organization/people/directory/company/company-1/extra/section",
            "/holdings/acme/people-organization/people/directory/company/",
            "/holdings/acme/people-organization/people/directory/company/company-1/",
            "/holdings/acme/people-organization/people/directory/company/has space",
            "/holdings/acme/people-organization/people/directory/company/%2e%2e",
            "/holdings/acme/people-organization/people/directory/company?recordSection=history",
            "/holdings/acme/people-organization/people/directory/company?%72ecordSection=history",
            "/holdings/acme/people-organization/people/directory/company?recordSection=%zz",
            "/holdings/acme/people-organization/people/directory/company?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/directory/company",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/company",
            "/holdings/acme/branches/../people-organization/people/directory/company",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!company_query_ok(
            "/holdings/acme/people-organization/people/directory/company?recordSection=history"
        ));
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/directory/company".to_owned()),
        );
        assert_eq!(follow(&holding, &foreign), None);
        assert_eq!(follow(&foreign, &holding), Some((Screen::Explorer, None)));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn company_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn company_segment_id(text: &str) -> Option<String>"));
        assert!(production.contains("fn company_section_ok(section: &str) -> bool"));
        assert!(production.contains(
            "entry_for_holding_directory_company(path, slug, &raw)"
        ));
        assert!(production.contains("\"company\""));
        assert!(production.contains("CompanyRecord(port.0, slug, id, section.to_owned())"));
        assert_eq!(production.matches("Entry::List(Screen::Explorer)").count(), 11);
    }

    #[test]
    fn holding_people_directory_position_route_opens_explorer_and_fails_closed_elsewhere() {
        for section in ["overview", "people", "compensation", "history", "working-time"] {
            assert!(position_section_ok(section), "{section}");
        }
        for section in ["", "positions", "changes", "settings", "extra"] {
            assert!(!position_section_ok(section), "{section}");
        }
        assert_eq!(
            position_segment_id("pos-1"),
            Some("pos-1".to_owned())
        );
        assert_eq!(position_segment_id(".."), None);
        assert_eq!(position_segment_id("%2e%2e"), None);
        assert_eq!(position_segment_id("has space"), None);
        let holding = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/position".to_owned()),
        );
        assert_eq!(holding, Entry::List(Screen::Explorer));
        assert_eq!(follow(&Entry::Nav, &holding), Some((Screen::Explorer, None)));
        assert_eq!(follow(&holding, &holding), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&holding, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/@record/people-organization/people/directory/position",
            "/holdings/acme/branches/main/people-organization/people/directory/position",
            "/holdings/acme/departments/ops/people-organization/people/directory/position",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/directory/position",
            "/holdings/acme/branches/main/@record/people-organization/people/directory/position",
            "/holdings/acme/people-organization/people/directory/position?view=internal",
            "/holdings/acme/people-organization/people/directory/position?recordSection=overview",
            "/holdings/acme/people-organization/people/directory/position?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/directory/position?view=internal#top",
            "/holdings/acme/people-organization/people/directory/position/pos-1",
            "/holdings/acme/people-organization/people/directory/position/pos-1/overview",
            "/holdings/acme/people-organization/people/directory/position/pos-1/people",
            "/holdings/acme/people-organization/people/directory/position/pos-1/compensation",
            "/holdings/acme/people-organization/people/directory/position/pos-1/history",
            "/holdings/acme/people-organization/people/directory/position/pos-1/working-time",
            "/holdings/acme/branches/main/people-organization/people/directory/position/pos-1/working-time",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Explorer),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/directory/position",
            "/holdings/ACME/people-organization/people/directory/position",
            "/holdings/acme/people-organization/people/directory/position/pos-1/extra",
            "/holdings/acme/people-organization/people/directory/position/pos-1/positions",
            "/holdings/acme/people-organization/people/directory/position/pos-1/settings",
            "/holdings/acme/people-organization/people/directory/position/pos-1/overview/extra",
            "/holdings/acme/people-organization/people/directory/position/",
            "/holdings/acme/people-organization/people/directory/position/pos-1/",
            "/holdings/acme/people-organization/people/directory/position/has space",
            "/holdings/acme/people-organization/people/directory/position/%2e%2e",
            "/holdings/acme/people-organization/people/directory/position?recordSection=history",
            "/holdings/acme/people-organization/people/directory/position?%72ecordSection=history",
            "/holdings/acme/people-organization/people/directory/position?recordSection=%zz",
            "/holdings/acme/people-organization/people/directory/position?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/directory/position",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/position",
            "/holdings/acme/branches/../people-organization/people/directory/position",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!position_query_ok(
            "/holdings/acme/people-organization/people/directory/position?recordSection=history"
        ));
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/directory/position".to_owned()),
        );
        assert_eq!(follow(&holding, &foreign), None);
        assert_eq!(follow(&foreign, &holding), Some((Screen::Explorer, None)));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn position_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn position_segment_id(text: &str) -> Option<String>"));
        assert!(production.contains("fn position_section_ok(section: &str) -> bool"));
        assert!(production.contains(
            "entry_for_holding_directory_position(path, slug, &raw)"
        ));
        assert!(production.contains("\"position\""));
        assert_eq!(production.matches("Entry::List(Screen::Explorer)").count(), 11);
    }

    #[test]
    fn holding_people_directory_team_explorer_route_opens_explorer_and_fails_closed_elsewhere() {
        assert_eq!(Screen::Explorer.key(), "people-directory-explorer");
        assert_ne!(Screen::Explorer.key(), Screen::AccessTeams.key());
        for section in ["overview", "people", "positions", "approvals"] {
            assert!(team_section_ok(section), "{section}");
        }
        for section in ["", "changes", "settings", "history", "profile", "extra"] {
            assert!(!team_section_ok(section), "{section}");
        }
        assert_eq!(team_segment_id("team-1"), Some("team-1".to_owned()));
        assert_eq!(team_segment_id(".."), None);
        assert_eq!(team_segment_id("%2e%2e"), None);
        assert_eq!(team_segment_id("has space"), None);
        assert!(team_query_ok(
            "/holdings/acme/people-organization/people/directory/team/team-1/people?recordSection=overview"
        ));
        assert!(!team_query_ok(
            "/holdings/acme/people-organization/people/directory/team/team-1/people?recordSection=history"
        ));
        let holding = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/team/team-1/people".to_owned()),
        );
        assert_eq!(holding, Entry::List(Screen::Explorer));
        assert_eq!(follow(&Entry::Nav, &holding), Some((Screen::Explorer, None)));
        assert_eq!(follow(&holding, &holding), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&holding, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/directory/team",
            "/holdings/acme/people-organization/people/directory/team/team-1",
            "/holdings/acme/people-organization/people/directory/team/team-1/overview",
            "/holdings/acme/people-organization/people/directory/team/team-1/people",
            "/holdings/acme/people-organization/people/directory/team/team-1/positions",
            "/holdings/acme/people-organization/people/directory/team/team-1/approvals",
            "/holdings/acme/people-organization/people/directory/team/team-1/people?view=internal",
            "/holdings/acme/people-organization/people/directory/team/team-1/people?recordSection=overview",
            "/holdings/acme/people-organization/people/directory/team/team-1/people?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/directory/team/team-1/people?view=internal#top",
            "/holdings/acme/branches/main/people-organization/people/directory/team/team-1/approvals",
            "/holdings/acme/departments/ops/people-organization/people/directory/team/team-1/overview",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/directory/team/team-1/positions",
            "/holdings/acme/branches/main/@record/people-organization/people/directory/team/team-1/people",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Explorer),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/directory/team/team-1/people",
            "/holdings/other/@record/people-organization/people/directory/team/team-1/people",
            "/holdings/ACME/people-organization/people/directory/team/team-1/people",
            "/holdings/other/people-organization/people/directory/team",
            "/holdings/acme/people-organization/people/directory/team/team-1/extra",
            "/holdings/acme/people-organization/people/directory/team/team-1/changes",
            "/holdings/acme/people-organization/people/directory/team/team-1/settings",
            "/holdings/acme/people-organization/people/directory/team/team-1/history",
            "/holdings/acme/people-organization/people/directory/team/team-1/profile",
            "/holdings/acme/people-organization/people/directory/team/team-1/people/extra",
            "/holdings/acme/people-organization/people/directory/team/team-1/",
            "/holdings/acme/people-organization/people/directory/team/has space/people",
            "/holdings/acme/people-organization/people/directory/team/%2e%2e/people",
            "/holdings/acme/people-organization/people/directory/team/team-1/people?recordSection=history",
            "/holdings/acme/people-organization/people/directory/team/team-1/people?%72ecordSection=history",
            "/holdings/acme/people-organization/people/directory/team/team-1/people?recordSection=%zz",
            "/holdings/acme/people-organization/people/directory/team/team-1/people?recordSection=overview&section=overview",
            "/holdings/other/branches/main/people-organization/people/directory/team/team-1/people",
            "/holdings/acme/branches//people-organization/people/directory/team/team-1/people",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/team/team-1/people",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/directory/team/team-1/people",
            "/holdings/acme/branches/main/branches/other/people-organization/people/directory/team/team-1/people",
            "/holdings/acme/foo/people-organization/people/directory/team/team-1/people",
            "/holdings/acme/branches/../people-organization/people/directory/team/team-1/people",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/directory/team/{}/people",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/acme/people-organization/other/directory/team/team-1/people",
            "/holdings/other/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/other/directory/team/team-1/people",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/directory/level".to_owned())
            ),
            Entry::List(Screen::Explorer)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/users-access/teams".to_owned())
            ),
            Entry::List(Screen::AccessTeams)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/directory/team/team-1/people".to_owned()),
        );
        assert_eq!(follow(&holding, &foreign), None);
        assert_eq!(follow(&foreign, &holding), Some((Screen::Explorer, None)));
        assert_eq!(follow(&holding, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn team_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn team_segment_id(text: &str) -> Option<String>"));
        assert!(production.contains("fn team_section_ok(section: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_directory_team(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_directory_team(path, slug, &raw)"));
        assert!(production.contains("\"team\""));
        assert!(production.contains("if parts[2] != slug {"));
        assert_eq!(production.matches("Entry::List(Screen::Explorer)").count(), 11);
        assert!(production.contains("ExplorerList(port.0, slug)"));
        assert_eq!(production.matches("ExplorerList(port.0, slug)").count(), 1);
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let explorer_at = mount.find("ExplorerView").expect("explorer view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < explorer_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_people_directory_person_route_threads_sections_and_fails_closed() {
        for section in ["profile", "work", "pay", "access"] {
            assert!(person_section_ok(section), "{section}");
            assert_eq!(person_section(section), Some(section));
        }
        for section in ["", "overview", "history", "Profile", " profile"] {
            assert!(!person_section_ok(section), "{section}");
            assert_eq!(person_section(section), None, "{section}");
        }
        assert!(person_query_ok("/x?recordSection=work", "work"));
        assert!(person_query_ok("/x?tab=pay", "work"));
        assert!(!person_query_ok("/x?recordSection=work", "profile"));
        assert!(!person_query_ok("/x?recordSection=history", "history"));
        assert!(!person_query_ok("/x?recordSection=%zz", "profile"));
        assert!(!person_query_ok("/x?section=work&%73ection=work", "work"));
        let bare = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/person-1".to_owned()),
        );
        let want_profile = Entry::Link(Link::Person("person-1".to_owned(), "profile"));
        assert_eq!(bare, want_profile);
        for raw in [
            "/holdings/acme/@record/people-organization/people/directory/person-1",
            "/holdings/acme/branches/main/people-organization/people/directory/person-1",
            "/holdings/acme/departments/ops/people-organization/people/directory/person-1",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/directory/person-1",
            "/holdings/acme/branches/main/@record/people-organization/people/directory/person-1",
            "/holdings/acme/people-organization/people/directory/person-1/profile",
            "/holdings/acme/people-organization/people/directory/person-1?recordSection=profile",
            "/holdings/acme/people-organization/people/directory/person-1?section=profile#top",
            "/holdings/acme/people-organization/people/directory/person-1?%72ecordSection=profile",
            "/holdings/acme/people-organization/people/directory/person-1?view=internal",
            "/holdings/acme/people-organization/people/directory/person-1?tab=pay",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_profile, "{raw}");
            assert_eq!(follow(&bare, &entry_for("acme", Some(raw.to_owned()))), None, "{raw}");
        }
        let work = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/person-1/work".to_owned()),
        );
        assert_eq!(work, Entry::Link(Link::Person("person-1".to_owned(), "work")));
        for (raw, section) in [
            ("/holdings/acme/@record/people-organization/people/directory/person-1/work", "work"),
            ("/holdings/acme/people-organization/people/directory/person-1/pay", "pay"),
            ("/holdings/acme/people-organization/people/directory/person-1/access", "access"),
            ("/holdings/acme/branches/main/people-organization/people/directory/person-1/pay", "pay"),
            ("/holdings/acme/people-organization/people/directory/person-1/work?recordSection=work", "work"),
            ("/holdings/acme/people-organization/people/directory/person-1/work?section=%77ork", "work"),
            ("/holdings/acme/people-organization/people/directory/person-1/work?%72ecordSection=work", "work"),
            ("/holdings/acme/@record/people-organization/people/directory/person-1/access?view=internal#top", "access"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Person("person-1".to_owned(), section)),
                "{raw}"
            );
        }
        assert_eq!(follow(&Entry::Nav, &bare), Some((Screen::Person, Some(Link::Person("person-1".to_owned(), "profile")))));
        assert_eq!(follow(&bare, &work), Some((Screen::Person, Some(Link::Person("person-1".to_owned(), "work")))));
        assert_eq!(follow(&work, &bare), Some((Screen::Person, Some(Link::Person("person-1".to_owned(), "profile")))));
        assert_eq!(follow(&work, &work), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&work, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/other/people-organization/people/directory/person-1",
            "/holdings/other/@record/people-organization/people/directory/person-1/work",
            "/holdings/ACME/people-organization/people/directory/person-1",
            "/holdings/acme/people-organization/people/directory/person-1/history",
            "/holdings/acme/people-organization/people/directory/person-1/overview",
            "/holdings/acme/people-organization/people/directory/person-1/Overview",
            "/holdings/acme/people-organization/people/directory/person-1/ profile",
            "/holdings/acme/people-organization/people/directory/person-1/",
            "/holdings/acme/people-organization/people/directory/person-1/work/extra",
            "/holdings/acme/people-organization/people/directory//work",
            "/holdings/acme/people-organization/people/directory/has space/work",
            "/holdings/acme/people-organization/people/directory/person-1/%77ork",
            "/holdings/acme/people-organization/people/directory/person-1?recordSection=work",
            "/holdings/acme/people-organization/people/directory/person-1/profile?recordSection=work",
            "/holdings/acme/people-organization/people/directory/person-1/work?section=pay",
            "/holdings/acme/people-organization/people/directory/person-1/work?recordSection=history",
            "/holdings/acme/people-organization/people/directory/person-1?section=",
            "/holdings/acme/people-organization/people/directory/person-1?recordSection=%zz",
            "/holdings/acme/people-organization/people/directory/person-1?recordSection=profile&section=profile",
            "/holdings/acme/people-organization/people/directory/person-1/work?section=work&%73ection=work",
            "/holdings/acme/people-organization/people/directory/person-1?%72ecordSection=history",
            "/holdings/other/branches/main/people-organization/people/directory/person-1",
            "/holdings/acme/branches//people-organization/people/directory/person-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/person-1",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/directory/person-1",
            "/holdings/acme/branches/main/branches/other/people-organization/people/directory/person-1",
            "/holdings/acme/foo/people-organization/people/directory/person-1",
            "/holdings/acme/branches/../people-organization/people/directory/person-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some(format!("/holdings/acme/people-organization/people/directory/{}/work", "x".repeat(181)))),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/talent/app-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/people-organization/people/directory/level".to_owned())),
            Entry::List(Screen::Explorer)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/people-organization/people/roster".to_owned())),
            Entry::List(Screen::Roster)
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/person/person-1".to_owned())),
            want_profile
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/person/person-1/overview".to_owned())),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/directory/person-1".to_owned()),
        );
        assert_eq!(follow(&work, &foreign), None);
        assert_eq!(follow(&foreign, &work), Some((Screen::Person, Some(Link::Person("person-1".to_owned(), "work")))));
        assert_eq!(follow(&work, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn entry_for_holding_directory_person(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_directory_person(path, slug, &raw)"));
        assert!(production.contains("fn person_section_ok(section: &str) -> bool"));
        assert!(production.contains("fn person_section(section: &str) -> Option<&'static str>"));
        assert!(production.contains("fn person_query_ok(raw: &str, section: &str) -> bool"));
        assert!(production.contains("record_section_from_raw(raw, &[\"profile\", \"work\", \"pay\", \"access\"])"));
        assert!(production.contains("PersonRecordSection(port.0, slug, person_id.clone(), section.to_owned())"));
        assert!(!production.contains("PersonRecord(port.0, slug, id)"));
        assert!(production.contains("section: open_person_section"));
        assert!(production.contains("person_section.set(section)"));
        assert!(production.contains("let mut person_section = use_signal(|| linked_person_section);"));
        assert_eq!(production.matches("Entry::Link(Link::Person(").count(), 7);
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        let person_at = mount.find("PersonView").expect("person view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < person_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn users_access_navigation_opens_typed_owner_screens_in_people_workspace_and_fails_closed() {
        assert_eq!(Screen::AccessLanding.key(), "people-access-landing");
        assert_eq!(Screen::AccessUsers.key(), "people-access-users");
        assert_eq!(Screen::AccessRoles.key(), "people-access-roles");
        assert_eq!(Screen::AccessTeams.key(), "people-access-teams");
        assert_eq!(Screen::AccessOrganizations.key(), "people-access-organizations");
        assert_eq!(Screen::AccessLanding.label(), "Access landing");
        assert_eq!(Screen::AccessUsers.label(), "Access users");
        assert_ne!(Screen::AccessLanding.key(), Screen::AccessUsers.key());
        assert_ne!(Screen::AccessLanding.label(), Screen::AccessUsers.label());
        assert_ne!(Screen::AccessUsers.key(), Screen::People.key());
        assert_ne!(Screen::AccessUsers.key(), Screen::Roster.key());
        let landing = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/users-access".to_owned()),
        );
        assert_eq!(landing, Entry::List(Screen::AccessLanding));
        let pane_landing = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/users-access".to_owned()),
        );
        assert_eq!(pane_landing, Entry::List(Screen::AccessLanding));
        let users = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/users-access/users".to_owned()),
        );
        assert_eq!(users, Entry::List(Screen::AccessUsers));
        assert_eq!(follow(&landing, &pane_landing), None);
        assert_eq!(
            follow(&landing, &users),
            Some((Screen::AccessUsers, None))
        );
        assert_eq!(
            follow(&users, &landing),
            Some((Screen::AccessLanding, None))
        );
        assert_eq!(
            follow(&Entry::Nav, &landing),
            Some((Screen::AccessLanding, None))
        );
        let roles = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/users-access/roles".to_owned()),
        );
        let teams = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/users-access/teams".to_owned()),
        );
        let organizations = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/users-access/organizations".to_owned()),
        );
        assert_eq!(roles, Entry::List(Screen::AccessRoles));
        assert_eq!(teams, Entry::List(Screen::AccessTeams));
        assert_eq!(organizations, Entry::List(Screen::AccessOrganizations));
        assert_eq!(follow(&landing, &roles), Some((Screen::AccessRoles, None)));
        assert_eq!(follow(&roles, &teams), Some((Screen::AccessTeams, None)));
        assert_eq!(
            follow(&teams, &organizations),
            Some((Screen::AccessOrganizations, None))
        );
        assert_eq!(follow(&roles, &roles), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&organizations, &root), Some((Screen::Home, None)));
        assert_eq!(
            entry_for("acme", Some("/people/acme/users-access".to_owned())),
            Entry::List(Screen::AccessLanding)
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/users-access/users".to_owned())),
            Entry::List(Screen::AccessUsers)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/users-access/roles".to_owned())
            ),
            Entry::List(Screen::AccessRoles)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/users-access/teams".to_owned())
            ),
            Entry::List(Screen::AccessTeams)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/users-access/organizations".to_owned())
            ),
            Entry::List(Screen::AccessOrganizations)
        );
        for raw in [
            "/holdings/acme/people-organization/people/users-access?recordSection=overview",
            "/holdings/acme/people-organization/people/users-access?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/users-access?view=users",
            "/holdings/acme/@record/people-organization/people/users-access/teams?view=teams#top",
            "/holdings/acme/people-organization/people/users-access/users?section=overview#top",
            "/people/acme/users-access/roles?section=overview#top",
        ] {
            assert!(users_access_query_ok(raw), "{raw}");
            let want = if raw.contains("/teams") {
                Entry::List(Screen::AccessTeams)
            } else if raw.contains("/roles") {
                Entry::List(Screen::AccessRoles)
            } else if raw.contains("/users-access/users") {
                Entry::List(Screen::AccessUsers)
            } else {
                Entry::List(Screen::AccessLanding)
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        for raw in [
            "/holdings/other/people-organization/people/users-access",
            "/holdings/other/@record/people-organization/people/users-access",
            "/holdings/other/people-organization/people/users-access/roles",
            "/holdings/ACME/people-organization/people/users-access",
            "/people/other/users-access",
            "/people/other/users-access/roles",
            "/holdings/acme/people-organization/people/users-access/bogus",
            "/holdings/acme/people-organization/people/users-access/Users",
            "/holdings/acme/people-organization/people/users-access/",
            "/holdings/acme/people-organization/people/users-access/users/extra",
            "/people/acme/users-access/bogus",
            "/people/acme/users-access/",
            "/people/acme/users-access/users/extra",
            "/holdings/acme/people-organization/people/users-access?recordSection=history",
            "/holdings/acme/people-organization/people/users-access?%72ecordSection=history",
            "/holdings/acme/people-organization/people/users-access?section=%68istory",
            "/holdings/acme/people-organization/people/users-access?recordSection=%zz",
            "/holdings/acme/people-organization/people/users-access?recordSection=overview&section=overview",
            "/people/acme/users-access/roles?recordSection=history",
            "/people/acme/users-access/roles?section=%68istory",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!users_access_query_ok(
            "/holdings/acme/people-organization/people/users-access?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/other/people-organization/talent/app-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/clearance".to_owned())),
            Entry::List(Screen::Clearances)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/users-access".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&landing, &foreign), None);
        assert_eq!(
            follow(&foreign, &roles),
            Some((Screen::AccessRoles, None))
        );
        assert_eq!(follow(&landing, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn users_access_query_ok(raw: &str) -> bool"));
        assert!(production.contains("entry_for_holding_users_access(path, slug, &raw)"));
        assert!(production.contains("\"users-access\""));
        assert!(production.contains("Entry::List(Screen::AccessLanding)"));
        assert!(production.contains("Entry::List(Screen::AccessUsers)"));
        assert!(production.contains("Entry::List(Screen::AccessRoles)"));
        assert!(production.contains("Entry::List(Screen::AccessTeams)"));
        assert!(production.contains("Entry::List(Screen::AccessOrganizations)"));
        assert_eq!(production.matches("Entry::List(Screen::AccessLanding)").count(), 2);
        assert_eq!(production.matches("Entry::List(Screen::AccessUsers)").count(), 2);
        assert!(production.contains("UsersAccessLanding(port.0, slug)"));
        assert!(production.contains("UsersAccessUsers(port.0, slug)"));
        assert!(production.contains("UsersAccessRoles(port.0, slug)"));
        assert!(production.contains("UsersAccessTeams(port.0, slug)"));
        assert!(production.contains("UsersAccessOrganizations(port.0, slug)"));
        assert!(production.contains("people-access-landing"));
        assert!(production.contains("people-access-users"));
        assert!(production.contains("people-access-roles"));
        assert!(production.contains("people-access-teams"));
        assert!(production.contains("people-access-organizations"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let access_at = mount.find("AccessUsersView").expect("access view");
        let landing_at = mount.find("AccessLandingView").expect("landing view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < landing_at);
        assert!(gate_at < port_at && port_at < entry_at && entry_at < access_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(!mount.contains("list_access_entries"));
        assert!(!mount.contains("get_access_metadata"));
    }

    #[test]
    fn users_access_landing_gate_regression_mirrors_sibling_screens() {
        let landing = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/users-access".to_owned()),
        );
        assert_eq!(landing, Entry::List(Screen::AccessLanding));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/people-organization/people/users-access".to_owned())
            ),
            Entry::List(Screen::AccessLanding)
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/users-access".to_owned())),
            Entry::List(Screen::AccessLanding)
        );
        let users = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/users-access/users".to_owned()),
        );
        assert_eq!(users, Entry::List(Screen::AccessUsers));
        assert_eq!(
            entry_for("acme", Some("/people/acme/users-access/users".to_owned())),
            Entry::List(Screen::AccessUsers)
        );
        assert_eq!(
            follow(&Entry::Nav, &landing),
            Some((Screen::AccessLanding, None))
        );
        assert_eq!(follow(&landing, &landing), None);
        assert_eq!(
            follow(&landing, &users),
            Some((Screen::AccessUsers, None))
        );
        assert_eq!(
            follow(&users, &landing),
            Some((Screen::AccessLanding, None))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&landing, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&landing, &Entry::Unavailable), None);
        for raw in [
            "/holdings/acme/people-organization/people/users-access?recordSection=overview",
            "/holdings/acme/people-organization/people/users-access?section=overview#top",
            "/holdings/acme/people-organization/people/users-access?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/users-access?view=users",
            "/people/acme/users-access?tab=pay",
            "/holdings/acme/branches/main/people-organization/people/users-access",
            "/holdings/acme/departments/ops/people-organization/people/users-access",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/users-access",
            "/holdings/acme/branches/main/@record/people-organization/people/users-access",
            "/holdings/acme/branches/main%2Dhub/people-organization/people/users-access",
            "/holdings/acme/departments/%6fps/people-organization/people/users-access?recordSection=overview",
        ] {
            assert!(users_access_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::AccessLanding),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/people-organization/people/users-access/users?recordSection=overview",
            "/holdings/acme/people-organization/people/users-access/users?section=overview#top",
            "/holdings/acme/people-organization/people/users-access/users?view=users",
            "/people/acme/users-access/users?tab=pay",
        ] {
            assert!(users_access_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::AccessUsers),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/people-organization/people/users-access?recordSection=history",
            "/holdings/acme/people-organization/people/users-access?%72ecordSection=history",
            "/holdings/acme/people-organization/people/users-access?section=%68istory",
            "/holdings/acme/people-organization/people/users-access?recordSection=%zz",
            "/holdings/acme/people-organization/people/users-access?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/users-access/users?recordSection=history",
            "/people/acme/users-access?recordSection=history",
            "/people/acme/users-access/users?section=%68istory",
        ] {
            assert!(!users_access_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/main%2Fevil/people-organization/people/users-access",
            "/holdings/acme/branches/main%252Fevil/people-organization/people/users-access",
            "/holdings/acme/branches/%2E%2E/people-organization/people/users-access",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/users-access",
            "/holdings/acme/branches/main/people-organization/people/users-access/bogus",
            "/holdings/acme/branches/main/people-organization/people/users-access/%75sers",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/users-access".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&landing, &foreign), None);
        assert_eq!(
            follow(&foreign, &landing),
            Some((Screen::AccessLanding, None))
        );
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn AccessLandingView(port: Port, slug: String) -> Element"));
        assert!(production.contains("UsersAccessLanding(port.0, slug)"));
        assert!(production.contains("EvaluationCycles, HrSettingsSection"));
        assert!(production.contains("UsersAccessLanding, View"));
        assert_eq!(production.matches("Entry::List(Screen::AccessLanding)").count(), 2);
        assert_eq!(production.matches("Entry::List(Screen::AccessUsers)").count(), 2);
        assert_eq!(production.matches("AccessLandingView").count(), 2);
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let boot_at = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let resolved_at = mount.find("resolve_context").expect("resolved context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let landing_at = mount.find("AccessLandingView").expect("landing view");
        assert!(
            boot_at < resolved_at
                && resolved_at < gate_at
                && gate_at < port_at
                && port_at < entry_at
                && entry_at < landing_at
        );
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".ok()\n        .flatten()"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("sign_in_required(raw)"));
        assert_eq!(mount.matches("HttpPeoplePort::new").count(), 1);
    }

    #[test]
    fn access_teams_route_opens_typed_list_and_fails_closed_elsewhere() {
        assert_eq!(Screen::AccessTeams.key(), "people-access-teams");
        assert_eq!(Screen::AccessTeams.label(), "Access teams");
        assert_ne!(Screen::AccessTeams.key(), Screen::AccessRoles.key());
        assert_ne!(Screen::AccessTeams.label(), Screen::AccessRoles.label());
        let teams = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/users-access/teams".to_owned()),
        );
        assert_eq!(teams, Entry::List(Screen::AccessTeams));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/users-access/teams".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::AccessTeams));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/users-access/teams".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::AccessTeams));
        assert_eq!(follow(&teams, &pane), None);
        assert_eq!(follow(&teams, &branched), None);
        assert_eq!(follow(&branched, &teams), None);
        assert_eq!(
            follow(&Entry::Nav, &teams),
            Some((Screen::AccessTeams, None))
        );
        assert_eq!(follow(&teams, &teams), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&teams, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/users-access/teams?recordSection=overview",
            "/holdings/acme/people-organization/people/users-access/teams?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/users-access/teams?section=overview#top",
            "/holdings/acme/people-organization/people/users-access/teams?view=teams",
            "/holdings/acme/departments/ops/people-organization/people/users-access/teams",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/users-access/teams",
            "/holdings/acme/branches/main/@record/people-organization/people/users-access/teams",
            "/holdings/acme/departments/ops/@record/people-organization/people/users-access/teams?recordSection=overview",
            "/holdings/acme/branches/main/departments/ops/@record/people-organization/people/users-access/teams",
        ] {
            assert!(users_access_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::AccessTeams),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/users-access/teams",
            "/holdings/other/@record/people-organization/people/users-access/teams",
            "/holdings/other/branches/main/people-organization/people/users-access/teams",
            "/holdings/ACME/people-organization/people/users-access/teams",
            "/holdings/acme/people-organization/people/users-access/teams?recordSection=history",
            "/holdings/acme/people-organization/people/users-access/teams?%72ecordSection=history",
            "/holdings/acme/people-organization/people/users-access/teams?section=%68istory",
            "/holdings/acme/people-organization/people/users-access/teams?recordSection=%zz",
            "/holdings/acme/people-organization/people/users-access/teams?section=",
            "/holdings/acme/people-organization/people/users-access/teams?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/users-access/teams",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/users-access/teams",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/users-access/teams",
            "/holdings/acme/branches/main/branches/other/people-organization/people/users-access/teams",
            "/holdings/acme/foo/main/people-organization/people/users-access/teams",
            "/holdings/acme/branches/../people-organization/people/users-access/teams",
            "/holdings/acme/branches/main/people-organization/people/users-access/teams?recordSection=history",
            "/holdings/acme/people-organization/people/users-access/teams/extra",
            "/holdings/acme/people-organization/people/users-access/teams/",
            "/holdings/acme/people-organization/people/users-access/Teams",
            "/holdings/acme/people-organization/people/users-access/team",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!users_access_query_ok(
            "/holdings/acme/people-organization/people/users-access/teams?section=%68istory"
        ));
        for raw in [
            "/holdings/acme/people-organization/people",
            "/holdings/acme/people-organization/people/users-accessx/teams",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/other/people-organization/talent/app-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/users-access/roles".to_owned())
            ),
            Entry::List(Screen::AccessRoles)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/users-access/teams".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&teams, &foreign), None);
        assert_eq!(
            follow(&foreign, &teams),
            Some((Screen::AccessTeams, None))
        );
        assert_eq!(follow(&teams, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn users_access_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_users_access(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_users_access(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"users-access\""));
        assert_eq!(
            production.matches("Entry::List(Screen::AccessTeams)").count(),
            2
        );
        assert!(production.contains("UsersAccessTeams(port.0, slug)"));
        assert!(production.contains("people-access-teams"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let teams_at = mount.find("AccessTeamsView").expect("teams view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < teams_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn shared_route_tick_hook_drives_back_forward_without_reset_or_stale_context() {
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        let first = entry_for("acme", Some("/people/acme/person/person-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/people/other/person/person-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/people/acme/person/person-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Person, Some(Link::Person("person-2".to_owned(), "profile"))))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&moved, &root), Some((Screen::Home, None)));
    }

    #[test]
    fn holding_benefits_bare_root_query_opens_benefits_list_and_denies_the_rest() {
        for raw in [
            "/?product=benefits",
            "?product=benefits",
            "/?product=benefit%73",
            "/?product=benefits&recordSection=overview",
            "/?product=benefits&company=other",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Benefits),
                "{raw}"
            );
        }
        for raw in [
            "/",
            "",
            "/?product=people",
            "/?product=Benefits",
            "/?product=benefits%20",
            "/product-entry?product=benefits",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for raw in [
            "/?product=benefits&product=benefits",
            "/?product=benefits&recordSection=history",
            "/?product=benefits&recordSection=overview&recordSection=overview",
            "/?product=%zz",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/?product=benefits".to_owned())),
            Entry::Nav
        );
        let root = entry_for("acme", Some("/?product=people".to_owned()));
        let benefits = entry_for("acme", Some("/?product=benefits".to_owned()));
        assert_eq!(follow(&root, &benefits), Some((Screen::Benefits, None)));
    }

    #[test]
    fn holding_benefits_deep_links_wire_typed_screens_and_fail_closed() {
        assert_eq!(benefit_segment_id("benefit-1").as_deref(), Some("benefit-1"));
        assert_eq!(benefit_segment_id("benefit%3A1").as_deref(), Some("benefit:1"));
        assert_eq!(benefit_segment_id("benefit%2D1").as_deref(), Some("benefit-1"));
        assert_eq!(benefit_segment_id("benefit%2F1"), None);
        assert_eq!(benefit_segment_id("benefit%252F1"), None);
        assert_eq!(benefit_segment_id("%2E%2E"), None);
        assert_eq!(benefit_segment_id(".."), None);
        assert_eq!(benefit_segment_id("."), None);
        assert_eq!(benefit_segment_id("benefit%zz"), None);
        assert_eq!(benefit_segment_id(" benefit-1"), None);
        assert_eq!(benefit_segment_id("benefit-1 "), None);
        assert_eq!(benefit_segment_id("%6dine"), None);
        assert_eq!(benefit_segment_id("%65nrollments"), None);
        let index = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits".to_owned()),
        );
        assert_eq!(index, Entry::List(Screen::Benefits));
        for raw in [
            "/holdings/%61cme/people-organization/benefits",
            "/holdings/%61cme/@record/people-organization/benefits",
            "/holdings/%61cme/branches/main/people-organization/benefits",
            "/holdings/acme/branches/main/people-organization/benefits",
            "/holdings/acme/departments/ops/@record/people-organization/benefits",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Benefits),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/%61cme/people-organization/benefits/benefit%3A1/overview".to_owned())
            ),
            Entry::Link(Link::Benefit("benefit:1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/people-organization/benefits/benefit%2D1".to_owned())
            ),
            Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview"))
        );
        let plans = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits/plans".to_owned()),
        );
        assert_eq!(plans, Entry::List(Screen::Benefits));
        assert_eq!(follow(&index, &plans), None);
        let enrollments = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits/enrollments".to_owned()),
        );
        assert_eq!(enrollments, Entry::List(Screen::Enrollments));
        assert_eq!(
            follow(&index, &enrollments),
            Some((Screen::Enrollments, None))
        );
        let mine = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits/mine".to_owned()),
        );
        assert_eq!(mine, Entry::List(Screen::MyBenefits));
        assert_eq!(follow(&enrollments, &mine), Some((Screen::MyBenefits, None)));
        let pane_index = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/benefits".to_owned()),
        );
        let pane_enrollments = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/benefits/enrollments".to_owned()),
        );
        let pane_mine = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/benefits/mine".to_owned()),
        );
        assert_eq!(pane_index, Entry::List(Screen::Benefits));
        assert_eq!(pane_enrollments, Entry::List(Screen::Enrollments));
        assert_eq!(pane_mine, Entry::List(Screen::MyBenefits));
        assert_eq!(follow(&index, &pane_index), None);
        assert_eq!(follow(&enrollments, &pane_enrollments), None);
        assert_eq!(follow(&mine, &pane_mine), None);
        let enrollment = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits/benefit-1".to_owned()),
        );
        let enrollment_sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits/benefit-1/overview".to_owned()),
        );
        let pane_enrollment = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/benefits/benefit-1".to_owned()),
        );
        let pane_sectioned = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/benefits/benefit-1/overview"
                    .to_owned(),
            ),
        );
        let want_enrollment = Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview"));
        assert_eq!(enrollment, want_enrollment);
        assert_eq!(enrollment_sectioned, want_enrollment);
        assert_eq!(pane_enrollment, want_enrollment);
        assert_eq!(pane_sectioned, want_enrollment);
        assert_eq!(follow(&enrollment, &enrollment_sectioned), None);
        assert_eq!(follow(&enrollment, &pane_sectioned), None);
        assert_eq!(
            follow(&index, &enrollment),
            Some((
                Screen::Benefit,
                Some(Link::Benefit("benefit-1".to_owned(), "overview"))
            ))
        );
        let plan = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1".to_owned()),
        );
        let plan_sectioned = entry_for(
            "acme",
            Some(
                "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/overview"
                    .to_owned(),
            ),
        );
        let pane_plan = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/benefits/records/benefit_plan/plan-1/overview"
                    .to_owned(),
            ),
        );
        let want_plan = Entry::Link(Link::BenefitPlan("plan-1".to_owned(), "overview"));
        assert_eq!(plan, want_plan);
        assert_eq!(plan_sectioned, want_plan);
        assert_eq!(pane_plan, want_plan);
        assert_eq!(follow(&plan, &plan_sectioned), None);
        assert_eq!(
            follow(&plans, &plan),
            Some((
                Screen::BenefitPlan,
                Some(Link::BenefitPlan("plan-1".to_owned(), "overview"))
            ))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&plan, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&mine, &root), Some((Screen::Home, None)));
        for (raw, want) in [
            (
                "/holdings/acme/people-organization/benefits?view=plans",
                Entry::List(Screen::Benefits),
            ),
            (
                "/holdings/acme/people-organization/benefits?recordSection=overview",
                Entry::List(Screen::Benefits),
            ),
            (
                "/holdings/acme/people-organization/benefits/plans?view=plans#top",
                Entry::List(Screen::Benefits),
            ),
            (
                "/holdings/acme/@record/people-organization/benefits/mine?%72ecordSection=%6fverview",
                Entry::List(Screen::MyBenefits),
            ),
            (
                "/holdings/acme/people-organization/benefits/benefit-2/overview?section=overview",
                Entry::Link(Link::Benefit("benefit-2".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-2?recordSection=overview",
                Entry::Link(Link::BenefitPlan("plan-2".to_owned(), "overview")),
            ),
        ] {
            assert!(benefit_query_ok(raw), "{raw}");
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        for rejected in [
            "/holdings/other/people-organization/benefits",
            "/holdings/other/@record/people-organization/benefits",
            "/holdings/ACME/people-organization/benefits",
            "/holdings/other/people-organization/benefits/plans",
            "/holdings/other/people-organization/benefits/enrollments",
            "/holdings/other/people-organization/benefits/mine",
            "/holdings/other/people-organization/benefits/benefit-1",
            "/holdings/other/people-organization/benefits/benefit-1/overview",
            "/holdings/other/people-organization/benefits/records/benefit_plan/plan-1",
            "/holdings/other/@record/people-organization/benefits/benefit-1/overview",
            "/holdings/acme/people-organization/benefits/",
            "/holdings/acme/people-organization/benefits/records",
            "/holdings/acme/people-organization/benefits/records/benefit_plan",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/",
            "/holdings/acme/people-organization/benefits/records/other/plan-1",
            "/holdings/acme/people-organization/benefits/enrollments/extra",
            "/holdings/acme/people-organization/benefits/plans/extra",
            "/holdings/acme/people-organization/benefits/mine/extra",
            "/holdings/acme/people-organization/benefits/benefit-1/history",
            "/holdings/acme/people-organization/benefits/benefit-1/Overview",
            "/holdings/acme/people-organization/benefits/benefit-1/%6fverview",
            "/holdings/acme/people-organization/benefits/benefit-1/overview/extra",
            "/holdings/acme/people-organization/benefits/has space",
            "/holdings/acme/@record/people-organization/benefits/benefit-1/documents",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/history",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/Overview",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/overview/extra",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/has space/overview",
            "/holdings/acme/people-organization/benefits?recordSection=history",
            "/holdings/acme/people-organization/benefits/plans?%72ecordSection=history",
            "/holdings/acme/people-organization/benefits/mine?section=%68istory",
            "/holdings/acme/people-organization/benefits?recordSection=%zz",
            "/holdings/acme/people-organization/benefits?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/benefits/benefit-1?recordSection=history",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1?section=",
            "/holdings/%2561cme/people-organization/benefits",
            "/holdings/acme%2Fevil/people-organization/benefits",
            "/holdings/%2E%2E/people-organization/benefits",
            "/holdings/acme/people-organization/benefits/benefit%2F1/overview",
            "/holdings/acme/people-organization/benefits/benefit%252F1",
            "/holdings/acme/people-organization/benefits/%2E%2E/overview",
            "/holdings/acme/people-organization/benefits/..",
            "/holdings/acme/people-organization/benefits/benefit%zz/overview",
            "/holdings/acme/people-organization/benefits/%6dine",
            "/holdings/acme/people-organization/benefits/%6dine/overview",
            "/holdings/acme/people-organization/benefits/%65nrollments",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/benefits/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/benefits/records/benefit_plan/{}/overview",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/people/users-access",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/other/people-organization/talent/app-1/overview",
            "/people/acme/benefit/benefit-1",
            "/people/acme/@record/benefit/benefit-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/people/acme/benefit/benefit-1".to_owned())),
            Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/@record/benefit/benefit-1/overview".to_owned())),
            Entry::Link(Link::Benefit("benefit-1".to_owned(), "overview"))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/benefits".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&index, &foreign), None);
        assert_eq!(follow(&foreign, &index), Some((Screen::Benefits, None)));
        assert_eq!(follow(&index, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn entry_for_holding_benefits(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_benefits(path, slug, &raw)"));
        assert!(production.contains("benefit_segment_id(id)"));
        assert!(production.contains("pct_decode(parts[2]).as_deref() != Some(slug)"));
        assert!(production.contains("Entry::List(Screen::Benefits)"));
        assert!(production.contains("Entry::List(Screen::Enrollments)"));
        assert!(production.contains("Entry::List(Screen::MyBenefits)"));
        assert!(production.contains("\"benefit_plan\""));
        assert!(production.contains("BenefitsList(port.0, slug)"));
        assert!(production.contains("BenefitsEnrollmentsList(port.0, slug)"));
        assert!(production.contains("MyBenefitsList(port.0, slug)"));
        assert!(production.contains("BenefitPlanRecordSection(port.0, slug, id, section.to_owned())"));
        assert!(!production.contains("BenefitPlanRecord(port.0, slug, id)"));
        assert!(production.contains("BenefitRecordSection(port.0, slug, id, section.to_owned())"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let benefits_at = mount.find("BenefitsView").expect("benefits view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < benefits_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_my_benefits_route_opens_typed_screen_and_fails_closed() {
        assert_eq!(Screen::MyBenefits.key(), "people-my-benefits");
        assert_eq!(Screen::MyBenefits.label(), "My benefits");
        let mine = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits/mine".to_owned()),
        );
        assert_eq!(mine, Entry::List(Screen::MyBenefits));
        assert_eq!(
            follow(&Entry::Nav, &mine),
            Some((Screen::MyBenefits, None))
        );
        assert_eq!(follow(&mine, &mine), None);
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/benefits/mine".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::MyBenefits));
        assert_eq!(follow(&mine, &pane), None);
        assert_eq!(follow(&pane, &mine), None);
        for raw in [
            "/holdings/acme/branches/main/people-organization/benefits/mine",
            "/holdings/acme/departments/ops/people-organization/benefits/mine",
            "/holdings/acme/branches/main/departments/ops/people-organization/benefits/mine",
            "/holdings/acme/branches/main/@record/people-organization/benefits/mine",
            "/holdings/acme/departments/ops/@record/people-organization/benefits/mine?%72ecordSection=%6fverview",
            "/holdings/acme/branches/main/departments/ops/@record/people-organization/benefits/mine?view=mine&q=term#top",
        ] {
            let scoped = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(scoped, Entry::List(Screen::MyBenefits), "{raw}");
            assert_eq!(follow(&mine, &scoped), None, "{raw}");
            assert_eq!(follow(&scoped, &mine), None, "{raw}");
        }
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&mine, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/benefits/mine?view=mine",
            "/holdings/acme/people-organization/benefits/mine?q=term",
            "/holdings/acme/people-organization/benefits/mine?section=overview",
            "/holdings/acme/people-organization/benefits/mine?%72ecordSection=%6fverview#top",
        ] {
            assert!(benefit_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::MyBenefits),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/benefits/mine",
            "/holdings/other/branches/main/people-organization/benefits/mine",
            "/holdings/ACME/people-organization/benefits/mine",
            "/holdings/acme/people-organization/benefits/mine/",
            "/holdings/acme/people-organization/benefits/mine/extra",
            "/holdings/acme/people-organization/benefits/%6dine",
            "/holdings/acme/people-organization/benefits/mine?recordSection=history",
            "/holdings/acme/people-organization/benefits/mine?section=%68istory",
            "/holdings/acme/people-organization/benefits/mine?recordSection=%zz",
            "/holdings/acme/branches//people-organization/benefits/mine",
            "/holdings/acme/branches/main%2Fevil/people-organization/benefits/mine",
            "/holdings/acme/departments/ops/branches/main/people-organization/benefits/mine",
            "/holdings/acme/branches/main/branches/other/people-organization/benefits/mine",
            "/holdings/acme/foo/main/people-organization/benefits/mine",
            "/holdings/acme/branches/../people-organization/benefits/mine",
            "/holdings/acme/branches/main/people-organization/benefits/mine/extra",
            "/holdings/acme/branches/main/people-organization/benefits/mine?recordSection=history",
            "/holdings/other/@record/people-organization/benefits/mine",
            "/holdings/acme/branches/main/@record/people-organization/benefits/mine?section=",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/people-organization/benefits",
            "/holdings/acme/people-organization/benefits/enrollments",
            "/holdings/acme/people-organization/people/roster",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/benefits/mine".to_owned()),
        );
        assert_eq!(follow(&mine, &foreign), None);
        assert_eq!(
            follow(&foreign, &mine),
            Some((Screen::MyBenefits, None))
        );
        assert_eq!(follow(&mine, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn entry_for_holding_benefits(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("roster_scope_ok(&parts[3..org])"));
        assert!(production.contains("MyBenefitsList(port.0, slug)"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let mine_at = mount.find("MyBenefitsView").expect("mine view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < mine_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn benefit_plan_section_is_preserved_through_entry_to_section_view() {
        assert!(benefit_plan_section_ok("overview"));
        assert!(!benefit_plan_section_ok(""));
        assert!(!benefit_plan_section_ok("history"));
        assert!(!benefit_plan_section_ok("Overview"));
        assert!(!benefit_plan_section_ok(" overview"));
        assert_eq!(benefit_plan_section("overview"), Some("overview"));
        assert_eq!(benefit_plan_section(""), None);
        assert_eq!(benefit_plan_section("history"), None);
        assert_eq!(benefit_plan_segment_id("plan-1").as_deref(), Some("plan-1"));
        assert_eq!(benefit_plan_segment_id("plan%3A1").as_deref(), Some("plan:1"));
        assert_eq!(benefit_plan_segment_id("plan%2D1").as_deref(), Some("plan-1"));
        assert_eq!(benefit_plan_segment_id("plan%2F1"), None);
        assert_eq!(benefit_plan_segment_id("plan%5C1"), None);
        assert_eq!(benefit_plan_segment_id("plan%252F1"), None);
        assert_eq!(benefit_plan_segment_id("plan%253A1"), None);
        assert_eq!(benefit_plan_segment_id("%2E%2E"), None);
        assert_eq!(benefit_plan_segment_id("plan%zz"), None);
        assert_eq!(benefit_plan_segment_id(" plan-1"), None);
        assert_eq!(benefit_plan_segment_id("plan-1 "), None);
        let want = Entry::Link(Link::BenefitPlan("plan-1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/overview",
            "/holdings/acme/@record/people-organization/benefits/records/benefit_plan/plan-1",
            "/holdings/acme/@record/people-organization/benefits/records/benefit_plan/plan-1/overview",
            "/people/acme/benefit-plan/plan-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/benefits/records/benefit_plan/plan%3A1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::BenefitPlan("plan:1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/people-organization/benefits/records/benefit_plan/plan%2D1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::BenefitPlan("plan-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/benefits/records/benefit_plan/plan%3A1?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::BenefitPlan("plan:1".to_owned(), "overview"))
        );
        for raw in [
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/history",
            "/holdings/acme/@record/people-organization/benefits/records/benefit_plan/plan-1/enrollments",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/Overview",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/%6fverview",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan%3A1/history",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan%2F1/overview",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan%252F1/overview",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/%2E%2E/overview",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan%zz/overview",
            "/holdings/other/people-organization/benefits/records/benefit_plan/plan%3A1/overview",
            "/holdings/other/@record/people-organization/benefits/records/benefit_plan/plan%3A1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let sectioned = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/benefits/records/benefit_plan/plan-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some((
                Screen::BenefitPlan,
                Some(Link::BenefitPlan("plan-1".to_owned(), "overview"))
            ))
        );
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("BenefitPlanRecordSection(port.0, slug, id, section.to_owned())"));
        assert!(!production.contains("BenefitPlanRecord(port.0, slug, id)"));
        assert!(production.contains("benefit_plan_segment_id(id)"));
        assert!(production.contains("benefit_plan_section.set(section)"));
        assert!(production.contains("section: open_benefit_plan_section"));
        assert!(production.contains("(Some(id), Some(section)) => Entry::Link(Link::BenefitPlan(id, section))"));
    }

    #[test]
    fn holding_evaluation_cycles_route_opens_typed_cycles_screen_and_fails_closed() {
        assert_eq!(Screen::EvaluationCycles.key(), "people-evaluation-cycles");
        assert_eq!(Screen::EvaluationCycles.label(), "Evaluation cycles");
        assert_ne!(Screen::EvaluationCycles.key(), Screen::EvaluationGraph.key());
        assert_ne!(Screen::EvaluationCycles.label(), Screen::EvaluationGraph.label());
        assert_ne!(Screen::EvaluationCycles.key(), Screen::People.key());
        assert_ne!(Screen::EvaluationCycles.key(), Screen::Roster.key());
        let cycles = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/evaluation/cycles".to_owned()),
        );
        assert_eq!(cycles, Entry::List(Screen::EvaluationCycles));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/evaluation/cycles".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::EvaluationCycles));
        assert_eq!(follow(&cycles, &pane), None);
        assert_eq!(follow(&pane, &cycles), None);
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/evaluation/cycles",
            "/holdings/acme/departments/ops/people-organization/people/evaluation/cycles",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/evaluation/cycles",
            "/holdings/acme/branches/main/@record/people-organization/people/evaluation/cycles",
            "/holdings/acme/departments/ops/@record/people-organization/people/evaluation/cycles?recordSection=overview",
        ] {
            let scoped = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(scoped, Entry::List(Screen::EvaluationCycles), "{raw}");
            assert_eq!(follow(&cycles, &scoped), None, "{raw}");
            assert_eq!(follow(&scoped, &cycles), None, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &cycles),
            Some((Screen::EvaluationCycles, None))
        );
        assert_eq!(follow(&cycles, &cycles), None);
        assert_eq!(
            follow(&Entry::List(Screen::EvaluationGraph), &cycles),
            Some((Screen::EvaluationCycles, None))
        );
        assert_eq!(
            follow(&cycles, &Entry::List(Screen::EvaluationGraph)),
            Some((Screen::EvaluationGraph, None))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&cycles, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/evaluation/cycles?view=cycles",
            "/holdings/acme/people-organization/people/evaluation/cycles?view=table",
            "/holdings/acme/people-organization/people/evaluation/cycles?view=cycles&year=2026",
            "/holdings/acme/people-organization/people/evaluation/cycles?recordSection=overview",
            "/holdings/acme/people-organization/people/evaluation/cycles?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/evaluation/cycles?section=overview#top",
            "/holdings/acme/people-organization/people/evaluation/cycles?tab=pay",
        ] {
            assert!(evaluation_cycles_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::EvaluationCycles),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/evaluation/cycles",
            "/holdings/other/@record/people-organization/people/evaluation/cycles",
            "/holdings/ACME/people-organization/people/evaluation/cycles",
            "/holdings/acme/people-organization/people/evaluation/cycles/",
            "/holdings/acme/people-organization/people/evaluation/cycles/extra",
            "/holdings/acme/@record/people-organization/people/evaluation/cycles/extra",
            "/holdings/acme/people-organization/people/evaluation/cycles?recordSection=history",
            "/holdings/acme/people-organization/people/evaluation/cycles?%72ecordSection=history",
            "/holdings/acme/people-organization/people/evaluation/cycles?section=%68istory",
            "/holdings/acme/people-organization/people/evaluation/cycles?recordSection=%zz",
            "/holdings/acme/people-organization/people/evaluation/cycles?section=",
            "/holdings/acme/people-organization/people/evaluation/cycles?recordSection=overview&section=overview",
            "/holdings/acme/@record/people-organization/people/evaluation/cycles?recordSection=history",
            "/holdings/other/branches/main/people-organization/people/evaluation/cycles",
            "/holdings/ACME/branches/main/people-organization/people/evaluation/cycles",
            "/holdings/acme/branches//people-organization/people/evaluation/cycles",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/evaluation/cycles",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/evaluation/cycles",
            "/holdings/acme/branches/main/branches/other/people-organization/people/evaluation/cycles",
            "/holdings/acme/foo/main/people-organization/people/evaluation/cycles",
            "/holdings/acme/branches/../people-organization/people/evaluation/cycles",
            "/holdings/acme/branches/main/people-organization/people/evaluation/cycles?recordSection=history",
            "/holdings/acme/branches/main/people-organization/people/evaluation/cycles/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!evaluation_cycles_query_ok(
            "/holdings/acme/people-organization/people/evaluation/cycles?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/evaluation",
            "/holdings/acme/people-organization/people/evaluation/graph",
            "/holdings/acme/people-organization/people/evaluation/table",
            "/holdings/acme/people-organization/people/evaluation/criteria",
            "/holdings/acme/people-organization/people/evaluation/individual",
            "/holdings/acme/people-organization/people/evaluation/cyclesx",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/people/users-access",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/acme/people-organization/benefits",
            "/people/acme/person/person-1",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/users-access".to_owned())
            ),
            Entry::List(Screen::AccessLanding)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/evaluation/cycles".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&cycles, &foreign), None);
        assert_eq!(
            follow(&foreign, &cycles),
            Some((Screen::EvaluationCycles, None))
        );
        assert_eq!(follow(&cycles, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn evaluation_cycles_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_evaluation_cycles(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_evaluation_cycles(path, slug, &raw)"));
        assert_eq!(production.matches("Entry::List(Screen::EvaluationCycles)").count(), 1);
        assert!(production.contains("EvaluationCycles(port.0, slug)"));
        assert_eq!(production.matches("EvaluationCycles(port.0, slug)").count(), 1);
        assert!(production.contains("EvaluationCycles, HrSettingsSection"));
        assert!(production.contains("UsersAccessLanding, View"));
        assert!(production.contains("people-evaluation-cycles"));
        assert!(production.contains("\"Evaluation cycles\""));
        assert!(production.contains("\"cycles\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let cycles_at = mount.find("EvaluationCyclesView").expect("cycles view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < cycles_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_evaluation_graph_route_opens_typed_graph_screen_and_fails_closed() {
        assert_eq!(Screen::EvaluationGraph.key(), "people-evaluation-graph");
        assert_eq!(Screen::EvaluationGraph.label(), "Evaluation graph");
        assert_ne!(Screen::EvaluationGraph.key(), Screen::EvaluationCycles.key());
        assert_ne!(Screen::EvaluationGraph.label(), Screen::EvaluationCycles.label());
        assert_ne!(Screen::EvaluationGraph.key(), Screen::People.key());
        assert_ne!(Screen::EvaluationGraph.key(), Screen::Roster.key());
        let graph = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/evaluation/graph".to_owned()),
        );
        assert_eq!(graph, Entry::List(Screen::EvaluationGraph));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/evaluation/graph".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::EvaluationGraph));
        assert_eq!(follow(&graph, &pane), None);
        assert_eq!(follow(&pane, &graph), None);
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/evaluation/graph",
            "/holdings/acme/departments/ops/people-organization/people/evaluation/graph",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/evaluation/graph",
            "/holdings/acme/branches/main/@record/people-organization/people/evaluation/graph",
            "/holdings/acme/departments/ops/@record/people-organization/people/evaluation/graph?recordSection=overview",
        ] {
            let scoped = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(scoped, Entry::List(Screen::EvaluationGraph), "{raw}");
            assert_eq!(follow(&graph, &scoped), None, "{raw}");
            assert_eq!(follow(&scoped, &graph), None, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &graph),
            Some((Screen::EvaluationGraph, None))
        );
        assert_eq!(follow(&graph, &graph), None);
        assert_eq!(
            follow(&Entry::List(Screen::EvaluationCycles), &graph),
            Some((Screen::EvaluationGraph, None))
        );
        assert_eq!(
            follow(&graph, &Entry::List(Screen::EvaluationCycles)),
            Some((Screen::EvaluationCycles, None))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&graph, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/evaluation/graph?view=graph",
            "/holdings/acme/people-organization/people/evaluation/graph?view=table",
            "/holdings/acme/people-organization/people/evaluation/graph?view=graph&year=2026",
            "/holdings/acme/people-organization/people/evaluation/graph?recordSection=overview",
            "/holdings/acme/people-organization/people/evaluation/graph?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/evaluation/graph?section=overview#top",
            "/holdings/acme/people-organization/people/evaluation/graph?tab=pay",
        ] {
            assert!(evaluation_graph_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::EvaluationGraph),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/evaluation/graph",
            "/holdings/other/@record/people-organization/people/evaluation/graph",
            "/holdings/ACME/people-organization/people/evaluation/graph",
            "/holdings/acme/people-organization/people/evaluation/graph/",
            "/holdings/acme/people-organization/people/evaluation/graph/extra",
            "/holdings/acme/@record/people-organization/people/evaluation/graph/extra",
            "/holdings/acme/people-organization/people/evaluation/graph?recordSection=history",
            "/holdings/acme/people-organization/people/evaluation/graph?%72ecordSection=history",
            "/holdings/acme/people-organization/people/evaluation/graph?section=%68istory",
            "/holdings/acme/people-organization/people/evaluation/graph?recordSection=%zz",
            "/holdings/acme/people-organization/people/evaluation/graph?section=",
            "/holdings/acme/people-organization/people/evaluation/graph?recordSection=overview&section=overview",
            "/holdings/acme/@record/people-organization/people/evaluation/graph?recordSection=history",
            "/holdings/other/branches/main/people-organization/people/evaluation/graph",
            "/holdings/ACME/branches/main/people-organization/people/evaluation/graph",
            "/holdings/acme/branches//people-organization/people/evaluation/graph",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/evaluation/graph",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/evaluation/graph",
            "/holdings/acme/branches/main/branches/other/people-organization/people/evaluation/graph",
            "/holdings/acme/foo/main/people-organization/people/evaluation/graph",
            "/holdings/acme/branches/../people-organization/people/evaluation/graph",
            "/holdings/acme/branches/main/people-organization/people/evaluation/graph?recordSection=history",
            "/holdings/acme/branches/main/people-organization/people/evaluation/graph/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!evaluation_graph_query_ok(
            "/holdings/acme/people-organization/people/evaluation/graph?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/evaluation",
            "/holdings/acme/people-organization/people/evaluation/table",
            "/holdings/acme/people-organization/people/evaluation/criteria",
            "/holdings/acme/people-organization/people/evaluation/individual",
            "/holdings/acme/people-organization/people/evaluation/graphx",
            "/holdings/acme/people-organization/people/evaluation/cyclesx",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/people/users-access",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/acme/people-organization/benefits",
            "/people/acme/person/person-1",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/evaluation/cycles".to_owned())
            ),
            Entry::List(Screen::EvaluationCycles)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/users-access".to_owned())
            ),
            Entry::List(Screen::AccessLanding)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/evaluation/graph".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&graph, &foreign), None);
        assert_eq!(
            follow(&foreign, &graph),
            Some((Screen::EvaluationGraph, None))
        );
        assert_eq!(follow(&graph, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn evaluation_graph_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_evaluation_graph(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_evaluation_graph(path, slug, &raw)"));
        assert_eq!(production.matches("Entry::List(Screen::EvaluationGraph)").count(), 1);
        assert!(production.contains("EvaluationGraph(port.0, slug)"));
        assert_eq!(production.matches("EvaluationGraph(port.0, slug)").count(), 1);
        assert_eq!(
            production.matches("record_section_query_ok(raw, &[\"overview\"])").count(),
            35
        );
        assert!(production.contains("people-evaluation-graph"));
        assert!(production.contains("\"Evaluation graph\""));
        assert!(production.contains("\"graph\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let graph_at = mount.find("EvaluationGraphView").expect("graph view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < graph_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }
    #[test]
    fn holding_evaluation_criteria_route_opens_typed_screen_and_fails_closed() {
        assert_eq!(Screen::EvaluationCriteria.key(), "people-evaluation-criteria");
        assert_eq!(Screen::EvaluationCriteria.label(), "Evaluation criteria");
        assert_ne!(Screen::EvaluationCriteria.key(), Screen::EvaluationCycles.key());
        assert_ne!(Screen::EvaluationCriteria.label(), Screen::EvaluationCycles.label());
        let want = Entry::List(Screen::EvaluationCriteria);
        for raw in [
            "/holdings/acme/people-organization/people/evaluation/criteria",
            "/holdings/acme/@record/people-organization/people/evaluation/criteria",
            "/holdings/acme/branches/main/people-organization/people/evaluation/criteria",
            "/holdings/acme/departments/ops/people-organization/people/evaluation/criteria",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/evaluation/criteria",
            "/holdings/acme/people-organization/people/evaluation/criteria?recordSection=overview",
            "/holdings/acme/people-organization/people/evaluation/criteria?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/evaluation/criteria?section=overview#top",
        ] {
            assert!(evaluation_criteria_query_ok(raw), "{raw}");
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        for raw in [
            "/holdings/other/people-organization/people/evaluation/criteria",
            "/holdings/other/@record/people-organization/people/evaluation/criteria",
            "/holdings/ACME/people-organization/people/evaluation/criteria",
            "/holdings/acme/people-organization/people/evaluation/criteria/",
            "/holdings/acme/people-organization/people/evaluation/criteria/extra",
            "/holdings/acme/@record/people-organization/people/evaluation/criteria/extra",
            "/holdings/acme/people-organization/people/evaluation/criteria?recordSection=history",
            "/holdings/acme/people-organization/people/evaluation/criteria?%72ecordSection=history",
            "/holdings/acme/people-organization/people/evaluation/criteria?section=%68istory",
            "/holdings/acme/people-organization/people/evaluation/criteria?recordSection=%zz",
            "/holdings/acme/people-organization/people/evaluation/criteria?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/evaluation/criteria?recordSection=history",
            "/holdings/other/branches/main/people-organization/people/evaluation/criteria",
            "/holdings/ACME/branches/main/people-organization/people/evaluation/criteria",
            "/holdings/acme/branches//people-organization/people/evaluation/criteria",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/evaluation/criteria",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/evaluation/criteria",
            "/holdings/acme/branches/main/branches/other/people-organization/people/evaluation/criteria",
            "/holdings/acme/foo/main/people-organization/people/evaluation/criteria",
            "/holdings/acme/branches/../people-organization/people/evaluation/criteria",
            "/holdings/acme/branches/main/people-organization/people/evaluation/criteria?recordSection=history",
            "/holdings/acme/branches/main/people-organization/people/evaluation/criteria/extra",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert!(!evaluation_criteria_query_ok(
            "/holdings/acme/people-organization/people/evaluation/criteria?recordSection=history"
        ));
        assert_eq!(
            follow(&Entry::List(Screen::EvaluationCycles), &want),
            Some((Screen::EvaluationCriteria, None))
        );
        assert_eq!(
            follow(&want, &Entry::List(Screen::EvaluationGraph)),
            Some((Screen::EvaluationGraph, None))
        );
        assert_eq!(follow(&want, &want), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn evaluation_criteria_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_evaluation_criteria(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_evaluation_criteria(path, slug, &raw)"));
        assert_eq!(production.matches("Entry::List(Screen::EvaluationCriteria)").count(), 1);
        assert!(production.contains("EvaluationCriteria(port.0, slug)"));
        assert_eq!(production.matches("EvaluationCriteria(port.0, slug)").count(), 1);
        assert!(production.contains("people-evaluation-criteria"));
        assert!(production.contains("\"Evaluation criteria\""));
        assert!(production.contains("\"criteria\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let criteria_at = mount.find("EvaluationCriteriaView").expect("criteria view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < criteria_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_move_review_route_opens_typed_screen_and_fails_closed() {
        assert_eq!(Screen::MoveReview.key(), "people-move-review");
        assert_eq!(Screen::MoveReview.label(), "Move review");
        let want_link = Link::MoveReview(
            "position".to_owned(),
            "pos-1".to_owned(),
            "level".to_owned(),
            "lvl-1".to_owned(),
        );
        let want = Entry::Link(want_link.clone());
        let review = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1".to_owned()),
        );
        assert_eq!(review, want);
        assert_eq!(
            move_review_params("/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1"),
            Some((
                "position".to_owned(),
                "pos-1".to_owned(),
                "level".to_owned(),
                "lvl-1".to_owned()
            ))
        );
        assert_eq!(
            move_review_params("/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&kind=position"),
            None
        );
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1".to_owned()),
        );
        assert_eq!(pane, want);
        assert_eq!(follow(&review, &pane), None);
        assert_eq!(follow(&pane, &review), None);
        assert_eq!(
            follow(&Entry::Nav, &review),
            Some((Screen::MoveReview, Some(want_link.clone())))
        );
        assert_eq!(follow(&review, &review), None);
        let dept_link = Link::MoveReview(
            "position".to_owned(),
            "pos-1".to_owned(),
            "department".to_owned(),
            "dept-1".to_owned(),
        );
        let dept = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=department&targetId=dept-1".to_owned()),
        );
        assert_eq!(dept, Entry::Link(dept_link.clone()));
        assert_eq!(
            follow(&review, &dept),
            Some((Screen::MoveReview, Some(dept_link)))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&review, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/departments/ops/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/branches/main/@record/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?targetId=lvl-1&targetKind=level&id=pos-1&kind=position",
            "/holdings/acme/people-organization/people/move/review?%6bind=%70osition&id=pos%2D1&targetKind=leve%6c&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1#top",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&tab=pay",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&panel=review",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&recordSection=overview",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&section=overview#top",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&%72ecordSection=%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                want,
                "{raw}"
            );
        }
        assert!(move_query_ok(
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&recordSection=overview"
        ));
        for raw in [
            "/holdings/other/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/other/branches/main/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/ACME/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review",
            "/holdings/acme/people-organization/people/move/review?id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level",
            "/holdings/acme/people-organization/people/move/review?kind=&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=person&id=person-1&targetKind=position&targetId=pos-1",
            "/holdings/acme/people-organization/people/move/review?kind=department&id=dept-1&targetKind=branch&targetId=main-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=branch&targetId=main-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=position&targetId=pos-2",
            "/holdings/acme/people-organization/people/move/review?Kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=Position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&%6bind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos%zz&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?%zz=1&kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos%201&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1%20&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=%20position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos+1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&recordSection=history",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&%72ecordSection=history",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&section=%68istory",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&recordSection=%zz",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&section=",
            "/holdings/acme/people-organization/people/move/review/extra?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/review/?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/branches//people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/foo/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/branches/../people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    format!(
                        "/holdings/acme/people-organization/people/move/review?kind=position&id={}&targetKind=level&targetId=lvl-1",
                        "x".repeat(181)
                    )
                )
            ),
            Entry::Unavailable
        );
        assert!(!move_query_ok(
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1&recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move/batch?kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/moves/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/people/move/reviewx?kind=position&id=pos-1&targetKind=level&targetId=lvl-1",
            "/holdings/acme/people-organization/talent/app-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1".to_owned())
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&review, &foreign), None);
        assert_eq!(
            follow(&foreign, &review),
            Some((Screen::MoveReview, Some(want_link)))
        );
        assert_eq!(follow(&review, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn move_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn move_review_params(raw: &str) -> Option<(String, String, String, String)>"));
        assert!(production.contains("fn entry_for_holding_move_review(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_move_review(path, slug, &raw)"));
        assert!(production.contains("Link::MoveReview(kind, id, target_kind, target_id)"));
        assert!(production.contains("MoveReview(port.0, slug, kind, id, target_kind, target_id)"));
        assert_eq!(
            production
                .matches("MoveReview(port.0, slug, kind, id, target_kind, target_id)")
                .count(),
            1
        );
        assert!(production.contains("people-move-review"));
        assert!(production.contains("\"Move review\""));
        assert!(production.contains("\"review\""));
        assert_eq!(
            production.matches("record_section_query_ok(raw, &[\"overview\"])").count(),
            35
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let review_at = mount.find("MoveReviewView").expect("review view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < review_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_move_route_opens_move_screen_and_fails_closed() {
        assert!(move_ok("person", "person-1"));
        assert!(move_ok("position", "pos-1"));
        assert!(move_ok("department", "dept-1"));
        assert!(!move_ok("branch", "main-1"));
        assert!(!move_ok("level", "lvl-1"));
        assert!(!move_ok("Position", "pos-1"));
        assert!(!move_ok("position", ""));
        assert!(!move_ok("position", "pos 1"));
        assert!(!move_ok("position", "pos/1"));
        assert_eq!(move_screen("position"), Screen::Move);
        assert_eq!(move_screen("person"), Screen::MoveReview);
        assert_eq!(move_screen("department"), Screen::MoveReview);
        let want_link = Link::Move("position".to_owned(), "pos-1".to_owned());
        let want = Entry::Link(want_link.clone());
        let mov = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/move?kind=position&id=pos-1".to_owned()),
        );
        assert_eq!(mov, want);
        assert_eq!(
            move_params("/holdings/acme/people-organization/people/move?kind=position&id=pos-1"),
            Some(("position".to_owned(), "pos-1".to_owned()))
        );
        assert_eq!(
            move_params("/holdings/acme/people-organization/people/move?kind=position&id=pos-1&kind=position"),
            None
        );
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/move?kind=position&id=pos-1".to_owned()),
        );
        assert_eq!(pane, want);
        assert_eq!(follow(&mov, &pane), None);
        assert_eq!(follow(&pane, &mov), None);
        assert_eq!(
            follow(&Entry::Nav, &mov),
            Some((Screen::Move, Some(want_link.clone())))
        );
        assert_eq!(follow(&mov, &mov), None);
        let person = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/move?kind=person&id=person-1".to_owned()),
        );
        assert_eq!(
            person,
            Entry::Link(Link::Move("person".to_owned(), "person-1".to_owned()))
        );
        assert_eq!(
            follow(&mov, &person),
            Some((
                Screen::MoveReview,
                Some(Link::Move("person".to_owned(), "person-1".to_owned()))
            ))
        );
        let dept = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/move?kind=department&id=dept-1".to_owned()),
        );
        assert_eq!(
            dept,
            Entry::Link(Link::Move("department".to_owned(), "dept-1".to_owned()))
        );
        let review = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1".to_owned()),
        );
        assert_eq!(
            follow(&review, &mov),
            Some((Screen::Move, Some(want_link.clone())))
        );
        assert_eq!(
            follow(&mov, &review),
            Some((
                Screen::MoveReview,
                Some(Link::MoveReview(
                    "position".to_owned(),
                    "pos-1".to_owned(),
                    "level".to_owned(),
                    "lvl-1".to_owned()
                ))
            ))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&mov, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/departments/ops/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/branches/main/@record/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move?id=pos-1&kind=position",
            "/holdings/acme/people-organization/people/move?%6bind=%70osition&id=pos%2D1",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1#top",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&tab=pay",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&panel=move",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&recordSection=overview",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&section=overview#top",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&%72ecordSection=%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                want,
                "{raw}"
            );
        }
        assert!(move_query_ok(
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&recordSection=overview"
        ));
        for raw in [
            "/holdings/other/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/other/branches/main/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/ACME/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move",
            "/holdings/acme/people-organization/people/move?id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position",
            "/holdings/acme/people-organization/people/move?kind=&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position&id=",
            "/holdings/acme/people-organization/people/move?kind=branch&id=main-1",
            "/holdings/acme/people-organization/people/move?kind=level&id=lvl-1",
            "/holdings/acme/people-organization/people/move?Kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=Position&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position&kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position&%6bind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos%zz",
            "/holdings/acme/people-organization/people/move?%zz=1&kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos%201",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1%20",
            "/holdings/acme/people-organization/people/move?kind=%20position&id=pos-1",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos+1",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&recordSection=history",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&%72ecordSection=history",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&section=%68istory",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&recordSection=%zz",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&section=",
            "/holdings/acme/people-organization/people/move/?kind=position&id=pos-1",
            "/holdings/acme/branches//people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/foo/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/branches/../people-organization/people/move?kind=position&id=pos-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/move?kind=position&id=pos-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/move?kind=position&id={}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert!(!move_query_ok(
            "/holdings/acme/people-organization/people/move?kind=position&id=pos-1&recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/move/batch?kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/move/extra?kind=position&id=pos-1",
            "/holdings/acme/people-organization/people/moves?kind=position&id=pos-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/people/acme/move?kind=position&id=pos-1".to_owned())
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/move?kind=position&id=pos-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&mov, &foreign), None);
        assert_eq!(
            follow(&foreign, &mov),
            Some((Screen::Move, Some(want_link)))
        );
        assert_eq!(follow(&mov, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn move_ok(kind: &str, id: &str) -> bool"));
        assert!(production.contains("fn move_params(raw: &str) -> Option<(String, String)>"));
        assert!(production.contains("fn entry_for_holding_move(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_move(path, slug, &raw)"));
        assert!(production.contains("Entry::Link(Link::Move(kind, id))"));
        assert!(production.contains("fn move_screen(kind: &str) -> Screen"));
        assert!(production.contains("Link::Move(kind, _) => move_screen(kind)"));
        assert_eq!(
            production
                .matches("PeopleMove(port.0, slug, kind, id)")
                .count(),
            1
        );
        assert!(production.contains("Some(Link::Move(kind, id))"));
        assert_eq!(
            production
                .matches("MoveReview(port.0, slug, kind, id, target_kind, target_id)")
                .count(),
            1
        );
        assert_eq!(
            production.matches("record_section_query_ok(raw, &[\"overview\"])").count(),
            35
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let review_at = mount.find("MoveReviewView").expect("review view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < review_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn move_tab_manual_open_requires_position() {
        assert!(move_open_ok("position", "pos-1"));
        assert!(move_open_ok(" position ", " pos-1 "));
        assert!(!move_open_ok("person", "person-1"));
        assert!(!move_open_ok("department", "dept-1"));
        assert!(!move_open_ok("branch", "main-1"));
        assert!(!move_open_ok("Position", "pos-1"));
        assert!(!move_open_ok("position", ""));
        assert!(!move_open_ok("position", "pos 1"));
        assert!(!move_open_ok("position", "pos/1"));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn move_open_ok(kind: &str, id: &str) -> bool"));
        assert!(production.contains("aria_label: \"Move item\""));
        assert!(production.contains("disabled: !move_gate"));
        assert!(production.contains("if move_open_ok(kind, id)"));
        assert_eq!(
            production
                .matches("PeopleMove(port.0, slug, kind, id)")
                .count(),
            1
        );
    }

    #[test]
    fn holding_payroll_month_route_opens_typed_record_and_fails_closed() {
        assert_eq!(Screen::PayrollMonth.key(), "people-payroll-month");
        assert_eq!(Screen::PayrollMonth.label(), "Payroll month");
        assert_ne!(Screen::PayrollMonth.key(), Screen::Run.key());
        let want = Entry::Link(Link::PayrollMonth("2026-01".to_owned(), None));
        let month = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01".to_owned()),
        );
        assert_eq!(month, want);
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/overview".to_owned()),
        );
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026-01".to_owned()),
        );
        let pane_sectioned = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026-01/overview".to_owned()),
        );
        let short = entry_for(
            "acme",
            Some("/people/acme/payroll-month/2026-01".to_owned()),
        );
        assert_eq!(sectioned, want);
        assert_eq!(pane, want);
        assert_eq!(pane_sectioned, want);
        assert_eq!(short, want);
        assert_eq!(follow(&month, &sectioned), None);
        assert_eq!(follow(&month, &pane_sectioned), None);
        assert_eq!(follow(&month, &short), None);
        assert_eq!(
            follow(&Entry::Nav, &month),
            Some((Screen::PayrollMonth, Some(Link::PayrollMonth("2026-01".to_owned(), None))))
        );
        assert_eq!(follow(&month, &month), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&month, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/departments/ops/people-organization/people/payroll/records/payroll_month/2026-01/overview",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/records/payroll_month/2026-01/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/overview?section=overview#top",
            "/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026-01?view=week",
            "/people/acme/payroll-month/2026-01?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%2D01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%2d01/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/%32%30%32%36%2D%30%31/overview",
            "/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026%2D01/overview",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/records/payroll_month/2026%2D01/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%2D01?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert!(payroll_month_query_ok(
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?recordSection=overview"
        ));
        assert_eq!(payroll_month_segment_id("2026-01").as_deref(), Some("2026-01"));
        assert_eq!(payroll_month_segment_id("2026%2D01").as_deref(), Some("2026-01"));
        assert_eq!(payroll_month_segment_id("2026%2F01"), None);
        assert_eq!(payroll_month_segment_id("2026%5C01"), None);
        assert_eq!(payroll_month_segment_id("2026%252D01"), None);
        assert_eq!(payroll_month_segment_id("%2E%2E"), None);
        assert_eq!(payroll_month_segment_id("2026%zz"), None);
        assert_eq!(payroll_month_segment_id("%202026-01"), None);
        assert_eq!(payroll_month_segment_id("2026-01%20"), None);
        assert_eq!(payroll_month_segment_id("2026%2D13"), None);
        for rejected in [
            "/holdings/other/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/other/@record/people-organization/people/payroll/records/payroll_month/2026-01/overview",
            "/holdings/other/branches/main/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/ACME/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-13",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-00",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-1",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/26-01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/person-1",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/ 2026-01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026 01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/history",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/Overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/%6fverview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%2F01/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%5C01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%252D01/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/%2E%2E/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%zz",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/%202026-01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01%20/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%2D13/overview",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%2D01/history",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026%2D01/%6fverview",
            "/holdings/other/people-organization/people/payroll/records/payroll_month/2026%2D01/overview",
            "/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026-01/documents",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/overview/extra",
            "/holdings/acme/branches//people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/branches/../people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/foo/main/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?recordSection=overview&section=overview",
            "/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026-01?recordSection=history",
            "/people/acme/payroll-month/2026-13",
            "/people/acme/payroll-month/2026-01?recordSection=history",
            "/people/acme/payroll-month/2026-01?recordSection=overview&section=overview",
            "/people/acme/payroll-month/2026-01?recordSection=%zz",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert!(!payroll_month_query_ok(
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?recordSection=history"
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/payroll/records/payroll_month/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/people/payroll/records/other/2026-01",
            "/holdings/acme/people-organization/people/payroll/records/payroll-month/2026-01",
            "/holdings/acme/people-organization/people/payroll/records/payroll_months/2026-01",
            "/holdings/acme/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/people/users-access",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/people/acme/payroll-month/2026-01",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/records/payroll_month/2026-01".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&month, &foreign), None);
        assert_eq!(
            follow(&foreign, &month),
            Some((Screen::PayrollMonth, Some(Link::PayrollMonth("2026-01".to_owned(), None))))
        );
        assert_eq!(follow(&month, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn payroll_month_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_payroll_month(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payroll_month(path, slug, &raw)"));
        assert_eq!(
            production.matches("payroll_month_segment_id(id)").count(),
            2
        );
        assert!(production.contains("\"payroll_month\""));
        assert_eq!(
            production.matches("PayrollMonthRecord(seeded.read().clone(), slug, id)").count(),
            1
        );
        assert!(production.contains("people-payroll-month"));
        assert!(production.contains("\"Payroll month\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let month_at = mount.find("PayrollMonthView").expect("payroll month view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < month_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_month_currency_link_preselects_currency_and_fails_closed() {
        let want_none = Entry::Link(Link::PayrollMonth("2026-01".to_owned(), None));
        let want_usd = Entry::Link(Link::PayrollMonth(
            "2026-01".to_owned(),
            Some("USD".to_owned()),
        ));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=USD",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01/overview?currency=USD",
            "/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026-01/overview?currency=USD&recordSection=overview",
            "/holdings/acme/@record/people-organization/people/payroll/records/payroll_month/2026-01?%63urrency=%55SD",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=USD#top",
            "/people/acme/payroll-month/2026-01?currency=USD",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_usd, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01".to_owned())
            ),
            want_none
        );
        for rejected in [
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=usd",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=US",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=USDD",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=USD&currency=THB",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?%63urrency=USD&currency=THB",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=%zz",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=U%20D",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01?currency=USD&recordSection=history",
            "/holdings/other/people-organization/people/payroll/records/payroll_month/2026-01?currency=USD",
            "/people/acme/payroll-month/2026-01?currency=usd",
            "/people/acme/payroll-month/2026-01?currency=USD&currency=THB",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert_eq!(
            follow(&want_none, &want_usd),
            Some((
                Screen::PayrollMonth,
                Some(Link::PayrollMonth(
                    "2026-01".to_owned(),
                    Some("USD".to_owned())
                ))
            ))
        );
        assert_eq!(follow(&want_usd, &want_usd), None);
        assert!(payroll_currency_ok("USD"));
        assert!(!payroll_currency_ok("US"));
        assert!(!payroll_currency_ok("USDD"));
        assert!(!payroll_currency_ok("usd"));
        assert!(!payroll_currency_ok("U1D"));
        assert_eq!(payroll_month_currency("/x"), Some(None));
        assert_eq!(
            payroll_month_currency("/x?currency=THB"),
            Some(Some("THB".to_owned()))
        );
        assert_eq!(payroll_month_currency("/x?currency=thb"), None);
        assert_eq!(payroll_month_currency("/x?view=week"), Some(None));
        let row = |currency: &str| PayrollMonthRow {
            pay_month: "2026-01".to_owned(),
            currency: currency.to_owned(),
            run_count: 1,
            headcount: 2,
            gross_minor: 300,
            deductions_minor: 40,
            employer_cost_minor: 50,
            net_minor: 260,
        };
        let rows = vec![row("THB"), row("USD")];
        let picked = payroll_month_rows_for_currency(rows.clone(), &Some("USD".to_owned()));
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].currency, "USD");
        assert!(payroll_month_rows_for_currency(rows.clone(), &Some("EUR".to_owned())).is_empty());
        assert_eq!(payroll_month_rows_for_currency(rows.clone(), &None), rows);
        assert!(payroll_month_rows_for_currency(Vec::new(), &Some("USD".to_owned())).is_empty());
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn payroll_month_currency(raw: &str) -> Option<Option<String>>"));
        assert!(production.contains("PayrollMonth(String, Option<String>)"));
        assert!(production.contains("struct PayrollMonthCurrencyPort"));
        assert!(production.contains("self.inner.scope_stamp()"));
        assert!(production.contains("payroll_month_rows_for_currency(rows, &currency)"));
        assert!(production.contains("currency: open_payroll_currency.clone()"));
        assert!(production.contains("Some(payroll_currency)"));
        assert_eq!(production.matches("clear.set(None)").count(), 2);
    }

    #[test]
    fn holding_clearance_route_opens_typed_record_and_fails_closed() {
        assert_eq!(Screen::Clearance.key(), "people-clearance");
        assert_eq!(Screen::Clearance.label(), "Clearance");
        assert_ne!(Screen::Clearance.key(), Screen::Clearances.key());
        assert_ne!(Screen::Clearance.label(), Screen::Clearances.label());
        let want = Entry::Link(Link::Clearance("clearance-1".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/clearance/clearance-1".to_owned()),
        );
        assert_eq!(detail, want);
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/clearance/clearance-1/overview".to_owned()),
        );
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/clearance/clearance-1".to_owned()),
        );
        let pane_sectioned = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/clearance/clearance-1/overview".to_owned()),
        );
        let short = entry_for(
            "acme",
            Some("/people/acme/clearance/clearance-1".to_owned()),
        );
        assert_eq!(sectioned, want);
        assert_eq!(pane, want);
        assert_eq!(pane_sectioned, want);
        assert_eq!(short, want);
        assert_eq!(follow(&detail, &sectioned), None);
        assert_eq!(follow(&detail, &pane_sectioned), None);
        assert_eq!(follow(&detail, &short), None);
        assert_eq!(
            follow(&Entry::Nav, &detail),
            Some((Screen::Clearance, Some(Link::Clearance("clearance-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &detail), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/clearance/clearance-1",
            "/holdings/acme/departments/ops/people-organization/people/clearance/clearance-1/overview",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/clearance/clearance-1",
            "/holdings/acme/branches/main/@record/people-organization/people/clearance/clearance-1",
            "/holdings/acme/departments/ops/@record/people-organization/people/clearance/clearance-1/overview",
            "/holdings/acme/people-organization/people/clearance/clearance-1?recordSection=overview",
            "/holdings/acme/people-organization/people/clearance/clearance-1?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/clearance/clearance-1/overview?section=overview#top",
            "/holdings/acme/@record/people-organization/people/clearance/clearance-1?view=week",
            "/people/acme/clearance/clearance-1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert!(clearance_query_ok(
            "/holdings/acme/people-organization/people/clearance/clearance-1?recordSection=overview"
        ));
        let index = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/clearance".to_owned()),
        );
        assert_eq!(index, Entry::List(Screen::Clearances));
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/clearance",
            "/holdings/acme/departments/ops/people-organization/people/clearance",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/clearance",
            "/holdings/acme/@record/people-organization/people/clearance",
            "/holdings/acme/branches/main/@record/people-organization/people/clearance",
            "/holdings/acme/people-organization/people/clearance?recordSection=overview",
            "/holdings/acme/people-organization/people/clearance?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/clearance?section=overview#top",
            "/holdings/acme/@record/people-organization/people/clearance?view=week",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Clearances),
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &index),
            Some((Screen::Clearances, None))
        );
        assert_eq!(follow(&index, &index), None);
        assert_eq!(
            follow(&detail, &index),
            Some((Screen::Clearances, None))
        );
        assert_eq!(
            follow(&index, &detail),
            Some((Screen::Clearance, Some(Link::Clearance("clearance-1".to_owned()))))
        );
        for rejected in [
            "/holdings/other/people-organization/people/clearance/clearance-1",
            "/holdings/other/@record/people-organization/people/clearance/clearance-1/overview",
            "/holdings/other/branches/main/people-organization/people/clearance/clearance-1",
            "/holdings/ACME/people-organization/people/clearance/clearance-1",
            "/holdings/acme/people-organization/people/clearance/",
            "/holdings/acme/people-organization/people/clearance/clearance-1/",
            "/holdings/acme/people-organization/people/clearance/ clearance-1",
            "/holdings/acme/people-organization/people/clearance/clearance 1",
            "/holdings/acme/people-organization/people/clearance/clearance-1/history",
            "/holdings/acme/people-organization/people/clearance/clearance-1/Overview",
            "/holdings/acme/people-organization/people/clearance/clearance-1/%6fverview",
            "/holdings/acme/@record/people-organization/people/clearance/clearance-1/documents",
            "/holdings/acme/people-organization/people/clearance/clearance-1/overview/extra",
            "/holdings/acme/branches//people-organization/people/clearance/clearance-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/clearance/clearance-1",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/clearance/clearance-1",
            "/holdings/acme/branches/main/branches/other/people-organization/people/clearance/clearance-1",
            "/holdings/acme/branches/../people-organization/people/clearance/clearance-1",
            "/holdings/acme/foo/main/people-organization/people/clearance/clearance-1",
            "/holdings/acme/people-organization/people/clearance/clearance-1?recordSection=history",
            "/holdings/acme/people-organization/people/clearance/clearance-1?%72ecordSection=history",
            "/holdings/acme/people-organization/people/clearance/clearance-1?section=%68istory",
            "/holdings/acme/people-organization/people/clearance/clearance-1?recordSection=%zz",
            "/holdings/acme/people-organization/people/clearance/clearance-1?recordSection=overview&section=overview",
            "/holdings/acme/@record/people-organization/people/clearance/clearance-1?recordSection=history",
            "/people/acme/clearance/clearance-1/overview",
            "/people/acme/clearance/clearance-1?recordSection=history",
            "/people/acme/clearance/clearance-1?recordSection=overview&section=overview",
            "/people/acme/clearance/clearance-1?recordSection=%zz",
            "/holdings/other/people-organization/people/clearance",
            "/holdings/ACME/people-organization/people/clearance",
            "/holdings/other/@record/people-organization/people/clearance",
            "/holdings/acme/people-organization/people/clearance?recordSection=history",
            "/holdings/acme/people-organization/people/clearance?%72ecordSection=history",
            "/holdings/acme/people-organization/people/clearance?section=%68istory",
            "/holdings/acme/people-organization/people/clearance?recordSection=%zz",
            "/holdings/acme/people-organization/people/clearance?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/clearance",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/clearance",
            "/holdings/acme/foo/main/people-organization/people/clearance",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/clearance",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert!(!clearance_query_ok(
            "/holdings/acme/people-organization/people/clearance/clearance-1?recordSection=history"
        ));
        assert!(!clearance_query_ok(
            "/holdings/acme/people-organization/people/clearance?recordSection=history"
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/clearance/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/people/users-access",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1",
            "/holdings/acme/people-organization/people/clearance",
            "/people/acme/clearance",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/clearance/clearance-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
        assert_eq!(
            follow(&foreign, &detail),
            Some((Screen::Clearance, Some(Link::Clearance("clearance-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn clearance_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_clearance(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_clearance(path, slug, &raw)"));
        assert!(production.contains("Some(&\"clearance\")"));
        assert_eq!(
            production.matches("ClearanceRecord(port.0, slug, id)").count(),
            1
        );
        assert!(production.contains("people-clearance"));
        assert!(production.contains("\"Clearance\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let clearance_at = mount.find("ClearanceView").expect("clearance view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < clearance_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_hire_handoff_route_opens_typed_record_and_fails_closed() {
        assert_eq!(Screen::HireHandoff.key(), "people-hire-handoff");
        assert_eq!(Screen::HireHandoff.label(), "Hire handoff");
        assert_ne!(Screen::HireHandoff.key(), Screen::HireHandoffs.key());
        assert_ne!(Screen::HireHandoff.label(), Screen::HireHandoffs.label());
        let want = Entry::Link(Link::HireHandoff("handoff-1".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/hire-handoffs/handoff-1".to_owned()),
        );
        assert_eq!(detail, want);
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/hire-handoffs/handoff-1/overview".to_owned()),
        );
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/hire-handoffs/handoff-1".to_owned()),
        );
        let pane_sectioned = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/hire-handoffs/handoff-1/overview".to_owned()),
        );
        let short = entry_for(
            "acme",
            Some("/people/acme/hire-handoff/handoff-1".to_owned()),
        );
        assert_eq!(sectioned, want);
        assert_eq!(pane, want);
        assert_eq!(pane_sectioned, want);
        assert_eq!(short, want);
        assert_eq!(follow(&detail, &sectioned), None);
        assert_eq!(follow(&detail, &pane_sectioned), None);
        assert_eq!(follow(&detail, &short), None);
        assert_eq!(
            follow(&Entry::Nav, &detail),
            Some((Screen::HireHandoff, Some(Link::HireHandoff("handoff-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &detail), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/departments/ops/people-organization/people/hire-handoffs/handoff-1/overview",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/branches/main/@record/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/departments/ops/@record/people-organization/people/hire-handoffs/handoff-1/overview",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?recordSection=overview",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1/overview?section=overview#top",
            "/holdings/acme/@record/people-organization/people/hire-handoffs/handoff-1?view=week",
            "/people/acme/hire-handoff/handoff-1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert!(hire_handoff_query_ok(
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?recordSection=overview"
        ));
        let index = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/hire-handoffs".to_owned()),
        );
        assert_eq!(index, Entry::List(Screen::HireHandoffs));
        for raw in [
            "/holdings/acme/branches/main/people-organization/people/hire-handoffs",
            "/holdings/acme/departments/ops/people-organization/people/hire-handoffs",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/hire-handoffs",
            "/holdings/acme/@record/people-organization/people/hire-handoffs",
            "/holdings/acme/branches/main/@record/people-organization/people/hire-handoffs",
            "/holdings/acme/people-organization/people/hire-handoffs?recordSection=overview",
            "/holdings/acme/people-organization/people/hire-handoffs?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/hire-handoffs?section=overview#top",
            "/holdings/acme/@record/people-organization/people/hire-handoffs?view=week",
            "/people/acme/hire-handoff",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::HireHandoffs),
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &index),
            Some((Screen::HireHandoffs, None))
        );
        assert_eq!(follow(&index, &index), None);
        assert_eq!(
            follow(&detail, &index),
            Some((Screen::HireHandoffs, None))
        );
        assert_eq!(
            follow(&index, &detail),
            Some((Screen::HireHandoff, Some(Link::HireHandoff("handoff-1".to_owned()))))
        );
        for rejected in [
            "/holdings/other/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/other/@record/people-organization/people/hire-handoffs/handoff-1/overview",
            "/holdings/other/branches/main/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/ACME/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/people-organization/people/hire-handoffs/",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1/",
            "/holdings/acme/people-organization/people/hire-handoffs/ handoff-1",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff 1",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1/history",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1/Overview",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1/%6fverview",
            "/holdings/acme/@record/people-organization/people/hire-handoffs/handoff-1/documents",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1/overview/extra",
            "/holdings/acme/branches//people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/branches/main/branches/other/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/branches/../people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/foo/main/people-organization/people/hire-handoffs/handoff-1",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?recordSection=history",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?%72ecordSection=history",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?section=%68istory",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?recordSection=%zz",
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?recordSection=overview&section=overview",
            "/holdings/acme/@record/people-organization/people/hire-handoffs/handoff-1?recordSection=history",
            "/people/acme/hire-handoff/handoff-1/overview",
            "/people/acme/hire-handoff/handoff-1?recordSection=history",
            "/people/acme/hire-handoff/handoff-1?recordSection=overview&section=overview",
            "/people/acme/hire-handoff/handoff-1?recordSection=%zz",
            "/holdings/other/people-organization/people/hire-handoffs",
            "/holdings/ACME/people-organization/people/hire-handoffs",
            "/holdings/other/@record/people-organization/people/hire-handoffs",
            "/holdings/acme/people-organization/people/hire-handoffs?recordSection=history",
            "/holdings/acme/people-organization/people/hire-handoffs?%72ecordSection=history",
            "/holdings/acme/people-organization/people/hire-handoffs?section=%68istory",
            "/holdings/acme/people-organization/people/hire-handoffs?recordSection=%zz",
            "/holdings/acme/people-organization/people/hire-handoffs?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/hire-handoffs",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hire-handoffs",
            "/holdings/acme/foo/main/people-organization/people/hire-handoffs",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/hire-handoffs",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert!(!hire_handoff_query_ok(
            "/holdings/acme/people-organization/people/hire-handoffs/handoff-1?recordSection=history"
        ));
        assert!(!hire_handoff_query_ok(
            "/holdings/acme/people-organization/people/hire-handoffs?recordSection=history"
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/hire-handoffs/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/people/users-access",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1",
            "/holdings/acme/people-organization/people/hire-handoffs",
            "/people/acme/hire-handoff",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/hire-handoffs/handoff-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
        assert_eq!(
            follow(&foreign, &detail),
            Some((Screen::HireHandoff, Some(Link::HireHandoff("handoff-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn hire_handoff_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_hire_handoff(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_hire_handoff(path, slug, &raw)"));
        assert!(production.contains("Some(&\"hire-handoffs\")"));
        assert_eq!(
            production.matches("HireHandoffRecord(port.0, slug, id)").count(),
            1
        );
        assert_eq!(
            production.matches("HireHandoffList(port.0, slug)").count(),
            1
        );
        assert!(production.contains("people-hire-handoff"));
        assert!(production.contains("\"Hire handoff\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let hire_at = mount.find("HireHandoffView").expect("hire handoff view");
        let handoffs_at = mount.find("Screen::HireHandoffs =>").expect("hire handoffs arm");
        let handoff_at = mount.find("Screen::HireHandoff =>").expect("hire handoff arm");
        let hire_list_at = mount.find("HireHandoffsView").expect("hire handoffs view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < hire_at);
        assert!(handoffs_at < hire_list_at && hire_list_at < handoff_at);
        assert!(handoff_at < hire_at);
        assert_eq!(mount.matches("HireHandoffsView").count(), 1);
        assert_eq!(mount.matches("HireHandoffView").count(), 1);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_lifecycle_settings_route_opens_lifecycle_manage_and_fails_closed_elsewhere() {
        assert_eq!(Screen::LifecycleManage.key(), "people-lifecycle-manage");
        assert_eq!(Screen::LifecycleManage.label(), "Lifecycle manage");
        assert_ne!(Screen::LifecycleManage.key(), Screen::LifecycleOpen.key());
        assert_ne!(Screen::LifecycleManage.label(), Screen::LifecycleOpen.label());
        let lifecycle = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/hr-settings/lifecycle".to_owned()),
        );
        assert_eq!(lifecycle, Entry::List(Screen::LifecycleManage));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/hr-settings/lifecycle".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::LifecycleManage));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/hr-settings/lifecycle".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::LifecycleManage));
        assert_eq!(follow(&lifecycle, &pane), None);
        assert_eq!(follow(&lifecycle, &branched), None);
        assert_eq!(follow(&branched, &lifecycle), None);
        assert_eq!(
            follow(&Entry::Nav, &lifecycle),
            Some((Screen::LifecycleManage, None))
        );
        assert_eq!(follow(&lifecycle, &lifecycle), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&lifecycle, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?recordSection=overview",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/hr-settings/lifecycle?section=overview#top",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?editor=handoff",
            "/holdings/acme/branches/main/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/departments/ops/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/branches/main/@record/people-organization/people/hr-settings/lifecycle",
        ] {
            assert!(lifecycle_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::LifecycleManage),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/hr-settings/lifecycle",
            "/holdings/other/@record/people-organization/people/hr-settings/lifecycle",
            "/holdings/ACME/people-organization/people/hr-settings/lifecycle",
            "/holdings/other/branches/main/people-organization/people/hr-settings/lifecycle",
            "/people/acme/hr-settings/lifecycle",
            "/people/other/hr-settings/lifecycle",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle/",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle/extra",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?recordSection=history",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?%72ecordSection=history",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?section=%68istory",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?recordSection=%zz",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?section=",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/branches/main/branches/other/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/foo/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/branches/../people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/branches/main/people-organization/people/hr-settings/lifecycle?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!lifecycle_query_ok(
            "/holdings/acme/people-organization/people/hr-settings/lifecycle?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/lifecyclex",
            "/holdings/acme/people-organization/people/hr-setting/lifecycle",
            "/holdings/acme/people-organization/talent/app-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/hr-settings/lifecycle".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&lifecycle, &foreign), None);
        assert_eq!(
            follow(&foreign, &lifecycle),
            Some((Screen::LifecycleManage, None))
        );
        assert_eq!(follow(&lifecycle, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn lifecycle_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_lifecycle(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_lifecycle(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"hr-settings\""));
        assert!(production.contains("\"lifecycle\""));
        assert_eq!(
            production.matches("Entry::List(Screen::LifecycleManage)").count(),
            1
        );
        assert_eq!(
            production.matches("LifecycleManage(port.0, slug)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let lifecycle_at = mount.find("LifecycleManageView").expect("lifecycle view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < lifecycle_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_hr_settings_route_opens_hr_settings_and_fails_closed_elsewhere() {
        assert_eq!(Screen::HrSettings.key(), "people-hr-settings");
        assert_eq!(Screen::HrSettings.label(), "HR settings");
        assert_ne!(Screen::HrSettings.key(), Screen::LifecycleManage.key());
        assert_ne!(Screen::HrSettings.label(), Screen::LifecycleManage.label());
        assert_ne!(Screen::HrSettings.key(), Screen::Home.key());
        let settings = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/hr-settings".to_owned()),
        );
        assert_eq!(settings, Entry::List(Screen::HrSettings));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/hr-settings".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::HrSettings));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/hr-settings".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::HrSettings));
        assert_eq!(follow(&settings, &pane), None);
        assert_eq!(follow(&settings, &branched), None);
        assert_eq!(follow(&branched, &settings), None);
        assert_eq!(
            follow(&Entry::Nav, &settings),
            Some((Screen::HrSettings, None))
        );
        assert_eq!(follow(&settings, &settings), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&settings, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings?recordSection=overview",
            "/holdings/acme/people-organization/people/hr-settings?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/hr-settings?section=overview#top",
            "/holdings/acme/people-organization/people/hr-settings?editor=handoff",
            "/holdings/acme/branches/main/people-organization/people/hr-settings",
            "/holdings/acme/departments/ops/people-organization/people/hr-settings",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/hr-settings",
            "/holdings/acme/branches/main/@record/people-organization/people/hr-settings",
        ] {
            assert!(hr_settings_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::HrSettings),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/hr-settings",
            "/holdings/other/@record/people-organization/people/hr-settings",
            "/holdings/ACME/people-organization/people/hr-settings",
            "/holdings/other/branches/main/people-organization/people/hr-settings",
            "/people/acme/hr-settings",
            "/people/other/hr-settings",
            "/holdings/acme/people-organization/people/hr-settings/",
            "/holdings/acme/people-organization/people/hr-settings?recordSection=history",
            "/holdings/acme/people-organization/people/hr-settings?%72ecordSection=history",
            "/holdings/acme/people-organization/people/hr-settings?section=%68istory",
            "/holdings/acme/people-organization/people/hr-settings?recordSection=%zz",
            "/holdings/acme/people-organization/people/hr-settings?section=",
            "/holdings/acme/people-organization/people/hr-settings?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/hr-settings",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hr-settings",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/hr-settings",
            "/holdings/acme/branches/main/branches/other/people-organization/people/hr-settings",
            "/holdings/acme/foo/people-organization/people/hr-settings",
            "/holdings/acme/branches/../people-organization/people/hr-settings",
            "/holdings/acme/branches/main/people-organization/people/hr-settings?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!hr_settings_query_ok(
            "/holdings/acme/people-organization/people/hr-settings?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/lifecyclex",
            "/holdings/acme/people-organization/people/hr-setting/lifecycle",
            "/holdings/acme/people-organization/talent/app-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/hr-settings/lifecycle".to_owned())
            ),
            Entry::List(Screen::LifecycleManage)
        );
        let want_leave = Entry::Link(Link::HrSettings("leave".to_owned()));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/leave",
            "/holdings/acme/@record/people-organization/people/hr-settings/leave",
            "/holdings/acme/branches/main/people-organization/people/hr-settings/leave",
            "/holdings/acme/people-organization/people/hr-settings/leave?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_leave, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &want_leave),
            Some((Screen::HrSettings, Some(Link::HrSettings("leave".to_owned()))))
        );
        assert_eq!(
            follow(&settings, &want_leave),
            Some((Screen::HrSettings, Some(Link::HrSettings("leave".to_owned()))))
        );
        assert_eq!(
            follow(&want_leave, &settings),
            Some((Screen::HrSettings, None))
        );
        assert_eq!(follow(&want_leave, &want_leave), None);
        let want_pay_groups = Entry::Link(Link::HrSettings("pay-groups".to_owned()));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/pay-groups",
            "/holdings/acme/@record/people-organization/people/hr-settings/pay-groups",
            "/holdings/acme/branches/main/people-organization/people/hr-settings/pay-groups",
            "/holdings/acme/departments/ops/people-organization/people/hr-settings/pay-groups",
            "/holdings/acme/people-organization/people/hr-settings/pay-groups?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_pay_groups, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &want_pay_groups),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("pay-groups".to_owned()))
            ))
        );
        assert_eq!(
            follow(&settings, &want_pay_groups),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("pay-groups".to_owned()))
            ))
        );
        assert_eq!(follow(&want_pay_groups, &settings), Some((Screen::HrSettings, None)));
        assert_eq!(follow(&want_pay_groups, &want_pay_groups), None);
        let want_levels = Entry::Link(Link::HrSettings("levels".to_owned()));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/levels",
            "/holdings/acme/@record/people-organization/people/hr-settings/levels",
            "/holdings/acme/branches/main/people-organization/people/hr-settings/levels",
            "/holdings/acme/departments/ops/people-organization/people/hr-settings/levels",
            "/holdings/acme/people-organization/people/hr-settings/levels?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_levels, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &want_levels),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("levels".to_owned()))
            ))
        );
        assert_eq!(
            follow(&settings, &want_levels),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("levels".to_owned()))
            ))
        );
        assert_eq!(follow(&want_levels, &settings), Some((Screen::HrSettings, None)));
        assert_eq!(follow(&want_levels, &want_levels), None);
        let want_templates = Entry::Link(Link::HrSettings("templates".to_owned()));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/templates",
            "/holdings/acme/@record/people-organization/people/hr-settings/templates",
            "/holdings/acme/branches/main/people-organization/people/hr-settings/templates",
            "/holdings/acme/departments/ops/people-organization/people/hr-settings/templates",
            "/holdings/acme/people-organization/people/hr-settings/templates?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_templates, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &want_templates),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("templates".to_owned()))
            ))
        );
        assert_eq!(
            follow(&settings, &want_templates),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("templates".to_owned()))
            ))
        );
        assert_eq!(follow(&want_templates, &settings), Some((Screen::HrSettings, None)));
        assert_eq!(follow(&want_templates, &want_templates), None);
        let want_calendars = Entry::Link(Link::HrSettings("calendars".to_owned()));
        for raw in [
            "/holdings/acme/people-organization/people/hr-settings/calendars",
            "/holdings/acme/@record/people-organization/people/hr-settings/calendars",
            "/holdings/acme/branches/main/people-organization/people/hr-settings/calendars",
            "/holdings/acme/departments/ops/people-organization/people/hr-settings/calendars",
            "/holdings/acme/people-organization/people/hr-settings/calendars?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_calendars, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &want_calendars),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("calendars".to_owned()))
            ))
        );
        assert_eq!(
            follow(&settings, &want_calendars),
            Some((
                Screen::HrSettings,
                Some(Link::HrSettings("calendars".to_owned()))
            ))
        );
        assert_eq!(follow(&want_calendars, &settings), Some((Screen::HrSettings, None)));
        assert_eq!(follow(&want_calendars, &want_calendars), None);
        assert_eq!(follow(&want_leave, &want_pay_groups), Some((
            Screen::HrSettings,
            Some(Link::HrSettings("pay-groups".to_owned()))
        )));
        for raw in [
            "/holdings/other/people-organization/people/hr-settings/pay-groups",
            "/holdings/ACME/people-organization/people/hr-settings/pay-groups",
            "/holdings/acme/people-organization/people/hr-settings/pay-groups?recordSection=history",
            "/holdings/acme/people-organization/people/hr-settings/pay-groups?recordSection=%zz",
            "/holdings/acme/branches//people-organization/people/hr-settings/pay-groups",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hr-settings/pay-groups",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/hr-settings/levels",
            "/holdings/ACME/people-organization/people/hr-settings/levels",
            "/holdings/acme/people-organization/people/hr-settings/levels?recordSection=history",
            "/holdings/acme/people-organization/people/hr-settings/levels?recordSection=%zz",
            "/holdings/acme/branches//people-organization/people/hr-settings/levels",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hr-settings/levels",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/hr-settings/templates",
            "/holdings/ACME/people-organization/people/hr-settings/templates",
            "/holdings/acme/people-organization/people/hr-settings/templates?recordSection=history",
            "/holdings/acme/people-organization/people/hr-settings/templates?recordSection=%zz",
            "/holdings/acme/branches//people-organization/people/hr-settings/templates",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hr-settings/templates",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/hr-settings/calendars",
            "/holdings/ACME/people-organization/people/hr-settings/calendars",
            "/holdings/acme/people-organization/people/hr-settings/calendars?recordSection=history",
            "/holdings/acme/people-organization/people/hr-settings/calendars?recordSection=%zz",
            "/holdings/acme/branches//people-organization/people/hr-settings/calendars",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hr-settings/calendars",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/hr-settings/leave",
            "/holdings/ACME/people-organization/people/hr-settings/leave",
            "/holdings/acme/people-organization/people/hr-settings/leave?recordSection=history",
            "/holdings/acme/people-organization/people/hr-settings/leave?recordSection=%zz",
            "/holdings/acme/branches//people-organization/people/hr-settings/leave",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/hr-settings/leave",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/hr-settings".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&settings, &foreign), None);
        assert_eq!(
            follow(&foreign, &settings),
            Some((Screen::HrSettings, None))
        );
        assert_eq!(follow(&settings, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn hr_settings_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_hr_settings(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_hr_settings(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"hr-settings\""));
        assert_eq!(
            production.matches("Entry::List(Screen::HrSettings)").count(),
            1
        );
        assert_eq!(
            production.matches("HrSettingsSection(port.0, slug, section)").count(),
            1
        );
        assert!(production.contains("Some(&\"pay-groups\")"));
        assert!(production.contains("Some(&\"levels\")"));
        assert!(production.contains("Some(&\"templates\")"));
        assert!(production.contains("Some(&\"calendars\")"));
        assert!(production.contains("Link::HrSettings(parts[org + 3].to_owned())"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let settings_at = mount.find("HrSettingsView").expect("hr settings view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < settings_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_runs_route_opens_run_list_and_fails_closed_elsewhere() {
        assert_eq!(Screen::Runs.key(), "people-runs");
        assert_eq!(Screen::Runs.label(), "Payroll runs");
        assert_ne!(Screen::Runs.key(), Screen::Run.key());
        let runs = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/runs".to_owned()),
        );
        assert_eq!(runs, Entry::List(Screen::Runs));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/runs".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::Runs));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/payroll/runs".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::Runs));
        assert_eq!(follow(&runs, &pane), None);
        assert_eq!(follow(&runs, &branched), None);
        assert_eq!(follow(&branched, &runs), None);
        assert_eq!(
            follow(&Entry::Nav, &runs),
            Some((Screen::Runs, None))
        );
        assert_eq!(follow(&runs, &runs), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&runs, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/runs?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/runs?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/payroll/runs?section=overview#top",
            "/holdings/acme/people-organization/people/payroll/runs?view=week",
            "/holdings/acme/people-organization/people/payroll/runs?recordSection=overview#cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/runs#?cursor=run-1",
            "/holdings/acme/branches/main/people-organization/people/payroll/runs",
            "/holdings/acme/departments/ops/people-organization/people/payroll/runs",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/runs",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/runs",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/runs?recordSection=overview",
        ] {
            assert!(payroll_runs_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Runs),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/payroll/runs",
            "/holdings/other/@record/people-organization/people/payroll/runs",
            "/holdings/ACME/people-organization/people/payroll/runs",
            "/holdings/other/branches/main/people-organization/people/payroll/runs",
            "/people/acme/payroll/runs",
            "/holdings/acme/people-organization/people/payroll/runs?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/runs?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/runs?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/runs?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/runs?section=",
            "/holdings/acme/people-organization/people/payroll/runs?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/payroll/runs?cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/runs?cursor=",
            "/holdings/acme/people-organization/people/payroll/runs?cursor",
            "/holdings/acme/people-organization/people/payroll/runs?%63ursor=run-1",
            "/holdings/acme/people-organization/people/payroll/runs?%63%75rsor=run-1",
            "/holdings/acme/people-organization/people/payroll/runs?recordSection=overview&cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/runs?cursor=run-1&cursor=run-2",
            "/holdings/acme/people-organization/people/payroll/runs?view=week&cursor=run-1",
            "/holdings/acme/branches//people-organization/people/payroll/runs",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/runs",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/runs",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/runs",
            "/holdings/acme/foo/main/people-organization/people/payroll/runs",
            "/holdings/acme/branches/../people-organization/people/payroll/runs",
            "/holdings/acme/branches/main/people-organization/people/payroll/runs?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!payroll_runs_query_ok(
            "/holdings/acme/people-organization/people/payroll/runs?recordSection=history"
        ));
        assert!(!payroll_runs_query_ok(
            "/holdings/acme/people-organization/people/payroll/runs?cursor=run-1"
        ));
        assert!(!payroll_runs_query_ok(
            "/holdings/acme/people-organization/people/payroll/runs?%63ursor=run-1"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/payroll",
            "/holdings/acme/people-organization/people/payroll/runx",
            "/holdings/acme/people-organization/people/payroll-records/runs",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/talent/app-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01".to_owned())
            ),
            Entry::Link(Link::PayrollMonth("2026-01".to_owned(), None))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/runs".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&runs, &foreign), None);
        assert_eq!(
            follow(&foreign, &runs),
            Some((Screen::Runs, None))
        );
        assert_eq!(follow(&runs, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn payroll_runs_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_payroll_runs(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payroll_runs(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"runs\""));
        assert_eq!(
            production.matches("Entry::List(Screen::Runs)").count(),
            1
        );
        assert_eq!(
            production.matches("RunList(port.0, slug)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let runs_at = mount.find("RunsView").expect("runs view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < runs_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_history_route_aliases_run_list_and_fails_closed_elsewhere() {
        let history = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/history".to_owned()),
        );
        assert_eq!(history, Entry::List(Screen::Runs));
        let runs = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/runs".to_owned()),
        );
        assert_eq!(history, runs);
        assert_eq!(follow(&runs, &history), None);
        assert_eq!(follow(&history, &runs), None);
        assert_eq!(
            follow(&Entry::Nav, &history),
            Some((Screen::Runs, None))
        );
        assert_eq!(follow(&history, &history), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&history, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/history?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/history?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/payroll/history?section=overview#top",
            "/holdings/acme/people-organization/people/payroll/history?view=week",
            "/holdings/acme/people-organization/people/payroll/history?recordSection=overview#cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/history#?cursor=run-1",
            "/holdings/acme/branches/main/people-organization/people/payroll/history",
            "/holdings/acme/departments/ops/people-organization/people/payroll/history",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/history",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/history",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/history?recordSection=overview",
        ] {
            assert!(payroll_runs_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Runs),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/payroll/history",
            "/holdings/other/@record/people-organization/people/payroll/history",
            "/holdings/ACME/people-organization/people/payroll/history",
            "/holdings/other/branches/main/people-organization/people/payroll/history",
            "/people/acme/payroll/history",
            "/holdings/acme/people-organization/people/payroll/history?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/history?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/history?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/history?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/history?section=",
            "/holdings/acme/people-organization/people/payroll/history?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/payroll/history?cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/history?cursor=",
            "/holdings/acme/people-organization/people/payroll/history?cursor",
            "/holdings/acme/people-organization/people/payroll/history?%63ursor=run-1",
            "/holdings/acme/people-organization/people/payroll/history?%63%75rsor=run-1",
            "/holdings/acme/people-organization/people/payroll/history?recordSection=overview&cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/history?cursor=run-1&cursor=run-2",
            "/holdings/acme/people-organization/people/payroll/history?view=week&cursor=run-1",
            "/holdings/acme/branches//people-organization/people/payroll/history",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/history",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/history",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/history",
            "/holdings/acme/foo/main/people-organization/people/payroll/history",
            "/holdings/acme/branches/../people-organization/people/payroll/history",
            "/holdings/acme/branches/main/people-organization/people/payroll/history?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!payroll_runs_query_ok(
            "/holdings/acme/people-organization/people/payroll/history?recordSection=history"
        ));
        assert!(!payroll_runs_query_ok(
            "/holdings/acme/people-organization/people/payroll/history?cursor=run-1"
        ));
        assert!(!payroll_runs_query_ok(
            "/holdings/acme/people-organization/people/payroll/history?%63ursor=run-1"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/historx",
            "/holdings/acme/people-organization/people/payroll-records/history",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/history".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&history, &foreign), None);
        assert_eq!(
            follow(&foreign, &history),
            Some((Screen::Runs, None))
        );
        assert_eq!(follow(&history, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("\"history\""));
        assert_eq!(
            production.matches("Entry::List(Screen::Runs)").count(),
            1
        );
        assert_eq!(
            production.matches("RunList(port.0, slug)").count(),
            1
        );
    }

    #[test]
    fn holding_payslip_route_opens_typed_record_and_fails_closed() {
        assert_eq!(Screen::Payslip.key(), "people-payslip");
        assert_eq!(Screen::Payslip.label(), "Payslip");
        assert_ne!(Screen::Payslip.key(), Screen::Payslips.key());
        assert_ne!(Screen::Payslip.label(), Screen::Payslips.label());
        let list = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payslips".to_owned()),
        );
        assert_eq!(list, Entry::List(Screen::Payslips));
        let want = Entry::Link(Link::Payslip("payslip-1".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payslips/payslip-1".to_owned()),
        );
        assert_eq!(detail, want);
        assert_eq!(
            follow(&Entry::Nav, &detail),
            Some((Screen::Payslip, Some(Link::Payslip("payslip-1".to_owned()))))
        );
        assert_eq!(
            follow(&list, &detail),
            Some((Screen::Payslip, Some(Link::Payslip("payslip-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &detail), None);
        for raw in [
            "/holdings/acme/people-organization/people/payslips",
            "/holdings/acme/@record/people-organization/people/payslips",
            "/holdings/acme/branches/main/people-organization/people/payslips",
            "/holdings/acme/people-organization/people/payslips/payslip-1",
            "/holdings/acme/people-organization/people/payslips/payslip-1/overview",
            "/holdings/acme/@record/people-organization/people/payslips/payslip-1",
            "/holdings/acme/@record/people-organization/people/payslips/payslip-1/overview",
            "/holdings/acme/branches/main/people-organization/people/payslips/payslip-1",
            "/holdings/acme/departments/ops/people-organization/people/payslips/payslip-1/overview",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payslips/payslip-1",
            "/holdings/acme/branches/main/@record/people-organization/people/payslips/payslip-1",
            "/holdings/acme/departments/ops/@record/people-organization/people/payslips/payslip-1/overview",
            "/holdings/acme/people-organization/people/payslips/payslip-1?recordSection=overview",
            "/holdings/acme/people-organization/people/payslips/payslip-1?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/people/payslips/payslip-1/overview?section=overview#top",
            "/holdings/acme/@record/people-organization/people/payslips/payslip-1?view=week",
            "/people/acme/payslip/payslip-1",
            "/people/acme/payslip/payslip-1?recordSection=overview",
        ] {
            let expected = if raw.contains("/payslips/payslip-1") || raw.contains("/payslip/payslip-1") {
                want.clone()
            } else {
                Entry::List(Screen::Payslips)
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        assert!(payslip_query_ok(
            "/holdings/acme/people-organization/people/payslips/payslip-1?recordSection=overview"
        ));
        for raw in [
            "/holdings/other/people-organization/people/payslips",
            "/holdings/other/people-organization/people/payslips/payslip-1",
            "/holdings/other/@record/people-organization/people/payslips/payslip-1/overview",
            "/holdings/ACME/people-organization/people/payslips/payslip-1",
            "/holdings/acme/people-organization/people/payslips/",
            "/holdings/acme/people-organization/people/payslips/payslip-1/",
            "/holdings/acme/people-organization/people/payslips/ payslip-1",
            "/holdings/acme/people-organization/people/payslips/payslip-1/history",
            "/holdings/acme/people-organization/people/payslips/payslip-1/Overview",
            "/holdings/acme/people-organization/people/payslips/payslip-1/%6fverview",
            "/holdings/acme/people-organization/people/payslips/payslip-1/export",
            "/holdings/acme/people-organization/people/payslips/payslip-1/overview/extra",
            "/holdings/acme/branches//people-organization/people/payslips/payslip-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payslips/payslip-1",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payslips/payslip-1",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payslips/payslip-1",
            "/holdings/acme/branches/../people-organization/people/payslips/payslip-1",
            "/holdings/acme/people-organization/people/payslips/payslip-1?recordSection=history",
            "/holdings/acme/people-organization/people/payslips/payslip-1?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payslips/payslip-1?section=%68istory",
            "/holdings/acme/people-organization/people/payslips/payslip-1?recordSection=%zz",
            "/holdings/acme/people-organization/people/payslips/payslip-1?section=",
            "/holdings/acme/people-organization/people/payslips/payslip-1?recordSection=overview&section=overview",
            "/holdings/acme/@record/people-organization/people/payslips/payslip-1?recordSection=history",
            "/people/acme/payslip/payslip-1/overview",
            "/people/acme/payslip/payslip-1?recordSection=history",
            "/people/acme/payslip/payslip-1?recordSection=%zz",
            "/people/other/payslip/payslip-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!payslip_query_ok(
            "/holdings/acme/people-organization/people/payslips/payslip-1?recordSection=history"
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/payslips/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/people/payslip/payslip-1",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payslips/payslip-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
        assert_eq!(
            follow(&foreign, &detail),
            Some((Screen::Payslip, Some(Link::Payslip("payslip-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn payslip_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_payslip(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payslip(path, slug, &raw)"));
        assert!(production.contains("\"payslips\""));
        assert_eq!(
            production.matches("Entry::List(Screen::Payslips)").count(),
            1
        );
        assert_eq!(
            production.matches("PayslipRecord(port.0, slug, id)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let payslip_at = mount.find("PayslipView").expect("payslip view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < payslip_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_run_detail_route_opens_typed_record_and_fails_closed() {
        assert_eq!(Screen::Run.key(), "people-run");
        assert_eq!(Screen::Run.label(), "Payroll run");
        assert_ne!(Screen::Run.key(), Screen::Runs.key());
        let want = Entry::Link(Link::Run("run-1".to_owned(), "overview"));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/runs/run-1".to_owned()),
        );
        assert_eq!(detail, want);
        assert_eq!(
            follow(&Entry::Nav, &detail),
            Some((Screen::Run, Some(Link::Run("run-1".to_owned(), "overview"))))
        );
        assert_eq!(follow(&detail, &detail), None);
        for raw in [
            "/holdings/acme/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/overview",
            "/holdings/acme/@record/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/@record/people-organization/people/payroll/runs/run-1/overview",
            "/holdings/acme/branches/main/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/departments/ops/people-organization/people/payroll/runs/run-1/overview",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/runs/run-1/overview",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?view=week",
            "/holdings/acme/@record/people-organization/people/payroll/runs/run-1/overview?section=overview#top",
            "/people/acme/run/run-1",
            "/people/acme/run/run-1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert!(run_query_ok("/people/acme/run/run-1?recordSection=overview"));
        for raw in [
            "/holdings/other/people-organization/people/payroll/runs/run-1",
            "/holdings/other/people-organization/people/payroll/history/run-1",
            "/holdings/acme/people-organization/people/payroll/history/run-1",
            "/holdings/acme/people-organization/people/payroll/history/run-1/overview",
            "/holdings/acme/@record/people-organization/people/payroll/history/run-1",
            "/holdings/acme/branches/main/people-organization/people/payroll/history/run-1",
            "/holdings/ACME/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/people-organization/people/payroll/runs/",
            "/holdings/acme/people-organization/people/payroll/history/",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/",
            "/holdings/acme/people-organization/people/payroll/runs/ run-1",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/history",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/Overview",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/%6fverview",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/payslips",
            "/holdings/acme/people-organization/people/payroll/runs/run-1/overview/extra",
            "/holdings/acme/branches//people-organization/people/payroll/runs/run-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/runs/run-1",
            "/holdings/acme/branches/../people-organization/people/payroll/runs/run-1",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/runs/run-1?recordSection=overview&cursor=run-1",
            "/holdings/acme/@record/people-organization/people/payroll/runs/run-1?recordSection=history",
            "/holdings/acme/branches/main/people-organization/people/payroll/runs/run-1?recordSection=history",
            "/people/acme/run/run-1/overview",
            "/people/acme/run/run-1?recordSection=history",
            "/people/acme/run/run-1?recordSection=%zz",
            "/people/other/run/run-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!run_query_ok("/people/acme/run/run-1?recordSection=history"));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/payroll/runs/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/runs/run-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
        assert_eq!(
            follow(&foreign, &detail),
            Some((Screen::Run, Some(Link::Run("run-1".to_owned(), "overview"))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn run_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_payroll_runs(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payroll_runs(path, slug, &raw)"));
        assert_eq!(
            production.matches("Entry::List(Screen::Runs)").count(),
            1
        );
        assert_eq!(
            production.matches("RunRecordSection(port.0, slug, id, section.to_owned())").count(),
            1
        );
        assert!(!production.contains("RunRecord(port.0, slug, id)"));
        assert!(production.contains("section: open_run_section"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let run_at = mount.find("RunView").expect("run view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < run_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_dashboard_route_opens_dashboard_and_fails_closed_elsewhere() {
        assert_eq!(Screen::PayrollDashboard.key(), "people-payroll-dashboard");
        assert_eq!(Screen::PayrollDashboard.label(), "Payroll dashboard");
        assert_ne!(Screen::PayrollDashboard.key(), Screen::Runs.key());
        assert_ne!(Screen::PayrollDashboard.label(), Screen::Runs.label());
        let dashboard = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/dashboard".to_owned()),
        );
        assert_eq!(dashboard, Entry::List(Screen::PayrollDashboard));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/dashboard".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::PayrollDashboard));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/payroll/dashboard".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::PayrollDashboard));
        assert_eq!(follow(&dashboard, &pane), None);
        assert_eq!(follow(&dashboard, &branched), None);
        assert_eq!(follow(&branched, &dashboard), None);
        assert_eq!(
            follow(&Entry::Nav, &dashboard),
            Some((Screen::PayrollDashboard, None))
        );
        assert_eq!(follow(&dashboard, &dashboard), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&dashboard, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/dashboard?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/dashboard?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/payroll/dashboard?section=overview#top",
            "/holdings/acme/people-organization/people/payroll/dashboard?view=week",
            "/holdings/acme/people-organization/people/payroll/dashboard?recordSection=overview#cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/dashboard#?cursor=run-1",
            "/holdings/acme/branches/main/people-organization/people/payroll/dashboard",
            "/holdings/acme/departments/ops/people-organization/people/payroll/dashboard",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/dashboard",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/dashboard",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/dashboard?recordSection=overview",
        ] {
            assert!(payroll_dashboard_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::PayrollDashboard),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/payroll/dashboard",
            "/holdings/other/@record/people-organization/people/payroll/dashboard",
            "/holdings/ACME/people-organization/people/payroll/dashboard",
            "/holdings/other/branches/main/people-organization/people/payroll/dashboard",
            "/people/acme/payroll/dashboard",
            "/holdings/acme/people-organization/people/payroll/dashboard?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/dashboard?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/dashboard?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/dashboard?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/dashboard?section=",
            "/holdings/acme/people-organization/people/payroll/dashboard?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/payroll/dashboard?cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/dashboard?cursor=",
            "/holdings/acme/people-organization/people/payroll/dashboard?cursor",
            "/holdings/acme/people-organization/people/payroll/dashboard?%63ursor=run-1",
            "/holdings/acme/people-organization/people/payroll/dashboard?%63%75rsor=run-1",
            "/holdings/acme/people-organization/people/payroll/dashboard?recordSection=overview&cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/dashboard?cursor=run-1&cursor=run-2",
            "/holdings/acme/people-organization/people/payroll/dashboard?view=week&cursor=run-1",
            "/holdings/acme/branches//people-organization/people/payroll/dashboard",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/dashboard",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/dashboard",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/dashboard",
            "/holdings/acme/foo/main/people-organization/people/payroll/dashboard",
            "/holdings/acme/branches/../people-organization/people/payroll/dashboard",
            "/holdings/acme/branches/main/people-organization/people/payroll/dashboard?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!payroll_dashboard_query_ok(
            "/holdings/acme/people-organization/people/payroll/dashboard?recordSection=history"
        ));
        assert!(!payroll_dashboard_query_ok(
            "/holdings/acme/people-organization/people/payroll/dashboard?cursor=run-1"
        ));
        assert!(!payroll_dashboard_query_ok(
            "/holdings/acme/people-organization/people/payroll/dashboard?%63ursor=run-1"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/dashboard/run-1",
            "/holdings/acme/people-organization/people/payroll/dashboard/",
            "/holdings/acme/people-organization/people/payroll",
            "/holdings/acme/people-organization/people/payroll/dashboardx",
            "/holdings/acme/people-organization/people/payroll-records/dashboard",
            "/holdings/acme/people-organization/people/payroll/runs",
            "/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/other/people-organization/people/payroll/dashboard/run-1",
            "/holdings/acme/people-organization/talent/app-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/runs".to_owned())
            ),
            Entry::List(Screen::Runs)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01".to_owned())
            ),
            Entry::Link(Link::PayrollMonth("2026-01".to_owned(), None))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/dashboard".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&dashboard, &foreign), None);
        assert_eq!(
            follow(&foreign, &dashboard),
            Some((Screen::PayrollDashboard, None))
        );
        assert_eq!(follow(&dashboard, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn payroll_dashboard_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_payroll_dashboard(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payroll_dashboard(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"dashboard\""));
        assert_eq!(
            production.matches("Entry::List(Screen::PayrollDashboard)").count(),
            1
        );
        assert_eq!(
            production.matches("PayrollDashboard(port.0, slug)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let dashboard_at = mount.find("PayrollDashboardView").expect("dashboard view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < dashboard_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_recoveries_route_opens_recovery_list_and_record_and_fails_closed_elsewhere()
    {
        assert_eq!(Screen::Recoveries.key(), "people-payroll-recoveries");
        assert_eq!(Screen::Recoveries.label(), "Payroll recoveries");
        assert_eq!(Screen::Recovery.key(), "people-payroll-recovery");
        assert_eq!(Screen::Recovery.label(), "Payroll recovery");
        assert_ne!(Screen::Recoveries.key(), Screen::PayrollDashboard.key());
        assert_ne!(Screen::Recoveries.label(), Screen::PayrollDashboard.label());
        assert_ne!(Screen::Recoveries.key(), Screen::Runs.key());
        assert_ne!(Screen::Recovery.key(), Screen::Recoveries.key());
        assert_ne!(Screen::Recovery.key(), Screen::Runs.key());
        let recoveries = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/recoveries".to_owned()),
        );
        assert_eq!(recoveries, Entry::List(Screen::Recoveries));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/recoveries".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::Recoveries));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/payroll/recoveries".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::Recoveries));
        let record = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/recoveries/recovery-1".to_owned()),
        );
        assert_eq!(record, Entry::Link(Link::Recovery("recovery-1".to_owned())));
        let record_overview = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/people/payroll/recoveries/recovery-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            record_overview,
            Entry::Link(Link::Recovery("recovery-1".to_owned()))
        );
        let branched_record = entry_for(
            "acme",
            Some(
                "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/recoveries/recovery-1?recordSection=overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            branched_record,
            Entry::Link(Link::Recovery("recovery-1".to_owned()))
        );
        assert_eq!(follow(&recoveries, &pane), None);
        assert_eq!(follow(&recoveries, &branched), None);
        assert_eq!(follow(&branched, &recoveries), None);
        assert_eq!(
            follow(&Entry::Nav, &recoveries),
            Some((Screen::Recoveries, None))
        );
        assert_eq!(
            follow(&recoveries, &record),
            Some((Screen::Recovery, Some(Link::Recovery("recovery-1".to_owned()))))
        );
        assert_eq!(follow(&record, &record_overview), None);
        assert_eq!(follow(&record, &recoveries), Some((Screen::Recoveries, None)));
        assert_eq!(follow(&recoveries, &recoveries), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&recoveries, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/recoveries?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/recoveries?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/payroll/recoveries?section=overview#top",
            "/holdings/acme/people-organization/people/payroll/recoveries?view=week",
            "/holdings/acme/people-organization/people/payroll/recoveries?recordSection=overview#cursor=run-1",
            "/holdings/acme/people-organization/people/payroll/recoveries#?cursor=run-1",
            "/holdings/acme/branches/main/people-organization/people/payroll/recoveries",
            "/holdings/acme/departments/ops/people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/recoveries",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/recoveries?recordSection=overview",
        ] {
            assert!(recoveries_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Recoveries),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1/overview?section=overview#top",
        ] {
            assert!(recoveries_query_ok(raw), "{raw}");
        }
        for raw in [
            "/holdings/acme/people-organization/people/payroll/recoveries",
            "/holdings/acme/@record/people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/main/people-organization/people/payroll/recoveries",
            "/holdings/acme/departments/ops/people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/recoveries",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1/overview",
            "/holdings/acme/@record/people-organization/people/payroll/recoveries/recovery-1/overview?recordSection=overview",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/recoveries/recovery-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1/overview?section=overview#top"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Recovery("recovery-1".to_owned()))
        );
        for raw in [
            "/holdings/other/people-organization/people/payroll/recoveries",
            "/holdings/other/@record/people-organization/people/payroll/recoveries",
            "/holdings/ACME/people-organization/people/payroll/recoveries",
            "/holdings/other/branches/main/people-organization/people/payroll/recoveries",
            "/people/acme/payroll/recoveries",
            "/holdings/acme/people-organization/people/payroll/recoveries?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/recoveries?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/recoveries?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/recoveries?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/recoveries?section=",
            "/holdings/acme/people-organization/people/payroll/recoveries?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/recoveries",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/recoveries",
            "/holdings/acme/foo/main/people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/../people-organization/people/payroll/recoveries",
            "/holdings/acme/branches/main/people-organization/people/payroll/recoveries?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/recoveries/",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1/",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1/history",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1/Overview",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1/overview/extra",
            "/holdings/acme/people-organization/people/payroll/recoveries/ recovery-1",
            "/holdings/acme/people-organization/people/payroll/recoveries//overview",
            "/holdings/acme/people-organization/people/payroll/recoveries/recovery-1%zz",
            "/holdings/other/people-organization/people/payroll/recoveries/recovery-1",
            "/holdings/other/people-organization/people/payroll/recoveries/recovery-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!recoveries_query_ok(
            "/holdings/acme/people-organization/people/payroll/recoveries?recordSection=history"
        ));
        assert!(!recoveries_query_ok(
            "/holdings/acme/people-organization/people/payroll/recoveries?section=%68istory"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/payroll",
            "/holdings/acme/people-organization/people/payroll/recover",
            "/holdings/acme/people-organization/people/payroll/recoveriesx",
            "/holdings/acme/people-organization/people/payroll-records/recoveries",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/other/people-organization/people/payroll/recover",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/runs".to_owned())
            ),
            Entry::List(Screen::Runs)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/dashboard".to_owned())
            ),
            Entry::List(Screen::PayrollDashboard)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/recoveries".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&recoveries, &foreign), None);
        assert_eq!(
            follow(&foreign, &recoveries),
            Some((Screen::Recoveries, None))
        );
        assert_eq!(follow(&recoveries, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn recoveries_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_payroll_recoveries(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payroll_recoveries(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"recoveries\""));
        assert_eq!(
            production.matches("Entry::List(Screen::Recoveries)").count(),
            1
        );
        assert_eq!(
            production.matches("RecoveryList(port.0, slug)").count(),
            1
        );
        assert_eq!(
            production.matches("RecoveryRecord(port.0, slug, id)").count(),
            1
        );
        assert!(production.contains("Entry::Link(Link::Recovery(id.to_string()))"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let recoveries_at = mount.find("RecoveriesView").expect("recoveries view");
        let recovery_at = mount.find("RecoveryView").expect("recovery view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < recoveries_at);
        assert!(entry_at < recovery_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_advances_route_opens_list_and_record_and_fails_closed_elsewhere() {
        assert_eq!(Screen::Advances.key(), "people-payroll-advances");
        assert_eq!(Screen::Advances.label(), "Payroll advances");
        assert_eq!(Screen::Advance.key(), "people-payroll-advance");
        assert_eq!(Screen::Advance.label(), "Payroll advance");
        assert_ne!(Screen::Advances.key(), Screen::Runs.key());
        assert_ne!(Screen::Advance.key(), Screen::Runs.key());
        assert_ne!(Screen::Advances.label(), Screen::PayrollDashboard.label());
        let list = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/advances".to_owned()),
        );
        assert_eq!(list, Entry::List(Screen::Advances));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/advances".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::Advances));
        let branched = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/payroll/advances".to_owned()),
        );
        assert_eq!(branched, Entry::List(Screen::Advances));
        let record = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/advances/adv-1".to_owned()),
        );
        assert_eq!(record, Entry::Link(Link::Advance("adv-1".to_owned())));
        let record_overview = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/advances/adv-1/overview".to_owned()),
        );
        assert_eq!(record_overview, Entry::Link(Link::Advance("adv-1".to_owned())));
        let branched_record = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/advances/adv-1?recordSection=overview".to_owned()),
        );
        assert_eq!(branched_record, Entry::Link(Link::Advance("adv-1".to_owned())));
        assert_eq!(follow(&list, &pane), None);
        assert_eq!(follow(&list, &branched), None);
        assert_eq!(follow(&branched, &list), None);
        assert_eq!(
            follow(&Entry::Nav, &list),
            Some((Screen::Advances, None))
        );
        assert_eq!(
            follow(&list, &record),
            Some((Screen::Advance, Some(Link::Advance("adv-1".to_owned()))))
        );
        assert_eq!(follow(&record, &record_overview), None);
        assert_eq!(follow(&record, &list), Some((Screen::Advances, None)));
        assert_eq!(follow(&list, &list), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&list, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/advances?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/advances?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/payroll/advances?section=overview#top",
            "/holdings/acme/people-organization/people/payroll/advances?view=week",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1/overview?section=overview#top",
            "/holdings/acme/branches/main/people-organization/people/payroll/advances",
            "/holdings/acme/departments/ops/people-organization/people/payroll/advances",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/advances",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/advances/adv-1",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/advances/adv-1/overview?recordSection=overview",
        ] {
            assert!(advances_query_ok(raw), "{raw}");
        }
        for raw in [
            "/holdings/acme/people-organization/people/payroll/advances",
            "/holdings/acme/@record/people-organization/people/payroll/advances",
            "/holdings/acme/branches/main/people-organization/people/payroll/advances",
            "/holdings/acme/departments/ops/people-organization/people/payroll/advances",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/advances",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1/overview",
            "/holdings/acme/@record/people-organization/people/payroll/advances/adv-1/overview?recordSection=overview",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/advances/adv-1/overview",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/payroll/advances",
            "/holdings/other/@record/people-organization/people/payroll/advances",
            "/holdings/ACME/people-organization/people/payroll/advances",
            "/holdings/other/branches/main/people-organization/people/payroll/advances",
            "/holdings/other/people-organization/people/payroll/advances/adv-1",
            "/people/acme/payroll/advances",
            "/people/acme/payroll/advances/adv-1",
            "/holdings/acme/people-organization/people/payroll/advances?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/advances?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/advances?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/advances?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/advances?section=",
            "/holdings/acme/people-organization/people/payroll/advances?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1?recordSection=history",
            "/holdings/acme/branches//people-organization/people/payroll/advances",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/advances",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/advances",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/advances",
            "/holdings/acme/foo/main/people-organization/people/payroll/advances",
            "/holdings/acme/branches/../people-organization/people/payroll/advances",
            "/holdings/acme/branches/main/people-organization/people/payroll/advances?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/advances/",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1/",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1/history",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1/Overview",
            "/holdings/acme/people-organization/people/payroll/advances/adv-1/overview/extra",
            "/holdings/acme/people-organization/people/payroll/advances/ adv-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!advances_query_ok(
            "/holdings/acme/people-organization/people/payroll/advances?recordSection=history"
        ));
        assert!(!advances_query_ok(
            "/holdings/acme/people-organization/people/payroll/advances?section=%68istory"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/payroll",
            "/holdings/acme/people-organization/people/payroll/advance",
            "/holdings/acme/people-organization/people/payroll/advancesx",
            "/holdings/acme/people-organization/people/payroll-records/advances",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/other/people-organization/people/payroll/advance",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/runs".to_owned())
            ),
            Entry::List(Screen::Runs)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/dashboard".to_owned())
            ),
            Entry::List(Screen::PayrollDashboard)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/recoveries".to_owned())
            ),
            Entry::List(Screen::Recoveries)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01".to_owned())
            ),
            Entry::Link(Link::PayrollMonth("2026-01".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/advances".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&list, &foreign), None);
        assert_eq!(
            follow(&foreign, &list),
            Some((Screen::Advances, None))
        );
        assert_eq!(follow(&list, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn advances_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_payroll_advances(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payroll_advances(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"advances\""));
        assert_eq!(
            production.matches("Entry::List(Screen::Advances)").count(),
            1
        );
        assert_eq!(
            production.matches("AdvanceList(port.0, slug)").count(),
            1
        );
        assert_eq!(
            production.matches("AdvanceRecord(port.0, slug, id)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let advances_at = mount.find("AdvancesView").expect("advances view");
        let advance_at = mount.find("AdvanceView").expect("advance view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < advances_at);
        assert!(entry_at < advance_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_payroll_settings_route_opens_settings_and_posting_and_fails_closed_elsewhere() {
        assert_eq!(Screen::PayrollSettings.key(), "people-payroll-settings");
        assert_eq!(Screen::PayrollSettings.label(), "Payroll settings");
        assert_eq!(Screen::PayrollPosting.key(), "people-payroll-posting");
        assert_eq!(Screen::PayrollPosting.label(), "Payroll posting");
        assert_ne!(Screen::PayrollSettings.key(), Screen::HrSettings.key());
        assert_ne!(Screen::PayrollSettings.label(), Screen::HrSettings.label());
        assert_ne!(Screen::PayrollSettings.key(), Screen::PayrollMappings.key());
        assert_ne!(Screen::PayrollPosting.key(), Screen::PayrollMappings.key());
        assert_ne!(Screen::PayrollPosting.label(), Screen::PayrollSettings.label());
        let holding = erpx_client::Context::new("acme", "assign-1", 1, 1, None, None)
            .expect("holding context");
        assert!(payroll_posting_holding_only(&holding));
        let branched = erpx_client::Context::new(
            "acme",
            "assign-1",
            1,
            1,
            Some("main".to_owned()),
            None,
        )
        .expect("branched context");
        assert!(!payroll_posting_holding_only(&branched));
        let departmented = erpx_client::Context::new(
            "acme",
            "assign-1",
            1,
            1,
            None,
            Some("ops".to_owned()),
        )
        .expect("department context");
        assert!(!payroll_posting_holding_only(&departmented));
        let settings = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/settings".to_owned()),
        );
        assert_eq!(settings, Entry::List(Screen::PayrollSettings));
        let posting = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/payroll/settings/posting".to_owned()),
        );
        assert_eq!(posting, Entry::List(Screen::PayrollPosting));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/settings".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::PayrollSettings));
        let posting_pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/payroll/settings/posting".to_owned()),
        );
        assert_eq!(posting_pane, Entry::List(Screen::PayrollPosting));
        let branched_settings = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/people-organization/people/payroll/settings".to_owned()),
        );
        assert_eq!(branched_settings, Entry::List(Screen::PayrollSettings));
        let branched_posting = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/settings/posting".to_owned()),
        );
        assert_eq!(branched_posting, Entry::List(Screen::PayrollPosting));
        assert_eq!(follow(&settings, &pane), None);
        assert_eq!(follow(&settings, &branched_settings), None);
        assert_eq!(follow(&posting, &posting_pane), None);
        assert_eq!(follow(&posting, &branched_posting), None);
        assert_eq!(
            follow(&Entry::Nav, &settings),
            Some((Screen::PayrollSettings, None))
        );
        assert_eq!(
            follow(&Entry::Nav, &posting),
            Some((Screen::PayrollPosting, None))
        );
        assert_eq!(
            follow(&settings, &posting),
            Some((Screen::PayrollPosting, None))
        );
        assert_eq!(
            follow(&posting, &settings),
            Some((Screen::PayrollSettings, None))
        );
        assert_eq!(follow(&settings, &settings), None);
        assert_eq!(follow(&posting, &posting), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&settings, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&posting, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/payroll/settings?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/settings?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/payroll/settings?section=overview#top",
            "/holdings/acme/people-organization/people/payroll/settings?view=week",
            "/holdings/acme/people-organization/people/payroll/settings/posting?recordSection=overview",
            "/holdings/acme/people-organization/people/payroll/settings/posting?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/payroll/settings/posting?section=overview#top",
            "/holdings/acme/branches/main/people-organization/people/payroll/settings",
            "/holdings/acme/departments/ops/people-organization/people/payroll/settings",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/payroll/settings",
            "/holdings/acme/branches/main/@record/people-organization/people/payroll/settings/posting",
            "/holdings/acme/departments/ops/@record/people-organization/people/payroll/settings/posting?recordSection=overview",
        ] {
            assert!(payroll_settings_query_ok(raw), "{raw}");
            assert!(payroll_posting_query_ok(raw), "{raw}");
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/payroll/settings",
            "/holdings/other/@record/people-organization/people/payroll/settings",
            "/holdings/ACME/people-organization/people/payroll/settings",
            "/holdings/other/people-organization/people/payroll/settings/posting",
            "/holdings/other/@record/people-organization/people/payroll/settings/posting",
            "/holdings/ACME/people-organization/people/payroll/settings/posting",
            "/holdings/other/branches/main/people-organization/people/payroll/settings/posting",
            "/people/acme/payroll/settings",
            "/people/acme/payroll/settings/posting",
            "/holdings/acme/people-organization/people/payroll/settings?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/settings?%72ecordSection=history",
            "/holdings/acme/people-organization/people/payroll/settings?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/settings?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/settings?section=",
            "/holdings/acme/people-organization/people/payroll/settings?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/people/payroll/settings/posting?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/settings/posting?section=%68istory",
            "/holdings/acme/people-organization/people/payroll/settings/posting?recordSection=%zz",
            "/holdings/acme/people-organization/people/payroll/settings/posting?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/payroll/settings",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/payroll/settings/posting",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/payroll/settings",
            "/holdings/acme/branches/main/branches/other/people-organization/people/payroll/settings/posting",
            "/holdings/acme/foo/main/people-organization/people/payroll/settings/posting",
            "/holdings/acme/branches/../people-organization/people/payroll/settings/posting",
            "/holdings/acme/branches/main/people-organization/people/payroll/settings?recordSection=history",
            "/holdings/acme/people-organization/people/payroll/settings/",
            "/holdings/acme/people-organization/people/payroll/settings/posting/",
            "/holdings/acme/people-organization/people/payroll/settings/posting/extra",
            "/holdings/acme/people-organization/people/payroll/settings/extras",
            "/holdings/acme/people-organization/people/payroll/settings/postinx",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!payroll_settings_query_ok(
            "/holdings/acme/people-organization/people/payroll/settings?recordSection=history"
        ));
        assert!(!payroll_posting_query_ok(
            "/holdings/acme/people-organization/people/payroll/settings/posting?recordSection=history"
        ));
        assert!(!payroll_posting_query_ok(
            "/holdings/acme/people-organization/people/payroll/settings/posting?section=%68istory"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/payroll",
            "/holdings/acme/people-organization/people/payroll/setting",
            "/holdings/acme/people-organization/people/payroll/settingsx",
            "/holdings/acme/people-organization/people/payroll-records/settings",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/other/people-organization/people/payroll/setting",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/runs".to_owned())
            ),
            Entry::List(Screen::Runs)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/advances".to_owned())
            ),
            Entry::List(Screen::Advances)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/payroll/records/payroll_month/2026-01".to_owned())
            ),
            Entry::Link(Link::PayrollMonth("2026-01".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/payroll/settings/posting".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&posting, &foreign), None);
        assert_eq!(
            follow(&foreign, &posting),
            Some((Screen::PayrollPosting, None))
        );
        assert_eq!(follow(&posting, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn payroll_settings_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn payroll_posting_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn payroll_posting_holding_only(context: &erpx_client::Context) -> bool"));
        assert!(production.contains("fn entry_for_holding_payroll_settings(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_payroll_settings(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"settings\""));
        assert!(production.contains("\"posting\""));
        assert_eq!(
            production.matches("Entry::List(Screen::PayrollSettings)").count(),
            1
        );
        assert_eq!(
            production.matches("Entry::List(Screen::PayrollPosting)").count(),
            1
        );
        assert_eq!(
            production.matches("PayrollSettings(port.0.clone(), slug.clone())").count(),
            1
        );
        assert_eq!(
            production.matches("PayrollMappings(port.0, slug)").count(),
            2
        );
        assert_eq!(
            production.matches("PayrollPosting(port.0, slug)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let settings_at = mount.find("PayrollSettingsView").expect("settings view");
        let posting_at = mount.find("PayrollPostingView").expect("posting view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < settings_at);
        assert!(entry_at < posting_at);
        assert!(mount.contains("payroll_posting_holding_only(&scope.context)"));
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_org_drafts_route_opens_org_draft_list_and_fails_closed_elsewhere() {
        assert_eq!(Screen::OrgDrafts.key(), "people-org-drafts");
        assert_eq!(Screen::OrgDrafts.label(), "Organization drafts");
        assert_ne!(Screen::OrgDrafts.key(), Screen::MoveReview.key());
        assert_ne!(Screen::OrgDrafts.label(), Screen::MoveReview.label());
        let drafts = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/organization/drafts".to_owned()),
        );
        assert_eq!(drafts, Entry::List(Screen::OrgDrafts));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/organization/drafts".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::OrgDrafts));
        let branched = entry_for(
            "acme",
            Some(
                "/holdings/acme/branches/main/people-organization/people/organization/drafts"
                    .to_owned(),
            ),
        );
        assert_eq!(branched, Entry::List(Screen::OrgDrafts));
        assert_eq!(follow(&drafts, &pane), None);
        assert_eq!(follow(&drafts, &branched), None);
        assert_eq!(follow(&branched, &drafts), None);
        assert_eq!(
            follow(&Entry::Nav, &drafts),
            Some((Screen::OrgDrafts, None))
        );
        assert_eq!(follow(&drafts, &drafts), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&drafts, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/organization/drafts?recordSection=overview",
            "/holdings/acme/people-organization/people/organization/drafts?%72ecordSection=%6fverview",
            "/holdings/acme/@record/people-organization/people/organization/drafts?section=overview#top",
            "/holdings/acme/people-organization/people/organization/drafts?editor=handoff",
            "/holdings/acme/branches/main/people-organization/people/organization/drafts",
            "/holdings/acme/departments/ops/people-organization/people/organization/drafts",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/organization/drafts",
            "/holdings/acme/branches/main/@record/people-organization/people/organization/drafts",
        ] {
            assert!(drafts_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::OrgDrafts),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/organization/drafts",
            "/holdings/other/@record/people-organization/people/organization/drafts",
            "/holdings/ACME/people-organization/people/organization/drafts",
            "/holdings/other/branches/main/people-organization/people/organization/drafts",
            "/people/acme/organization/drafts",
            "/people/other/organization/drafts",
            "/holdings/acme/people-organization/people/organization/drafts/",
            "/holdings/acme/people-organization/people/organization/drafts?recordSection=history",
            "/holdings/acme/people-organization/people/organization/drafts?%72ecordSection=history",
            "/holdings/acme/people-organization/people/organization/drafts?section=%68istory",
            "/holdings/acme/people-organization/people/organization/drafts?recordSection=%zz",
            "/holdings/acme/people-organization/people/organization/drafts?section=",
            "/holdings/acme/people-organization/people/organization/drafts?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/organization/drafts",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/organization/drafts",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/organization/drafts",
            "/holdings/acme/branches/main/branches/other/people-organization/people/organization/drafts",
            "/holdings/acme/foo/people-organization/people/organization/drafts",
            "/holdings/acme/branches/../people-organization/people/organization/drafts",
            "/holdings/acme/branches/main/people-organization/people/organization/drafts?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!drafts_query_ok(
            "/holdings/acme/people-organization/people/organization/drafts?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/people-organization/people/organization",
            "/holdings/acme/people-organization/people/organization/draftsx",
            "/holdings/acme/people-organization/people/organizations/drafts",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review",
            "/holdings/acme/people-organization/people/hr-settings/lifecycle",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/other/people-organization/people/organization/drafts/draft-1/review",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::OrgDrafts),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/organization/drafts/draft-1/review".to_owned())
            ),
            Entry::Link(Link::OrgDraftReview("draft-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/people-organization/people/organization/drafts/draft-1/review".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/ACME/people-organization/people/organization/drafts/draft-1/review",
            "/holdings/acme/people-organization/people/organization/drafts/has space/review",
            "/holdings/acme/people-organization/people/organization/drafts/%2e%2e/review",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review/",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review/extra",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review?recordSection=history",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review?recordSection=%zz",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/Review",
            "/holdings/acme/branches//people-organization/people/organization/drafts/draft-1/review",
            "/holdings/acme/foo/people-organization/people/organization/drafts/draft-1/review",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/holdings/acme/people-organization/people/organization/drafts/{}/review", "x".repeat(181)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/roster".to_owned())
            ),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/organization/drafts".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&drafts, &foreign), None);
        assert_eq!(
            follow(&foreign, &drafts),
            Some((Screen::OrgDrafts, None))
        );
        assert_eq!(follow(&drafts, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn drafts_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_org_drafts(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_org_drafts(path, slug, &raw)"));
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("\"organization\""));
        assert!(production.contains("\"drafts\""));
        assert_eq!(
            production.matches("Entry::List(Screen::OrgDrafts)").count(),
            1
        );
        assert_eq!(
            production.matches("OrgDraftList(port.0, slug)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let drafts_at = mount.find("OrgDraftsView").expect("drafts view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < drafts_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_directory_branch_route_opens_explorer_and_fails_closed_elsewhere() {
        let bare = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/branch".to_owned()),
        );
        assert_eq!(bare, Entry::List(Screen::Explorer));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/people/directory/branch".to_owned()),
        );
        assert_eq!(pane, Entry::List(Screen::Explorer));
        let branched = entry_for(
            "acme",
            Some(
                "/holdings/acme/branches/main/people-organization/people/directory/branch"
                    .to_owned(),
            ),
        );
        assert_eq!(branched, Entry::List(Screen::Explorer));
        assert_eq!(
            follow(&Entry::Nav, &bare),
            Some((Screen::Explorer, None))
        );
        assert_eq!(follow(&bare, &pane), None);
        assert_eq!(follow(&bare, &branched), None);
        for raw in [
            "/holdings/acme/people-organization/people/directory/branch?branch-1",
            "/holdings/acme/people-organization/people/directory/branch/branch-1",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/overview",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/people",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/positions",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/changes",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/settings",
            "/holdings/acme/branches/main/people-organization/people/directory/branch/branch-1/people",
            "/holdings/acme/people-organization/people/directory/branch?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Explorer),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/people/directory/branch",
            "/holdings/ACME/people-organization/people/directory/branch",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/history",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/Overview",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/",
            "/holdings/acme/people-organization/people/directory/branch/branch-1/people/extra",
            "/holdings/acme/people-organization/people/directory/branch/has space",
            "/holdings/acme/people-organization/people/directory/branch?recordSection=history",
            "/holdings/acme/branches//people-organization/people/directory/branch",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/branch",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(branch_query_ok(
            "/holdings/acme/people-organization/people/directory/branch?recordSection=overview"
        ));
        assert!(!branch_query_ok(
            "/holdings/acme/people-organization/people/directory/branch?recordSection=history"
        ));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains(
            "fn entry_for_holding_directory_branch(path: &str, slug: &str, raw: &str) -> Entry"
        ));
        assert!(production.contains("entry_for_holding_directory_branch(path, slug, &raw)"));
        assert!(production.contains("\"branch\""));
    }

    #[test]
    fn holding_directory_person_explorer_route_threads_sections_and_fails_closed() {
        for (section, want) in [
            ("profile", "profile"),
            ("employment", "work"),
            ("compensation", "pay"),
            ("history", "profile"),
            ("working-time", "profile"),
        ] {
            assert_eq!(person_explorer_section(section), Some(want), "{section}");
        }
        for section in ["", "overview", "work", "pay", "access", "Profile", " profile"] {
            assert_eq!(person_explorer_section(section), None, "{section}");
        }
        assert!(person_explorer_query_ok("/x", "profile"));
        assert!(person_explorer_query_ok("/x?recordSection=employment", "work"));
        assert!(person_explorer_query_ok("/x?section=pay", "pay"));
        assert!(person_explorer_query_ok("/x?%72ecordSection=history", "profile"));
        assert!(person_explorer_query_ok("/x?tab=working-time", "profile"));
        assert!(!person_explorer_query_ok("/x?recordSection=compensation", "profile"));
        assert!(!person_explorer_query_ok("/x?recordSection=work", "profile"));
        assert!(!person_explorer_query_ok("/x?recordSection=%zz", "profile"));
        assert!(!person_explorer_query_ok(
            "/x?recordSection=profile&section=profile",
            "profile"
        ));
        let profile = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/person/person-1/profile".to_owned()),
        );
        let want_profile =
            Entry::Link(Link::PersonExplorer("person-1".to_owned(), "profile"));
        assert_eq!(profile, want_profile);
        for raw in [
            "/holdings/acme/@record/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/branches/main/@record/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/people-organization/people/directory/person/person-1/profile?view=internal&status=current",
            "/holdings/acme/people-organization/people/directory/person/person-1/profile?recordSection=profile",
            "/holdings/acme/people-organization/people/directory/person/person-1/profile?tab=pay",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want_profile, "{raw}");
            assert_eq!(
                follow(&profile, &entry_for("acme", Some(raw.to_owned()))),
                None,
                "{raw}"
            );
        }
        for (raw, section) in [
            ("/holdings/acme/people-organization/people/directory/person/person-1/history", "history"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/working-time", "working-time"),
            ("/holdings/acme/branches/main/people-organization/people/directory/person/person-1/history", "history"),
            ("/holdings/acme/departments/ops/people-organization/people/directory/person/person-1/working-time", "working-time"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/history?section=history#top", "history"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/working-time?%72ecordSection=working-time", "working-time"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::PersonExplorer("person-1".to_owned(), section)),
                "{raw}"
            );
            assert_eq!(person_explorer_raw_section(section), Some(section), "{section}");
        }
        let employment = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/person/person-1/employment".to_owned()),
        );
        assert_eq!(employment, Entry::Link(Link::PersonExplorer("person-1".to_owned(), "employment")));
        let compensation = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/people/directory/person/person-1/compensation".to_owned()),
        );
        assert_eq!(compensation, Entry::Link(Link::PersonExplorer("person-1".to_owned(), "compensation")));
        for (raw, section) in [
            ("/holdings/acme/@record/people-organization/people/directory/person/person-1/employment", "employment"),
            ("/holdings/acme/branches/main/people-organization/people/directory/person/person-2/compensation", "compensation"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/employment?recordSection=employment", "employment"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/employment?recordSection=work", "employment"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/compensation?section=%70ay#top", "compensation"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/compensation?section=compensation", "compensation"),
        ] {
            let id = if raw.contains("person-2") { "person-2" } else { "person-1" };
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::PersonExplorer(id.to_owned(), section)),
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &profile),
            Some((Screen::PersonExplorer, Some(Link::PersonExplorer("person-1".to_owned(), "profile"))))
        );
        assert_eq!(
            follow(&profile, &employment),
            Some((Screen::PersonExplorer, Some(Link::PersonExplorer("person-1".to_owned(), "employment"))))
        );
        assert_eq!(
            follow(&employment, &compensation),
            Some((Screen::PersonExplorer, Some(Link::PersonExplorer("person-1".to_owned(), "compensation"))))
        );
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&compensation, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/other/people-organization/people/directory/person/person-1/profile",
            "/holdings/other/@record/people-organization/people/directory/person/person-1/employment",
            "/holdings/ACME/people-organization/people/directory/person/person-1/profile",
            "/holdings/other/branches/main/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/branches//people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/branches/main/branches/other/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/foo/people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/branches/../people-organization/people/directory/person/person-1/profile",
            "/holdings/acme/people-organization/people/directory/person/person-1/overview",
            "/holdings/acme/people-organization/people/directory/person/person-1/work",
            "/holdings/acme/people-organization/people/directory/person/person-1/pay",
            "/holdings/acme/people-organization/people/directory/person/person-1/access",
            "/holdings/acme/people-organization/people/directory/person/person-1/Profile",
            "/holdings/acme/people-organization/people/directory/person/person-1/ profile",
            "/holdings/acme/people-organization/people/directory/person/person-1/",
            "/holdings/acme/people-organization/people/directory/person/person-1/profile/extra",
            "/holdings/acme/people-organization/people/directory/person//profile",
            "/holdings/acme/people-organization/people/directory/person/has space/profile",
            "/holdings/acme/people-organization/people/directory/person/person-1/%65mployment",
            "/holdings/acme/people-organization/people/directory/person/person-1/profile?recordSection=compensation",
            "/holdings/acme/people-organization/people/directory/person/person-1/employment?section=pay",
            "/holdings/acme/people-organization/people/directory/person/person-1/profile?recordSection=%zz",
            "/holdings/acme/people-organization/people/directory/person/person-1/profile?recordSection=profile&section=profile",
            "/holdings/acme/people-organization/people/directory/person/person-1/history?%72ecordSection=pay",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/people/directory/person/{}/profile",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/people-organization/people/directory/person".to_owned())),
            Entry::List(Screen::Explorer)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/people-organization/people/directory/person/person-1".to_owned())),
            Entry::Link(Link::PersonExplorer("person-1".to_owned(), "profile"))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/other/people-organization/people/directory/person/person-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/directory/person-1".to_owned())
            ),
            Entry::Link(Link::Person("person-1".to_owned(), "profile"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/people/directory/level".to_owned())
            ),
            Entry::List(Screen::Explorer)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/people/directory/person/person-1/profile".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&profile, &foreign), None);
        assert_eq!(follow(&foreign, &profile), Some((Screen::PersonExplorer, Some(Link::PersonExplorer("person-1".to_owned(), "profile")))));
        assert_eq!(follow(&profile, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn person_explorer_section(section: &str) -> Option<&'static str>"));
        assert!(production.contains("fn person_explorer_query_ok(raw: &str, section: &str) -> bool"));
        assert!(production.contains("\"working-time\""));
        assert!(production.contains("\"employment\""));
        assert!(production.contains("\"compensation\""));
        assert!(production.contains("\"history\""));
        assert!(production.contains("person_explorer_section(section)"));
        assert!(production.contains("PersonRecordSection(port.0, slug, person_id.clone(), section.to_owned())"));
        assert!(production.contains("PersonExplorerRecord(port.0, slug, id, section.to_owned())"));
        assert!(!production.contains("PersonRecord(port.0, slug, id)"));
    }

    #[test]
    fn holding_org_and_profiles_index_routes_open_home_and_fail_closed_elsewhere() {
        for raw in [
            "/holdings/acme/people-organization",
            "/holdings/acme/@record/people-organization",
            "/holdings/acme/branches/main/people-organization",
            "/holdings/acme/departments/ops/people-organization",
            "/holdings/acme/branches/main/departments/ops/people-organization",
            "/holdings/acme/branches/main/@record/people-organization",
            "/holdings/acme/people-organization?view=internal",
            "/holdings/acme/profiles",
            "/holdings/acme/@record/profiles",
            "/holdings/acme/branches/main/profiles",
            "/holdings/acme/departments/ops/profiles",
            "/holdings/acme/branches/main/departments/ops/profiles",
            "/holdings/acme/branches/main/@record/profiles",
            "/holdings/acme/profiles?view=internal#top",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert_eq!(
                follow(&Entry::List(Screen::Roster), &entry_for("acme", Some(raw.to_owned()))),
                Some((Screen::Home, None)),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization",
            "/holdings/other/profiles",
            "/holdings/ACME/people-organization",
            "/holdings/ACME/profiles",
            "/holdings/other/branches/main/people-organization",
            "/holdings/other/@record/profiles",
            "/holdings/acme/foo/people-organization",
            "/holdings/acme/foo/profiles",
            "/holdings/acme/branches//people-organization",
            "/holdings/acme/branches//profiles",
            "/holdings/acme/branches/../people-organization",
            "/holdings/acme/branches/../profiles",
            "/holdings/acme/branches/main%2Fevil/people-organization",
            "/holdings/acme/branches/main%2Fevil/profiles",
            "/holdings/acme/departments/ops/branches/main/people-organization",
            "/holdings/acme/departments/ops/branches/main/profiles",
            "/holdings/acme/branches/main/branches/other/people-organization",
            "/holdings/acme/branches/main/branches/other/profiles",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        for raw in [
            "/holdings/acme/people-organization/people",
            "/holdings/acme/people-organization/people/roster",
            "/holdings/acme/profiles/person-1",
        ] {
            assert_ne!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/other/profiles/person-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/people-organization/people/roster".to_owned())),
            Entry::List(Screen::Roster)
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&Entry::Nav, &foreign), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("entry_for_holding_org_index(path, slug)"));
        assert!(production.contains("entry_for_holding_profiles(path, slug, &raw)"));
        assert!(production.contains("fn entry_for_holding_org_index(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("fn entry_for_holding_profiles(path: &str, slug: &str, raw: &str) -> Entry"));
    }

    #[test]
    fn holding_leave_route_opens_leave_and_fails_closed_elsewhere() {
        assert_eq!(Screen::Leave.key(), "people-leave");
        assert_eq!(Screen::Leave.label(), "Leave");
        assert_ne!(Screen::Leave.key(), Screen::LeaveAdmin.key());
        let leave = entry_for(
            "acme",
            Some("/holdings/acme/leave".to_owned()),
        );
        assert_eq!(leave, Entry::List(Screen::Leave));
        assert_eq!(
            follow(&Entry::Nav, &leave),
            Some((Screen::Leave, None))
        );
        assert_eq!(follow(&leave, &leave), None);
        let create = entry_for("acme", Some("/holdings/acme/leave/new".to_owned()));
        assert_eq!(create, Entry::List(Screen::Leave));
        assert_eq!(
            follow(&Entry::Nav, &create),
            Some((Screen::Leave, None))
        );
        assert_eq!(follow(&leave, &create), None);
        for raw in [
            "/holdings/acme/leave/new?date=2026-09-01",
            "/holdings/acme/leave/new?date=not-a-date",
            "/holdings/acme/leave/new?return=type%3Dservice_request",
            "/holdings/acme/leave/new?date=2026-09-01&return=type%3Dservice_request#top",
            "/holdings/acme/leave/new?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Leave),
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&leave, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/leave",
            "/holdings/acme/leave?month=2026-09",
            "/holdings/acme/leave?filter=pending",
            "/holdings/acme/leave?month=2026-09&filter=all",
            "/holdings/acme/leave?recordSection=overview",
            "/holdings/acme/leave?section=overview#top",
        ] {
            assert!(leave_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Leave),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/leave",
            "/holdings/ACME/leave",
            "/holdings/other/leave/new",
            "/holdings/acme/leave/new?recordSection=history",
            "/holdings/acme/leave/new?section=%68istory",
            "/holdings/acme/leave/new/extra",
            "/holdings/acme/leave/",
            "/holdings/acme/leave/extra",
            "/holdings/acme/leave?recordSection=history",
            "/holdings/acme/leave?section=%68istory",
            "/holdings/acme/leave?recordSection=%zz",
            "/holdings/acme/leave?recordSection=",
            "/holdings/acme/leave?recordSection=overview&section=overview",
            "/holdings/acme/leave?section=leave",
            "/people/acme/leave",
            "/people/other/leave",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!leave_query_ok(
            "/holdings/acme/leave?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/leaves",
            "/holdings/acme/people-organization/talent/app-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        let foreign = entry_for("acme", Some("/holdings/other/leave".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&leave, &foreign), None);
        assert_eq!(follow(&foreign, &leave), Some((Screen::Leave, None)));
        assert_eq!(follow(&leave, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn leave_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_leave(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("[\"leave\", \"new\"]"));
        assert!(production.contains("entry_for_holding_leave(path, slug, &raw)"));
        assert_eq!(
            production.matches("Entry::List(Screen::Leave)").count(),
            2
        );
        assert_eq!(
            production.matches("LeaveList(port.0, slug)").count(),
            1
        );
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let leave_at = mount.find("LeaveView").expect("leave view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < leave_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_overtime_route_opens_overtime_for_list_and_detail_aliases_and_fails_closed_elsewhere() {
        assert_eq!(Screen::Overtime.key(), "people-overtime");
        assert_eq!(Screen::Overtime.label(), "Overtime");
        let list = entry_for("acme", Some("/holdings/acme/overtime".to_owned()));
        assert_eq!(list, Entry::List(Screen::Overtime));
        assert_eq!(follow(&Entry::Nav, &list), Some((Screen::Overtime, None)));
        assert_eq!(follow(&list, &list), None);
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&list, &root), Some((Screen::Home, None)));
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/overtime".to_owned())),
            Entry::List(Screen::Overtime)
        );
        for raw in [
            "/holdings/acme/overtime/ot-1",
            "/holdings/acme/overtime/ot-1/overview",
            "/holdings/acme/overtime/ot-1?recordSection=overview",
            "/holdings/acme/@record/overtime/ot-1",
            "/holdings/acme/@record/overtime/ot-1/overview?section=overview#top",
        ] {
            assert!(overtime_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Overtime("ot-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/overtime/new",
            "/holdings/acme/@record/overtime/new",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Overtime("new".to_owned())),
                "{raw}"
            );
        }
        let detail = entry_for("acme", Some("/holdings/acme/overtime/ot-1".to_owned()));
        let alias = entry_for(
            "acme",
            Some("/holdings/acme/@record/overtime/ot-1".to_owned()),
        );
        assert_eq!(detail, alias);
        assert_eq!(
            follow(&list, &detail),
            Some((Screen::Overtime, Some(Link::Overtime("ot-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &alias), None);
        assert_eq!(follow(&detail, &list), Some((Screen::Overtime, None)));
        let other = entry_for("acme", Some("/holdings/acme/overtime/ot-2".to_owned()));
        assert_eq!(
            follow(&detail, &other),
            Some((Screen::Overtime, Some(Link::Overtime("ot-2".to_owned()))))
        );
        for raw in [
            "/holdings/other/overtime",
            "/holdings/ACME/overtime",
            "/holdings/other/overtime/ot-1",
            "/holdings/other/@record/overtime/ot-1",
            "/holdings/acme/overtime/",
            "/holdings/acme/overtime/ot-1/extra",
            "/holdings/acme/overtime/..",
            "/holdings/acme/overtime/has space",
            "/holdings/acme/@record/overtime",
            "/holdings/acme/@record/overtime/",
            "/holdings/acme/overtime?recordSection=history",
            "/holdings/acme/overtime/ot-1?recordSection=%zz",
            "/holdings/acme/overtime/ot-1?recordSection=",
            "/holdings/acme/overtime?shift=sh-1",
            "/holdings/acme/overtime/ot-1?shift=sh-1",
            "/holdings/acme/overtime/new?shift=sh-1",
            "/holdings/acme/@record/overtime/new?shift=sh-1",
            "/holdings/acme/overtime/new?shift=",
            "/holdings/acme/overtime/new?shift=has%20space",
            "/holdings/acme/overtime/new?shift=sh-1&shift=sh-2",
            "/holdings/acme/overtime/new?shift=%zz",
            "/holdings/acme/overtime/new?shift=..",
            "/holdings/acme/overtime/ot-1?shift=%2e%2e",
            "/people/acme/overtime",
            "/people/acme/overtime/ot-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!overtime_query_ok(
            "/holdings/acme/overtime?recordSection=history"
        ));
        for raw in [
            "/holdings/acme/overtimes",
            "/holdings/acme/people-organization/people/overtime",
            "/holdings/acme/@record/overtimes/ot-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        let foreign = entry_for("acme", Some("/holdings/other/overtime".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&list, &foreign), None);
        assert_eq!(follow(&foreign, &list), Some((Screen::Overtime, None)));
        assert_eq!(follow(&list, &Entry::Unavailable), None);
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn overtime_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn overtime_shift_ok(raw: &str) -> bool"));
        assert!(production.contains("fn overtime_shift(raw: &str) -> Option<String>"));
        assert!(production.contains("current_scope(&port.0)"));
        assert!(production.contains("scoped_view((*got).as_ref(), scope_now)"));
        assert!(production.contains("View::Fail(PeopleError::Unauthorized)"));
        assert!(production.contains("error_line(&PeopleError::Unauthorized)"));
        assert!(production.contains("fn entry_for_holding_overtime(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_overtime(path, slug, &raw)"));
        assert_eq!(
            production.matches("Entry::List(Screen::Overtime)").count(),
            1
        );
        assert_eq!(
            production.matches("Entry::Link(Link::Overtime(id))").count(),
            3
        );
        assert!(production.contains("Overtime(String),"));
        assert!(production.contains("source.get_overtime(&want).await"));
        assert!(production.contains("OvertimeView { port: view.clone(), slug: slug.clone(), id:"));
        assert_eq!(
            production.matches("OvertimeList(port.0, slug)").count(),
            1
        );
    }

    #[test]
    fn holding_people_payroll_task_routes_open_leave_list_for_main_and_detail_for_record() {
        let list = entry_for(
            "acme",
            Some("/holdings/acme/tasks/people_payroll".to_owned()),
        );
        assert_eq!(list, Entry::List(Screen::Leave));
        for raw in [
            "/holdings/acme/tasks/people_payroll/leave-1",
            "/holdings/acme/tasks/people_payroll/leave-1/overview",
            "/holdings/acme/tasks/people_payroll/leave-1?recordSection=overview",
            "/holdings/acme/tasks/people_payroll/leave-1/overview?section=overview#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Leave),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/main/tasks/people_payroll",
            "/holdings/acme/branches/main/tasks/people_payroll/task-1/overview",
            "/holdings/acme/departments/payroll/tasks/people_payroll/task-1",
            "/holdings/acme/branches/main/departments/payroll/tasks/people_payroll/leave-1",
            "/holdings/acme/branches/main/departments/payroll/tasks/people_payroll/leave-1/overview?section=overview#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Leave),
                "{raw}"
            );
        }
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/@record/tasks/people_payroll/leave-1".to_owned()),
        );
        for raw in [
            "/holdings/acme/@record/tasks/people_payroll/leave-1",
            "/holdings/acme/@record/tasks/people_payroll/leave-1/overview",
            "/holdings/acme/@record/tasks/people_payroll/leave-1/overview?section=overview#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Leave("leave-1".to_owned())),
                "{raw}"
            );
        }
        for (raw, id) in [
            (
                "/holdings/acme/branches/main/@record/tasks/people_payroll/leave-1",
                "leave-1",
            ),
            (
                "/holdings/acme/departments/payroll/@record/tasks/people_payroll/leave-1/overview",
                "leave-1",
            ),
            (
                "/holdings/acme/branches/main/departments/payroll/@record/tasks/people_payroll/task-1/overview",
                "task-1",
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Leave(id.to_owned())),
                "{raw}"
            );
        }
        let alias = entry_for(
            "acme",
            Some("/holdings/acme/@record/tasks/people_payroll/leave-1/overview".to_owned()),
        );
        assert_eq!(detail, alias);
        assert_eq!(
            follow(&list, &detail),
            Some((Screen::Leave, Some(Link::Leave("leave-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &alias), None);
        assert_eq!(follow(&detail, &list), Some((Screen::Leave, None)));
        let other = entry_for(
            "acme",
            Some("/holdings/acme/@record/tasks/people_payroll/leave-2".to_owned()),
        );
        assert_eq!(
            follow(&detail, &other),
            Some((Screen::Leave, Some(Link::Leave("leave-2".to_owned()))))
        );
        for raw in [
            "/holdings/other/tasks/people_payroll/leave-1",
            "/holdings/other/@record/tasks/people_payroll/leave-1",
            "/holdings/ACME/@record/tasks/people_payroll/leave-1/overview",
            "/holdings/acme/tasks/people_payroll/leave-1/history",
            "/holdings/acme/@record/tasks/people_payroll/leave-1/history",
            "/holdings/acme/tasks/people_payroll/new",
            "/holdings/acme/@record/tasks/people_payroll/new/overview",
            "/holdings/acme/tasks/people_payroll/",
            "/holdings/acme/@record/tasks/people_payroll",
            "/holdings/acme/@record/tasks/people_payroll/",
            "/holdings/acme/tasks/people_payroll/..",
            "/holdings/acme/tasks/people_payroll/has space",
            "/holdings/acme/tasks/people_payroll/leave-1?recordSection=history",
            "/holdings/acme/@record/tasks/people_payroll/leave-1?recordSection=%zz",
            "/holdings/acme/tasks/people_payroll/leave-1/overview/extra",
            "/people/acme/tasks/people_payroll/leave-1",
            "/holdings/other/branches/main/tasks/people_payroll/task-1/overview",
            "/holdings/other/branches/main/departments/payroll/@record/tasks/people_payroll/task-1/overview",
            "/holdings/acme/branches/tasks/people_payroll/task-1",
            "/holdings/acme/foo/tasks/people_payroll/task-1",
            "/holdings/acme/branches/main/tasks/people_payroll/task-1/history",
            "/holdings/acme/branches/main/@record/tasks/people_payroll",
            "/holdings/acme/branches/main/tasks/people_payroll/new",
            "/holdings/acme/branches/main/departments/payroll/@record/tasks/people_payroll/task-1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/tasks/other",
            "/holdings/acme/tasks/people_payrolls/leave-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn leave_segment_id(text: &str) -> Option<String>"));
        assert!(production.contains("current_scope(&port.0)"));
        assert!(production.contains("scoped_view((*got).as_ref(), scope_now)"));
        assert!(production.contains("View::Fail(PeopleError::Unauthorized)"));
        assert!(production.contains("error_line(&PeopleError::Unauthorized)"));
        assert!(production.contains("Leave(String),"));
        assert!(production.contains("source.get_leave(&want).await"));
        assert!(production.contains("LeaveView { port: view.clone(), slug: slug.clone(), id:"));
        assert_eq!(
            production.matches("Entry::Link(Link::Leave(id))").count(),
            2
        );
        assert_eq!(
            production.matches("LeaveList(port.0, slug)").count(),
            1
        );
    }

    #[test]
    fn shell_launch_and_work_role_recovery_bridge_only_scoped_local_targets() {
        let roster = entry_for(
            "acme",
            Some(
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpeople-organization%2Fpeople%2Froster%3FrecordSection%3Doverview"
                    .to_owned(),
            ),
        );
        assert_eq!(roster, Entry::List(Screen::Roster));
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome".to_owned()
                )
            ),
            Entry::List(Screen::Home)
        );
        for rejected in [
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fpeople-organization%2Fpeople%2Froster",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome",
            "/launch?companyId=co-acme&next=%252Fholdings%252Facme%252Fhome",
            "/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme",
            "/launch?next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&extra=1",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome#top",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2F..%2Fhome",
            "/launch",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert_eq!(
            launch_params("/launch?next=%2Fholdings%2Facme%2Fhome&companyId=co-acme"),
            Some(("co-acme".to_owned(), "/holdings/acme/home".to_owned()))
        );
        assert!(!launch_denied(
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"),
            "co-acme"
        ));
        assert!(launch_denied(
            Some("/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fhome"),
            "co-acme"
        ));
        assert!(launch_denied(Some("/launch"), "co-acme"));
        assert!(!launch_denied(Some("/holdings/acme/home"), "co-acme"));
        assert!(!launch_denied(None, "co-acme"));
        assert_eq!(
            launch_entry("acme", "/launch?companyId=co-acme&next=%2F"),
            Entry::Unavailable
        );
        let role = entry_for(
            "acme",
            Some(
                "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&notice=access-changed"
                    .to_owned(),
            ),
        );
        let Entry::Link(Link::RoleChoice(found)) = &role else {
            panic!("scoped work-role link must open role choice: {role:?}");
        };
        assert_eq!(found.company, "co-acme");
        assert_eq!(found.next, "/holdings/acme/home");
        assert!(found.changed);
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((Screen::RoleChoice, Some(Link::RoleChoice(found.clone()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&notice=access-changed"
                        .to_owned()
                )
            ),
            role
        );
        for rejected in [
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome",
            "/choose-work-role?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome",
            "/choose-work-role/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            "/holdings/acme/choose-work-role/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?next=%2Fholdings%2Facme%2Fhome")));
        assert!(!login_path(Some("/holdings/acme/home")));
        assert!(!login_path(None));
        let source = include_str!("people.rs");
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let production = &source[..tests_at];
        let login_at = mount.find("login_path(raw.as_deref())").expect("login alias");
        let bound_at = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bound context");
        let gate_at = mount.find("let Gate::Open(context) = opened").expect("gate");
        let role_port_at = mount.find("HttpRolePort::new").expect("role port");
        assert!(login_at < bound_at && bound_at < gate_at && gate_at < role_port_at);
        assert!(mount.contains("launch_denied(raw.as_deref(), scope.context.company())"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("role.company == scope.context.company()"));
        assert!(production.contains("fn launch_entry(slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("fn role_entry_for(slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("fn sign_in_required(raw: Option<String>) -> Element"));
    }

    #[test]
    fn account_login_href_carries_only_validated_people_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            account_login_href(Some(
                "/holdings/acme/people-organization/people/roster".to_owned()
            )),
            format!("{origin}/login?next=/holdings/acme/people-organization/people/roster")
        );
        assert_eq!(
            account_login_href(Some(
                "/holdings/acme/people-organization/people/roster?recordSection=overview"
                    .to_owned()
            )),
            format!(
                "{origin}/login?next=/holdings/acme/people-organization/people/roster%3FrecordSection%3Doverview"
            )
        );
        assert_eq!(
            account_login_href(login_next(Some(
                "/login?next=%2Fholdings%2Facme%2Fpeople-organization%2Fpeople%2Froster"
            ))),
            format!("{origin}/login?next=/holdings/acme/people-organization/people/roster")
        );
        assert_eq!(
            account_login_href(Some(
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome".to_owned()
            )),
            format!(
                "{origin}/login?next=/launch%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fhome"
            )
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fholdings%2Facme%2Fhome".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/login%2fextra".to_owned()),
            Some("/holdings/acme/home?token=secret".to_owned()),
            Some("/holdings/acme/home?code=secret".to_owned()),
            Some("/holdings/acme/home?state=secret".to_owned()),
            Some("/holdings/acme/home?session_token=secret".to_owned()),
            Some("/holdings/acme/home?error=secret".to_owned()),
            Some("/holdings/acme/home?%74oken=secret".to_owned()),
            Some("/holdings/acme/home?Token=secret".to_owned()),
            Some("/has space".to_owned()),
            Some("relative/path".to_owned()),
        ] {
            assert_eq!(
                account_login_href(rejected.clone()),
                format!("{origin}/login"),
                "{rejected:?}"
            );
        }
        assert_eq!(
            account_login_href(Some("/".to_owned())),
            format!("{origin}/login?next=/")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fholdings%2Facme%2Fhome")).as_deref(),
            Some("/holdings/acme/home")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fholdings%2Facme%2Fhome&next=%2Flogin")),
            None
        );
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(None), None);
        assert_eq!(login_expired(Some("/login?reason=sign_in")), Some(true));
        assert_eq!(login_expired(Some("/login?reason=other")), None);
        assert_eq!(login_expired(Some("/holdings/acme/home?reason=sign_in")), None);
        let source = include_str!("people.rs");
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert_eq!(mount.matches("return sign_in_required(raw);").count(), 2);
        assert!(source.contains("fn sign_in_required(raw: Option<String>)"));
        assert!(source.contains("account_login_href(next)"));
        assert!(source.contains("erpx_ui::live_front_access(&origin)"));
    }

    #[test]
    fn holding_profiles_people_payroll_and_work_role_aliases_thread_and_fail_closed() {
        let profile = Entry::Link(Link::Person("user-1".to_owned(), "profile"));
        for raw in [
            "/holdings/acme/profiles/user-1",
            "/holdings/acme/@record/profiles/user-1",
            "/holdings/acme/branches/main/profiles/user-1",
            "/holdings/acme/departments/ops/profiles/user-1",
            "/holdings/acme/branches/main/departments/ops/profiles/user-1",
            "/holdings/acme/profiles/user-1?recordSection=profile",
            "/holdings/acme/profiles/user-1?view=internal#top",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), profile, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &profile),
            Some((Screen::Person, Some(Link::Person("user-1".to_owned(), "profile"))))
        );
        for raw in [
            "/holdings/other/profiles/user-1",
            "/holdings/ACME/profiles/user-1",
            "/holdings/acme/foo/profiles/user-1",
            "/holdings/acme/branches//profiles/user-1",
            "/holdings/acme/branches/../profiles/user-1",
            "/holdings/acme/profiles/user-1/work",
            "/holdings/acme/profiles/user-1/",
            "/holdings/acme/profiles/has space",
            "/holdings/acme/profiles/user-1?recordSection=work",
            "/holdings/acme/profiles/user-1?recordSection=%zz",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some(format!("/holdings/acme/profiles/{}", "x".repeat(181)))),
            Entry::Unavailable
        );
        assert_eq!(entry_for("acme", Some("/holdings/acme/profiles".to_owned())), Entry::Nav);
        let payroll = entry_for(
            "acme",
            Some("/holdings/acme/tasks/people_payroll".to_owned()),
        );
        assert_eq!(payroll, Entry::List(Screen::Leave));
        assert_eq!(follow(&Entry::Nav, &payroll), Some((Screen::Leave, None)));
        assert_eq!(follow(&payroll, &payroll), None);
        for raw in [
            "/holdings/acme/tasks/people_payroll?recordSection=overview",
            "/holdings/acme/tasks/people_payroll?view=internal#top",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::List(Screen::Leave), "{raw}");
        }
        for raw in [
            "/holdings/other/tasks/people_payroll",
            "/holdings/ACME/tasks/people_payroll",
            "/holdings/acme/tasks/people_payroll?recordSection=work",
            "/holdings/acme/tasks/people_payroll?recordSection=%zz",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/tasks/people_payroll/leave-1/overview".to_owned())),
            Entry::List(Screen::Leave)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/tasks/other".to_owned())),
            Entry::Nav
        );
        let legacy_role = entry_for(
            "acme",
            Some("/work-role?from=%2Fholdings%2Facme%2Fhome".to_owned()),
        );
        let Entry::Link(Link::RoleChoice(found)) = &legacy_role else {
            panic!("legacy work-role link must open role choice: {legacy_role:?}");
        };
        assert_eq!(found.company, "");
        assert_eq!(found.next, "/holdings/acme/home");
        assert!(!found.changed);
        assert_eq!(
            follow(&Entry::Nav, &legacy_role),
            Some((Screen::RoleChoice, Some(Link::RoleChoice(found.clone()))))
        );
        for (raw, next) in [
            ("/work-role?from=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fhome", "/holdings/acme/branches/main/home"),
            ("/work-role?from=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Fpeople", "/holdings/acme/branches/main/departments/ops/people"),
            ("/work-role?from=%2Fholdings%2Facme%2Fdepartments%2Fops%2Fhome", "/holdings/acme/departments/ops/home"),
            ("/work-role?from=%2Fholdings%2Facme", "/holdings/acme"),
            ("/work-role?from=%2Fholdings%2Facme%2Fhome%3FrecordSection%3Doverview", "/holdings/acme/home?recordSection=overview"),
            ("/work-role?from=/holdings/acme/home", "/holdings/acme/home"),
            ("/work-role?%66rom=%2Fholdings%2Facme%2Fhome", "/holdings/acme/home"),
        ] {
            let entry = entry_for("acme", Some(raw.to_owned()));
            let Entry::Link(Link::RoleChoice(found)) = &entry else {
                panic!("legacy work-role link must open role choice: {raw}");
            };
            assert_eq!(found.company, "", "{raw}");
            assert_eq!(found.next, next, "{raw}");
        }
        for raw in [
            "/work-role",
            "/work-role?from=",
            "/work-role?other=%2Fholdings%2Facme%2Fhome",
            "/work-role?from=%2Fholdings%2Fother%2Fhome",
            "/work-role?from=%2Fholdings%2FACME%2Fhome",
            "/work-role?from=https%3A%2F%2Fevil.example%2Fhome",
            "/work-role?from=%2F%2Fevil.example%2Fhome",
            "/work-role?from=%2Fplatform%2Facme%2Fhome",
            "/work-role?from=%2Fholdings%2Facme%2F%2e%2e%2Fhome",
            "/work-role?from=%2Fholdings%2Facme%2Fhome%2F",
            "/work-role?from=%2Fholdings%2Facme%5Chome",
            "/work-role?from=/holdings/acme/%252fhome",
            "/work-role?from=/holdings/acme/%255chome",
            "/work-role?from=%2Fholdings%2Facme%2Fhome%20x",
            "/work-role?from=%2Fholdings%2Facme%2Fhome&from=%2Fholdings%2Facme%2Fhome",
            "/work-role?from=%zz",
            "/work-role/extra?from=%2Fholdings%2Facme%2Fhome",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some(format!("/work-role?from=%2Fholdings%2Facme%2F{}", "x".repeat(2000)))),
            Entry::Unavailable
        );
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn work_role_entry_for(slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("work_role_entry_for(slug, &raw)"));
        assert!(production.contains("fn work_role_from(slug: &str, encoded: &str) -> Option<String>"));
        assert!(production.contains("fn entry_for_holding_people_payroll(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_people_payroll(path, slug, &raw)"));
        assert!(production.contains("role.company.is_empty() || role.company == scope.context.company()"));
        assert!(production.contains("current_option(list, &company_key)"));
        assert!(production.contains("landing_path(&company_key, &next, &option.href)"));
        fn entry(user_id: Option<&str>, person_id: Option<&str>) -> AccessEntry {
            AccessEntry {
                id: "entry-1".to_owned(),
                kind: "person".to_owned(),
                label: "Ada".to_owned(),
                email: None,
                user_id: user_id.map(str::to_owned),
                person_id: person_id.map(str::to_owned),
                connection_id: None,
                external_id: None,
                source: "iam".to_owned(),
                status: "active".to_owned(),
                account: "active".to_owned(),
                sync: "synced".to_owned(),
                access_status: None,
                nodes: vec!["co-1".to_owned()],
            }
        }
        assert_eq!(
            person_id_for_user(&[entry(Some("user-1"), Some("person-1"))], "user-1"),
            Some("person-1".to_owned())
        );
        assert_eq!(
            person_id_for_user(
                &[
                    entry(Some("user-1"), Some("person-1")),
                    entry(Some("user-1"), Some("person-1")),
                    entry(Some("user-2"), Some("person-2")),
                    entry(None, Some("person-3")),
                ],
                "user-1"
            ),
            Some("person-1".to_owned())
        );
        assert_eq!(person_id_for_user(&[entry(Some("user-2"), Some("person-2"))], "user-1"), None);
        assert_eq!(person_id_for_user(&[entry(Some("user-1"), None)], "user-1"), None);
        assert_eq!(
            person_id_for_user(
                &[
                    entry(Some("user-1"), Some("person-1")),
                    entry(Some("user-1"), Some("person-2")),
                ],
                "user-1"
            ),
            None
        );
        assert_eq!(person_id_for_user(&[entry(Some("user-1"), Some("has space"))], "user-1"), None);
        assert_eq!(person_id_for_user(&[entry(Some("user-1"), Some(" person-1"))], "user-1"), None);
        assert_eq!(person_id_for_user(&[], "user-1"), None);
        assert!(production.contains("fn person_id_for_user(items: &[AccessEntry], user_id: &str) -> Option<String>"));
        assert!(production.contains("async fn resolve_person_id(port: &Arc<dyn PeoplePort>, id: &str) -> Option<String>"));
        assert!(production.contains("port.get_access_metadata().await"));
        assert!(production.contains(".list_access_entries(&meta.root, \"\", &cursor)"));
        assert!(!production.contains("list_access_entries(\"\", \"\", &cursor)"));
        assert!(production.contains("port.get_person(&person_id).await"));
    }

    fn run_future<T>(future: impl std::future::Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn resolve_entry(user_id: &str, person_id: &str) -> AccessEntry {
        AccessEntry {
            id: "entry-1".to_owned(),
            kind: "person".to_owned(),
            label: "Ada".to_owned(),
            email: None,
            user_id: Some(user_id.to_owned()),
            person_id: Some(person_id.to_owned()),
            connection_id: None,
            external_id: None,
            source: "iam".to_owned(),
            status: "active".to_owned(),
            account: "active".to_owned(),
            sync: "synced".to_owned(),
            access_status: None,
            nodes: vec!["company-1".to_owned()],
        }
    }

    struct ResolveFake {
        root: String,
        fail_meta: bool,
        nodes: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl PeoplePort for ResolveFake {
        fn list_people<'a>(&'a self) -> erpx_people_product_ui::port::Fut<'a, PersonPage> {
            Box::pin(async { Ok(PersonPage { items: Vec::new() }) })
        }

        fn get_person<'a>(
            &'a self,
            id: &'a str,
        ) -> erpx_people_product_ui::port::Fut<'a, Option<Person>> {
            let id = id.to_owned();
            Box::pin(async move {
                Ok(if id == "person-1" {
                    Some(Person {
                        id: id.clone(),
                        name: "Ada".to_owned(),
                        email: String::new(),
                        job_title: String::new(),
                        branch: String::new(),
                        state: String::new(),
                    })
                } else {
                    None
                })
            })
        }

        fn list_runs<'a>(&'a self) -> erpx_people_product_ui::port::Fut<'a, RunPage> {
            Box::pin(async { Ok(RunPage { items: Vec::new() }) })
        }

        fn get_run<'a>(
            &'a self,
            _id: &'a str,
        ) -> erpx_people_product_ui::port::Fut<'a, Option<Run>> {
            Box::pin(async { Ok(None) })
        }

        fn get_access_metadata<'a>(
            &'a self,
        ) -> erpx_people_product_ui::port::Fut<'a, erpx_people_product_ui::AccessMetadata> {
            let root = self.root.clone();
            let fail_meta = self.fail_meta;
            Box::pin(async move {
                if fail_meta {
                    return Err(PeopleError::Unavailable("denied metadata".to_owned()));
                }
                Ok(erpx_people_product_ui::AccessMetadata {
                    tree: Vec::new(),
                    root,
                    full_directory: false,
                    can_manage: false,
                    current_user_id: "user-1".to_owned(),
                    roles: Vec::new(),
                    scope_kind: "holding".to_owned(),
                    scope_node_id: None,
                })
            })
        }

        fn list_access_entries<'a>(
            &'a self,
            node: &'a str,
            _query: &'a str,
            cursor: &'a str,
        ) -> erpx_people_product_ui::port::Fut<'a, erpx_people_product_ui::AccessEntriesPage> {
            let node = node.to_owned();
            let cursor = cursor.to_owned();
            let nodes = self.nodes.clone();
            Box::pin(async move {
                nodes.lock().expect("nodes lock").push(node.clone());
                if node.trim().is_empty() {
                    return Err(PeopleError::Invalid("node is required".to_owned()));
                }
                Ok(match cursor.as_str() {
                    "" => erpx_people_product_ui::AccessEntriesPage {
                        items: vec![resolve_entry("user-2", "person-2")],
                        total: 2,
                        next_cursor: Some("cursor-2".to_owned()),
                    },
                    "cursor-2" => erpx_people_product_ui::AccessEntriesPage {
                        items: vec![resolve_entry("user-1", "person-1")],
                        total: 2,
                        next_cursor: None,
                    },
                    _ => {
                        return Err(PeopleError::Unavailable("bad cursor".to_owned()));
                    }
                })
            })
        }
    }

    #[test]
    fn resolve_person_id_uses_metadata_root_across_pages_and_fails_closed() {
        let nodes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let fake = ResolveFake {
            root: "company-1".to_owned(),
            fail_meta: false,
            nodes: Arc::clone(&nodes),
        };
        let port: Arc<dyn PeoplePort> = Arc::new(fake);
        assert_eq!(
            run_future(resolve_person_id(&port, "user-1")),
            Some("person-1".to_owned())
        );
        assert_eq!(
            *nodes.lock().expect("nodes lock"),
            vec!["company-1".to_owned(), "company-1".to_owned()]
        );
        let denied_nodes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let denied = ResolveFake {
            root: "company-1".to_owned(),
            fail_meta: true,
            nodes: Arc::clone(&denied_nodes),
        };
        let denied_port: Arc<dyn PeoplePort> = Arc::new(denied);
        assert_eq!(run_future(resolve_person_id(&denied_port, "user-1")), None);
        assert!(denied_nodes.lock().expect("nodes lock").is_empty());
    }

    #[test]
    fn standalone_section_route_opens_benefits_list_behind_existing_gates() {
        let route = crate::select::section_route(crate::select::Product::People, "benefits");
        assert_eq!(route.as_deref(), Some("/?product=benefits"));
        assert_eq!(
            super::entry_for("acme", route.clone()),
            super::Entry::List(super::Screen::Benefits)
        );
        assert_eq!(
            super::follow(
                &super::Entry::Nav,
                &super::entry_for("acme", route.clone())
            ),
            Some((super::Screen::Benefits, None))
        );
        assert_eq!(super::entry_for("", route), super::Entry::Nav);
        assert_eq!(
            crate::select::section_route(crate::select::Product::People, "people"),
            None
        );
        let source = include_str!("people.rs");
        assert!(source.contains("standalone_section_route(crate::select::Product::People)"));
    }

    #[test]
    fn holding_evaluation_list_route_opens_typed_list_screen_and_fails_closed() {
        assert_eq!(Screen::EvaluationList.key(), "people-evaluation-list");
        assert_eq!(Screen::EvaluationList.label(), "Evaluation list");
        assert_ne!(Screen::EvaluationList.key(), Screen::EvaluationGraph.key());
        assert_ne!(Screen::EvaluationList.key(), Screen::EvaluationCycles.key());
        assert_ne!(Screen::EvaluationList.label(), Screen::EvaluationGraph.label());
        assert_ne!(Screen::EvaluationList.key(), Screen::People.key());
        for raw in [
            "/holdings/acme/people-organization/people/evaluation",
            "/holdings/acme/people-organization/people/evaluation/table",
            "/holdings/acme/people-organization/people/evaluation/individual",
            "/holdings/acme/@record/people-organization/people/evaluation",
            "/holdings/acme/@record/people-organization/people/evaluation/table",
            "/holdings/acme/branches/main/people-organization/people/evaluation",
            "/holdings/acme/departments/ops/people-organization/people/evaluation/table",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/evaluation/individual",
            "/holdings/acme/branches/main/@record/people-organization/people/evaluation/table",
            "/holdings/acme/departments/ops/@record/people-organization/people/evaluation?recordSection=overview",
        ] {
            let list = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(list, Entry::List(Screen::EvaluationList), "{raw}");
            assert_eq!(follow(&Entry::Nav, &list), Some((Screen::EvaluationList, None)), "{raw}");
            assert_eq!(follow(&list, &list), None, "{raw}");
        }
        let list = entry_for("acme", Some("/holdings/acme/people-organization/people/evaluation".to_owned()));
        assert_eq!(follow(&list, &Entry::List(Screen::EvaluationGraph)), Some((Screen::EvaluationGraph, None)));
        assert_eq!(follow(&list, &Entry::List(Screen::EvaluationCycles)), Some((Screen::EvaluationCycles, None)));
        let root = entry_for("acme", Some("/people/acme".to_owned()));
        assert_eq!(follow(&list, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/acme/people-organization/people/evaluation?view=table",
            "/holdings/acme/people-organization/people/evaluation/table?view=table&year=2026",
            "/holdings/acme/people-organization/people/evaluation/individual?tab=pay",
            "/holdings/acme/people-organization/people/evaluation?recordSection=overview",
            "/holdings/acme/people-organization/people/evaluation/table?%72ecordSection=%6fverview",
        ] {
            assert!(evaluation_list_query_ok(raw), "{raw}");
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::List(Screen::EvaluationList), "{raw}");
        }
        for raw in [
            "/holdings/other/people-organization/people/evaluation",
            "/holdings/other/people-organization/people/evaluation/table",
            "/holdings/ACME/people-organization/people/evaluation/individual",
            "/holdings/acme/people-organization/people/evaluation/",
            "/holdings/acme/people-organization/people/evaluation/table/",
            "/holdings/acme/people-organization/people/evaluation/table/extra",
            "/holdings/acme/people-organization/people/evaluation/individual/extra",
            "/holdings/acme/people-organization/people/evaluation?recordSection=history",
            "/holdings/acme/people-organization/people/evaluation/table?%72ecordSection=history",
            "/holdings/acme/people-organization/people/evaluation/individual?section=",
            "/holdings/acme/people-organization/people/evaluation?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/evaluation",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/evaluation/table",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/evaluation",
            "/holdings/acme/foo/people-organization/people/evaluation/table",
            "/holdings/acme/branches/../people-organization/people/evaluation",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert!(!evaluation_list_query_ok("/holdings/acme/people-organization/people/evaluation?recordSection=history"));
        let criteria = entry_for("acme", Some("/holdings/acme/people-organization/people/evaluation/criteria".to_owned()));
        assert_eq!(criteria, Entry::List(Screen::EvaluationCriteria));
        assert_eq!(follow(&list, &criteria), Some((Screen::EvaluationCriteria, None)));
        assert_eq!(follow(&criteria, &criteria), None);
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/evaluation/cycles".to_owned())), Entry::List(Screen::EvaluationCycles));
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/evaluation/graph".to_owned())), Entry::List(Screen::EvaluationGraph));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn evaluation_list_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_evaluation_list(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("entry_for_holding_evaluation_list(path, slug, &raw)"));
        assert_eq!(production.matches("Entry::List(Screen::EvaluationList)").count(), 1);
        assert!(production.contains("EvaluationList(port.0, slug)"));
        assert_eq!(production.matches("EvaluationList(port.0, slug)").count(), 1);
        assert!(production.contains("people-evaluation-list"));
        assert!(production.contains("\"Evaluation list\""));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        let list_at = mount.find("EvaluationListView").expect("evaluation list view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < list_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_people_organization_route_opens_explorer_and_fails_closed() {
        for raw in [
            "/holdings/acme/people-organization/people/organization",
            "/holdings/acme/@record/people-organization/people/organization",
            "/holdings/acme/branches/main/people-organization/people/organization",
            "/holdings/acme/departments/ops/people-organization/people/organization",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/organization",
            "/holdings/acme/branches/main/@record/people-organization/people/organization?recordSection=overview",
        ] {
            let org = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(org, Entry::List(Screen::Explorer), "{raw}");
            assert_eq!(follow(&Entry::Nav, &org), Some((Screen::Explorer, None)), "{raw}");
            assert_eq!(follow(&org, &org), None, "{raw}");
        }
        for raw in [
            "/holdings/acme/people-organization/people/organization?view=internal",
            "/holdings/acme/people-organization/people/organization?recordSection=overview",
            "/holdings/acme/people-organization/people/organization?%72ecordSection=%6fverview",
        ] {
            assert!(organization_query_ok(raw), "{raw}");
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::List(Screen::Explorer), "{raw}");
        }
        for raw in [
            "/holdings/other/people-organization/people/organization",
            "/holdings/ACME/people-organization/people/organization",
            "/holdings/acme/people-organization/people/organization/",
            "/holdings/acme/people-organization/people/organization/extra",
            "/holdings/acme/people-organization/people/organization?recordSection=history",
            "/holdings/acme/people-organization/people/organization?recordSection=%zz",
            "/holdings/acme/people-organization/people/organization?recordSection=overview&section=overview",
            "/holdings/acme/branches//people-organization/people/organization",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/organization",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/organization",
            "/holdings/acme/foo/people-organization/people/organization",
            "/holdings/acme/branches/../people-organization/people/organization",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert!(!organization_query_ok("/holdings/acme/people-organization/people/organization?recordSection=history"));
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/organization/drafts".to_owned())), Entry::List(Screen::OrgDrafts));
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/roster".to_owned())), Entry::List(Screen::Roster));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn organization_query_ok(raw: &str) -> bool"));
        assert!(production.contains("fn entry_for_holding_organization(path: &str, slug: &str, raw: &str) -> Entry"));
        assert_eq!(production.matches("entry_for_holding_organization(path, slug, &raw)").count(), 1);
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        let explorer_at = mount.find("ExplorerView").expect("explorer view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < explorer_at);
    }

    #[test]
    fn holding_org_draft_record_and_review_routes_open_typed_screens() {
        assert_eq!(Screen::OrgDraftRecord.key(), "people-org-draft-record");
        assert_eq!(Screen::OrgDraftRecord.label(), "Organization draft");
        assert_ne!(Screen::OrgDraftRecord.key(), Screen::OrgDrafts.key());
        assert_ne!(Screen::OrgDraftRecord.label(), Screen::OrgDrafts.label());
        assert_eq!(org_draft_segment_id("draft-1"), Some("draft-1".to_owned()));
        assert_eq!(org_draft_segment_id("has space"), None);
        assert_eq!(org_draft_segment_id("%2e%2e"), None);
        let record = entry_for("acme", Some("/holdings/acme/people-organization/people/organization/drafts/draft-1".to_owned()));
        let want = Entry::Link(Link::OrgDraftRecord("draft-1".to_owned()));
        assert_eq!(record, want);
        assert_eq!(follow(&Entry::Nav, &record), Some((Screen::OrgDraftRecord, Some(Link::OrgDraftRecord("draft-1".to_owned())))));
        assert_eq!(follow(&Entry::List(Screen::OrgDrafts), &record), Some((Screen::OrgDraftRecord, Some(Link::OrgDraftRecord("draft-1".to_owned())))));
        assert_eq!(follow(&record, &Entry::List(Screen::OrgDrafts)), Some((Screen::OrgDrafts, None)));
        assert_eq!(follow(&record, &record), None);
        for raw in [
            "/holdings/acme/@record/people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/branches/main/people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/departments/ops/people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1?recordSection=overview",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1?%72ecordSection=%6fverview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
            assert_eq!(follow(&record, &entry_for("acme", Some(raw.to_owned()))), None, "{raw}");
        }
        for raw in [
            "/holdings/other/people-organization/people/organization/drafts/draft-1",
            "/holdings/ACME/people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/people-organization/people/organization/drafts/has space",
            "/holdings/acme/people-organization/people/organization/drafts/%2e%2e",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/extra",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1?recordSection=history",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1?recordSection=%zz",
            "/holdings/acme/branches//people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/foo/people-organization/people/organization/drafts/draft-1",
            "/holdings/acme/branches/../people-organization/people/organization/drafts/draft-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(entry_for("acme", Some(format!("/holdings/acme/people-organization/people/organization/drafts/{}", "x".repeat(181)))), Entry::Unavailable);
        assert_eq!(Screen::OrgDraftReview.key(), "people-org-draft-review");
        assert_eq!(Screen::OrgDraftReview.label(), "Organization draft review");
        assert_ne!(Screen::OrgDraftReview.key(), Screen::OrgDraftRecord.key());
        let review_want = Entry::Link(Link::OrgDraftReview("draft-1".to_owned()));
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/organization/drafts/draft-1/review".to_owned())), review_want);
        assert_eq!(entry_for("acme", Some("/holdings/acme/branches/main/people-organization/people/organization/drafts/draft-1/review".to_owned())), review_want);
        assert_eq!(entry_for("acme", Some("/holdings/acme/departments/ops/people-organization/people/organization/drafts/draft-1/review?recordSection=overview".to_owned())), review_want);
        assert_eq!(follow(&Entry::Nav, &review_want), Some((Screen::OrgDraftReview, Some(Link::OrgDraftReview("draft-1".to_owned())))));
        assert_eq!(follow(&record, &review_want), Some((Screen::OrgDraftReview, Some(Link::OrgDraftReview("draft-1".to_owned())))));
        assert_eq!(follow(&review_want, &record), Some((Screen::OrgDraftRecord, Some(Link::OrgDraftRecord("draft-1".to_owned())))));
        assert_eq!(follow(&review_want, &review_want), None);
        for raw in [
            "/holdings/other/people-organization/people/organization/drafts/draft-1/review",
            "/holdings/ACME/people-organization/people/organization/drafts/draft-1/review",
            "/holdings/acme/people-organization/people/organization/drafts/has space/review",
            "/holdings/acme/people-organization/people/organization/drafts/%2e%2e/review",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review/",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review/extra",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review?recordSection=history",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/review?recordSection=%zz",
            "/holdings/acme/people-organization/people/organization/drafts/draft-1/Review",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/organization/drafts".to_owned())), Entry::List(Screen::OrgDrafts));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn org_draft_segment_id(text: &str) -> Option<String>"));
        assert!(production.contains("Entry::Link(Link::OrgDraftRecord(id))"));
        assert_eq!(production.matches("Entry::Link(Link::OrgDraftRecord(id))").count(), 2);
        assert!(production.contains("OrgDraftRecord(port.0, slug, id)"));
        assert_eq!(production.matches("OrgDraftRecord(port.0, slug, id)").count(), 1);
        assert!(production.contains("Entry::Link(Link::OrgDraftRecord(_)) => Screen::OrgDraftRecord"));
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        let record_at = mount.find("OrgDraftRecordView").expect("org draft record view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < record_at);
        assert!(production.contains("Entry::Link(Link::OrgDraftReview(id))"));
        assert_eq!(production.matches("Entry::Link(Link::OrgDraftReview(id))").count(), 2);
        assert!(production.contains("OrgDraftReviewRecord(port.0, slug, id)"));
        assert_eq!(production.matches("OrgDraftReviewRecord(port.0, slug, id)").count(), 1);
        assert!(production.contains("Entry::Link(Link::OrgDraftReview(_)) => Screen::OrgDraftReview"));
        assert!(production.contains("\"review\""));
        let review_at = mount.find("OrgDraftReviewView").expect("org draft review view");
        assert!(entry_at < review_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn holding_people_directory_collections_route_open_explorer_and_fail_closed() {
        for section in ["overview", "people", "positions", "approvals"] {
            assert!(department_section_ok(section), "{section}");
        }
        for section in ["history", "changes", "", "Overview"] {
            assert!(!department_section_ok(section), "{section}");
        }
        for section in ["overview", "positions"] {
            assert!(unassigned_section_ok(section), "{section}");
        }
        for section in ["people", "history", "", "Overview"] {
            assert!(!unassigned_section_ok(section), "{section}");
        }
        assert_eq!(department_segment_id("dept-1"), Some("dept-1".to_owned()));
        assert_eq!(department_segment_id("%2e%2e"), None);
        assert_eq!(unassigned_segment_id("team-1"), Some("team-1".to_owned()));
        assert_eq!(unassigned_segment_id("has space"), None);
        for raw in [
            "/holdings/acme/people-organization/people/directory",
            "/holdings/acme/@record/people-organization/people/directory",
            "/holdings/acme/branches/main/people-organization/people/directory",
            "/holdings/acme/people-organization/people/directory?recordSection=overview",
            "/holdings/acme/people-organization/people/directory/current",
            "/holdings/acme/people-organization/people/directory/archived",
            "/holdings/acme/@record/people-organization/people/directory/archived",
            "/holdings/acme/departments/ops/people-organization/people/directory/current?recordSection=overview",
            "/holdings/acme/people-organization/people/directory/department",
            "/holdings/acme/people-organization/people/directory/department/dept-1",
            "/holdings/acme/people-organization/people/directory/department/dept-1/overview",
            "/holdings/acme/people-organization/people/directory/department/dept-1/people",
            "/holdings/acme/people-organization/people/directory/department/dept-1/positions",
            "/holdings/acme/people-organization/people/directory/department/dept-1/approvals",
            "/holdings/acme/branches/main/people-organization/people/directory/department/dept-1/people",
            "/holdings/acme/people-organization/people/directory/unassigned",
            "/holdings/acme/people-organization/people/directory/unassigned/team-1",
            "/holdings/acme/people-organization/people/directory/unassigned/team-1/overview",
            "/holdings/acme/people-organization/people/directory/unassigned/team-1/positions",
            "/holdings/acme/people-organization/people/directory/person",
            "/holdings/acme/@record/people-organization/people/directory/person",
            "/holdings/acme/branches/main/people-organization/people/directory/person",
        ] {
            let explorer = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(explorer, Entry::List(Screen::Explorer), "{raw}");
            assert_eq!(follow(&Entry::Nav, &explorer), Some((Screen::Explorer, None)), "{raw}");
            assert_eq!(follow(&explorer, &explorer), None, "{raw}");
        }
        let bare_person = entry_for("acme", Some("/holdings/acme/people-organization/people/directory/person/person-1".to_owned()));
        assert_eq!(bare_person, Entry::Link(Link::PersonExplorer("person-1".to_owned(), "profile")));
        assert_eq!(follow(&Entry::Nav, &bare_person), Some((Screen::PersonExplorer, Some(Link::PersonExplorer("person-1".to_owned(), "profile")))));
        for (raw, section) in [
            ("/holdings/acme/@record/people-organization/people/directory/person/person-1", "profile"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/profile", "profile"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/employment", "employment"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/compensation", "compensation"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/history", "history"),
            ("/holdings/acme/people-organization/people/directory/person/person-1/working-time", "working-time"),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Link(Link::PersonExplorer("person-1".to_owned(), section)), "{raw}");
        }
        for raw in [
            "/holdings/acme/people-organization/people/directory?recordSection=history",
            "/holdings/acme/people-organization/people/directory/current?recordSection=history",
            "/holdings/acme/people-organization/people/directory/archived?recordSection=%zz",
            "/holdings/acme/people-organization/people/directory/current/extra",
            "/holdings/acme/people-organization/people/directory/archived/",
            "/holdings/acme/people-organization/people/directory/department/dept-1/history",
            "/holdings/acme/people-organization/people/directory/department/dept-1/Overview",
            "/holdings/acme/people-organization/people/directory/department/dept-1/",
            "/holdings/acme/people-organization/people/directory/department/dept-1/people/extra",
            "/holdings/acme/people-organization/people/directory/department/has space",
            "/holdings/acme/people-organization/people/directory/department/%2e%2e",
            "/holdings/acme/people-organization/people/directory/unassigned/team-1/people",
            "/holdings/acme/people-organization/people/directory/unassigned/team-1/history",
            "/holdings/acme/people-organization/people/directory/unassigned/has space",
            "/holdings/acme/people-organization/people/directory/person/person-1?recordSection=work",
            "/holdings/acme/people-organization/people/directory/person?recordSection=history",
            "/holdings/other/people-organization/people/directory",
            "/holdings/other/people-organization/people/directory/person",
            "/holdings/other/people-organization/people/directory/current",
            "/holdings/other/people-organization/people/directory/department",
            "/holdings/other/people-organization/people/directory/unassigned",
            "/holdings/ACME/people-organization/people/directory/archived",
            "/holdings/acme/branches//people-organization/people/directory/department",
            "/holdings/acme/branches/main%2Fevil/people-organization/people/directory/unassigned",
            "/holdings/acme/departments/ops/branches/main/people-organization/people/directory/person",
            "/holdings/acme/foo/people-organization/people/directory/current",
            "/holdings/acme/branches/../people-organization/people/directory/archived",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert!(department_query_ok("/x?recordSection=overview"));
        assert!(!department_query_ok("/x?recordSection=history"));
        assert!(unassigned_query_ok("/x?recordSection=overview"));
        assert!(!unassigned_query_ok("/x?recordSection=history"));
        assert!(person_list_query_ok("/x?recordSection=overview"));
        assert!(!person_list_query_ok("/x?recordSection=history"));
        assert!(directory_index_query_ok("/x?recordSection=overview"));
        assert!(!directory_index_query_ok("/x?recordSection=history"));
        assert!(directory_status_query_ok("/x?recordSection=overview"));
        assert!(!directory_status_query_ok("/x?recordSection=history"));
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/directory/level".to_owned())), Entry::List(Screen::Explorer));
        assert_eq!(entry_for("acme", Some("/holdings/acme/people-organization/people/directory/person-1".to_owned())), Entry::Link(Link::Person("person-1".to_owned(), "profile")));
        let source = include_str!("people.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn entry_for_holding_directory_department(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("fn entry_for_holding_directory_unassigned(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("fn entry_for_holding_directory_person_list(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("fn entry_for_holding_directory_index(path: &str, slug: &str, raw: &str) -> Entry"));
        assert!(production.contains("fn entry_for_holding_directory_status(path: &str, slug: &str, raw: &str) -> Entry"));
        assert_eq!(production.matches("entry_for_holding_directory_department(path, slug, &raw)").count(), 1);
        assert_eq!(production.matches("entry_for_holding_directory_unassigned(path, slug, &raw)").count(), 1);
        assert_eq!(production.matches("entry_for_holding_directory_person_list(path, slug, &raw)").count(), 1);
        assert_eq!(production.matches("entry_for_holding_directory_index(path, slug, &raw)").count(), 1);
        assert_eq!(production.matches("entry_for_holding_directory_status(path, slug, &raw)").count(), 1);
        assert_eq!(production.matches("Entry::List(Screen::Explorer)").count(), 11);
        let start = source.find("pub fn PeopleStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpPeoplePort::new").expect("port");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        let explorer_at = mount.find("ExplorerView").expect("explorer view");
        assert!(gate_at < port_at && port_at < entry_at && entry_at < explorer_at);
    }
}
