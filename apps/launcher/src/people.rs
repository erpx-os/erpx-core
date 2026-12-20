use std::sync::Arc;

use dioxus::prelude::*;
use erpx_people_product_ui::{
    BenefitPlanRecord, BenefitRecord, BenefitsEnrollmentsList, BenefitsList, ClearanceRecord,
    EngagementSetup, EvaluationGraph, HoldingTemplatesList, HttpPeoplePort, LeaveAdmin, LeaveList,
    LifecycleManage, LifecycleOpen, MoveReview, MyBenefitsList, OvertimeList, PayrollMappings,
    PayrollMonthRecord, PayslipList, PayslipRecord, PeopleHome, PeoplePort, PersonList,
    PersonRecord, RunList, RunPayslipList, RunRecord, UsersAccessOrganizations, UsersAccessRoles,
    UsersAccessTeams, UsersAccessUsers, move_review_supported, payroll_month_ok,
};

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
    Enrollments,
    BenefitPlan,
    Clearance,
    PayrollMonth,
    AccessUsers,
    AccessRoles,
    AccessTeams,
    AccessOrganizations,
    MoveReview,
    EngagementSetup,
    PayrollMappings,
}

impl Screen {
    fn all() -> [Screen; 29] {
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
            Screen::Enrollments,
            Screen::BenefitPlan,
            Screen::Clearance,
            Screen::PayrollMonth,
            Screen::AccessUsers,
            Screen::AccessRoles,
            Screen::AccessTeams,
            Screen::AccessOrganizations,
            Screen::MoveReview,
            Screen::EngagementSetup,
            Screen::PayrollMappings,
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
            Screen::Enrollments => "people-enrollments",
            Screen::BenefitPlan => "people-benefit-plan",
            Screen::Clearance => "people-clearance",
            Screen::PayrollMonth => "people-payroll-month",
            Screen::AccessUsers => "people-access-users",
            Screen::AccessRoles => "people-access-roles",
            Screen::AccessTeams => "people-access-teams",
            Screen::AccessOrganizations => "people-access-organizations",
            Screen::MoveReview => "people-move-review",
            Screen::EngagementSetup => "people-engagement-setup",
            Screen::PayrollMappings => "people-payroll-mappings",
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
            Screen::Enrollments => "Enrollments",
            Screen::BenefitPlan => "Benefit plan",
            Screen::Clearance => "Clearance",
            Screen::PayrollMonth => "Payroll month",
            Screen::AccessUsers => "Access users",
            Screen::AccessRoles => "Access roles",
            Screen::AccessTeams => "Access teams",
            Screen::AccessOrganizations => "Access organizations",
            Screen::MoveReview => "Move review",
            Screen::EngagementSetup => "Engagement setup",
            Screen::PayrollMappings => "Payroll account mappings",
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

fn move_review_ok(kind: &str, id: &str, target_kind: &str, target_id: &str) -> bool {
    id_ok(kind)
        && id_ok(id)
        && id_ok(target_kind)
        && id_ok(target_id)
        && move_review_supported(kind.trim(), target_kind.trim())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Person(String),
    Run(String),
    Payslip(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if !path.starts_with("/people/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "people" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "people" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "person" => Entry::Link(Link::Person(id.to_owned())),
        "run" => Entry::Link(Link::Run(id.to_owned())),
        "payslip" => Entry::Link(Link::Payslip(id.to_owned())),
        _ => Entry::Unavailable,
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
        synthesized_route(slug)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Open(erpx_client::Context),
    SignInRequired,
}

fn gate(context: Option<erpx_client::Context>) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None => Gate::SignInRequired,
    }
}

#[cfg(target_arch = "wasm32")]
fn company_selector() -> Option<String> {
    crate::select::stored_company_selector()
}

#[cfg(not(target_arch = "wasm32"))]
fn company_selector() -> Option<String> {
    None
}

fn live_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    fallback: Option<erpx_client::Context>,
) -> (Option<erpx_client::Context>, Option<String>) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    (inbox.context().cloned().or(fallback), user_id)
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_PEOPLE_PERSON_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/person/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PEOPLE_RUN_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/people/{slug}/run/{id}"));
    }
    crate::select::setting("ERPX_PEOPLE_PAYSLIP_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/people/{slug}/payslip/{id}"))
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    PeopleHome(port.0, slug)
}

