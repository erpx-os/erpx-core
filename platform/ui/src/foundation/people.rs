use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{blocked_transport, client_transport, held_context, with_selector_header};

#[derive(Clone)]
pub(super) struct PeoplePort(pub(super) Arc<dyn erpx_people_product_ui::PeoplePort>);

impl PartialEq for PeoplePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_people_port(held: Option<erpx_client::Context>) -> PeoplePort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_people_product_ui::HttpPeoplePort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    PeoplePort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeopleScreen {
    Home,
    People,
    Person,
    NewPerson,
    PersonManage,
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
    OrgDrafts,
    OrgDraft,
    OrgMoves,
    OrgMove,
    Roster,
    Relationships,
    HireHandoffs,
    HireHandoff,
    Advances,
    Advance,
    Recoveries,
    Recovery,
    Evaluations,
    Evaluation,
    HrSettings,
    Retirement,
    MoveBatch,
    PayrollDashboard,
    PayrollSettings,
    PayrollPosting,
    Explorer,
    Company,
    CountryPacks,
    TimeEntries,
    LeaveAdmin,
    LifecycleOpen,
    LifecycleManage,
    HoldingTemplates,
    EvaluationGraph,
    Enrollments,
    BenefitPlan,
    Clearance,
    PayrollMonth,
    UsersAccessLanding,
    UsersAccessUsers,
    UsersAccessRoles,
    UsersAccessTeams,
    UsersAccessOrganizations,
    MoveReview,
    EngagementSetup,
    PayrollMappings,
}

fn people_id(text: &str) -> Option<String> {
    let id = text.trim();
    erpx_people_product_ui::record_id_ok(id).then(|| id.to_owned())
}

fn benefit_section(text: &str) -> Option<String> {
    let section = text.trim();
    erpx_people_product_ui::benefit_record_section_ok(section).then(|| {
        if section.is_empty() {
            "overview".to_owned()
        } else {
            section.to_owned()
        }
    })
}

#[cfg(test)]
#[test]
fn people_id_trims_and_rejects_blank_control_or_overlong_text() {
    assert_eq!(people_id("  person-1  "), Some("person-1".to_owned()));
    assert_eq!(people_id(""), None);
    assert_eq!(people_id("   "), None);
    assert_eq!(people_id("person\n1"), None);
    assert_eq!(people_id(&"x".repeat(200)), Some("x".repeat(200)));
    assert_eq!(people_id(&"x".repeat(201)), None);
}

fn company_section(text: &str) -> Option<String> {
    let section = text.trim();
    erpx_people_product_ui::screens::company_record_section_ok(section).then(|| {
        if section.is_empty() {
            "overview".to_owned()
        } else {
            section.to_owned()
        }
    })
}

#[cfg(test)]
#[test]
fn company_section_defaults_to_overview_and_rejects_unknown() {
    assert_eq!(company_section(""), Some("overview".to_owned()));
    assert_eq!(company_section(" overview "), Some("overview".to_owned()));
    assert_eq!(company_section("people"), Some("people".to_owned()));
    assert_eq!(company_section("positions"), Some("positions".to_owned()));
    assert_eq!(company_section("changes"), Some("changes".to_owned()));
    assert_eq!(company_section("settings"), Some("settings".to_owned()));
    assert_eq!(company_section("history"), None);
    assert_eq!(company_section("bogus"), None);
}

#[cfg(test)]
#[test]
fn benefit_section_defaults_to_overview_and_rejects_unknown() {
    assert_eq!(benefit_section(""), Some("overview".to_owned()));
    assert_eq!(benefit_section(" overview "), Some("overview".to_owned()));
    assert_eq!(benefit_section("bogus"), None);
    assert_eq!(benefit_section("tasks"), None);
}

#[component]
fn PplPeopleHomeView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PeopleHome(port.0, slug)
}

#[component]
fn PplPersonListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PersonList(port.0, slug)
}

#[component]
fn PplPersonRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::PersonRecord(port.0, slug, id)
}

#[component]
fn PplPersonCreateView(port: PeoplePort, created: Callback<()>) -> Element {
    erpx_people_product_ui::PersonCreate(port.0, created)
}

#[component]
fn PplPersonManageFormView(port: PeoplePort, id: String) -> Element {
    erpx_people_product_ui::PersonManageForm(port.0, id)
}

#[component]
fn PplRunListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RunList(port.0, slug)
}

#[component]
fn PplRunRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::RunRecord(port.0, slug, id)
}

#[component]
fn PplLeaveListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LeaveList(port.0, slug)
}

#[component]
fn PplOvertimeListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::OvertimeList(port.0, slug)
}

#[component]
fn PplPayslipListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayslipList(port.0, slug)
}

#[component]
fn PplRunPayslipListView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::RunPayslipList(port.0, slug, id)
}

#[component]
fn PplPayslipRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::PayslipRecord(port.0, slug, id)
}

#[component]
fn PplBenefitsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::BenefitsList(port.0, slug)
}

#[component]
fn PplMyBenefitsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::MyBenefitsList(port.0, slug)
}

