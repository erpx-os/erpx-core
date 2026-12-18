use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_people_product_ui::port::{
    BenefitDependent, BenefitDetail, BenefitDetailElection, BenefitElection, BenefitEvent,
    BenefitPlan, BenefitWindow, BenefitWorkspace, Fut, LeaveBalance, LeaveHoliday, LeaveItem,
    LeaveSummary, OvertimeDetails, OvertimeItem, OvertimePage, PayslipComponent, PayslipDetail,
    PayslipItem, PayslipPage, PeopleError, PeoplePort, Person, PersonPage, PersonProfile,
    ProfileFields, Run, RunPage,
};
use erpx_people_product_ui::screens::{
    BenefitRecord, BenefitsList, LeaveList, MyBenefitsList, OvertimeList, PayslipList,
    PayslipRecord, PeopleHome, PersonList, PersonRecord, RunList, RunPayslipList, RunRecord,
};

#[derive(Clone)]
struct P {
    port: Arc<dyn PeoplePort>,
    slug: String,
}

impl PartialEq for P {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port) && self.slug == other.slug
    }
}

#[derive(Clone)]
struct R {
    port: Arc<dyn PeoplePort>,
    slug: String,
    id: String,
}

impl PartialEq for R {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port) && self.slug == other.slug && self.id == other.id
    }
}

fn lp(fake: Fake) -> P {
    P {
        port: Arc::new(fake),
        slug: "acme".to_owned(),
    }
}

