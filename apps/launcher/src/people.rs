use std::sync::Arc;

use dioxus::prelude::*;
use erpx_people_product_ui::{
    BenefitPlanRecord, BenefitRecordSection, BenefitsEnrollmentsList, BenefitsList, ClearanceRecord,
    EngagementSetup, EvaluationGraph, ExplorerList, HoldingTemplatesList, HttpPeoplePort, LeaveAdmin,
    LeaveList,
    LifecycleManage, LifecycleOpen, MoveReview, MyBenefitsList, OvertimeList, PayrollMappings,
    PayrollMonthRecord, PayslipList, PayslipRecord, PeopleHome, PeoplePort, PersonList,
    PersonRecord, RosterList, RunList, RunPayslipList, RunRecord, UsersAccessOrganizations,
    UsersAccessRoles, UsersAccessTeams, UsersAccessUsers, move_review_supported, payroll_month_ok,
};
use erpx_people_product_ui::screens::{EvaluationCycles, UsersAccessLanding};
use crate::select::{Gate, gate, record_section_query_ok};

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
    Enrollments,
    BenefitPlan,
    Clearances,
    Clearance,
    PayrollMonth,
    AccessLanding,
    AccessUsers,
    AccessRoles,
    AccessTeams,
    AccessOrganizations,
    MoveReview,
    EngagementSetup,
    PayrollMappings,
    Roster,
    Explorer,
}