#[component]
fn PplBenefitRecordSectionView(
    port: PeoplePort,
    slug: String,
    id: String,
    section: String,
) -> Element {
    erpx_people_product_ui::BenefitRecordSection(port.0, slug, id, section)
}

#[component]
fn PplOrgDraftListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::OrgDraftList(port.0, slug)
}

#[component]
fn PplOrgDraftRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::OrgDraftRecord(port.0, slug, id)
}

#[component]
fn PplOrgMoveListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::OrgMoveList(port.0, slug)
}

#[component]
fn PplOrgMoveRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::OrgMoveRecord(port.0, slug, id)
}

#[component]
fn PplRosterListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RosterList(port.0, slug)
}

#[component]
fn PplRelationshipsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RelationshipsList(port.0, slug)
}

#[component]
fn PplHireHandoffListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::HireHandoffList(port.0, slug)
}

#[component]
fn PplHireHandoffRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::HireHandoffRecord(port.0, slug, id)
}

#[component]
fn PplAdvanceListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::AdvanceList(port.0, slug)
}

#[component]
fn PplAdvanceRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::AdvanceRecord(port.0, slug, id)
}

#[component]
fn PplRecoveryListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RecoveryList(port.0, slug)
}

#[component]
fn PplRecoveryRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::RecoveryRecord(port.0, slug, id)
}

#[component]
fn PplEvaluationListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::EvaluationList(port.0, slug)
}

#[component]
fn PplEvaluationRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::EvaluationRecord(port.0, slug, id)
}

#[component]
fn PplHrSettingsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::HrSettingsList(port.0, slug)
}

#[component]
fn PplRetirementListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RetirementList(port.0, slug)
}

#[component]
fn PplMoveBatchReviewView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::MoveBatchReview(port.0, slug)
}

#[component]
fn PplPayrollDashboardView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollDashboard(port.0, slug)
}

#[component]
fn PplPayrollSettingsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollSettings(port.0, slug)
}

#[component]
fn PplPayrollPostingView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollPosting(port.0, slug)
}

#[component]
fn PplExplorerListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::ExplorerList(port.0, slug)
}

#[component]
fn PplCompanyRecordView(port: PeoplePort, slug: String, id: String, section: String) -> Element {
    erpx_people_product_ui::CompanyRecord(port.0, slug, id, section)
}

#[component]
fn PplCountryPacksListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::CountryPacksList(port.0, slug)
}

#[component]
fn PplTimeEntriesView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::TimeEntries(port.0, slug)
}

#[component]
fn PplLeaveAdminView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LeaveAdmin(port.0, slug)
}

#[component]
fn PplLifecycleOpenView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LifecycleOpen(port.0, slug)
}

#[component]
fn PplLifecycleManageView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LifecycleManage(port.0, slug)
}

#[component]
fn PplHoldingTemplatesListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::HoldingTemplatesList(port.0, slug)
}

#[component]
fn PplEvaluationGraphView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::EvaluationGraph(port.0, slug)
}

#[component]
fn PplBenefitsEnrollmentsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::BenefitsEnrollmentsList(port.0, slug)
}

#[component]
fn PplBenefitPlanRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::BenefitPlanRecord(port.0, slug, id)
}

#[component]
fn PplClearanceRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::ClearanceRecord(port.0, slug, id)
}

#[component]
fn PplPayrollMonthRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::PayrollMonthRecord(port.0, slug, id)
}

#[component]
fn PplUsersAccessLandingView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessLanding(port.0, slug)
}

#[component]
fn PplUsersAccessUsersView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessUsers(port.0, slug)
}

#[component]
fn PplUsersAccessRolesView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessRoles(port.0, slug)
}

#[component]
fn PplUsersAccessTeamsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessTeams(port.0, slug)
}

#[component]
fn PplUsersAccessOrganizationsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessOrganizations(port.0, slug)
}

#[component]
fn PplMoveReviewView(port: PeoplePort, slug: String, kind: String, id: String, target_kind: String, target_id: String) -> Element {
    erpx_people_product_ui::MoveReview(port.0, slug, kind, id, target_kind, target_id)
}

#[component]
fn PplEngagementSetupView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::EngagementSetup(port.0, slug)
}

#[component]
fn PplPayrollMappingsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollMappings(port.0, slug)
}