#[component]
fn PeopleView(port: Port, slug: String) -> Element {
    PersonList(port.0, slug)
}

#[component]
fn PersonView(port: Port, slug: String, id: String) -> Element {
    PersonRecord(port.0, slug, id)
}

#[component]
fn RunsView(port: Port, slug: String) -> Element {
    RunList(port.0, slug)
}

#[component]
fn RunView(port: Port, slug: String, id: String) -> Element {
    RunRecord(port.0, slug, id)
}

#[component]
fn LeaveView(port: Port, slug: String) -> Element {
    LeaveList(port.0, slug)
}

#[component]
fn OvertimeView(port: Port, slug: String) -> Element {
    OvertimeList(port.0, slug)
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
fn BenefitView(port: Port, slug: String, id: String) -> Element {
    BenefitRecord(port.0, slug, id)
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
fn HoldingTemplatesView(port: Port, slug: String) -> Element {
    HoldingTemplatesList(port.0, slug)
}

#[component]
fn EvaluationGraphView(port: Port, slug: String) -> Element {
    EvaluationGraph(port.0, slug)
}

#[component]
fn EnrollmentsView(port: Port, slug: String) -> Element {
    BenefitsEnrollmentsList(port.0, slug)
}

#[component]
fn BenefitPlanView(port: Port, slug: String, id: String) -> Element {
    BenefitPlanRecord(port.0, slug, id)
}

#[component]
fn ClearanceView(port: Port, slug: String, id: String) -> Element {
    ClearanceRecord(port.0, slug, id)
}

#[component]
fn PayrollMonthView(port: Port, slug: String, id: String) -> Element {
    PayrollMonthRecord(port.0, slug, id)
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

fn lookup(
    title: &str,
    placeholder: &str,
    mut text: Signal<String>,
    mut opened: Signal<Option<String>>,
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
                            }
                        },
                        "Open"
                    }
                }
            }
        }
    }
}