fn rp(fake: Fake, id: &str) -> R {
    R {
        port: Arc::new(fake),
        slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn home(p: P) -> Element {
    PeopleHome(p.port, p.slug)
}

fn people(p: P) -> Element {
    PersonList(p.port, p.slug)
}

fn person(p: R) -> Element {
    PersonRecord(p.port, p.slug, p.id)
}

fn runs(p: P) -> Element {
    RunList(p.port, p.slug)
}

fn run(p: R) -> Element {
    RunRecord(p.port, p.slug, p.id)
}

fn leave(p: P) -> Element {
    LeaveList(p.port, p.slug)
}

fn overtime(p: P) -> Element {
    OvertimeList(p.port, p.slug)
}

fn payslips(p: P) -> Element {
    PayslipList(p.port, p.slug)
}

fn run_payslips(p: R) -> Element {
    RunPayslipList(p.port, p.slug, p.id)
}

fn payslip(p: R) -> Element {
    PayslipRecord(p.port, p.slug, p.id)
}

fn benefits(p: P) -> Element {
    BenefitsList(p.port, p.slug)
}

fn my_benefits(p: P) -> Element {
    MyBenefitsList(p.port, p.slug)
}

fn benefit(p: R) -> Element {
    BenefitRecord(p.port, p.slug, p.id)
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn assert_has(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has(needle),
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn sample_payslip(id: &str, run_id: &str, employee: &str, net: i64) -> PayslipItem {
    PayslipItem {
        id: id.to_owned(),
        run_id: run_id.to_owned(),
        run_revision: 2,
        pay_date: "2026-01-31".to_owned(),
        currency: "THB".to_owned(),
        gross_minor: net + 10_000,
        deductions_minor: 10_000,
        net_minor: net,
        source_digest: "digest-1".to_owned(),
        checksum: "cafe1234".to_owned(),
        issued_at: 1769900000000,
        employee_name: employee.to_owned(),
    }
}

fn payslip_detail(item: &PayslipItem) -> PayslipDetail {
    PayslipDetail {
        id: item.id.clone(),
        checksum: item.checksum.clone(),
        company_name: "Acme Co".to_owned(),
        employee_name: item.employee_name.clone(),
        job_title: "Engineer".to_owned(),
        run_id: item.run_id.clone(),
        run_revision: item.run_revision,
        run_version: 3,
        run_mode: "standard".to_owned(),
        period_start: "2026-01-01".to_owned(),
        period_end: "2026-01-31".to_owned(),
        pay_date: item.pay_date.clone(),
        currency: item.currency.clone(),
        journal_id: "journal-1".to_owned(),
        gross_minor: item.gross_minor,
        deductions_minor: item.deductions_minor,
        net_minor: item.net_minor,
        statutory: true,
        statutory_adapter_id: Some("thai-payroll-v1".to_owned()),
        statutory_source_digest: Some("rule-digest-1".to_owned()),
        source_digest: item.source_digest.clone(),
        components: vec![PayslipComponent {
            label: "Base wages".to_owned(),
            kind: "earning".to_owned(),
            amount_minor: item.gross_minor,
        }],
        payment_status: Some("settled".to_owned()),
        payment_settled_at: Some("2026-02-01T09:00:00Z".to_owned()),
        payment_batch_status: Some("confirmed".to_owned()),
    }
}

fn sample_plan() -> BenefitPlan {
    BenefitPlan {
        id: "plan-1".to_owned(),
        name: "Health Plus".to_owned(),
        provider: "Acme Insurance".to_owned(),
        coverage_type: "family".to_owned(),
        currency: "THB".to_owned(),
        employee_deduction_minor: 50_000,
        employer_cost_minor: 80_000,
        effective_from: "2026-01-01".to_owned(),
        effective_to: None,
        status: "published".to_owned(),
        version: 2,
        created_by: "user-2".to_owned(),
        reviewed_by: None,
        created_at: 1769900000000,
        updated_at: 1769900000000,
        required_eligibility_code: None,
    }
}

fn sample_window() -> BenefitWindow {
    BenefitWindow {
        id: "window-1".to_owned(),
        name: "2026 enrollment".to_owned(),
        opens_on: "2026-01-01".to_owned(),
        closes_on: "2026-01-31".to_owned(),
        effective_on: "2026-02-01".to_owned(),
        status: "open".to_owned(),
        version: 1,
        created_by: "user-2".to_owned(),
        reviewed_by: None,
        created_at: 1769900000000,
        updated_at: 1769900000000,
    }
}

fn sample_dependent() -> BenefitDependent {
    BenefitDependent {
        id: "dependent-1".to_owned(),
        person_id: "person-1".to_owned(),
        name: "Ada Junior".to_owned(),
        relationship: "child".to_owned(),
        birth_date: "2020-05-01".to_owned(),
        status: "pending".to_owned(),
        version: 1,
        created_by: "user-1".to_owned(),
        reviewed_by: None,
        created_at: 1769900000000,
        updated_at: 1769900000000,
    }
}

fn sample_election(id: &str, status: &str) -> BenefitElection {
    BenefitElection {
        id: id.to_owned(),
        person_id: "person-1".to_owned(),
        engagement_id: "engagement-1".to_owned(),
        plan_id: "plan-1".to_owned(),
        plan_name: "Health Plus".to_owned(),
        employee_name: "Ada Lovelace".to_owned(),
        plan_version: 2,
        window_id: "window-1".to_owned(),
        window_version: 1,
        coverage_type: "family".to_owned(),
        currency: "THB".to_owned(),
        employee_deduction_minor: 50_000,
        employer_cost_minor: 80_000,
        effective_from: "2026-02-01".to_owned(),
        effective_to: None,
        status: status.to_owned(),
        version: 3,
        created_at: 1769900000000,
        updated_at: 1769900000000,
    }
}

fn sample_benefit_detail() -> BenefitDetail {
    BenefitDetail {
        election: BenefitDetailElection {
            id: "election-1".to_owned(),
            person_id: "person-1".to_owned(),
            engagement_id: "engagement-1".to_owned(),
            plan_id: "plan-1".to_owned(),
            plan_name: "Health Plus".to_owned(),
            employee_name: "Ada Lovelace".to_owned(),
            plan_version: 2,
            plan_current_version: 2,
            plan_status: "published".to_owned(),
            window_id: "window-1".to_owned(),
            window_version: 1,
            coverage_type: "family".to_owned(),
            dependent_ids: vec!["dependent-1".to_owned()],
            currency: "THB".to_owned(),
            employee_deduction_minor: 50_000,
            employer_cost_minor: 80_000,
            effective_from: "2026-02-01".to_owned(),
            effective_to: None,
            status: "elected".to_owned(),
            created_by: "user-1".to_owned(),
            submitted_by: None,
            provider_reference: None,
            acknowledged_by: None,
            released_by: None,
            version: 3,
            created_at: 1769900000000,
            updated_at: 1769900000000,
        },
        history: vec![BenefitEvent {
            id: "event-1".to_owned(),
            election_id: "election-1".to_owned(),
            version: 1,
            action: "create".to_owned(),
            actor_id: "user-1".to_owned(),
            reason: "Elect coverage".to_owned(),
            status: "elected".to_owned(),
            created_at: 1769900000000,
        }],
        payroll: None,
        can_review: true,
        can_manage_documents: false,
        is_owner: true,
        actor_id: "user-1".to_owned(),
        can_write: true,
        work_context: "a".repeat(64),
        purchase: None,
    }
}

fn leave_item(
    id: &str,
    number: &str,
    start: &str,
    end: Option<&str>,
    days: i64,
    state: &str,
    type_name: &str,
) -> LeaveItem {
    LeaveItem {
        id: id.to_owned(),
        number: number.to_owned(),
        start_date: start.to_owned(),
        end_date: end.map(str::to_owned),
        units: Some(days as f64),
        days,
        state: state.to_owned(),
        leave_type_name: Some(type_name.to_owned()),
        version: 2,
    }
}

fn sample_leave() -> LeaveSummary {
    LeaveSummary {
        setup_required: false,
        setup_message: None,
        policy_id: Some("policy-1".to_owned()),
        policy_name: "Standard leave".to_owned(),
        policy_version: 3,
        balances: vec![
            LeaveBalance {
                id: "leave-type-1".to_owned(),
                code: "ANNUAL".to_owned(),
                name: "Annual leave".to_owned(),
                tracked: true,
                available: 5.0,
                reserved: 1.0,
                used: 2.0,
                accrued: 0.0,
            },
            LeaveBalance {
                id: "leave-type-2".to_owned(),
                code: "SICK".to_owned(),
                name: "Sick leave".to_owned(),
                tracked: false,
                available: 0.0,
                reserved: 0.0,
                used: 0.0,
                accrued: 0.0,
            },
        ],
        upcoming: vec![leave_item(
            "leave-1",
            "LV-1",
            "2026-12-24",
            Some("2026-12-26"),
            2,
            "approved",
            "Annual leave",
        )],
        pending: vec![leave_item(
            "leave-2",
            "LV-2",
            "2027-01-05",
            None,
            1,
            "pending",
            "Sick leave",
        )],
        history: vec![leave_item(
            "leave-3",
            "LV-3",
            "2026-11-02",
            Some("2026-11-03"),
            2,
            "approved",
            "Annual leave",
        )],
        holidays: vec![LeaveHoliday {
            date: "2026-04-13".to_owned(),
            name: "Songkran".to_owned(),
        }],
    }
}

fn sample_overtime() -> OvertimeItem {
    OvertimeItem {
        id: "ot-1".to_owned(),
        state: "draft".to_owned(),
        minutes: 90,
        version: 1,
        details: OvertimeDetails {
            mode: "advance".to_owned(),
            start_local: "2026-11-28T08:00".to_owned(),
            end_local: "2026-11-28T10:00".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            break_minutes: 30,
            reason: "Release work".to_owned(),
            late_explanation: String::new(),
            roster_shift_id: None,
        },
        decision_note: String::new(),
        permitted_actions: vec!["save".to_owned(), "submit".to_owned(), "withdraw".to_owned()],
        can_decide: false,
        can_override: false,
    }
}

struct Fake {
    people: Vec<Person>,
    runs: Vec<Run>,
    payslips: Vec<PayslipItem>,
    leave: LeaveSummary,
    overtime: Vec<OvertimeItem>,
    benefits: BenefitWorkspace,
    benefit_detail: BenefitDetail,
    fail: Option<PeopleError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            people: vec![
                Person {
                    id: "person-1".to_owned(),
                    name: "Ada Lovelace".to_owned(),
                    email: "ada@example.test".to_owned(),
                    job_title: "Engineer".to_owned(),
                    branch: "Bangkok".to_owned(),
                    state: "active".to_owned(),
                },
                Person {
                    id: "person-2".to_owned(),
                    name: "Grace Hopper".to_owned(),
                    email: "grace@example.test".to_owned(),
                    job_title: "Manager".to_owned(),
                    branch: "Chiang Mai".to_owned(),
                    state: "active".to_owned(),
                },
            ],
            runs: vec![Run {
                id: "run-1".to_owned(),
                pay_group_id: "group-1".to_owned(),
                period_start: "2026-01-01".to_owned(),
                period_end: "2026-01-31".to_owned(),
                pay_date: "2026-02-10".to_owned(),
                currency: "THB".to_owned(),
                state: "posted".to_owned(),
                net_minor: Some(428_050_000),
                version: 3,
            }],
            payslips: vec![
                sample_payslip("payslip-1", "run-1", "Ada Lovelace", 90_000),
                sample_payslip("payslip-2", "run-1", "Grace Hopper", 180_000),
                sample_payslip("payslip-3", "run-2", "Ada Lovelace", 95_000),
            ],
            leave: sample_leave(),
            overtime: vec![sample_overtime()],
            benefits: BenefitWorkspace {
                actor_id: "user-1".to_owned(),
                can_write: true,
                can_review: true,
                can_manage_documents: false,
                work_context: "a".repeat(64),
                plans: vec![sample_plan()],
                windows: vec![sample_window()],
                dependents: vec![sample_dependent()],
                elections: vec![
                    sample_election("election-1", "elected"),
                    sample_election("election-2", "submitted"),
                ],
                purchase: None,
            },
            benefit_detail: sample_benefit_detail(),
            fail: None,
        }
    }

    fn empty() -> Self {
        Self {
            people: Vec::new(),
            runs: Vec::new(),
            payslips: Vec::new(),
            leave: LeaveSummary {
                setup_required: false,
                setup_message: None,
                policy_id: None,
                policy_name: String::new(),
                policy_version: 0,
                balances: Vec::new(),
                upcoming: Vec::new(),
                pending: Vec::new(),
                history: Vec::new(),
                holidays: Vec::new(),
            },
            overtime: Vec::new(),
            benefits: BenefitWorkspace {
                actor_id: "user-1".to_owned(),
                can_write: true,
                can_review: true,
                can_manage_documents: false,
                work_context: "a".repeat(64),
                plans: Vec::new(),
                windows: Vec::new(),
                dependents: Vec::new(),
                elections: Vec::new(),
                purchase: None,
            },
            ..Self::sample()
        }
    }

    fn restricted() -> Self {
        Self {
            people: vec![Person {
                id: "person-9".to_owned(),
                name: String::new(),
                email: String::new(),
                job_title: String::new(),
                branch: String::new(),
                state: String::new(),
            }],
            ..Self::sample()
        }
    }

    fn failing(error: PeopleError) -> Self {
        Self {
            fail: Some(error),
            ..Self::sample()
        }
    }

    fn ready<'a, T: std::marker::Send + 'a>(&'a self, value: T) -> Fut<'a, T> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(value),
            }
        })
    }
}