#[component]
pub(super) fn PeoplePanel(port: PeoplePort, slug: String) -> Element {
    let mut screen = use_signal(|| PeopleScreen::Home);
    let mut person_text = use_signal(String::new);
    let mut person_id = use_signal(|| None::<String>);
    let mut manage_text = use_signal(String::new);
    let mut manage_id = use_signal(|| None::<String>);
    let mut run_text = use_signal(String::new);
    let mut run_id = use_signal(|| None::<String>);
    let mut run_payslips_text = use_signal(String::new);
    let mut run_payslips_id = use_signal(|| None::<String>);
    let mut payslip_text = use_signal(String::new);
    let mut payslip_id = use_signal(|| None::<String>);
    let mut benefit_text = use_signal(String::new);
    let mut benefit_id = use_signal(|| None::<String>);
    let mut benefit_section_text = use_signal(String::new);
    let mut benefit_section_pick = use_signal(|| None::<String>);
    let mut company_text = use_signal(String::new);
    let mut company_id = use_signal(|| None::<String>);
    let mut company_section_text = use_signal(String::new);
    let mut company_section_pick = use_signal(|| None::<String>);
    let mut org_draft_text = use_signal(String::new);
    let mut org_draft_id = use_signal(|| None::<String>);
    let mut org_move_text = use_signal(String::new);
    let mut org_move_id = use_signal(|| None::<String>);
    let mut hire_text = use_signal(String::new);
    let mut hire_id = use_signal(|| None::<String>);
    let mut advance_text = use_signal(String::new);
    let mut advance_id = use_signal(|| None::<String>);
    let mut recovery_text = use_signal(String::new);
    let mut recovery_id = use_signal(|| None::<String>);
    let mut evaluation_text = use_signal(String::new);
    let mut evaluation_id = use_signal(|| None::<String>);
    let mut benefit_plan_text = use_signal(String::new);
    let mut benefit_plan_id = use_signal(|| None::<String>);
    let mut clearance_text = use_signal(String::new);
    let mut clearance_id = use_signal(|| None::<String>);
    let mut payroll_month_text = use_signal(String::new);
    let mut payroll_month_id = use_signal(|| None::<String>);
    let mut move_kind_text = use_signal(String::new);
    let mut move_id_text = use_signal(String::new);
    let mut move_target_kind_text = use_signal(String::new);
    let mut move_target_id_text = use_signal(String::new);
    let mut move_held = use_signal(|| None::<(String, String, String, String)>);
    let created = Callback::new(move |_: ()| screen.set(PeopleScreen::People));
    let now = *screen.read();
    let person_value = person_text.read().clone();
    let manage_value = manage_text.read().clone();
    let run_value = run_text.read().clone();
    let run_payslips_value = run_payslips_text.read().clone();
    let payslip_value = payslip_text.read().clone();
    let benefit_value = benefit_text.read().clone();
    let benefit_section_value = benefit_section_text.read().clone();
    let benefit_section_picked = benefit_section_pick.read().clone();
    let company_value = company_text.read().clone();
    let company_section_value = company_section_text.read().clone();
    let company_section_picked = company_section_pick.read().clone();
    let org_draft_value = org_draft_text.read().clone();
    let org_move_value = org_move_text.read().clone();
    let hire_value = hire_text.read().clone();
    let advance_value = advance_text.read().clone();
    let recovery_value = recovery_text.read().clone();
    let evaluation_value = evaluation_text.read().clone();
    let benefit_plan_value = benefit_plan_text.read().clone();
    let clearance_value = clearance_text.read().clone();
    let payroll_month_value = payroll_month_text.read().clone();
    let move_kind_value = move_kind_text.read().clone();
    let move_id_value = move_id_text.read().clone();
    let move_target_kind_value = move_target_kind_text.read().clone();
    let move_target_id_value = move_target_id_text.read().clone();
    let person = person_id.read().clone();
    let manage = manage_id.read().clone();
    let run = run_id.read().clone();
    let run_payslips = run_payslips_id.read().clone();
    let payslip = payslip_id.read().clone();
    let benefit = benefit_id.read().clone();
    let company = company_id.read().clone();
    let org_draft = org_draft_id.read().clone();
    let org_move = org_move_id.read().clone();
    let hire = hire_id.read().clone();
    let advance = advance_id.read().clone();
    let recovery = recovery_id.read().clone();
    let evaluation = evaluation_id.read().clone();
    let benefit_plan = benefit_plan_id.read().clone();
    let clearance = clearance_id.read().clone();
    let payroll_month = payroll_month_id.read().clone();
    let move_review = move_held.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "People",
            nav { class: "fx-tiles", aria_label: "People screens",
                button {
                    class: if now == PeopleScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Home { "true" } else { "false" },
                    aria_label: "Open people home",
                    onclick: move |_| screen.set(PeopleScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::People { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::People { "true" } else { "false" },
                    aria_label: "Open people",
                    onclick: move |_| screen.set(PeopleScreen::People),
                    span { class: "fx-tile-label", "People" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Person { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Person { "true" } else { "false" },
                    aria_label: "Open person",
                    onclick: move |_| screen.set(PeopleScreen::Person),
                    span { class: "fx-tile-label", "Person" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::NewPerson { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::NewPerson { "true" } else { "false" },
                    aria_label: "Open new person",
                    onclick: move |_| screen.set(PeopleScreen::NewPerson),
                    span { class: "fx-tile-label", "New person" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::PersonManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PersonManage { "true" } else { "false" },
                    aria_label: "Open manage person",
                    onclick: move |_| screen.set(PeopleScreen::PersonManage),
                    span { class: "fx-tile-label", "Manage person" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Runs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Runs { "true" } else { "false" },
                    aria_label: "Open payroll runs",
                    onclick: move |_| screen.set(PeopleScreen::Runs),
                    span { class: "fx-tile-label", "Payroll runs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Run { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Run { "true" } else { "false" },
                    aria_label: "Open payroll run",
                    onclick: move |_| screen.set(PeopleScreen::Run),
                    span { class: "fx-tile-label", "Payroll run" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Leave { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Leave { "true" } else { "false" },
                    aria_label: "Open leave",
                    onclick: move |_| screen.set(PeopleScreen::Leave),
                    span { class: "fx-tile-label", "Leave" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Overtime { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Overtime { "true" } else { "false" },
                    aria_label: "Open overtime",
                    onclick: move |_| screen.set(PeopleScreen::Overtime),
                    span { class: "fx-tile-label", "Overtime" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Payslips { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Payslips { "true" } else { "false" },
                    aria_label: "Open payslips",
                    onclick: move |_| screen.set(PeopleScreen::Payslips),
                    span { class: "fx-tile-label", "Payslips" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::RunPayslips { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::RunPayslips { "true" } else { "false" },
                    aria_label: "Open run payslips",
                    onclick: move |_| screen.set(PeopleScreen::RunPayslips),
                    span { class: "fx-tile-label", "Run payslips" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Payslip { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Payslip { "true" } else { "false" },
                    aria_label: "Open payslip",
                    onclick: move |_| screen.set(PeopleScreen::Payslip),
                    span { class: "fx-tile-label", "Payslip" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Benefits { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Benefits { "true" } else { "false" },
                    aria_label: "Open benefits",
                    onclick: move |_| screen.set(PeopleScreen::Benefits),
                    span { class: "fx-tile-label", "Benefits" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::MyBenefits { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::MyBenefits { "true" } else { "false" },
                    aria_label: "Open my benefits",
                    onclick: move |_| screen.set(PeopleScreen::MyBenefits),
                    span { class: "fx-tile-label", "My benefits" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Benefit { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Benefit { "true" } else { "false" },
                    aria_label: "Open benefit",
                    onclick: move |_| screen.set(PeopleScreen::Benefit),
                    span { class: "fx-tile-label", "Benefit" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::OrgDrafts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgDrafts { "true" } else { "false" },
                    aria_label: "Open org drafts",
                    onclick: move |_| screen.set(PeopleScreen::OrgDrafts),
                    span { class: "fx-tile-label", "Org drafts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::OrgDraft { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgDraft { "true" } else { "false" },
                    aria_label: "Open org draft",
                    onclick: move |_| screen.set(PeopleScreen::OrgDraft),
                    span { class: "fx-tile-label", "Org draft" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::OrgMoves { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgMoves { "true" } else { "false" },
                    aria_label: "Open org moves",
                    onclick: move |_| screen.set(PeopleScreen::OrgMoves),
                    span { class: "fx-tile-label", "Org moves" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::OrgMove { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgMove { "true" } else { "false" },
                    aria_label: "Open org move",
                    onclick: move |_| screen.set(PeopleScreen::OrgMove),
                    span { class: "fx-tile-label", "Org move" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Roster { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Roster { "true" } else { "false" },
                    aria_label: "Open roster",
                    onclick: move |_| screen.set(PeopleScreen::Roster),
                    span { class: "fx-tile-label", "Roster" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Relationships { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Relationships { "true" } else { "false" },
                    aria_label: "Open relationships",
                    onclick: move |_| screen.set(PeopleScreen::Relationships),
                    span { class: "fx-tile-label", "Relationships" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::HireHandoffs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HireHandoffs { "true" } else { "false" },
                    aria_label: "Open hire handoffs",
                    onclick: move |_| screen.set(PeopleScreen::HireHandoffs),
                    span { class: "fx-tile-label", "Hire handoffs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::HireHandoff { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HireHandoff { "true" } else { "false" },
                    aria_label: "Open hire handoff",
                    onclick: move |_| screen.set(PeopleScreen::HireHandoff),
                    span { class: "fx-tile-label", "Hire handoff" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Advances { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Advances { "true" } else { "false" },
                    aria_label: "Open advances",
                    onclick: move |_| screen.set(PeopleScreen::Advances),
                    span { class: "fx-tile-label", "Advances" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Advance { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Advance { "true" } else { "false" },
                    aria_label: "Open advance",
                    onclick: move |_| screen.set(PeopleScreen::Advance),
                    span { class: "fx-tile-label", "Advance" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Recoveries { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Recoveries { "true" } else { "false" },
                    aria_label: "Open recoveries",
                    onclick: move |_| screen.set(PeopleScreen::Recoveries),
                    span { class: "fx-tile-label", "Recoveries" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Recovery { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Recovery { "true" } else { "false" },
                    aria_label: "Open recovery",
                    onclick: move |_| screen.set(PeopleScreen::Recovery),
                    span { class: "fx-tile-label", "Recovery" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Evaluations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Evaluations { "true" } else { "false" },
                    aria_label: "Open evaluations",
                    onclick: move |_| screen.set(PeopleScreen::Evaluations),
                    span { class: "fx-tile-label", "Evaluations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Evaluation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Evaluation { "true" } else { "false" },
                    aria_label: "Open evaluation",
                    onclick: move |_| screen.set(PeopleScreen::Evaluation),
                    span { class: "fx-tile-label", "Evaluation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::HrSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HrSettings { "true" } else { "false" },
                    aria_label: "Open HR settings",
                    onclick: move |_| screen.set(PeopleScreen::HrSettings),
                    span { class: "fx-tile-label", "HR settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Retirement { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Retirement { "true" } else { "false" },
                    aria_label: "Open retirement",
                    onclick: move |_| screen.set(PeopleScreen::Retirement),
                    span { class: "fx-tile-label", "Retirement" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::MoveBatch { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::MoveBatch { "true" } else { "false" },
                    aria_label: "Open move batch",
                    onclick: move |_| screen.set(PeopleScreen::MoveBatch),
                    span { class: "fx-tile-label", "Move batch" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::PayrollDashboard { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollDashboard { "true" } else { "false" },
                    aria_label: "Open payroll dashboard",
                    onclick: move |_| screen.set(PeopleScreen::PayrollDashboard),
                    span { class: "fx-tile-label", "Payroll dashboard" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::PayrollSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollSettings { "true" } else { "false" },
                    aria_label: "Open payroll settings",
                    onclick: move |_| screen.set(PeopleScreen::PayrollSettings),
                    span { class: "fx-tile-label", "Payroll settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::PayrollPosting { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollPosting { "true" } else { "false" },
                    aria_label: "Open payroll posting",
                    onclick: move |_| screen.set(PeopleScreen::PayrollPosting),
                    span { class: "fx-tile-label", "Payroll posting" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Explorer { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Explorer { "true" } else { "false" },
                    aria_label: "Open explorer",
                    onclick: move |_| screen.set(PeopleScreen::Explorer),
                    span { class: "fx-tile-label", "Explorer" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Company { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Company { "true" } else { "false" },
                    aria_label: "Open company",
                    onclick: move |_| screen.set(PeopleScreen::Company),
                    span { class: "fx-tile-label", "Company" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::CountryPacks { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::CountryPacks { "true" } else { "false" },
                    aria_label: "Open country packs",
                    onclick: move |_| screen.set(PeopleScreen::CountryPacks),
                    span { class: "fx-tile-label", "Country packs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::TimeEntries { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::TimeEntries { "true" } else { "false" },
                    aria_label: "Open time entries",
                    onclick: move |_| screen.set(PeopleScreen::TimeEntries),
                    span { class: "fx-tile-label", "Time entries" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::LeaveAdmin { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::LeaveAdmin { "true" } else { "false" },
                    aria_label: "Open leave admin",
                    onclick: move |_| screen.set(PeopleScreen::LeaveAdmin),
                    span { class: "fx-tile-label", "Leave admin" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::LifecycleOpen { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::LifecycleOpen { "true" } else { "false" },
                    aria_label: "Open open lifecycle",
                    onclick: move |_| screen.set(PeopleScreen::LifecycleOpen),
                    span { class: "fx-tile-label", "Open lifecycle" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::LifecycleManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::LifecycleManage { "true" } else { "false" },
                    aria_label: "Open manage lifecycle",
                    onclick: move |_| screen.set(PeopleScreen::LifecycleManage),
                    span { class: "fx-tile-label", "Manage lifecycle" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::HoldingTemplates { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HoldingTemplates { "true" } else { "false" },
                    aria_label: "Open holding templates",
                    onclick: move |_| screen.set(PeopleScreen::HoldingTemplates),
                    span { class: "fx-tile-label", "Holding templates" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::EvaluationGraph { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::EvaluationGraph { "true" } else { "false" },
                    aria_label: "Open evaluation graph",
                    onclick: move |_| screen.set(PeopleScreen::EvaluationGraph),
                    span { class: "fx-tile-label", "Evaluation graph" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Enrollments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Enrollments { "true" } else { "false" },
                    aria_label: "Open enrollments",
                    onclick: move |_| screen.set(PeopleScreen::Enrollments),
                    span { class: "fx-tile-label", "Enrollments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::BenefitPlan { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::BenefitPlan { "true" } else { "false" },
                    aria_label: "Open benefit plan",
                    onclick: move |_| screen.set(PeopleScreen::BenefitPlan),
                    span { class: "fx-tile-label", "Benefit plan" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::Clearance { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Clearance { "true" } else { "false" },
                    aria_label: "Open clearance",
                    onclick: move |_| screen.set(PeopleScreen::Clearance),
                    span { class: "fx-tile-label", "Clearance" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::PayrollMonth { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollMonth { "true" } else { "false" },
                    aria_label: "Open payroll month",
                    onclick: move |_| screen.set(PeopleScreen::PayrollMonth),
                    span { class: "fx-tile-label", "Payroll month" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessLanding { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessLanding { "true" } else { "false" },
                    aria_label: "Open access landing",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessLanding),
                    span { class: "fx-tile-label", "Access landing" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessUsers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessUsers { "true" } else { "false" },
                    aria_label: "Open access users",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessUsers),
                    span { class: "fx-tile-label", "Access users" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessRoles { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessRoles { "true" } else { "false" },
                    aria_label: "Open access roles",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessRoles),
                    span { class: "fx-tile-label", "Access roles" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessTeams { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessTeams { "true" } else { "false" },
                    aria_label: "Open access teams",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessTeams),
                    span { class: "fx-tile-label", "Access teams" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessOrganizations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessOrganizations { "true" } else { "false" },
                    aria_label: "Open access organizations",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessOrganizations),
                    span { class: "fx-tile-label", "Access organizations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::MoveReview { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::MoveReview { "true" } else { "false" },
                    aria_label: "Open move review",
                    onclick: move |_| screen.set(PeopleScreen::MoveReview),
                    span { class: "fx-tile-label", "Move review" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::EngagementSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::EngagementSetup { "true" } else { "false" },
                    aria_label: "Open engagement setup",
                    onclick: move |_| screen.set(PeopleScreen::EngagementSetup),
                    span { class: "fx-tile-label", "Engagement setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PeopleScreen::PayrollMappings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollMappings { "true" } else { "false" },
                    aria_label: "Open payroll mappings",
                    onclick: move |_| screen.set(PeopleScreen::PayrollMappings),
                    span { class: "fx-tile-label", "Payroll mappings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                PeopleScreen::Home => rsx! {
                    PplPeopleHomeView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::People => rsx! {
                    PplPersonListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Person => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{person_value}",
                            placeholder: "Person ID",
                            aria_label: "Person ID",
                            oninput: move |evt| person_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&person_value).is_none(),
                            onclick: move |_| person_id.set(people_id(&person_text.read())),
                            "Open person"
                        }
                    }
                    if let Some(id) = &person {
                        div { key: "people-person-{id}",
                            PplPersonRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a person ID to open the person." }
                    }
                },
                PeopleScreen::NewPerson => rsx! {
                    PplPersonCreateView { port: port.clone(), created: created }
                },
                PeopleScreen::PersonManage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{manage_value}",
                            placeholder: "Person ID",
                            aria_label: "Person ID",
                            oninput: move |evt| manage_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&manage_value).is_none(),
                            onclick: move |_| manage_id.set(people_id(&manage_text.read())),
                            "Open manage form"
                        }
                    }
                    if let Some(id) = &manage {
                        div { key: "people-manage-{id}",
                            PplPersonManageFormView { port: port.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a person ID to open the manage form." }
                    }
                },
                PeopleScreen::Runs => rsx! {
                    PplRunListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Run => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{run_value}",
                            placeholder: "Run ID",
                            aria_label: "Run ID",
                            oninput: move |evt| run_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&run_value).is_none(),
                            onclick: move |_| run_id.set(people_id(&run_text.read())),
                            "Open payroll run"
                        }
                    }
                    if let Some(id) = &run {
                        div { key: "people-run-{id}",
                            PplRunRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a run ID to open the payroll run." }
                    }
                },
                PeopleScreen::Leave => rsx! {
                    PplLeaveListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Overtime => rsx! {
                    PplOvertimeListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Payslips => rsx! {
                    PplPayslipListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::RunPayslips => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{run_payslips_value}",
                            placeholder: "Run ID",
                            aria_label: "Run ID",
                            oninput: move |evt| run_payslips_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&run_payslips_value).is_none(),
                            onclick: move |_| run_payslips_id.set(people_id(&run_payslips_text.read())),
                            "Open run payslips"
                        }
                    }
                    if let Some(id) = &run_payslips {
                        div { key: "people-run-payslips-{id}",
                            PplRunPayslipListView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a run ID to open the run payslips." }
                    }
                },
                PeopleScreen::Payslip => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{payslip_value}",
                            placeholder: "Payslip ID",
                            aria_label: "Payslip ID",
                            oninput: move |evt| payslip_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&payslip_value).is_none(),
                            onclick: move |_| payslip_id.set(people_id(&payslip_text.read())),
                            "Open payslip"
                        }
                    }
                    if let Some(id) = &payslip {
                        div { key: "people-payslip-{id}",
                            PplPayslipRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a payslip ID to open the payslip." }
                    }
                },
                PeopleScreen::Benefits => rsx! {
                    PplBenefitsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::MyBenefits => rsx! {
                    PplMyBenefitsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Benefit => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{benefit_value}",
                            placeholder: "Benefit election ID",
                            aria_label: "Benefit election ID",
                            oninput: move |evt| benefit_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{benefit_section_value}",
                            placeholder: "Section (leave blank for overview)",
                            aria_label: "Benefit section",
                            oninput: move |evt| benefit_section_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&benefit_value).is_none(),
                            onclick: move |_| {
                                benefit_id.set(people_id(&benefit_text.read()));
                                benefit_section_pick.set(benefit_section(&benefit_section_text.read()));
                            },
                            "Open benefit"
                        }
                    }
                    if let (Some(id), Some(section)) = (&benefit, &benefit_section_picked) {
                        div { key: "people-benefit-{section}-{id}",
                            PplBenefitRecordSectionView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: section.clone() }
                        }
                    } else if benefit.is_some() {
                        p { class: "fx-muted", "Enter a supported benefit section: overview, or leave it blank." }
                    } else {
                        p { class: "fx-muted", "Enter a benefit election ID to open the benefit." }
                    }
                },
                PeopleScreen::OrgDrafts => rsx! {
                    PplOrgDraftListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::OrgDraft => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{org_draft_value}",
                            placeholder: "Draft ID",
                            aria_label: "Draft ID",
                            oninput: move |evt| org_draft_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&org_draft_value).is_none(),
                            onclick: move |_| org_draft_id.set(people_id(&org_draft_text.read())),
                            "Open org draft"
                        }
                    }
                    if let Some(id) = &org_draft {
                        div { key: "people-org-draft-{id}",
                            PplOrgDraftRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a draft ID to open the org draft." }
                    }
                },
                PeopleScreen::OrgMoves => rsx! {
                    PplOrgMoveListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::OrgMove => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{org_move_value}",
                            placeholder: "Move ID",
                            aria_label: "Move ID",
                            oninput: move |evt| org_move_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&org_move_value).is_none(),
                            onclick: move |_| org_move_id.set(people_id(&org_move_text.read())),
                            "Open org move"
                        }
                    }
                    if let Some(id) = &org_move {
                        div { key: "people-org-move-{id}",
                            PplOrgMoveRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a move ID to open the org move." }
                    }
                },
                PeopleScreen::Roster => rsx! {
                    PplRosterListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Relationships => rsx! {
                    PplRelationshipsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::HireHandoffs => rsx! {
                    PplHireHandoffListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::HireHandoff => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hire_value}",
                            placeholder: "Handoff ID",
                            aria_label: "Handoff ID",
                            oninput: move |evt| hire_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&hire_value).is_none(),
                            onclick: move |_| hire_id.set(people_id(&hire_text.read())),
                            "Open hire handoff"
                        }
                    }
                    if let Some(id) = &hire {
                        div { key: "people-hire-handoff-{id}",
                            PplHireHandoffRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a handoff ID to open the hire handoff." }
                    }
                },
                PeopleScreen::Advances => rsx! {
                    PplAdvanceListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Advance => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{advance_value}",
                            placeholder: "Advance ID",
                            aria_label: "Advance ID",
                            oninput: move |evt| advance_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&advance_value).is_none(),
                            onclick: move |_| advance_id.set(people_id(&advance_text.read())),
                            "Open advance"
                        }
                    }
                    if let Some(id) = &advance {
                        div { key: "people-advance-{id}",
                            PplAdvanceRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an advance ID to open the advance." }
                    }
                },
                PeopleScreen::Recoveries => rsx! {
                    PplRecoveryListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Recovery => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{recovery_value}",
                            placeholder: "Recovery ID",
                            aria_label: "Recovery ID",
                            oninput: move |evt| recovery_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&recovery_value).is_none(),
                            onclick: move |_| recovery_id.set(people_id(&recovery_text.read())),
                            "Open recovery"
                        }
                    }
                    if let Some(id) = &recovery {
                        div { key: "people-recovery-{id}",
                            PplRecoveryRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a recovery ID to open the recovery." }
                    }
                },
                PeopleScreen::Evaluations => rsx! {
                    PplEvaluationListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Evaluation => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{evaluation_value}",
                            placeholder: "Evaluation ID",
                            aria_label: "Evaluation ID",
                            oninput: move |evt| evaluation_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&evaluation_value).is_none(),
                            onclick: move |_| evaluation_id.set(people_id(&evaluation_text.read())),
                            "Open evaluation"
                        }
                    }
                    if let Some(id) = &evaluation {
                        div { key: "people-evaluation-{id}",
                            PplEvaluationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an evaluation ID to open the evaluation." }
                    }
                },
                PeopleScreen::HrSettings => rsx! {
                    PplHrSettingsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Retirement => rsx! {
                    PplRetirementListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::MoveBatch => rsx! {
                    PplMoveBatchReviewView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollDashboard => rsx! {
                    PplPayrollDashboardView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollSettings => rsx! {
                    PplPayrollSettingsView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollPosting => rsx! {
                    PplPayrollPostingView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Explorer => rsx! {
                    PplExplorerListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Company => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{company_value}",
                            placeholder: "Company ID",
                            aria_label: "Company ID",
                            oninput: move |evt| company_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{company_section_value}",
                            placeholder: "Section (leave blank for overview)",
                            aria_label: "Company section",
                            oninput: move |evt| company_section_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&company_value).is_none(),
                            onclick: move |_| {
                                company_id.set(people_id(&company_text.read()));
                                company_section_pick.set(company_section(&company_section_text.read()));
                            },
                            "Open company"
                        }
                    }
                    if let (Some(id), Some(section)) = (&company, &company_section_picked) {
                        div { key: "people-company-{section}-{id}",
                            PplCompanyRecordView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: section.clone() }
                        }
                    } else if company.is_some() {
                        p { class: "fx-muted", "Enter a supported company section: overview, people, positions, changes, settings, or leave it blank." }
                    } else {
                        p { class: "fx-muted", "Enter a company ID to open the company." }
                    }
                },
                PeopleScreen::CountryPacks => rsx! {
                    PplCountryPacksListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::TimeEntries => rsx! {
                    PplTimeEntriesView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::LeaveAdmin => rsx! {
                    PplLeaveAdminView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::LifecycleOpen => rsx! {
                    PplLifecycleOpenView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::LifecycleManage => rsx! {
                    PplLifecycleManageView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::HoldingTemplates => rsx! {
                    PplHoldingTemplatesListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::EvaluationGraph => rsx! {
                    PplEvaluationGraphView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Enrollments => rsx! {
                    PplBenefitsEnrollmentsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::BenefitPlan => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{benefit_plan_value}",
                            placeholder: "Benefit plan ID",
                            aria_label: "Benefit plan ID",
                            oninput: move |evt| benefit_plan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&benefit_plan_value).is_none(),
                            onclick: move |_| benefit_plan_id.set(people_id(&benefit_plan_text.read())),
                            "Open benefit plan"
                        }
                    }
                    if let Some(id) = &benefit_plan {
                        div { key: "people-benefit-plan-{id}",
                            PplBenefitPlanRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a benefit plan ID to open the benefit plan." }
                    }
                },
                PeopleScreen::Clearance => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{clearance_value}",
                            placeholder: "Clearance ID",
                            aria_label: "Clearance ID",
                            oninput: move |evt| clearance_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&clearance_value).is_none(),
                            onclick: move |_| clearance_id.set(people_id(&clearance_text.read())),
                            "Open clearance"
                        }
                    }
                    if let Some(id) = &clearance {
                        div { key: "people-clearance-{id}",
                            PplClearanceRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a clearance ID to open the clearance." }
                    }
                },
                PeopleScreen::PayrollMonth => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{payroll_month_value}",
                            placeholder: "Payroll month (YYYY-MM)",
                            aria_label: "Payroll month",
                            oninput: move |evt| payroll_month_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&payroll_month_value).is_none() || !erpx_people_product_ui::payroll_month_ok(payroll_month_value.trim()),
                            onclick: move |_| payroll_month_id.set(people_id(&payroll_month_text.read()).filter(|id| erpx_people_product_ui::payroll_month_ok(id.as_str()))),
                            "Open payroll month"
                        }
                    }
                    if let Some(id) = &payroll_month {
                        div { key: "people-payroll-month-{id}",
                            PplPayrollMonthRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a payroll month (YYYY-MM) to open the payroll month." }
                    }
                },
                PeopleScreen::UsersAccessLanding => rsx! {
                    PplUsersAccessLandingView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::UsersAccessUsers => rsx! {
                    PplUsersAccessUsersView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::UsersAccessRoles => rsx! {
                    PplUsersAccessRolesView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::UsersAccessTeams => rsx! {
                    PplUsersAccessTeamsView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::UsersAccessOrganizations => rsx! {
                    PplUsersAccessOrganizationsView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::MoveReview => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_kind_value}",
                            placeholder: "Move kind",
                            aria_label: "Move kind",
                            oninput: move |evt| move_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_id_value}",
                            placeholder: "Move ID",
                            aria_label: "Move ID",
                            oninput: move |evt| move_id_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_target_kind_value}",
                            placeholder: "Target kind",
                            aria_label: "Target kind",
                            oninput: move |evt| move_target_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_target_id_value}",
                            placeholder: "Target ID",
                            aria_label: "Target ID",
                            oninput: move |evt| move_target_id_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&move_id_value).is_none() || people_id(&move_target_id_value).is_none() || !erpx_people_product_ui::move_review_supported(move_kind_value.trim(), move_target_kind_value.trim()),
                            onclick: move |_| {
                                let kind = move_kind_text.read().trim().to_owned();
                                let target_kind = move_target_kind_text.read().trim().to_owned();
                                move_held.set(match (people_id(&move_id_text.read()), people_id(&move_target_id_text.read())) {
                                    (Some(id), Some(target_id)) if erpx_people_product_ui::move_review_supported(&kind, &target_kind) => Some((kind, id, target_kind, target_id)),
                                    _ => None,
                                });
                            },
                            "Open move review"
                        }
                    }
                    if let Some((kind, id, target_kind, target_id)) = &move_review {
                        div { key: "people-move-review-{kind}-{id}-{target_kind}-{target_id}",
                            PplMoveReviewView { port: port.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone(), target_kind: target_kind.clone(), target_id: target_id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a move kind, ID, target kind, and target ID to open the move review." }
                    }
                },
                PeopleScreen::EngagementSetup => rsx! {
                    PplEngagementSetupView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollMappings => rsx! {
                    PplPayrollMappingsView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}