#[component]
pub fn PeopleStandalone() -> Element {
    let stand = crate::select::stand("PEOPLE");
    let fallback = crate::select::context("PEOPLE");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "ppl-root",
                section { class: "ppl-card", aria_label: "People sign in required",
                    h2 { class: "ppl-h", "Sign in required" }
                    p { class: "ppl-muted", "Sign in and choose a company workspace to open People." }
                }
            }
        };
    };
    let mut http = HttpPeoplePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn PeoplePort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Person(_)) => Screen::Person,
        Entry::Link(Link::Run(_)) => Screen::Run,
        Entry::Link(Link::Payslip(_)) => Screen::Payslip,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_person = match &entry {
        Entry::Link(Link::Person(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_run = match &entry {
        Entry::Link(Link::Run(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_payslip = match &entry {
        Entry::Link(Link::Payslip(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut person_text = use_signal(|| linked_person.clone().unwrap_or_default());
    let mut person_id = use_signal(|| linked_person.clone());
    let mut run_text = use_signal(|| linked_run.clone().unwrap_or_default());
    let mut run_id = use_signal(|| linked_run.clone());
    let mut run_payslips_text = use_signal(String::new);
    let mut run_payslips_id = use_signal(|| None::<String>);
    let mut payslip_text = use_signal(|| linked_payslip.clone().unwrap_or_default());
    let mut payslip_id = use_signal(|| linked_payslip.clone());
    let mut benefit_text = use_signal(String::new);
    let mut benefit_id = use_signal(|| None::<String>);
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
    let mut move_review_held = use_signal(|| None::<(String, String, String, String)>);
    let active = *screen.read();
    let open_person = person_id.read().clone();
    let open_run = run_id.read().clone();
    let open_run_payslips = run_payslips_id.read().clone();
    let open_payslip = payslip_id.read().clone();
    let open_benefit = benefit_id.read().clone();
    let open_benefit_plan = benefit_plan_id.read().clone();
    let open_clearance = clearance_id.read().clone();
    let open_payroll_month = payroll_month_id.read().clone();
    let open_move_review = move_review_held.read().clone();
    let move_kind = move_kind_text.read().clone();
    let move_id = move_id_text.read().clone();
    let move_target_kind = move_target_kind_text.read().clone();
    let move_target_id = move_target_id_text.read().clone();
    let move_review_gate = move_review_ok(&move_kind, &move_id, &move_target_kind, &move_target_id);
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
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::People => rsx! {
            div { key: "{active.key()}",
                PeopleView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Person => rsx! {
            { lookup("Person", "Person ID", person_text, person_id, id_ok) }
            if let Some(id) = &open_person {
                div { key: "people-person-{id}",
                    PersonView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Runs => rsx! {
            div { key: "{active.key()}",
                RunsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Run => rsx! {
            { lookup("Payroll run", "Run ID", run_text, run_id, id_ok) }
            if let Some(id) = &open_run {
                div { key: "people-run-{id}",
                    RunView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Leave => rsx! {
            div { key: "{active.key()}",
                LeaveView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Overtime => rsx! {
            div { key: "{active.key()}",
                OvertimeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payslips => rsx! {
            div { key: "{active.key()}",
                PayslipsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RunPayslips => rsx! {
            { lookup("Run payslips", "Run ID", run_payslips_text, run_payslips_id, id_ok) }
            if let Some(id) = &open_run_payslips {
                div { key: "people-run-payslips-{id}",
                    RunPayslipsView { port: view.clone(), slug: slug.clone(), run_id: id.clone() }
                }
            }
        },
        Screen::Payslip => rsx! {
            { lookup("Payslip", "Payslip ID", payslip_text, payslip_id, id_ok) }
            if let Some(id) = &open_payslip {
                div { key: "people-payslip-{id}",
                    PayslipView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Benefits => rsx! {
            div { key: "{active.key()}",
                BenefitsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::MyBenefits => rsx! {
            div { key: "{active.key()}",
                MyBenefitsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Benefit => rsx! {
            { lookup("Benefit", "Benefit election ID", benefit_text, benefit_id, id_ok) }
            if let Some(id) = &open_benefit {
                div { key: "people-benefit-{id}",
                    BenefitView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::LeaveAdmin => rsx! {
            div { key: "{active.key()}",
                LeaveAdminView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::LifecycleOpen => rsx! {
            div { key: "{active.key()}",
                LifecycleOpenView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::LifecycleManage => rsx! {
            div { key: "{active.key()}",
                LifecycleManageView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::HoldingTemplates => rsx! {
            div { key: "{active.key()}",
                HoldingTemplatesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::EvaluationGraph => rsx! {
            div { key: "{active.key()}",
                EvaluationGraphView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Enrollments => rsx! {
            div { key: "{active.key()}",
                EnrollmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::BenefitPlan => rsx! {
            { lookup("Benefit plan", "Benefit plan ID", benefit_plan_text, benefit_plan_id, id_ok) }
            if let Some(id) = &open_benefit_plan {
                div { key: "people-benefit-plan-{id}",
                    BenefitPlanView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Clearance => rsx! {
            { lookup("Clearance", "Clearance case ID", clearance_text, clearance_id, id_ok) }
            if let Some(id) = &open_clearance {
                div { key: "people-clearance-{id}",
                    ClearanceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PayrollMonth => rsx! {
            { lookup("Payroll month", "Payroll month (YYYY-MM)", payroll_month_text, payroll_month_id, month_ok) }
            if let Some(id) = &open_payroll_month {
                if month_ok(id) {
                    div { key: "people-payroll-month-{id}",
                        PayrollMonthView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::AccessUsers => rsx! {
            div { key: "{active.key()}",
                AccessUsersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AccessRoles => rsx! {
            div { key: "{active.key()}",
                AccessRolesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AccessTeams => rsx! {
            div { key: "{active.key()}",
                AccessTeamsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AccessOrganizations => rsx! {
            div { key: "{active.key()}",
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
                    div { key: "people-move-review-{kind}-{id}-{target_kind}-{target_id}",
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
        Screen::EngagementSetup => rsx! {
            div { key: "{active.key()}",
                EngagementSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PayrollMappings => rsx! {
            div { key: "{active.key()}",
                PayrollMappingsView { port: view.clone(), slug: slug.clone() }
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
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, gate, id_ok, month_ok};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 29);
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
            Entry::Link(Link::Person("person-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/run/run-1".to_owned())),
            Entry::Link(Link::Run("run-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/payslip/payslip-1".to_owned())),
            Entry::Link(Link::Payslip("payslip-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/people/acme/person/person-1?tab=pay".to_owned())),
            Entry::Link(Link::Person("person-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/people/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/nowhere".to_owned())),
            Entry::Nav
        );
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
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpPeoplePort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }
}