impl PeoplePort for Fake {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        self.ready(PersonPage {
            items: self.people.clone(),
        })
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        let found = self.people.iter().find(|person| person.id == id).cloned();
        self.ready(found)
    }

    fn get_person_profile<'a>(&'a self, person_id: &'a str) -> Fut<'a, PersonProfile> {
        self.ready(PersonProfile {
            person_id: person_id.to_owned(),
            engagement_id: "engagement-1".to_owned(),
            tabs: vec!["profile".to_owned()],
            fields: Some(ProfileFields {
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                work_email: String::new(),
                phone: String::new(),
                work_phone: String::new(),
                job_title: "Engineer".to_owned(),
                worker_type: String::new(),
                employment_type: String::new(),
                start_date: "2026-01-01".to_owned(),
                end_date: String::new(),
                level_name: String::new(),
                engagement_status: "active".to_owned(),
            }),
        })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        self.ready(RunPage {
            items: self.runs.clone(),
        })
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        let found = self.runs.iter().find(|run| run.id == id).cloned();
        self.ready(found)
    }

    fn get_leave_summary<'a>(&'a self) -> Fut<'a, LeaveSummary> {
        self.ready(self.leave.clone())
    }

    fn list_overtime<'a>(&'a self) -> Fut<'a, OvertimePage> {
        self.ready(OvertimePage {
            items: self.overtime.clone(),
        })
    }

    fn get_overtime<'a>(&'a self, id: &'a str) -> Fut<'a, OvertimeItem> {
        let found = self
            .overtime
            .iter()
            .find(|item| item.id == id)
            .cloned()
            .ok_or(PeopleError::NotFound);
        match found {
            Ok(item) => self.ready(item),
            Err(error) => {
                let fail = self.fail.clone();
                Box::pin(async move {
                    match fail {
                        Some(error) => Err(error),
                        None => Err(error),
                    }
                })
            }
        }
    }

    fn list_payslips<'a>(&'a self) -> Fut<'a, PayslipPage> {
        self.ready(PayslipPage {
            items: self.payslips.clone(),
        })
    }

    fn list_run_payslips<'a>(&'a self, run_id: &'a str) -> Fut<'a, PayslipPage> {
        let items = self
            .payslips
            .iter()
            .filter(|item| item.run_id == run_id)
            .cloned()
            .collect();
        self.ready(PayslipPage { items })
    }

    fn get_payslip<'a>(&'a self, id: &'a str) -> Fut<'a, PayslipDetail> {
        let found = self
            .payslips
            .iter()
            .find(|item| item.id == id)
            .map(payslip_detail)
            .ok_or(PeopleError::NotFound);
        match found {
            Ok(detail) => self.ready(detail),
            Err(error) => {
                let fail = self.fail.clone();
                Box::pin(async move {
                    match fail {
                        Some(error) => Err(error),
                        None => Err(error),
                    }
                })
            }
        }
    }

    fn get_payslip_export<'a>(&'a self, id: &'a str) -> Fut<'a, String> {
        if self.payslips.iter().any(|item| item.id == id) {
            self.ready("<!doctype html><html>payslip</html>".to_owned())
        } else {
            let fail = self.fail.clone();
            Box::pin(async move {
                match fail {
                    Some(error) => Err(error),
                    None => Err(PeopleError::NotFound),
                }
            })
        }
    }

    fn get_benefits<'a>(&'a self, _personal: bool) -> Fut<'a, BenefitWorkspace> {
        self.ready(self.benefits.clone())
    }

    fn get_benefit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, BenefitDetail> {
        if self.benefit_detail.election.id == id {
            self.ready(self.benefit_detail.clone())
        } else {
            let fail = self.fail.clone();
            Box::pin(async move {
                match fail {
                    Some(error) => Err(error),
                    None => Err(PeopleError::NotFound),
                }
            })
        }
    }
}

