use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_people_product_ui::port::{
    AccessEntriesPage, AccessEntry, AccessMetadata, AccessNode, AccessRoleRow, AdvanceItem,
    AdvanceOption, AdvanceWorkspace, BenefitDependent,
    BenefitDetail, BenefitDetailElection, BenefitElection, BenefitEvent,
    BenefitPlan, BenefitWindow, BenefitWorkspace, ExplorerDetail, Fut, HrTopicData, HrTopicRow,
    LeaveBalance,
    LeaveAdminCreated, LeaveAdminData, LeaveCalendar, LeaveCancel, LeaveCancelled,
    LeaveCommand, LeaveCommanded, LeaveDetail, LeaveHoliday,
    LeaveItem, LeaveSettingsData, LeaveSummary, LeaveType, LeaveTypeCreate,
    LifecycleCase, LifecycleData, LifecycleNode, LifecycleOwner,
    LifecycleSettings, LifecycleTask, NamedRow, OrgDraft, OrgDraftDefinition, OrgDraftItem,
    OrgDraftRequest, OrgDraftView, OrgRecentDraft, OvertimeDetails, OvertimeItem, OvertimePage,
    PayrollMonthRow,
    PayslipComponent, PayslipDetail, PayslipItem, PayslipPage, PayrollSummary, PeopleError,
    PeoplePort, Person,
    PersonPage, PersonProfile, PersonSave, PersonSaved, PostingOptions, ProfileFields,
    RecoveryEvent, RecoveryItem, RecoveryWorkspace, Run, RunPage, ThaiConfiguration,
    payroll_month_ok,
};
use erpx_people_product_ui::screens::{
    AdvanceList, AdvanceRecord, BenefitPlanRecordSection, BenefitRecord, BenefitRecordSection,
    BenefitsList, ClearanceRecord,
    ExplorerList, HrSettingsList, LeaveAdmin, LeaveList, MoveReview, MyBenefitsList, OrgDraftList,
    OvertimeList, PayslipList, PayslipRecord, PayrollDashboard, PayrollMonthRecord,
    PayrollSettings, PeopleHome, PersonCreate, PersonList, PersonRecord, PersonRecordSection,
    RecoveryList,
    RecoveryRecord, RunList, RunPayslipList, RunRecord, RunRecordSection, UnassignedRecord,
    UsersAccessLanding,
    UsersAccessTeams, UsersAccessUsers,
    benefit_plan_list_path,
    benefit_plan_record_section_ok,
    benefit_record_list_path, benefit_record_section_ok, person_record_list_path,
    person_record_section_ok, run_record_list_path, run_record_section_ok,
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

#[derive(Clone)]
struct S {
    port: Arc<dyn PeoplePort>,
    slug: String,
    id: String,
    section: String,
}

impl PartialEq for S {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port)
            && self.slug == other.slug
            && self.id == other.id
            && self.section == other.section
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

fn sp(fake: Fake, id: &str, section: &str) -> S {
    S {
        port: Arc::new(fake),
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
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

fn payroll_settings(p: P) -> Element {
    PayrollSettings(p.port, p.slug)
}

fn payroll_dashboard(p: P) -> Element {
    PayrollDashboard(p.port, p.slug)
}

fn hr_settings(p: P) -> Element {
    HrSettingsList(p.port, p.slug)
}

fn run_payslips(p: R) -> Element {
    RunPayslipList(p.port, p.slug, p.id)
}

fn payslip(p: R) -> Element {
    PayslipRecord(p.port, p.slug, p.id)
}

fn recoveries(p: P) -> Element {
    RecoveryList(p.port, p.slug)
}

fn recovery(p: R) -> Element {
    RecoveryRecord(p.port, p.slug, p.id)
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

fn clearance(p: R) -> Element {
    ClearanceRecord(p.port, p.slug, p.id)
}

fn payroll_month(p: R) -> Element {
    PayrollMonthRecord(p.port, p.slug, p.id)
}

fn benefit_section(p: S) -> Element {
    BenefitRecordSection(p.port, p.slug, p.id, p.section)
}

fn benefit_plan_section(p: S) -> Element {
    BenefitPlanRecordSection(p.port, p.slug, p.id, p.section)
}

fn unassigned(p: S) -> Element {
    UnassignedRecord(p.port, p.slug, p.id, p.section)
}

fn person_section(p: S) -> Element {
    PersonRecordSection(p.port, p.slug, p.id, p.section)
}

fn run_section(p: S) -> Element {
    RunRecordSection(p.port, p.slug, p.id, p.section)
}

fn teams(p: P) -> Element {
    UsersAccessTeams(p.port, p.slug)
}

fn landing(p: P) -> Element {
    UsersAccessLanding(p.port, p.slug)
}

fn explorer(p: P) -> Element {
    ExplorerList(p.port, p.slug)
}

fn org_drafts(p: P) -> Element {
    OrgDraftList(p.port, p.slug)
}

fn users(p: P) -> Element {
    UsersAccessUsers(p.port, p.slug)
}

fn advances(p: P) -> Element {
    AdvanceList(p.port, p.slug)
}

fn advance(p: R) -> Element {
    AdvanceRecord(p.port, p.slug, p.id)
}

#[derive(Clone)]
struct M {
    port: Arc<dyn PeoplePort>,
    slug: String,
    kind: String,
    id: String,
    target_kind: String,
    target_id: String,
}

impl PartialEq for M {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port)
            && self.slug == other.slug
            && self.kind == other.kind
            && self.id == other.id
            && self.target_kind == other.target_kind
            && self.target_id == other.target_id
    }
}

fn mp(fake: Fake, kind: &str, id: &str, target_kind: &str, target_id: &str) -> M {
    M {
        port: Arc::new(fake),
        slug: "acme".to_owned(),
        kind: kind.to_owned(),
        id: id.to_owned(),
        target_kind: target_kind.to_owned(),
        target_id: target_id.to_owned(),
    }
}

fn move_review(p: M) -> Element {
    MoveReview(p.port, p.slug, p.kind, p.id, p.target_kind, p.target_id)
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

fn sample_recovery() -> RecoveryItem {
    RecoveryItem {
        id: "recovery-1".to_owned(),
        status: "consent_pending".to_owned(),
        version: 2,
        employee_user_id: "user-1".to_owned(),
        person_id: "person-1".to_owned(),
        engagement_id: "engagement-1".to_owned(),
        requested_by: "user-2".to_owned(),
        reviewed_by: None,
        amount_minor: 125_000,
        installment_count: 4,
        first_deduction_period: "2026-03-01".to_owned(),
        reason: "Duplicate wage payment in January payroll".to_owned(),
        source_ref: "source-ref-001".to_owned(),
        original_run_id: "run-1".to_owned(),
        original_item_id: "item-1".to_owned(),
        journal_id: None,
        legal_basis_ref: None,
        legal_name: "Ada Lovelace".to_owned(),
    }
}

fn sample_advance() -> AdvanceItem {
    AdvanceItem {
        id: "advance-1".to_owned(),
        engagement_id: "engagement-1".to_owned(),
        person_id: "person-1".to_owned(),
        status: "pending".to_owned(),
        version: 1,
        amount_minor: 100_000,
        installment_count: 3,
        first_deduction_period: "2026-02-01".to_owned(),
        currency: "THB".to_owned(),
        reason: "School fees due this term".to_owned(),
        requested_by: "requester-1".to_owned(),
        legal_name: "Ada Lovelace".to_owned(),
        job_title: "Cashier".to_owned(),
        pay_group_id: Some("group-1".to_owned()),
    }
}

fn sample_advances(actor: &str, permissions: &[&str], offered: bool) -> AdvanceWorkspace {
    AdvanceWorkspace {
        actor_id: actor.to_owned(),
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        items: vec![sample_advance()],
        options: if offered {
            vec![AdvanceOption {
                engagement_id: "engagement-1".to_owned(),
                legal_name: "Ada Lovelace".to_owned(),
                currency: "THB".to_owned(),
                pay_group_id: "group-1".to_owned(),
            }]
        } else {
            Vec::new()
        },
    }
}

fn sample_payroll_months() -> Vec<PayrollMonthRow> {
    vec![
        PayrollMonthRow {
            pay_month: "2026-01".to_owned(),
            currency: "THB".to_owned(),
            run_count: 2,
            headcount: 3,
            gross_minor: 100_000,
            deductions_minor: 10_000,
            employer_cost_minor: 5_000,
            net_minor: 90_000,
        },
        PayrollMonthRow {
            pay_month: "2026-01".to_owned(),
            currency: "USD".to_owned(),
            run_count: 1,
            headcount: 1,
            gross_minor: 2_500,
            deductions_minor: 0,
            employer_cost_minor: 0,
            net_minor: 2_500,
        },
    ]
}

fn sample_access_entry(id: &str, kind: &str, label: &str) -> AccessEntry {
    AccessEntry {
        id: id.to_owned(),
        kind: kind.to_owned(),
        label: label.to_owned(),
        email: None,
        user_id: None,
        person_id: None,
        connection_id: None,
        external_id: None,
        source: "ERPX".to_owned(),
        status: "active".to_owned(),
        account: "ERPX account".to_owned(),
        sync: "Local record".to_owned(),
        access_status: None,
        nodes: vec!["company-1".to_owned()],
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

fn sample_leave_detail() -> LeaveDetail {
    LeaveDetail {
        id: "leave-2".to_owned(),
        number: "LV-2".to_owned(),
        start_date: "2027-01-05".to_owned(),
        end_date: None,
        units: Some(1.0),
        days: 1,
        state: "pending".to_owned(),
        cancellation_state: None,
        decision_note: None,
        leave_type_id: Some("type-1".to_owned()),
        handover_note: String::new(),
        version: 2,
        permitted_actions: vec![
            "cancel".to_owned(),
            "approve".to_owned(),
            "reject".to_owned(),
        ],
    }
}

fn sample_lifecycle() -> LifecycleData {
    LifecycleData {
        cases: vec![LifecycleCase {
            id: "case-1".to_owned(),
            kind: "offboarding".to_owned(),
            status: "scheduled".to_owned(),
            version: 3,
            person_id: "person-1".to_owned(),
            engagement_id: "eng-1".to_owned(),
            effective_at: 1000,
            departure_reason: Some("retirement".to_owned()),
            cutoff_effective: false,
        }],
        tasks: vec![
            LifecycleTask {
                id: "task-1".to_owned(),
                position_id: None,
                case_id: Some("case-1".to_owned()),
                clearance_type: Some("payroll".to_owned()),
                title: "Payroll check".to_owned(),
                status: "pending".to_owned(),
                version: 1,
                assignee_id: None,
                due_date: None,
            },
            LifecycleTask {
                id: "task-2".to_owned(),
                position_id: None,
                case_id: Some("other".to_owned()),
                clearance_type: Some("kit".to_owned()),
                title: "Kit return".to_owned(),
                status: "pending".to_owned(),
                version: 1,
                assignee_id: None,
                due_date: None,
            },
        ],
        positions: Vec::new(),
        nodes: Vec::new(),
        roster: Vec::new(),
        clearance_owners: vec![LifecycleOwner {
            id: "owner-1".to_owned(),
            name: "Pat".to_owned(),
            payroll: true,
            finance: false,
            equipment: true,
        }],
        can_prepare: false,
        can_manage: true,
        can_review: false,
        settings: LifecycleSettings::default(),
        purchase: None,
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

#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    waker: Mutex<Option<Waker>>,
}

impl Gate {
    fn open(&self) {
        *self.open.lock().expect("gate lock") = true;
        if let Some(wake) = self.waker.lock().expect("gate lock").take() {
            wake.wake();
        }
    }
}

struct GateWait {
    gate: Arc<Gate>,
}

impl Future for GateWait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if *self.gate.open.lock().expect("gate lock") {
            return Poll::Ready(());
        }
        *self.gate.waker.lock().expect("gate lock") = Some(cx.waker().clone());
        if *self.gate.open.lock().expect("gate lock") {
            return Poll::Ready(());
        }
        Poll::Pending
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CreateOutcome {
    Saved,
    Unavailable,
    Pending,
}

#[derive(Clone)]
enum LeaveOutcome {
    Saved,
    Pending,
    Fail(PeopleError),
}

struct Fake {
    people: Vec<Person>,
    runs: Vec<Run>,
    payslips: Vec<PayslipItem>,
    leave: LeaveSummary,
    overtime: Vec<OvertimeItem>,
    benefits: BenefitWorkspace,
    benefit_detail: BenefitDetail,
    benefit_detail2: Option<BenefitDetail>,
    benefit_detail_fail: Option<PeopleError>,
    fail: Option<PeopleError>,
    create_calls: Arc<AtomicUsize>,
    create_outcome: CreateOutcome,
    list_gate: Option<Arc<Gate>>,
    get_person_gate: Option<Arc<Gate>>,
    list_calls: Arc<AtomicUsize>,
    get_person_calls: Arc<AtomicUsize>,
    benefit_detail_calls: Arc<AtomicUsize>,
    benefits_calls: Arc<AtomicUsize>,
    explorer_calls: Arc<AtomicUsize>,
    explorer_detail: Option<ExplorerDetail>,
    posting_options: PostingOptions,
    posting_fail: Option<PeopleError>,
    thai_config: ThaiConfiguration,
    thai_fail: Option<PeopleError>,
    posting_calls: Arc<AtomicUsize>,
    thai_calls: Arc<AtomicUsize>,
    leave_detail: LeaveDetail,
    leave_detail_fail: Option<PeopleError>,
    cancel_outcome: LeaveOutcome,
    decide_outcome: LeaveOutcome,
    cancel_calls: Arc<AtomicUsize>,
    decide_calls: Arc<AtomicUsize>,
    lifecycle: LifecycleData,
    lifecycle_calls: Arc<AtomicUsize>,
    recoveries: RecoveryWorkspace,
    recoveries_calls: Arc<AtomicUsize>,
    hr_topics: Vec<String>,
    hr_topic_rows: HashMap<String, Vec<HrTopicRow>>,
    hr_calls: Arc<AtomicUsize>,
    hr_topic_calls: Arc<AtomicUsize>,
    payroll_months: Vec<PayrollMonthRow>,
    payroll_month_calls: Arc<AtomicUsize>,
    summary: PayrollSummary,
    summary_calls: Arc<AtomicUsize>,
    access_entries: Vec<AccessEntry>,
    access_calls: Arc<AtomicUsize>,
    access_list_calls: Arc<AtomicUsize>,
    org_view: Option<OrgDraftView>,
    org_calls: Arc<AtomicUsize>,
    advances: AdvanceWorkspace,
    advances_calls: Arc<AtomicUsize>,
    run_calls: Arc<AtomicUsize>,
    leave_settings: Arc<Mutex<LeaveSettingsData>>,
    leave_settings_calls: Arc<AtomicUsize>,
    leave_type_calls: Arc<Mutex<Vec<(LeaveTypeCreate, String)>>>,
    leave_admin: LeaveAdminData,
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
            benefit_detail2: None,
            benefit_detail_fail: None,
            fail: None,
            create_calls: Arc::new(AtomicUsize::new(0)),
            create_outcome: CreateOutcome::Saved,
            list_gate: None,
            get_person_gate: None,
            list_calls: Arc::new(AtomicUsize::new(0)),
            get_person_calls: Arc::new(AtomicUsize::new(0)),
            benefit_detail_calls: Arc::new(AtomicUsize::new(0)),
            benefits_calls: Arc::new(AtomicUsize::new(0)),
            explorer_calls: Arc::new(AtomicUsize::new(0)),
            explorer_detail: None,
            posting_options: PostingOptions {
                charts: vec![NamedRow {
                    id: "chart-1".to_owned(),
                    label: "Main Chart".to_owned(),
                }],
                periods: Vec::new(),
                accounts: Vec::new(),
                mappings: Vec::new(),
                groups: Vec::new(),
            },
            posting_fail: None,
            thai_config: ThaiConfiguration {
                profiles: Vec::new(),
                employees: Vec::new(),
            },
            thai_fail: None,
            posting_calls: Arc::new(AtomicUsize::new(0)),
            thai_calls: Arc::new(AtomicUsize::new(0)),
            leave_detail: sample_leave_detail(),
            leave_detail_fail: None,
            cancel_outcome: LeaveOutcome::Saved,
            decide_outcome: LeaveOutcome::Saved,
            cancel_calls: Arc::new(AtomicUsize::new(0)),
            decide_calls: Arc::new(AtomicUsize::new(0)),
            lifecycle: sample_lifecycle(),
            lifecycle_calls: Arc::new(AtomicUsize::new(0)),
            recoveries: RecoveryWorkspace {
                actor_id: "user-1".to_owned(),
                permissions: vec!["self.requests".to_owned()],
                items: vec![sample_recovery()],
                events: vec![RecoveryEvent {
                    id: "event-1".to_owned(),
                    recovery_id: "recovery-1".to_owned(),
                }],
                policy_version: "recovery-policy-v1".to_owned(),
            },
            recoveries_calls: Arc::new(AtomicUsize::new(0)),
            hr_topics: vec![
                "levels".to_owned(),
                "leave".to_owned(),
                "pay-groups".to_owned(),
            ],
            hr_topic_rows: HashMap::from([(
                "levels".to_owned(),
                vec![HrTopicRow {
                    id: "level-1".to_owned(),
                    label: "Senior Engineer".to_owned(),
                    sub: "L5 · active".to_owned(),
                }],
            )]),
            hr_calls: Arc::new(AtomicUsize::new(0)),
            hr_topic_calls: Arc::new(AtomicUsize::new(0)),
            payroll_months: sample_payroll_months(),
            payroll_month_calls: Arc::new(AtomicUsize::new(0)),
            summary: PayrollSummary {
                people: 12,
                active: 9,
                contractors: 3,
                payroll_runs: 4,
                pending_leave: 5,
            },
            summary_calls: Arc::new(AtomicUsize::new(0)),
            access_entries: vec![
                sample_access_entry("group:1", "group", "Crew"),
                sample_access_entry("person:1", "person", "Ada Lovelace"),
                sample_access_entry("identity:1", "identity", "Northstar Identity"),
            ],
            access_calls: Arc::new(AtomicUsize::new(0)),
            access_list_calls: Arc::new(AtomicUsize::new(0)),
            org_view: None,
            org_calls: Arc::new(AtomicUsize::new(0)),
            advances: sample_advances("approver-1", &["payroll.approve"], true),
            advances_calls: Arc::new(AtomicUsize::new(0)),
            run_calls: Arc::new(AtomicUsize::new(0)),
            leave_settings: Arc::new(Mutex::new(LeaveSettingsData {
                types: vec![LeaveType {
                    id: "leave-type-sick".to_owned(),
                    name: "Sick leave".to_owned(),
                    tracked: true,
                }],
                policies: Vec::new(),
                calendars: Vec::new(),
                engagements: Vec::new(),
                assignments: Vec::new(),
                eligibilities: Vec::new(),
                holidays: Vec::new(),
            })),
            leave_settings_calls: Arc::new(AtomicUsize::new(0)),
            leave_type_calls: Arc::new(Mutex::new(Vec::new())),
            leave_admin: LeaveAdminData {
                calendars: vec![LeaveCalendar {
                    id: "cal-1".to_owned(),
                    name: "Thailand holidays".to_owned(),
                }],
            },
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
            recoveries: RecoveryWorkspace {
                actor_id: "user-1".to_owned(),
                permissions: Vec::new(),
                items: Vec::new(),
                events: Vec::new(),
                policy_version: String::new(),
            },
            payroll_months: Vec::new(),
            payroll_month_calls: Arc::new(AtomicUsize::new(0)),
            get_person_gate: None,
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
            payroll_months: sample_payroll_months(),
            payroll_month_calls: Arc::new(AtomicUsize::new(0)),
            get_person_gate: None,
            ..Self::sample()
        }
    }

    fn failing(error: PeopleError) -> Self {
        Self {
            fail: Some(error),
            payroll_months: sample_payroll_months(),
            payroll_month_calls: Arc::new(AtomicUsize::new(0)),
            get_person_gate: None,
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
        self.list_calls.fetch_add(1, Ordering::SeqCst);
        match &self.list_gate {
            Some(gate) => {
                let gate = gate.clone();
                let fail = self.fail.clone();
                let people = self.people.clone();
                Box::pin(async move {
                    GateWait { gate }.await;
                    match fail {
                        Some(error) => Err(error),
                        None => Ok(PersonPage { items: people }),
                    }
                })
            }
            None => self.ready(PersonPage {
                items: self.people.clone(),
            }),
        }
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        self.get_person_calls.fetch_add(1, Ordering::SeqCst);
        match &self.get_person_gate {
            Some(gate) => {
                let gate = gate.clone();
                let fail = self.fail.clone();
                let found = self.people.iter().find(|person| person.id == id).cloned();
                Box::pin(async move {
                    GateWait { gate }.await;
                    match fail {
                        Some(error) => Err(error),
                        None => Ok(found),
                    }
                })
            }
            None => {
                let found = self.people.iter().find(|person| person.id == id).cloned();
                self.ready(found)
            }
        }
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

    fn get_payroll_summary<'a>(&'a self) -> Fut<'a, PayrollSummary> {
        self.summary_calls.fetch_add(1, Ordering::SeqCst);
        self.ready(self.summary.clone())
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        self.run_calls.fetch_add(1, Ordering::SeqCst);
        let found = self.runs.iter().find(|run| run.id == id).cloned();
        self.ready(found)
    }

    fn get_leave_summary<'a>(&'a self) -> Fut<'a, LeaveSummary> {
        self.ready(self.leave.clone())
    }

    fn get_leave<'a>(&'a self, id: &'a str) -> Fut<'a, LeaveDetail> {
        if let Some(error) = &self.leave_detail_fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        if self.leave_detail.id == id {
            self.ready(self.leave_detail.clone())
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

    fn cancel_leave<'a>(&'a self, req: &'a LeaveCancel, _key: &'a str) -> Fut<'a, LeaveCancelled> {
        self.cancel_calls.fetch_add(1, Ordering::SeqCst);
        match &self.cancel_outcome {
            LeaveOutcome::Saved => self.ready(LeaveCancelled {
                id: req.id.clone(),
                state: "cancelled".to_owned(),
                cancellation_state: None,
                version: req.expected_version + 1,
            }),
            LeaveOutcome::Pending => {
                Box::pin(std::future::pending::<Result<LeaveCancelled, PeopleError>>())
            }
            LeaveOutcome::Fail(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
        }
    }

    fn decide_leave<'a>(
        &'a self,
        req: &'a LeaveCommand,
        _key: &'a str,
    ) -> Fut<'a, LeaveCommanded> {
        self.decide_calls.fetch_add(1, Ordering::SeqCst);
        match &self.decide_outcome {
            LeaveOutcome::Saved => self.ready(LeaveCommanded {
                id: req.id.clone(),
                state: if req.action == "approve" {
                    "approved".to_owned()
                } else {
                    "rejected".to_owned()
                },
                cancellation_state: None,
                version: req.expected_version + 1,
            }),
            LeaveOutcome::Pending => {
                Box::pin(std::future::pending::<Result<LeaveCommanded, PeopleError>>())
            }
            LeaveOutcome::Fail(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
        }
    }

    fn list_overtime<'a>(&'a self) -> Fut<'a, OvertimePage> {
        self.ready(OvertimePage {
            items: self.overtime.clone(),
        })
    }

    fn list_advances<'a>(&'a self) -> Fut<'a, AdvanceWorkspace> {
        self.advances_calls.fetch_add(1, Ordering::SeqCst);
        self.ready(self.advances.clone())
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

    fn get_payroll_month<'a>(&'a self, month: &'a str) -> Fut<'a, Vec<PayrollMonthRow>> {
        self.payroll_month_calls.fetch_add(1, Ordering::SeqCst);
        let rows = self
            .payroll_months
            .iter()
            .filter(|row| row.pay_month == month)
            .cloned()
            .collect();
        self.ready(rows)
    }

    fn get_benefits<'a>(&'a self, _personal: bool) -> Fut<'a, BenefitWorkspace> {
        self.benefits_calls.fetch_add(1, Ordering::SeqCst);
        self.ready(self.benefits.clone())
    }

    fn get_benefit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, BenefitDetail> {
        self.benefit_detail_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.benefit_detail_fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        if self.benefit_detail.election.id == id {
            self.ready(self.benefit_detail.clone())
        } else if self
            .benefit_detail2
            .as_ref()
            .is_some_and(|detail| detail.election.id == id)
        {
            self.ready(self.benefit_detail2.clone().expect("checked detail"))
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

    fn get_lifecycle<'a>(&'a self) -> Fut<'a, LifecycleData> {
        self.lifecycle_calls.fetch_add(1, Ordering::SeqCst);
        self.ready(self.lifecycle.clone())
    }

    fn list_recoveries<'a>(&'a self) -> Fut<'a, RecoveryWorkspace> {
        self.recoveries_calls.fetch_add(1, Ordering::SeqCst);
        self.ready(self.recoveries.clone())
    }

    fn list_hr_topics<'a>(&'a self) -> Fut<'a, Vec<String>> {
        self.hr_calls.fetch_add(1, Ordering::SeqCst);
        self.ready(self.hr_topics.clone())
    }

    fn get_hr_topic<'a>(&'a self, topic: &'a str) -> Fut<'a, HrTopicData> {
        self.hr_topic_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        match self.hr_topic_rows.get(topic) {
            Some(rows) => self.ready(HrTopicData {
                topic: topic.to_owned(),
                rows: rows.clone(),
            }),
            None => Box::pin(async move { Err(PeopleError::NotFound) }),
        }
    }

    fn get_access_metadata<'a>(&'a self) -> Fut<'a, AccessMetadata> {
        self.access_calls.fetch_add(1, Ordering::SeqCst);
        self.ready(AccessMetadata {
            tree: vec![AccessNode {
                id: "company-1".to_owned(),
                parent_id: None,
                kind: "company".to_owned(),
                label: "Acme".to_owned(),
                source: "ERPX".to_owned(),
                status: "active".to_owned(),
                child_count: 0,
            }],
            root: "company-1".to_owned(),
            full_directory: false,
            can_manage: false,
            current_user_id: "user-1".to_owned(),
            roles: vec![AccessRoleRow {
                id: "hr_admin".to_owned(),
                name: "HR Admin".to_owned(),
            }],
            scope_kind: "holding".to_owned(),
            scope_node_id: None,
        })
    }

    fn list_access_entries<'a>(
        &'a self,
        node: &'a str,
        _query: &'a str,
        _cursor: &'a str,
    ) -> Fut<'a, AccessEntriesPage> {
        self.access_list_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        if node != "company-1" {
            return Box::pin(async move { Err(PeopleError::NotFound) });
        }
        self.ready(AccessEntriesPage {
            items: self.access_entries.clone(),
            total: self.access_entries.len() as i64,
            next_cursor: None,
        })
    }

    fn get_posting_options<'a>(&'a self) -> Fut<'a, PostingOptions> {
        self.posting_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.posting_fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        self.ready(self.posting_options.clone())
    }

    fn get_thai_configuration<'a>(&'a self) -> Fut<'a, ThaiConfiguration> {
        self.thai_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.thai_fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        self.ready(self.thai_config.clone())
    }

    fn get_explorer_detail<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        tab: &'a str,
    ) -> Fut<'a, ExplorerDetail> {
        self.explorer_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(detail) = &self.explorer_detail {
            return self.ready(detail.clone());
        }
        self.ready(ExplorerDetail {
            kind: kind.to_owned(),
            id: id.to_owned(),
            tab: tab.to_owned(),
            tabs: vec!["Overview".to_owned(), "Positions".to_owned()],
        })
    }

    fn get_org_draft<'a>(&'a self, _key: &'a str) -> Fut<'a, OrgDraftView> {
        self.org_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        match &self.org_view {
            Some(view) => self.ready(view.clone()),
            None => Box::pin(async move { Err(PeopleError::NotFound) }),
        }
    }

    fn get_leave_admin<'a>(&'a self) -> Fut<'a, LeaveAdminData> {
        self.ready(self.leave_admin.clone())
    }

    fn get_leave_settings<'a>(&'a self) -> Fut<'a, LeaveSettingsData> {
        self.leave_settings_calls.fetch_add(1, Ordering::SeqCst);
        let found = self
            .leave_settings
            .lock()
            .expect("leave settings lock")
            .clone();
        self.ready(found)
    }

    fn create_leave_type<'a>(
        &'a self,
        req: &'a LeaveTypeCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        self.leave_type_calls
            .lock()
            .expect("leave type calls lock")
            .push((req.clone(), key.to_owned()));
        self.leave_settings
            .lock()
            .expect("leave settings lock")
            .types
            .push(LeaveType {
                id: "leave-type-new".to_owned(),
                name: req.name.clone(),
                tracked: req.tracked,
            });
        self.ready(LeaveAdminCreated {
            id: "leave-type-new".to_owned(),
        })
    }

    fn create_person<'a>(&'a self, _req: &'a PersonSave, _key: &'a str) -> Fut<'a, PersonSaved> {
        self.create_calls.fetch_add(1, Ordering::SeqCst);
        match self.create_outcome {
            CreateOutcome::Saved => self.ready(PersonSaved {
                id: "person-new".to_owned(),
                version: 1,
            }),
            CreateOutcome::Unavailable => Box::pin(async move {
                Err(PeopleError::Unavailable("people store is down".to_owned()))
            }),
            CreateOutcome::Pending => {
                Box::pin(std::future::pending::<Result<PersonSaved, PeopleError>>())
            }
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
fn people_home_shows_retry_block_only_for_denied_or_down_tiles() {
    let denied = render(home, lp(Fake::failing(PeopleError::Unauthorized)));
    assert!(
        denied.texts.iter().any(|text| text == "Sign-in required"),
        "missing standalone sign-in title in texts {:?}",
        denied.short_texts()
    );
    assert_has(&denied, "Try again");
    let down = render(
        home,
        lp(Fake::failing(PeopleError::Unavailable(
            "people store is down".to_owned(),
        ))),
    );
    assert_has(&down, "people store is down");
    assert_has(&down, "Try again");
    let gone = render(home, lp(Fake::failing(PeopleError::NotFound)));
    assert_has(&gone, "That record was not found.");
    assert_lacks(&gone, "Try again");
    let mut gated = Fake::sample();
    gated.list_gate = Some(Arc::new(Gate::default()));
    let loading = render(home, lp(gated));
    assert_has(&loading, "Loading");
    assert_lacks(&loading, "Try again");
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
fn person_record_restricted_hides_lifecycle_panel() {
    let restricted = render(person, rp(Fake::restricted(), "person-9"));
    assert_has(&restricted, "Restricted profile");
    assert_lacks(&restricted, "Lifecycle");
    assert_lacks(&restricted, "Person lifecycle");
    assert_lacks(&restricted, "No lifecycle cases for this person.");
    assert_lacks(&restricted, "offboarding · scheduled");
    assert_lacks(&restricted, "case-1");
    let authorized = render(person, rp(Fake::sample(), "person-1"));
    assert_has(&authorized, "Ada Lovelace");
    assert_has(&authorized, "Lifecycle");
    assert_has(&authorized, "offboarding · scheduled");
    assert_has(&authorized, "case-1");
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
    assert_has(&rendered, "Elections");
    assert_has(&rendered, "Ada Lovelace · elected · 2026-02-01");
    assert_has(&rendered, "Ada Lovelace · submitted · 2026-02-01");
    assert_has(&rendered, "2 of 2 elections");
    assert_lacks(&rendered, "Benefit plans");
    assert_lacks(&rendered, "Acme Insurance · family · published · 2026-01-01");
    assert_lacks(&rendered, "2026 enrollment");
    assert_lacks(&rendered, "Ada Junior");
    assert_lacks(&rendered, "Record actions");
    assert_lacks(&rendered, "Enrollment windows");
    assert_lacks(&rendered, "Dependents");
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
fn people_package_required_keeps_the_session_and_explains_the_missing_capability() {
    let message = "This Benefits work requires its purchased capability or retained history.";
    let rendered = render(
        benefits,
        lp(Fake::failing(PeopleError::Unavailable(message.to_owned()))),
    );
    assert_has(&rendered, message);
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
    assert_lacks(&rendered, "No benefit plans yet.");
}

#[test]
fn people_directory_and_profile_present_the_same_branch() {
    let mut fixture = Fake::sample();
    fixture.people[0].branch = "North district".to_owned();
    let id = fixture.people[0].id.clone();
    let port: Arc<dyn PeoplePort> = Arc::new(fixture);
    let slug = "acme".to_owned();
    let list = render(people, P { port: port.clone(), slug: slug.clone() });
    let detail = render(person, R { port, slug, id });
    assert_has(&list, "North district");
    assert_has(&detail, "North district");
}

#[test]
fn people_payment_only_net_is_visible_in_the_run_record() {
    let mut fixture = Fake::sample();
    fixture.runs[0].net_minor = Some(777);
    let rendered = render(run, rp(fixture, "run-1"));
    assert_has(&rendered, "7.77 THB");
    assert_lacks(&rendered, "4,280,500.00 THB");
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

#[test]
fn benefit_record_denied_role_suppresses_sensitive_actions() {
    let authorized = render(benefit, rp(Fake::sample(), "election-1"));
    assert_has(&authorized, "Available actions:");
    assert_has(&authorized, "Submit election");
    assert_has(&authorized, "Cancel");
    let mut denied = Fake::sample();
    denied.benefit_detail.can_write = false;
    denied.benefit_detail.can_review = false;
    denied.benefit_detail.is_owner = false;
    let rendered = render(benefit, rp(denied, "election-1"));
    assert_has(&rendered, "Health Plus");
    assert_lacks(&rendered, "Available actions:");
    assert_lacks(&rendered, "Submit election");
    assert_lacks(&rendered, "Cancel");
}

#[test]
fn benefit_record_stale_roles_suppress_matching_actions() {
    let mut non_owner = Fake::sample();
    non_owner.benefit_detail.is_owner = false;
    let rendered = render(benefit, rp(non_owner, "election-1"));
    assert_has(&rendered, "Available actions:");
    assert_has(&rendered, "Cancel");
    assert_lacks(&rendered, "Submit election");
    let mut non_reviewer = Fake::sample();
    non_reviewer.benefit_detail.can_review = false;
    let rendered = render(benefit, rp(non_reviewer, "election-1"));
    assert_has(&rendered, "Available actions:");
    assert_has(&rendered, "Submit election");
    assert_lacks(&rendered, "Cancel");
}

#[test]
fn benefits_list_denied_role_suppresses_sensitive_actions() {
    let authorized = render(benefits, lp(Fake::sample()));
    assert_has(&authorized, "Retire plan");
    assert_has(&authorized, "Close window");
    assert_has(&authorized, "Reject");
    assert_has(&authorized, "Choose a published plan");
    assert_has(&authorized, "Add dependent");
    let mut denied = Fake::sample();
    denied.benefits.can_write = false;
    denied.benefits.can_review = false;
    let rendered = render(benefits, lp(denied));
    assert_has(&rendered, "Health Plus");
    assert_has(&rendered, "Ada Junior");
    assert_lacks(&rendered, "Retire plan");
    assert_lacks(&rendered, "Close window");
    assert_lacks(&rendered, "Reject");
    assert_lacks(&rendered, "Choose a published plan");
    assert_lacks(&rendered, "Add dependent");
    let mut stale_reviewer = Fake::sample();
    stale_reviewer.benefits.can_review = false;
    let rendered = render(benefits, lp(stale_reviewer));
    assert_lacks(&rendered, "Retire plan");
    assert_lacks(&rendered, "Close window");
    assert_lacks(&rendered, "Reject");
    assert_has(&rendered, "Choose a published plan");
    assert_has(&rendered, "Add dependent");
}

#[test]
fn benefit_record_unauthorized_suppresses_record_and_actions() {
    let rendered = render(
        benefit,
        rp(Fake::failing(PeopleError::Unauthorized), "election-1"),
    );
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&rendered, "Health Plus");
    assert_lacks(&rendered, "Ada Lovelace");
    assert_lacks(&rendered, "500.00 THB");
    assert_lacks(&rendered, "800.00 THB");
    assert_lacks(&rendered, "Submit election");
    assert_lacks(&rendered, "Available actions:");
    assert_lacks(&rendered, "Elect coverage");
}

#[test]
fn payslip_record_unauthorized_suppresses_record_and_download() {
    let rendered = render(
        payslip,
        rp(Fake::failing(PeopleError::Unauthorized), "payslip-1"),
    );
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&rendered, "Ada Lovelace");
    assert_lacks(&rendered, "900.00 THB");
    assert_lacks(&rendered, "Download issued payslip");
}

#[test]
fn person_record_unauthorized_suppresses_detail_and_profile_action() {
    let authorized = render(person, rp(Fake::sample(), "person-1"));
    assert_has(&authorized, "Ada Lovelace");
    assert_has(&authorized, "ada@example.test");
    assert_has(&authorized, "View full profile");
    let rendered = render(
        person,
        rp(Fake::failing(PeopleError::Unauthorized), "person-1"),
    );
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&rendered, "Ada Lovelace");
    assert_lacks(&rendered, "ada@example.test");
    assert_lacks(&rendered, "View full profile");
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        live
    }

    fn id_of(&self, node: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).trim() == label)
            .expect("button element");
        self.id_of(node)
    }

    fn input_id(&self, attr: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx].tag == "input"
                    && self.els[*idx]
                        .attrs
                        .iter()
                        .any(|(name, value)| name == "id" && value == attr)
            })
            .expect("input element");
        self.id_of(node)
    }

    fn select_id(&self, attr: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx].tag == "select"
                    && self.els[*idx]
                        .attrs
                        .iter()
                        .any(|(name, value)| name == "id" && value == attr)
            })
            .expect("select element");
        self.id_of(node)
    }

    fn section_text(&self, label: &str) -> String {
        let node = self.live().into_iter().find(|idx| {
            self.els[*idx].tag == "section"
                && self.els[*idx].attrs.iter().any(|(name, value)| {
                    (name == "aria-label" || name == "aria_label") && value == label
                })
        });
        match node {
            Some(idx) => self.text_of(idx),
            None => String::new(),
        }
    }
}