impl Screen {
    fn all() -> [Screen; 34] {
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
            Screen::Enrollments,
            Screen::BenefitPlan,
            Screen::Clearances,
            Screen::Clearance,
            Screen::PayrollMonth,
            Screen::AccessLanding,
            Screen::AccessUsers,
            Screen::AccessRoles,
            Screen::AccessTeams,
            Screen::AccessOrganizations,
            Screen::MoveReview,
            Screen::EngagementSetup,
            Screen::PayrollMappings,
            Screen::Roster,
            Screen::Explorer,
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
            Screen::Enrollments => "people-enrollments",
            Screen::BenefitPlan => "people-benefit-plan",
            Screen::Clearances => "people-clearances",
            Screen::Clearance => "people-clearance",
            Screen::PayrollMonth => "people-payroll-month",
            Screen::AccessLanding => "people-access-landing",
            Screen::AccessUsers => "people-access-users",
            Screen::AccessRoles => "people-access-roles",
            Screen::AccessTeams => "people-access-teams",
            Screen::AccessOrganizations => "people-access-organizations",
            Screen::MoveReview => "people-move-review",
            Screen::EngagementSetup => "people-engagement-setup",
            Screen::PayrollMappings => "people-payroll-mappings",
            Screen::Roster => "people-roster",
            Screen::Explorer => "people-directory-explorer",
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
            Screen::Enrollments => "Enrollments",
            Screen::BenefitPlan => "Benefit plan",
            Screen::Clearances => "Clearance checks",
            Screen::Clearance => "Clearance",
            Screen::PayrollMonth => "Payroll month",
            Screen::AccessLanding => "Access landing",
            Screen::AccessUsers => "Access users",
            Screen::AccessRoles => "Access roles",
            Screen::AccessTeams => "Access teams",
            Screen::AccessOrganizations => "Access organizations",
            Screen::MoveReview => "Move review",
            Screen::EngagementSetup => "Engagement setup",
            Screen::PayrollMappings => "Payroll account mappings",
            Screen::Roster => "Roster",
            Screen::Explorer => "Directory explorer",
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

fn clearance_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn roster_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn level_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn users_access_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn evaluation_cycles_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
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

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn tenant_key(context: &erpx_client::Context) -> String {
    let mut key = String::new();
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp(&mut key, context.branch().unwrap_or_default());
    stamp(&mut key, context.department().unwrap_or_default());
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
    Person(String),
    Run(String),
    Payslip(String),
    Benefit(String, &'static str),
    BenefitPlan(String),
    Clearance(String),
    PayrollMonth(String),
    MoveReview(String, String, String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    List(Screen),
    Link(Link),
    Unavailable,
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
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
        let review = entry_for_holding_move_review(path, slug, &raw);
        if review != Entry::Nav {
            return review;
        }
        let level = entry_for_holding_directory_level(path, slug, &raw);
        if level != Entry::Nav {
            return level;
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
        "person" => Entry::Link(Link::Person(id.to_owned())),
        "run" => Entry::Link(Link::Run(id.to_owned())),
        "payslip" => Entry::Link(Link::Payslip(id.to_owned())),
        "benefit" if benefit_query_ok(&raw) => Entry::Link(Link::Benefit(id.to_owned(), "overview")),
        "benefit-plan" => Entry::Link(Link::BenefitPlan(id.to_owned())),
        "clearance" if clearance_query_ok(&raw) => Entry::Link(Link::Clearance(id.to_owned())),
        "payroll-month" if month_ok(id) => Entry::Link(Link::PayrollMonth(id.to_owned())),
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
    let ok = |part: &str| part.trim() == part && part != "." && part != ".." && id_ok(part);
    match parts {
        [] => true,
        ["branches", id] => ok(id),
        ["departments", id] => ok(id),
        ["branches", branch, "departments", department] => ok(branch) && ok(department),
        _ => false,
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
    if parts.len() != org + 4 || !level_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Explorer)
}

fn entry_for_holding_users_access(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let base = if parts.get(3) == Some(&"@record") && parts.get(4) == Some(&"people-organization") {
        4
    } else if parts.get(3) == Some(&"people-organization") {
        3
    } else {
        return Entry::Nav;
    };
    if parts.get(base + 1) != Some(&"people") || parts.get(base + 2) != Some(&"users-access") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !users_access_query_ok(raw) {
        return Entry::Unavailable;
    }
    if parts.len() == base + 3 {
        return Entry::List(Screen::AccessLanding);
    }
    if parts.len() == base + 4 {
        return match parts[base + 3] {
            "users" => Entry::List(Screen::AccessUsers),
            "roles" => Entry::List(Screen::AccessRoles),
            "teams" => Entry::List(Screen::AccessTeams),
            "organizations" => Entry::List(Screen::AccessOrganizations),
            _ => Entry::Unavailable,
        };
    }
    Entry::Unavailable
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
    let base = if parts.get(3) == Some(&"@record") && parts.get(4) == Some(&"people-organization") {
        4
    } else if parts.get(3) == Some(&"people-organization") {
        3
    } else {
        return Entry::Nav;
    };
    if parts.get(base + 1) != Some(&"benefits") {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if !benefit_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[base + 2..] {
        [] => Entry::List(Screen::Benefits),
        ["enrollments"] => Entry::List(Screen::Enrollments),
        ["plans"] => Entry::List(Screen::Benefits),
        ["mine"] => Entry::List(Screen::MyBenefits),
        ["records", "benefit_plan", id] => {
            if id.trim() == *id && id_ok(id) {
                Entry::Link(Link::BenefitPlan(id.to_string()))
            } else {
                Entry::Unavailable
            }
        }
        ["records", "benefit_plan", id, section] => {
            if id.trim() == *id && id_ok(id) && benefit_section(section).is_some() {
                Entry::Link(Link::BenefitPlan(id.to_string()))
            } else {
                Entry::Unavailable
            }
        }
        ["records", ..] | ["enrollments", ..] | ["plans", ..] | ["mine", ..] => {
            Entry::Unavailable
        }
        [id] => {
            if id.trim() == *id && id_ok(id) {
                Entry::Link(Link::Benefit(id.to_string(), "overview"))
            } else {
                Entry::Unavailable
            }
        }
        [id, section] => {
            if id.trim() == *id && id_ok(id) {
                match benefit_section(section) {
                    Some(section) => Entry::Link(Link::Benefit(id.to_string(), section)),
                    None => Entry::Unavailable,
                }
            } else {
                Entry::Unavailable
            }
        }
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_evaluation_cycles(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let base = if parts.get(3) == Some(&"@record") && parts.get(4) == Some(&"people-organization") {
        4
    } else if parts.get(3) == Some(&"people-organization") {
        3
    } else {
        return Entry::Nav;
    };
    if parts.get(base + 1) != Some(&"people")
        || parts.get(base + 2) != Some(&"evaluation")
        || parts.get(base + 3) != Some(&"cycles")
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() != base + 4 || !evaluation_cycles_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::List(Screen::EvaluationCycles)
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
                Link::Person(_) => Screen::Person,
                Link::Run(_) => Screen::Run,
                Link::Payslip(_) => Screen::Payslip,
                Link::Benefit(..) => Screen::Benefit,
                Link::BenefitPlan(_) => Screen::BenefitPlan,
                Link::Clearance(_) => Screen::Clearance,
                Link::PayrollMonth(_) => Screen::PayrollMonth,
                Link::MoveReview(..) => Screen::MoveReview,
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
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("PEOPLE");
    let fallback = crate::select::context("PEOPLE");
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
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "ppl-root",
                section { class: "ppl-card", aria_label: "People sign in required",
                    h2 { class: "ppl-h", "Sign in required" }
                    p { class: "ppl-muted", "Sign in and choose a company workspace to open People." }
                }
            }
        };
    };
    let tenant = tenant_key(&context);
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
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Person(_)) => Screen::Person,
        Entry::Link(Link::Run(_)) => Screen::Run,
        Entry::Link(Link::Payslip(_)) => Screen::Payslip,
        Entry::Link(Link::Benefit(..)) => Screen::Benefit,
        Entry::Link(Link::BenefitPlan(_)) => Screen::BenefitPlan,
        Entry::Link(Link::Clearance(_)) => Screen::Clearance,
        Entry::Link(Link::PayrollMonth(_)) => Screen::PayrollMonth,
        Entry::Link(Link::MoveReview(..)) => Screen::MoveReview,
        Entry::List(list) => *list,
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
    let linked_benefit = match &entry {
        Entry::Link(Link::Benefit(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_benefit_section = match &entry {
        Entry::Link(Link::Benefit(_, section)) => *section,
        _ => "overview",
    };
    let linked_benefit_plan = match &entry {
        Entry::Link(Link::BenefitPlan(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_clearance = match &entry {
        Entry::Link(Link::Clearance(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_payroll_month = match &entry {
        Entry::Link(Link::PayrollMonth(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_move_review = match &entry {
        Entry::Link(Link::MoveReview(kind, id, target_kind, target_id)) => {
            Some((kind.clone(), id.clone(), target_kind.clone(), target_id.clone()))
        }
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut person_text = use_signal(|| linked_person.clone().unwrap_or_default());
    let mut person_id = use_signal(|| linked_person.clone());
    let mut run_text = use_signal(|| linked_run.clone().unwrap_or_default());
    let mut run_id = use_signal(|| linked_run.clone());
    let run_payslips_text = use_signal(String::new);
    let run_payslips_id = use_signal(|| None::<String>);
    let mut payslip_text = use_signal(|| linked_payslip.clone().unwrap_or_default());
    let mut payslip_id = use_signal(|| linked_payslip.clone());
    let mut benefit_text = use_signal(|| linked_benefit.clone().unwrap_or_default());
    let mut benefit_id = use_signal(|| linked_benefit.clone());
    let mut benefit_section = use_signal(|| linked_benefit_section);
    let mut benefit_plan_text = use_signal(|| linked_benefit_plan.clone().unwrap_or_default());
    let mut benefit_plan_id = use_signal(|| linked_benefit_plan.clone());
    let mut clearance_text = use_signal(|| linked_clearance.clone().unwrap_or_default());
    let mut clearance_id = use_signal(|| linked_clearance.clone());
    let mut payroll_month_text = use_signal(|| linked_payroll_month.clone().unwrap_or_default());
    let mut payroll_month_id = use_signal(|| linked_payroll_month.clone());
    let mut move_kind_text = use_signal(|| {
        linked_move_review
            .as_ref()
            .map(|held| held.0.clone())
            .unwrap_or_default()
    });
    let mut move_id_text = use_signal(|| {
        linked_move_review
            .as_ref()
            .map(|held| held.1.clone())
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
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Person(id)) => {
                        person_text.set(id.clone());
                        person_id.set(Some(id));
                    }
                    Some(Link::Run(id)) => {
                        run_text.set(id.clone());
                        run_id.set(Some(id));
                    }
                    Some(Link::Payslip(id)) => {
                        payslip_text.set(id.clone());
                        payslip_id.set(Some(id));
                    }
                    Some(Link::Benefit(id, section)) => {
                        benefit_text.set(id.clone());
                        benefit_id.set(Some(id));
                        benefit_section.set(section);
                    }
                    Some(Link::BenefitPlan(id)) => {
                        benefit_plan_text.set(id.clone());
                        benefit_plan_id.set(Some(id));
                    }
                    Some(Link::Clearance(id)) => {
                        clearance_text.set(id.clone());
                        clearance_id.set(Some(id));
                    }
                    Some(Link::PayrollMonth(id)) => {
                        payroll_month_text.set(id.clone());
                        payroll_month_id.set(Some(id));
                    }
                    Some(Link::MoveReview(kind, id, target_kind, target_id)) => {
                        move_kind_text.set(kind.clone());
                        move_id_text.set(id.clone());
                        move_target_kind_text.set(target_kind.clone());
                        move_target_id_text.set(target_id.clone());
                        move_review_held.set(Some((kind, id, target_kind, target_id)));
                    }
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_person = person_id.read().clone();
    let open_run = run_id.read().clone();
    let open_run_payslips = run_payslips_id.read().clone();
    let open_payslip = payslip_id.read().clone();
    let open_benefit = benefit_id.read().clone();
    let open_benefit_section = *benefit_section.read();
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
            { lookup("Person", "Person ID", person_text, person_id, id_ok) }
            if let Some(id) = &open_person {
                div { key: "people-person-{id}-{tenant}",
                    PersonView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Runs => rsx! {
            div { key: "{active.key()}-{tenant}",
                RunsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Run => rsx! {
            { lookup("Payroll run", "Run ID", run_text, run_id, id_ok) }
            if let Some(id) = &open_run {
                div { key: "people-run-{id}-{tenant}",
                    RunView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Leave => rsx! {
            div { key: "{active.key()}-{tenant}",
                LeaveView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Overtime => rsx! {
            div { key: "{active.key()}-{tenant}",
                OvertimeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payslips => rsx! {
            div { key: "{active.key()}-{tenant}",
                PayslipsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RunPayslips => rsx! {
            { lookup("Run payslips", "Run ID", run_payslips_text, run_payslips_id, id_ok) }
            if let Some(id) = &open_run_payslips {
                div { key: "people-run-payslips-{id}-{tenant}",
                    RunPayslipsView { port: view.clone(), slug: slug.clone(), run_id: id.clone() }
                }
            }
        },
        Screen::Payslip => rsx! {
            { lookup("Payslip", "Payslip ID", payslip_text, payslip_id, id_ok) }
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
            { lookup("Benefit", "Benefit election ID", benefit_text, benefit_id, id_ok) }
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
        Screen::Enrollments => rsx! {
            div { key: "{active.key()}-{tenant}",
                EnrollmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::BenefitPlan => rsx! {
            { lookup("Benefit plan", "Benefit plan ID", benefit_plan_text, benefit_plan_id, id_ok) }
            if let Some(id) = &open_benefit_plan {
                div { key: "people-benefit-plan-{id}-{tenant}",
                    BenefitPlanView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Clearances => rsx! {
            { lookup("Clearance checks", "Clearance case ID", clearance_text, clearance_id, id_ok) }
            if let Some(id) = &open_clearance {
                div { key: "people-clearance-{id}-{tenant}",
                    ClearanceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Clearance => rsx! {
            { lookup("Clearance", "Clearance case ID", clearance_text, clearance_id, id_ok) }
            if let Some(id) = &open_clearance {
                div { key: "people-clearance-{id}-{tenant}",
                    ClearanceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PayrollMonth => rsx! {
            { lookup("Payroll month", "Payroll month (YYYY-MM)", payroll_month_text, payroll_month_id, month_ok) }
            if let Some(id) = &open_payroll_month {
                if month_ok(id) {
                    div { key: "people-payroll-month-{id}-{tenant}",
                        PayrollMonthView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
        Entry, Gate, Link, Screen, benefit_query_ok, benefit_section, benefit_section_ok, clean_id,
        clearance_query_ok, entry_for, evaluation_cycles_query_ok, follow, gate, id_ok,
        level_query_ok, move_query_ok, move_review_params, month_ok, port_scope, roster_query_ok,
        tenant_key, users_access_query_ok,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 34);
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
            entry_for(
                "acme",
                Some("/people/acme/person/person-1?tab=pay".to_owned())
            ),
            Entry::Link(Link::Person("person-1".to_owned()))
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
            Some((Screen::Run, Some(Link::Run("run-2".to_owned()))))
        );
        let next_person = entry_for("acme", Some("/people/acme/person/person-2".to_owned()));
        assert_eq!(
            follow(&first, &next_person),
            Some((Screen::Person, Some(Link::Person("person-2".to_owned()))))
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
            Some((Screen::Person, Some(Link::Person("person-1".to_owned()))))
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
        assert_eq!(plan, Entry::Link(Link::BenefitPlan("plan-1".to_owned())));
        let clearance = entry_for(
            "acme",
            Some("/people/acme/clearance/clearance-1".to_owned()),
        );
        assert_eq!(clearance, Entry::Link(Link::Clearance("clearance-1".to_owned())));
        let month = entry_for(
            "acme",
            Some("/people/acme/payroll-month/2026-01".to_owned()),
        );
        assert_eq!(month, Entry::Link(Link::PayrollMonth("2026-01".to_owned())));
        assert_eq!(
            follow(&benefit, &plan),
            Some((Screen::BenefitPlan, Some(Link::BenefitPlan("plan-1".to_owned()))))
        );
        assert_eq!(
            follow(&plan, &clearance),
            Some((Screen::Clearance, Some(Link::Clearance("clearance-1".to_owned()))))
        );
        assert_eq!(
            follow(&clearance, &month),
            Some((Screen::PayrollMonth, Some(Link::PayrollMonth("2026-01".to_owned()))))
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
            7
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
        assert!(mount.contains("Sign in required"));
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
        assert!(mount.contains("tenant_key(&context)"));
        assert_eq!(mount.matches("key: \"{active.key()}-{tenant}\"").count(), 24);
        assert_eq!(mount.matches("-{tenant}\"").count(), 34);
    }

    #[test]
    fn tenant_key_changes_on_any_scope_stamp_and_omits_the_proof() {
        let base =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let same =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        assert_eq!(tenant_key(&base), tenant_key(&same));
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
            assert_ne!(tenant_key(&base), tenant_key(&changed));
        }
        let proof_a = base.clone().with_proof("proof-a".to_owned());
        let proof_b = base.clone().with_proof("proof-b".to_owned());
        assert_eq!(tenant_key(&proof_a), tenant_key(&proof_b));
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
        assert_eq!(tenant_key(&context), tenant_key(&proof));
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
        let former_tenant = tenant_key(&former);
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
        assert_ne!(tenant_key(&switched), former_tenant);
    }

    #[test]
    fn second_window_route_opens_its_own_links_and_rejects_the_first_window() {
        assert_eq!(
            entry_for(
                "northstar",
                Some("/people/northstar/person/person-9".to_owned())
            ),
            Entry::Link(Link::Person("person-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/people/northstar/run/run-9?tab=pay".to_owned())
            ),
            Entry::Link(Link::Run("run-9".to_owned()))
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
            "/holdings/acme/people-organization/people/organization",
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
            "/holdings/acme/people-organization/people/directory/level/extra",
            "/holdings/acme/people-organization/people/directory/level/",
            "/holdings/acme/people-organization/people/directory/level/lvl-1",
            "/holdings/acme/people-organization/people/directory/level/lvl-1/overview",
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
            "/holdings/acme/branches/main/people-organization/people/directory/level/extra",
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
        for raw in [
            "/holdings/acme/people-organization/talent/app-1/overview",
            "/holdings/acme/people-organization/people",
            "/holdings/acme/people-organization/people/directory",
            "/holdings/acme/people-organization/people/directory/branch",
            "/holdings/acme/people-organization/people/directory/person",
            "/holdings/acme/people-organization/people/directory/levels",
            "/holdings/acme/people-organization/people/levels",
            "/holdings/acme/people-organization/other/directory/level",
            "/holdings/other/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/people-organization/people/directory/branch",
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
            Entry::Link(Link::Person("person-1".to_owned()))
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
        assert!(production.contains("fn roster_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("entry_for_holding_directory_level(path, slug, &raw)"));
        assert!(production.contains("\"directory\""));
        assert!(production.contains("\"level\""));
        assert!(production.contains("if parts[2] != slug {"));
        assert_eq!(production.matches("Entry::List(Screen::Explorer)").count(), 1);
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
            "/holdings/acme/people-organization/people/organization",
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
        assert!(!production.contains("list_access_entries"));
        assert!(!production.contains("get_access_metadata"));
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
        assert!(production.contains("erpx_people_product_ui::screens::{EvaluationCycles, UsersAccessLanding}"));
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
        assert!(mount.contains("Sign in required"));
        assert_eq!(mount.matches("HttpPeoplePort::new").count(), 1);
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
            Some((Screen::Person, Some(Link::Person("person-2".to_owned()))))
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
        let index = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/benefits".to_owned()),
        );
        assert_eq!(index, Entry::List(Screen::Benefits));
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
        let want_plan = Entry::Link(Link::BenefitPlan("plan-1".to_owned()));
        assert_eq!(plan, want_plan);
        assert_eq!(plan_sectioned, want_plan);
        assert_eq!(pane_plan, want_plan);
        assert_eq!(follow(&plan, &plan_sectioned), None);
        assert_eq!(
            follow(&plans, &plan),
            Some((Screen::BenefitPlan, Some(Link::BenefitPlan("plan-1".to_owned()))))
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
                Entry::Link(Link::BenefitPlan("plan-2".to_owned())),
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
        assert!(production.contains("Entry::List(Screen::Benefits)"));
        assert!(production.contains("Entry::List(Screen::Enrollments)"));
        assert!(production.contains("Entry::List(Screen::MyBenefits)"));
        assert!(production.contains("\"benefit_plan\""));
        assert!(production.contains("BenefitsList(port.0, slug)"));
        assert!(production.contains("BenefitsEnrollmentsList(port.0, slug)"));
        assert!(production.contains("MyBenefitsList(port.0, slug)"));
        assert!(production.contains("BenefitPlanRecord(port.0, slug, id)"));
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
            "/holdings/other/people-organization/people/evaluation/graph",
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
        assert!(production.contains("erpx_people_product_ui::screens::{EvaluationCycles, UsersAccessLanding}"));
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
            "/holdings/other/people-organization/people/move?kind=position&id=pos-1",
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
            7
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
}