#[test]
fn people_home_renders_tiles() {
    let rendered = render(home, lp(Fake::sample()));
    assert_has(&rendered, "People · acme");
    assert_has(&rendered, "People home");
    assert_has(&rendered, "People");
    assert_has(&rendered, "Payroll runs");
    assert_has(&rendered, "2");
    assert_has(&rendered, "1");
    assert_has(&rendered, "First page");
}

#[test]
fn people_home_empty_renders_zero_tiles() {
    let rendered = render(home, lp(Fake::empty()));
    assert_has(&rendered, "People home");
    assert_has(&rendered, "0");
    assert_has(&rendered, "First page");
    assert_lacks(&rendered, "No people yet");
}

#[test]
fn people_home_unauthorized_renders_sign_in_tiles() {
    let rendered = render(
        home,
        lp(Fake::failing(PeopleError::Unauthorized)),
    );
    assert_has(&rendered, "People home");
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "!");
}

#[test]
fn person_list_renders_rows() {
    let rendered = render(people, lp(Fake::sample()));
    assert_has(&rendered, "People");
    assert_has(&rendered, "Ada Lovelace");
    assert_has(&rendered, "Engineer · Bangkok · active");
    assert_has(&rendered, "ada@example.test");
    assert_has(&rendered, "Grace Hopper");
    assert_has(&rendered, "Manager · Chiang Mai · active");
    assert_has(&rendered, "grace@example.test");
    assert_has(&rendered, "2 of 2 people");
    assert_has(&rendered, "Search people");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn person_list_empty_renders_empty_state() {
    let rendered = render(people, lp(Fake::empty()));
    assert_has(&rendered, "No people yet");
    assert_has(
        &rendered,
        "People will appear here as soon as they arrive.",
    );
    assert_lacks(&rendered, "Ada Lovelace");
}

#[test]
fn person_list_unavailable_renders_error_and_retry() {
    let rendered = render(
        people,
        lp(Fake::failing(PeopleError::Unavailable(
            "people store is down".to_owned(),
        ))),
    );
    assert_has(&rendered, "people store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "No people yet");
}

#[test]
fn person_record_renders_detail() {
    let rendered = render(person, rp(Fake::sample(), "person-1"));
    assert_has(&rendered, "Person");
    assert_has(&rendered, "Ada Lovelace");
    assert_has(&rendered, "ada@example.test");
    assert_has(&rendered, "Engineer");
    assert_has(&rendered, "Bangkok");
    assert_has(&rendered, "active");
    assert_has(&rendered, "View full profile");
}

#[test]
fn person_record_not_found_renders_notice() {
    let rendered = render(person, rp(Fake::sample(), "gone"));
    assert_has(&rendered, "Person not found");
    assert_has(
        &rendered,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&rendered, "Ada Lovelace");
}

#[test]
fn person_record_restricted_renders_notice() {
    let rendered = render(person, rp(Fake::restricted(), "person-9"));
    assert_has(&rendered, "Restricted profile");
    assert_has(&rendered, "person-9");
    assert_lacks(&rendered, "Ada Lovelace");
}

#[test]
fn run_list_renders_rows() {
    let rendered = render(runs, lp(Fake::sample()));
    assert_has(&rendered, "Payroll runs");
    assert_has(&rendered, "2026-02-10");
    assert_has(&rendered, "posted · 2026-01-01 – 2026-01-31");
    assert_has(&rendered, "4,280,500.00 THB");
    assert_has(&rendered, "1 of 1 payroll runs");
    assert_has(&rendered, "Search payroll runs");
}

#[test]
fn run_list_empty_renders_empty_state() {
    let rendered = render(runs, lp(Fake::empty()));
    assert_has(&rendered, "No payroll runs yet");
    assert_has(
        &rendered,
        "New payroll runs will appear here as soon as they arrive.",
    );
    assert_lacks(&rendered, "2026-02-10");
}

#[test]
fn run_record_renders_detail() {
    let rendered = render(run, rp(Fake::sample(), "run-1"));
    assert_has(&rendered, "Payroll run");
    assert_has(&rendered, "2026-01-01 – 2026-01-31");
    assert_has(&rendered, "2026-02-10");
    assert_has(&rendered, "4,280,500.00 THB");
    assert_has(&rendered, "posted");
}

#[test]
fn run_record_not_found_renders_notice() {
    let rendered = render(run, rp(Fake::sample(), "gone"));
    assert_has(&rendered, "Payroll run not found");
    assert_has(
        &rendered,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&rendered, "4,280,500.00 THB");
}

#[test]
fn leave_list_renders_balances_groups_and_holidays() {
    let rendered = render(leave, lp(Fake::sample()));
    assert_has(&rendered, "Leave");
    assert_has(&rendered, "Your leave");
    assert_has(&rendered, "Standard leave · version 3");
    assert_has(&rendered, "Leave balances");
    assert_has(&rendered, "Annual leave");
    assert_has(&rendered, "ANNUAL");
    assert_has(&rendered, "5 available");
    assert_has(&rendered, "Sick leave");
    assert_has(&rendered, "Untracked entitlement");
    assert_has(&rendered, "Upcoming leave");
    assert_has(&rendered, "approved · 2026-12-24 – 2026-12-26");
    assert_has(&rendered, "Pending leave");
    assert_has(&rendered, "pending · 2027-01-05");
    assert_has(&rendered, "Leave history");
    assert_has(&rendered, "2026-11-02 – 2026-11-03");
    assert_has(&rendered, "Upcoming holidays");
    assert_has(&rendered, "Songkran");
    assert_has(&rendered, "2026-04-13");
    assert_has(&rendered, "Manage");
    assert_has(&rendered, "Request leave");
    assert_has(&rendered, "Choose a leave type");
}

#[test]
fn leave_list_empty_renders_no_types_notice() {
    let rendered = render(leave, lp(Fake::empty()));
    assert_has(&rendered, "Your leave");
    assert_has(
        &rendered,
        "No leave types are available yet. Ask HR to assign a leave policy to your engagement.",
    );
    assert_lacks(&rendered, "Leave balances");
    assert_lacks(&rendered, "Annual leave");
}

#[test]
fn leave_list_unavailable_renders_error_and_retry() {
    let rendered = render(
        leave,
        lp(Fake::failing(PeopleError::Unavailable(
            "leave store is down".to_owned(),
        ))),
    );
    assert_has(&rendered, "leave store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "No leave types are available yet.");
}

#[test]
fn overtime_list_renders_rows() {
    let rendered = render(overtime, lp(Fake::sample()));
    assert_has(&rendered, "Overtime");
    assert_has(&rendered, "Overtime requests");
    assert_has(&rendered, "Release work");
    assert_has(
        &rendered,
        "draft · 2026-11-28T08:00 – 2026-11-28T10:00 · advance",
    );
    assert_has(&rendered, "90 min");
    assert_has(&rendered, "1 of 1 overtime requests");
    assert_has(&rendered, "Search overtime");
    assert_has(&rendered, "Manage");
}

#[test]
fn overtime_list_empty_renders_empty_state() {
    let rendered = render(overtime, lp(Fake::empty()));
    assert_has(&rendered, "No overtime requests yet");
    assert_has(
        &rendered,
        "Overtime requests will appear here as soon as they arrive.",
    );
    assert_lacks(&rendered, "Release work");
}

#[test]
fn overtime_list_unavailable_renders_error_and_retry() {
    let rendered = render(
        overtime,
        lp(Fake::failing(PeopleError::Unavailable(
            "overtime store is down".to_owned(),
        ))),
    );
    assert_has(&rendered, "overtime store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "No overtime requests yet");
}

#[test]
fn payslip_list_renders_rows() {
    let rendered = render(payslips, lp(Fake::sample()));
    assert_has(&rendered, "My payslips");
    assert_has(&rendered, "Ada Lovelace");
    assert_has(&rendered, "2026-01-31 · Revision 2");
    assert_has(&rendered, "900.00 THB");
    assert_has(&rendered, "Grace Hopper");
    assert_has(&rendered, "1,800.00 THB");
    assert_has(&rendered, "950.00 THB");
    assert_has(&rendered, "3 of 3 payslips");
    assert_has(&rendered, "Search payslips");
}

#[test]
fn run_payslip_list_renders_only_run_rows() {
    let rendered = render(run_payslips, rp(Fake::sample(), "run-1"));
    assert_has(&rendered, "Run payslips");
    assert_has(&rendered, "2 of 2 payslips");
    assert_has(&rendered, "900.00 THB");
    assert_has(&rendered, "1,800.00 THB");
    assert_lacks(&rendered, "950.00 THB");
}

#[test]
fn payslip_list_empty_renders_empty_state() {
    let rendered = render(payslips, lp(Fake::empty()));
    assert_has(&rendered, "My payslips");
    assert_has(&rendered, "No issued payslips yet");
    assert_has(
        &rendered,
        "Issued employee payslips will appear here after a payroll run is posted.",
    );
    assert_lacks(&rendered, "Ada Lovelace");
}

#[test]
fn run_payslip_list_empty_renders_run_empty_state() {
    let rendered = render(run_payslips, rp(Fake::empty(), "run-1"));
    assert_has(&rendered, "Run payslips");
    assert_has(&rendered, "No payslips for this run yet");
    assert_has(
        &rendered,
        "Issued copies for this run will appear here.",
    );
}

#[test]
fn payslip_record_renders_detail() {
    let rendered = render(payslip, rp(Fake::sample(), "payslip-1"));
    assert_has(&rendered, "Issued payslip");
    assert_has(&rendered, "Ada Lovelace");
    assert_has(&rendered, "Engineer");
    assert_has(&rendered, "Acme Co");
    assert_has(&rendered, "2026-01-01 – 2026-01-31");
    assert_has(&rendered, "1,000.00 THB");
    assert_has(&rendered, "100.00 THB");
    assert_has(&rendered, "900.00 THB");
    assert_has(&rendered, "Calculation");
    assert_has(&rendered, "Base wages · earning");
    assert_has(&rendered, "Dated Thai payroll calculation · thai-payroll-v1.");
    assert_has(&rendered, "settled");
    assert_has(&rendered, "confirmed");
    assert_has(&rendered, "cafe1234");
    assert_has(&rendered, "Download issued payslip");
}

#[test]
fn payslip_record_not_found_renders_error() {
    let rendered = render(payslip, rp(Fake::sample(), "gone"));
    assert_has(&rendered, "Issued payslip");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Ada Lovelace");
    assert_lacks(&rendered, "Download issued payslip");
}

#[test]
fn benefits_list_renders_workspace() {
    let rendered = render(benefits, lp(Fake::sample()));
    assert_has(&rendered, "Benefits");
    assert_has(&rendered, "Benefit plans");
    assert_has(&rendered, "Health Plus");
    assert_has(
        &rendered,
        "Acme Insurance · family · published · 2026-01-01",
    );
    assert_has(&rendered, "500.00 THB");
    assert_has(&rendered, "Enrollment windows");
    assert_has(&rendered, "2026 enrollment");
    assert_has(&rendered, "2026-01-01 · 2026-01-31 · open");
    assert_has(&rendered, "2026-02-01");
    assert_has(&rendered, "Elections");
    assert_has(&rendered, "Ada Lovelace · elected · 2026-02-01");
    assert_has(&rendered, "Ada Lovelace · submitted · 2026-02-01");
    assert_has(&rendered, "2 of 2 elections");
    assert_has(&rendered, "Dependents");
    assert_has(&rendered, "Ada Junior");
    assert_has(&rendered, "child · 2020-05-01 · pending");
}

#[test]
fn my_benefits_list_renders_title_and_rows() {
    let rendered = render(my_benefits, lp(Fake::sample()));
    assert_has(&rendered, "My benefits");
    assert_has(&rendered, "Benefit plans");
    assert_has(&rendered, "Health Plus");
    assert_has(&rendered, "Elections");
    assert_has(&rendered, "2 of 2 elections");
}

#[test]
fn benefits_list_empty_renders_empty_sections() {
    let rendered = render(benefits, lp(Fake::empty()));
    assert_has(&rendered, "Benefits");
    assert_has(&rendered, "No benefit plans yet.");
    assert_has(&rendered, "No enrollment windows yet.");
    assert_has(&rendered, "No elections yet.");
    assert_has(&rendered, "No dependents yet.");
    assert_lacks(&rendered, "Health Plus");
}

#[test]
fn benefits_list_unavailable_renders_error_and_retry() {
    let rendered = render(
        benefits,
        lp(Fake::failing(PeopleError::Unavailable(
            "benefits store is down".to_owned(),
        ))),
    );
    assert_has(&rendered, "benefits store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "No benefit plans yet.");
}

#[test]
fn benefit_record_renders_detail() {
    let rendered = render(benefit, rp(Fake::sample(), "election-1"));
    assert_has(&rendered, "Benefit election");
    assert_has(&rendered, "Health Plus");
    assert_has(&rendered, "Ada Lovelace");
    assert_has(&rendered, "family");
    assert_has(&rendered, "elected");
    assert_has(&rendered, "500.00 THB");
    assert_has(&rendered, "800.00 THB");
    assert_has(&rendered, "2026-02-01");
    assert_has(&rendered, "published");
    assert_has(&rendered, "History");
    assert_has(&rendered, "create · elected · user-1 · Elect coverage");
}

#[test]
fn benefit_record_not_found_renders_error() {
    let rendered = render(benefit, rp(Fake::sample(), "gone"));
    assert_has(&rendered, "Benefit election");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "create · elected · user-1 · Elect coverage");
}