struct FormText {
    value: String,
}

impl dioxus::html::HasFileData for FormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Click;

impl dioxus::html::InteractionLocation for Click {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct KeyData {
    key: dioxus::html::Key,
    code: dioxus::html::Code,
}

impl dioxus::html::ModifiersInteraction for KeyData {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::HasKeyboardData for KeyData {
    fn key(&self) -> dioxus::html::Key {
        self.key.clone()
    }

    fn code(&self) -> dioxus::html::Code {
        self.code
    }

    fn location(&self) -> dioxus::html::Location {
        dioxus::html::Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<FormText>().expect("form text events carry text");
        dioxus::html::FormData::new(FormText {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData {
        let data = e.downcast::<KeyData>().expect("key events carry key data");
        dioxus::html::KeyboardData::new(KeyData {
            key: data.key.clone(),
            code: data.code,
        })
    }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

fn person_create_root(p: P) -> Element {
    PersonCreate(p.port.clone(), Callback::new(move |_: ()| {}))
}

struct CreateLive {
    dom: VirtualDom,
    tree: Tree,
}

impl CreateLive {
    fn start(props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(person_create_root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        install_converter();
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn click(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn press_enter(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.send(
            "keydown",
            Box::new(KeyData {
                key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
                code: dioxus::html::Code::Enter,
            }),
            id,
        );
    }

    fn type_into(&mut self, attr: &str, value: &str) {
        let id = self.tree.input_id(attr);
        self.send(
            "input",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            id,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

fn fill_person_form(live: &mut CreateLive) {
    live.type_into("ppl-person-new-legal", "Ada Lovelace");
    live.type_into("ppl-person-new-email", "ada@example.test");
    live.type_into("ppl-person-new-country", "TH");
    live.type_into("ppl-person-new-branch", "branch-1");
    live.type_into("ppl-person-new-job", "Engineer");
    live.type_into("ppl-person-new-start", "2026-01-01");
}

#[test]
fn person_create_pending_submit_blocks_keyboard_and_repeat() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.create_calls = calls.clone();
    fake.create_outcome = CreateOutcome::Pending;
    let mut live = CreateLive::start(lp(fake));
    assert!(live.showing("Add person"));
    fill_person_form(&mut live);
    live.click("Create person");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    live.press_enter("Create person");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    live.click("Create person");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn person_create_unknown_outcome_blocks_replacement_submit() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.create_calls = calls.clone();
    fake.create_outcome = CreateOutcome::Unavailable;
    let mut live = CreateLive::start(lp(fake));
    fill_person_form(&mut live);
    live.click("Create person");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("people store is down"));
    live.type_into("ppl-person-new-job", "Manager");
    live.click("Create person");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("people store is down"));
}

#[derive(Clone)]
struct SwitchP {
    first: Arc<dyn PeoplePort>,
    second: Arc<dyn PeoplePort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_list(p: SwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    let port = if *on.read() {
        p.second.clone()
    } else {
        p.first.clone()
    };
    PersonList(port, "acme".to_owned())
}

struct ListLive {
    dom: VirtualDom,
    tree: Tree,
}

impl ListLive {
    fn start_switch(
        first: Fake,
        second: Fake,
        gate: Arc<Mutex<Option<Signal<bool>>>>,
    ) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                switch_list,
                SwitchP {
                    first: Arc::new(first),
                    second: Arc::new(second),
                    gate,
                },
            ),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        install_converter();
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn click(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_into(&mut self, attr: &str, value: &str) {
        let id = self.tree.input_id(attr);
        self.send(
            "input",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            id,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

fn actor_fake(name: &str) -> Fake {
    let mut fake = Fake::sample();
    fake.people = vec![Person {
        id: "person-actor".to_owned(),
        name: name.to_owned(),
        email: "actor@example.test".to_owned(),
        job_title: "Engineer".to_owned(),
        branch: "Bangkok".to_owned(),
        state: "active".to_owned(),
    }];
    fake
}

#[test]
fn person_list_deferred_old_actor_after_switch_is_discarded_and_new_scope_retained() {
    let old_gate = Arc::new(Gate::default());
    let mut old = actor_fake("Old Actor Person");
    old.list_gate = Some(old_gate.clone());
    old.fail = Some(PeopleError::Unavailable(
        "STALE_OLD_PEOPLE_ERROR".to_owned(),
    ));
    let old_list_calls = old.list_calls.clone();
    let old_create_calls = old.create_calls.clone();
    let mut new = actor_fake("New Actor Person");
    let new_list_calls = new.list_calls.clone();
    let new_create_calls = new.create_calls.clone();
    let gate = Arc::new(Mutex::new(None));
    let mut live = ListLive::start_switch(old, new, gate.clone());
    assert!(live.showing("Loading…"));
    assert!(!live.showing("Old Actor Person"));
    assert!(!live.showing("New Actor Person"));
    assert!(!live.showing("STALE_OLD_PEOPLE_ERROR"));
    let old_calls_at_mount = old_list_calls.load(Ordering::SeqCst);
    assert!(old_calls_at_mount >= 1);
    live.dom.in_runtime(|| {
        let mut on = gate.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    live.settle();
    assert!(live.showing("New Actor Person"));
    assert!(!live.showing("Old Actor Person"));
    assert!(!live.showing("STALE_OLD_PEOPLE_ERROR"));
    assert_eq!(
        old_list_calls.load(Ordering::SeqCst),
        old_calls_at_mount
    );
    assert!(new_list_calls.load(Ordering::SeqCst) >= 1);
    old_gate.open();
    live.settle();
    assert!(live.showing("New Actor Person"));
    assert!(!live.showing("Old Actor Person"));
    assert!(!live.showing("STALE_OLD_PEOPLE_ERROR"));
    live.type_into("ppl-person-new-legal", "Ada Lovelace");
    live.type_into("ppl-person-new-email", "ada@example.test");
    live.type_into("ppl-person-new-country", "TH");
    live.type_into("ppl-person-new-branch", "branch-1");
    live.type_into("ppl-person-new-job", "Engineer");
    live.type_into("ppl-person-new-start", "2026-01-01");
    live.click("Create person");
    assert_eq!(new_create_calls.load(Ordering::SeqCst), 1);
    assert_eq!(old_create_calls.load(Ordering::SeqCst), 0);
    assert!(live.showing("New Actor Person"));
    assert!(!live.showing("Old Actor Person"));
    assert!(!live.showing("STALE_OLD_PEOPLE_ERROR"));
}

#[test]
fn person_list_picked_record_from_previous_tenant_is_discarded_and_new_tenant_record_renders() {
    let person_gate = Arc::new(Gate::default());
    let mut old = actor_fake("Old Tenant Person");
    old.get_person_gate = Some(person_gate.clone());
    let mut new = actor_fake("New Tenant Person");
    new.people[0].id = "person-new".to_owned();
    let gate = Arc::new(Mutex::new(None));
    let mut live = ListLive::start_switch(old, new, gate.clone());
    assert!(live.showing("Old Tenant Person"));
    live.click("Old Tenant PersonEngineer · Bangkok · activeactor@example.test");
    assert!(live.showing("Person person-actor"));
    assert!(live.showing("Loading…"));
    live.dom.in_runtime(|| {
        let mut on = gate.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    live.settle();
    assert!(live.showing("New Tenant Person"));
    assert!(!live.showing("Person person-actor"));
    person_gate.open();
    live.settle();
    assert!(!live.showing("Person person-actor"));
    assert!(!live.showing("Old Tenant Person"));
    live.click("New Tenant PersonEngineer · Bangkok · activeactor@example.test");
    assert!(live.showing("Person person-new"));
    assert!(live.showing("New Tenant Person"));
}

fn benefits_root(p: P) -> Element {
    BenefitsList(p.port, p.slug)
}

struct BenefitLive {
    dom: VirtualDom,
    tree: Tree,
}

impl BenefitLive {
    fn start(props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(benefits_root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        install_converter();
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn click(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn drawer_text(&self) -> String {
        self.tree.section_text("Benefit election record")
    }
}

fn grace_benefit_detail() -> BenefitDetail {
    let mut detail = sample_benefit_detail();
    detail.election.id = "election-2".to_owned();
    detail.election.person_id = "person-2".to_owned();
    detail.election.employee_name = "Grace Hopper".to_owned();
    detail.election.employee_deduction_minor = 70_000;
    detail.election.employer_cost_minor = 90_000;
    detail.election.status = "submitted".to_owned();
    detail.history[0].status = "submitted".to_owned();
    detail.history[0].reason = "Grace enrolment history".to_owned();
    detail
}

#[test]
fn benefits_drawer_selected_employee_switch_shows_only_selected_employee() {
    let mut fake = Fake::sample();
    let mut grace = sample_election("election-2", "submitted");
    grace.person_id = "person-2".to_owned();
    grace.employee_name = "Grace Hopper".to_owned();
    grace.employee_deduction_minor = 70_000;
    grace.employer_cost_minor = 90_000;
    fake.benefits.elections[1] = grace;
    fake.benefit_detail2 = Some(grace_benefit_detail());
    let mut live = BenefitLive::start(lp(fake));
    assert!(live.drawer_text().is_empty());
    live.click("Health PlusAda Lovelace · elected · 2026-02-01500.00 THB");
    let drawer = live.drawer_text();
    assert!(drawer.contains("Benefit election"), "drawer: {drawer:?}");
    assert!(drawer.contains("Ada Lovelace"), "drawer: {drawer:?}");
    assert!(drawer.contains("500.00 THB"), "drawer: {drawer:?}");
    assert!(drawer.contains("800.00 THB"), "drawer: {drawer:?}");
    assert!(drawer.contains("Elect coverage"), "drawer: {drawer:?}");
    assert!(!drawer.contains("Grace Hopper"), "drawer: {drawer:?}");
    assert!(!drawer.contains("700.00 THB"), "drawer: {drawer:?}");
    assert!(!drawer.contains("900.00 THB"), "drawer: {drawer:?}");
    live.click("Health PlusGrace Hopper · submitted · 2026-02-01700.00 THB");
    let drawer = live.drawer_text();
    assert!(drawer.contains("Grace Hopper"), "drawer: {drawer:?}");
    assert!(drawer.contains("700.00 THB"), "drawer: {drawer:?}");
    assert!(drawer.contains("900.00 THB"), "drawer: {drawer:?}");
    assert!(
        drawer.contains("Grace enrolment history"),
        "drawer: {drawer:?}"
    );
    assert!(!drawer.contains("Ada Lovelace"), "drawer: {drawer:?}");
    assert!(!drawer.contains("500.00 THB"), "drawer: {drawer:?}");
    assert!(!drawer.contains("800.00 THB"), "drawer: {drawer:?}");
    assert!(!drawer.contains("Elect coverage"), "drawer: {drawer:?}");
}

#[test]
fn benefits_drawer_denied_role_suppresses_employee_and_amounts() {
    let mut fake = Fake::sample();
    fake.benefit_detail_fail = Some(PeopleError::Unauthorized);
    let mut live = BenefitLive::start(lp(fake));
    assert!(live.drawer_text().is_empty());
    live.click("Health PlusAda Lovelace · elected · 2026-02-01500.00 THB");
    let drawer = live.drawer_text();
    assert!(drawer.contains("Benefit election"), "drawer: {drawer:?}");
    assert!(
        drawer.contains(
            "Sign-in required — your session has expired. Sign in again, then try again."
        ),
        "drawer: {drawer:?}"
    );
    assert!(!drawer.contains("Ada Lovelace"), "drawer: {drawer:?}");
    assert!(!drawer.contains("500.00 THB"), "drawer: {drawer:?}");
    assert!(!drawer.contains("800.00 THB"), "drawer: {drawer:?}");
    assert!(!drawer.contains("Available actions:"), "drawer: {drawer:?}");
    assert!(!drawer.contains("Submit election"), "drawer: {drawer:?}");
    assert!(!drawer.contains("Elect coverage"), "drawer: {drawer:?}");
}

#[test]
fn benefit_record_section_unknown_denies_without_port_access_and_overview_renders() {
    assert!(benefit_record_section_ok(""));
    assert!(benefit_record_section_ok("overview"));
    assert!(!benefit_record_section_ok("history"));
    assert!(!benefit_record_section_ok("Overview"));
    assert!(!benefit_record_section_ok(" overview"));
    assert_eq!(
        benefit_record_list_path("acme"),
        "/holdings/acme/people-organization/benefits"
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let mut denied_fake = Fake::sample();
    denied_fake.benefit_detail_calls = calls.clone();
    let denied = render(
        benefit_section,
        sp(denied_fake, "election-1", "history"),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_has(&denied, "Benefit election");
    assert_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_has(&denied, "Back to benefits");
    assert_has(&denied, "/holdings/acme/people-organization/benefits");
    assert_lacks(&denied, "Health Plus");
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "500.00 THB");
    assert_lacks(&denied, "Available actions:");
    assert_lacks(&denied, "Submit election");
    let mut overview_fake = Fake::sample();
    overview_fake.benefit_detail_calls = calls.clone();
    let overview = render(
        benefit_section,
        sp(overview_fake, "election-1", "overview"),
    );
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&overview, "Health Plus");
    assert_has(&overview, "Ada Lovelace");
    assert_has(&overview, "Available actions:");
    assert_has(&overview, "Submit election");
    let mut blank_fake = Fake::sample();
    blank_fake.benefit_detail_calls = calls.clone();
    let blank = render(benefit_section, sp(blank_fake, "election-1", ""));
    assert_has(&blank, "Health Plus");
}

#[test]
fn benefit_plan_record_section_denies_unknown_and_wrong_id_without_leaking_plan() {
    assert!(benefit_plan_record_section_ok(""));
    assert!(benefit_plan_record_section_ok("overview"));
    assert!(!benefit_plan_record_section_ok("history"));
    assert!(!benefit_plan_record_section_ok("enrollments"));
    assert!(!benefit_plan_record_section_ok("Overview"));
    assert!(!benefit_plan_record_section_ok(" overview"));
    assert_eq!(
        benefit_plan_list_path("acme"),
        "/holdings/acme/people-organization/benefits/plans"
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let mut denied_fake = Fake::sample();
    denied_fake.benefits_calls = calls.clone();
    let denied = render(
        benefit_plan_section,
        sp(denied_fake, "plan-1", "history"),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_has(&denied, "Benefit plan");
    assert_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_has(&denied, "Back to benefit plans");
    assert_has(
        &denied,
        "/holdings/acme/people-organization/benefits/plans",
    );
    assert_lacks(&denied, "Health Plus");
    assert_lacks(&denied, "Acme Insurance");
    assert_lacks(&denied, "Enrollments in this plan");
    let mut overview_fake = Fake::sample();
    overview_fake.benefits_calls = calls.clone();
    let overview = render(
        benefit_plan_section,
        sp(overview_fake, "plan-1", "overview"),
    );
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&overview, "Health Plus");
    assert_has(&overview, "Acme Insurance");
    assert_has(&overview, "Enrollments in this plan");
    assert_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let mut blank_fake = Fake::sample();
    blank_fake.benefits_calls = calls.clone();
    let blank = render(benefit_plan_section, sp(blank_fake, "plan-1", ""));
    assert_has(&blank, "Health Plus");
    let before_wrong = calls.load(Ordering::SeqCst);
    let mut wrong_fake = Fake::sample();
    wrong_fake.benefits_calls = calls.clone();
    let wrong = render(
        benefit_plan_section,
        sp(wrong_fake, "plan-missing", "overview"),
    );
    assert!(calls.load(Ordering::SeqCst) > before_wrong);
    assert_has(
        &wrong,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&wrong, "Health Plus");
    assert_lacks(&wrong, "Acme Insurance");
    assert_lacks(&wrong, "Enrollments in this plan");
}

#[test]
fn person_record_section_unknown_denies_without_port_access_and_valid_section_renders() {
    assert!(person_record_section_ok(""));
    assert!(person_record_section_ok("profile"));
    assert!(person_record_section_ok("work"));
    assert!(person_record_section_ok("pay"));
    assert!(person_record_section_ok("access"));
    assert!(!person_record_section_ok("history"));
    assert!(!person_record_section_ok("Profile"));
    assert!(!person_record_section_ok(" profile"));
    assert_eq!(
        person_record_list_path("acme"),
        "/holdings/acme/people-organization/people/directory"
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let mut denied_fake = Fake::sample();
    denied_fake.get_person_calls = calls.clone();
    let denied = render(person_section, sp(denied_fake, "person-1", "history"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_has(&denied, "Person");
    assert_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_has(&denied, "Back to people");
    assert_has(
        &denied,
        "/holdings/acme/people-organization/people/directory",
    );
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "ada@example.test");
    assert_lacks(&denied, "View full profile");
    let mut profile_fake = Fake::sample();
    profile_fake.get_person_calls = calls.clone();
    let profile = render(person_section, sp(profile_fake, "person-1", "profile"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&profile, "Ada Lovelace");
    assert_has(&profile, "ada@example.test");
    assert_has(&profile, "View full profile");
    assert_lacks(
        &profile,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let mut blank_fake = Fake::sample();
    blank_fake.get_person_calls = calls.clone();
    let blank = render(person_section, sp(blank_fake, "person-1", ""));
    assert_has(&blank, "Ada Lovelace");
}

#[test]
fn run_record_section_unknown_denies_without_port_access_and_overview_renders() {
    assert!(run_record_section_ok(""));
    assert!(run_record_section_ok("overview"));
    assert!(!run_record_section_ok("history"));
    assert!(!run_record_section_ok("payslips"));
    assert!(!run_record_section_ok("Overview"));
    assert!(!run_record_section_ok(" overview"));
    assert_eq!(
        run_record_list_path("acme"),
        "/holdings/acme/people-organization/people/payroll/runs"
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let mut denied_fake = Fake::sample();
    denied_fake.run_calls = calls.clone();
    let denied = render(run_section, sp(denied_fake, "run-1", "history"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_has(&denied, "Payroll run");
    assert_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_has(&denied, "Back to payroll runs");
    assert_has(
        &denied,
        "/holdings/acme/people-organization/people/payroll/runs",
    );
    assert_lacks(&denied, "2026-02-10");
    assert_lacks(&denied, "2026-01-01");
    assert_lacks(&denied, "4,280,500.00 THB");
    assert_lacks(&denied, "Reload payroll run");
    let mut overview_fake = Fake::sample();
    overview_fake.run_calls = calls.clone();
    let overview = render(run_section, sp(overview_fake, "run-1", "overview"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&overview, "Payroll run");
    assert_has(&overview, "2026-01-01 – 2026-01-31");
    assert_has(&overview, "2026-02-10");
    assert_has(&overview, "4,280,500.00 THB");
    assert_has(&overview, "posted");
    assert_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let mut blank_fake = Fake::sample();
    blank_fake.run_calls = calls.clone();
    let blank = render(run_section, sp(blank_fake, "run-1", ""));
    assert_has(&blank, "2026-02-10");
    let before_wrong = calls.load(Ordering::SeqCst);
    let mut wrong_fake = Fake::sample();
    wrong_fake.run_calls = calls.clone();
    let wrong = render(run_section, sp(wrong_fake, "run-missing", "overview"));
    assert!(calls.load(Ordering::SeqCst) > before_wrong);
    assert_has(&wrong, "Payroll run not found");
    assert_has(
        &wrong,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&wrong, "2026-02-10");
    assert_lacks(&wrong, "4,280,500.00 THB");
}

#[test]
fn clearance_record_renders_allowed_case_and_denies_wrong_id() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.lifecycle_calls = calls.clone();
    let allowed = render(clearance, rp(allowed_fake, "case-1"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Retirement clearance");
    assert_has(&allowed, "case-1");
    assert_has(&allowed, "offboarding · scheduled · version 3");
    assert_has(&allowed, "person-1");
    assert_has(&allowed, "retirement");
    assert_has(&allowed, "Payroll check");
    assert_has(&allowed, "pending · payroll");
    assert_has(&allowed, "Complete a clearance task");
    assert_has(&allowed, "Payroll check · payroll");
    assert_has(&allowed, "Pat");
    assert_has(&allowed, "payroll · equipment");
    assert_has(&allowed, "owner-1");
    assert_lacks(&allowed, "Kit return");
    assert_lacks(
        &allowed,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let before_wrong = calls.load(Ordering::SeqCst);
    let mut wrong_fake = Fake::sample();
    wrong_fake.lifecycle_calls = calls.clone();
    let wrong = render(clearance, rp(wrong_fake, "case-missing"));
    assert!(calls.load(Ordering::SeqCst) > before_wrong);
    assert_has(&wrong, "Retirement clearance");
    assert_has(&wrong, "Clearance case");
    assert_has(
        &wrong,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&wrong, "Payroll check");
    assert_lacks(&wrong, "Kit return");
    assert_lacks(&wrong, "Pat");
    assert_lacks(&wrong, "person-1");
    assert_lacks(&wrong, "Complete a clearance task");
    assert_lacks(&wrong, "Clearance owners");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.lifecycle_calls.clone();
    let denied = render(clearance, rp(denied_fake, "case-1"));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Retirement clearance");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "case-1");
    assert_lacks(&denied, "Payroll check");
    assert_lacks(&denied, "Pat");
    assert_lacks(&denied, "person-1");
    assert_lacks(&denied, "Complete a clearance task");
}

#[test]
fn recovery_list_and_record_render_allowed_and_deny_wrong_id() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut list_fake = Fake::sample();
    list_fake.recoveries_calls = calls.clone();
    let list = render(recoveries, lp(list_fake));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&list, "Payroll recoveries");
    assert_has(&list, "Policy recovery-policy-v1");
    assert_has(&list, "1 of 1 recoveries");
    assert_has(&list, "Ada Lovelace");
    assert_has(
        &list,
        "consent_pending · source-ref-001 · 2026-03-01",
    );
    assert_has(&list, "1,250.00");
    let mut allowed_fake = Fake::sample();
    allowed_fake.recoveries_calls = calls.clone();
    let allowed = render(recovery, rp(allowed_fake, "recovery-1"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Payroll recovery");
    assert_has(&allowed, "Ada Lovelace");
    assert_has(&allowed, "1,250.00");
    assert_has(&allowed, "4 from 2026-03-01");
    assert_has(&allowed, "consent_pending · version 2");
    assert_has(&allowed, "source-ref-001 · run run-1");
    assert_has(&allowed, "Employee agreement");
    assert_has(&allowed, "Record consent decision");
    assert_lacks(
        &allowed,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let before_wrong = calls.load(Ordering::SeqCst);
    let mut wrong_fake = Fake::sample();
    wrong_fake.recoveries_calls = calls.clone();
    let wrong = render(recovery, rp(wrong_fake, "recovery-missing"));
    assert!(calls.load(Ordering::SeqCst) > before_wrong);
    assert_has(&wrong, "Payroll recovery");
    assert_has(
        &wrong,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&wrong, "Ada Lovelace");
    assert_lacks(&wrong, "1,250.00");
    assert_lacks(&wrong, "source-ref-001");
    assert_lacks(&wrong, "Employee agreement");
    assert_lacks(&wrong, "Record consent decision");
}

#[test]
fn unassigned_record_mismatched_detail_renders_not_found() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.explorer_calls = calls.clone();
    fake.explorer_detail = Some(ExplorerDetail {
        kind: "unassigned".to_owned(),
        id: "person-other".to_owned(),
        tab: "Overview".to_owned(),
        tabs: vec!["Overview".to_owned(), "Positions".to_owned()],
    });
    let rendered = render(unassigned, sp(fake, "person-1", "overview"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(
        &rendered,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&rendered, "Opened unassigned");
    assert_lacks(&rendered, "person-other");
}

#[test]
fn payroll_settings_mixed_denial_hides_only_denied_section() {
    let mut thai_denied = Fake::sample();
    thai_denied.thai_fail = Some(PeopleError::Unauthorized);
    let posting_calls = thai_denied.posting_calls.clone();
    let thai_calls = thai_denied.thai_calls.clone();
    let rendered = render(payroll_settings, lp(thai_denied));
    assert!(posting_calls.load(Ordering::SeqCst) >= 1);
    assert!(thai_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&rendered, "Payroll settings");
    assert_has(&rendered, "Main Chart");
    assert_has(&rendered, "Charts · 1");
    assert_lacks(&rendered, "No Thai profiles yet");
    assert_lacks(
        &rendered,
        "No THB employees are listed for statutory evidence.",
    );
    assert_lacks(&rendered, "Sign-in required");
    let mut posting_denied = Fake::sample();
    posting_denied.posting_fail = Some(PeopleError::Unauthorized);
    let rendered = render(payroll_settings, lp(posting_denied));
    assert_has(&rendered, "Payroll settings");
    assert_has(&rendered, "No Thai profiles yet");
    assert_has(
        &rendered,
        "No THB employees are listed for statutory evidence.",
    );
    assert_lacks(&rendered, "Main Chart");
    assert_lacks(&rendered, "Charts · 1");
    assert_lacks(&rendered, "None configured.");
    assert_lacks(&rendered, "Sign-in required");
}

struct LeaveLive {
    dom: VirtualDom,
    tree: Tree,
}

impl LeaveLive {
    fn start(props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(leave, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        install_converter();
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn click(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn button_disabled(&self, label: &str) -> bool {
        let node = self
            .tree
            .live()
            .into_iter()
            .find(|idx| self.tree.els[*idx].tag == "button" && self.tree.text_of(*idx).trim() == label)
            .expect("button element");
        self.tree.els[node]
            .attrs
            .iter()
            .any(|(name, value)| name == "disabled" && value == "true")
    }

    fn disabled_by_id(&self, attr: &str) -> bool {
        let node = self
            .tree
            .live()
            .into_iter()
            .find(|idx| {
                self.tree.els[*idx]
                    .attrs
                    .iter()
                    .any(|(name, value)| name == "id" && value == attr)
            })
            .expect("element by id");
        self.tree.els[node]
            .attrs
            .iter()
            .any(|(name, value)| name == "disabled" && value == "true")
    }

    fn open_manage(&mut self) {
        self.click("Manage");
        assert!(self.showing("Leave request"), "manage drawer missing");
        assert!(self.showing("LV-2"), "leave detail missing");
        assert!(self.showing("Cancel leave request"), "cancel action missing");
        assert!(self.showing("Approve"), "decide action missing");
    }
}

fn leave_manage_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.leave.upcoming = Vec::new();
    fake.leave.history = Vec::new();
    fake
}

#[test]
fn leave_manage_pending_cancel_blocks_decide_sibling() {
    let mut fake = leave_manage_fake();
    fake.cancel_outcome = LeaveOutcome::Pending;
    let cancel_calls = fake.cancel_calls.clone();
    let decide_calls = fake.decide_calls.clone();
    let mut live = LeaveLive::start(lp(fake));
    live.open_manage();
    live.click("Cancel leave request");
    assert_eq!(cancel_calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("Cancelling…"));
    assert!(live.button_disabled("Cancelling…"));
    assert!(live.button_disabled("Approve"));
    assert!(live.disabled_by_id("ppl-leave-cancel-reason"));
    assert!(live.disabled_by_id("ppl-leave-decide-note"));
    live.click("Approve");
    assert_eq!(decide_calls.load(Ordering::SeqCst), 0);
    live.click("Reject");
    assert_eq!(decide_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn leave_manage_unknown_decision_blocks_cancel_sibling() {
    let mut fake = leave_manage_fake();
    fake.decide_outcome = LeaveOutcome::Fail(PeopleError::Unavailable(
        "leave store is down".to_owned(),
    ));
    let cancel_calls = fake.cancel_calls.clone();
    let decide_calls = fake.decide_calls.clone();
    let mut live = LeaveLive::start(lp(fake));
    live.open_manage();
    live.click("Approve");
    assert_eq!(decide_calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("leave store is down"));
    assert!(live.showing("Retrying sends this same decision with the same reference."));
    assert!(live.button_disabled("Cancel leave request"));
    assert!(!live.disabled_by_id("ppl-leave-cancel-reason"));
    assert!(!live.disabled_by_id("ppl-leave-decide-note"));
    live.click("Cancel leave request");
    assert_eq!(cancel_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn leave_manage_definite_decision_failure_allows_cancel() {
    let mut fake = leave_manage_fake();
    fake.decide_outcome = LeaveOutcome::Fail(PeopleError::Invalid(
        "decision not permitted".to_owned(),
    ));
    let cancel_calls = fake.cancel_calls.clone();
    let decide_calls = fake.decide_calls.clone();
    let mut live = LeaveLive::start(lp(fake));
    live.open_manage();
    live.click("Approve");
    assert_eq!(decide_calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("decision not permitted"));
    assert!(!live.button_disabled("Cancel leave request"));
    live.click("Cancel leave request");
    assert_eq!(cancel_calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("Leave request updated"));
    assert!(live.showing("is cancelled"));
}

#[test]
fn leave_manage_denied_detail_shows_sign_in_without_actions() {
    let mut fake = leave_manage_fake();
    fake.leave_detail_fail = Some(PeopleError::Unauthorized);
    let cancel_calls = fake.cancel_calls.clone();
    let decide_calls = fake.decide_calls.clone();
    let mut live = LeaveLive::start(lp(fake));
    live.click("Manage");
    assert!(live.showing(
        "Sign-in required — your session has expired. Sign in again, then try again."
    ));
    assert!(!live.showing("LV-2"));
    assert!(!live.showing("Cancel leave request"));
    assert!(!live.showing("Approve"));
    assert_eq!(cancel_calls.load(Ordering::SeqCst), 0);
    assert_eq!(decide_calls.load(Ordering::SeqCst), 0);
}

struct HrLive {
    dom: VirtualDom,
    tree: Tree,
}

impl HrLive {
    fn start(props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(hr_settings, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        install_converter();
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn choose_topic(&mut self, topic: &str) {
        let id = self.tree.select_id("ppl-hr-topic");
        self.send(
            "change",
            Box::new(FormText {
                value: topic.to_owned(),
            }),
            id,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn hr_settings_renders_allowed_topic_rows_and_denies_wrong_topic_and_tenant() {
    let allowed_fake = Fake::sample();
    let hr_calls = allowed_fake.hr_calls.clone();
    let hr_topic_calls = allowed_fake.hr_topic_calls.clone();
    let mut live = HrLive::start(lp(allowed_fake));
    assert!(hr_calls.load(Ordering::SeqCst) >= 1);
    assert!(live.showing("HR settings"));
    assert!(live.showing("Choose topic"));
    assert!(live.showing("levels"));
    assert!(live.showing("leave"));
    assert!(live.showing("pay-groups"));
    assert!(!live.showing("Senior Engineer"));
    live.choose_topic("levels");
    assert!(hr_topic_calls.load(Ordering::SeqCst) >= 1);
    assert!(live.showing("Search levels"));
    assert!(live.showing("1 of 1 records"));
    assert!(live.showing("Senior Engineer"));
    assert!(live.showing("L5 · active"));
    assert!(!live.showing("That record was not found."));
    assert!(!live.showing("Sign-in required"));
    let wrong_fake = Fake::sample();
    let wrong_topic_calls = wrong_fake.hr_topic_calls.clone();
    let mut wrong_live = HrLive::start(lp(wrong_fake));
    wrong_live.choose_topic("leave");
    assert!(wrong_topic_calls.load(Ordering::SeqCst) >= 1);
    assert!(wrong_live.showing("HR settings"));
    assert!(wrong_live.showing("That record was not found."));
    assert!(!wrong_live.showing("Senior Engineer"));
    assert!(!wrong_live.showing("L5 · active"));
    assert!(!wrong_live.showing("1 of 1 records"));
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_hr_calls = denied_fake.hr_calls.clone();
    let denied_live = HrLive::start(lp(denied_fake));
    assert!(denied_hr_calls.load(Ordering::SeqCst) >= 1);
    assert!(denied_live.showing("HR settings"));
    assert!(denied_live.showing(
        "Sign-in required — your session has expired. Sign in again, then try again."
    ));
    assert!(!denied_live.showing("Choose topic"));
    assert!(!denied_live.showing("Senior Engineer"));
    assert!(!denied_live.showing("L5 · active"));
}

#[test]
fn payroll_month_record_renders_allowed_month_and_denies_wrong_id_and_tenant() {
    assert!(payroll_month_ok("2026-01"));
    assert!(payroll_month_ok("2026-12"));
    for rejected in ["2026-00", "2026-13", "2026-1", "26-01", "", "person-1"] {
        assert!(!payroll_month_ok(rejected), "{rejected} must be denied");
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.payroll_month_calls = calls.clone();
    let allowed = render(payroll_month, rp(allowed_fake, "2026-01"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Posted payroll");
    assert_has(&allowed, "2026-01");
    assert_has(&allowed, "THB");
    assert_has(&allowed, "1,000.00 THB");
    assert_has(&allowed, "100.00 THB");
    assert_has(&allowed, "50.00 THB");
    assert_has(&allowed, "900.00 THB");
    assert_has(&allowed, "Posted payroll · 2026-01");
    assert_has(&allowed, "25.00 USD");
    assert_lacks(
        &allowed,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(
        &allowed,
        "Use a calendar payroll month in YYYY-MM form.",
    );
    assert_lacks(&allowed, "Sign-in required");
    let before_wrong = calls.load(Ordering::SeqCst);
    let mut wrong_fake = Fake::sample();
    wrong_fake.payroll_month_calls = calls.clone();
    let wrong = render(payroll_month, rp(wrong_fake, "2026-02"));
    assert!(calls.load(Ordering::SeqCst) > before_wrong);
    assert_has(&wrong, "Posted payroll");
    assert_has(
        &wrong,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&wrong, "2026-01");
    assert_lacks(&wrong, "Gross");
    assert_lacks(&wrong, "900.00 THB");
    assert_lacks(&wrong, "1,000.00 THB");
    let mut malformed_fake = Fake::sample();
    malformed_fake.payroll_month_calls = calls.clone();
    let malformed = render(payroll_month, rp(malformed_fake, "2026-13"));
    assert_has(
        &malformed,
        "Use a calendar payroll month in YYYY-MM form.",
    );
    assert_lacks(&malformed, "Gross");
    assert_lacks(&malformed, "900.00 THB");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.payroll_month_calls.clone();
    let denied = render(payroll_month, rp(denied_fake, "2026-01"));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Gross");
    assert_lacks(&denied, "900.00 THB");
    assert_lacks(&denied, "1,000.00 THB");
    assert_lacks(&denied, "Posted payroll · 2026-01");
}

#[test]
fn users_access_teams_renders_allowed_group_and_denies_wrong_kind_and_tenant() {
    let allowed_fake = Fake::sample();
    let access_calls = allowed_fake.access_calls.clone();
    let access_list_calls = allowed_fake.access_list_calls.clone();
    let allowed = render(teams, lp(allowed_fake));
    assert!(access_calls.load(Ordering::SeqCst) >= 1);
    assert!(access_list_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Users and access");
    assert_has(&allowed, "Crew");
    assert_has(&allowed, "group");
    assert_has(&allowed, "1 shown · 3 results");
    assert_lacks(&allowed, "Ada Lovelace");
    assert_lacks(&allowed, "Northstar Identity");
    assert_lacks(&allowed, "HR Admin");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.access_calls.clone();
    let denied_list_calls = denied_fake.access_list_calls.clone();
    let denied = render(teams, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_eq!(denied_list_calls.load(Ordering::SeqCst), 0);
    assert_has(&denied, "Users and access");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Crew");
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "Northstar Identity");
    assert_lacks(&denied, "shown ·");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.access_calls.clone();
    let missing_list_calls = missing_fake.access_list_calls.clone();
    let missing = render(teams, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_eq!(missing_list_calls.load(Ordering::SeqCst), 0);
    assert_has(&missing, "Users and access");
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Crew");
    assert_lacks(&missing, "Ada Lovelace");
    assert_lacks(&missing, "Northstar Identity");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "shown ·");
}

#[test]
fn users_access_landing_renders_allowed_person_and_denies_wrong_tenant() {
    let allowed_fake = Fake::sample();
    let access_calls = allowed_fake.access_calls.clone();
    let access_list_calls = allowed_fake.access_list_calls.clone();
    let allowed = render(landing, lp(allowed_fake));
    assert!(access_calls.load(Ordering::SeqCst) >= 1);
    assert!(access_list_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Users and access");
    assert_has(&allowed, "Ada Lovelace");
    assert_has(&allowed, "person");
    assert_has(&allowed, "1 shown · 3 results");
    assert_lacks(&allowed, "Crew");
    assert_lacks(&allowed, "Northstar Identity");
    assert_lacks(&allowed, "HR Admin");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.access_calls.clone();
    let denied_list_calls = denied_fake.access_list_calls.clone();
    let denied = render(landing, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_eq!(denied_list_calls.load(Ordering::SeqCst), 0);
    assert_has(&denied, "Users and access");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "Crew");
    assert_lacks(&denied, "Northstar Identity");
    assert_lacks(&denied, "shown ·");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.access_calls.clone();
    let missing_list_calls = missing_fake.access_list_calls.clone();
    let missing = render(landing, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_eq!(missing_list_calls.load(Ordering::SeqCst), 0);
    assert_has(&missing, "Users and access");
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Ada Lovelace");
    assert_lacks(&missing, "Crew");
    assert_lacks(&missing, "Northstar Identity");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "shown ·");
}

#[test]
fn my_benefits_list_renders_allowed_workspace_and_denies_wrong_tenant() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.benefits_calls = calls.clone();
    let allowed = render(my_benefits, lp(allowed_fake));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "My benefits");
    assert_has(&allowed, "Elections");
    assert_has(&allowed, "Ada Lovelace · elected · 2026-02-01");
    assert_has(&allowed, "Ada Lovelace · submitted · 2026-02-01");
    assert_has(&allowed, "2 of 2 elections");
    assert_lacks(&allowed, "Benefit plans");
    assert_lacks(
        &allowed,
        "Acme Insurance · family · published · 2026-01-01",
    );
    assert_lacks(&allowed, "2026 enrollment");
    assert_lacks(&allowed, "2026-01-01 · 2026-01-31 · open");
    assert_lacks(&allowed, "Ada Junior");
    assert_lacks(&allowed, "child · 2020-05-01 · pending");
    assert_lacks(&allowed, "Record actions");
    assert_lacks(&allowed, "Enrollment windows");
    assert_lacks(&allowed, "Dependents");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.benefits_calls.clone();
    let denied = render(my_benefits, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "My benefits");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Health Plus");
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "Ada Junior");
    assert_lacks(&denied, "500.00 THB");
    assert_lacks(&denied, "2026 enrollment");
    assert_lacks(&denied, "No benefit plans yet.");
    assert_lacks(&denied, "That record was not found.");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.benefits_calls.clone();
    let missing = render(my_benefits, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&missing, "My benefits");
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "Health Plus");
    assert_lacks(&missing, "Ada Lovelace");
    assert_lacks(&missing, "Ada Junior");
    assert_lacks(&missing, "500.00 THB");
    assert_lacks(&missing, "2026 enrollment");
}

#[test]
fn benefits_list_renders_allowed_workspace_and_denies_wrong_tenant() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.benefits_calls = calls.clone();
    let allowed = render(benefits, lp(allowed_fake));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Benefits");
    assert_has(
        &allowed,
        "Acme Insurance · family · published · 2026-01-01",
    );
    assert_has(&allowed, "500.00 THB");
    assert_has(&allowed, "2026 enrollment");
    assert_has(&allowed, "2026-01-01 · 2026-01-31 · open");
    assert_has(&allowed, "Ada Lovelace · elected · 2026-02-01");
    assert_has(&allowed, "Ada Junior");
    assert_has(&allowed, "child · 2020-05-01 · pending");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.benefits_calls.clone();
    let denied = render(benefits, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Benefits");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Health Plus");
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "Ada Junior");
    assert_lacks(&denied, "500.00 THB");
    assert_lacks(&denied, "2026 enrollment");
    assert_lacks(&denied, "No benefit plans yet.");
    assert_lacks(&denied, "That record was not found.");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.benefits_calls.clone();
    let missing = render(benefits, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&missing, "Benefits");
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "Health Plus");
    assert_lacks(&missing, "Ada Lovelace");
    assert_lacks(&missing, "Ada Junior");
    assert_lacks(&missing, "500.00 THB");
    assert_lacks(&missing, "2026 enrollment");
    assert_lacks(&missing, "No benefit plans yet.");
}

#[test]
fn move_review_renders_allowed_source_and_denies_wrong_id_pair_and_tenant() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.explorer_calls = calls.clone();
    let allowed = render(move_review, mp(allowed_fake, "position", "pos-1", "level", "level-2"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Move review");
    assert_has(&allowed, "Source");
    assert_has(&allowed, "position pos-1");
    assert_has(&allowed, "Destination");
    assert_has(&allowed, "level level-2");
    assert_has(&allowed, "Expected version");
    assert_lacks(
        &allowed,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&allowed, "Sign-in required");
    let before_wrong = calls.load(Ordering::SeqCst);
    let mut wrong_id_fake = Fake::sample();
    wrong_id_fake.explorer_calls = calls.clone();
    wrong_id_fake.explorer_detail = Some(ExplorerDetail {
        kind: "position".to_owned(),
        id: "pos-other".to_owned(),
        tab: "Overview".to_owned(),
        tabs: vec!["Overview".to_owned()],
    });
    let wrong_id = render(move_review, mp(wrong_id_fake, "position", "pos-1", "level", "level-2"));
    assert!(calls.load(Ordering::SeqCst) > before_wrong);
    assert_has(&wrong_id, "Move review");
    assert_has(
        &wrong_id,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&wrong_id, "position pos-1");
    assert_lacks(&wrong_id, "pos-other");
    assert_lacks(&wrong_id, "level level-2");
    assert_lacks(&wrong_id, "Expected version");
    let pair_calls = Arc::new(AtomicUsize::new(0));
    let mut pair_fake = Fake::sample();
    pair_fake.explorer_calls = pair_calls.clone();
    let wrong_pair = render(move_review, mp(pair_fake, "person", "person-1", "level", "level-2"));
    assert_eq!(pair_calls.load(Ordering::SeqCst), 0);
    assert_has(&wrong_pair, "Move review");
    assert_has(
        &wrong_pair,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&wrong_pair, "person person-1");
    assert_lacks(&wrong_pair, "level level-2");
    assert_lacks(&wrong_pair, "Expected version");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.explorer_calls.clone();
    let denied = render(move_review, mp(denied_fake, "position", "pos-1", "level", "level-2"));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Move review");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "position pos-1");
    assert_lacks(&denied, "level level-2");
    assert_lacks(&denied, "Expected version");
}

#[test]
fn benefit_record_renders_allowed_election_and_denies_wrong_id_and_tenant() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.benefit_detail_calls = calls.clone();
    let allowed = render(benefit, rp(allowed_fake, "election-1"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Benefit election");
    assert_has(&allowed, "Health Plus");
    assert_has(&allowed, "Ada Lovelace");
    assert_has(&allowed, "family");
    assert_has(&allowed, "elected");
    assert_has(&allowed, "500.00 THB");
    assert_has(&allowed, "800.00 THB");
    assert_has(&allowed, "2026-02-01");
    assert_has(&allowed, "published");
    assert_has(&allowed, "History");
    assert_has(&allowed, "create · elected · user-1 · Elect coverage");
    assert_has(&allowed, "Available actions:");
    assert_has(&allowed, "Submit election");
    assert_lacks(
        &allowed,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&allowed, "That record was not found.");
    assert_lacks(&allowed, "Sign-in required");
    let before_wrong = calls.load(Ordering::SeqCst);
    let mut wrong_fake = Fake::sample();
    wrong_fake.benefit_detail_calls = calls.clone();
    let wrong = render(benefit, rp(wrong_fake, "election-missing"));
    assert!(calls.load(Ordering::SeqCst) > before_wrong);
    assert_has(&wrong, "Benefit election");
    assert_has(&wrong, "That record was not found.");
    assert_lacks(&wrong, "Health Plus");
    assert_lacks(&wrong, "Ada Lovelace");
    assert_lacks(&wrong, "500.00 THB");
    assert_lacks(&wrong, "800.00 THB");
    assert_lacks(&wrong, "create · elected · user-1 · Elect coverage");
    assert_lacks(&wrong, "Available actions:");
    assert_lacks(&wrong, "Submit election");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.benefit_detail_calls.clone();
    let denied = render(benefit, rp(denied_fake, "election-1"));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Benefit election");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Health Plus");
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "500.00 THB");
    assert_lacks(&denied, "800.00 THB");
    assert_lacks(&denied, "Available actions:");
    assert_lacks(&denied, "Submit election");
    assert_lacks(&denied, "Elect coverage");
}

#[test]
fn payroll_dashboard_renders_allowed_summary_and_run_and_denies_wrong_tenant() {
    let allowed_fake = Fake::sample();
    let summary_calls = allowed_fake.summary_calls.clone();
    let allowed = render(payroll_dashboard, lp(allowed_fake));
    assert!(summary_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Payroll dashboard");
    assert_has(&allowed, "Payroll at a glance");
    assert_has(&allowed, "Contractors");
    assert_has(&allowed, "Pending leave");
    assert_has(&allowed, "Recent payroll runs");
    assert_has(&allowed, "2026-02-10");
    assert_has(&allowed, "posted");
    assert_has(&allowed, "2026-01-01");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    assert_lacks(&allowed, "payroll summary is unavailable");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.summary_calls.clone();
    let denied = render(payroll_dashboard, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Payroll dashboard");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Contractors");
    assert_lacks(&denied, "Pending leave");
    assert_lacks(&denied, "2026-02-10");
    assert_lacks(&denied, "payroll summary is unavailable");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.summary_calls.clone();
    let missing = render(payroll_dashboard, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&missing, "Payroll dashboard");
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "Contractors");
    assert_lacks(&missing, "Pending leave");
    assert_lacks(&missing, "2026-02-10");
    assert_lacks(&missing, "payroll summary is unavailable");
}

#[test]
fn directory_current_renders_allowed_people_and_denies_wrong_tenant() {
    let allowed_fake = Fake::sample();
    let list_calls = allowed_fake.list_calls.clone();
    let allowed = render(people, lp(allowed_fake));
    assert!(list_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "People");
    assert_has(&allowed, "Ada Lovelace");
    assert_has(&allowed, "Engineer · Bangkok · active");
    assert_has(&allowed, "Grace Hopper");
    assert_has(&allowed, "Manager · Chiang Mai · active");
    assert_has(&allowed, "2 of 2 people");
    assert_has(&allowed, "Search people");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.list_calls.clone();
    let denied = render(people, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "People");
    assert_has(&denied, "Sign-in required");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "Grace Hopper");
    assert_lacks(&denied, "2 of 2 people");
    assert_lacks(&denied, "Search people");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.list_calls.clone();
    let missing = render(people, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&missing, "People");
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "Ada Lovelace");
    assert_lacks(&missing, "Grace Hopper");
    assert_lacks(&missing, "2 of 2 people");
    assert_lacks(&missing, "Search people");
}

struct ExplorerLive {
    dom: VirtualDom,
    tree: Tree,
}

impl ExplorerLive {
    fn start(props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(explorer, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        install_converter();
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn choose_kind(&mut self, kind: &str) {
        let id = self.tree.select_id("ppl-explorer-kind");
        self.send(
            "change",
            Box::new(FormText {
                value: kind.to_owned(),
            }),
            id,
        );
    }

    fn open(&mut self) {
        let id = self.tree.button_id("Open");
        self.send("click", Box::new(Click), id);
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn explorer_department_opens_overview_and_denies_tenant() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.explorer_calls = calls.clone();
    allowed_fake.lifecycle.nodes = vec![LifecycleNode {
        id: "dept-1".to_owned(),
        name: "Operations".to_owned(),
        kind: "department".to_owned(),
    }];
    let mut live = ExplorerLive::start(lp(allowed_fake));
    assert!(live.showing("Directory explorer"));
    live.choose_kind("department");
    assert!(live.showing("Operations"));
    assert!(live.showing("department"));
    assert!(!live.showing("Sign-in required"));
    live.open();
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert!(live.showing("Opened department dept-1 · Overview"));
    assert!(!live.showing("That record was not found."));
    let mut wrong_kind_fake = Fake::sample();
    wrong_kind_fake.lifecycle.nodes = vec![LifecycleNode {
        id: "team-1".to_owned(),
        name: "Crew".to_owned(),
        kind: "team".to_owned(),
    }];
    let mut wrong_kind = ExplorerLive::start(lp(wrong_kind_fake));
    wrong_kind.choose_kind("department");
    assert!(wrong_kind.showing("No department records"));
    assert!(!wrong_kind.showing("Crew"));
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.lifecycle_calls.clone();
    let denied = render(explorer, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Directory explorer");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Operations");
    assert_lacks(&denied, "Opened department");
}

#[test]
fn explorer_team_opens_overview_and_denies_tenant() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.explorer_calls = calls.clone();
    allowed_fake.lifecycle.nodes = vec![LifecycleNode {
        id: "team-1".to_owned(),
        name: "Crew".to_owned(),
        kind: "team".to_owned(),
    }];
    let mut live = ExplorerLive::start(lp(allowed_fake));
    assert!(live.showing("Directory explorer"));
    live.choose_kind("team");
    assert!(live.showing("Crew"));
    assert!(live.showing("team"));
    assert!(!live.showing("Sign-in required"));
    live.open();
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert!(live.showing("Opened team team-1 · Overview"));
    assert!(!live.showing("That record was not found."));
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.lifecycle_calls.clone();
    let denied = render(explorer, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Directory explorer");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Crew");
    assert_lacks(&denied, "Opened team");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.lifecycle_calls.clone();
    let missing = render(explorer, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "Crew");
    assert_lacks(&missing, "Opened team");
}

#[test]
fn users_access_users_renders_persons_and_denies_tenant() {
    let allowed_fake = Fake::sample();
    let access_calls = allowed_fake.access_calls.clone();
    let access_list_calls = allowed_fake.access_list_calls.clone();
    let allowed = render(users, lp(allowed_fake));
    assert!(access_calls.load(Ordering::SeqCst) >= 1);
    assert!(access_list_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Users and access");
    assert_has(&allowed, "Ada Lovelace");
    assert_has(&allowed, "person");
    assert_has(&allowed, "1 shown · 3 results");
    assert_lacks(&allowed, "Crew");
    assert_lacks(&allowed, "Northstar Identity");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.access_calls.clone();
    let denied_list_calls = denied_fake.access_list_calls.clone();
    let denied = render(users, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_eq!(denied_list_calls.load(Ordering::SeqCst), 0);
    assert_has(&denied, "Users and access");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "Crew");
    assert_lacks(&denied, "shown ·");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.access_calls.clone();
    let missing_list_calls = missing_fake.access_list_calls.clone();
    let missing = render(users, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_eq!(missing_list_calls.load(Ordering::SeqCst), 0);
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "Ada Lovelace");
    assert_lacks(&missing, "shown ·");
}

#[test]
fn org_draft_list_renders_active_draft_and_denies_tenant() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut allowed_fake = Fake::sample();
    allowed_fake.org_calls = calls.clone();
    allowed_fake.org_view = Some(OrgDraftView {
        draft: Some(OrgDraft {
            id: "draft-1".to_owned(),
            company_id: "company-1".to_owned(),
            owner_id: "user-1".to_owned(),
            state: "draft".to_owned(),
            version: 2,
            definition: OrgDraftDefinition {
                items: vec![OrgDraftItem {
                    kind: "department".to_owned(),
                    id: "dept-1".to_owned(),
                    parked: false,
                    position_id: None,
                    department_id: Some("dept-1".to_owned()),
                    level_id: None,
                    branch_id: None,
                    manager_person_id: None,
                    reports_to_position_id: None,
                    accept_recommended_leave: None,
                    supersede_legacy_case: None,
                }],
                reason: "Reorganize Operations".to_owned(),
                effective_at: 1769900000000,
                timezone: "Asia/Bangkok".to_owned(),
                managers: Default::default(),
                leave: Default::default(),
            },
            base_snapshot: Default::default(),
            created_at: 1769900000000,
            updated_at: 1769900000000,
        }),
        requests: vec![OrgDraftRequest {
            id: "request-1".to_owned(),
            item_keys: vec!["department:dept-1".to_owned()],
            state: "submitted".to_owned(),
            last_error: None,
            change_id: Some("change-1".to_owned()),
        }],
        recent: vec![OrgRecentDraft {
            id: "draft-0".to_owned(),
            updated_at: 1769800000000,
            count: 2,
        }],
    });
    let allowed = render(org_drafts, lp(allowed_fake));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&allowed, "Organization drafts");
    assert_has(&allowed, "draft-1");
    assert_has(&allowed, "Reorganize Operations");
    assert_has(&allowed, "Asia/Bangkok");
    assert_has(&allowed, "department · department dept-1");
    assert_has(&allowed, "placed");
    assert_has(&allowed, "Change requests");
    assert_has(&allowed, "submitted");
    assert_has(&allowed, "change-1");
    assert_has(&allowed, "Submitted drafts");
    assert_has(&allowed, "draft-0");
    assert_has(&allowed, "2 items");
    assert_lacks(&allowed, "No active draft");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let mut empty_fake = Fake::sample();
    empty_fake.org_view = Some(OrgDraftView {
        draft: None,
        requests: Vec::new(),
        recent: Vec::new(),
    });
    let empty = render(org_drafts, lp(empty_fake));
    assert_has(&empty, "Organization drafts");
    assert_has(&empty, "No active draft");
    assert_has(&empty, "Open draft");
    assert_lacks(&empty, "draft-1");
    assert_lacks(&empty, "Change requests");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied_calls = denied_fake.org_calls.clone();
    let denied = render(org_drafts, lp(denied_fake));
    assert!(denied_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&denied, "Organization drafts");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "draft-1");
    assert_lacks(&denied, "Reorganize Operations");
    assert_lacks(&denied, "No active draft");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing_calls = missing_fake.org_calls.clone();
    let missing = render(org_drafts, lp(missing_fake));
    assert!(missing_calls.load(Ordering::SeqCst) >= 1);
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "draft-1");
    assert_lacks(&missing, "No active draft");
}

#[test]
fn payroll_history_renders_runs_and_denies_tenant() {
    let allowed = render(runs, lp(Fake::sample()));
    assert_has(&allowed, "Payroll runs");
    assert_has(&allowed, "2026-02-10");
    assert_has(&allowed, "posted · 2026-01-01 – 2026-01-31");
    assert_has(&allowed, "4,280,500.00 THB");
    assert_has(&allowed, "1 of 1 payroll runs");
    assert_lacks(&allowed, "Sign-in required");
    assert_lacks(&allowed, "That record was not found.");
    let denied_fake = Fake::failing(PeopleError::Unauthorized);
    let denied = render(runs, lp(denied_fake));
    assert_has(&denied, "Payroll runs");
    assert_has(
        &denied,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_lacks(&denied, "2026-02-10");
    assert_lacks(&denied, "4,280,500.00 THB");
    assert_lacks(&denied, "1 of 1 payroll runs");
    let missing_fake = Fake::failing(PeopleError::NotFound);
    let missing = render(runs, lp(missing_fake));
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Sign-in required");
    assert_lacks(&missing, "2026-02-10");
    assert_lacks(&missing, "4,280,500.00 THB");
}

#[test]
fn advance_record_revoked_grants_hide_decide_actions_after_navigation() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut authorized_fake = Fake::sample();
    authorized_fake.advances_calls = calls.clone();
    let authorized = render(advance, rp(authorized_fake, "advance-1"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&authorized, "Ada Lovelace");
    assert_has(&authorized, "Decide this advance");
    assert_has(&authorized, "Record decision");
    let before = calls.load(Ordering::SeqCst);
    let mut revoked_fake = Fake::sample();
    revoked_fake.advances_calls = calls.clone();
    revoked_fake.advances = sample_advances("approver-1", &[], true);
    let revoked = render(advance, rp(revoked_fake, "advance-1"));
    assert!(calls.load(Ordering::SeqCst) > before);
    assert_has(&revoked, "Ada Lovelace");
    assert_has(&revoked, "School fees due this term");
    assert_lacks(&revoked, "Decide this advance");
    assert_lacks(&revoked, "Record decision");
}

#[test]
fn advance_list_revoked_option_hides_request_form_after_navigation() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut offered_fake = Fake::sample();
    offered_fake.advances_calls = calls.clone();
    let offered = render(advances, lp(offered_fake));
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_has(&offered, "Ada Lovelace");
    assert_has(&offered, "Request advance");
    assert_has(&offered, "Choose employee");
    assert_has(&offered, "First deduction");
    let before = calls.load(Ordering::SeqCst);
    let mut revoked_fake = Fake::sample();
    revoked_fake.advances_calls = calls.clone();
    revoked_fake.advances = sample_advances("approver-1", &["payroll.approve"], false);
    let revoked = render(advances, lp(revoked_fake));
    assert!(calls.load(Ordering::SeqCst) > before);
    assert_has(&revoked, "Ada Lovelace");
    assert_has(
        &revoked,
        "No active pay-group engagement is available for an advance.",
    );
    assert_lacks(&revoked, "Request advance");
    assert_lacks(&revoked, "Choose employee");
    assert_lacks(&revoked, "First deduction");
}

fn leave_admin_root(p: P) -> Element {
    LeaveAdmin(p.port, p.slug)
}

struct LeaveAdminLive {
    dom: VirtualDom,
    tree: Tree,
}

impl LeaveAdminLive {
    fn start(props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(leave_admin_root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        install_converter();
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn click(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_into(&mut self, attr: &str, value: &str) {
        let id = self.tree.input_id(attr);
        self.send(
            "input",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            id,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn leave_admin_create_type_submits_once_and_shows_created_after_reload() {
    let mut fake = Fake::sample();
    let type_calls = Arc::new(Mutex::new(Vec::new()));
    fake.leave_type_calls = type_calls.clone();
    let settings_calls = fake.leave_settings_calls.clone();
    let mut live = LeaveAdminLive::start(lp(fake));
    assert!(live.showing("Leave types"));
    assert!(live.showing("Sick leave"));
    assert!(live.showing("Create a leave type"));
    live.type_into("ppl-leave-type-code", " ANN ");
    live.type_into("ppl-leave-type-name", "Annual leave");
    live.type_into("ppl-leave-type-description", "Yearly rest");
    live.type_into("ppl-leave-type-evidence", "3");
    live.type_into("ppl-leave-type-evidence-note", "Clinic note");
    let before = settings_calls.load(Ordering::SeqCst);
    live.click("Create leave type");
    let calls = type_calls.lock().expect("leave type calls lock").clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0.code, "ANN");
    assert_eq!(calls[0].0.name, "Annual leave");
    assert_eq!(calls[0].0.description, "Yearly rest");
    assert!(calls[0].0.tracked);
    assert_eq!(calls[0].0.evidence_after_units, Some(3.0));
    assert_eq!(calls[0].0.evidence_note, "Clinic note");
    assert!(calls[0].1.starts_with("people-leave-type:"));
    assert!(settings_calls.load(Ordering::SeqCst) > before);
    assert!(live.showing("Leave type created · leave-type-new · ANN"));
    assert!(live.showing("Annual leave"));
}
