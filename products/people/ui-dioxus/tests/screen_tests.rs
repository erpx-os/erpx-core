use std::collections::VecDeque;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::{Element, VirtualDom};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_people_product_ui::port::{
    AccessEntry, BenefitCommand, BenefitDependent, BenefitDependentCreate, BenefitDetail,
    BenefitDetailElection,
    BenefitElection, BenefitElectionCreate, BenefitEvent, BenefitPayrollInput, BenefitPlan,
    BenefitPurchase, BenefitWindow, BenefitWorkspace, Fut, HttpPeoplePort, LeaveAdminCreated,
    LeaveCancel, LeaveCommand, LeaveCreate, LeaveDay, LeaveDetail, LeavePreview,
    LeavePreviewRequest, LeaveSettingsData, LeaveSubmit, LeaveType, LeaveTypeCreate,
    ORG_DRAFT_SAVE_ACTIONS, ORG_MOVE_STATUSES, ORG_MOVE_TARGET_KINDS, OrgDraft, OrgDraftContinue,
    OrgDraftDefinition, OrgDraftItem, OrgDraftPreview, OrgDraftPreviewRequest, OrgDraftSave,
    OrgDraftSubmit, OrgLegacyCase, OrgMove, OrgMoveCancel, OrgMoveInput, OrgMoveManager,
    OrgMovePerson, OrgMovePlacement, OrgMovePolicyChanges, OrgMovePolicyImpact,
    OrgMovePolicySource, OrgMovePreview, OrgMoveSubmit, OvertimeCommand, OvertimeDetails,
    OvertimePreviewRequest, PayslipComponent, PayslipDetail, PayslipItem, PayslipPage, PeopleError,
    PeoplePort, Person, PersonPage, RelationshipApplied, RelationshipApply, RelationshipChange,
    RelationshipOrganization, RelationshipPreview, RelationshipSubject, RelationshipTeam,
    LifecycleCase, LifecycleData, LifecycleNode, LifecycleOwner, LifecyclePosition, LifecycleRoster,
    LifecycleSettings, LifecycleTask,
    LevelLeaveSave,
    EvaluationGraphRow, EvaluationGraphWorkspace, ExplorerDetail, HrTopicData, HrTopicRow,
    PayrollMonthRow, RelationshipUnit,
    RelationshipsSnapshot, RosterAssignment, RosterCommand,
    RosterData, RosterPurchase, RosterRequest, RosterShift, RosterWeek, Run, RunApprove,
    RunCreate, RunDetail, RunPage, clock_ok, org_definition_ok, payroll_month_ok, valid_local_time,
    valid_monday,
};
use erpx_people_product_ui::screens::{
    BenefitDependentForm, BenefitElectionForm, LeaveForm, OrgDraftForm, OrgMoveForm, OvertimeForm,
    RelationshipForm, RunForm, View, benefit_action_label, benefit_purchase_allows,
    benefit_purchase_note, can_approve_run, can_benefit_dependent, can_benefit_election,
    can_benefit_plan, can_benefit_window, can_cancel_org_move, can_continue_org_draft,
    can_decide_overtime, can_edit_org_draft, can_edit_relationship_subject, can_export,
    can_leave_decide, can_submit_leave, can_manage_relationships, can_open_explorer_tab, can_open_hr_topic,
    can_overtime,
    can_submit_org_draft,
    can_submit_org_move, can_submit_relationship, classifications_of, component_rows,
    dependent_actions, dependent_row, dependent_rows, election_actions, election_row,
    election_rows, election_statuses_of, employees_of, error_line, explorer_available_kinds,
    explorer_default_tab, explorer_rows, explorer_view,
    filter_access_entries, filter_elections, filter_hr_rows, filter_org_moves, filter_overtime,
    filter_payslips, filter_relationships,
    leave_decide_actions,
    money, net_text, org_item_row, org_item_rows, org_move_preview_note, org_move_row,
    org_move_rows, org_move_statuses_of, org_preview_note, org_recent_row, org_request_row,
    overtime_row, overtime_rows, hr_topic_rows, pay_groups_of, payment_text, payslip_period,
    payslip_row,
    payslip_rows, person_rows, plan_actions, plan_benefit_dependent, plan_benefit_election,
    plan_benefit_election_action, plan_benefit_record_action, plan_cancel, plan_leave, plan_leave_submit,
    plan_leave_decide, plan_leave_type_create, LeaveTypeForm, leave_type_created_found,
    leave_type_rows, plan_org_draft_continue, plan_org_draft_preview, plan_org_draft_save,
    plan_org_draft_submit, plan_org_move_cancel, plan_org_move_preview, plan_org_move_submit,
    plan_org_open, plan_overtime_command, plan_overtime_create, plan_relationship_apply,
    plan_relationship_preview, plan_roster_request_create, plan_roster_request_decide,
    plan_roster_shift_cancel, plan_roster_shift_save, plan_roster_template,
    plan_roster_week_create, plan_roster_week_publish, plan_row, plan_rows, plan_run_approve,
    plan_run_create, relationship_organization_row, relationship_preview_note,
    relationship_subject_row, relationship_subject_rows, relationship_team_row, retryable,
    roster_decide_actions, roster_shift_rows, roster_template_rows, run_range, run_rows, run_title,
    access_entry_row, access_view_kind, access_view_ok, benefit_plan_elections,
    clearance_case_tasks, clearance_owner_flags, graph_conclusion_label,
    graph_default_kind, graph_kind_label, graph_kind_ok, graph_kinds, graph_missing,
    graph_points, move_review_form, payroll_settings_access, unassigned_list_path,
    unassigned_record_section_ok, unassigned_record_tab,
    move_review_pair_ok, move_review_supported, payroll_month_currencies, payroll_month_row,
    payroll_month_rows, port_scope, scoped_view, selected_benefit, selected_benefit_plan,
    selected_clearance_case,
    BenefitsEnrollmentsList, HrSettingsSection, MyBenefitsList, PeopleMove, RetirementList,
    hr_settings_initial_topic, hr_settings_section_ok, people_move_kind_ok, people_move_pair_ok,
    people_move_review_path,
    retirement_cases,
    selected_org_draft, selected_org_move, selected_payslip, selected_relationship_subject,
    selected_run,
    shifts_of_week, statutory_text, window_actions, window_row, window_rows,
};
use erpx_people_product_ui::screens::{
    RosterRequestForm, RosterShiftForm, RosterTemplateForm, RosterWeekForm,
    can_cancel_roster_shift, can_create_roster_request, can_decide_roster, can_manage_roster,
    can_publish_roster, filter_roster_shifts,
};
use erpx_people_product_ui::screens::{
    BenefitPlanRecordPane, BenefitPlanRecordPaneSection, BenefitRecord, BenefitRecordPane,
    BenefitRecordPaneSection, BenefitRecordSection, ClearanceRecordPane,
    ClearanceRecordPaneSection, PayrollMonthRecord,
    PayrollMonthRecordSection, PayslipRecord, PayslipRecordPane, PayslipRecordSection,
    PersonRecordSection, RunRecord, RunRecordSection,
    benefit_plan_list_path, benefit_plan_record_section_ok, benefit_record_list_path,
    benefit_record_section_ok, clearance_record_list_path, clearance_record_section_ok,
    payroll_month_record_list_path, payroll_month_record_section_ok, payslip_record_list_path,
    payslip_record_section_ok, person_record_list_path, person_record_section_ok, run_record_list_path,
    run_record_section_ok,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<VecDeque<Result<(u16, String), String>>>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self::queued(vec![Ok((status, body.to_owned()))])
    }

    fn down(message: &str) -> Self {
        Self::queued(vec![Err(message.to_owned())])
    }

    fn queued(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn step(&self) -> Result<TransportResponse, String> {
        let next = self
            .replies
            .lock()
            .expect("replies lock")
            .pop_front()
            .unwrap_or_else(|| Err("no reply queued".to_owned()));
        next.map(|(status, body)| TransportResponse { status, body })
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.step()
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.step()
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.step()
    }
}

struct Mock {
    people: Vec<Person>,
    runs: Vec<Run>,
    payslips: Vec<PayslipItem>,
    details: Vec<PayslipDetail>,
    benefits: BenefitWorkspace,
    benefit_detail: BenefitDetail,
    moves: Vec<OrgMove>,
    leave_settings: Arc<Mutex<LeaveSettingsData>>,
    leave_type_calls: Arc<Mutex<Vec<(LeaveTypeCreate, String)>>>,
    fail: Option<PeopleError>,
}

fn sample_leave_settings() -> LeaveSettingsData {
    LeaveSettingsData {
        types: Vec::new(),
        policies: Vec::new(),
        calendars: Vec::new(),
        engagements: Vec::new(),
        assignments: Vec::new(),
        eligibilities: Vec::new(),
        holidays: Vec::new(),
    }
}

fn sample_plan(created_by: &str, status: &str) -> BenefitPlan {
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
        status: status.to_owned(),
        version: 2,
        created_by: created_by.to_owned(),
        reviewed_by: None,
        created_at: 1769900000000,
        updated_at: 1769900000000,
        required_eligibility_code: None,
    }
}

fn sample_window(created_by: &str, status: &str) -> BenefitWindow {
    BenefitWindow {
        id: "window-1".to_owned(),
        name: "2026 enrollment".to_owned(),
        opens_on: "2026-01-01".to_owned(),
        closes_on: "2026-01-31".to_owned(),
        effective_on: "2026-02-01".to_owned(),
        status: status.to_owned(),
        version: 1,
        created_by: created_by.to_owned(),
        reviewed_by: None,
        created_at: 1769900000000,
        updated_at: 1769900000000,
    }
}

fn sample_dependent(created_by: &str, status: &str) -> BenefitDependent {
    BenefitDependent {
        id: "dependent-1".to_owned(),
        person_id: "person-1".to_owned(),
        name: "Ada Junior".to_owned(),
        relationship: "child".to_owned(),
        birth_date: "2020-05-01".to_owned(),
        status: status.to_owned(),
        version: 1,
        created_by: created_by.to_owned(),
        reviewed_by: None,
        created_at: 1769900000000,
        updated_at: 1769900000000,
    }
}

fn sample_election(status: &str) -> BenefitElection {
    BenefitElection {
        id: "election-1".to_owned(),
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

fn sample_benefit_detail(status: &str) -> BenefitDetail {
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
            status: status.to_owned(),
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

fn sample_benefits() -> BenefitWorkspace {
    BenefitWorkspace {
        actor_id: "user-1".to_owned(),
        can_write: true,
        can_review: true,
        can_manage_documents: false,
        work_context: "a".repeat(64),
        plans: vec![sample_plan("user-2", "published")],
        windows: vec![sample_window("user-2", "open")],
        dependents: vec![sample_dependent("user-1", "pending")],
        elections: vec![sample_election("elected"), sample_election("submitted")],
        purchase: None,
    }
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

fn sample_payslip_detail(item: &PayslipItem) -> PayslipDetail {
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

fn org_move_input() -> OrgMoveInput {
    OrgMoveInput {
        position_id: "pos-1".to_owned(),
        expected_version: 3,
        target_kind: "level".to_owned(),
        target_id: "level-2".to_owned(),
        effective_at: 1_893_456_000_000,
        timezone: "Asia/Bangkok".to_owned(),
        manager_assignments: vec![
            OrgMoveManager {
                engagement_id: "eng-1".to_owned(),
                manager_person_id: Some("person-9".to_owned()),
            },
            OrgMoveManager {
                engagement_id: "eng-2".to_owned(),
                manager_person_id: None,
            },
        ],
        reports_to_position_id: None,
        reason: "Promote the reviewed position".to_owned(),
    }
}

fn org_move_placement(level_id: &str) -> OrgMovePlacement {
    OrgMovePlacement {
        branch_id: Some("branch-1".to_owned()),
        department_id: Some("dept-1".to_owned()),
        level_id: Some(level_id.to_owned()),
        manager_person_id: Some("person-9".to_owned()),
    }
}

fn org_move_preview(token: &str, ready: bool) -> OrgMovePreview {
    OrgMovePreview {
        preview_token: token.to_owned(),
        expires_at: 1_893_456_900_000,
        ready,
        blockers: if ready {
            Vec::new()
        } else {
            vec!["A holder already has an open placement.".to_owned()]
        },
        before: org_move_placement("level-1"),
        after: org_move_placement("level-2"),
        people: vec![OrgMovePerson {
            engagement_id: "eng-1".to_owned(),
            person_id: "person-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            before: org_move_placement("level-1"),
            after: org_move_placement("level-2"),
            leave_effective_from: Some("2026-02-01".to_owned()),
            leave_note: "Leave follows the new level".to_owned(),
        }],
        policy_changes: OrgMovePolicyChanges {
            added: vec![OrgMovePolicyImpact {
                connection_id: "connection-1".to_owned(),
                gpo_id: "gpo-1".to_owned(),
                user_filter_group_id: "group-1".to_owned(),
                computer_target_ou_id: "ou-1".to_owned(),
                before_sources: vec![OrgMovePolicySource {
                    rule_id: "rule-1".to_owned(),
                    kind: "gpo".to_owned(),
                    id: "gpo-1".to_owned(),
                }],
                after_sources: vec![
                    OrgMovePolicySource {
                        rule_id: "rule-1".to_owned(),
                        kind: "gpo".to_owned(),
                        id: "gpo-1".to_owned(),
                    },
                    OrgMovePolicySource {
                        rule_id: "rule-2".to_owned(),
                        kind: "gpo".to_owned(),
                        id: "gpo-2".to_owned(),
                    },
                ],
            }],
            removed: Vec::new(),
            retained: Vec::new(),
        },
        affected_count: 1,
        effective_at: 1_893_456_000_000,
        timezone: "Asia/Bangkok".to_owned(),
    }
}

fn sample_org_move(status: &str, version: i64) -> OrgMove {
    OrgMove {
        id: "position-move-1".to_owned(),
        company_id: "co1".to_owned(),
        position_id: "pos-1".to_owned(),
        status: status.to_owned(),
        version,
        effective_at: 1_893_456_000_000,
        definition: org_move_input(),
        preview: org_move_preview("tok-move-1", true),
        created_by: "user-1".to_owned(),
        created_at: 1000,
        updated_at: 2000,
        applied_at: None,
        last_error: None,
    }
}

impl Mock {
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
            details: Vec::new(),
            benefits: sample_benefits(),
            benefit_detail: sample_benefit_detail("elected"),
            moves: {
                let mut second = sample_org_move("applied", 2);
                second.id = "position-move-2".to_owned();
                vec![sample_org_move("scheduled", 1), second]
            },
            leave_settings: Arc::new(Mutex::new(sample_leave_settings())),
            leave_type_calls: Arc::new(Mutex::new(Vec::new())),
            fail: None,
        }
    }
}

impl PeoplePort for Mock {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        let page = PersonPage {
            items: self.people.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        let found = self.people.iter().find(|person| person.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        let page = RunPage {
            items: self.runs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        let found = self.runs.iter().find(|run| run.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_payslips<'a>(&'a self) -> Fut<'a, PayslipPage> {
        let page = PayslipPage {
            items: self.payslips.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_run_payslips<'a>(&'a self, run_id: &'a str) -> Fut<'a, PayslipPage> {
        let page = PayslipPage {
            items: self
                .payslips
                .iter()
                .filter(|item| item.run_id == run_id)
                .cloned()
                .collect(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_payslip<'a>(&'a self, id: &'a str) -> Fut<'a, PayslipDetail> {
        let found = self
            .details
            .iter()
            .find(|detail| detail.id == id)
            .cloned()
            .or_else(|| {
                self.payslips
                    .iter()
                    .find(|item| item.id == id)
                    .map(sample_payslip_detail)
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => found.ok_or(PeopleError::NotFound),
            }
        })
    }

    fn get_payslip_export<'a>(&'a self, id: &'a str) -> Fut<'a, String> {
        let found = self.payslips.iter().any(|item| item.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => {
                    if found {
                        Ok("<!doctype html><html>payslip</html>".to_owned())
                    } else {
                        Err(PeopleError::NotFound)
                    }
                }
            }
        })
    }

    fn get_benefits<'a>(&'a self, _personal: bool) -> Fut<'a, BenefitWorkspace> {
        let found = self.benefits.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_benefit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, BenefitDetail> {
        let found = if self.benefit_detail.election.id == id {
            Some(self.benefit_detail.clone())
        } else {
            None
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => found.ok_or(PeopleError::NotFound),
            }
        })
    }

    fn list_org_moves<'a>(&'a self) -> Fut<'a, Vec<OrgMove>> {
        let found = self.moves.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_org_move<'a>(&'a self, id: &'a str) -> Fut<'a, Option<OrgMove>> {
        let found = self.moves.iter().find(|m| m.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_leave_settings<'a>(&'a self) -> Fut<'a, LeaveSettingsData> {
        let found = self
            .leave_settings
            .lock()
            .expect("leave settings lock")
            .clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn create_leave_type<'a>(
        &'a self,
        req: &'a LeaveTypeCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        let id = {
            let mut calls = self.leave_type_calls.lock().expect("leave type calls lock");
            calls.push((req.clone(), key.to_owned()));
            format!("leave-type-{}", calls.len())
        };
        {
            let mut settings = self.leave_settings.lock().expect("leave settings lock");
            settings.types.push(LeaveType {
                id: id.clone(),
                name: req.name.clone(),
                tracked: req.tracked,
            });
        }
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(LeaveAdminCreated { id }),
            }
        })
    }
}

#[test]
fn mock_people_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_people()).expect("people page");
    let rows = person_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Ada Lovelace");
    assert_eq!(rows[0].sub, "Engineer · Bangkok · active");
    assert_eq!(rows[0].amount, "ada@example.test");
    let found = run(mock.get_person("person-2")).expect("person read");
    assert_eq!(
        found.map(|person| person.name),
        Some("Grace Hopper".to_owned())
    );
    let absent = run(mock.get_person("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_run_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_runs()).expect("run page");
    let rows = run_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "2026-02-10");
    assert_eq!(rows[0].sub, "posted · 2026-01-01 – 2026-01-31");
    assert_eq!(rows[0].amount, "4,280,500.00 THB");
    let found = run(mock.get_run("run-1")).expect("run read");
    assert_eq!(found.map(|run| run.state), Some("posted".to_owned()));
    let absent = run(mock.get_run("nope")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn run_title_falls_back_to_period_range() {
    let mut entry = Mock::sample().runs[0].clone();
    assert_eq!(run_range(&entry), "2026-01-01 – 2026-01-31");
    entry.pay_date.clear();
    assert_eq!(run_title(&entry), "2026-01-01 – 2026-01-31");
    entry.period_start.clear();
    entry.period_end.clear();
    assert_eq!(run_title(&entry), "run-1");
}

#[test]
fn empty_pages_have_no_rows() {
    let people = PersonPage { items: Vec::new() };
    let runs = RunPage { items: Vec::new() };
    assert!(person_rows(&people).is_empty());
    assert!(run_rows(&runs).is_empty());
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(428_050_000, "THB"), "4,280,500.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-500, "USD"), "-5.00 USD");
    assert_eq!(money(1_234_567_890, "THB"), "12,345,678.90 THB");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&PeopleError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&PeopleError::Unauthorized));
    assert_eq!(
        error_line(&PeopleError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&PeopleError::NotFound));
    assert_eq!(
        error_line(&PeopleError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&PeopleError::Unavailable("down".to_owned())));
    assert!(!retryable(&PeopleError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(PeopleError::Unavailable("down".to_owned()));
    let err = run(mock.list_people()).expect_err("page must fail");
    assert_eq!(err, PeopleError::Unavailable("down".to_owned()));
}

#[test]
fn mock_leave_type_create_records_request_and_key() {
    let mock = Mock::sample();
    let req = LeaveTypeCreate {
        code: "ANN".to_owned(),
        name: "Annual leave".to_owned(),
        description: "Yearly rest".to_owned(),
        tracked: true,
        evidence_after_units: Some(3.0),
        evidence_note: "Clinic note".to_owned(),
    };
    let created = run(mock.create_leave_type(&req, "people-leave-type:test"))
        .expect("type created");
    assert_eq!(created.id, "leave-type-1");
    let calls = mock
        .leave_type_calls
        .lock()
        .expect("leave type calls lock")
        .clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, req);
    assert_eq!(calls[0].1, "people-leave-type:test");
    let settings = run(mock.get_leave_settings()).expect("leave settings");
    assert!(leave_type_created_found(&settings, &created.id));
    let rows = leave_type_rows(&settings);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Annual leave");
    assert!(plan_leave_type_create(&None, &LeaveTypeForm::default()).is_none());
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpPeoplePort<Rec> {
    HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        transport,
    )
    .with_context(ctx())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_people_request_shape() {
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = http(rec.clone());
    let page = run(port.list_people()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people-payroll/people-list"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_list_people_parse_array() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"person-1","user_id":"usr-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","status":"active","job_title":"Engineer","branch_name":"Bangkok"}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_people()).expect("page");
    assert_eq!(page.items.len(), 1);
    let person = &page.items[0];
    assert_eq!(person.id, "person-1");
    assert_eq!(person.name, "Ada Lovelace");
    assert_eq!(person.email, "ada@example.test");
    assert_eq!(person.job_title, "Engineer");
    assert_eq!(person.branch, "Bangkok");
    assert_eq!(person.state, "active");
}

#[test]
fn http_list_runs_parse_array() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","revision":1,"version":3,"net_payable_minor":428050000}],"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_runs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let entry = &page.items[0];
    assert_eq!(entry.id, "run-1");
    assert_eq!(entry.period_start, "2026-01-01");
    assert_eq!(entry.period_end, "2026-01-31");
    assert_eq!(entry.pay_date, "2026-02-10");
    assert_eq!(entry.currency, "THB");
    assert_eq!(entry.state, "posted");
    assert_eq!(entry.net_minor, Some(428_050_000));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs"
    );
}

#[test]
fn http_list_runs_parse_totals_net() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"run-2","pay_group_id":"group-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"preview","mode":"standard","revision":1,"version":3,"totals_json":"{\"net\":12345}","payment_batch_id":null,"payment_status":null,"net_payable_minor":null}],"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_runs()).expect("page");
    assert_eq!(page.items[0].net_minor, Some(12_345));
}

#[test]
fn http_get_person_parse_nested() {
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","job_title":"Engineer","branch_id":"branch-1","status":"active"},"leave":[],"time":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_person("person-1")).expect("person");
    let person = got.expect("some person");
    assert_eq!(person.name, "Ada Lovelace");
    assert_eq!(person.branch, "branch-1");
    assert_eq!(person.state, "active");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/person-1"
    );
}

#[test]
fn http_get_person_prefers_branch_name_over_branch_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","job_title":"Engineer","branch_name":"Bangkok","branch_id":"branch-1","status":"active"},"leave":[],"time":[]},"context":{}}"#,
    );
    let port = http(rec);
    let got = run(port.get_person("person-1")).expect("person");
    assert_eq!(got.expect("some person").branch, "Bangkok");
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","job_title":"Engineer","branch_name":null,"branch_id":"branch-1","status":"active"},"leave":[],"time":[]},"context":{}}"#,
    );
    let port = http(rec);
    let got = run(port.get_person("person-1")).expect("person");
    assert_eq!(got.expect("some person").branch, "branch-1");
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","job_title":"Engineer","branch_name":123,"branch_id":"branch-1","status":"active"},"leave":[],"time":[]},"context":{}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.get_person("person-1")).expect_err("malformed branch name"),
        PeopleError::Unavailable("malformed person".to_owned())
    );
}

#[test]
fn http_get_person_parse_trimmed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","engagement_id":"eng-1","engagement_version":3,"pay_group_id":"group-1","currency":"THB"}}}"#,
    );
    let port = http(rec);
    let got = run(port.get_person("person-1")).expect("person");
    let person = got.expect("some person");
    assert_eq!(person.name, "");
    assert_eq!(person.job_title, "");
    assert_eq!(person.email, "");
    assert_eq!(person.branch, "");
    assert_eq!(person.state, "");
}

#[test]
fn http_get_run_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"run":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","revision":1,"version":3,"totals_json":"{\"net\":5000}"},"items":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_run("run-1")).expect("run");
    let entry = got.expect("some run");
    assert_eq!(entry.net_minor, Some(5_000));
    assert_eq!(entry.state, "posted");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_people()).expect_err("must be unauthorized");
    assert_eq!(err, PeopleError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.get_run("run-1")).expect_err("must be unauthorized");
    assert_eq!(err, PeopleError::Forbidden("No access".to_owned()));
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PERSON_NOT_FOUND","message":"Person not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_person("person-9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PAYROLL_RUN_NOT_FOUND","message":"Payroll run not found."}}"#,
    ));
    assert_eq!(run(port.get_run("run-9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_runs()).expect_err("list 404 must fail");
    assert_eq!(err, PeopleError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_runs()).expect_err("must be unavailable");
    assert_eq!(
        err,
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PEOPLE_PAYROLL_PEOPLE_LIST_READ_UNAVAILABLE","message":"The native People Payroll people-list service is unavailable."}}"#,
    ));
    let err = run(port.list_people()).expect_err("must be unavailable");
    assert_eq!(
        err,
        PeopleError::Unavailable(
            "The native People Payroll people-list service is unavailable.".to_owned()
        )
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpPeoplePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_people()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        PeopleError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_person("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PeopleError::Invalid("person id is required".to_owned())
    );
    let err = run(port.get_run("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PeopleError::Invalid("payroll run id is required".to_owned())
    );
}

#[test]
fn http_list_people_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"items":[{"id":"person-1"}]}}"#,
        r#"{"data":[{"id":"person-1","legal_name":"Ada"}]}"#,
        r#"{"data":[{"id":null,"legal_name":"Ada","preferred_name":null,"email":null,"status":null,"job_title":null,"branch_name":null}]}"#,
        r#"{"data":[{"id":"person-1","legal_name":7,"preferred_name":null,"email":null,"status":null,"job_title":null,"branch_name":null}]}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.list_people()).expect_err("malformed list must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_people_null_names_are_not_the_id() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"person-1","legal_name":null,"preferred_name":null,"email":null,"status":null,"job_title":null,"branch_name":null},{"id":"person-2","legal_name":null,"preferred_name":"Bee","email":null,"status":null,"job_title":null,"branch_name":null}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_people()).expect("page");
    assert_eq!(page.items[0].name, "");
    assert_eq!(page.items[1].name, "Bee");
}

#[test]
fn http_list_runs_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"runs":[]}}"#,
        r#"{"data":[{"id":"run-1","currency":"THB","status":"draft","totals_json":"{}"}]}"#,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":{"net":5}}]}"#,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":"not json"}]}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.list_runs()).expect_err("malformed list must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_runs_net_presence_rules() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":"{}","net_payable_minor":null},{"id":"run-2","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":"{\"net\":999}","net_payable_minor":0},{"id":"run-3","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":null,"net_payable_minor":null}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_runs()).expect("page");
    assert_eq!(page.items[0].net_minor, None);
    assert_eq!(net_text(&page.items[0]), "");
    assert_eq!(page.items[1].net_minor, Some(0));
    assert_eq!(page.items[2].net_minor, None);
    assert_eq!(run_rows(&page)[1].amount, "0.00 THB");
}

#[test]
fn http_get_run_payment_only_net_falls_back_to_batch() {
    let batch = |total_minor: i64, currency: &str| {
        format!(
            r#"{{"id":"batch-1","source_type":"payroll","source_id":"run-1","currency":"{currency}","status":"draft","format_code":"generic-csv","file_key":null,"file_checksum":null,"total_minor":{total_minor},"version":1,"created_by":"user-1","approved_by":null,"exported_at":null,"bank_account_id":"bank-1","retry_requested_by":null}}"#
        )
    };
    let body = |totals_json: &str, batch_json: &str| {
        format!(
            r#"{{"data":{{"run":{{"id":"run-1","pay_group_id":"group-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","mode":"production","version":3,"totals_json":{totals_json}}},"paymentBatch":{batch_json},"paymentItems":[]}},"context":{{}}}}"#
        )
    };
    for totals_json in ["{}", r#""{}""#] {
        let port = http(Rec::new(200, &body(totals_json, &batch(777, "THB"))));
        let got = run(port.get_run("run-1")).expect("payment-only run");
        let entry = got.expect("some run");
        assert_eq!(entry.net_minor, Some(777));
        assert_eq!(net_text(&entry), "7.77 THB");
        let port = http(Rec::new(200, &body(totals_json, &batch(777, "THB"))));
        let detail = run(port.get_run_detail("run-1")).expect("payment-only detail");
        assert_eq!(detail.expect("some detail").net_minor, Some(777));
    }
    let own_net = r#"{"data":{"run":{"id":"run-1","pay_group_id":"group-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","mode":"production","version":3,"totals_json":"{\"net\":555}"},"paymentBatch":BATCH,"paymentItems":[]},"context":{}}"#;
    let port = http(Rec::new(200, &own_net.replace("BATCH", &batch(777, "THB"))));
    let got = run(port.get_run("run-1")).expect("run net wins");
    assert_eq!(got.expect("some run").net_minor, Some(555));
    let port = http(Rec::new(200, &body(r#""{}""#, &batch(777, "USD"))));
    let got = run(port.get_run("run-1")).expect("currency mismatch keeps blank");
    assert_eq!(got.expect("some run").net_minor, None);
    let port = http(Rec::new(
        200,
        &body(
            "{}",
            &batch(777, "THB").replace(r#""source_id":"run-1""#, r#""source_id":"run-2""#),
        ),
    ));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("foreign batch must fail closed"),
        PeopleError::Unavailable("malformed run".to_owned())
    );
}

#[test]
fn http_get_person_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"person":{"id":"person-2","legal_name":"Ada","preferred_name":null,"email":null,"job_title":null,"branch_id":null,"status":null}}}"#,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada","preferred_name":null,"job_title":null,"branch_id":null,"status":null}}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_person("person-1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_run_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":"{\"net\":5}"}}"#,
        r#"{"data":{"run":{"id":"run-2","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":"{\"net\":5}"}}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_run("run-1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"run":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":"{}"}}}"#,
    );
    let port = http(rec);
    let got = run(port.get_run("run-1")).expect("draft run");
    assert_eq!(got.expect("some run").net_minor, None);
}

#[test]
fn http_detail_generic_404_is_not_none() {
    for code in ["NOT_FOUND", "SOME_OTHER_CODE"] {
        let body = format!(r#"{{"error":{{"code":"{code}","message":"gone"}}}}"#);
        let port = http(Rec::new(404, &body));
        assert_eq!(
            run(port.get_person("person-9")).expect_err("generic 404 must fail"),
            PeopleError::NotFound
        );
        let port = http(Rec::new(404, &body));
        assert_eq!(
            run(port.get_run("run-9")).expect_err("generic 404 must fail"),
            PeopleError::NotFound
        );
    }
    let port = http(Rec::new(404, "not json"));
    assert_eq!(
        run(port.get_person("person-9")).expect_err("codeless 404 must fail"),
        PeopleError::NotFound
    );
}

#[test]
fn http_detail_denied_is_unauthorized_not_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERSON_DETAILS_FORBIDDEN","message":"Open the Holding directory."}}"#,
    ));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("denied must fail"),
        PeopleError::Forbidden("Open the Holding directory.".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("denied must fail"),
        PeopleError::Forbidden("No access".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_people()).expect_err("denied list must fail"),
        PeopleError::Forbidden("No access".to_owned())
    );
}

#[test]
fn http_detail_transport_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("transport must fail"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("transport must fail"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

const PERSON_FULL: &str = r#"{"id":"person-1","user_id":"usr-1","company_id":"co1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","phone":null,"work_email":"ada@work.test","work_phone":null,"status":"active","version":2,"job_title":"Engineer","branch_id":"branch-1","department_id":"dept-1","engagement_id":"eng-1","engagement_version":3,"worker_type":"employee","employment_type":"full_time","start_date":"2026-01-01","end_date":null,"currency":"THB","engagement_status":"active","pay_group_id":"group-1","level_name":"L5"}"#;

fn person_leg(person: &str) -> String {
    format!(r#"{{"data":{{"person":{person},"leave":[],"time":[]}},"context":{{}}}}"#)
}

fn explorer_leg(private_person: &str) -> String {
    format!(
        r#"{{"data":{{"selection":{{"kind":"person","id":"eng-1"}},"tab":"Profile","tabs":["Profile","Employment","History"],"privatePerson":{private_person},"organization":null,"groups":[],"editorNodes":[],"staffOptions":null,"lifecycle":null,"history":[],"branding":null,"authority":null}},"context":{{}}}}"#
    )
}

fn ok(body: String) -> Result<(u16, String), String> {
    Ok((200, body))
}

fn header_on<'a>(call: &'a (String, String, Vec<(String, String)>), name: &str) -> Option<&'a str> {
    header(&call.2, name)
}

fn posted_body(call: &(String, String, Vec<(String, String)>)) -> serde_json::Value {
    let body = call.0.strip_prefix("POST ").expect("post call");
    serde_json::from_str(body).expect("post body json")
}

#[test]
fn http_get_person_profile_full_two_leg() {
    let private = format!(
        r#"{{"person":{PERSON_FULL},"leave":[],"time":[],"revisions":[],"recommendedPay":null}}"#
    );
    let rec = Rec::queued(vec![
        ok(person_leg(PERSON_FULL)),
        ok(explorer_leg(&private)),
    ]);
    let port = http(rec.clone());
    let profile = run(port.get_person_profile("person-1")).expect("profile");
    assert_eq!(profile.person_id, "person-1");
    assert_eq!(profile.engagement_id, "eng-1");
    assert_eq!(profile.tabs, vec!["Profile", "Employment", "History"]);
    let fields = profile.fields.expect("full fields");
    assert_eq!(fields.name, "Ada Lovelace");
    assert_eq!(fields.email, "ada@example.test");
    assert_eq!(fields.work_email, "ada@work.test");
    assert_eq!(fields.phone, "");
    assert_eq!(fields.job_title, "Engineer");
    assert_eq!(fields.worker_type, "employee");
    assert_eq!(fields.employment_type, "full_time");
    assert_eq!(fields.start_date, "2026-01-01");
    assert_eq!(fields.end_date, "");
    assert_eq!(fields.level_name, "L5");
    assert_eq!(fields.engagement_status, "active");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/person-1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/explorer-detail?kind=person&id=eng-1&tab=Profile"
    );
    assert_eq!(header_on(&calls[1], "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_person_profile_archived_flag_from_status() {
    for (status, engagement_status) in [("archived", "ended"), ("active", "ended")] {
        let person = PERSON_FULL
            .replace(r#""status":"active""#, &format!(r#""status":"{status}""#))
            .replace(
                r#""engagement_status":"active""#,
                &format!(r#""engagement_status":"{engagement_status}""#),
            );
        let rec = Rec::queued(vec![ok(person_leg(&person)), ok(explorer_leg("null"))]);
        let port = http(rec.clone());
        let profile = run(port.get_person_profile("person-1")).expect("profile");
        assert!(profile.fields.is_none());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert!(
            calls[1].1.ends_with("&tab=Profile&archived=true"),
            "url {}",
            calls[1].1
        );
    }
}

#[test]
fn http_get_person_profile_trimmed_leg_and_restricted_private() {
    let trimmed = r#"{"id":"person-1","engagement_id":"eng-1","engagement_version":3,"pay_group_id":"group-1","currency":"THB"}"#;
    let rec = Rec::queued(vec![ok(person_leg(trimmed)), ok(explorer_leg("null"))]);
    let port = http(rec.clone());
    let profile = run(port.get_person_profile("person-1")).expect("profile");
    assert!(profile.fields.is_none());
    assert_eq!(profile.engagement_id, "eng-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        !calls[1].1.contains("archived"),
        "trimmed leg has no status to claim archived: {}",
        calls[1].1
    );
    let pay_only = r#"{"person":{"id":"person-1","engagement_id":"eng-1","engagement_version":3,"pay_group_id":"group-1","currency":"THB"},"leave":[],"time":[]}"#;
    let rec = Rec::queued(vec![ok(person_leg(trimmed)), ok(explorer_leg(pay_only))]);
    let port = http(rec);
    let profile = run(port.get_person_profile("person-1")).expect("profile");
    assert!(profile.fields.is_none());
    assert_eq!(profile.tabs.len(), 3);
}

#[test]
fn http_get_person_profile_not_found_legs() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PERSON_NOT_FOUND","message":"Person not found in this workspace."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-9")).expect_err("leg1 missing"),
        PeopleError::NotFound
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::queued(vec![
        ok(person_leg(PERSON_FULL)),
        Err("connection refused".to_owned()),
    ]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg2 transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
    for code in ["EXPLORER_ITEM_NOT_FOUND", "NOT_FOUND"] {
        let body = format!(r#"{{"error":{{"code":"{code}","message":"gone"}}}}"#);
        let rec = Rec::queued(vec![ok(person_leg(PERSON_FULL)), Ok((404, body))]);
        let port = http(rec.clone());
        assert_eq!(
            run(port.get_person_profile("person-1")).expect_err("leg2 missing"),
            PeopleError::NotFound
        );
        assert_eq!(rec.calls().len(), 2);
    }
    let rec = Rec::queued(vec![Err("connection refused".to_owned())]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg1 transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_person_profile_denied_and_malformed_legs() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"PERSON_DETAILS_FORBIDDEN","message":"Open the Holding directory."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg1 denied"),
        PeopleError::Forbidden("Open the Holding directory.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::queued(vec![
        ok(person_leg(PERSON_FULL)),
        Ok((
            403,
            r#"{"error":{"code":"EXPLORER_TAB_FORBIDDEN","message":"No section."}}"#.to_owned(),
        )),
    ]);
    let port = http(rec);
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg2 denied"),
        PeopleError::Forbidden("No section.".to_owned())
    );
    let no_engagement =
        PERSON_FULL.replace(r#""engagement_id":"eng-1","engagement_version":3,"#, "");
    let rec = Rec::new(200, &person_leg(&no_engagement));
    let port = http(rec.clone());
    let err = run(port.get_person_profile("person-1")).expect_err("missing engagement");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    assert_eq!(rec.calls().len(), 1);
    let bad_selection = explorer_leg("null").replace(r#""id":"eng-1""#, r#""id":"eng-9""#);
    let bad_tab = explorer_leg("null").replace(r#""tab":"Profile""#, r#""tab":"Overview""#);
    let bad_tabs = explorer_leg("null").replace(
        r#""tabs":["Profile","Employment","History"]"#,
        r#""tabs":["Overview"]"#,
    );
    let bad_person = format!(
        r#"{{"person":{{"id":"person-9","engagement_id":"eng-1","legal_name":"Ada","preferred_name":null}}}}"#
    );
    let missing_id = format!(
        r#"{{"person":{{"engagement_id":"eng-1","legal_name":"Ada","preferred_name":null}}}}"#
    );
    let missing_engagement = format!(
        r#"{{"person":{{"id":"person-1","legal_name":"Ada","preferred_name":null}}}}"#
    );
    let duplicate_tabs = explorer_leg("null").replace(
        r#""tabs":["Profile","Employment","History"]"#,
        r#""tabs":["Profile","Profile"]"#,
    );
    for body in [
        bad_selection,
        bad_tab,
        bad_tabs,
        duplicate_tabs,
        explorer_leg(&bad_person),
        explorer_leg(&missing_id),
        explorer_leg(&missing_engagement),
    ] {
        let rec = Rec::queued(vec![ok(person_leg(PERSON_FULL)), ok(body.clone())]);
        let port = http(rec);
        let err = run(port.get_person_profile("person-1")).expect_err("malformed profile");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_person_profile("")).expect_err("empty id");
    assert_eq!(
        err,
        PeopleError::Invalid("person id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

const LEAVE_ITEM: &str = r#"{"id":"leave-1","number":"LV-1","start_date":"2026-12-20","end_date":"2026-12-22","start_segment":null,"end_segment":null,"calculated_units":3.0,"days":3,"state":"approved","cancellation_state":null,"version":2,"created_at":1763000000000,"updated_at":1763000000000,"decision_note":null,"leave_type_name":"Annual leave"}"#;

#[test]
fn http_get_leave_summary_parse_and_setup() {
    let body = format!(
        r#"{{"data":{{"asOf":1763000000000,"setupRequired":false,"setupMessage":null,"policy":{{"id":"polver-1","name":"Annual Policy","version":4,"timezone":"Asia/Bangkok"}},"balances":[{{"type":{{"id":"type-1","code":"ANNUAL","name":"Annual leave","tracked":true}},"available":10.0,"reserved":2.0,"used":3.0,"accrued":15.0}}],"upcoming":[{LEAVE_ITEM}],"pending":[],"history":[],"holidays":[{{"holiday_date":"2026-12-25","name":"Founders Day"}}]}},"context":{{}}}}"#
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let summary = run(port.get_leave_summary()).expect("summary");
    assert!(!summary.setup_required);
    assert_eq!(summary.setup_message, None);
    assert_eq!(summary.policy_id.as_deref(), Some("polver-1"));
    assert_eq!(summary.policy_name, "Annual Policy");
    assert_eq!(summary.policy_version, 4);
    assert_eq!(summary.balances.len(), 1);
    assert_eq!(summary.balances[0].code, "ANNUAL");
    assert!(summary.balances[0].tracked);
    assert_eq!(summary.balances[0].available, 10.0);
    assert_eq!(summary.upcoming.len(), 1);
    assert_eq!(summary.upcoming[0].id, "leave-1");
    assert_eq!(summary.upcoming[0].units, Some(3.0));
    assert_eq!(summary.holidays[0].date, "2026-12-25");
    assert_eq!(summary.holidays[0].name, "Founders Day");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave/summary"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"asOf":1,"setupRequired":true,"setupMessage":"Finish setup.","policy":null,"balances":[],"upcoming":[],"pending":[],"history":[],"holidays":[]}}"#,
    );
    let port = http(rec);
    let summary = run(port.get_leave_summary()).expect("setup summary");
    assert!(summary.setup_required);
    assert_eq!(summary.setup_message.as_deref(), Some("Finish setup."));
    assert_eq!(summary.policy_id, None);
    assert_eq!(summary.policy_version, 0);
}

#[test]
fn http_context_user_stamp_reaches_leave_and_roster_once() {
    let leave_body = r#"{"data":{"asOf":1,"setupRequired":true,"setupMessage":"Finish setup.","policy":null,"balances":[],"upcoming":[],"pending":[],"history":[],"holidays":[]}}"#;
    let rec = Rec::new(200, leave_body);
    let port = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.get_leave_summary()).expect("leave summary");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-user"), Some("u-1"));
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, &roster_body());
    let port = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.get_roster("dept-1", "2026-11-23")).expect("roster");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header_on(&calls[0], "x-erpx-context-user"), Some("u-1"));
    let rec = Rec::new(200, leave_body);
    let port = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-company".to_owned(), "co-stamped".to_owned()),
            (
                "x-erpx-context-assignment".to_owned(),
                "asg-stamped".to_owned(),
            ),
            ("x-erpx-context-revision".to_owned(), "9".to_owned()),
            (
                "x-erpx-context-assignment-version".to_owned(),
                "4".to_owned(),
            ),
            (
                "x-erpx-workspace-branch".to_owned(),
                "bkk-stamped".to_owned(),
            ),
            ("x-erpx-context-user".to_owned(), "u-stamped".to_owned()),
        ],
        rec.clone(),
    );
    run(port.get_leave_summary()).expect("stamped leave summary");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    for (name, value) in [
        ("x-erpx-context-company", "co-stamped"),
        ("x-erpx-context-assignment", "asg-stamped"),
        ("x-erpx-context-revision", "9"),
        ("x-erpx-context-assignment-version", "4"),
        ("x-erpx-workspace-branch", "bkk-stamped"),
    ] {
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count(),
            1,
            "{name} must reach the native leave read exactly once"
        );
        assert_eq!(header_on(&calls[0], name), Some(value));
    }
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        0,
        "stamped user without explicit selection must be withheld"
    );
}

#[test]
fn http_mixed_case_stale_actor_withheld_without_valid_context_user() {
    fn user_values<'a>(headers: &'a [(String, String)]) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let leave_body = r#"{"data":{"asOf":1,"setupRequired":true,"setupMessage":"Finish setup.","policy":null,"balances":[],"upcoming":[],"pending":[],"history":[],"holidays":[]}}"#;
    let mixed = || vec![("X-Erpx-Context-User".to_owned(), "stale-user".to_owned())];
    let rec = Rec::new(200, leave_body);
    let port = HttpPeoplePort::new("http://127.0.0.1:4100", "acme", mixed(), rec.clone())
        .with_context(ctx());
    run(port.get_leave_summary()).expect("leave summary");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        user_values(&calls[0].2).is_empty(),
        "missing context user must not send stale actor"
    );
    for replacement in ["", "bad\tuser", "\u{fc}ser-1"] {
        let rec = Rec::new(200, &roster_body());
        let port = HttpPeoplePort::new("http://127.0.0.1:4100", "acme", mixed(), rec.clone())
            .with_context(ctx())
            .with_context_user(replacement);
        run(port.get_roster("dept-1", "2026-11-23")).expect("roster");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            user_values(&calls[0].2).is_empty(),
            "invalid context user must not send stale actor"
        );
    }
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpPeoplePort::new("http://127.0.0.1:4100", "acme", mixed(), rec.clone())
        .with_context(ctx())
        .with_context_user("u".repeat(257));
    run(port.list_people()).expect("people page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        user_values(&calls[0].2).is_empty(),
        "overlong context user must not send stale actor"
    );
    let rec = Rec::new(200, leave_body);
    let port = HttpPeoplePort::new("http://127.0.0.1:4100", "acme", mixed(), rec.clone())
        .with_context(ctx())
        .with_context_user("u-1");
    run(port.get_leave_summary()).expect("leave summary");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_values(&calls[0].2), vec!["u-1"]);
}

#[test]
fn http_explicit_switch_drops_mixed_case_stale_context_record() {
    fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let stale = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            stale("X-Erpx-Context-Company", "stale-co"),
            stale("X-ERPX-CONTEXT-COMPANY", "stale-co-2"),
            stale("X-Erpx-Context-Assignment", "stale-asg"),
            stale("X-Erpx-Context-Revision", "99"),
            stale("X-Erpx-Context-Assignment-Version", "99"),
            stale("X-Erpx-Workspace-Branch", "stale-branch"),
            stale("X-Erpx-Workspace-Department", "stale-dept"),
            stale("X-Erpx-Context-User", "stale-user"),
            stale("X-Erpx-Context-Role", "stale-role"),
            stale("X-Erpx-Context-Roles", "stale-roles"),
            stale("X-Erpx-Context-Module", "stale-module"),
            stale("X-Erpx-Context-Destination", "stale-dest"),
            stale("X-Erpx-Context-Proof", "stale-proof"),
            stale("X-Erpx-Requested-Company", "stale-req"),
        ],
        rec.clone(),
    )
    .with_context(
        Context::new(
            "co-fresh",
            "asg-fresh",
            12,
            6,
            Some("branch-fresh".to_owned()),
            Some("dept-fresh".to_owned()),
        )
        .expect("fresh context"),
    )
    .with_context_user("u-fresh");
    run(port.list_people()).expect("people page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people-payroll/people-list"
    );
    for (name, value) in [
        ("x-erpx-context-company", "co-fresh"),
        ("x-erpx-context-assignment", "asg-fresh"),
        ("x-erpx-context-revision", "12"),
        ("x-erpx-context-assignment-version", "6"),
        ("x-erpx-workspace-branch", "branch-fresh"),
        ("x-erpx-workspace-department", "dept-fresh"),
        ("x-erpx-context-user", "u-fresh"),
    ] {
        assert_eq!(values(&calls[0].2, name), vec![value], "{name}");
    }
    for name in [
        "x-erpx-context-role",
        "x-erpx-context-roles",
        "x-erpx-context-module",
        "x-erpx-context-destination",
        "x-erpx-context-proof",
        "x-erpx-requested-company",
    ] {
        assert!(values(&calls[0].2, name).is_empty(), "{name}");
    }
    for value in [
        "stale-co",
        "stale-co-2",
        "stale-asg",
        "99",
        "stale-branch",
        "stale-dept",
        "stale-user",
        "stale-role",
        "stale-roles",
        "stale-module",
        "stale-dest",
        "stale-proof",
        "stale-req",
    ] {
        assert!(
            calls[0].2.iter().all(|(_, seen)| seen != value),
            "stale value {value} must not survive switching"
        );
    }
}

#[test]
fn http_get_leave_summary_errors() {
    for body in [
        r#"{"data":{"balances":[]}}"#,
        r#"{"data":{"setupRequired":false,"balances":[{"type":{"id":"t","code":"A","name":"A"},"available":1.0,"reserved":0.0,"used":0.0,"accrued":1.0}],"upcoming":[],"pending":[],"history":[],"holidays":[]}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_leave_summary()).expect_err("malformed summary");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_leave_summary()).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_leave_summary()).expect_err("denied"),
        PeopleError::Unauthorized
    );
}

const LEAVE_DETAIL: &str = r#"{"id":"leave-1","number":"LV-1","start_date":"2026-12-20","end_date":"2026-12-22","calculated_units":3.0,"days":3,"state":"approved","cancellation_state":null,"decision_note":"ok","leave_type_id":"type-1","handover_note":"Cover my desk","version":2,"approval":{"canView":true,"canDecide":false,"canOverride":false,"blockedReason":null},"permittedActions":["cancel"]}"#;

#[test]
fn http_get_leave_parse_detail() {
    let body = format!(r#"{{"data":{LEAVE_DETAIL},"context":{{}}}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let detail = run(port.get_leave("leave-1")).expect("detail");
    assert_eq!(detail.id, "leave-1");
    assert_eq!(detail.number, "LV-1");
    assert_eq!(detail.start_date, "2026-12-20");
    assert_eq!(detail.end_date.as_deref(), Some("2026-12-22"));
    assert_eq!(detail.units, Some(3.0));
    assert_eq!(detail.days, 3);
    assert_eq!(detail.state, "approved");
    assert_eq!(detail.cancellation_state, None);
    assert_eq!(detail.decision_note.as_deref(), Some("ok"));
    assert_eq!(detail.leave_type_id.as_deref(), Some("type-1"));
    assert_eq!(detail.handover_note, "Cover my desk");
    assert_eq!(detail.version, 2);
    assert_eq!(detail.permitted_actions, vec!["cancel"]);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1"
    );
}

#[test]
fn http_get_leave_errors() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-9")).expect_err("missing leave"),
        PeopleError::NotFound
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("denied"),
        PeopleError::Forbidden("No access".to_owned())
    );
    for body in [
        LEAVE_DETAIL.replace(r#""version":2"#, r#""version":0"#),
        LEAVE_DETAIL.replace(
            r#""permittedActions":["cancel"]"#,
            r#""permittedActions":["explode"]"#,
        ),
        LEAVE_DETAIL.replace(r#""days":3,"#, ""),
        LEAVE_DETAIL.replace(r#""id":"leave-1""#, r#""id":"leave-2""#),
    ] {
        let wrapped = format!(r#"{{"data":{body}}}"#);
        let port = http(Rec::new(200, &wrapped));
        let err = run(port.get_leave("leave-1")).expect_err("malformed detail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_leave("")).expect_err("empty id");
    assert_eq!(err, PeopleError::Invalid("leave id is required".to_owned()));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_leave_summary_rejects_malformed_items() {
    let wrap = |item: &str, balances: &str| {
        format!(
            r#"{{"data":{{"setupRequired":false,"setupMessage":null,"policy":null,"balances":[{balances}],"upcoming":[{item}],"pending":[],"history":[],"holidays":[]}}}}"#
        )
    };
    let balance = r#"{"type":{"id":"type-1","code":"ANNUAL","name":"Annual leave","tracked":true},"available":10.0,"reserved":2.0,"used":3.0,"accrued":15.0}"#;
    for item in [
        LEAVE_ITEM.replace(r#""end_date":"2026-12-22""#, r#""end_date":"2026-12-19""#),
        LEAVE_ITEM.replace(r#""end_date":"2026-12-22""#, r#""end_date":"2026-13-40""#),
        LEAVE_ITEM.replace(r#""version":2,"#, ""),
        LEAVE_ITEM.replace(r#""version":2"#, r#""version":0"#),
        LEAVE_ITEM.replace(r#""days":3"#, r#""days":-1"#),
        LEAVE_ITEM.replace(r#""days":3"#, r#""days":367"#),
        LEAVE_ITEM.replace(r#""calculated_units":3.0"#, r#""calculated_units":0.0"#),
        LEAVE_ITEM.replace(r#""calculated_units":3.0"#, r#""calculated_units":-2.0"#),
        LEAVE_ITEM.replace(r#""calculated_units":3.0"#, r#""calculated_units":400.0"#),
    ] {
        let port = http(Rec::new(200, &wrap(&item, balance)));
        let err = run(port.get_leave_summary()).expect_err("malformed item");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "item {item} gave {err:?}"
        );
    }
    let dup_item = format!("{LEAVE_ITEM},{LEAVE_ITEM}");
    let body = format!(
        r#"{{"data":{{"setupRequired":false,"setupMessage":null,"policy":null,"balances":[],"upcoming":[{dup_item}],"pending":[],"history":[],"holidays":[]}}}}"#
    );
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        run(port.get_leave_summary()).expect_err("dup item"),
        PeopleError::Unavailable(_)
    ));
    let dup_balance = format!("{balance},{balance}");
    let port = http(Rec::new(200, &wrap(LEAVE_ITEM, &dup_balance)));
    assert!(matches!(
        run(port.get_leave_summary()).expect_err("dup balance"),
        PeopleError::Unavailable(_)
    ));
}

#[test]
fn http_get_leave_rejects_malformed_days_units() {
    for body in [
        LEAVE_DETAIL.replace(r#""days":3"#, r#""days":-1"#),
        LEAVE_DETAIL.replace(r#""days":3"#, r#""days":367"#),
        LEAVE_DETAIL.replace(r#""calculated_units":3.0"#, r#""calculated_units":0.0"#),
        LEAVE_DETAIL.replace(r#""calculated_units":3.0"#, r#""calculated_units":400.0"#),
    ] {
        let wrapped = format!(r#"{{"data":{body}}}"#);
        let port = http(Rec::new(200, &wrapped));
        let err = run(port.get_leave("leave-1")).expect_err("malformed detail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

fn preview_request() -> LeavePreviewRequest {
    LeavePreviewRequest {
        leave_type_id: "type-1".to_owned(),
        start_date: "2026-12-20".to_owned(),
        end_date: "2026-12-22".to_owned(),
        start_segment: "full".to_owned(),
        end_segment: "full".to_owned(),
    }
}

const PREVIEW_OK: &str = r#"{"data":{"accounts":[{"year":2026,"units":15.0,"available":10.0,"reserved":2.0,"used":3.0,"accrued":15.0}],"leaveType":{"id":"type-1","code":"ANNUAL","name":"Annual leave","tracked":true},"policy":{"id":"polver-1","name":"Annual Policy","version":4,"timezone":"Asia/Bangkok"},"days":[{"date":"2026-12-20","segment":"full","units":1.0,"source":"workday"},{"date":"2026-12-21","segment":"full","units":1.0,"source":"workday"},{"date":"2026-12-22","segment":"full","units":1.0,"source":"workday"}],"units":3.0,"balanceBefore":10.0,"balanceAfter":7.0,"evidence":{"required":true,"minimumUnits":null,"purposeKey":null,"minimumCount":1,"dueStage":"before_final_approval","graceDays":0,"privacy":"requester_approvers_hr","note":""},"evidenceRequired":true,"evidenceNote":"","overlaps":[],"approverRoute":[{"stage":"Manager review","userId":"u-9","name":"Boss"}],"blockers":[],"canSubmit":true}}"#;

#[test]
fn http_preview_leave_request_shape_and_parse() {
    let rec = Rec::new(200, PREVIEW_OK);
    let port = http(rec.clone());
    let preview = run(port.preview_leave(&preview_request())).expect("preview");
    assert_eq!(preview.units, 3.0);
    assert_eq!(preview.days.len(), 3);
    assert_eq!(preview.accounts.len(), 1);
    assert_eq!(preview.balance_before, Some(10.0));
    assert_eq!(preview.balance_after, Some(7.0));
    assert!(preview.can_submit);
    assert!(preview.blockers.is_empty());
    assert!(preview.evidence_required);
    assert_eq!(preview.evidence_due_stage, "before_final_approval");
    assert_eq!(preview.policy_id, "polver-1");
    assert_eq!(preview.policy_version, 4);
    assert_eq!(preview.leave_type_id, "type-1");
    assert!(preview.tracked);
    assert_eq!(preview.approvers.len(), 1);
    assert_eq!(preview.approvers[0].stage, "Manager review");
    assert_eq!(preview.approvers[0].name, "Boss");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/preview"
    );
    assert_eq!(
        header_on(&calls[0], "content-type"),
        Some("application/json")
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), None);
    let body = posted_body(&calls[0]);
    assert_eq!(body["leaveTypeId"], "type-1");
    assert_eq!(body["startDate"], "2026-12-20");
    assert_eq!(body["endDate"], "2026-12-22");
    assert_eq!(body["startSegment"], "full");
    assert_eq!(body["endSegment"], "full");
}

#[test]
fn http_preview_leave_errors() {
    let short_days = PREVIEW_OK.replace(
        r#"{"date":"2026-12-22","segment":"full","units":1.0,"source":"workday"}"#,
        r#"{"date":"2026-12-22","segment":"full","units":0.5,"source":"workday"}"#,
    );
    let wrong_type = PREVIEW_OK.replace(
        r#""leaveType":{"id":"type-1""#,
        r#""leaveType":{"id":"type-9""#,
    );
    for body in [short_days, wrong_type] {
        let port = http(Rec::new(200, &body));
        let err = run(port.preview_leave(&preview_request())).expect_err("malformed preview");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut bad = preview_request();
    bad.end_date = "2026-12-19".to_owned();
    let err = run(port.preview_leave(&bad)).expect_err("reversed range");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.preview_leave(&preview_request())).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEAVE_DATE_RANGE","message":"End date must be on or after the start date."}}"#,
    ));
    assert_eq!(
        run(port.preview_leave(&preview_request())).expect_err("server invalid"),
        PeopleError::Invalid("End date must be on or after the start date.".to_owned())
    );
}

fn create_request(submit: bool) -> LeaveCreate {
    LeaveCreate {
        leave_type_id: "type-1".to_owned(),
        start_date: "2026-12-20".to_owned(),
        end_date: "2026-12-22".to_owned(),
        start_segment: "full".to_owned(),
        end_segment: "full".to_owned(),
        handover_note: "handoff done".to_owned(),
        days: 3,
        calculated_units: 3.0,
        policy_version_id: "polver-1".to_owned(),
        evidence: serde_json::json!({"required": false}),
        submit,
    }
}

#[test]
fn http_create_leave_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-cmd-key-1","state":"pending_approval","version":1}}"#,
    );
    let port = http(rec.clone());
    let created = run(port.create_leave(&create_request(true), "cmd-key-1")).expect("created");
    assert_eq!(created.id, "leave-cmd-key-1");
    assert_eq!(created.state, "pending_approval");
    assert_eq!(created.version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["leaveTypeId"], "type-1");
    assert_eq!(body["days"], 3);
    assert_eq!(body["calculatedUnits"], 3.0);
    assert_eq!(body["policyVersionId"], "polver-1");
    assert_eq!(body["evidencePolicy"]["required"], false);
    assert_eq!(body["submit"], true);
    assert_eq!(body["saveOnly"], false);
    assert_eq!(body["handoverNote"], "handoff done");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-cmd-key-2","state":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let created = run(port.create_leave(&create_request(false), "cmd-key-2")).expect("draft");
    assert_eq!(created.id, "leave-cmd-key-2");
    assert_eq!(created.state, "draft");
    let calls = rec.calls();
    let body = posted_body(&calls[0]);
    assert_eq!(body["submit"], false);
    assert_eq!(body["saveOnly"], true);
}

#[test]
fn http_create_leave_errors() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-9","state":"pending_approval","version":0}}"#,
    ));
    let err = run(port.create_leave(&create_request(true), "cmd-key-1")).expect_err("bad version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-9","state":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_leave(&create_request(true), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.create_leave(&create_request(true), "cmd-key-1")).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_cancel_leave_request_shape_and_parse() {
    let req = LeaveCancel {
        id: "leave-1".to_owned(),
        reason: "plans changed".to_owned(),
        expected_version: 2,
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"approved","version":3,"cancellationState":"pending_review"}}"#,
    );
    let port = http(rec.clone());
    let cancelled = run(port.cancel_leave(&req, "cmd-key-9")).expect("cancelled");
    assert_eq!(cancelled.id, "leave-1");
    assert_eq!(cancelled.state, "approved");
    assert_eq!(cancelled.cancellation_state.as_deref(), Some("pending_review"));
    assert_eq!(cancelled.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1/transition"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "cancel");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["note"], "plans changed");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"cancelled","version":3}}"#,
    );
    let port = http(rec);
    let cancelled = run(port.cancel_leave(&req, "cmd-key-9")).expect("cancelled without state");
    assert_eq!(cancelled.cancellation_state, None);
}

#[test]
fn http_cancel_leave_errors() {
    let req = LeaveCancel {
        id: "leave-1".to_owned(),
        reason: "plans changed".to_owned(),
        expected_version: 2,
    };
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"cancelled","version":2,"cancellationState":"approved"}}"#,
    ));
    let err = run(port.cancel_leave(&req, "cmd-key-9")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let stale = LeaveCancel {
        expected_version: 0,
        ..req.clone()
    };
    let err = run(port.cancel_leave(&stale, "cmd-key-9")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.cancel_leave(&req, "cmd-key-9")).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.cancel_leave(&req, "cmd-key-9")).expect_err("missing leave"),
        PeopleError::NotFound
    );
}

#[test]
fn http_decide_leave_shapes_and_parse() {
    let base = "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1";
    let approve = LeaveCommand {
        id: "leave-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 2,
        note: "Go ahead".to_owned(),
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"approved","version":3}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.decide_leave(&approve, "cmd-key-9")).expect("approved");
    assert_eq!(done.id, "leave-1");
    assert_eq!(done.state, "approved");
    assert_eq!(done.cancellation_state, None);
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls[0].1, format!("{base}/approve"));
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["note"], "Go ahead");
    assert_eq!(body["override"], false);
    assert!(body.get("action").is_none());
    let override_reject = LeaveCommand {
        action: "override_reject".to_owned(),
        ..approve.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"rejected","version":3}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.decide_leave(&override_reject, "cmd-key-10")).expect("rejected");
    assert_eq!(done.state, "rejected");
    let calls = rec.calls();
    assert_eq!(calls[0].1, format!("{base}/transition"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "reject");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["override"], true);
    let approve_cancellation = LeaveCommand {
        action: "approve_cancellation".to_owned(),
        ..approve.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"cancelled","version":3,"cancellationState":"approved"}}"#,
    );
    let port = http(rec.clone());
    let done =
        run(port.decide_leave(&approve_cancellation, "cmd-key-11")).expect("cancellation approved");
    assert_eq!(done.cancellation_state.as_deref(), Some("approved"));
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls[0].1, format!("{base}/cancellation-review"));
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-11"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["decision"], "approve");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["note"], "Go ahead");
    let reject_cancellation = LeaveCommand {
        action: "reject_cancellation".to_owned(),
        ..approve.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"approved","version":3,"cancellationState":"rejected"}}"#,
    );
    let port = http(rec.clone());
    let done =
        run(port.decide_leave(&reject_cancellation, "cmd-key-12")).expect("cancellation rejected");
    assert_eq!(done.cancellation_state.as_deref(), Some("rejected"));
    assert_eq!(posted_body(&rec.calls()[0])["decision"], "reject");
}

#[test]
fn http_decide_leave_errors() {
    let req = LeaveCommand {
        id: "leave-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 2,
        note: String::new(),
    };
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"approved","version":2}}"#,
    ));
    let err = run(port.decide_leave(&req, "cmd-key-9")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-2","state":"approved","version":3}}"#,
    ));
    let err = run(port.decide_leave(&req, "cmd-key-9")).expect_err("wrong id");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::new(200, r#"{"data":{"id":"leave-1","version":3}}"#));
    let err = run(port.decide_leave(&req, "cmd-key-9")).expect_err("missing state");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let not_decide = LeaveCommand {
        action: "cancel".to_owned(),
        ..req.clone()
    };
    let err = run(port.decide_leave(&not_decide, "cmd-key-9")).expect_err("not a decision");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let stale = LeaveCommand {
        expected_version: 0,
        ..req.clone()
    };
    let err = run(port.decide_leave(&stale, "cmd-key-9")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.decide_leave(&req, "cmd-key-9")).expect_err("denied decision"),
        PeopleError::Forbidden("No access".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.decide_leave(&req, "cmd-key-9")).expect_err("transport decision"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn leave_decide_plan_gates() {
    let mut detail = erpx_people_product_ui::port::LeaveDetail {
        id: "leave-1".to_owned(),
        number: "LV-1".to_owned(),
        start_date: "2026-02-02".to_owned(),
        end_date: Some("2026-02-03".to_owned()),
        units: Some(2.0),
        days: 2,
        state: "pending_approval".to_owned(),
        cancellation_state: None,
        decision_note: None,
        leave_type_id: Some("type-1".to_owned()),
        handover_note: String::new(),
        version: 2,
        permitted_actions: vec![
            "approve".to_owned(),
            "override_reject".to_owned(),
            "cancel".to_owned(),
        ],
    };
    assert!(can_leave_decide(&detail, "approve"));
    assert!(!can_leave_decide(&detail, "reject"));
    assert!(!can_leave_decide(&detail, "cancel"));
    assert!(!can_leave_decide(&detail, "save"));
    assert_eq!(
        leave_decide_actions(&detail),
        vec!["approve", "override_reject"]
    );
    let draft =
        plan_leave_decide(&None, &detail, "leave-1", "approve", " Go ").expect("approve plan");
    assert_eq!(draft.req.id, "leave-1");
    assert_eq!(draft.req.action, "approve");
    assert_eq!(draft.req.note, "Go");
    assert_eq!(draft.req.expected_version, 2);
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    assert_eq!(
        plan_leave_decide(&Some(draft.clone()), &detail, "leave-1", "approve", "Go"),
        Some(draft)
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "reject", ""),
        None
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "cancel", ""),
        None
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-2", "approve", ""),
        None
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "approve", &"x".repeat(2049)),
        None
    );
    detail.version = 0;
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "approve", ""),
        None
    );
}

#[test]
fn http_record_reads_are_by_id_only() {
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","job_title":"Engineer","branch_id":"branch-1","status":"active"},"leave":[],"time":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_person("person-1")).expect("person");
    assert_eq!(got.expect("some person").name, "Ada Lovelace");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/person-1"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"run":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","revision":1,"version":3,"totals_json":"{\"net\":5000}"},"items":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_run("run-1")).expect("run");
    assert_eq!(got.expect("some run").net_minor, Some(5_000));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1"
    );
    let body = format!(r#"{{"data":{LEAVE_DETAIL},"context":{{}}}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let detail = run(port.get_leave("leave-1")).expect("leave");
    assert_eq!(detail.id, "leave-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1"
    );
}

#[test]
fn http_record_reads_preserve_error_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PERSON_NOT_FOUND","message":"Person not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_person("person-9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PAYROLL_RUN_NOT_FOUND","message":"Payroll run not found."}}"#,
    ));
    assert_eq!(run(port.get_run("run-9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-9")).expect_err("missing leave"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERSON_DETAILS_FORBIDDEN","message":"Open the Holding directory."}}"#,
    ));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("denied person"),
        PeopleError::Forbidden("Open the Holding directory.".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("denied run"),
        PeopleError::Forbidden("No access".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("denied leave"),
        PeopleError::Forbidden("No access".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("transport person"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("transport run"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("transport leave"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

fn http_ot(transport: Rec) -> HttpPeoplePort<Rec> {
    HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            (
                "x-erpx-context-permissions".to_owned(),
                "people.read".to_owned(),
            ),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        transport,
    )
    .with_context(ctx())
    .with_context_user("u-1")
}

fn overtime_details() -> OvertimeDetails {
    OvertimeDetails {
        mode: "advance".to_owned(),
        start_local: "2026-11-28T08:00".to_owned(),
        end_local: "2026-11-28T10:00".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        break_minutes: 30,
        reason: "Release work".to_owned(),
        late_explanation: String::new(),
        roster_shift_id: None,
    }
}

const OT_ROW: &str = r#"{"id":"ot-1","company_id":"co1","engagement_id":"e-1","person_id":"p-1","branch_id":null,"department_id":null,"created_by":"u-1","mode":"advance","state":"draft","timezone":"Asia/Bangkok","start_local":"2026-11-28T08:00","end_local":"2026-11-28T10:00","starts_at":1796457600000,"ends_at":1796464800000,"break_minutes":30,"minutes":90,"reason":"Release work","late_explanation":"","roster_shift_id":null,"planned_snapshot":null,"actuals_snapshot":null,"decision_note":"","version":1,"created_at":1796400000000,"updated_at":1796400000000,"approval":{"canDecide":false,"canOverride":false,"currentApprover":null,"blockedReason":null},"permittedActions":["save","submit","withdraw"],"handoff":null,"details":{"mode":"advance","startLocal":"2026-11-28T08:00","endLocal":"2026-11-28T10:00","timezone":"Asia/Bangkok","breakMinutes":30,"reason":"Release work","lateExplanation":"","rosterShiftId":null}}"#;

#[test]
fn http_list_overtime_parse_and_shape() {
    let body = format!(r#"{{"data":[{OT_ROW}]}}"#);
    let rec = Rec::new(200, &body);
    let port = http_ot(rec.clone());
    let page = run(port.list_overtime()).expect("overtime page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "ot-1");
    assert_eq!(item.state, "draft");
    assert_eq!(item.minutes, 90);
    assert_eq!(item.version, 1);
    assert_eq!(item.details, overtime_details());
    assert_eq!(item.permitted_actions, ["save", "submit", "withdraw"]);
    assert!(!item.can_decide);
    assert!(!item.can_override);
    assert_eq!(overtime_rows(&page).len(), 1);
    assert_eq!(overtime_row(item).title, "Release work");
    assert_eq!(overtime_row(item).amount, "90 min");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-user"), Some("u-1"));
    assert_eq!(
        header_on(&calls[0], "x-erpx-context-permissions"),
        Some("people.read")
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_overtime_parse_decide_detail() {
    let decide_row = OT_ROW
        .replace(r#""state":"draft""#, r#""state":"pending_authorization""#)
        .replace(
            r#""canDecide":false,"canOverride":false"#,
            r#""canDecide":true,"canOverride":true"#,
        )
        .replace(
            r#""permittedActions":["save","submit","withdraw"]"#,
            r#""permittedActions":["authorize","reject"]"#,
        );
    let rec = Rec::new(200, &format!(r#"{{"data":{decide_row}}}"#));
    let port = http_ot(rec.clone());
    let item = run(port.get_overtime("ot-1")).expect("overtime detail");
    assert!(item.can_decide);
    assert!(item.can_override);
    assert!(can_overtime(&item, "authorize"));
    assert!(can_decide_overtime(&item, "authorize"));
    assert!(!can_overtime(&item, "submit"));
    assert!(!can_decide_overtime(&item, "submit"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests/ot-1"
    );
}

#[test]
fn http_overtime_errors() {
    let malformed: Vec<String> = vec![
        OT_ROW.replace(
            r#""permittedActions":["save","submit","withdraw"]"#,
            r#""permittedActions":["fly"]"#,
        ),
        OT_ROW.replace(r#""minutes":90"#, r#""minutes":91"#),
        OT_ROW.replace(
            r#""details":{"mode":"advance""#,
            r#""details":{"mode":"retrospective""#,
        ),
        OT_ROW.replace(r#""id":"ot-1""#, r#""id":"ot-9""#),
    ];
    for row in malformed {
        let port = http_ot(Rec::new(200, &format!(r#"{{"data":{row}}}"#)));
        let err = run(port.get_overtime("ot-1")).expect_err("malformed overtime");
        assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    }
    let port = http_ot(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Overtime request not found."}}"#,
    ));
    assert_eq!(
        run(port.get_overtime("ot-1")).expect_err("missing overtime"),
        PeopleError::NotFound
    );
    let port = http_ot(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_overtime()).expect_err("denied overtime"),
        PeopleError::Forbidden("No access".to_owned())
    );
    let port = http_ot(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_overtime()).expect_err("transport overtime"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    assert_eq!(
        run(port.get_overtime("")).expect_err("empty id"),
        PeopleError::Invalid("overtime id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

fn overtime_preview_request() -> OvertimePreviewRequest {
    OvertimePreviewRequest {
        details: overtime_details(),
        actual: false,
        id: None,
    }
}

const OT_PREVIEW_OK: &str = r#"{"data":{"mode":"advance","startLocal":"2026-11-28T08:00","endLocal":"2026-11-28T10:00","timezone":"Asia/Bangkok","breakMinutes":30,"reason":"Release work","lateExplanation":"","rosterShiftId":null,"startsAt":1796457600000,"endsAt":1796464800000,"minutes":90,"hours":1.5,"blockers":[],"canSubmit":true,"reviewers":[{"stage":"Reporting manager","userId":"u-9","name":"Head User"}]}}"#;

#[test]
fn http_preview_overtime_shape_and_parse() {
    let rec = Rec::new(200, OT_PREVIEW_OK);
    let port = http_ot(rec.clone());
    let preview = run(port.preview_overtime(&overtime_preview_request())).expect("preview");
    assert_eq!(preview.minutes, 90);
    assert!((preview.hours - 1.5).abs() < 0.001);
    assert!(preview.can_submit);
    assert!(preview.blockers.is_empty());
    assert_eq!(preview.reviewers.len(), 1);
    assert_eq!(preview.reviewers[0].name, "Head User");
    assert_eq!(preview.details, overtime_details());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests/preview"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), None);
    let body = posted_body(&calls[0]);
    assert_eq!(body["mode"], "advance");
    assert_eq!(body["startLocal"], "2026-11-28T08:00");
    assert_eq!(body["breakMinutes"], 30);
    assert_eq!(body["actual"], false);
    assert!(body["id"].is_null());
}

#[test]
fn http_preview_overtime_errors() {
    let echoes: Vec<String> = vec![
        OT_PREVIEW_OK.replace(r#""reason":"Release work""#, r#""reason":"Other work""#),
        OT_PREVIEW_OK.replace(r#""hours":1.5"#, r#""hours":2.5"#),
        OT_PREVIEW_OK.replace(r#""minutes":90"#, r#""minutes":60"#),
    ];
    for body in echoes {
        let port = http_ot(Rec::new(200, &body));
        let err =
            run(port.preview_overtime(&overtime_preview_request())).expect_err("malformed preview");
        assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    }
    let rec = Rec::new(200, OT_PREVIEW_OK);
    let port = http_ot(rec.clone());
    let mut bad = overtime_preview_request();
    bad.details.start_local = "2026-11-28 08:00".to_owned();
    let err = run(port.preview_overtime(&bad)).expect_err("bad local time");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http_ot(Rec::down("connection refused"));
    assert_eq!(
        run(port.preview_overtime(&overtime_preview_request())).expect_err("transport preview"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_create_overtime_shape_and_parse() {
    let rec = Rec::new(200, r#"{"data":{"id":"ot-9","version":1,"state":"draft"}}"#);
    let port = http_ot(rec.clone());
    let created = run(port.create_overtime(&overtime_details(), "cmd-key-1")).expect("created");
    assert_eq!(created.id, "ot-9");
    assert_eq!(created.state, "draft");
    assert_eq!(created.version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["timezone"], "Asia/Bangkok");
    assert_eq!(body["reason"], "Release work");
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    let err = run(port.create_overtime(&overtime_details(), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http_ot(Rec::new(
        200,
        r#"{"data":{"id":"","version":1,"state":"draft"}}"#,
    ));
    let err =
        run(port.create_overtime(&overtime_details(), "cmd-key-1")).expect_err("malformed create");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn http_command_overtime_shape_and_parse() {
    let req = OvertimeCommand {
        id: "ot-1".to_owned(),
        action: "submit".to_owned(),
        expected_version: 1,
        note: "Ready".to_owned(),
        override_decision: false,
        details: None,
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ot-1","state":"pending_authorization","version":2}}"#,
    );
    let port = http_ot(rec.clone());
    let done = run(port.command_overtime(&req, "cmd-key-9")).expect("submitted");
    assert_eq!(done.state, "pending_authorization");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests/ot-1"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "submit");
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(body["note"], "Ready");
    assert_eq!(body["override"], false);
    assert!(body.get("details").is_none());
    let decide = OvertimeCommand {
        action: "authorize".to_owned(),
        override_decision: true,
        ..req.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ot-1","state":"authorized","version":2}}"#,
    );
    let port = http_ot(rec.clone());
    let done = run(port.command_overtime(&decide, "cmd-key-10")).expect("authorized");
    assert_eq!(done.state, "authorized");
    assert_eq!(posted_body(&rec.calls()[0])["override"], true);
}

#[test]
fn http_command_overtime_errors() {
    let req = OvertimeCommand {
        id: "ot-1".to_owned(),
        action: "submit".to_owned(),
        expected_version: 1,
        note: String::new(),
        override_decision: false,
        details: None,
    };
    let port = http_ot(Rec::new(
        200,
        r#"{"data":{"id":"ot-1","state":"pending_authorization","version":5}}"#,
    ));
    let err = run(port.command_overtime(&req, "cmd-key-9")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    let bad_action = OvertimeCommand {
        action: "fly".to_owned(),
        ..req.clone()
    };
    let err = run(port.command_overtime(&bad_action, "cmd-key-9")).expect_err("bad action");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http_ot(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.command_overtime(&req, "cmd-key-9")).expect_err("denied command"),
        PeopleError::Forbidden("No access".to_owned())
    );
    let port = http_ot(Rec::down("connection refused"));
    assert_eq!(
        run(port.command_overtime(&req, "cmd-key-9")).expect_err("transport command"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn overtime_form_and_plan_gates() {
    assert!(valid_local_time("2024-02-29T23:59"));
    assert!(!valid_local_time("2026-02-29T08:00"));
    assert!(!valid_local_time("2026-11-28T24:00"));
    assert!(!valid_local_time("2026-11-28"));
    let mut form = OvertimeForm {
        mode: "advance".to_owned(),
        start_local: "2026-11-28T08:00".to_owned(),
        end_local: "2026-11-28T10:00".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        break_minutes: "30".to_owned(),
        reason: "Release work".to_owned(),
        late_explanation: String::new(),
    };
    assert!(form.error().is_none());
    assert!(form.ok());
    assert_eq!(form.details(), Some(overtime_details()));
    form.reason = "ab".to_owned();
    assert!(form.error().is_some());
    form.reason = "Release work".to_owned();
    form.break_minutes = "1440".to_owned();
    assert!(form.error().is_some());
    form.break_minutes = "x".to_owned();
    assert!(form.error().is_some());
    assert_eq!(form.details(), None);
    form.break_minutes = "30".to_owned();
    form.end_local = "2026-11-28T08:00".to_owned();
    assert!(form.error().is_some());
    form.end_local = "2026-11-28T10:00".to_owned();

    let details = overtime_details();
    let mut preview = erpx_people_product_ui::port::OvertimePreview {
        details: details.clone(),
        starts_at: 1796457600000,
        ends_at: 1796464800000,
        minutes: 90,
        hours: 1.5,
        blockers: Vec::new(),
        can_submit: true,
        reviewers: Vec::new(),
    };
    let draft = plan_overtime_create(&None, &details, &preview).expect("create draft");
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    let held = Some(draft.clone());
    assert_eq!(plan_overtime_create(&held, &details, &preview), held);
    preview.can_submit = false;
    assert_eq!(plan_overtime_create(&None, &details, &preview), None);
    preview.can_submit = true;
    let mut shifted = details.clone();
    shifted.reason = "Other work".to_owned();
    assert_eq!(plan_overtime_create(&None, &shifted, &preview), None);

    let mut item = erpx_people_product_ui::port::OvertimeItem {
        id: "ot-1".to_owned(),
        state: "draft".to_owned(),
        minutes: 90,
        version: 2,
        details: details.clone(),
        decision_note: String::new(),
        permitted_actions: vec![
            "save".to_owned(),
            "submit".to_owned(),
            "withdraw".to_owned(),
        ],
        can_decide: false,
        can_override: false,
    };
    let submit = plan_overtime_command(&None, &item, "submit", " Go ", false).expect("submit plan");
    assert_eq!(submit.req.note, "Go");
    assert_eq!(submit.req.expected_version, 2);
    assert!(erpx_people_product_ui::port::key_ok(&submit.key));
    assert_eq!(
        plan_overtime_command(&Some(submit.clone()), &item, "submit", "Go", false),
        Some(submit)
    );
    assert_eq!(
        plan_overtime_command(&None, &item, "approve", "", false),
        None
    );
    item.permitted_actions = vec!["authorize".to_owned()];
    assert_eq!(
        plan_overtime_command(&None, &item, "authorize", "", false),
        None
    );
    item.can_decide = true;
    assert!(plan_overtime_command(&None, &item, "authorize", "", false).is_some());
    assert_eq!(
        plan_overtime_command(&None, &item, "authorize", "", true),
        None
    );
    item.can_override = true;
    assert!(plan_overtime_command(&None, &item, "authorize", "", true).is_some());
}

#[test]
fn overtime_filter_and_rows() {
    let port = http_ot(Rec::new(200, &format!(r#"{{"data":[{OT_ROW}]}}"#)));
    let page = run(port.list_overtime()).expect("page");
    assert_eq!(filter_overtime(&page, "release", "").len(), 1);
    assert_eq!(filter_overtime(&page, "", "draft").len(), 1);
    assert_eq!(filter_overtime(&page, "", "approved").len(), 0);
    assert_eq!(filter_overtime(&page, "missing", "").len(), 0);
    let rows = overtime_rows(&page);
    assert_eq!(
        rows[0].sub,
        "draft · 2026-11-28T08:00 – 2026-11-28T10:00 · advance"
    );
}

const PAYSLIP_ROW: &str = r#"{"id":"payslip-1","runId":"run-1","runRevision":2,"payDate":"2026-01-31","currency":"THB","grossMinor":100000,"deductionsMinor":10000,"netMinor":90000,"sourceDigest":"digest-1","checksum":"cafe1234","issuedAt":1769900000000,"employeeName":"Ada Lovelace"}"#;

const PAYSLIP_DETAIL: &str = r#"{"data":{"id":"payslip-1","checksum":"cafe1234","snapshot":{"schema":"payroll.payslip.v1","company":{"id":"co1","name":"Acme Co"},"employee":{"personId":"person-1","engagementId":"eng-1","name":"Ada Lovelace","jobTitle":"Engineer"},"run":{"id":"run-1","revision":2,"version":3,"mode":"standard","periodStart":"2026-01-01","periodEnd":"2026-01-31","payDate":"2026-01-31","currency":"THB","inputDigest":"in-1","journalId":"journal-1","issuedAt":1769900000000},"grossMinor":100000,"deductionsMinor":10000,"employerCostMinor":105000,"netMinor":90000,"input":{},"result":{"explanation":{"components":[{"label":"Base wages","kind":"earning","amountMinor":100000,"includedInTotals":true},{"label":"Tax","kind":"deduction","amountMinor":-5000,"includedInTotals":true},{"label":"Memo only","kind":"memo","amountMinor":1,"includedInTotals":false}]},"statutory":{"adapterId":"thai-payroll-v1","sourceDigest":"rule-digest-1"}},"statutory":true,"sourceDigest":"digest-1"},"payment":{"status":"settled","settled_at":"2026-02-01T09:00:00Z","batch_status":"confirmed"}},"context":{}}"#;

const PAYSLIP_DETAIL_COMPANY: &str = r#"{"data":{"id":"payslip-1","checksum":"cafe1234","snapshot":{"schema":"payroll.payslip.v1","company":{"id":"co1","name":"Acme Co"},"employee":{"personId":"person-1","engagementId":"eng-1","name":"Ada Lovelace","jobTitle":"Engineer"},"run":{"id":"run-1","revision":2,"version":3,"mode":"standard","periodStart":"2026-01-01","periodEnd":"2026-01-31","payDate":"2026-01-31","currency":"THB","inputDigest":"in-1","journalId":"journal-1","issuedAt":1769900000000},"grossMinor":100000,"deductionsMinor":10000,"employerCostMinor":105000,"netMinor":90000,"input":{},"result":{},"statutory":false,"sourceDigest":"digest-1"},"payment":null},"context":{}}"#;

#[test]
fn http_list_payslips_parse_and_shape() {
    let rec = Rec::new(200, &format!(r#"{{"data":[{PAYSLIP_ROW}]}}"#));
    let port = http(rec.clone());
    let page = run(port.list_payslips()).expect("page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "payslip-1");
    assert_eq!(item.run_id, "run-1");
    assert_eq!(item.run_revision, 2);
    assert_eq!(item.pay_date, "2026-01-31");
    assert_eq!(item.currency, "THB");
    assert_eq!(item.net_minor, 90_000);
    assert_eq!(item.checksum, "cafe1234");
    assert_eq!(item.employee_name, "Ada Lovelace");
    let rows = payslip_rows(&page);
    assert_eq!(rows[0].title, "Ada Lovelace");
    assert_eq!(rows[0].sub, "2026-01-31 · Revision 2");
    assert_eq!(rows[0].amount, "900.00 THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_list_run_payslips_parse_and_shape() {
    let rec = Rec::new(200, &format!(r#"{{"data":[{PAYSLIP_ROW}]}}"#));
    let port = http(rec.clone());
    let page = run(port.list_run_payslips("run-1")).expect("page");
    assert_eq!(page.items.len(), 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1/payslips"
    );
    let other = PAYSLIP_ROW.replace(r#""runId":"run-1""#, r#""runId":"run-2""#);
    let port = http(Rec::new(200, &format!(r#"{{"data":[{other}]}}"#)));
    let err = run(port.list_run_payslips("run-1")).expect_err("foreign run row must fail");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn http_get_payslip_parse_statutory_detail() {
    let rec = Rec::new(200, PAYSLIP_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.get_payslip("payslip-1")).expect("detail");
    assert_eq!(detail.id, "payslip-1");
    assert_eq!(detail.checksum, "cafe1234");
    assert_eq!(detail.company_name, "Acme Co");
    assert_eq!(detail.employee_name, "Ada Lovelace");
    assert_eq!(detail.job_title, "Engineer");
    assert_eq!(detail.run_id, "run-1");
    assert_eq!(detail.run_revision, 2);
    assert_eq!(detail.run_version, 3);
    assert_eq!(detail.journal_id, "journal-1");
    assert_eq!(detail.gross_minor, 100_000);
    assert_eq!(detail.deductions_minor, 10_000);
    assert_eq!(detail.net_minor, 90_000);
    assert!(detail.statutory);
    assert_eq!(
        detail.statutory_adapter_id.as_deref(),
        Some("thai-payroll-v1")
    );
    assert_eq!(
        detail.statutory_source_digest.as_deref(),
        Some("rule-digest-1")
    );
    assert_eq!(detail.source_digest, "digest-1");
    assert_eq!(detail.components.len(), 2);
    assert_eq!(
        component_rows(&detail),
        vec![
            (
                "Base wages".to_owned(),
                "earning".to_owned(),
                "1,000.00 THB".to_owned()
            ),
            (
                "Tax".to_owned(),
                "deduction".to_owned(),
                "-50.00 THB".to_owned()
            ),
        ]
    );
    assert_eq!(detail.payment_status.as_deref(), Some("settled"));
    assert_eq!(
        detail.payment_settled_at.as_deref(),
        Some("2026-02-01T09:00:00Z")
    );
    assert_eq!(detail.payment_batch_status.as_deref(), Some("confirmed"));
    assert_eq!(payment_text(&detail), "settled");
    assert_eq!(payslip_period(&detail), "2026-01-01 – 2026-01-31");
    assert!(statutory_text(&detail).contains("thai-payroll-v1"));
    assert!(selected_payslip(&detail, "payslip-1"));
    assert!(can_export(&detail, "payslip-1"));
    assert!(!can_export(&detail, "payslip-2"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-1"
    );
}

#[test]
fn http_get_payslip_parse_company_detail() {
    let port = http(Rec::new(200, PAYSLIP_DETAIL_COMPANY));
    let detail = run(port.get_payslip("payslip-1")).expect("detail");
    assert!(!detail.statutory);
    assert_eq!(detail.statutory_adapter_id, None);
    assert!(detail.components.is_empty());
    assert_eq!(detail.payment_status, None);
    assert_eq!(payment_text(&detail), "Not prepared");
    assert_eq!(
        statutory_text(&detail),
        "Company payroll calculation · standard."
    );
}

#[test]
fn http_get_payslip_export_raw_bytes() {
    let rec = Rec::new(200, "<!doctype html><html>payslip</html>");
    let port = http(rec.clone());
    let body = run(port.get_payslip_export("payslip-1")).expect("export");
    assert_eq!(body, "<!doctype html><html>payslip</html>");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-1/export"
    );
    for body in ["not html", ""] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_payslip_export("payslip-1")).expect_err("bad export");
        assert_eq!(
            err,
            PeopleError::Unavailable("malformed payslip export".to_owned())
        );
    }
}

#[test]
fn http_payslip_errors_map_honestly() {
    let not_found = r#"{"error":{"code":"PAYSLIP_NOT_FOUND","message":"The retained employee payslip was not found."}}"#;
    let port = http(Rec::new(404, not_found));
    assert_eq!(
        run(port.get_payslip("payslip-9")).expect_err("detail missing"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(404, not_found));
    assert_eq!(
        run(port.list_payslips()).expect_err("own list denied"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(404, not_found));
    assert_eq!(
        run(port.get_payslip_export("payslip-9")).expect_err("export missing"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"PAYSLIP_EXPORT_CHECKSUM_INVALID","message":"The retained payslip bytes failed their issued checksum."}}"#,
    ));
    assert_eq!(
        run(port.get_payslip_export("payslip-1")).expect_err("checksum"),
        PeopleError::Unavailable(
            "The retained payslip bytes failed their issued checksum.".to_owned()
        )
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_payslip("payslip-1")).expect_err("signed out"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_payslips()).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_payslip_malformed_is_unavailable() {
    let port = http(Rec::new(200, r#"{"data":{}}"#));
    assert!(matches!(
        run(port.list_payslips()).expect_err("malformed list"),
        PeopleError::Unavailable(_)
    ));
    let bad_net = PAYSLIP_ROW.replace(r#""netMinor":90000"#, r#""netMinor":90001"#);
    let port = http(Rec::new(200, &format!(r#"{{"data":[{bad_net}]}}"#)));
    assert!(matches!(
        run(port.list_payslips()).expect_err("net mismatch"),
        PeopleError::Unavailable(_)
    ));
    let no_checksum = PAYSLIP_ROW.replace(r#""checksum":"cafe1234","#, "");
    let port = http(Rec::new(200, &format!(r#"{{"data":[{no_checksum}]}}"#)));
    assert!(matches!(
        run(port.list_payslips()).expect_err("missing checksum"),
        PeopleError::Unavailable(_)
    ));
    let bad_date = PAYSLIP_ROW.replace("2026-01-31", "2026-13-31");
    let port = http(Rec::new(200, &format!(r#"{{"data":[{bad_date}]}}"#)));
    assert!(matches!(
        run(port.list_payslips()).expect_err("bad pay date"),
        PeopleError::Unavailable(_)
    ));
    let variants = [
        PAYSLIP_DETAIL.replace(
            r#""id":"payslip-1","checksum""#,
            r#""id":"payslip-9","checksum""#,
        ),
        PAYSLIP_DETAIL.replace(
            r#""schema":"payroll.payslip.v1""#,
            r#""schema":"payroll.payslip.v0""#,
        ),
        PAYSLIP_DETAIL.replace(r#""netMinor":90000"#, r#""netMinor":90001"#),
        PAYSLIP_DETAIL.replace(r#""checksum":"cafe1234","#, ""),
        PAYSLIP_DETAIL.replace(r#""periodEnd":"2026-01-31""#, r#""periodEnd":"2025-12-31""#),
        r#"{"data":{"id":"payslip-1","checksum":"cafe1234"}}"#.to_owned(),
    ];
    for body in variants {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_payslip("payslip-1")).expect_err("malformed detail");
        assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    }
}

#[test]
fn http_payslip_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpPeoplePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.list_payslips()).expect_err("empty slug"),
        PeopleError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.get_payslip("")).expect_err("empty id"),
        PeopleError::Invalid("payslip id is required".to_owned())
    );
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.get_payslip("bad id!")).expect_err("bad id"),
        PeopleError::Invalid("payslip id is required".to_owned())
    );
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.list_run_payslips("")).expect_err("empty run"),
        PeopleError::Invalid("payroll run id is required".to_owned())
    );
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.get_payslip_export("x y")).expect_err("bad export id"),
        PeopleError::Invalid("payslip id is required".to_owned())
    );
}

#[test]
fn mock_payslip_list_detail_export_and_gates() {
    let mock = Mock::sample();
    let page = run(mock.list_payslips()).expect("page");
    let rows = payslip_rows(&page);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].title, "Ada Lovelace");
    assert_eq!(rows[0].sub, "2026-01-31 · Revision 2");
    assert_eq!(rows[0].amount, "900.00 THB");
    assert_eq!(employees_of(&page), vec!["Ada Lovelace", "Grace Hopper"]);
    assert_eq!(filter_payslips(&page, "grace", "").len(), 1);
    assert_eq!(filter_payslips(&page, "", "Ada Lovelace").len(), 2);
    assert_eq!(filter_payslips(&page, "run-2", "").len(), 1);
    assert_eq!(filter_payslips(&page, "missing", "").len(), 0);
    let run_page = run(mock.list_run_payslips("run-1")).expect("run page");
    assert_eq!(run_page.items.len(), 2);
    let detail = run(mock.get_payslip("payslip-1")).expect("detail");
    assert!(selected_payslip(&detail, "payslip-1"));
    assert!(can_export(&detail, "payslip-1"));
    assert!(!can_export(&detail, "payslip-2"));
    let mut blank = detail.clone();
    blank.checksum = "  ".to_owned();
    assert!(!can_export(&blank, "payslip-1"));
    assert_eq!(payment_text(&detail), "settled");
    assert!(statutory_text(&detail).contains("thai-payroll-v1"));
    let body = run(mock.get_payslip_export("payslip-1")).expect("export");
    assert!(body.starts_with("<!doctype html>"));
    assert_eq!(
        run(mock.get_payslip("gone")).expect_err("missing detail"),
        PeopleError::NotFound
    );
    assert_eq!(
        run(mock.get_payslip_export("gone")).expect_err("missing export"),
        PeopleError::NotFound
    );
    let mut item = page.items[0].clone();
    item.employee_name.clear();
    assert_eq!(payslip_row(&item).title, "2026-01-31");
}

#[test]
fn http_employee_switch_stale_detail_and_denied_payslip() {
    let grace_row = PAYSLIP_ROW
        .replace(r#""id":"payslip-1""#, r#""id":"payslip-2""#)
        .replace(
            r#""employeeName":"Ada Lovelace""#,
            r#""employeeName":"Grace Hopper""#,
        );
    let list_body = format!(r#"{{"data":[{PAYSLIP_ROW},{grace_row}]}}"#);
    let denied =
        r#"{"error":{"code":"PAYSLIP_FORBIDDEN","message":"No access to this payslip."}}"#;
    let rec = Rec::queued(vec![
        Ok((200, list_body)),
        Ok((200, PAYSLIP_DETAIL.to_owned())),
        Ok((403, denied.to_owned())),
    ]);
    let port = http(rec.clone());
    let page = run(port.list_payslips()).expect("page");
    assert_eq!(employees_of(&page), vec!["Ada Lovelace", "Grace Hopper"]);
    let ada_detail = run(port.get_payslip("payslip-1")).expect("ada detail");
    assert!(selected_payslip(&ada_detail, "payslip-1"));
    assert!(can_export(&ada_detail, "payslip-1"));
    let switched = filter_payslips(&page, "", "Grace Hopper");
    assert_eq!(switched.len(), 1);
    assert_eq!(switched[0].id, "payslip-2");
    assert!(!selected_payslip(&ada_detail, "payslip-2"));
    assert!(!can_export(&ada_detail, "payslip-2"));
    assert_eq!(
        run(port.get_payslip("payslip-2")).expect_err("denied payslip"),
        PeopleError::Forbidden("No access to this payslip.".to_owned())
    );
    assert!(!selected_payslip(&ada_detail, "payslip-2"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-1"
    );
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-2"
    );
}

#[test]
fn http_payslip_record_restores_allowed_payslip_and_rejects_wrong_id_and_tenant() {
    let rec = Rec::new(200, PAYSLIP_DETAIL);
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((scope, run(port.get_payslip("payslip-1"))));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-1"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    match scoped_view(paired.as_ref(), scope) {
        View::Ready(found) => {
            assert!(selected_payslip(found, "payslip-1"));
            assert!(!selected_payslip(found, "payslip-9"));
            assert!(can_export(found, "payslip-1"));
            assert!(!can_export(found, "payslip-9"));
            assert_eq!(found.employee_name, "Ada Lovelace");
            assert_eq!(found.company_name, "Acme Co");
            assert_eq!(found.net_minor, 90_000);
            assert_eq!(payslip_period(found), "2026-01-01 – 2026-01-31");
        }
        _ => panic!("matching scope must restore the payslip"),
    }
    let wrong_id_body = PAYSLIP_DETAIL.replace(
        r#""id":"payslip-1","checksum""#,
        r#""id":"payslip-9","checksum""#,
    );
    let wrong_id_port = http(Rec::new(200, &wrong_id_body));
    assert_eq!(
        run(wrong_id_port.get_payslip("payslip-1"))
            .expect_err("payslip id mismatch must fail closed"),
        PeopleError::Unavailable("malformed payslip detail".to_owned())
    );
    let absent_rec = Rec::new(
        404,
        r#"{"error":{"code":"PAYSLIP_NOT_FOUND","message":"The retained employee payslip was not found."}}"#,
    );
    let absent_port = http(absent_rec.clone());
    assert_eq!(
        run(absent_port.get_payslip("payslip-9")).expect_err("absent payslip"),
        PeopleError::NotFound
    );
    assert_eq!(
        absent_rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-9"
    );
    let foreign: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            Rec::new(200, PAYSLIP_DETAIL),
        )
        .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context")),
    );
    let foreign_scope = port_scope(&foreign);
    assert_ne!(foreign_scope, scope);
    assert!(matches!(
        scoped_view(paired.as_ref(), foreign_scope),
        View::Wait
    ));
    let foreign_rec = Rec::new(
        404,
        r#"{"error":{"code":"PAYSLIP_NOT_FOUND","message":"The retained employee payslip was not found."}}"#,
    );
    let foreign_port = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        foreign_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context"));
    assert_eq!(
        run(foreign_port.get_payslip("payslip-1"))
            .expect_err("foreign tenant payslip must not open"),
        PeopleError::NotFound
    );
    let foreign_calls = foreign_rec.calls();
    assert_eq!(foreign_calls.len(), 1);
    assert_eq!(
        foreign_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/globex/people/payroll/payslips/payslip-1"
    );
    assert_eq!(
        header_on(&foreign_calls[0], "x-erpx-context-company"),
        Some("co2")
    );
}

fn benefits_value() -> serde_json::Value {
    serde_json::json!({
        "actorId": "user-1",
        "canWrite": true,
        "canReview": true,
        "canManageDocuments": false,
        "workContext": "a".repeat(64),
        "plans": [{
            "id": "plan-1", "company_id": "co1", "name": "Health Plus",
            "provider": "Acme Insurance", "coverage_type": "family", "currency": "THB",
            "employee_deduction_minor": 50000, "employer_cost_minor": 80000,
            "effective_from": "2026-01-01", "effective_to": null, "status": "published",
            "version": 2, "created_by": "user-2", "reviewed_by": null,
            "created_at": 1769900000000_i64, "updated_at": 1769900000000_i64,
            "required_eligibility_code": null
        }],
        "windows": [{
            "id": "window-1", "company_id": "co1", "name": "2026 enrollment",
            "opens_on": "2026-01-01", "closes_on": "2026-01-31", "effective_on": "2026-02-01",
            "status": "open", "version": 1, "created_by": "user-2", "reviewed_by": null,
            "created_at": 1769900000000_i64, "updated_at": 1769900000000_i64
        }],
        "dependents": [{
            "id": "dependent-1", "company_id": "co1", "person_id": "person-1",
            "name": "Ada Junior", "relationship": "child", "birth_date": "2020-05-01",
            "status": "pending", "version": 1, "created_by": "user-1", "reviewed_by": null,
            "created_at": 1769900000000_i64, "updated_at": 1769900000000_i64
        }],
        "elections": [{
            "id": "election-1", "company_id": "co1", "person_id": "person-1",
            "engagement_id": "engagement-1", "plan_id": "plan-1", "plan_name": "Health Plus",
            "employee_name": "Ada Lovelace", "plan_version": 2, "window_id": "window-1",
            "window_version": 1, "coverage_type": "family", "currency": "THB",
            "employee_deduction_minor": 50000, "employer_cost_minor": 80000,
            "effective_from": "2026-02-01", "effective_to": null, "status": "elected",
            "version": 3, "created_at": 1769900000000_i64, "updated_at": 1769900000000_i64
        }],
        "purchase": null
    })
}

fn benefits_body() -> String {
    serde_json::json!({"data": benefits_value(), "context": {}}).to_string()
}

fn benefit_detail_body(election_id: &str, event_election_id: &str) -> String {
    serde_json::json!({"data": {
        "election": {
            "id": election_id, "company_id": "co1", "person_id": "person-1",
            "engagement_id": "engagement-1", "plan_id": "plan-1", "plan_name": "Health Plus",
            "employee_name": "Ada Lovelace", "plan_version": 2, "plan_current_version": 2,
            "plan_status": "published", "window_id": "window-1", "window_version": 1,
            "coverage_type": "family", "dependent_ids": ["dependent-1"], "currency": "THB",
            "employee_deduction_minor": 50000, "employer_cost_minor": 80000,
            "effective_from": "2026-02-01", "effective_to": null, "status": "elected",
            "created_by": "user-1", "submitted_by": null, "provider_reference": null,
            "acknowledged_by": null, "released_by": null, "version": 3,
            "created_at": 1769900000000_i64, "updated_at": 1769900000000_i64
        },
        "history": [{
            "id": "event-1", "election_id": event_election_id, "version": 1,
            "action": "create", "actor_id": "user-1", "reason": "Elect coverage",
            "status": "elected", "created_at": 1769900000000_i64
        }],
        "payroll": {
            "id": "payroll-1", "election_id": election_id, "company_id": "co1",
            "person_id": "person-1", "engagement_id": "engagement-1", "currency": "THB",
            "employee_deduction_minor": 50000, "employer_cost_minor": 80000,
            "effective_from": "2026-02-01", "effective_to": null,
            "source_election_version": 3, "status": "released", "released_by": "user-2",
            "created_at": 1769900000000_i64
        },
        "canReview": true, "canManageDocuments": false, "isOwner": true,
        "actorId": "user-1", "canWrite": true, "workContext": "a".repeat(64),
        "purchase": null
    }, "context": {}})
    .to_string()
}

#[test]
fn http_get_benefits_request_shape_and_personal_header() {
    let body = benefits_body();
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let found = run(port.get_benefits(false)).expect("workspace");
    assert_eq!(found.plans.len(), 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-benefits-personal"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let _ = run(port.get_benefits(true)).expect("personal workspace");
    let calls = rec.calls();
    assert_eq!(header(&calls[0].2, "x-erpx-benefits-personal"), Some("1"));
}

#[test]
fn http_get_benefits_parse_workspace_and_purchase() {
    let mut data = benefits_value();
    data["purchase"] = serde_json::json!({"newWork": false, "settleExisting": true, "history": true, "revision": "rev-1"});
    let body = serde_json::json!({"data": data, "context": {}}).to_string();
    let port = http(Rec::new(200, &body));
    let found = run(port.get_benefits(false)).expect("workspace");
    assert_eq!(found.actor_id, "user-1");
    assert!(found.can_write && found.can_review && !found.can_manage_documents);
    assert_eq!(found.plans[0].name, "Health Plus");
    assert_eq!(found.plans[0].effective_to, None);
    assert_eq!(found.windows[0].status, "open");
    assert_eq!(found.dependents[0].birth_date, "2020-05-01");
    assert_eq!(found.elections[0].status, "elected");
    let controls = found.purchase.expect("purchase");
    assert!(!controls.new_work && controls.settle_existing && controls.history);
    assert_eq!(controls.revision, "rev-1");
    let port = http(Rec::new(200, &benefits_body()));
    let found = run(port.get_benefits(false)).expect("workspace");
    assert_eq!(found.purchase, None);
}

#[test]
fn http_get_benefits_malformed_is_unavailable() {
    let mutated = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut data = benefits_value();
        f(&mut data);
        serde_json::json!({"data": data, "context": {}}).to_string()
    };
    let cases = [
        mutated(&|v| v["plans"][0]["status"] = serde_json::json!("archived")),
        mutated(&|v| v["plans"][0]["currency"] = serde_json::json!("thb")),
        mutated(&|v| v["plans"][0]["version"] = serde_json::json!(0)),
        mutated(&|v| v["workContext"] = serde_json::json!("short")),
        mutated(&|v| v["windows"][0]["opens_on"] = serde_json::json!("2026-02-01")),
        mutated(&|v| v["dependents"][0]["status"] = serde_json::json!("bogus")),
        mutated(&|v| v["plans"][0]["effective_to"] = serde_json::json!("2025-12-31")),
        mutated(&|v| {
            v["purchase"] = serde_json::json!({"newWork": "no", "settleExisting": true, "history": true, "revision": "rev-1"});
        }),
        mutated(&|v| v["elections"] = serde_json::json!({"id": "election-1"})),
        mutated(&|v| v["plans"][0]["employee_deduction_minor"] = serde_json::json!(-1)),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_benefits(false)).expect_err("malformed workspace"),
            PeopleError::Unavailable("malformed benefits workspace".to_owned())
        );
    }
}

#[test]
fn http_get_benefit_detail_parse_shape_and_mismatch() {
    let body = benefit_detail_body("election-1", "election-1");
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let found = run(port.get_benefit_detail("election-1")).expect("detail");
    assert_eq!(found.election.plan_name, "Health Plus");
    assert_eq!(found.election.dependent_ids, vec!["dependent-1".to_owned()]);
    assert_eq!(found.history.len(), 1);
    assert_eq!(found.history[0].action, "create");
    let payroll = found.payroll.expect("payroll input");
    assert_eq!(payroll.status, "released");
    assert!(found.is_owner && found.can_write && found.can_review);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits/election-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-benefits-personal"), None);
    for body in [
        benefit_detail_body("election-2", "election-2"),
        benefit_detail_body("election-1", "election-2"),
    ] {
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_benefit_detail("election-1")).expect_err("mismatch"),
            PeopleError::Unavailable("malformed benefit detail".to_owned())
        );
    }
}

#[test]
fn http_benefits_errors_map_honestly() {
    let denied = r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#;
    let port = http(Rec::new(403, denied));
    assert_eq!(
        run(port.get_benefits(false)).expect_err("denied"),
        PeopleError::Forbidden("no".to_owned())
    );
    let missing = r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#;
    let port = http(Rec::new(404, missing));
    assert_eq!(
        run(port.get_benefit_detail("election-1")).expect_err("missing"),
        PeopleError::NotFound
    );
    let invalid =
        r#"{"error":{"code":"BENEFITS_WORKSPACE_REQUEST_INVALID","message":"bad query"}}"#;
    let port = http(Rec::new(422, invalid));
    assert_eq!(
        run(port.get_benefits(true)).expect_err("invalid"),
        PeopleError::Invalid("bad query".to_owned())
    );
    let port = http(Rec::down("dial refused"));
    assert_eq!(
        run(port.get_benefits(false)).expect_err("down"),
        PeopleError::Unavailable("dial refused".to_owned())
    );
    for code in ["PACKAGE_REQUIRED", "MODULE_UNAVAILABLE"] {
        let message = "This Benefits work requires its purchased capability or retained history.";
        let body = format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#);
        let port = http(Rec::new(403, &body));
        let err = run(port.get_benefits(false)).expect_err("package required");
        assert_eq!(err, PeopleError::Unavailable(message.to_owned()));
        assert_eq!(error_line(&err), message);
        assert!(!error_line(&err).contains("Sign-in required"));
        assert!(retryable(&err));
    }
}

#[test]
fn http_benefit_validation_stays_local() {
    for id in ["", "bad id!", "a/b"] {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        assert_eq!(
            run(port.get_benefit_detail(id)).expect_err("bad id"),
            PeopleError::Invalid("benefit id is required".to_owned())
        );
        assert!(rec.calls().is_empty());
    }
}

#[test]
fn benefit_rows_and_election_filter() {
    let found = sample_benefits();
    let plans = plan_rows(&found);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].title, "Health Plus");
    assert_eq!(
        plans[0].sub,
        "Acme Insurance · family · published · 2026-01-01"
    );
    assert_eq!(plans[0].amount, "500.00 THB");
    assert_eq!(plan_row(&found.plans[0]), plans[0]);
    let windows = window_rows(&found);
    assert_eq!(windows[0].title, "2026 enrollment");
    assert_eq!(windows[0].sub, "2026-01-01 · 2026-01-31 · open");
    assert_eq!(windows[0].amount, "2026-02-01");
    let dependents = dependent_rows(&found);
    assert_eq!(dependents[0].title, "Ada Junior");
    assert_eq!(dependents[0].sub, "child · 2020-05-01 · pending");
    assert_eq!(dependents[0].amount, "person-1");
    assert_eq!(dependent_row(&found.dependents[0]), dependents[0]);
    let elections = election_rows(&found);
    assert_eq!(elections.len(), 2);
    assert_eq!(elections[0].amount, "500.00 THB");
    assert_eq!(election_row(&found.elections[0]), elections[0]);
    assert_eq!(election_statuses_of(&found), vec!["elected", "submitted"]);
    assert_eq!(filter_elections(&found, "health", "").len(), 2);
    assert_eq!(filter_elections(&found, "", "submitted").len(), 1);
    assert_eq!(filter_elections(&found, "grace", "").len(), 0);
    assert_eq!(filter_elections(&found, "ELECTION-1", "").len(), 2);
}

#[test]
fn benefit_gate_matrix() {
    let mut found = sample_benefits();
    let draft_by_other = sample_plan("user-2", "draft");
    assert!(can_benefit_plan(&found, &draft_by_other, "publish"));
    assert!(can_benefit_plan(&found, &draft_by_other, "reject"));
    assert!(!can_benefit_plan(&found, &draft_by_other, "retire"));
    assert_eq!(
        plan_actions(&found, &draft_by_other),
        vec!["publish", "reject"]
    );
    let draft_by_actor = sample_plan("user-1", "draft");
    assert!(!can_benefit_plan(&found, &draft_by_actor, "publish"));
    assert!(!can_benefit_plan(&found, &draft_by_actor, "reject"));
    assert!(plan_actions(&found, &draft_by_actor).is_empty());
    found.can_review = false;
    assert!(!can_benefit_plan(&found, &draft_by_other, "publish"));
    found.can_review = true;
    found.purchase = Some(BenefitPurchase {
        new_work: false,
        settle_existing: true,
        history: true,
        revision: "rev-1".to_owned(),
    });
    assert!(!can_benefit_plan(&found, &draft_by_other, "publish"));
    let published = sample_plan("user-2", "published");
    assert!(can_benefit_plan(&found, &published, "retire"));
    found.purchase = Some(BenefitPurchase {
        new_work: false,
        settle_existing: false,
        history: true,
        revision: "rev-1".to_owned(),
    });
    assert!(!can_benefit_plan(&found, &published, "retire"));
    assert!(!benefit_purchase_allows(found.purchase.as_ref(), false));
    assert!(benefit_purchase_allows(None, true));
    assert!(
        benefit_purchase_note(found.purchase.as_ref())
            .expect("note")
            .contains("read only")
    );
    assert_eq!(benefit_purchase_note(None), None);
    let draft_window = sample_window("user-2", "draft");
    assert!(!can_benefit_window(&found, &draft_window, "open"));
    let open_found = sample_benefits();
    assert!(can_benefit_window(&open_found, &draft_window, "open"));
    assert!(!can_benefit_window(&open_found, &draft_window, "close"));
    let own_window = sample_window("user-1", "draft");
    assert!(!can_benefit_window(&open_found, &own_window, "open"));
    assert!(can_benefit_window(&open_found, &own_window, "cancel"));
    let open_window = sample_window("user-2", "open");
    assert_eq!(window_actions(&open_found, &open_window), vec!["close"]);
    let pending_own = sample_dependent("user-1", "pending");
    assert!(!can_benefit_dependent(&open_found, &pending_own, "verify"));
    assert!(can_benefit_dependent(&open_found, &pending_own, "reject"));
    let verified = sample_dependent("user-1", "verified");
    assert_eq!(dependent_actions(&open_found, &verified), vec!["remove"]);
    assert!(!can_benefit_dependent(&open_found, &verified, "verify"));
    assert_eq!(
        benefit_action_label("acknowledge"),
        "Record provider acknowledgement"
    );
    assert_eq!(benefit_action_label("release"), "Release payroll input");
    assert_eq!(benefit_action_label("bogus"), "Action");
}

#[test]
fn benefit_election_gate_matrix() {
    let mut detail = sample_benefit_detail("elected");
    assert!(can_benefit_election(&detail, "submit"));
    assert!(can_benefit_election(&detail, "cancel"));
    assert!(!can_benefit_election(&detail, "acknowledge"));
    assert!(!can_benefit_election(&detail, "release"));
    assert_eq!(election_actions(&detail), vec!["submit", "cancel"]);
    detail.is_owner = false;
    assert!(!can_benefit_election(&detail, "submit"));
    assert!(can_benefit_election(&detail, "cancel"));
    detail.is_owner = true;
    detail.can_review = false;
    assert!(!can_benefit_election(&detail, "cancel"));
    assert!(can_benefit_election(&detail, "submit"));
    let mut submitted = sample_benefit_detail("submitted");
    assert!(can_benefit_election(&submitted, "acknowledge"));
    submitted.can_review = false;
    assert!(!can_benefit_election(&submitted, "acknowledge"));
    let mut acked = sample_benefit_detail("acknowledged");
    acked.election.acknowledged_by = Some("user-1".to_owned());
    assert!(!can_benefit_election(&acked, "release"));
    acked.election.acknowledged_by = Some("user-2".to_owned());
    assert!(can_benefit_election(&acked, "release"));
    assert_eq!(election_actions(&acked), vec!["release"]);
    let mut blocked = sample_benefit_detail("elected");
    blocked.purchase = Some(BenefitPurchase {
        new_work: true,
        settle_existing: false,
        history: true,
        revision: "rev-1".to_owned(),
    });
    assert!(!can_benefit_election(&blocked, "submit"));
    assert!(!can_benefit_election(&blocked, "bogus"));
    blocked.can_write = false;
    assert!(!can_benefit_election(&blocked, "submit"));
}

#[test]
fn mock_benefits_workspace_detail_and_gates() {
    let mock = Mock::sample();
    let found = run(mock.get_benefits(true)).expect("workspace");
    assert_eq!(found.plans.len(), 1);
    assert_eq!(found.elections.len(), 2);
    assert_eq!(window_row(&found.windows[0]).title, "2026 enrollment");
    let detail = run(mock.get_benefit_detail("election-1")).expect("detail");
    assert!(selected_benefit(&detail, "election-1"));
    assert!(!selected_benefit(&detail, "election-2"));
    assert_eq!(election_actions(&detail), vec!["submit", "cancel"]);
    assert_eq!(
        run(mock.get_benefit_detail("gone")).expect_err("missing detail"),
        PeopleError::NotFound
    );
    let mut failing = Mock::sample();
    failing.fail = Some(PeopleError::Unauthorized);
    assert_eq!(
        run(failing.get_benefits(false)).expect_err("denied workspace"),
        PeopleError::Unauthorized
    );
    let mut with_payroll = sample_benefit_detail("acknowledged");
    with_payroll.election.acknowledged_by = Some("user-2".to_owned());
    with_payroll.payroll = Some(BenefitPayrollInput {
        id: "payroll-1".to_owned(),
        election_id: "election-1".to_owned(),
        person_id: "person-1".to_owned(),
        engagement_id: "engagement-1".to_owned(),
        currency: "THB".to_owned(),
        employee_deduction_minor: 50_000,
        employer_cost_minor: 80_000,
        effective_from: "2026-02-01".to_owned(),
        effective_to: None,
        source_election_version: 3,
        status: "released".to_owned(),
        released_by: Some("user-2".to_owned()),
        created_at: 1769900000000,
    });
    assert_eq!(with_payroll.payroll.expect("payroll").status, "released");
}

fn leave_form() -> LeaveForm {
    LeaveForm {
        leave_type_id: "type-1".to_owned(),
        start_date: "2026-12-20".to_owned(),
        end_date: "2026-12-22".to_owned(),
        start_segment: "full".to_owned(),
        end_segment: "full".to_owned(),
        handover_note: "handoff done".to_owned(),
    }
}

fn leave_preview() -> LeavePreview {
    LeavePreview {
        units: 3.0,
        days: vec![
            LeaveDay {
                date: "2026-12-20".to_owned(),
                segment: "full".to_owned(),
                units: 1.0,
                source: "workday".to_owned(),
            },
            LeaveDay {
                date: "2026-12-21".to_owned(),
                segment: "full".to_owned(),
                units: 1.0,
                source: "workday".to_owned(),
            },
            LeaveDay {
                date: "2026-12-22".to_owned(),
                segment: "full".to_owned(),
                units: 1.0,
                source: "workday".to_owned(),
            },
        ],
        accounts: Vec::new(),
        balance_before: Some(10.0),
        balance_after: Some(7.0),
        can_submit: true,
        blockers: Vec::new(),
        evidence_required: false,
        evidence_due_stage: String::new(),
        evidence_note: String::new(),
        evidence: serde_json::json!({"required": false}),
        policy_id: "polver-1".to_owned(),
        policy_name: "Annual Policy".to_owned(),
        policy_version: 4,
        leave_type_id: "type-1".to_owned(),
        leave_type_name: "Annual leave".to_owned(),
        tracked: true,
        approvers: Vec::new(),
    }
}

fn leave_detail(state: &str, permitted: Vec<&str>) -> LeaveDetail {
    LeaveDetail {
        id: "leave-1".to_owned(),
        number: "LV-1".to_owned(),
        start_date: "2026-12-20".to_owned(),
        end_date: Some("2026-12-22".to_owned()),
        units: Some(3.0),
        days: 3,
        state: state.to_owned(),
        cancellation_state: None,
        decision_note: None,
        leave_type_id: Some("type-1".to_owned()),
        handover_note: "Cover my desk".to_owned(),
        version: 2,
        permitted_actions: permitted.iter().map(|action| action.to_string()).collect(),
    }
}

#[test]
fn http_create_leave_forbidden_and_server_validation() {
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.create_leave(&create_request(true), "cmd-key-1"))
                .expect_err("forbidden create"),
            want
        );
    }
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEAVE_DATE_RANGE","message":"End date must be on or after the start date."}}"#,
    ));
    assert_eq!(
        run(port.create_leave(&create_request(true), "cmd-key-1"))
            .expect_err("server invalid create"),
        PeopleError::Invalid("End date must be on or after the start date.".to_owned())
    );
    let port = http(Rec::new(
        400,
        r#"{"error":{"code":"BAD_REQUEST","message":"Leave type is unavailable."}}"#,
    ));
    assert_eq!(
        run(port.create_leave(&create_request(true), "cmd-key-1")).expect_err("server bad create"),
        PeopleError::Invalid("Leave type is unavailable.".to_owned())
    );
}

#[test]
fn http_create_leave_local_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut cases = Vec::new();
    let mut req = create_request(true);
    req.leave_type_id = " ".to_owned();
    cases.push(req);
    let mut req = create_request(true);
    req.end_date = "2026-12-19".to_owned();
    cases.push(req);
    let mut req = create_request(true);
    req.start_segment = "half".to_owned();
    cases.push(req);
    let mut req = create_request(true);
    req.days = 0;
    cases.push(req);
    let mut req = create_request(true);
    req.days = 366;
    cases.push(req);
    let mut req = create_request(true);
    req.calculated_units = 0.0;
    cases.push(req);
    let mut req = create_request(true);
    req.calculated_units = f64::NAN;
    cases.push(req);
    let mut req = create_request(true);
    req.policy_version_id = " ".to_owned();
    cases.push(req);
    let mut req = create_request(true);
    req.evidence = serde_json::json!([]);
    cases.push(req);
    let mut req = create_request(true);
    req.handover_note = "x".repeat(2049);
    cases.push(req);
    for req in &cases {
        let err = run(port.create_leave(req, "cmd-key-1")).expect_err("local invalid create");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_leave_result_unknown_lock_reuses_key() {
    let form = leave_form();
    let preview = leave_preview();
    let draft = plan_leave(&None, &form, &preview, true).expect("create plan");
    assert_eq!(draft.create, create_request(true));
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    let rec = Rec::queued(vec![
        Err("connection refused".to_owned()),
        ok(serde_json::json!({
            "data": {
                "id": format!("leave-{}", draft.key),
                "state": "pending_approval",
                "version": 1,
            }
        })
        .to_string()),
    ]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.create_leave(&draft.create, &draft.key)).expect_err("transport create"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let held = plan_leave(&Some(draft.clone()), &form, &preview, true).expect("held create");
    assert_eq!(held, draft);
    let created = run(port.create_leave(&held.create, &held.key)).expect("retried create");
    assert_eq!(created.id, format!("leave-{}", held.key));
    assert_eq!(created.state, "pending_approval");
    assert_eq!(created.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        header_on(&calls[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    assert_eq!(
        header_on(&calls[1], "idempotency-key"),
        Some(draft.key.as_str())
    );
    assert_eq!(calls[0].1, calls[1].1);
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"UNAVAILABLE","message":"Leave service unavailable."}}"#,
    ));
    assert_eq!(
        run(port.create_leave(&draft.create, &draft.key)).expect_err("server create"),
        PeopleError::Unavailable("Leave service unavailable.".to_owned())
    );
}

#[test]
fn leave_plan_gates_and_lock() {
    let form = leave_form();
    let preview = leave_preview();
    let draft = plan_leave(&None, &form, &preview, true).expect("create plan");
    assert_eq!(
        plan_leave(&Some(draft.clone()), &form, &preview, true),
        Some(draft.clone())
    );
    let mut stale = draft.clone();
    stale.key = "bad key".to_owned();
    let reminted = plan_leave(&Some(stale), &form, &preview, true).expect("reminted plan");
    assert!(erpx_people_product_ui::port::key_ok(&reminted.key));
    assert_ne!(reminted.key, "bad key");
    let mut blocked = preview.clone();
    blocked.can_submit = false;
    assert_eq!(plan_leave(&None, &form, &blocked, true), None);
    let mut evidence_first = preview.clone();
    evidence_first.evidence_required = true;
    evidence_first.evidence_due_stage = "before_submit".to_owned();
    assert_eq!(plan_leave(&None, &form, &evidence_first, true), None);
    assert!(plan_leave(&None, &form, &evidence_first, false).is_some());
    let mut other_form = form.clone();
    other_form.leave_type_id = "type-9".to_owned();
    assert_eq!(plan_leave(&None, &other_form, &preview, true), None);
    let mut empty_days = preview.clone();
    empty_days.days = Vec::new();
    assert_eq!(plan_leave(&None, &form, &empty_days, true), None);
    let mut no_units = preview.clone();
    no_units.units = 0.0;
    assert_eq!(plan_leave(&None, &form, &no_units, true), None);
    let mut no_policy = preview.clone();
    no_policy.policy_id = " ".to_owned();
    assert_eq!(plan_leave(&None, &form, &no_policy, true), None);
    let mut bad_evidence = preview.clone();
    bad_evidence.evidence = serde_json::json!([]);
    assert_eq!(plan_leave(&None, &form, &bad_evidence, true), None);
    let draft_only = plan_leave(&None, &form, &preview, false).expect("draft plan");
    assert!(!draft_only.create.submit);
    assert_ne!(draft_only.key, draft.key);
}

#[test]
fn http_cancel_leave_forbidden_and_server_validation() {
    let req = LeaveCancel {
        id: "leave-1".to_owned(),
        reason: "plans changed".to_owned(),
        expected_version: 2,
    };
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.cancel_leave(&req, "cmd-key-9")).expect_err("forbidden cancel"),
            want
        );
    }
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEAVE_VERSION_CONFLICT","message":"Reload this request before cancelling."}}"#,
    ));
    assert_eq!(
        run(port.cancel_leave(&req, "cmd-key-9")).expect_err("server invalid cancel"),
        PeopleError::Invalid("Reload this request before cancelling.".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let missing = LeaveCancel {
        id: String::new(),
        ..req.clone()
    };
    assert_eq!(
        run(port.cancel_leave(&missing, "cmd-key-9")).expect_err("empty cancel id"),
        PeopleError::Invalid("leave id is required".to_owned())
    );
    let long_reason = LeaveCancel {
        reason: "x".repeat(2049),
        ..req
    };
    let err = run(port.cancel_leave(&long_reason, "cmd-key-9")).expect_err("long cancel reason");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn cancel_plan_gates_and_result_unknown_lock() {
    let detail = leave_detail("approved", vec!["cancel"]);
    let draft = plan_cancel(&None, &detail, "leave-1", " plans changed ").expect("cancel plan");
    assert_eq!(draft.req.id, "leave-1");
    assert_eq!(draft.req.reason, "plans changed");
    assert_eq!(draft.req.expected_version, 2);
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    assert_eq!(
        plan_cancel(&Some(draft.clone()), &detail, "leave-1", "plans changed"),
        Some(draft.clone())
    );
    assert_eq!(plan_cancel(&None, &detail, "leave-1", "  "), None);
    assert_eq!(
        plan_cancel(&None, &detail, "leave-2", "plans changed"),
        None
    );
    assert_eq!(
        plan_cancel(&None, &detail, "leave-1", &"x".repeat(2049)),
        None
    );
    let unpermitted = leave_detail("pending_approval", vec!["approve"]);
    assert_eq!(
        plan_cancel(&None, &unpermitted, "leave-1", "plans changed"),
        None
    );
    let mut stale = detail.clone();
    stale.version = 0;
    assert_eq!(plan_cancel(&None, &stale, "leave-1", "plans changed"), None);
    let rec = Rec::queued(vec![
        Err("connection refused".to_owned()),
        ok(r#"{"data":{"id":"leave-1","state":"approved","version":3,"cancellationState":"pending_review"}}"#.to_owned()),
    ]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.cancel_leave(&draft.req, &draft.key)).expect_err("transport cancel"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let held = plan_cancel(&Some(draft.clone()), &detail, "leave-1", "plans changed")
        .expect("held cancel");
    assert_eq!(held, draft);
    let cancelled = run(port.cancel_leave(&held.req, &held.key)).expect("retried cancel");
    assert_eq!(cancelled.state, "approved");
    assert_eq!(cancelled.cancellation_state.as_deref(), Some("pending_review"));
    assert_eq!(cancelled.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        header_on(&calls[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    assert_eq!(
        header_on(&calls[1], "idempotency-key"),
        Some(draft.key.as_str())
    );
}

#[test]
fn leave_submit_plan_gates() {
    let detail = leave_detail("draft", vec!["submit"]);
    let draft = plan_leave_submit(&None, &detail, "leave-1").expect("submit plan");
    assert_eq!(draft.req.id, "leave-1");
    assert_eq!(draft.req.start_date, "2026-12-20");
    assert_eq!(draft.req.end_date.as_deref(), Some("2026-12-22"));
    assert_eq!(draft.req.days, 3);
    assert_eq!(draft.req.calculated_units, Some(3.0));
    assert_eq!(draft.req.handover_note, "Cover my desk");
    assert_eq!(draft.req.expected_version, 2);
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    assert_eq!(
        plan_leave_submit(&Some(draft.clone()), &detail, "leave-1"),
        Some(draft.clone())
    );
    assert_eq!(plan_leave_submit(&None, &detail, "leave-2"), None);
    let unpermitted = leave_detail("pending_approval", vec!["cancel"]);
    assert_eq!(plan_leave_submit(&None, &unpermitted, "leave-1"), None);
    let mut stale = detail.clone();
    stale.version = 0;
    assert_eq!(plan_leave_submit(&None, &stale, "leave-1"), None);
    assert!(can_submit_leave(&detail));
    assert!(!can_submit_leave(&unpermitted));
}

#[test]
fn http_submit_leave_request_shape_and_parse() {
    let req = LeaveSubmit {
        id: "leave-1".to_owned(),
        start_date: "2026-12-20".to_owned(),
        end_date: Some("2026-12-22".to_owned()),
        days: 3,
        calculated_units: Some(3.0),
        handover_note: "Cover my desk".to_owned(),
        expected_version: 2,
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"pending_approval","version":3}}"#,
    );
    let port = http(rec.clone());
    let submitted = run(port.submit_leave(&req, "cmd-key-9")).expect("submitted");
    assert_eq!(submitted.id, "leave-1");
    assert_eq!(submitted.state, "pending_approval");
    assert_eq!(submitted.cancellation_state, None);
    assert_eq!(submitted.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    let body = calls[0].0.strip_prefix("PATCH ").expect("patch call");
    assert!(body.contains(r#""startDate":"2026-12-20""#), "gave {body}");
    assert!(body.contains(r#""endDate":"2026-12-22""#), "gave {body}");
    assert!(body.contains(r#""days":3"#), "gave {body}");
    assert!(body.contains(r#""calculatedUnits":3.0"#), "gave {body}");
    assert!(body.contains(r#""handoverNote":"Cover my desk""#), "gave {body}");
    assert!(body.contains(r#""expectedVersion":2"#), "gave {body}");
    assert!(body.contains(r#""saveOnly":false"#), "gave {body}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"pending_approval","version":2}}"#,
    ));
    let err = run(port.submit_leave(&req, "cmd-key-9")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let stale = LeaveSubmit {
        expected_version: 0,
        ..req.clone()
    };
    let err = run(port.submit_leave(&stale, "cmd-key-9")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_decide_leave_server_validation_and_local() {
    let req = LeaveCommand {
        id: "leave-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 2,
        note: String::new(),
    };
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.decide_leave(&req, "cmd-key-9")).expect_err("unauthenticated decision"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEAVE_VERSION_CONFLICT","message":"Reload this request before acting."}}"#,
    ));
    assert_eq!(
        run(port.decide_leave(&req, "cmd-key-9")).expect_err("server invalid decision"),
        PeopleError::Invalid("Reload this request before acting.".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"UNAVAILABLE","message":"Leave service unavailable."}}"#,
    ));
    assert_eq!(
        run(port.decide_leave(&req, "cmd-key-9")).expect_err("server decision"),
        PeopleError::Unavailable("Leave service unavailable.".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let missing = LeaveCommand {
        id: String::new(),
        ..req.clone()
    };
    assert_eq!(
        run(port.decide_leave(&missing, "cmd-key-9")).expect_err("empty decision id"),
        PeopleError::Invalid("leave id is required".to_owned())
    );
    let long_note = LeaveCommand {
        note: "x".repeat(2049),
        ..req
    };
    let err = run(port.decide_leave(&long_note, "cmd-key-9")).expect_err("long decision note");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn leave_decide_plan_changed_input_remints_key() {
    let detail = leave_detail("pending_approval", vec!["approve", "reject"]);
    let draft =
        plan_leave_decide(&None, &detail, "leave-1", "approve", "Go").expect("approve plan");
    let changed_note = plan_leave_decide(
        &Some(draft.clone()),
        &detail,
        "leave-1",
        "approve",
        "Go again",
    )
    .expect("changed note plan");
    assert_eq!(changed_note.req.note, "Go again");
    assert_ne!(changed_note.key, draft.key);
    assert!(erpx_people_product_ui::port::key_ok(&changed_note.key));
    let changed_action =
        plan_leave_decide(&Some(draft.clone()), &detail, "leave-1", "reject", "Go")
            .expect("changed action plan");
    assert_eq!(changed_action.req.action, "reject");
    assert_ne!(changed_action.key, draft.key);
}

#[test]
fn http_create_overtime_forbidden_unknown_and_validation() {
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http_ot(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.create_overtime(&overtime_details(), "cmd-key-1"))
                .expect_err("forbidden overtime create"),
            want
        );
    }
    let port = http_ot(Rec::new(
        422,
        r#"{"error":{"code":"OVERTIME_OVERLAP","message":"This overtime overlaps an existing request."}}"#,
    ));
    assert_eq!(
        run(port.create_overtime(&overtime_details(), "cmd-key-1"))
            .expect_err("server invalid overtime create"),
        PeopleError::Invalid("This overtime overlaps an existing request.".to_owned())
    );
    let port = http_ot(Rec::down("connection refused"));
    assert_eq!(
        run(port.create_overtime(&overtime_details(), "cmd-key-1"))
            .expect_err("transport overtime create"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http_ot(Rec::new(
        503,
        r#"{"error":{"code":"UNAVAILABLE","message":"Overtime service unavailable."}}"#,
    ));
    assert_eq!(
        run(port.create_overtime(&overtime_details(), "cmd-key-1"))
            .expect_err("server overtime create"),
        PeopleError::Unavailable("Overtime service unavailable.".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    let mut cases = Vec::new();
    let mut bad = overtime_details();
    bad.mode = "later".to_owned();
    cases.push(bad);
    let mut bad = overtime_details();
    bad.start_local = "2026-11-28 08:00".to_owned();
    cases.push(bad);
    let mut bad = overtime_details();
    bad.end_local = bad.start_local.clone();
    cases.push(bad);
    let mut bad = overtime_details();
    bad.timezone = " ".to_owned();
    cases.push(bad);
    let mut bad = overtime_details();
    bad.reason = "ab".to_owned();
    cases.push(bad);
    let mut bad = overtime_details();
    bad.break_minutes = 1440;
    cases.push(bad);
    for details in &cases {
        let err = run(port.create_overtime(details, "cmd-key-1"))
            .expect_err("local invalid overtime create");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn overtime_create_plan_changed_details_remints_key() {
    let details = overtime_details();
    let preview = erpx_people_product_ui::port::OvertimePreview {
        details: details.clone(),
        starts_at: 1796457600000,
        ends_at: 1796464800000,
        minutes: 90,
        hours: 1.5,
        blockers: Vec::new(),
        can_submit: true,
        reviewers: Vec::new(),
    };
    let draft = plan_overtime_create(&None, &details, &preview).expect("create plan");
    let mut shifted = details.clone();
    shifted.reason = "Other work".to_owned();
    let mut shifted_preview = preview.clone();
    shifted_preview.details = shifted.clone();
    let changed = plan_overtime_create(&Some(draft.clone()), &shifted, &shifted_preview)
        .expect("changed create plan");
    assert_eq!(changed.details, shifted);
    assert_ne!(changed.key, draft.key);
    assert!(erpx_people_product_ui::port::key_ok(&changed.key));
}

#[test]
fn http_command_overtime_server_validation_and_local() {
    let req = OvertimeCommand {
        id: "ot-1".to_owned(),
        action: "submit".to_owned(),
        expected_version: 1,
        note: String::new(),
        override_decision: false,
        details: None,
    };
    let port = http_ot(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.command_overtime(&req, "cmd-key-9")).expect_err("unauthenticated command"),
        PeopleError::Unauthorized
    );
    let port = http_ot(Rec::new(
        422,
        r#"{"error":{"code":"OVERTIME_VERSION_CONFLICT","message":"Reload this request before acting."}}"#,
    ));
    assert_eq!(
        run(port.command_overtime(&req, "cmd-key-9")).expect_err("server invalid command"),
        PeopleError::Invalid("Reload this request before acting.".to_owned())
    );
    let port = http_ot(Rec::new(
        503,
        r#"{"error":{"code":"UNAVAILABLE","message":"Overtime service unavailable."}}"#,
    ));
    assert_eq!(
        run(port.command_overtime(&req, "cmd-key-9")).expect_err("server command"),
        PeopleError::Unavailable("Overtime service unavailable.".to_owned())
    );
    let port = http_ot(Rec::new(
        200,
        r#"{"data":{"id":"ot-9","state":"pending_authorization","version":2}}"#,
    ));
    let err = run(port.command_overtime(&req, "cmd-key-9")).expect_err("mismatched command");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    let missing = OvertimeCommand {
        id: String::new(),
        ..req.clone()
    };
    assert_eq!(
        run(port.command_overtime(&missing, "cmd-key-9")).expect_err("empty command id"),
        PeopleError::Invalid("overtime id is required".to_owned())
    );
    let stale = OvertimeCommand {
        expected_version: 0,
        ..req.clone()
    };
    let err = run(port.command_overtime(&stale, "cmd-key-9")).expect_err("stale command");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let long_note = OvertimeCommand {
        note: "x".repeat(2049),
        ..req.clone()
    };
    let err = run(port.command_overtime(&long_note, "cmd-key-9")).expect_err("long command note");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let mut bad_details = overtime_details();
    bad_details.reason = "ab".to_owned();
    let bad_saved = OvertimeCommand {
        details: Some(bad_details),
        ..req
    };
    let err = run(port.command_overtime(&bad_saved, "cmd-key-9")).expect_err("bad command details");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn overtime_command_plan_lock_and_changed_input() {
    let item = erpx_people_product_ui::port::OvertimeItem {
        id: "ot-1".to_owned(),
        state: "draft".to_owned(),
        minutes: 90,
        version: 2,
        details: overtime_details(),
        decision_note: String::new(),
        permitted_actions: vec!["submit".to_owned()],
        can_decide: false,
        can_override: false,
    };
    let draft = plan_overtime_command(&None, &item, "submit", "Go", false).expect("command plan");
    assert_eq!(
        plan_overtime_command(&Some(draft.clone()), &item, "submit", "Go", false),
        Some(draft.clone())
    );
    let changed = plan_overtime_command(&Some(draft.clone()), &item, "submit", "Go again", false)
        .expect("changed command plan");
    assert_eq!(changed.req.note, "Go again");
    assert_ne!(changed.key, draft.key);
    assert!(erpx_people_product_ui::port::key_ok(&changed.key));
    assert_eq!(
        plan_overtime_command(&None, &item, "submit", &"x".repeat(2049), false),
        None
    );
    let mut stale_item = item.clone();
    stale_item.version = 0;
    assert_eq!(
        plan_overtime_command(&None, &stale_item, "submit", "", false),
        None
    );
}

fn run_create_req() -> RunCreate {
    RunCreate {
        pay_group_id: "group-1".to_owned(),
        country_pack_id: None,
        period_start: "2026-01-01".to_owned(),
        period_end: "2026-01-31".to_owned(),
        pay_date: "2026-02-10".to_owned(),
        currency: "THB".to_owned(),
        mode: "preview".to_owned(),
    }
}

fn run_approve_req() -> RunApprove {
    RunApprove {
        id: "run-1".to_owned(),
        expected_version: 2,
    }
}

fn election_create_req() -> BenefitElectionCreate {
    BenefitElectionCreate {
        plan_id: "plan-1".to_owned(),
        plan_version: 2,
        window_id: "window-1".to_owned(),
        window_version: 1,
        dependent_ids: vec!["dependent-1".to_owned()],
    }
}

fn dependent_create_req() -> BenefitDependentCreate {
    BenefitDependentCreate {
        name: "Ada Junior".to_owned(),
        relationship: "child".to_owned(),
        birth_date: "2020-05-01".to_owned(),
    }
}

fn benefit_cmd_req() -> BenefitCommand {
    BenefitCommand {
        entity: "election".to_owned(),
        id: "election-1".to_owned(),
        action: "submit".to_owned(),
        expected_version: 3,
        reason: "Ready to submit".to_owned(),
        provider_reference: None,
        attachment_set_ids: Vec::new(),
    }
}

#[test]
fn http_create_run_shape_replay_and_parse() {
    let ok_body = r#"{"data":{"id":"payrun-cmd-key-1","status":"calculating","mode":"preview","version":1},"context":{}}"#;
    let rec = Rec::queued(vec![
        Ok((200, ok_body.to_owned())),
        Ok((200, ok_body.to_owned())),
    ]);
    let port = http(rec.clone());
    let first = run(port.create_run(&run_create_req(), "cmd-key-1")).expect("created");
    assert_eq!(first.id, "payrun-cmd-key-1");
    assert_eq!(first.status, "calculating");
    assert_eq!(first.mode, "preview");
    assert_eq!(first.version, 1);
    let second = run(port.create_run(&run_create_req(), "cmd-key-1")).expect("replayed");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(calls[0].0, calls[1].0);
    let body = posted_body(&calls[0]);
    assert_eq!(body["payGroupId"], "group-1");
    assert_eq!(body["countryPackId"], serde_json::Value::Null);
    assert_eq!(body["periodStart"], "2026-01-01");
    assert_eq!(body["periodEnd"], "2026-01-31");
    assert_eq!(body["payDate"], "2026-02-10");
    assert_eq!(body["currency"], "THB");
    assert_eq!(body["mode"], "preview");
}

#[test]
fn http_create_run_errors() {
    for body in [
        r#"{"data":{"id":"payrun-cmd-key-1","status":"ready","mode":"preview","version":1}}"#,
        r#"{"data":{"id":"payrun-cmd-key-1","status":"calculating","mode":"production","version":1}}"#,
        r#"{"data":{"id":"payrun-cmd-key-1","status":"calculating","mode":"preview","version":2}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.create_run(&run_create_req(), "cmd-key-1")).expect_err("malformed");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let mut bad_cases: Vec<RunCreate> = Vec::new();
    let mut early_pay = run_create_req();
    early_pay.pay_date = "2026-01-30".to_owned();
    bad_cases.push(early_pay);
    let mut reversed = run_create_req();
    reversed.period_end = "2025-12-31".to_owned();
    bad_cases.push(reversed);
    let mut lower_currency = run_create_req();
    lower_currency.currency = "thb".to_owned();
    bad_cases.push(lower_currency);
    let mut final_pay = run_create_req();
    final_pay.mode = "final_pay".to_owned();
    bad_cases.push(final_pay);
    let mut no_group = run_create_req();
    no_group.pay_group_id = String::new();
    bad_cases.push(no_group);
    for bad_req in bad_cases {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.create_run(&bad_req, "cmd-key-1")).expect_err("invalid create");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.create_run(&run_create_req(), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.create_run(&run_create_req(), "cmd-key-1")).expect_err("denied create"),
            want
        );
    }
}

#[test]
fn http_approve_run_shape_replay_and_parse() {
    let ok_body = r#"{"data":{"id":"run-1","status":"approved","version":3},"context":{}}"#;
    let rec = Rec::queued(vec![
        Ok((200, ok_body.to_owned())),
        Ok((200, ok_body.to_owned())),
    ]);
    let port = http(rec.clone());
    let first = run(port.approve_run(&run_approve_req(), "cmd-key-9")).expect("approved");
    assert_eq!(first.id, "run-1");
    assert_eq!(first.status, "approved");
    assert_eq!(first.version, 3);
    let second = run(port.approve_run(&run_approve_req(), "cmd-key-9")).expect("replayed");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1/approve"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-9"));
    assert_eq!(calls[0].0, calls[1].0);
    let body = posted_body(&calls[0]);
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body.as_object().expect("body object").len(), 1);
}

#[test]
fn http_approve_run_errors() {
    for body in [
        r#"{"data":{"id":"run-1","status":"approved","version":2}}"#,
        r#"{"data":{"id":"run-1","status":"calculating","version":3}}"#,
        r#"{"data":{"id":"run-2","status":"approved","version":3}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.approve_run(&run_approve_req(), "cmd-key-9")).expect_err("malformed");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let stale = RunApprove {
        expected_version: 0,
        ..run_approve_req()
    };
    let err = run(port.approve_run(&stale, "cmd-key-9")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let no_id = RunApprove {
        id: String::new(),
        ..run_approve_req()
    };
    let err = run(port.approve_run(&no_id, "cmd-key-9")).expect_err("no id");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.approve_run(&run_approve_req(), "cmd-key-9")).expect_err("denied approve"),
            want
        );
    }
}

#[test]
fn http_create_benefit_election_shape_replay_and_parse() {
    let ok_body = r#"{"data":{"id":"benefit-election-cmd-key-1","status":"elected","version":1},"context":{}}"#;
    let rec = Rec::queued(vec![
        Ok((200, ok_body.to_owned())),
        Ok((200, ok_body.to_owned())),
    ]);
    let port = http(rec.clone());
    let first =
        run(port.create_benefit_election(&election_create_req(), "cmd-key-1")).expect("elected");
    assert_eq!(first.id, "benefit-election-cmd-key-1");
    assert_eq!(first.status, "elected");
    assert_eq!(first.version, 1);
    let second =
        run(port.create_benefit_election(&election_create_req(), "cmd-key-1")).expect("replayed");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(calls[0].0, calls[1].0);
    let body = posted_body(&calls[0]);
    assert_eq!(body["entity"], "election");
    assert_eq!(body["planId"], "plan-1");
    assert_eq!(body["planVersion"], 2);
    assert_eq!(body["windowId"], "window-1");
    assert_eq!(body["windowVersion"], 1);
    assert_eq!(body["dependentIds"], serde_json::json!(["dependent-1"]));
}

#[test]
fn http_create_benefit_election_errors() {
    for body in [
        r#"{"data":{"id":"benefit-election-cmd-key-1","status":"draft","version":1}}"#,
        r#"{"data":{"id":"benefit-election-cmd-key-1","status":"elected","version":2}}"#,
        r#"{"data":{"id":"","status":"elected","version":1}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.create_benefit_election(&election_create_req(), "cmd-key-1"))
            .expect_err("malformed");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let mut bad_cases: Vec<BenefitElectionCreate> = Vec::new();
    let mut stale_plan = election_create_req();
    stale_plan.plan_version = 0;
    bad_cases.push(stale_plan);
    let mut dup_deps = election_create_req();
    dup_deps.dependent_ids = vec!["dependent-1".to_owned(), "dependent-1".to_owned()];
    bad_cases.push(dup_deps);
    let mut many_deps = election_create_req();
    many_deps.dependent_ids = (0..21).map(|index| format!("dependent-{index}")).collect();
    bad_cases.push(many_deps);
    let mut no_window = election_create_req();
    no_window.window_id = String::new();
    bad_cases.push(no_window);
    for bad_req in bad_cases {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.create_benefit_election(&bad_req, "cmd-key-1")).expect_err("invalid");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err =
        run(port.create_benefit_election(&election_create_req(), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"BENEFITS_PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.create_benefit_election(&election_create_req(), "cmd-key-1"))
                .expect_err("denied election"),
            want
        );
    }
}

#[test]
fn http_create_benefit_dependent_shape_replay_and_parse() {
    let ok_body = r#"{"data":{"id":"benefit-dependent-cmd-key-1","status":"pending","version":1},"context":{}}"#;
    let rec = Rec::queued(vec![
        Ok((200, ok_body.to_owned())),
        Ok((200, ok_body.to_owned())),
    ]);
    let port = http(rec.clone());
    let first =
        run(port.create_benefit_dependent(&dependent_create_req(), "cmd-key-1")).expect("created");
    assert_eq!(first.id, "benefit-dependent-cmd-key-1");
    assert_eq!(first.status, "pending");
    assert_eq!(first.version, 1);
    let second =
        run(port.create_benefit_dependent(&dependent_create_req(), "cmd-key-1")).expect("replayed");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(calls[0].0, calls[1].0);
    let body = posted_body(&calls[0]);
    assert_eq!(body["entity"], "dependent");
    assert_eq!(body["name"], "Ada Junior");
    assert_eq!(body["relationship"], "child");
    assert_eq!(body["birthDate"], "2020-05-01");
}

#[test]
fn http_create_benefit_dependent_errors() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"benefit-dependent-cmd-key-1","status":"verified","version":1}}"#,
    ));
    let err = run(port.create_benefit_dependent(&dependent_create_req(), "cmd-key-1"))
        .expect_err("malformed");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let mut bad_cases: Vec<BenefitDependentCreate> = Vec::new();
    let mut no_name = dependent_create_req();
    no_name.name = "  ".to_owned();
    bad_cases.push(no_name);
    let mut no_rel = dependent_create_req();
    no_rel.relationship = String::new();
    bad_cases.push(no_rel);
    let mut bad_birth = dependent_create_req();
    bad_birth.birth_date = "2020-02-30".to_owned();
    bad_cases.push(bad_birth);
    for bad_req in bad_cases {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.create_benefit_dependent(&bad_req, "cmd-key-1")).expect_err("invalid");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
        assert!(rec.calls().is_empty());
    }
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"BENEFITS_PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.create_benefit_dependent(&dependent_create_req(), "cmd-key-1"))
                .expect_err("denied dependent"),
            want
        );
    }
}

#[test]
fn http_command_benefit_shape_replay_and_parse() {
    let ok_body = r#"{"data":{"id":"election-1","status":"submitted","version":4},"context":{}}"#;
    let rec = Rec::queued(vec![
        Ok((200, ok_body.to_owned())),
        Ok((200, ok_body.to_owned())),
    ]);
    let port = http(rec.clone());
    let first = run(port.command_benefit(&benefit_cmd_req(), "cmd-key-9")).expect("submitted");
    assert_eq!(first.id, "election-1");
    assert_eq!(first.status, "submitted");
    assert_eq!(first.version, 4);
    let second = run(port.command_benefit(&benefit_cmd_req(), "cmd-key-9")).expect("replayed");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-9"));
    assert_eq!(calls[0].0, calls[1].0);
    let body = posted_body(&calls[0]);
    assert_eq!(body["entity"], "election");
    assert_eq!(body["id"], "election-1");
    assert_eq!(body["action"], "submit");
    assert_eq!(body["expectedVersion"], 3);
    assert_eq!(body["reason"], "Ready to submit");
    assert_eq!(body["attachmentSetIds"], serde_json::json!([]));
    assert!(body.get("providerReference").is_none());
    let acknowledge = BenefitCommand {
        action: "acknowledge".to_owned(),
        provider_reference: Some("ref-123".to_owned()),
        ..benefit_cmd_req()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"election-1","status":"acknowledged","version":4}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.command_benefit(&acknowledge, "cmd-key-10")).expect("acknowledged");
    assert_eq!(done.status, "acknowledged");
    let body = posted_body(&rec.calls()[0]);
    assert_eq!(body["providerReference"], "ref-123");
}

#[test]
fn http_command_benefit_errors() {
    for body in [
        r#"{"data":{"id":"election-1","status":"submitted","version":3}}"#,
        r#"{"data":{"id":"election-2","status":"submitted","version":4}}"#,
        r#"{"data":{"id":"election-1","status":"mystery","version":4}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err =
            run(port.command_benefit(&benefit_cmd_req(), "cmd-key-9")).expect_err("malformed");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let mut bad_cases: Vec<BenefitCommand> = Vec::new();
    let mut bad_entity = benefit_cmd_req();
    bad_entity.entity = "payroll".to_owned();
    bad_cases.push(bad_entity);
    let mut bad_action = benefit_cmd_req();
    bad_action.action = "explode".to_owned();
    bad_cases.push(bad_action);
    let mut stale = benefit_cmd_req();
    stale.expected_version = 0;
    bad_cases.push(stale);
    let mut short_reason = benefit_cmd_req();
    short_reason.reason = "no".to_owned();
    bad_cases.push(short_reason);
    let mut short_ref = benefit_cmd_req();
    short_ref.provider_reference = Some("x".to_owned());
    bad_cases.push(short_ref);
    for bad_req in bad_cases {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.command_benefit(&bad_req, "cmd-key-9")).expect_err("invalid");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.command_benefit(&benefit_cmd_req(), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"BENEFITS_REVIEW_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.command_benefit(&benefit_cmd_req(), "cmd-key-9")).expect_err("denied command"),
            want
        );
    }
}

fn sample_run_form() -> RunForm {
    RunForm {
        pay_group_id: "group-1".to_owned(),
        country_pack_id: String::new(),
        period_start: "2026-01-01".to_owned(),
        period_end: "2026-01-31".to_owned(),
        pay_date: "2026-02-10".to_owned(),
        currency: "THB".to_owned(),
        mode: "preview".to_owned(),
    }
}

#[test]
fn run_create_plan_gates_and_key_replay() {
    let form = sample_run_form();
    assert!(form.ok());
    let draft = plan_run_create(&None, &form).expect("run create plan");
    assert_eq!(draft.req, form.request());
    assert_eq!(draft.req.country_pack_id, None);
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    assert_eq!(
        plan_run_create(&Some(draft.clone()), &form),
        Some(draft.clone())
    );
    let mut changed = form.clone();
    changed.pay_date = "2026-02-11".to_owned();
    let reminted = plan_run_create(&Some(draft.clone()), &changed).expect("changed plan");
    assert_ne!(reminted.key, draft.key);
    let mut invalid = form.clone();
    invalid.pay_date = "2026-01-30".to_owned();
    assert_eq!(plan_run_create(&None, &invalid), None);
    let mut final_pay = form.clone();
    final_pay.mode = "final_pay".to_owned();
    assert_eq!(plan_run_create(&None, &final_pay), None);
    let page = RunPage {
        items: Mock::sample().runs.clone(),
    };
    assert_eq!(pay_groups_of(&page), vec!["group-1".to_owned()]);
}

#[test]
fn run_approve_plan_gates_and_key_replay() {
    let mut run_entry = Mock::sample().runs[0].clone();
    run_entry.state = "in_review".to_owned();
    run_entry.version = 4;
    assert!(can_approve_run(&run_entry));
    let draft = plan_run_approve(&None, &run_entry, "run-1").expect("approve plan");
    assert_eq!(draft.req.id, "run-1");
    assert_eq!(draft.req.expected_version, 4);
    assert_eq!(
        plan_run_approve(&Some(draft.clone()), &run_entry, "run-1"),
        Some(draft.clone())
    );
    let mut changed = run_entry.clone();
    changed.version = 5;
    let reminted = plan_run_approve(&Some(draft.clone()), &changed, "run-1").expect("changed");
    assert_ne!(reminted.key, draft.key);
    assert_eq!(plan_run_approve(&None, &run_entry, "run-9"), None);
    let mut posted = run_entry.clone();
    posted.state = "posted".to_owned();
    assert!(!can_approve_run(&posted));
    assert_eq!(plan_run_approve(&None, &posted, "run-1"), None);
    let mut stale = run_entry.clone();
    stale.version = 0;
    assert!(!can_approve_run(&stale));
    assert_eq!(plan_run_approve(&None, &stale, "run-1"), None);
}

#[test]
fn http_approve_run_result_unknown_lock_reuses_key_and_keeps_selection() {
    let mut run_entry = Mock::sample().runs[0].clone();
    run_entry.state = "in_review".to_owned();
    run_entry.version = 4;
    assert!(selected_run(&run_entry, "run-1"));
    let draft = plan_run_approve(&None, &run_entry, "run-1").expect("approve plan");
    assert_eq!(draft.req.expected_version, 4);
    let rec = Rec::queued(vec![
        Err("connection refused".to_owned()),
        ok(r#"{"data":{"id":"run-1","status":"approved","version":5},"context":{}}"#.to_owned()),
    ]);
    let port = http(rec.clone());
    let err = run(port.approve_run(&draft.req, &draft.key)).expect_err("transport approve");
    assert_eq!(err, PeopleError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let held = plan_run_approve(&Some(draft.clone()), &run_entry, "run-1").expect("held approve");
    assert_eq!(held, draft);
    assert!(selected_run(&run_entry, "run-1"));
    let approved = run(port.approve_run(&held.req, &held.key)).expect("retried approve");
    assert_eq!(approved.id, "run-1");
    assert_eq!(approved.status, "approved");
    assert_eq!(approved.version, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1/approve"
    );
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(
        header_on(&calls[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    assert_eq!(
        header_on(&calls[1], "idempotency-key"),
        Some(draft.key.as_str())
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["expectedVersion"], 4);
    assert_eq!(body.as_object().expect("body object").len(), 1);
    let mut posted = run_entry.clone();
    posted.state = "posted".to_owned();
    assert!(!can_approve_run(&posted));
    assert_eq!(plan_run_approve(&Some(held), &posted, "run-1"), None);
    assert!(selected_run(&posted, "run-1"));
    assert!(!selected_run(&posted, "run-9"));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn benefit_election_plan_gates_and_key_replay() {
    let mut workspace = sample_benefits();
    workspace.dependents[0].status = "verified".to_owned();
    let form = BenefitElectionForm {
        plan_id: "plan-1".to_owned(),
        window_id: "window-1".to_owned(),
        dependent_ids: vec!["dependent-1".to_owned()],
    };
    let draft = plan_benefit_election(&None, &workspace, &form).expect("election plan");
    assert_eq!(draft.req.plan_version, 2);
    assert_eq!(draft.req.window_version, 1);
    assert_eq!(
        plan_benefit_election(&Some(draft.clone()), &workspace, &form),
        Some(draft.clone())
    );
    let mut no_deps = form.clone();
    no_deps.dependent_ids = Vec::new();
    assert_eq!(plan_benefit_election(&None, &workspace, &no_deps), None);
    let mut no_write = workspace.clone();
    no_write.can_write = false;
    assert_eq!(plan_benefit_election(&None, &no_write, &form), None);
    let mut read_only = workspace.clone();
    read_only.purchase = Some(BenefitPurchase {
        new_work: false,
        settle_existing: true,
        history: true,
        revision: "rev-1".to_owned(),
    });
    assert_eq!(plan_benefit_election(&None, &read_only, &form), None);
    let mut draft_plan = workspace.clone();
    draft_plan.plans[0].status = "draft".to_owned();
    assert_eq!(plan_benefit_election(&None, &draft_plan, &form), None);
    let mut unverified = workspace.clone();
    unverified.dependents[0].status = "pending".to_owned();
    assert_eq!(plan_benefit_election(&None, &unverified, &form), None);
}

#[test]
fn benefit_dependent_plan_gates_and_key_replay() {
    let workspace = sample_benefits();
    let form = BenefitDependentForm {
        name: "Ada Junior".to_owned(),
        relationship: "child".to_owned(),
        birth_date: "2020-05-01".to_owned(),
    };
    let draft = plan_benefit_dependent(&None, &workspace, &form).expect("dependent plan");
    assert_eq!(draft.req.name, "Ada Junior");
    assert_eq!(
        plan_benefit_dependent(&Some(draft.clone()), &workspace, &form),
        Some(draft.clone())
    );
    let mut changed = form.clone();
    changed.name = "Ada Senior".to_owned();
    let reminted =
        plan_benefit_dependent(&Some(draft.clone()), &workspace, &changed).expect("changed");
    assert_ne!(reminted.key, draft.key);
    let mut no_write = workspace.clone();
    no_write.can_write = false;
    assert_eq!(plan_benefit_dependent(&None, &no_write, &form), None);
    let mut bad_date = form.clone();
    bad_date.birth_date = "2020-02-30".to_owned();
    assert_eq!(plan_benefit_dependent(&None, &workspace, &bad_date), None);
    let mut no_name = form.clone();
    no_name.name = "  ".to_owned();
    assert_eq!(plan_benefit_dependent(&None, &workspace, &no_name), None);
}

#[test]
fn benefit_command_plan_gates_and_key_replay() {
    let detail = sample_benefit_detail("elected");
    let draft = plan_benefit_election_action(
        &None,
        &detail,
        "election-1",
        "submit",
        "Ready to submit",
        "",
    )
    .expect("submit plan");
    assert_eq!(draft.req.entity, "election");
    assert_eq!(draft.req.expected_version, 3);
    assert_eq!(draft.req.provider_reference, None);
    assert_eq!(
        plan_benefit_election_action(
            &Some(draft.clone()),
            &detail,
            "election-1",
            "submit",
            "Ready to submit",
            "",
        ),
        Some(draft.clone())
    );
    assert_eq!(
        plan_benefit_election_action(&None, &detail, "election-1", "submit", "no", ""),
        None
    );
    assert_eq!(
        plan_benefit_election_action(
            &None,
            &detail,
            "election-9",
            "submit",
            "Ready to submit",
            "",
        ),
        None
    );
    assert_eq!(
        plan_benefit_election_action(
            &None,
            &detail,
            "election-1",
            "acknowledge",
            "Provider confirmed",
            "ref-123",
        ),
        None
    );
    let mut not_owner = detail.clone();
    not_owner.is_owner = false;
    assert_eq!(
        plan_benefit_election_action(
            &None,
            &not_owner,
            "election-1",
            "submit",
            "Ready to submit",
            "",
        ),
        None
    );
    assert!(
        plan_benefit_election_action(
            &None,
            &not_owner,
            "election-1",
            "cancel",
            "No longer needed",
            "",
        )
        .is_some()
    );
    let submitted = sample_benefit_detail("submitted");
    assert_eq!(
        plan_benefit_election_action(
            &None,
            &submitted,
            "election-1",
            "acknowledge",
            "Provider confirmed",
            "",
        ),
        None
    );
    let ack = plan_benefit_election_action(
        &None,
        &submitted,
        "election-1",
        "acknowledge",
        "Provider confirmed",
        "ref-123",
    )
    .expect("acknowledge plan");
    assert_eq!(ack.req.provider_reference.as_deref(), Some("ref-123"));
    let mut no_review = submitted.clone();
    no_review.can_review = false;
    assert_eq!(
        plan_benefit_election_action(
            &None,
            &no_review,
            "election-1",
            "acknowledge",
            "Provider confirmed",
            "ref-123",
        ),
        None
    );
    let workspace = sample_benefits();
    let retire = plan_benefit_record_action(
        &None,
        &workspace,
        "plan",
        "plan-1",
        "retire",
        "Plan closed",
        "",
    )
    .expect("retire plan");
    assert_eq!(retire.req.expected_version, 2);
    assert_eq!(
        plan_benefit_record_action(
            &None, &workspace, "plan", "plan-1", "publish", "Go live", "",
        ),
        None
    );
    assert!(
        plan_benefit_record_action(
            &None,
            &workspace,
            "window",
            "window-1",
            "close",
            "Window ended",
            "",
        )
        .is_some()
    );
    assert_eq!(
        plan_benefit_record_action(
            &None,
            &workspace,
            "dependent",
            "dependent-1",
            "verify",
            "Documents checked",
            "",
        ),
        None
    );
    assert!(
        plan_benefit_record_action(
            &None,
            &workspace,
            "dependent",
            "dependent-1",
            "reject",
            "Documents missing",
            "",
        )
        .is_some()
    );
    assert_eq!(
        plan_benefit_record_action(
            &None,
            &workspace,
            "election",
            "election-1",
            "submit",
            "Ready to submit",
            "",
        ),
        None
    );
}

fn org_person_item() -> OrgDraftItem {
    OrgDraftItem {
        kind: "person".to_owned(),
        id: "eng-1".to_owned(),
        parked: false,
        position_id: Some("pos-1".to_owned()),
        department_id: None,
        level_id: None,
        branch_id: None,
        manager_person_id: Some("person-9".to_owned()),
        reports_to_position_id: None,
        accept_recommended_leave: Some(true),
        supersede_legacy_case: None,
    }
}

fn org_position_item() -> OrgDraftItem {
    OrgDraftItem {
        kind: "position".to_owned(),
        id: "pos-1".to_owned(),
        parked: false,
        position_id: None,
        department_id: Some("dept-1".to_owned()),
        level_id: Some("level-1".to_owned()),
        branch_id: None,
        manager_person_id: None,
        reports_to_position_id: Some("pos-0".to_owned()),
        accept_recommended_leave: None,
        supersede_legacy_case: None,
    }
}

fn org_definition() -> OrgDraftDefinition {
    OrgDraftDefinition {
        items: vec![org_person_item(), org_position_item()],
        reason: "Reorg".to_owned(),
        effective_at: 1_893_456_000_000,
        timezone: "Asia/Bangkok".to_owned(),
        managers: [("pos-1".to_owned(), Some("person-9".to_owned()))]
            .into_iter()
            .collect(),
        leave: [("eng-1".to_owned(), true)].into_iter().collect(),
    }
}

fn org_draft(state: &str, version: i64) -> OrgDraft {
    OrgDraft {
        id: "org-draft-1".to_owned(),
        company_id: "co1".to_owned(),
        owner_id: "user-1".to_owned(),
        state: state.to_owned(),
        version,
        definition: org_definition(),
        base_snapshot: serde_json::Value::Object(Default::default()),
        created_at: 1000,
        updated_at: 2000,
    }
}

fn org_draft_json(state: &str, version: i64) -> String {
    format!(
        r#"{{"id":"org-draft-1","company_id":"co1","owner_id":"user-1","state":"{state}","version":{version},"definition":{{"items":[{{"kind":"person","id":"eng-1","parked":false,"positionId":"pos-1","managerPersonId":"person-9","acceptRecommendedLeave":true}},{{"kind":"position","id":"pos-1","parked":false,"departmentId":"dept-1","levelId":"level-1","reportsToPositionId":"pos-0"}}],"reason":"Reorg","effectiveAt":1893456000000,"timezone":"Asia/Bangkok","managers":{{"pos-1":"person-9"}},"leave":{{"eng-1":true}}}},"base_snapshot":{{}},"created_at":1000,"updated_at":2000}}"#
    )
}

fn org_view_body(state: &str, version: i64) -> String {
    format!(
        r#"{{"data":{{"draft":{},"requests":[{{"id":"req-1","item_keys":["person:eng-1"],"state":"scheduled","last_error":null,"change_id":"chg-1"}}],"recent":[{{"id":"org-draft-0","updated_at":900,"count":2}}]}}}}"#,
        org_draft_json(state, version)
    )
}

fn org_preview(token: &str, ready: bool, version: i64) -> OrgDraftPreview {
    OrgDraftPreview {
        stale_sources: Vec::new(),
        ready,
        token: token.to_owned(),
        version,
        diff: Vec::new(),
        blockers: if ready {
            Vec::new()
        } else {
            vec!["Nope".to_owned()]
        },
        legacy: Vec::new(),
        affected_people: Vec::new(),
        leave_impact: Vec::new(),
        policy_impact: erpx_people_product_ui::port::OrgDraftPolicyImpact {
            added: 0,
            removed: 0,
            retained: 0,
        },
    }
}

#[test]
fn http_get_org_draft_parse_and_shape() {
    let rec = Rec::new(200, &org_view_body("draft", 2));
    let port = http(rec.clone());
    let view = run(port.get_org_draft("cmd-key-1")).expect("view");
    let draft = view.draft.clone().expect("draft");
    assert_eq!(draft.id, "org-draft-1");
    assert_eq!(draft.state, "draft");
    assert_eq!(draft.version, 2);
    assert_eq!(draft.definition.items.len(), 2);
    assert_eq!(
        draft.definition.items[0].position_id.as_deref(),
        Some("pos-1")
    );
    assert_eq!(
        draft.definition.items[1].level_id.as_deref(),
        Some("level-1")
    );
    assert_eq!(view.requests.len(), 1);
    assert_eq!(view.requests[0].change_id.as_deref(), Some("chg-1"));
    assert_eq!(view.recent.len(), 1);
    assert_eq!(view.recent[0].count, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/drafts"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(posted_body(&calls[0]), serde_json::Value::Null);
    let rec = Rec::new(200, r#"{"data":{"draft":null,"requests":[],"recent":[]}}"#);
    let port = http(rec);
    let view = run(port.get_org_draft("cmd-key-1")).expect("empty view");
    assert!(view.draft.is_none());
}

#[test]
fn http_open_org_draft_shape() {
    let rec = Rec::new(200, &org_view_body("draft", 1));
    let port = http(rec.clone());
    let view = run(port.open_org_draft("cmd-key-2")).expect("opened");
    assert_eq!(view.draft.expect("draft").version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/drafts"
    );
    assert_eq!(posted_body(&calls[0]), serde_json::json!({}));
}

#[test]
fn http_get_org_draft_by_id_shape_and_mismatch() {
    let rec = Rec::new(200, &org_view_body("submitted", 3));
    let port = http(rec.clone());
    let view = run(port.get_org_draft_by_id("org-draft-1", "cmd-key-3")).expect("view");
    assert_eq!(view.draft.expect("draft").state, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/drafts/org-draft-1/preview"
    );
    assert!(!calls[0].1.contains("/continue"));
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-3"));
    assert_eq!(posted_body(&calls[0]), serde_json::Value::Null);
    let port = http(Rec::new(200, &org_view_body("submitted", 3)));
    let err = run(port.get_org_draft_by_id("org-draft-9", "cmd-key-3")).expect_err("mismatch");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, &org_view_body("draft", 1));
    let port = http(rec.clone());
    let err = run(port.get_org_draft_by_id("", "cmd-key-3")).expect_err("empty id");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_save_org_draft_shape_and_parse() {
    let body = format!(
        r#"{{"data":{{"draft":{},"requests":[]}}}}"#,
        org_draft_json("draft", 3)
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let req = OrgDraftSave {
        id: "org-draft-1".to_owned(),
        expected_version: 2,
        definition: org_definition(),
        action: "save".to_owned(),
    };
    let saved = run(port.save_org_draft(&req, "cmd-key-4")).expect("saved");
    assert_eq!(saved.draft.version, 3);
    assert_eq!(saved.draft.state, "draft");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/drafts/org-draft-1/save"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-4"));
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["expectedVersion"], 2);
    assert_eq!(sent["definition"]["reason"], "Reorg");
    assert_eq!(sent["definition"]["timezone"], "Asia/Bangkok");
    assert_eq!(sent["definition"]["items"][0]["positionId"], "pos-1");
    assert_eq!(sent["definition"]["items"][1]["departmentId"], "dept-1");
    assert_eq!(sent["definition"]["managers"]["pos-1"], "person-9");
    assert_eq!(sent["definition"]["leave"]["eng-1"], true);
    let body = format!(
        r#"{{"data":{{"draft":{},"requests":[]}}}}"#,
        org_draft_json("discarded", 3)
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let req = OrgDraftSave {
        action: "discard".to_owned(),
        ..req
    };
    let saved = run(port.save_org_draft(&req, "cmd-key-5")).expect("discarded");
    assert_eq!(saved.draft.state, "discarded");
    assert!(rec.calls()[0].1.ends_with("/discard"));
}

#[test]
fn http_preview_org_draft_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"staleSources":[],"ready":true,"token":"tok-1","version":2,"diff":[],"blockers":[],"legacy":[],"affectedPeople":[],"leaveImpact":[],"policyImpact":{"added":1,"removed":0,"retained":2}}}"#,
    );
    let port = http(rec.clone());
    let req = OrgDraftPreviewRequest {
        id: "org-draft-1".to_owned(),
        expected_version: 2,
    };
    let preview = run(port.preview_org_draft(&req, "cmd-key-6")).expect("preview");
    assert!(preview.ready);
    assert_eq!(preview.token, "tok-1");
    assert_eq!(preview.version, 2);
    assert_eq!(
        (
            preview.policy_impact.added,
            preview.policy_impact.removed,
            preview.policy_impact.retained
        ),
        (1, 0, 2)
    );
    let calls = rec.calls();
    assert!(
        calls[0]
            .1
            .ends_with("/people/organization/drafts/org-draft-1/preview")
    );
    assert_eq!(
        posted_body(&calls[0]),
        serde_json::json!({"expectedVersion": 2})
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"staleSources":["person:eng-1"],"ready":false,"token":"tok-2","version":2,"diff":[],"blockers":["Stale"],"legacy":[],"affectedPeople":[],"leaveImpact":[],"policyImpact":{"added":1,"removed":0,"retained":2}}}"#,
    ));
    let preview = run(port.preview_org_draft(&req, "cmd-key-6")).expect("blocked preview");
    assert!(!preview.ready);
    assert_eq!(preview.blockers, vec!["Stale".to_owned()]);
    let port = http(Rec::new(
        200,
        r#"{"data":{"staleSources":[],"ready":true,"token":"tok-1","version":9,"diff":[],"blockers":[],"legacy":[],"affectedPeople":[],"leaveImpact":[],"policyImpact":{"added":1,"removed":0,"retained":2}}}"#,
    ));
    let err = run(port.preview_org_draft(&req, "cmd-key-6")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn http_submit_org_draft_shape_and_replay() {
    let receipt = r#"{"data":{"id":"org-draft-1","version":3,"state":"submitted"}}"#;
    let rec = Rec::queued(vec![
        Ok((200, receipt.to_owned())),
        Ok((200, receipt.to_owned())),
    ]);
    let port = http(rec.clone());
    let req = OrgDraftSubmit {
        id: "org-draft-1".to_owned(),
        expected_version: 2,
        preview_token: "tok-1".to_owned(),
    };
    let first = run(port.submit_org_draft(&req, "cmd-key-7")).expect("submitted");
    let second = run(port.submit_org_draft(&req, "cmd-key-7")).expect("replayed");
    assert_eq!(first, second);
    assert_eq!(first.version, 3);
    assert_eq!(first.state, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[0]
            .1
            .ends_with("/people/organization/drafts/org-draft-1/submit")
    );
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-7"));
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["expectedVersion"], 2);
    assert_eq!(sent["previewToken"], "tok-1");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"org-draft-1","version":2,"state":"submitted"}}"#,
    ));
    let err = run(port.submit_org_draft(&req, "cmd-key-7")).expect_err("bad receipt version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn http_continue_org_draft_shape_and_parse() {
    let mut body = org_draft_json("draft", 2);
    body = body.replace("org-draft-1", "org-draft-2");
    let reply = format!(r#"{{"data":{{"draft":{},"requests":[]}}}}"#, body);
    let rec = Rec::new(200, &reply);
    let port = http(rec.clone());
    let req = OrgDraftContinue {
        id: "org-draft-1".to_owned(),
    };
    let saved = run(port.continue_org_draft(&req, "cmd-key-8")).expect("continued");
    assert_eq!(saved.draft.id, "org-draft-2");
    assert_eq!(saved.draft.state, "draft");
    let calls = rec.calls();
    assert!(
        calls[0]
            .1
            .ends_with("/people/organization/drafts/org-draft-1/continue")
    );
    assert_eq!(posted_body(&calls[0]), serde_json::json!({}));
}

fn org_save_req(definition: OrgDraftDefinition) -> OrgDraftSave {
    OrgDraftSave {
        id: "org-draft-1".to_owned(),
        expected_version: 2,
        definition,
        action: "save".to_owned(),
    }
}

#[test]
fn http_org_draft_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut bad_kind = org_definition();
    bad_kind.items[0].kind = "branch".to_owned();
    let mut dup = org_definition();
    dup.items.push(org_person_item());
    let mut branch_on_person = org_definition();
    branch_on_person.items[0].branch_id = Some("branch-1".to_owned());
    let mut long_reason = org_definition();
    long_reason.reason = "x".repeat(1001);
    let mut no_effective = org_definition();
    no_effective.effective_at = 0;
    let mut bad_zone = org_definition();
    bad_zone.timezone = "not a zone".to_owned();
    let mut many = org_definition();
    for index in 0..19 {
        let mut item = org_person_item();
        item.id = format!("eng-x{index}");
        many.items.push(item);
    }
    for definition in [
        bad_kind,
        dup,
        branch_on_person,
        long_reason,
        no_effective,
        bad_zone,
        many,
    ] {
        let err = run(port.save_org_draft(&org_save_req(definition), "cmd-key-9"))
            .expect_err("invalid definition");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    }
    let mut req = org_save_req(org_definition());
    req.action = "submit".to_owned();
    let err = run(port.save_org_draft(&req, "cmd-key-9")).expect_err("bad action");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    req = org_save_req(org_definition());
    req.expected_version = 0;
    let err = run(port.save_org_draft(&req, "cmd-key-9")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let err =
        run(port.save_org_draft(&org_save_req(org_definition()), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let submit = OrgDraftSubmit {
        id: "org-draft-1".to_owned(),
        expected_version: 2,
        preview_token: String::new(),
    };
    let err = run(port.submit_org_draft(&submit, "cmd-key-9")).expect_err("empty token");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    assert!(org_definition_ok(&org_definition()));
    assert_eq!(ORG_DRAFT_SAVE_ACTIONS, ["save", "discard", "rebase"]);
}

#[test]
fn http_org_draft_errors_map_honestly() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No."}}"#,
    ));
    assert_eq!(
        run(port.get_org_draft("cmd-key-1")).expect_err("forbidden"),
        PeopleError::Forbidden("No.".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_org_draft("cmd-key-1")).expect_err("missing"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"DRAFT_VERSION_CHANGED","message":"Reload."}}"#,
    ));
    let req = OrgDraftSave {
        id: "org-draft-1".to_owned(),
        expected_version: 2,
        definition: org_definition(),
        action: "save".to_owned(),
    };
    let err = run(port.save_org_draft(&req, "cmd-key-9")).expect_err("conflict");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let stale = format!(
        r#"{{"data":{{"draft":{},"requests":[]}}}}"#,
        org_draft_json("draft", 2)
    );
    let port = http(Rec::new(200, &stale));
    let err = run(port.save_org_draft(&req, "cmd-key-9")).expect_err("stale receipt");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_org_draft("cmd-key-1")).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let mock = Mock::sample();
    let err = run(mock.get_org_draft("cmd-key-1")).expect_err("default fail-closed");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn org_gate_and_plan_matrix() {
    let draft = org_draft("draft", 2);
    let submitted = org_draft("submitted", 3);
    let ready = org_preview("tok-1", true, 2);
    let blocked = org_preview("tok-1", false, 2);
    assert!(can_edit_org_draft(&draft));
    assert!(!can_edit_org_draft(&submitted));
    assert!(can_continue_org_draft(&submitted));
    assert!(!can_continue_org_draft(&draft));
    assert!(can_submit_org_draft(&draft, &ready));
    assert!(!can_submit_org_draft(&draft, &blocked));
    assert!(!can_submit_org_draft(&submitted, &ready));
    assert!(selected_org_draft(&draft, "org-draft-1"));
    assert!(!selected_org_draft(&draft, "org-draft-9"));
    let form = OrgDraftForm::default();
    let save = plan_org_draft_save(&None, &draft, &form, "save", "org-draft-1").expect("save plan");
    assert_eq!(save.req.expected_version, 2);
    let held = Some(save.clone());
    assert_eq!(
        plan_org_draft_save(&held, &draft, &form, "save", "org-draft-1"),
        Some(save.clone())
    );
    let edited = OrgDraftForm {
        reason: "Phase 2".to_owned(),
        timezone: "UTC".to_owned(),
    };
    let replanned =
        plan_org_draft_save(&held, &draft, &edited, "save", "org-draft-1").expect("edited plan");
    assert_ne!(replanned.key, save.key);
    assert_eq!(replanned.req.definition.reason, "Phase 2");
    assert_eq!(replanned.req.definition.timezone, "UTC");
    assert!(plan_org_draft_save(&None, &draft, &form, "submit", "org-draft-1").is_none());
    assert!(plan_org_draft_save(&None, &submitted, &form, "save", "org-draft-1").is_none());
    assert!(plan_org_draft_save(&None, &draft, &form, "save", "org-draft-9").is_none());
    let long_reason = OrgDraftForm {
        reason: "x".repeat(1001),
        timezone: String::new(),
    };
    assert!(!long_reason.ok());
    assert!(plan_org_draft_save(&None, &draft, &long_reason, "save", "org-draft-1").is_none());
    assert_eq!(
        plan_org_draft_preview(&draft, "org-draft-1"),
        Some(OrgDraftPreviewRequest {
            id: "org-draft-1".to_owned(),
            expected_version: 2,
        })
    );
    assert!(plan_org_draft_preview(&submitted, "org-draft-1").is_none());
    let submit = plan_org_draft_submit(&None, &draft, &ready, "org-draft-1").expect("submit plan");
    assert_eq!(submit.req.preview_token, "tok-1");
    assert_eq!(
        plan_org_draft_submit(&Some(submit.clone()), &draft, &ready, "org-draft-1"),
        Some(submit)
    );
    assert!(plan_org_draft_submit(&None, &draft, &blocked, "org-draft-1").is_none());
    let continued = plan_org_draft_continue(&None, &submitted, "org-draft-1").expect("continue");
    assert_eq!(
        plan_org_draft_continue(&Some(continued.clone()), &submitted, "org-draft-1"),
        Some(continued)
    );
    assert!(plan_org_draft_continue(&None, &draft, "org-draft-1").is_none());
    let opened = plan_org_open(&None).expect("open plan");
    assert_eq!(plan_org_open(&Some(opened.clone())), Some(opened));
    assert_eq!(org_preview_note(&ready), "Ready to submit.");
    assert_eq!(org_preview_note(&blocked), "Nope");
    let row = org_item_row(&org_person_item());
    assert_eq!(row.id, "person:eng-1");
    assert_eq!(org_item_rows(&draft).len(), 2);
    let legacy_item = OrgDraftItem {
        supersede_legacy_case: Some(OrgLegacyCase {
            id: "case-1".to_owned(),
            expected_version: 4,
        }),
        ..org_person_item()
    };
    assert!(org_item_row(&legacy_item).sub.contains("person"));
    let view = run(http(Rec::new(200, &org_view_body("draft", 2))).get_org_draft("cmd-key-1"))
        .expect("view");
    assert_eq!(org_request_row(&view.requests[0]).title, "scheduled");
    assert_eq!(org_recent_row(&view.recent[0]).sub, "2 items");
}

fn org_move_preview_json(ready: bool) -> String {
    let blockers = if ready {
        "[]"
    } else {
        r#"["A holder already has an open placement."]"#
    };
    format!(
        r#"{{"previewToken":"tok-move-1","expiresAt":1893456900000,"ready":{ready},"blockers":{blockers},"before":{{"branchId":"branch-1","departmentId":"dept-1","levelId":"level-1","managerPersonId":"person-9"}},"after":{{"branchId":"branch-1","departmentId":"dept-1","levelId":"level-2","managerPersonId":"person-9"}},"people":[{{"engagementId":"eng-1","personId":"person-1","name":"Ada Lovelace","before":{{"branchId":"branch-1","departmentId":"dept-1","levelId":"level-1","managerPersonId":"person-9"}},"after":{{"branchId":"branch-1","departmentId":"dept-1","levelId":"level-2","managerPersonId":"person-9"}},"leaveEffectiveFrom":"2026-02-01","leaveNote":"Leave follows the new level"}}],"policyChanges":{{"added":[{{"connectionId":"connection-1","gpoId":"gpo-1","userFilterGroupId":"group-1","computerTargetOuId":"ou-1","beforeSources":[{{"ruleId":"rule-1","kind":"gpo","id":"gpo-1"}}],"afterSources":[{{"ruleId":"rule-1","kind":"gpo","id":"gpo-1"}},{{"ruleId":"rule-2","kind":"gpo","id":"gpo-2"}}]}}],"removed":[],"retained":[]}},"affectedCount":1,"effectiveAt":1893456000000,"timezone":"Asia/Bangkok"}}"#
    )
}

fn org_move_record_json(status: &str, version: i64) -> String {
    format!(
        r#"{{"id":"position-move-1","company_id":"co1","position_id":"pos-1","status":"{status}","version":{version},"effective_at":1893456000000,"definition":{{"positionId":"pos-1","expectedVersion":3,"targetKind":"level","targetId":"level-2","effectiveAt":1893456000000,"timezone":"Asia/Bangkok","managerAssignments":[{{"engagementId":"eng-1","managerPersonId":"person-9"}},{{"engagementId":"eng-2","managerPersonId":null}}],"reason":"Promote the reviewed position"}},"preview":{},"created_by":"user-1","created_at":1000,"updated_at":2000,"applied_at":null,"last_error":null}}"#,
        org_move_preview_json(true)
    )
}

fn org_move_submit_req() -> OrgMoveSubmit {
    OrgMoveSubmit {
        input: org_move_input(),
        preview_token: "tok-move-1".to_owned(),
        expires_at: 1_893_456_900_000,
    }
}

#[test]
fn mock_org_move_list_then_record_selection() {
    let mock = Mock::sample();
    let moves = run(mock.list_org_moves()).expect("moves");
    assert_eq!(moves.len(), 2);
    let rows = org_move_rows(&moves);
    assert_eq!(rows[0].id, "position-move-1");
    assert_eq!(rows[0].title, "pos-1");
    assert_eq!(rows[0].sub, "scheduled · level · level-2");
    assert_eq!(rows[0].amount, "v1");
    assert_eq!(org_move_row(&moves[1]).sub, "applied · level · level-2");
    assert_eq!(
        org_move_statuses_of(&moves),
        vec!["applied".to_owned(), "scheduled".to_owned()]
    );
    let only = filter_org_moves(&moves, "pos-1", "scheduled");
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].id, "position-move-1");
    assert!(filter_org_moves(&moves, "gone", "").is_empty());
    let found = run(mock.get_org_move("position-move-2")).expect("move read");
    assert_eq!(found.map(|m| m.status), Some("applied".to_owned()));
    assert!(selected_org_move(&moves[0], "position-move-1"));
    assert!(!selected_org_move(&moves[0], "position-move-9"));
    let absent = run(mock.get_org_move("gone")).expect("missing read");
    assert_eq!(absent, None);
    let mut denied = Mock::sample();
    denied.fail = Some(PeopleError::Unauthorized);
    assert_eq!(
        run(denied.list_org_moves()).expect_err("denied list"),
        PeopleError::Unauthorized
    );
}

#[test]
fn http_list_org_moves_parse_and_shape() {
    let body = format!(
        r#"{{"data":[{}],"context":{{}}}}"#,
        org_move_record_json("scheduled", 1)
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let moves = run(port.list_org_moves()).expect("moves");
    assert_eq!(moves.len(), 1);
    let found = &moves[0];
    assert_eq!(found.id, "position-move-1");
    assert_eq!(found.company_id, "co1");
    assert_eq!(found.status, "scheduled");
    assert_eq!(found.version, 1);
    assert_eq!(found.definition.target_kind, "level");
    assert_eq!(found.definition.target_id, "level-2");
    assert_eq!(found.definition.expected_version, 3);
    assert_eq!(found.definition.reports_to_position_id, None);
    assert_eq!(found.definition.manager_assignments.len(), 2);
    assert_eq!(
        found.definition.manager_assignments[1].manager_person_id,
        None
    );
    assert_eq!(found.preview.preview_token, "tok-move-1");
    assert_eq!(found.preview.affected_count, 1);
    assert_eq!(found.preview.people[0].name, "Ada Lovelace");
    assert_eq!(
        found.preview.people[0].before.level_id.as_deref(),
        Some("level-1")
    );
    assert_eq!(found.preview.policy_changes.added.len(), 1);
    assert_eq!(found.preview.policy_changes.added[0].gpo_id, "gpo-1");
    assert_eq!(found.preview.policy_changes.added[0].after_sources.len(), 2);
    assert_eq!(found.created_by, "user-1");
    assert_eq!(found.applied_at, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/position-moves"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), None);
    let port = http(Rec::new(200, r#"{"data":[]}"#));
    assert!(run(port.list_org_moves()).expect("empty moves").is_empty());
}

#[test]
fn http_get_org_move_parse_shape_and_mismatch() {
    let body = format!(r#"{{"data":[{}]}}"#, org_move_record_json("scheduled", 1));
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let found = run(port.get_org_move("position-move-1"))
        .expect("move read")
        .expect("move present");
    assert_eq!(found, sample_org_move("scheduled", 1));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/position-moves/position-move-1"
    );
    assert_eq!(calls[0].0, "GET");
    let port = http(Rec::new(200, &body));
    let err = run(port.get_org_move("position-move-9")).expect_err("mismatch");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::new(200, r#"{"data":[]}"#));
    assert_eq!(
        run(port.get_org_move("position-move-1")).expect("empty detail"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"POSITION_MOVE_NOT_FOUND","message":"Position move not found."}}"#,
    ));
    assert_eq!(
        run(port.get_org_move("position-move-1")).expect("coded missing"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_org_move("position-move-1")).expect_err("generic missing"),
        PeopleError::NotFound
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_org_move("")).expect_err("empty id");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_preview_org_move_shape_and_parse() {
    let body = format!(r#"{{"data":{}}}"#, org_move_preview_json(true));
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let preview = run(port.preview_org_move(&org_move_input())).expect("preview");
    assert_eq!(preview, org_move_preview("tok-move-1", true));
    assert!(preview.ready);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/position-moves/preview"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), None);
    assert_eq!(
        header_on(&calls[0], "content-type"),
        Some("application/json")
    );
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["positionId"], "pos-1");
    assert_eq!(sent["expectedVersion"], 3);
    assert_eq!(sent["targetKind"], "level");
    assert_eq!(sent["targetId"], "level-2");
    assert_eq!(sent["effectiveAt"], 1_893_456_000_000i64);
    assert_eq!(sent["timezone"], "Asia/Bangkok");
    assert_eq!(sent["reason"], "Promote the reviewed position");
    assert_eq!(sent["managerAssignments"][0]["engagementId"], "eng-1");
    assert_eq!(sent["managerAssignments"][0]["managerPersonId"], "person-9");
    assert_eq!(
        sent["managerAssignments"][1]["managerPersonId"],
        serde_json::Value::Null
    );
    assert!(sent.get("reportsToPositionId").is_none());
    assert!(sent.get("previewToken").is_none());
    let blocked_body = format!(r#"{{"data":{}}}"#, org_move_preview_json(false));
    let port = http(Rec::new(200, &blocked_body));
    let blocked = run(port.preview_org_move(&org_move_input())).expect("blocked preview");
    assert!(!blocked.ready);
    assert_eq!(
        blocked.blockers,
        vec!["A holder already has an open placement.".to_owned()]
    );
    let stale = org_move_preview_json(true).replace("1893456000000", "1893456000001");
    let port = http(Rec::new(200, &format!(r#"{{"data":{stale}}}"#)));
    let err = run(port.preview_org_move(&org_move_input())).expect_err("stale preview");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let ready_with_blocker =
        org_move_preview_json(true).replace(r#""blockers":[]"#, r#""blockers":["Nope"]"#);
    let port = http(Rec::new(
        200,
        &format!(r#"{{"data":{ready_with_blocker}}}"#),
    ));
    let err = run(port.preview_org_move(&org_move_input())).expect_err("ready mismatch");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn http_submit_org_move_shape_replay_and_parse() {
    let receipt = r#"{"data":{"id":"position-move-cmd-key-1","version":1,"status":"scheduled","effectiveAt":1893456000000},"context":{}}"#;
    let rec = Rec::queued(vec![
        Ok((200, receipt.to_owned())),
        Ok((200, receipt.to_owned())),
    ]);
    let port = http(rec.clone());
    let mut req = org_move_submit_req();
    req.input.reports_to_position_id = Some(Some("pos-0".to_owned()));
    let first = run(port.submit_org_move(&req, "cmd-key-1")).expect("submitted");
    assert_eq!(first.id, "position-move-cmd-key-1");
    assert_eq!(first.version, 1);
    assert_eq!(first.status, "scheduled");
    assert_eq!(first.effective_at, 1_893_456_000_000);
    let second = run(port.submit_org_move(&req, "cmd-key-1")).expect("replayed");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/position-moves/submit"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-1"));
    assert_eq!(calls[0].0, calls[1].0);
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["positionId"], "pos-1");
    assert_eq!(sent["expectedVersion"], 3);
    assert_eq!(sent["previewToken"], "tok-move-1");
    assert_eq!(sent["expiresAt"], 1_893_456_900_000i64);
    assert_eq!(sent["reportsToPositionId"], "pos-0");
    assert_eq!(
        sent["managerAssignments"]
            .as_array()
            .expect("assignments")
            .len(),
        2
    );
    for body in [
        r#"{"data":{"id":"position-move-other","version":1,"status":"scheduled","effectiveAt":1893456000000}}"#,
        r#"{"data":{"id":"position-move-cmd-key-1","version":2,"status":"scheduled","effectiveAt":1893456000000}}"#,
        r#"{"data":{"id":"position-move-cmd-key-1","version":1,"status":"applied","effectiveAt":1893456000000}}"#,
        r#"{"data":{"id":"position-move-cmd-key-1","version":1,"status":"scheduled","effectiveAt":1893456000001}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.submit_org_move(&req, "cmd-key-1")).expect_err("bad receipt");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_cancel_org_move_shape_replay_and_parse() {
    let receipt = r#"{"data":{"id":"position-move-1","version":2,"status":"cancelled"}}"#;
    let rec = Rec::queued(vec![
        Ok((200, receipt.to_owned())),
        Ok((200, receipt.to_owned())),
    ]);
    let port = http(rec.clone());
    let req = OrgMoveCancel {
        id: "position-move-1".to_owned(),
        expected_version: 1,
    };
    let first = run(port.cancel_org_move(&req, "cmd-key-2")).expect("cancelled");
    assert_eq!(first.id, "position-move-1");
    assert_eq!(first.version, 2);
    assert_eq!(first.status, "cancelled");
    let second = run(port.cancel_org_move(&req, "cmd-key-2")).expect("replayed");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/position-moves/position-move-1/cancel"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-2"));
    assert_eq!(header_on(&calls[1], "idempotency-key"), Some("cmd-key-2"));
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(
        posted_body(&calls[0]),
        serde_json::json!({"expectedVersion": 1})
    );
    for body in [
        r#"{"data":{"id":"position-move-2","version":2,"status":"cancelled"}}"#,
        r#"{"data":{"id":"position-move-1","version":1,"status":"cancelled"}}"#,
        r#"{"data":{"id":"position-move-1","version":2,"status":"scheduled"}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.cancel_org_move(&req, "cmd-key-2")).expect_err("bad receipt");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_org_move_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut bad_cases: Vec<OrgMoveInput> = Vec::new();
    let mut bad_kind = org_move_input();
    bad_kind.target_kind = "branch".to_owned();
    bad_cases.push(bad_kind);
    let mut no_version = org_move_input();
    no_version.expected_version = 0;
    bad_cases.push(no_version);
    let mut no_effective = org_move_input();
    no_effective.effective_at = 0;
    bad_cases.push(no_effective);
    let mut bad_zone = org_move_input();
    bad_zone.timezone = "not a zone".to_owned();
    bad_cases.push(bad_zone);
    let mut short_reason = org_move_input();
    short_reason.reason = "No".to_owned();
    bad_cases.push(short_reason);
    let mut no_position = org_move_input();
    no_position.position_id = String::new();
    bad_cases.push(no_position);
    let mut dup_managers = org_move_input();
    dup_managers.manager_assignments.push(OrgMoveManager {
        engagement_id: "eng-1".to_owned(),
        manager_person_id: None,
    });
    bad_cases.push(dup_managers);
    let mut clear_reports = org_move_input();
    clear_reports.reports_to_position_id = Some(Some(String::new()));
    bad_cases.push(clear_reports);
    for bad_req in bad_cases {
        let err = run(port.preview_org_move(&bad_req)).expect_err("invalid preview");
        assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    }
    let mut no_token = org_move_submit_req();
    no_token.preview_token = String::new();
    let err = run(port.submit_org_move(&no_token, "cmd-key-3")).expect_err("empty token");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let mut no_expiry = org_move_submit_req();
    no_expiry.expires_at = 0;
    let err = run(port.submit_org_move(&no_expiry, "cmd-key-3")).expect_err("no expiry");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let err = run(port.submit_org_move(&org_move_submit_req(), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let stale_cancel = OrgMoveCancel {
        id: "position-move-1".to_owned(),
        expected_version: 0,
    };
    let err = run(port.cancel_org_move(&stale_cancel, "cmd-key-3")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let no_id_cancel = OrgMoveCancel {
        id: String::new(),
        expected_version: 1,
    };
    let err = run(port.cancel_org_move(&no_id_cancel, "cmd-key-3")).expect_err("no id");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    assert_eq!(ORG_MOVE_TARGET_KINDS, ["department", "level"]);
    assert_eq!(
        ORG_MOVE_STATUSES,
        ["scheduled", "cancelled", "applied", "needs_review"]
    );
}

#[test]
fn http_org_move_errors_map_honestly() {
    for (status, want) in [
        (401, PeopleError::Unauthorized),
        (403, PeopleError::Forbidden("No access".to_owned())),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.list_org_moves()).expect_err("denied list"),
            want.clone()
        );
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.preview_org_move(&org_move_input())).expect_err("denied preview"),
            want.clone()
        );
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        assert_eq!(
            run(port.submit_org_move(&org_move_submit_req(), "cmd-key-4"))
                .expect_err("denied submit"),
            want.clone()
        );
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ));
        let cancel = OrgMoveCancel {
            id: "position-move-1".to_owned(),
            expected_version: 1,
        };
        assert_eq!(
            run(port.cancel_org_move(&cancel, "cmd-key-4")).expect_err("denied cancel"),
            want
        );
    }
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"POSITION_MOVE_CHANGED","message":"Preview again."}}"#,
    ));
    let err = run(port.submit_org_move(&org_move_submit_req(), "cmd-key-4"))
        .expect_err("conflict submit");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"POSITION_MOVE_LOCKED","message":"Too late."}}"#,
    ));
    let cancel = OrgMoveCancel {
        id: "position-move-1".to_owned(),
        expected_version: 1,
    };
    let err = run(port.cancel_org_move(&cancel, "cmd-key-4")).expect_err("locked cancel");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"VALIDATION_FAILED","message":"Provide a complete position move request."}}"#,
    ));
    assert_eq!(
        run(port.preview_org_move(&org_move_input())).expect_err("server validation"),
        PeopleError::Invalid("Provide a complete position move request.".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_org_moves()).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let bad_status = format!(r#"{{"data":[{}]}}"#, org_move_record_json("bogus", 1));
    let port = http(Rec::new(200, &bad_status));
    let err = run(port.list_org_moves()).expect_err("bad status");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let mock = Mock::sample();
    let err = run(mock.preview_org_move(&org_move_input())).expect_err("default fail-closed");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let err = run(mock.submit_org_move(&org_move_submit_req(), "cmd-key-4"))
        .expect_err("default fail-closed submit");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

fn org_move_form() -> OrgMoveForm {
    OrgMoveForm {
        position_id: "pos-1".to_owned(),
        expected_version: "3".to_owned(),
        target_kind: "level".to_owned(),
        target_id: "level-2".to_owned(),
        effective_at: "1893456000000".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        reports_to_position_id: String::new(),
        manager_assignments: "eng-1:person-9; eng-2:".to_owned(),
        reason: "Promote the reviewed position".to_owned(),
    }
}

#[test]
fn org_move_gate_and_plan_matrix() {
    let scheduled = sample_org_move("scheduled", 1);
    let applied = sample_org_move("applied", 2);
    let cancelled = sample_org_move("cancelled", 2);
    assert!(can_cancel_org_move(&scheduled));
    assert!(!can_cancel_org_move(&applied));
    assert!(!can_cancel_org_move(&cancelled));
    let input = org_move_input();
    let ready = org_move_preview("tok-move-1", true);
    let blocked = org_move_preview("tok-move-1", false);
    assert!(can_submit_org_move(&input, &ready));
    assert!(!can_submit_org_move(&input, &blocked));
    let mut stale = ready.clone();
    stale.effective_at += 1;
    assert!(!can_submit_org_move(&input, &stale));
    let mut wrong_zone = ready.clone();
    wrong_zone.timezone = "UTC".to_owned();
    assert!(!can_submit_org_move(&input, &wrong_zone));
    let form = org_move_form();
    assert!(form.ok());
    assert_eq!(plan_org_move_preview(&form), Some(input.clone()));
    assert_eq!(
        form.request().manager_assignments[1].manager_person_id,
        None
    );
    assert_eq!(form.request().reports_to_position_id, None);
    let mut no_colon = org_move_form();
    no_colon.manager_assignments = "eng-1".to_owned();
    assert!(!no_colon.ok());
    assert_eq!(plan_org_move_preview(&no_colon), None);
    let mut dup_managers = org_move_form();
    dup_managers.manager_assignments = "eng-1:person-9; eng-1:person-8".to_owned();
    assert!(!dup_managers.ok());
    let mut bad_version = org_move_form();
    bad_version.expected_version = "three".to_owned();
    assert!(!bad_version.ok());
    let mut bad_kind = org_move_form();
    bad_kind.target_kind = "branch".to_owned();
    assert!(!bad_kind.ok());
    let mut reports = org_move_form();
    reports.reports_to_position_id = "pos-0".to_owned();
    assert_eq!(
        reports.request().reports_to_position_id,
        Some(Some("pos-0".to_owned()))
    );
    let submit = plan_org_move_submit(&None, &input, &ready).expect("submit plan");
    assert_eq!(submit.req.preview_token, "tok-move-1");
    assert_eq!(submit.req.expires_at, ready.expires_at);
    assert_eq!(
        plan_org_move_submit(&Some(submit.clone()), &input, &ready),
        Some(submit.clone())
    );
    let other_preview = org_move_preview("tok-move-2", true);
    let replanned = plan_org_move_submit(&Some(submit.clone()), &input, &other_preview)
        .expect("changed preview plan");
    assert_ne!(replanned.key, submit.key);
    assert!(plan_org_move_submit(&None, &input, &blocked).is_none());
    assert!(plan_org_move_submit(&None, &input, &stale).is_none());
    let cancel = plan_org_move_cancel(&None, &scheduled, "position-move-1").expect("cancel plan");
    assert_eq!(cancel.req.expected_version, 1);
    assert_eq!(
        plan_org_move_cancel(&Some(cancel.clone()), &scheduled, "position-move-1"),
        Some(cancel.clone())
    );
    let moved_on = sample_org_move("scheduled", 2);
    let replanned_cancel =
        plan_org_move_cancel(&Some(cancel.clone()), &moved_on, "position-move-1")
            .expect("changed cancel plan");
    assert_ne!(replanned_cancel.key, cancel.key);
    assert_eq!(replanned_cancel.req.expected_version, 2);
    assert!(plan_org_move_cancel(&None, &applied, "position-move-1").is_none());
    assert!(plan_org_move_cancel(&None, &scheduled, "position-move-9").is_none());
    assert_eq!(org_move_preview_note(&ready), "Ready to submit.");
    assert_eq!(
        org_move_preview_note(&blocked),
        "A holder already has an open placement."
    );
}

#[test]
fn http_org_move_result_unknown_lock_reuses_key() {
    let form = org_move_form();
    let input = plan_org_move_preview(&form).expect("preview plan");
    let preview = org_move_preview("tok-move-1", true);
    let draft = plan_org_move_submit(&None, &input, &preview).expect("submit draft");
    let down_rec = Rec::down("connection refused");
    let down_port = http(down_rec.clone());
    let err = run(down_port.submit_org_move(&draft.req, &draft.key)).expect_err("result unknown");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    assert_eq!(down_rec.calls().len(), 1);
    assert_eq!(
        header_on(&down_rec.calls()[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    let held = Some(draft.clone());
    assert_eq!(
        plan_org_move_submit(&held, &input, &preview),
        Some(draft.clone())
    );
    let receipt = format!(
        r#"{{"data":{{"id":"position-move-{}","version":1,"status":"scheduled","effectiveAt":1893456000000}}}}"#,
        draft.key
    );
    let rec = Rec::new(200, &receipt);
    let port = http(rec.clone());
    let submitted = run(port.submit_org_move(&draft.req, &draft.key)).expect("retried submit");
    assert_eq!(submitted.id, format!("position-move-{}", draft.key));
    assert_eq!(
        header_on(&rec.calls()[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    let cancel_draft =
        plan_org_move_cancel(&None, &sample_org_move("scheduled", 1), "position-move-1")
            .expect("cancel draft");
    let down_port = http(Rec::down("connection refused"));
    let err = run(down_port.cancel_org_move(&cancel_draft.req, &cancel_draft.key))
        .expect_err("cancel unknown");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    assert_eq!(
        plan_org_move_cancel(
            &Some(cancel_draft.clone()),
            &sample_org_move("scheduled", 1),
            "position-move-1",
        ),
        Some(cancel_draft)
    );
}

fn sample_roster_week(state: &str) -> RosterWeek {
    RosterWeek {
        id: "wk-1".to_owned(),
        branch_id: Some("br-1".to_owned()),
        department_id: "dept-1".to_owned(),
        week_start: "2026-11-23".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        state: state.to_owned(),
        version: 3,
        published_by: if state == "published" {
            Some("mgr-1".to_owned())
        } else {
            None
        },
    }
}

fn sample_roster_shift(state: &str) -> RosterShift {
    RosterShift {
        id: "s-1".to_owned(),
        week_id: "wk-1".to_owned(),
        template_id: Some("t-1".to_owned()),
        name: "Morning".to_owned(),
        local_date: "2026-11-23".to_owned(),
        start_time: "08:00".to_owned(),
        end_time: "16:00".to_owned(),
        starts_at: 1000,
        ends_at: 2000,
        capacity: 2,
        state: state.to_owned(),
        version: 2,
    }
}

fn sample_roster_request() -> RosterRequest {
    RosterRequest {
        id: "rq-1".to_owned(),
        department_id: "dept-1".to_owned(),
        kind: "swap".to_owned(),
        requester_person_id: "p-1".to_owned(),
        requester_name: "Anan".to_owned(),
        coworker_person_id: Some("p-2".to_owned()),
        coworker_name: Some("Bua".to_owned()),
        source_assignment_id: Some("a-1".to_owned()),
        source_version: Some(1),
        target_shift_id: "s-2".to_owned(),
        target_assignment_id: Some("a-2".to_owned()),
        target_version: Some(1),
        state: "pending_coworker".to_owned(),
        reason: "Please swap with me".to_owned(),
        decision_note: String::new(),
        version: 1,
        permitted_actions: vec!["accept".to_owned(), "reject".to_owned()],
    }
}

fn sample_roster_data(
    week_state: &str,
    can_manage: bool,
    self_required: bool,
    purchase: Option<RosterPurchase>,
) -> RosterData {
    RosterData {
        as_of: 1000,
        departments: vec![],
        department_id: Some("dept-1".to_owned()),
        week_start: "2026-11-23".to_owned(),
        week: Some(sample_roster_week(week_state)),
        weeks: vec![sample_roster_week(week_state)],
        templates: vec![],
        shifts: vec![sample_roster_shift("active")],
        assignments: vec![RosterAssignment {
            id: "a-1".to_owned(),
            shift_id: "s-1".to_owned(),
            person_id: "p-1".to_owned(),
            person_name: "Anan".to_owned(),
            engagement_id: "eng-1".to_owned(),
            state: "assigned".to_owned(),
            version: 1,
        }],
        requests: vec![sample_roster_request()],
        people: vec![],
        history: vec![],
        conflicts: vec![],
        coverage_gaps: vec![],
        self_person_id: if self_required {
            Some("p-1".to_owned())
        } else {
            None
        },
        self_roster_required: self_required,
        can_manage,
        can_approve: true,
        purchase,
    }
}

fn roster_body() -> String {
    serde_json::json!({
        "data": {
            "asOf": 1000,
            "departments": [{"id": "dept-1", "name": "Operations", "branch_id": "br-1", "branch_name": "Bangkok"}],
            "departmentId": "dept-1",
            "weekStart": "2026-11-23",
            "week": {"id": "wk-1", "company_id": "co-1", "branch_id": "br-1", "department_id": "dept-1", "week_start": "2026-11-23", "timezone": "Asia/Bangkok", "state": "draft", "version": 3, "published_by": null, "created_by": "mgr-1", "created_at": 1, "updated_at": 2},
            "weeks": [{"id": "wk-1", "company_id": "co-1", "branch_id": "br-1", "department_id": "dept-1", "week_start": "2026-11-23", "timezone": "Asia/Bangkok", "state": "draft", "version": 3, "published_by": null}],
            "templates": [{"id": "t-1", "company_id": "co-1", "department_id": "dept-1", "name": "Morning", "start_time": "08:00", "end_time": "16:00", "capacity": 2, "active": true, "version": 1, "created_by": "mgr-1", "updated_at": 1}],
            "shifts": [{"id": "s-1", "week_id": "wk-1", "template_id": "t-1", "name": "Morning", "local_date": "2026-11-23", "start_time": "08:00", "end_time": "16:00", "starts_at": 1000, "ends_at": 2000, "capacity": 2, "state": "active", "version": 2}],
            "assignments": [{"id": "a-1", "shift_id": "s-1", "person_id": "p-1", "engagement_id": "eng-1", "state": "assigned", "version": 1, "person_name": "Anan"}],
            "requests": [{"id": "rq-1", "company_id": "co-1", "department_id": "dept-1", "kind": "swap", "requester_person_id": "p-1", "coworker_person_id": "p-2", "source_assignment_id": "a-1", "source_version": 1, "target_shift_id": "s-2", "target_assignment_id": "a-2", "target_version": 1, "state": "pending_coworker", "reason": "Please swap with me", "decision_note": "", "version": 1, "created_by": "p-1", "created_at": 1, "updated_at": 1, "requester_name": "Anan", "coworker_name": "Bua", "permittedActions": ["accept", "reject"]}],
            "people": [{"person_id": "p-1", "legal_name": "Anan", "engagement_id": "eng-1"}],
            "history": [{"id": "h-1", "record_id": "wk-1", "action": "week.create", "reason": "", "created_at": 100, "actor_name": "Mgr"}],
            "conflicts": [{"shiftId": "s-1", "message": "Required headcount is exceeded."}],
            "coverageGaps": [{"person_id": "p-2", "legal_name": "Bua", "engagement_id": "eng-2", "week_start": "2026-11-30"}],
            "selfPersonId": "p-1",
            "selfRosterRequired": true,
            "canManage": true,
            "canApprove": true,
            "purchase": {"newWork": true, "settleExisting": true, "history": true, "revision": "r1"}
        }
    })
    .to_string()
}

fn roster_template_req() -> RosterCommand {
    RosterCommand {
        action: "template.save".to_owned(),
        department_id: Some("dept-1".to_owned()),
        name: Some(" Morning ".to_owned()),
        start_time: Some("08:00".to_owned()),
        end_time: Some("16:00".to_owned()),
        capacity: Some(3),
        active: Some(true),
        ..RosterCommand::default()
    }
}

fn roster_template_form() -> RosterTemplateForm {
    RosterTemplateForm {
        department_id: "dept-1".to_owned(),
        name: "Morning".to_owned(),
        start_time: "08:00".to_owned(),
        end_time: "16:00".to_owned(),
        capacity: "2".to_owned(),
        ..RosterTemplateForm::new()
    }
}

fn roster_week_form() -> RosterWeekForm {
    RosterWeekForm {
        department_id: "dept-1".to_owned(),
        week_start: "2026-11-30".to_owned(),
        ..RosterWeekForm::new()
    }
}

fn roster_shift_form() -> RosterShiftForm {
    RosterShiftForm {
        week_id: "wk-1".to_owned(),
        expected_version: "3".to_owned(),
        template_id: "t-1".to_owned(),
        date: "2026-11-23".to_owned(),
        name: "Morning".to_owned(),
        start_time: "08:00".to_owned(),
        end_time: "16:00".to_owned(),
        capacity: "2".to_owned(),
        person_ids: "p-1".to_owned(),
        ..RosterShiftForm::default()
    }
}

fn roster_request_form() -> RosterRequestForm {
    RosterRequestForm {
        kind: "swap".to_owned(),
        source_assignment_id: "a-1".to_owned(),
        target_shift_id: "s-2".to_owned(),
        target_assignment_id: "a-2".to_owned(),
        reason: "Please swap with me".to_owned(),
        ..RosterRequestForm::default()
    }
}

#[test]
fn http_get_roster_parse_and_shape() {
    let rec = Rec::queued(vec![Ok((200, roster_body())), Ok((200, roster_body()))]);
    let port = http(rec.clone());
    let data = run(port.get_roster("dept-1", "2026-11-23")).expect("roster");
    assert_eq!(data.department_id.as_deref(), Some("dept-1"));
    assert_eq!(data.week_start, "2026-11-23");
    assert_eq!(data.departments.len(), 1);
    assert_eq!(data.departments[0].name, "Operations");
    assert_eq!(data.departments[0].branch_name.as_deref(), Some("Bangkok"));
    let week = data.week.expect("selected week");
    assert_eq!(week.id, "wk-1");
    assert_eq!(week.state, "draft");
    assert_eq!(week.version, 3);
    assert_eq!(week.published_by, None);
    assert_eq!(data.weeks.len(), 1);
    assert_eq!(data.templates.len(), 1);
    assert_eq!(data.templates[0].start_time, "08:00");
    assert_eq!(data.shifts.len(), 1);
    assert_eq!(data.shifts[0].local_date, "2026-11-23");
    assert_eq!(data.shifts[0].starts_at, 1000);
    assert_eq!(data.assignments.len(), 1);
    assert_eq!(data.assignments[0].person_name, "Anan");
    assert_eq!(data.requests.len(), 1);
    assert_eq!(data.requests[0].permitted_actions, vec!["accept", "reject"]);
    assert_eq!(data.requests[0].source_version, Some(1));
    assert_eq!(data.people.len(), 1);
    assert_eq!(data.people[0].legal_name, "Anan");
    assert_eq!(data.history.len(), 1);
    assert_eq!(data.history[0].actor_name, "Mgr");
    assert_eq!(data.conflicts.len(), 1);
    assert_eq!(data.conflicts[0].shift_id.as_deref(), Some("s-1"));
    assert_eq!(data.coverage_gaps.len(), 1);
    assert_eq!(data.coverage_gaps[0].week_start, "2026-11-30");
    assert_eq!(data.self_person_id.as_deref(), Some("p-1"));
    assert!(data.self_roster_required);
    assert!(data.can_manage);
    assert!(data.can_approve);
    let purchase = data.purchase.expect("purchase");
    assert!(purchase.new_work);
    assert!(purchase.settle_existing);
    assert_eq!(purchase.revision, "r1");
    let defaulted = run(port.get_roster("", "")).expect("default roster");
    assert_eq!(defaulted.week_start, "2026-11-23");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/roster?department=dept-1&week=2026-11-23"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/roster"
    );
}

#[test]
fn http_get_roster_validation_stays_local() {
    assert!(valid_monday("2026-11-23"));
    assert!(!valid_monday("2026-11-24"));
    assert!(!valid_monday("2026-02-30"));
    assert!(clock_ok("08:00"));
    assert!(!clock_ok("24:00"));
    assert!(!clock_ok("8:00"));
    let rec = Rec::new(200, &roster_body());
    let port = http(rec.clone());
    for (department, week) in [
        ("bad id", ""),
        ("dept-1", "2026-11-24"),
        ("", "2026-02-30"),
        ("dept/1", "2026-11-23"),
    ] {
        let err = run(port.get_roster(department, week)).expect_err("invalid stays local");
        assert!(
            matches!(err, PeopleError::Invalid(_)),
            "gave {err:?} for {department} {week}"
        );
    }
    assert_eq!(rec.calls().len(), 0);
}

#[test]
fn http_roster_errors_map_honestly() {
    for (status, want) in [
        (401, "unauthorized"),
        (403, "forbidden"),
        (404, "notfound"),
    ] {
        let body = r#"{"error":{"code":"ROSTER_SCOPE","message":"no"}}"#;
        let port = http(Rec::new(status, body));
        let err = run(port.get_roster("dept-1", "")).expect_err("error maps");
        match want {
            "unauthorized" => assert!(matches!(err, PeopleError::Unauthorized), "gave {err:?}"),
            "forbidden" => assert_eq!(err, PeopleError::Forbidden("no".to_owned())),
            _ => assert!(matches!(err, PeopleError::NotFound), "gave {err:?}"),
        }
    }
    let invalid_port = http(Rec::new(
        422,
        r#"{"error":{"code":"ROSTER_WEEK","message":"Choose a valid Monday."}}"#,
    ));
    let err = run(invalid_port.get_roster("dept-1", "2026-11-23")).expect_err("422 invalid");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let down = http(Rec::down("connection refused"));
    let err = run(down.get_roster("", "")).expect_err("transport down");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    for body in [
        r#"{"data":{"asOf":"soon"}}"#,
        r#"{"data":[]}"#,
        r#"{"data":{"asOf":1,"weekStart":"2026-11-23","week":{"id":"wk-1","department_id":"dept-1","week_start":"2026-11-23","timezone":"Asia/Bangkok","state":"bogus","version":1},"selfRosterRequired":false,"canManage":false,"canApprove":false}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_roster("", "")).expect_err("malformed roster");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "gave {err:?} for {body}"
        );
    }
}

#[test]
fn http_get_roster_wrong_scope_fails_closed() {
    fn scoped_body(department_id: &str, week_start: &str) -> String {
        let mut body: serde_json::Value =
            serde_json::from_str(&roster_body()).expect("roster body parses");
        body["data"]["departmentId"] = serde_json::json!(department_id);
        body["data"]["weekStart"] = serde_json::json!(week_start);
        body["data"]["departments"][0]["id"] = serde_json::json!(department_id);
        body["data"]["week"]["department_id"] = serde_json::json!(department_id);
        body["data"]["week"]["week_start"] = serde_json::json!(week_start);
        body["data"]["weeks"][0]["department_id"] = serde_json::json!(department_id);
        body["data"]["weeks"][0]["week_start"] = serde_json::json!(week_start);
        body["data"]["templates"][0]["department_id"] = serde_json::json!(department_id);
        body["data"]["requests"][0]["department_id"] = serde_json::json!(department_id);
        body["data"]["shifts"][0]["local_date"] = serde_json::json!(week_start);
        body.to_string()
    }
    let port = http(Rec::new(200, &scoped_body("dept-1", "2026-11-23")));
    let data = run(port.get_roster("dept-1", "2026-11-23")).expect("matching roster scope");
    let week_id = data.week.as_ref().expect("selected week").id.clone();
    let rows = roster_shift_rows(&shifts_of_week(&data, &week_id), &data.assignments);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Morning");
    assert_eq!(rows[0].amount, "1/2");
    assert!(rows[0].sub.contains("Anan"));
    for (department_id, week_start, department, week) in [
        ("dept-2", "2026-11-23", "dept-1", "2026-11-23"),
        ("dept-1", "2026-11-30", "dept-1", "2026-11-23"),
        ("dept-2", "2026-11-23", "dept-1", ""),
    ] {
        let port = http(Rec::new(200, &scoped_body(department_id, week_start)));
        let err = run(port.get_roster(department, week))
            .expect_err("wrong-scope roster must fail closed");
        assert_eq!(
            err,
            PeopleError::Unavailable("roster scope mismatch".into())
        );
    }
}

#[test]
fn http_get_posting_prerequisites_scope_pinned() {
    fn view_body(selection: &str) -> String {
        format!(
            r#"{{"data":{{"companyId":"co1","available":true,"contextKey":null,"selection":{selection},"groups":[],"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":null}}}}"#
        )
    }
    let grp1 = r#"{"id":"grp-1","name":"Monthly THB","currency":"THB","status":"active"}"#;
    let grp2 = r#"{"id":"grp-2","name":"Weekly THB","currency":"THB","status":"active"}"#;
    let rec = Rec::new(200, &view_body(grp1));
    let port = http(rec.clone());
    let view = run(port.get_posting_prerequisites(Some("grp-1"))).expect("matching view");
    assert_eq!(view.company_id, "co1");
    assert!(view.available);
    assert_eq!(view.selection.expect("selection").id, "grp-1");
    assert!(
        rec.calls()[0]
            .1
            .ends_with("/people/payroll/posting-prerequisites?payGroupId=grp-1")
    );

    let port = http(Rec::new(200, &view_body(grp2)));
    let err = run(port.get_posting_prerequisites(Some("grp-1")))
        .expect_err("selection mismatch must fail closed");
    assert_eq!(
        err,
        PeopleError::Unavailable("posting prerequisites scope mismatch".into())
    );

    let port = http(Rec::new(200, &view_body(grp1)));
    let err = run(port.get_posting_prerequisites(None))
        .expect_err("unrequested selection must fail closed");
    assert_eq!(
        err,
        PeopleError::Unavailable("posting prerequisites scope mismatch".into())
    );

    let port = http(Rec::new(200, &view_body("null")));
    let view = run(port.get_posting_prerequisites(None)).expect("unselected view");
    assert!(view.selection.is_none());

    let port = http(Rec::new(200, &view_body("null")));
    let view = run(port.get_posting_prerequisites(Some("grp-1")))
        .expect("unavailable group view");
    assert!(view.selection.is_none());

    let rec = Rec::new(200, &view_body(grp1));
    let port = http(rec.clone());
    let err = run(port.get_posting_prerequisites(Some("bad id")))
        .expect_err("invalid pay group must fail locally");
    assert_eq!(err, PeopleError::Invalid("pay group id is invalid".into()));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_command_roster_template_shape_replay_and_parse() {
    let ok_body = r#"{"data":{"id":"roster-roster-template-1","version":1}}"#;
    let rec = Rec::queued(vec![
        Ok((200, ok_body.to_owned())),
        Ok((200, ok_body.to_owned())),
        Ok((200, r#"{"data":{"id":"t-1","version":3}}"#.to_owned())),
    ]);
    let port = http(rec.clone());
    let first = run(port.command_roster(&roster_template_req(), "roster-template-1"))
        .expect("template created");
    assert_eq!(first.id, "roster-roster-template-1");
    assert_eq!(first.version, 1);
    assert_eq!(first.state, None);
    let second = run(port.command_roster(&roster_template_req(), "roster-template-1"))
        .expect("template replayed");
    assert_eq!(second, first);
    let mut update = roster_template_req();
    update.id = Some("t-1".to_owned());
    update.expected_version = Some(2);
    let updated = run(port.command_roster(&update, "roster-template-2")).expect("template updated");
    assert_eq!(updated.id, "t-1");
    assert_eq!(updated.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/roster"
    );
    assert_eq!(
        header_on(&calls[0], "idempotency-key"),
        Some("roster-template-1")
    );
    assert_eq!(
        header_on(&calls[1], "idempotency-key"),
        Some("roster-template-1")
    );
    assert_eq!(calls[0].0, calls[1].0);
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "template.save");
    assert_eq!(body["departmentId"], "dept-1");
    assert_eq!(body["name"], "Morning");
    assert_eq!(body["startTime"], "08:00");
    assert_eq!(body["endTime"], "16:00");
    assert_eq!(body["capacity"], 3);
    assert_eq!(body["active"], true);
    assert!(body.get("id").is_none());
    assert!(body.get("expectedVersion").is_none());
    let update_body = posted_body(&calls[2]);
    assert_eq!(update_body["id"], "t-1");
    assert_eq!(update_body["expectedVersion"], 2);
}

#[test]
fn http_command_roster_week_and_publish() {
    let rec = Rec::queued(vec![
        Ok((
            200,
            r#"{"data":{"id":"roster-roster-week-1","version":1,"state":"draft"}}"#.to_owned(),
        )),
        Ok((
            200,
            r#"{"data":{"id":"wk-1","version":4,"state":"published"}}"#.to_owned(),
        )),
    ]);
    let port = http(rec.clone());
    let create = RosterCommand {
        action: "week.create".to_owned(),
        department_id: Some("dept-1".to_owned()),
        week_start: Some("2026-11-23".to_owned()),
        ..RosterCommand::default()
    };
    let created = run(port.command_roster(&create, "roster-week-1")).expect("week created");
    assert_eq!(created.id, "roster-roster-week-1");
    assert_eq!(created.version, 1);
    assert_eq!(created.state.as_deref(), Some("draft"));
    let publish = RosterCommand {
        action: "week.publish".to_owned(),
        id: Some("wk-1".to_owned()),
        expected_version: Some(3),
        ..RosterCommand::default()
    };
    let published = run(port.command_roster(&publish, "roster-publish-1")).expect("week published");
    assert_eq!(published.id, "wk-1");
    assert_eq!(published.version, 4);
    assert_eq!(published.state.as_deref(), Some("published"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    let create_body = posted_body(&calls[0]);
    assert_eq!(create_body["action"], "week.create");
    assert_eq!(create_body["weekStart"], "2026-11-23");
    assert!(create_body.get("timezone").is_none());
    assert!(create_body.get("copyWeekId").is_none());
    let publish_body = posted_body(&calls[1]);
    assert_eq!(publish_body["action"], "week.publish");
    assert_eq!(publish_body["id"], "wk-1");
    assert_eq!(publish_body["expectedVersion"], 3);
    assert_eq!(
        header_on(&calls[1], "idempotency-key"),
        Some("roster-publish-1")
    );
}

#[test]
fn http_command_roster_shift_save_and_cancel() {
    let rec = Rec::queued(vec![
        Ok((
            200,
            r#"{"data":{"id":"roster-roster-shift-1","version":1}}"#.to_owned(),
        )),
        Ok((
            200,
            r#"{"data":{"id":"s-1","version":3,"state":"cancelled"}}"#.to_owned(),
        )),
    ]);
    let port = http(rec.clone());
    let save = RosterCommand {
        action: "shift.save".to_owned(),
        week_id: Some("wk-1".to_owned()),
        expected_version: Some(3),
        template_id: Some("t-1".to_owned()),
        date: Some("2026-11-23".to_owned()),
        name: Some(" Morning ".to_owned()),
        start_time: Some("08:00".to_owned()),
        end_time: Some("16:00".to_owned()),
        capacity: Some(2),
        person_ids: vec!["p-1".to_owned()],
        ..RosterCommand::default()
    };
    let saved = run(port.command_roster(&save, "roster-shift-1")).expect("shift saved");
    assert_eq!(saved.id, "roster-roster-shift-1");
    assert_eq!(saved.version, 1);
    assert_eq!(saved.state, None);
    let cancel = RosterCommand {
        action: "shift.cancel".to_owned(),
        id: Some("s-1".to_owned()),
        expected_version: Some(2),
        reason: Some("Cancelled for now".to_owned()),
        ..RosterCommand::default()
    };
    let cancelled = run(port.command_roster(&cancel, "roster-cancel-1")).expect("shift cancelled");
    assert_eq!(cancelled.id, "s-1");
    assert_eq!(cancelled.version, 3);
    assert_eq!(cancelled.state.as_deref(), Some("cancelled"));
    let calls = rec.calls();
    let save_body = posted_body(&calls[0]);
    assert_eq!(save_body["action"], "shift.save");
    assert_eq!(save_body["weekId"], "wk-1");
    assert_eq!(save_body["expectedVersion"], 3);
    assert_eq!(save_body["name"], "Morning");
    assert_eq!(save_body["personIds"], serde_json::json!(["p-1"]));
    assert!(save_body.get("reason").is_none());
    let cancel_body = posted_body(&calls[1]);
    assert_eq!(cancel_body["action"], "shift.cancel");
    assert_eq!(cancel_body["expectedVersion"], 2);
    assert_eq!(cancel_body["reason"], "Cancelled for now");
}

#[test]
fn http_command_roster_request_create_and_decide() {
    let rec = Rec::queued(vec![
        Ok((
            200,
            r#"{"data":{"id":"roster-roster-swap-1","version":1,"state":"pending_coworker"}}"#
                .to_owned(),
        )),
        Ok((
            200,
            r#"{"data":{"id":"roster-roster-extra-1","version":1,"state":"pending_manager"}}"#
                .to_owned(),
        )),
        Ok((
            200,
            r#"{"data":{"id":"rq-1","version":2,"state":"approved"}}"#.to_owned(),
        )),
        Ok((
            200,
            r#"{"data":{"id":"rq-2","version":2,"state":"pending_manager"}}"#.to_owned(),
        )),
    ]);
    let port = http(rec.clone());
    let swap = RosterCommand {
        action: "request.create".to_owned(),
        kind: Some("swap".to_owned()),
        source_assignment_id: Some("a-1".to_owned()),
        target_shift_id: Some("s-2".to_owned()),
        target_assignment_id: Some("a-2".to_owned()),
        reason: Some("Please swap with me".to_owned()),
        ..RosterCommand::default()
    };
    let created = run(port.command_roster(&swap, "roster-swap-1")).expect("swap created");
    assert_eq!(created.id, "roster-roster-swap-1");
    assert_eq!(created.state.as_deref(), Some("pending_coworker"));
    let extra = RosterCommand {
        action: "request.create".to_owned(),
        kind: Some("extra".to_owned()),
        target_shift_id: Some("s-1".to_owned()),
        reason: Some("I can cover extra".to_owned()),
        ..RosterCommand::default()
    };
    let extra_created = run(port.command_roster(&extra, "roster-extra-1")).expect("extra created");
    assert_eq!(extra_created.state.as_deref(), Some("pending_manager"));
    let approve = RosterCommand {
        action: "request.decide".to_owned(),
        id: Some("rq-1".to_owned()),
        expected_version: Some(1),
        decision: Some("approve".to_owned()),
        ..RosterCommand::default()
    };
    let approved = run(port.command_roster(&approve, "roster-decide-1")).expect("approved");
    assert_eq!(approved.version, 2);
    assert_eq!(approved.state.as_deref(), Some("approved"));
    let accept = RosterCommand {
        action: "request.decide".to_owned(),
        id: Some("rq-2".to_owned()),
        expected_version: Some(1),
        decision: Some("accept".to_owned()),
        ..RosterCommand::default()
    };
    let accepted = run(port.command_roster(&accept, "roster-decide-2")).expect("accepted");
    assert_eq!(accepted.state.as_deref(), Some("pending_manager"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    let swap_body = posted_body(&calls[0]);
    assert_eq!(swap_body["kind"], "swap");
    assert_eq!(swap_body["sourceAssignmentId"], "a-1");
    assert_eq!(swap_body["targetShiftId"], "s-2");
    assert_eq!(swap_body["targetAssignmentId"], "a-2");
    let extra_body = posted_body(&calls[1]);
    assert!(extra_body.get("sourceAssignmentId").is_none());
    let decide_body = posted_body(&calls[2]);
    assert_eq!(decide_body["decision"], "approve");
    assert!(decide_body.get("reason").is_none());
}

#[test]
fn http_roster_command_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{}}"#);
    let port = http(rec.clone());
    let mut cases: Vec<RosterCommand> = Vec::new();
    cases.push(RosterCommand {
        action: "bogus".to_owned(),
        ..RosterCommand::default()
    });
    let mut bad_capacity = roster_template_req();
    bad_capacity.capacity = Some(0);
    cases.push(bad_capacity);
    let mut bad_clock = roster_template_req();
    bad_clock.start_time = Some("8am".to_owned());
    cases.push(bad_clock);
    cases.push(RosterCommand {
        action: "week.create".to_owned(),
        department_id: Some("dept-1".to_owned()),
        week_start: Some("2026-11-24".to_owned()),
        ..RosterCommand::default()
    });
    cases.push(RosterCommand {
        action: "week.publish".to_owned(),
        id: Some("wk-1".to_owned()),
        ..RosterCommand::default()
    });
    let shift_base = RosterCommand {
        action: "shift.save".to_owned(),
        week_id: Some("wk-1".to_owned()),
        expected_version: Some(3),
        date: Some("2026-11-23".to_owned()),
        name: Some("Morning".to_owned()),
        start_time: Some("08:00".to_owned()),
        end_time: Some("16:00".to_owned()),
        capacity: Some(2),
        ..RosterCommand::default()
    };
    let mut dup = shift_base.clone();
    dup.person_ids = vec!["p-1".to_owned(), "p-1".to_owned()];
    cases.push(dup);
    let mut over = shift_base.clone();
    over.person_ids = vec!["p-1".to_owned(), "p-2".to_owned(), "p-3".to_owned()];
    cases.push(over);
    cases.push(RosterCommand {
        action: "shift.cancel".to_owned(),
        expected_version: Some(1),
        ..RosterCommand::default()
    });
    cases.push(RosterCommand {
        action: "request.create".to_owned(),
        kind: Some("extra".to_owned()),
        source_assignment_id: Some("a-1".to_owned()),
        target_shift_id: Some("s-1".to_owned()),
        reason: Some("I can cover".to_owned()),
        ..RosterCommand::default()
    });
    cases.push(RosterCommand {
        action: "request.create".to_owned(),
        kind: Some("move".to_owned()),
        target_shift_id: Some("s-1".to_owned()),
        reason: Some("Please move me".to_owned()),
        ..RosterCommand::default()
    });
    cases.push(RosterCommand {
        action: "request.create".to_owned(),
        kind: Some("swap".to_owned()),
        source_assignment_id: Some("a-1".to_owned()),
        target_shift_id: Some("s-2".to_owned()),
        reason: Some("Please swap".to_owned()),
        ..RosterCommand::default()
    });
    cases.push(RosterCommand {
        action: "request.create".to_owned(),
        kind: Some("extra".to_owned()),
        target_shift_id: Some("s-1".to_owned()),
        reason: Some("ok".to_owned()),
        ..RosterCommand::default()
    });
    cases.push(RosterCommand {
        action: "request.decide".to_owned(),
        id: Some("rq-1".to_owned()),
        expected_version: Some(1),
        decision: Some("reject".to_owned()),
        ..RosterCommand::default()
    });
    cases.push(RosterCommand {
        action: "request.decide".to_owned(),
        id: Some("rq-1".to_owned()),
        expected_version: Some(1),
        decision: Some("maybe".to_owned()),
        ..RosterCommand::default()
    });
    for req in &cases {
        let err = run(port.command_roster(req, "roster-check-1")).expect_err("invalid stays local");
        assert!(
            matches!(err, PeopleError::Invalid(_)),
            "gave {err:?} for {}",
            req.action
        );
    }
    let err = run(port.command_roster(&roster_template_req(), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert_eq!(rec.calls().len(), 0);
}

#[test]
fn http_roster_command_errors_and_receipts_fail_closed() {
    let forbidden = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"no"}}"#,
    ));
    let err = run(forbidden.command_roster(&roster_template_req(), "roster-err-1"))
        .expect_err("forbidden");
    assert_eq!(err, PeopleError::Forbidden("no".to_owned()));
    let invalid = http(Rec::new(
        422,
        r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid roster command."}}"#,
    ));
    let err = run(invalid.command_roster(&roster_template_req(), "roster-err-2"))
        .expect_err("server validation");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    let conflict = http(Rec::new(
        409,
        r#"{"error":{"code":"ROSTER_CHANGED","message":"changed"}}"#,
    ));
    let err = run(conflict.command_roster(&roster_template_req(), "roster-err-3"))
        .expect_err("conflict is unavailable");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    for (req, key, body) in [
        (
            roster_template_req(),
            "roster-bad-1",
            r#"{"data":{"id":"other","version":1}}"#,
        ),
        (
            roster_template_req(),
            "roster-bad-2",
            r#"{"data":{"id":"roster-roster-bad-2","version":2}}"#,
        ),
        (
            RosterCommand {
                action: "week.publish".to_owned(),
                id: Some("wk-1".to_owned()),
                expected_version: Some(3),
                ..RosterCommand::default()
            },
            "roster-bad-3",
            r#"{"data":{"id":"wk-1","version":99,"state":"published"}}"#,
        ),
        (
            RosterCommand {
                action: "request.decide".to_owned(),
                id: Some("rq-1".to_owned()),
                expected_version: Some(1),
                decision: Some("approve".to_owned()),
                ..RosterCommand::default()
            },
            "roster-bad-4",
            r#"{"data":{"id":"rq-1","version":2,"state":"rejected"}}"#,
        ),
        (
            RosterCommand {
                action: "request.create".to_owned(),
                kind: Some("swap".to_owned()),
                source_assignment_id: Some("a-1".to_owned()),
                target_shift_id: Some("s-2".to_owned()),
                target_assignment_id: Some("a-2".to_owned()),
                reason: Some("Please swap with me".to_owned()),
                ..RosterCommand::default()
            },
            "roster-bad-5",
            r#"{"data":{"id":"roster-roster-bad-5","version":1,"state":"pending_manager"}}"#,
        ),
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.command_roster(&req, key)).expect_err("receipt must fail closed");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "gave {err:?} for {body}"
        );
    }
    let down_rec = Rec::down("connection refused");
    let down = http(down_rec.clone());
    let err = run(down.command_roster(&roster_template_req(), "roster-down-1"))
        .expect_err("transport down");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    assert_eq!(down_rec.calls().len(), 1);
    assert_eq!(
        header_on(&down_rec.calls()[0], "idempotency-key"),
        Some("roster-down-1")
    );
}

#[test]
fn roster_gate_and_plan_matrix() {
    let data = sample_roster_data("draft", true, true, None);
    assert!(can_manage_roster(&data));
    assert!(can_publish_roster(&data));
    let publish = plan_roster_week_publish(&None, &data).expect("publish draft");
    assert_eq!(publish.req.action, "week.publish");
    assert_eq!(publish.req.id.as_deref(), Some("wk-1"));
    assert_eq!(publish.req.expected_version, Some(3));
    assert_eq!(
        plan_roster_week_publish(&Some(publish.clone()), &data),
        Some(publish)
    );
    let published = sample_roster_data("published", true, true, None);
    assert!(!can_publish_roster(&published));
    assert!(plan_roster_week_publish(&None, &published).is_none());
    let template_form = roster_template_form();
    assert!(template_form.ok());
    let template_req = template_form.request();
    assert_eq!(template_req.action, "template.save");
    assert_eq!(template_req.department_id.as_deref(), Some("dept-1"));
    assert_eq!(template_req.capacity, Some(2));
    assert_eq!(template_req.active, Some(true));
    let draft = plan_roster_template(&None, &template_form, &data).expect("template draft");
    assert_eq!(
        plan_roster_template(&Some(draft.clone()), &template_form, &data),
        Some(draft.clone())
    );
    let mut changed = template_form.clone();
    changed.name = "Evening".to_owned();
    let reminted = plan_roster_template(&Some(draft.clone()), &changed, &data).expect("remint");
    assert_ne!(reminted.key, draft.key);
    assert_eq!(reminted.req.name.as_deref(), Some("Evening"));
    let weak = RosterTemplateForm {
        capacity: "0".to_owned(),
        ..template_form.clone()
    };
    assert!(weak.error().is_some());
    assert!(plan_roster_template(&None, &weak, &data).is_none());
    let week_form = roster_week_form();
    assert!(week_form.ok());
    assert!(plan_roster_week_create(&None, &week_form, &data).is_some());
    let bad_week = RosterWeekForm {
        week_start: "2026-12-01".to_owned(),
        ..week_form.clone()
    };
    assert!(bad_week.error().is_some());
    assert!(plan_roster_week_create(&None, &bad_week, &data).is_none());
    let shift_form = roster_shift_form();
    assert!(shift_form.ok());
    assert_eq!(shift_form.request().person_ids, vec!["p-1".to_owned()]);
    let shift_draft = plan_roster_shift_save(&None, &shift_form, &data).expect("shift draft");
    assert_eq!(shift_draft.req.action, "shift.save");
    assert_eq!(shift_draft.req.expected_version, Some(3));
    let dup_form = RosterShiftForm {
        person_ids: "p-1, p-1".to_owned(),
        ..shift_form.clone()
    };
    assert!(dup_form.error().is_some());
    assert!(plan_roster_shift_save(&None, &dup_form, &data).is_none());
    let shift = sample_roster_shift("active");
    assert!(can_cancel_roster_shift(&data, &shift));
    let cancel = plan_roster_shift_cancel(&None, &data, &shift, "team change").expect("cancel");
    assert_eq!(cancel.req.action, "shift.cancel");
    assert_eq!(cancel.req.expected_version, Some(2));
    assert!(plan_roster_shift_cancel(&None, &published, &shift, "").is_none());
    assert!(plan_roster_shift_cancel(&None, &published, &shift, "team change").is_some());
    let cancelled = sample_roster_shift("cancelled");
    assert!(!can_cancel_roster_shift(&data, &cancelled));
    assert!(plan_roster_shift_cancel(&None, &data, &cancelled, "team change").is_none());
    let request_form = roster_request_form();
    assert!(request_form.ok());
    assert!(can_create_roster_request(&data));
    assert!(plan_roster_request_create(&None, &request_form, &data).is_some());
    let ordinary = sample_roster_data("draft", false, false, None);
    assert!(!can_manage_roster(&ordinary));
    assert!(!can_create_roster_request(&ordinary));
    assert!(plan_roster_template(&None, &template_form, &ordinary).is_none());
    assert!(plan_roster_request_create(&None, &request_form, &ordinary).is_none());
    let request = sample_roster_request();
    assert_eq!(roster_decide_actions(&request), vec!["accept", "reject"]);
    assert!(can_decide_roster(&data, &request, "accept"));
    assert!(can_decide_roster(&data, &request, "reject"));
    assert!(!can_decide_roster(&data, &request, "approve"));
    assert!(!can_decide_roster(&data, &request, "withdraw"));
    assert!(plan_roster_request_decide(&None, &data, &request, "reject", "").is_none());
    let reject = plan_roster_request_decide(&None, &data, &request, "reject", "cannot cover")
        .expect("reject");
    assert_eq!(reject.req.decision.as_deref(), Some("reject"));
    assert_eq!(reject.req.expected_version, Some(1));
    let locked = sample_roster_data(
        "draft",
        true,
        true,
        Some(RosterPurchase {
            new_work: false,
            settle_existing: true,
            history: true,
            revision: "r1".to_owned(),
        }),
    );
    assert!(!can_manage_roster(&locked));
    assert!(!can_publish_roster(&locked));
    assert!(!can_create_roster_request(&locked));
    assert!(can_cancel_roster_shift(&locked, &shift));
    assert!(can_decide_roster(&locked, &request, "accept"));
    let read_only = sample_roster_data(
        "draft",
        true,
        true,
        Some(RosterPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
            revision: "r1".to_owned(),
        }),
    );
    assert!(!can_cancel_roster_shift(&read_only, &shift));
    assert!(!can_decide_roster(&read_only, &request, "accept"));
    assert_eq!(shifts_of_week(&data, "wk-1").len(), 1);
    assert_eq!(shifts_of_week(&data, "wk-9").len(), 0);
    let rows = roster_shift_rows(&data.shifts, &data.assignments);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Morning");
    assert_eq!(rows[0].amount, "1/2");
    assert!(rows[0].sub.contains("Anan"));
    assert_eq!(filter_roster_shifts(&data.shifts, "morning", "").len(), 1);
    assert_eq!(filter_roster_shifts(&data.shifts, "", "cancelled").len(), 0);
    assert_eq!(filter_roster_shifts(&data.shifts, "", "active").len(), 1);
    assert_eq!(roster_template_rows(&[]).len(), 0);
}

#[test]
fn roster_other_week_and_stale_version_stay_hidden() {
    let mut data = sample_roster_data("draft", true, true, None);
    let mut other = sample_roster_shift("active");
    other.id = "s-2".to_owned();
    other.week_id = "wk-2".to_owned();
    other.name = "Evening".to_owned();
    other.local_date = "2026-11-30".to_owned();
    data.shifts.push(other);
    data.assignments.push(RosterAssignment {
        id: "a-2".to_owned(),
        shift_id: "s-2".to_owned(),
        person_id: "p-2".to_owned(),
        person_name: "Bua".to_owned(),
        engagement_id: "eng-2".to_owned(),
        state: "assigned".to_owned(),
        version: 1,
    });
    data.assignments.push(RosterAssignment {
        id: "a-3".to_owned(),
        shift_id: "s-1".to_owned(),
        person_id: "p-9".to_owned(),
        person_name: "Ghost".to_owned(),
        engagement_id: "eng-9".to_owned(),
        state: "cancelled".to_owned(),
        version: 1,
    });
    let week_shifts = shifts_of_week(&data, "wk-1");
    assert_eq!(week_shifts.len(), 1);
    assert_eq!(week_shifts[0].id, "s-1");
    let rows = roster_shift_rows(&week_shifts, &data.assignments);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Morning");
    assert_eq!(rows[0].amount, "1/2");
    assert!(rows[0].sub.contains("Anan"));
    assert!(!rows[0].sub.contains("Bua"));
    assert!(!rows[0].sub.contains("Ghost"));
    let stale = RosterShiftForm {
        expected_version: String::new(),
        ..roster_shift_form()
    };
    assert!(stale.error().is_some());
    assert!(plan_roster_shift_save(&None, &stale, &data).is_none());
}

#[test]
fn http_roster_result_unknown_lock_reuses_key() {
    let data = sample_roster_data("draft", true, true, None);
    let form = roster_template_form();
    let draft = plan_roster_template(&None, &form, &data).expect("template draft");
    let down_rec = Rec::down("connection refused");
    let down_port = http(down_rec.clone());
    let err = run(down_port.command_roster(&draft.req, &draft.key)).expect_err("result unknown");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    assert_eq!(down_rec.calls().len(), 1);
    assert_eq!(
        header_on(&down_rec.calls()[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    assert_eq!(
        plan_roster_template(&Some(draft.clone()), &form, &data),
        Some(draft.clone())
    );
    let receipt = format!(r#"{{"data":{{"id":"roster-{}","version":1}}}}"#, draft.key);
    let rec = Rec::new(200, &receipt);
    let port = http(rec.clone());
    let created = run(port.command_roster(&draft.req, &draft.key)).expect("retried create");
    assert_eq!(created.id, format!("roster-{}", draft.key));
    assert_eq!(
        header_on(&rec.calls()[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    let shift = sample_roster_shift("active");
    let cancel_draft =
        plan_roster_shift_cancel(&None, &data, &shift, "team change").expect("cancel draft");
    let down_port = http(Rec::down("connection refused"));
    let err = run(down_port.command_roster(&cancel_draft.req, &cancel_draft.key))
        .expect_err("cancel unknown");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    assert_eq!(
        plan_roster_shift_cancel(&Some(cancel_draft.clone()), &data, &shift, "team change",),
        Some(cancel_draft)
    );
}

fn rel_token() -> &'static str {
    "3f2504e0-4f89-11d3-9a0c-0305e82c3301"
}

fn sample_relationships(can_manage: bool) -> RelationshipsSnapshot {
    RelationshipsSnapshot {
        can_manage,
        organizations: vec![RelationshipOrganization {
            id: "org-1".to_owned(),
            name: "Contractor Co".to_owned(),
            kind: "organization".to_owned(),
            version: 2,
        }],
        teams: vec![RelationshipTeam {
            id: "team-1".to_owned(),
            name: "Delivery".to_owned(),
            organization_id: "org-1".to_owned(),
            department_id: Some("dep-1".to_owned()),
            version: 1,
        }],
        units: vec![
            RelationshipUnit {
                id: "dep-1".to_owned(),
                name: "Operations".to_owned(),
                kind: "department".to_owned(),
                branch_id: Some("branch-1".to_owned()),
            },
            RelationshipUnit {
                id: "branch-1".to_owned(),
                name: "Bangkok".to_owned(),
                kind: "branch".to_owned(),
                branch_id: None,
            },
        ],
        subjects: vec![
            RelationshipSubject {
                id: "employee:person-1".to_owned(),
                name: "Ada Employee".to_owned(),
                email: "ada@example.invalid".to_owned(),
                kind: "internal".to_owned(),
                classification: "employee".to_owned(),
                user_id: Some("user-1".to_owned()),
                person_id: Some("person-1".to_owned()),
                organization_id: None,
                team_id: None,
                sponsor_person_id: None,
                expires_at: None,
                status: "active".to_owned(),
                version: 0,
            },
            RelationshipSubject {
                id: "subject-1".to_owned(),
                name: "Contractor A".to_owned(),
                email: "a@example.invalid".to_owned(),
                kind: "external".to_owned(),
                classification: "external".to_owned(),
                user_id: None,
                person_id: None,
                organization_id: Some("org-1".to_owned()),
                team_id: Some("team-1".to_owned()),
                sponsor_person_id: Some("person-1".to_owned()),
                expires_at: Some(1_900_000_000_000),
                status: "active".to_owned(),
                version: 3,
            },
            RelationshipSubject {
                id: "subject-9".to_owned(),
                name: "New Account".to_owned(),
                email: "new@example.invalid".to_owned(),
                kind: "unclassified".to_owned(),
                classification: "unclassified".to_owned(),
                user_id: Some("user-9".to_owned()),
                person_id: None,
                organization_id: None,
                team_id: None,
                sponsor_person_id: None,
                expires_at: None,
                status: "active".to_owned(),
                version: 1,
            },
        ],
    }
}

fn rel_org_change() -> RelationshipChange {
    RelationshipChange {
        operation: "organization".to_owned(),
        id: Some("org-1".to_owned()),
        expected_version: 2,
        name: "Partner Co".to_owned(),
        kind: "independent".to_owned(),
        organization_id: String::new(),
        department_id: None,
        email: String::new(),
        team_id: None,
        sponsor_person_id: None,
        expires_at: None,
        status: "active".to_owned(),
        reason: "Record a new relationship".to_owned(),
    }
}

fn rel_subject_change() -> RelationshipChange {
    RelationshipChange {
        operation: "subject".to_owned(),
        id: Some("subject-9".to_owned()),
        expected_version: 1,
        name: "Contractor B".to_owned(),
        kind: String::new(),
        organization_id: "org-1".to_owned(),
        department_id: None,
        email: "b@example.invalid".to_owned(),
        team_id: Some("team-1".to_owned()),
        sponsor_person_id: Some("person-1".to_owned()),
        expires_at: Some(1_900_000_000_000),
        status: "active".to_owned(),
        reason: "Classify this account as external".to_owned(),
    }
}

fn rel_preview_body(
    operation: &str,
    name: &str,
    expected: i64,
    id: &str,
    kind: &str,
    reason: &str,
) -> String {
    format!(
        r#"{{"data":{{"token":"{tok}","summary":"{op}: {name}","change":{{"operation":"{op}","id":"{id}","name":"{name}","expectedVersion":{expected},"kind":"{kind}","reason":"{reason}"}},"affected":[],"expiresAt":1800000000000}},"context":{{}}}}"#,
        tok = rel_token(),
        op = operation,
        name = name,
        id = id,
        expected = expected,
        kind = kind,
        reason = reason,
    )
}

fn relationships_body() -> String {
    r#"{"data":{"canManage":true,"organizations":[{"id":"org-1","name":"Contractor Co","kind":"organization","version":2}],"teams":[{"id":"team-1","name":"Delivery","organizationId":"org-1","departmentId":"dep-1","version":1}],"units":[{"id":"dep-1","name":"Operations","kind":"department","branchId":"branch-1"},{"id":"branch-1","name":"Bangkok","kind":"branch","branchId":null}],"subjects":[{"id":"employee:person-1","name":"Ada Employee","email":"ada@example.invalid","kind":"internal","classification":"employee","userId":"user-1","personId":"person-1","organizationId":null,"teamId":null,"sponsorPersonId":null,"expiresAt":null,"status":"active","version":0},{"id":"subject-1","name":"Contractor A","email":"a@example.invalid","kind":"external","classification":"external","userId":null,"personId":null,"organizationId":"org-1","teamId":"team-1","sponsorPersonId":"person-1","expiresAt":1900000000000,"status":"active","version":3,"linkedUserIds":[]},{"id":"subject-9","name":"New Account","email":"new@example.invalid","kind":"unclassified","userId":"user-9","personId":null,"organizationId":null,"teamId":null,"sponsorPersonId":null,"expiresAt":null,"status":"active","version":1}]},"context":{}}"#
        .to_owned()
}

struct RelStub {
    snapshot: RelationshipsSnapshot,
    fail: Option<PeopleError>,
}

impl PeoplePort for RelStub {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        Box::pin(async { Ok(PersonPage { items: Vec::new() }) })
    }

    fn get_person<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Person>> {
        Box::pin(async { Ok(None) })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        Box::pin(async { Ok(RunPage { items: Vec::new() }) })
    }

    fn get_run<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Run>> {
        Box::pin(async { Ok(None) })
    }

    fn get_relationships<'a>(&'a self) -> Fut<'a, RelationshipsSnapshot> {
        let snapshot = self.snapshot.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(snapshot),
            }
        })
    }

    fn preview_relationship<'a>(
        &'a self,
        req: &'a RelationshipChange,
    ) -> Fut<'a, RelationshipPreview> {
        let fail = self.fail.clone();
        let preview = RelationshipPreview {
            token: rel_token().to_owned(),
            summary: format!("{}: {}", req.operation, req.name),
            operation: req.operation.clone(),
            name: req.name.clone(),
            expected_version: req.expected_version,
            expires_at: 1_800_000_000_000,
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(preview),
            }
        })
    }

    fn apply_relationship<'a>(
        &'a self,
        req: &'a RelationshipApply,
        _key: &'a str,
    ) -> Fut<'a, RelationshipApplied> {
        let fail = self.fail.clone();
        let applied = RelationshipApplied {
            id: match req.operation.as_str() {
                "team" => "team-1".to_owned(),
                "subject" => "subject-9".to_owned(),
                _ => "org-1".to_owned(),
            },
            operation: req.operation.clone(),
            version: req.expected_version + 1,
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(applied),
            }
        })
    }
}

#[test]
fn http_get_relationships_parse_and_shape() {
    let rec = Rec::new(200, &relationships_body());
    let port = http(rec.clone());
    let snapshot = run(port.get_relationships()).expect("relationships");
    assert!(snapshot.can_manage);
    assert_eq!(snapshot.organizations.len(), 1);
    assert_eq!(snapshot.organizations[0].version, 2);
    assert_eq!(snapshot.teams[0].department_id.as_deref(), Some("dep-1"));
    assert_eq!(snapshot.units.len(), 2);
    assert_eq!(snapshot.units[1].branch_id, None);
    assert_eq!(snapshot.subjects.len(), 3);
    let external = &snapshot.subjects[1];
    assert_eq!(external.classification, "external");
    assert_eq!(external.sponsor_person_id.as_deref(), Some("person-1"));
    assert_eq!(external.expires_at, Some(1_900_000_000_000));
    assert_eq!(snapshot.subjects[2].classification, "unclassified");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert!(
        calls[0].1.ends_with("/iam/people-relationships"),
        "{}",
        calls[0].1
    );
    assert_eq!(
        classifications_of(&snapshot),
        vec!["employee", "external", "unclassified"]
    );
    let external_only = filter_relationships(&snapshot.subjects, "", "external");
    assert_eq!(external_only.len(), 1);
    assert_eq!(external_only[0].id, "subject-1");
    assert_eq!(
        filter_relationships(&snapshot.subjects, "contractor", "").len(),
        1
    );
    assert_eq!(
        filter_relationships(&snapshot.subjects, "ada@example", "").len(),
        1
    );
    let rows = relationship_subject_rows(&snapshot.subjects);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].title, "Contractor A");
    assert_eq!(rows[1].amount, "a@example.invalid");
    assert_eq!(
        relationship_subject_row(&snapshot.subjects[0])
            .sub
            .contains("employee"),
        true
    );
    assert_eq!(
        relationship_organization_row(&snapshot.organizations[0]).amount,
        "v2"
    );
    assert!(
        relationship_team_row(&snapshot.teams[0])
            .sub
            .contains("org-1")
    );
    assert!(selected_relationship_subject(
        &snapshot.subjects[1],
        "subject-1"
    ));
    assert!(!selected_relationship_subject(
        &snapshot.subjects[1],
        "subject-9"
    ));
    assert!(can_manage_relationships(&snapshot));
    assert!(!can_manage_relationships(&sample_relationships(false)));
    assert!(!can_edit_relationship_subject(&snapshot.subjects[0]));
    assert!(can_edit_relationship_subject(&snapshot.subjects[1]));
    assert!(can_edit_relationship_subject(&snapshot.subjects[2]));
}

#[test]
fn http_get_relationships_errors_map_honestly() {
    let cases: Vec<(u16, &str, fn(&PeopleError) -> bool)> = vec![
        (403, "forbidden", |error| {
            matches!(error, PeopleError::Forbidden(message) if message.as_str() == "http 403")
        }),
        (401, "unauthorized", |error| {
            matches!(error, PeopleError::Unauthorized)
        }),
        (404, "missing", |error| {
            matches!(error, PeopleError::NotFound)
        }),
        (500, "boom", |error| {
            matches!(error, PeopleError::Unavailable(_))
        }),
    ];
    for (status, body, check) in cases {
        let port = http(Rec::new(status, body));
        let error = run(port.get_relationships()).expect_err("relationships error");
        assert!(check(&error), "status {status} gave {error:?}");
    }
    let down = http(Rec::down("connection refused"));
    let error = run(down.get_relationships()).expect_err("transport error");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let no_manage = http(Rec::new(
        200,
        r#"{"data":{"subjects":[],"organizations":[],"teams":[],"units":[]}}"#,
    ));
    let error = run(no_manage.get_relationships()).expect_err("malformed snapshot");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let bad_version = http(Rec::new(
        200,
        r#"{"data":{"canManage":true,"subjects":[{"id":"s1","name":"A B","email":"a@example.invalid","kind":"external","status":"active","version":"3"}],"organizations":[],"teams":[],"units":[]}}"#,
    ));
    let error = run(bad_version.get_relationships()).expect_err("malformed subject");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
}

#[test]
fn http_preview_relationship_shape_and_parse() {
    let body = rel_preview_body(
        "organization",
        "Partner Co",
        2,
        "org-1",
        "independent",
        "Record a new relationship",
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let preview = run(port.preview_relationship(&rel_org_change())).expect("preview");
    assert_eq!(preview.token, rel_token());
    assert_eq!(preview.summary, "organization: Partner Co");
    assert_eq!(preview.operation, "organization");
    assert_eq!(preview.name, "Partner Co");
    assert_eq!(preview.expected_version, 2);
    assert_eq!(preview.expires_at, 1_800_000_000_000);
    assert_eq!(
        relationship_preview_note(&preview),
        "organization: Partner Co"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].1.ends_with("/iam/people-relationships/preview"),
        "{}",
        calls[0].1
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), None);
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["change"]["operation"], "organization");
    assert_eq!(sent["change"]["id"], "org-1");
    assert_eq!(sent["change"]["expectedVersion"], 2);
    assert_eq!(sent["change"]["name"], "Partner Co");
    assert_eq!(sent["change"]["kind"], "independent");
    assert_eq!(sent["change"]["reason"], "Record a new relationship");
    assert!(sent["change"].get("email").is_none());
    let mismatch = http(Rec::new(
        200,
        &rel_preview_body(
            "organization",
            "Other Co",
            2,
            "org-1",
            "independent",
            "Record a new relationship",
        ),
    ));
    let error = run(mismatch.preview_relationship(&rel_org_change())).expect_err("mismatch");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let bad_token = http(Rec::new(
        200,
        r#"{"data":{"token":"nope","summary":"organization: Partner Co","change":{"operation":"organization","id":"org-1","name":"Partner Co","expectedVersion":2},"expiresAt":1800000000000}}"#,
    ));
    let error = run(bad_token.preview_relationship(&rel_org_change())).expect_err("bad token");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"no"}}"#,
    ));
    let error = run(denied.preview_relationship(&rel_org_change())).expect_err("denied preview");
    assert_eq!(error, PeopleError::Forbidden("no".to_owned()));
}

#[test]
fn http_preview_relationship_validation_stays_local() {
    let mut grant = rel_org_change();
    grant.operation = "grant".to_owned();
    let mut bad_kind = rel_org_change();
    bad_kind.kind = "company".to_owned();
    let mut short_name = rel_org_change();
    short_name.name = "x".to_owned();
    let mut short_reason = rel_org_change();
    short_reason.reason = "no".to_owned();
    let mut negative = rel_org_change();
    negative.expected_version = -1;
    let mut bad_email = rel_subject_change();
    bad_email.email = "not-an-email".to_owned();
    let mut bad_status = rel_subject_change();
    bad_status.status = "retired".to_owned();
    let mut bad_expiry = rel_subject_change();
    bad_expiry.expires_at = Some(0);
    let mut team_no_org = rel_subject_change();
    team_no_org.operation = "team".to_owned();
    team_no_org.organization_id = String::new();
    let cases = [
        grant,
        bad_kind,
        short_name,
        short_reason,
        negative,
        bad_email,
        bad_status,
        bad_expiry,
        team_no_org,
    ];
    for change in cases {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let error = run(port.preview_relationship(&change)).expect_err("invalid preview");
        assert!(
            matches!(error, PeopleError::Invalid(_)),
            "{error:?} for {change:?}"
        );
        assert!(
            rec.calls().is_empty(),
            "validation must stay local for {change:?}"
        );
    }
}

fn rel_apply_req() -> RelationshipApply {
    RelationshipApply {
        token: rel_token().to_owned(),
        operation: "organization".to_owned(),
        expected_version: 2,
    }
}

fn rel_apply_body() -> String {
    r#"{"data":{"id":"org-1","change":{"operation":"organization","id":"org-1","name":"Partner Co","expectedVersion":2,"kind":"independent","reason":"Record a new relationship"},"version":3},"context":{}}"#
        .to_owned()
}

#[test]
fn http_apply_relationship_shape_replay_and_parse() {
    let rec = Rec::queued(vec![
        Ok((200, rel_apply_body())),
        Ok((200, rel_apply_body())),
    ]);
    let port = http(rec.clone());
    let key = "people-relationship-apply:0123456789abcdef0123456789abcdef";
    let first = run(port.apply_relationship(&rel_apply_req(), key)).expect("apply");
    let replay = run(port.apply_relationship(&rel_apply_req(), key)).expect("replay");
    assert_eq!(first, replay);
    assert_eq!(first.id, "org-1");
    assert_eq!(first.operation, "organization");
    assert_eq!(first.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert!(
            call.1.ends_with("/iam/people-relationships/apply"),
            "{}",
            call.1
        );
        assert_eq!(header_on(call, "idempotency-key"), Some(key));
        let sent = posted_body(call);
        assert_eq!(sent["previewToken"], rel_token());
        assert_eq!(sent.as_object().map(|object| object.len()), Some(1));
    }
}

#[test]
fn http_apply_relationship_errors_and_receipts_fail_closed() {
    let key = "people-relationship-apply:0123456789abcdef0123456789abcdef";
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"no"}}"#,
    ));
    let error = run(denied.apply_relationship(&rel_apply_req(), key)).expect_err("denied apply");
    assert_eq!(error, PeopleError::Forbidden("no".to_owned()));
    let conflict = http(Rec::new(
        409,
        r#"{"error":{"code":"ACCESS_OBJECT_CHANGED","message":"changed"}}"#,
    ));
    let error =
        run(conflict.apply_relationship(&rel_apply_req(), key)).expect_err("conflict apply");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let wrong_version = http(Rec::new(
        200,
        r#"{"data":{"id":"org-1","change":{"operation":"organization"},"version":99}}"#,
    ));
    let error =
        run(wrong_version.apply_relationship(&rel_apply_req(), key)).expect_err("wrong version");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let wrong_operation = http(Rec::new(
        200,
        r#"{"data":{"id":"org-1","change":{"operation":"team"},"version":3}}"#,
    ));
    let error = run(wrong_operation.apply_relationship(&rel_apply_req(), key))
        .expect_err("wrong operation");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let empty_id = http(Rec::new(
        200,
        r#"{"data":{"id":"","change":{"operation":"organization"},"version":3}}"#,
    ));
    let error = run(empty_id.apply_relationship(&rel_apply_req(), key)).expect_err("empty id");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let mut bad_token_req = rel_apply_req();
    bad_token_req.token = "nope".to_owned();
    let rec = Rec::new(200, &rel_apply_body());
    let port = http(rec.clone());
    let error = run(port.apply_relationship(&bad_token_req, key)).expect_err("bad token");
    assert!(matches!(error, PeopleError::Invalid(_)), "{error:?}");
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, &rel_apply_body());
    let port = http(rec.clone());
    let error = run(port.apply_relationship(&rel_apply_req(), "x")).expect_err("bad key");
    assert!(matches!(error, PeopleError::Invalid(_)), "{error:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn relationship_form_plan_gates_and_key_replay() {
    let mut form = RelationshipForm::new();
    form.id = "org-1".to_owned();
    form.expected_version = "2".to_owned();
    form.name = "Partner Co".to_owned();
    form.kind = "independent".to_owned();
    form.reason = "Record a new relationship".to_owned();
    assert!(form.ok(), "{:?}", form.error());
    assert_eq!(plan_relationship_preview(&form), Some(rel_org_change()));
    let mut bad = form.clone();
    bad.operation = "grant".to_owned();
    assert!(!bad.ok());
    assert_eq!(plan_relationship_preview(&bad), None);
    let mut no_version = form.clone();
    no_version.expected_version = String::new();
    assert!(!no_version.ok());
    let mut subject_form = RelationshipForm::new();
    subject_form.operation = "subject".to_owned();
    subject_form.kind = String::new();
    subject_form.id = "subject-9".to_owned();
    subject_form.expected_version = "1".to_owned();
    subject_form.name = "Contractor B".to_owned();
    subject_form.organization_id = "org-1".to_owned();
    subject_form.email = "b@example.invalid".to_owned();
    subject_form.team_id = "team-1".to_owned();
    subject_form.sponsor_person_id = "person-1".to_owned();
    subject_form.expires_at = "1900000000000".to_owned();
    subject_form.reason = "Classify this account as external".to_owned();
    assert!(subject_form.ok(), "{:?}", subject_form.error());
    assert_eq!(
        plan_relationship_preview(&subject_form),
        Some(rel_subject_change())
    );
    let mut bad_email_form = subject_form.clone();
    bad_email_form.email = "not-an-email".to_owned();
    assert_eq!(plan_relationship_preview(&bad_email_form), None);
    let mut bad_status_form = subject_form.clone();
    bad_status_form.status = "retired".to_owned();
    assert_eq!(plan_relationship_preview(&bad_status_form), None);
    let preview = RelationshipPreview {
        token: rel_token().to_owned(),
        summary: "subject: Contractor B".to_owned(),
        operation: "subject".to_owned(),
        name: "Contractor B".to_owned(),
        expected_version: 1,
        expires_at: 1_800_000_000_000,
    };
    let change = rel_subject_change();
    assert!(can_submit_relationship(&change, &preview));
    let draft = plan_relationship_apply(&None, &change, &preview).expect("apply draft");
    assert_eq!(draft.req.operation, "subject");
    assert_eq!(draft.req.expected_version, 1);
    assert_eq!(
        plan_relationship_apply(&Some(draft.clone()), &change, &preview),
        Some(draft.clone())
    );
    let mut other_preview = preview.clone();
    other_preview.token = "3f2504e0-4f89-11d3-9a0c-0305e82c3302".to_owned();
    let reminted =
        plan_relationship_apply(&Some(draft.clone()), &change, &other_preview).expect("reminted");
    assert_ne!(reminted.key, draft.key);
    let mut mismatched = preview.clone();
    mismatched.name = "Other Name".to_owned();
    assert!(!can_submit_relationship(&change, &mismatched));
    assert_eq!(plan_relationship_apply(&None, &change, &mismatched), None);
    let mut changed = change.clone();
    changed.name = "Changed Name".to_owned();
    assert!(!can_submit_relationship(&changed, &preview));
    assert_eq!(plan_relationship_apply(&None, &changed, &preview), None);
}

#[test]
fn stub_relationships_populated_preview_apply_and_forbidden() {
    let stub = RelStub {
        snapshot: sample_relationships(true),
        fail: None,
    };
    let snapshot = run(stub.get_relationships()).expect("stub relationships");
    assert_eq!(snapshot.subjects.len(), 3);
    assert_eq!(snapshot.organizations.len(), 1);
    assert_eq!(snapshot.teams.len(), 1);
    let change = rel_subject_change();
    let preview = run(stub.preview_relationship(&change)).expect("stub preview");
    assert_eq!(preview.summary, "subject: Contractor B");
    assert!(can_submit_relationship(&change, &preview));
    let draft = plan_relationship_apply(&None, &change, &preview).expect("stub draft");
    let applied = run(stub.apply_relationship(&draft.req, &draft.key)).expect("stub apply");
    assert_eq!(applied.id, "subject-9");
    assert_eq!(applied.operation, "subject");
    assert_eq!(applied.version, 2);
    let denied = RelStub {
        snapshot: sample_relationships(false),
        fail: Some(PeopleError::Unauthorized),
    };
    let error = run(denied.get_relationships()).expect_err("denied read");
    assert!(matches!(error, PeopleError::Unauthorized), "{error:?}");
    let error = run(denied.preview_relationship(&change)).expect_err("denied preview");
    assert!(matches!(error, PeopleError::Unauthorized), "{error:?}");
    let error = run(denied.apply_relationship(&draft.req, &draft.key)).expect_err("denied apply");
    assert!(matches!(error, PeopleError::Unauthorized), "{error:?}");
}

#[test]
fn http_unclassified_relationship_isolation_wrong_id_and_tenant() {
    let rec = Rec::new(200, &relationships_body());
    let port = http(rec.clone());
    let snapshot = run(port.get_relationships()).expect("relationships");
    let unclassified = filter_relationships(&snapshot.subjects, "", "unclassified");
    assert_eq!(unclassified.len(), 1);
    assert_eq!(unclassified[0].id, "subject-9");
    assert_eq!(unclassified[0].classification, "unclassified");
    assert!(can_edit_relationship_subject(&unclassified[0]));
    assert!(selected_relationship_subject(&unclassified[0], "subject-9"));
    assert!(!selected_relationship_subject(&unclassified[0], "subject-1"));
    assert!(!selected_relationship_subject(&unclassified[0], "subject-404"));
    assert!(filter_relationships(&snapshot.subjects, "subject-404", "unclassified").is_empty());
    assert_eq!(relationship_subject_row(&unclassified[0]).title, "New Account");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].1.contains("/holdings/acme/iam/people-relationships"),
        "{}",
        calls[0].1
    );
    let change = rel_subject_change();
    let body = format!(
        r#"{{"data":{{"token":"{tok}","summary":"subject: Contractor B","change":{{"operation":"subject","id":"subject-9","expectedVersion":1,"name":"Contractor B","email":"b@example.invalid","organizationId":"org-1","teamId":"team-1","sponsorPersonId":"person-1","expiresAt":1900000000000,"status":"active","reason":"Classify this account as external"}},"expiresAt":1800000000000}},"context":{{}}}}"#,
        tok = rel_token(),
    );
    let rec_preview = Rec::new(200, &body);
    let preview_port = http(rec_preview.clone());
    let preview = run(preview_port.preview_relationship(&change)).expect("unclassified preview");
    assert_eq!(preview.operation, "subject");
    assert_eq!(preview.expected_version, 1);
    assert!(can_submit_relationship(&change, &preview));
    let draft = plan_relationship_apply(&None, &change, &preview).expect("apply draft");
    assert_eq!(draft.req.operation, "subject");
    assert_eq!(draft.req.expected_version, 1);
    let preview_calls = rec_preview.calls();
    assert_eq!(preview_calls.len(), 1);
    assert!(
        preview_calls[0]
            .1
            .ends_with("/iam/people-relationships/preview"),
        "{}",
        preview_calls[0].1
    );
    let sent = posted_body(&preview_calls[0]);
    assert_eq!(sent["change"]["operation"], "subject");
    assert_eq!(sent["change"]["id"], "subject-9");
    assert_eq!(sent["change"]["expectedVersion"], 1);
    let mut wrong_id = rel_subject_change();
    wrong_id.id = Some("subject-404".to_owned());
    let wrong_port = http(Rec::new(200, &body));
    let error =
        run(wrong_port.preview_relationship(&wrong_id)).expect_err("wrong id preview");
    assert!(matches!(error, PeopleError::Unavailable(_)), "{error:?}");
    let tenant_rec = Rec::new(200, &relationships_body());
    let tenantless = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        tenant_rec.clone(),
    )
    .with_context(ctx());
    let error = run(tenantless.get_relationships()).expect_err("tenantless relationships");
    assert!(matches!(error, PeopleError::Invalid(_)), "{error:?}");
    assert!(tenant_rec.calls().is_empty());
}

#[test]
fn http_benefit_window_open_authority_propagates_context_and_denied_sends_nothing() {
    let port_for = |transport: Rec| {
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                (
                    "x-erpx-context-permissions".to_owned(),
                    "benefits.review".to_owned(),
                ),
            ],
            transport,
        )
        .with_context(
            Context::new(
                "co9",
                "asg9",
                11,
                5,
                Some("chiang-mai".to_owned()),
                Some("people-ops".to_owned()),
            )
            .expect("selected context"),
        )
        .with_context_user("user-1")
    };
    let mut workspace = sample_benefits();
    workspace.windows = vec![sample_window("user-2", "draft")];
    let draft = plan_benefit_record_action(
        &None,
        &workspace,
        "window",
        "window-1",
        "open",
        "Open enrollment window",
        "",
    )
    .expect("window open plan");
    assert_eq!(draft.req.entity, "window");
    assert_eq!(draft.req.action, "open");
    assert_eq!(draft.req.expected_version, 1);
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"window-1","status":"open","version":2},"context":{}}"#,
    );
    let port = port_for(rec.clone());
    let opened = run(port.command_benefit(&draft.req, &draft.key)).expect("window opened");
    assert_eq!(opened.id, "window-1");
    assert_eq!(opened.status, "open");
    assert_eq!(opened.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(
        header_on(&calls[0], "idempotency-key"),
        Some(draft.key.as_str())
    );
    for (name, value) in [
        ("x-erpx-context-company", "co9"),
        ("x-erpx-context-assignment", "asg9"),
        ("x-erpx-context-revision", "11"),
        ("x-erpx-context-assignment-version", "5"),
        ("x-erpx-workspace-branch", "chiang-mai"),
        ("x-erpx-workspace-department", "people-ops"),
        ("x-erpx-context-user", "user-1"),
        ("x-erpx-context-permissions", "benefits.review"),
    ] {
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count(),
            1,
            "{name} must be stamped exactly once"
        );
        assert_eq!(header_on(&calls[0], name), Some(value));
    }
    let body = posted_body(&calls[0]);
    assert_eq!(body["entity"], "window");
    assert_eq!(body["id"], "window-1");
    assert_eq!(body["action"], "open");
    assert_eq!(body["expectedVersion"], 1);
    let mut own = sample_benefits();
    own.windows = vec![sample_window("user-1", "draft")];
    let rec_denied = Rec::new(200, "{}");
    let _port_denied = port_for(rec_denied.clone());
    assert_eq!(
        plan_benefit_record_action(
            &None,
            &own,
            "window",
            "window-1",
            "open",
            "Open enrollment window",
            "",
        ),
        None
    );
    assert!(rec_denied.calls().is_empty());
    let mut no_review = sample_benefits();
    no_review.windows = vec![sample_window("user-2", "draft")];
    no_review.can_review = false;
    assert_eq!(
        plan_benefit_record_action(
            &None,
            &no_review,
            "window",
            "window-1",
            "open",
            "Open enrollment window",
            "",
        ),
        None
    );
    assert!(rec_denied.calls().is_empty());
    let mut election_ws = sample_benefits();
    election_ws.dependents[0].status = "verified".to_owned();
    election_ws.windows = vec![sample_window("user-2", "draft")];
    let form = BenefitElectionForm {
        plan_id: "plan-1".to_owned(),
        window_id: "window-1".to_owned(),
        dependent_ids: vec!["dependent-1".to_owned()],
    };
    let rec_election_denied = Rec::new(200, "{}");
    let _port_election_denied = port_for(rec_election_denied.clone());
    assert_eq!(plan_benefit_election(&None, &election_ws, &form), None);
    assert!(rec_election_denied.calls().is_empty());
    election_ws.windows = vec![sample_window("user-2", "open")];
    let election =
        plan_benefit_election(&None, &election_ws, &form).expect("election plan");
    let rec_election = Rec::new(
        200,
        r#"{"data":{"id":"election-1","status":"elected","version":1},"context":{}}"#,
    );
    let port_election = port_for(rec_election.clone());
    let created = run(
        port_election.create_benefit_election(&election.req, &election.key),
    )
    .expect("election created");
    assert_eq!(created.status, "elected");
    let calls = rec_election.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co9"));
    assert_eq!(
        header_on(&calls[0], "x-erpx-workspace-branch"),
        Some("chiang-mai")
    );
    assert_eq!(
        header_on(&calls[0], "x-erpx-context-assignment"),
        Some("asg9")
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["windowId"], "window-1");
    assert_eq!(body["windowVersion"], 1);
}

#[test]
fn benefit_plan_and_clearance_deep_links_restore_only_matching_records() {
    let mut workspace = sample_benefits();
    workspace.elections[1].id = "election-2".to_owned();
    let mut foreign = sample_election("elected");
    foreign.id = "election-9".to_owned();
    foreign.plan_id = "plan-2".to_owned();
    workspace.elections.push(foreign);
    let plan = selected_benefit_plan(&workspace, "plan-1").expect("linked plan");
    assert_eq!(plan.name, "Health Plus");
    assert!(selected_benefit_plan(&workspace, "plan-2").is_none());
    assert!(selected_benefit_plan(&workspace, "").is_none());
    assert!(selected_benefit_plan(&workspace, " plan-1").is_none());
    let enrolled: Vec<&str> = benefit_plan_elections(&workspace, "plan-1")
        .iter()
        .map(|election| election.id.as_str())
        .collect();
    assert_eq!(enrolled, vec!["election-1", "election-2"]);
    assert_eq!(benefit_plan_elections(&workspace, "plan-2").len(), 1);
    assert!(benefit_plan_elections(&workspace, "missing").is_empty());
    let data = LifecycleData {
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
                case_id: None,
                clearance_type: Some("kit".to_owned()),
                title: "Kit".to_owned(),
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
    };
    let case = selected_clearance_case(&data, "case-1").expect("linked case");
    assert_eq!(case.person_id, "person-1");
    assert!(selected_clearance_case(&data, "missing").is_none());
    assert!(selected_clearance_case(&data, "").is_none());
    let tasks: Vec<&str> = clearance_case_tasks(&data, "case-1")
        .iter()
        .map(|task| task.id.as_str())
        .collect();
    assert_eq!(tasks, vec!["task-1"]);
    assert!(clearance_case_tasks(&data, "missing").is_empty());
    assert_eq!(
        clearance_owner_flags(&data.clearance_owners[0]),
        vec!["payroll", "equipment"]
    );
    let unflagged = LifecycleOwner {
        payroll: false,
        equipment: false,
        ..data.clearance_owners[0].clone()
    };
    assert!(clearance_owner_flags(&unflagged).is_empty());
}

#[test]
fn http_benefit_plan_record_restores_allowed_plan_and_rejects_wrong_id_and_tenant() {
    let rec = Rec::new(200, &benefits_body());
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((scope, run(port.get_benefits(false))));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    match scoped_view(paired.as_ref(), scope) {
        View::Ready(found) => {
            let plan = selected_benefit_plan(found, "plan-1").expect("allowed plan");
            assert_eq!(plan.name, "Health Plus");
            assert_eq!(plan.provider, "Acme Insurance");
            assert_eq!(plan.status, "published");
            assert_eq!(plan.version, 2);
            assert!(selected_benefit_plan(found, "plan-2").is_none());
            let enrolled: Vec<&str> = benefit_plan_elections(found, "plan-1")
                .iter()
                .map(|election| election.id.as_str())
                .collect();
            assert_eq!(enrolled, vec!["election-1"]);
        }
        _ => panic!("matching scope must restore the workspace"),
    }
    let foreign_rec = Rec::new(200, &benefits_body());
    let foreign: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            foreign_rec.clone(),
        )
        .with_context(
            Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context"),
        ),
    );
    let foreign_scope = port_scope(&foreign);
    assert_ne!(foreign_scope, scope);
    assert!(matches!(
        scoped_view(paired.as_ref(), foreign_scope),
        View::Wait
    ));
    assert_eq!(
        run(foreign.get_benefits(false)).expect_err("co1 stamped workspace under co2 context"),
        PeopleError::Unavailable("malformed benefits workspace".to_owned())
    );
    let foreign_calls = foreign_rec.calls();
    assert_eq!(foreign_calls.len(), 1);
    assert_eq!(
        foreign_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/globex/benefits"
    );
    assert_eq!(
        header_on(&foreign_calls[0], "x-erpx-context-company"),
        Some("co2")
    );
    let mut own_data = benefits_value();
    for key in ["plans", "windows", "dependents", "elections"] {
        own_data[key][0]["company_id"] = serde_json::json!("co2");
    }
    let own_rec = Rec::new(
        200,
        &serde_json::json!({"data": own_data, "context": {}}).to_string(),
    );
    let own: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            own_rec.clone(),
        )
        .with_context(
            Context::new("co2", "asg2", 1, 1, None, None).expect("own context"),
        ),
    );
    let own_workspace = run(own.get_benefits(false)).expect("co2 stamped workspace");
    assert_eq!(own_workspace.plans.len(), 1);
    assert_eq!(own_workspace.plans[0].name, "Health Plus");
    assert_eq!(own_rec.calls().len(), 1);
}

#[test]
fn http_benefit_enrollment_record_restores_allowed_election_and_rejects_wrong_id_and_tenant() {
    let rec = Rec::new(200, &benefits_body());
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((scope, run(port.get_benefits(false))));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-benefits-personal"), None);
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    match scoped_view(paired.as_ref(), scope) {
        View::Ready(found) => {
            let rows = election_rows(found);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "election-1");
            assert_eq!(rows[0].title, "Health Plus");
            assert_eq!(rows[0].sub, "Ada Lovelace · elected · 2026-02-01");
            assert_eq!(rows[0].amount, "500.00 THB");
            assert_eq!(election_row(&found.elections[0]), rows[0]);
            assert_eq!(election_statuses_of(found), vec!["elected"]);
            let matched = filter_elections(found, "health", "");
            assert_eq!(matched.len(), 1);
            assert_eq!(matched[0].id, "election-1");
            assert_eq!(matched[0].employee_name, "Ada Lovelace");
            assert!(filter_elections(found, "election-9", "").is_empty());
            assert!(filter_elections(found, "", "submitted").is_empty());
            assert_eq!(
                found
                    .elections
                    .iter()
                    .filter(|item| item.plan_id == "plan-1")
                    .count(),
                1
            );
            assert!(
                found
                    .elections
                    .iter()
                    .all(|item| item.plan_id != "plan-9")
            );
        }
        _ => panic!("matching scope must restore the enrollments workspace"),
    }
    let detail_rec = Rec::new(200, &benefit_detail_body("election-1", "election-1"));
    let detail_port = http(detail_rec.clone());
    let detail = run(detail_port.get_benefit_detail("election-1")).expect("enrollment detail");
    assert!(selected_benefit(&detail, "election-1"));
    assert!(!selected_benefit(&detail, "election-9"));
    assert_eq!(detail.election.employee_name, "Ada Lovelace");
    assert_eq!(detail.election.status, "elected");
    let detail_calls = detail_rec.calls();
    assert_eq!(detail_calls.len(), 1);
    assert_eq!(
        detail_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits/election-1"
    );
    let mut foreign_data = benefits_value();
    foreign_data["elections"][0]["company_id"] = serde_json::json!("co2");
    let foreign_body = serde_json::json!({"data": foreign_data, "context": {}}).to_string();
    let foreign_list = http(Rec::new(200, &foreign_body));
    assert_eq!(
        run(foreign_list.get_benefits(false))
            .expect_err("co2 stamped enrollment under co1 context"),
        PeopleError::Unavailable("malformed benefits workspace".to_owned())
    );
    let foreign_rec = Rec::new(200, &benefit_detail_body("election-1", "election-1"));
    let foreign_detail = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        foreign_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context"));
    assert_eq!(
        run(foreign_detail.get_benefit_detail("election-1"))
            .expect_err("co1 stamped enrollment under co2 context"),
        PeopleError::Unavailable("malformed benefit detail".to_owned())
    );
    let foreign_port: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            Rec::new(200, &benefits_body()),
        )
        .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context")),
    );
    let foreign_scope = port_scope(&foreign_port);
    assert_ne!(foreign_scope, scope);
    assert!(matches!(
        scoped_view(paired.as_ref(), foreign_scope),
        View::Wait
    ));
    let mut own_data = benefits_value();
    for key in ["plans", "windows", "dependents", "elections"] {
        own_data[key][0]["company_id"] = serde_json::json!("co2");
    }
    let own_rec = Rec::new(
        200,
        &serde_json::json!({"data": own_data, "context": {}}).to_string(),
    );
    let own = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        own_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("own context"));
    let own_workspace = run(own.get_benefits(false)).expect("co2 stamped enrollments");
    assert_eq!(own_workspace.elections.len(), 1);
    assert_eq!(own_workspace.elections[0].id, "election-1");
    assert_eq!(own_workspace.elections[0].employee_name, "Ada Lovelace");
    assert_eq!(own_rec.calls().len(), 1);
}

#[test]
fn payroll_month_link_rejects_non_calendar_ids_and_restores_currency_row() {
    assert!(payroll_month_ok("2026-01"));
    assert!(payroll_month_ok("2026-12"));
    for rejected in ["2026-00", "2026-13", "2026-1", "26-01", "", "2026-01 ", "foreign-slug"] {
        assert!(!payroll_month_ok(rejected), "{rejected} must be denied");
    }
    let row = |currency: &str, net_minor: i64| PayrollMonthRow {
        pay_month: "2026-01".to_owned(),
        currency: currency.to_owned(),
        run_count: 2,
        headcount: 3,
        gross_minor: net_minor + 10_000,
        deductions_minor: 10_000,
        employer_cost_minor: 5_000,
        net_minor,
    };
    let rows = vec![row("THB", 90_000), row("USD", 2_500), row("THB", 91_000)];
    assert_eq!(payroll_month_currencies(&rows), vec!["THB", "USD"]);
    let picked = payroll_month_row(&rows, " USD ").expect("restored currency row");
    assert_eq!(picked.pay_month, "2026-01");
    assert_eq!(picked.net_minor, 2_500);
    assert!(payroll_month_row(&rows, "EUR").is_none());
    assert!(payroll_month_row(&rows, "").is_none());
    let titles: Vec<String> = payroll_month_rows(&rows)
        .iter()
        .map(|listed| listed.title.clone())
        .collect();
    assert_eq!(titles, vec!["Posted payroll · 2026-01"; 3]);
}

#[test]
fn http_payroll_month_record_pins_month_and_tenant() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"pay_month":"2026-01","currency":"THB","run_count":2,"headcount":3,"gross_minor":100000,"deductions_minor":10000,"employer_cost_minor":5000,"net_minor":90000},{"pay_month":"2026-01","currency":"USD","run_count":1,"headcount":1,"gross_minor":2500,"deductions_minor":0,"employer_cost_minor":0,"net_minor":2500}]}"#,
    );
    let port = http(rec.clone());
    let rows = run(port.get_payroll_month("2026-01")).expect("payroll month");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].pay_month, "2026-01");
    assert_eq!(rows[0].currency, "THB");
    assert_eq!(rows[0].run_count, 2);
    assert_eq!(rows[0].headcount, 3);
    assert_eq!(rows[0].gross_minor, 100_000);
    assert_eq!(rows[0].deductions_minor, 10_000);
    assert_eq!(rows[0].employer_cost_minor, 5_000);
    assert_eq!(rows[0].net_minor, 90_000);
    assert_eq!(payroll_month_currencies(&rows), vec!["THB", "USD"]);
    assert_eq!(
        payroll_month_row(&rows, "USD").expect("usd row").net_minor,
        2_500
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/summary?payMonth=2026-01"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    let wrong_month = r#"{"data":[{"pay_month":"2026-02","currency":"THB","run_count":1,"headcount":1,"gross_minor":1,"deductions_minor":0,"employer_cost_minor":0,"net_minor":1}]}"#;
    let port = http(Rec::new(200, wrong_month));
    let err = run(port.get_payroll_month("2026-01")).expect_err("foreign month must not open");
    assert!(
        matches!(err, PeopleError::Unavailable(_)),
        "wrong month gave {err:?}"
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_payroll_month("2026-01")).expect_err("foreign tenant must not open"),
        PeopleError::Forbidden("No access".to_owned())
    );
}

#[test]
fn http_payroll_run_record_restores_allowed_run_and_rejects_wrong_id_and_tenant() {
    let body = r#"{"data":{"run":{"id":"run-1","pay_group_id":"group-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","mode":"production","version":3,"totals_json":"{\"net\":5000}"},"items":[]},"context":{}}"#;
    let rec = Rec::new(200, body);
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((scope, run(port.get_run("run-1"))));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    match scoped_view(paired.as_ref(), scope) {
        View::Ready(Some(found)) => {
            assert!(selected_run(found, "run-1"));
            assert!(!selected_run(found, "run-9"));
            assert_eq!(found.id, "run-1");
            assert_eq!(found.state, "posted");
            assert_eq!(found.version, 3);
            assert_eq!(found.net_minor, Some(5_000));
            assert_eq!(run_title(found), "2026-02-10");
        }
        _ => panic!("matching scope must restore the payroll run"),
    }
    let detail_rec = Rec::new(200, body);
    let detail_port = http(detail_rec.clone());
    let detail = run(detail_port.get_run_detail("run-1"))
        .expect("run detail")
        .expect("some detail");
    assert_eq!(detail.id, "run-1");
    assert_eq!(detail.state, "posted");
    assert_eq!(detail.mode, "production");
    assert_eq!(detail.version, 3);
    assert_eq!(detail.net_minor, Some(5_000));
    let detail_calls = detail_rec.calls();
    assert_eq!(detail_calls.len(), 1);
    assert_eq!(
        detail_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1"
    );
    assert_eq!(
        header_on(&detail_calls[0], "x-erpx-context-company"),
        Some("co1")
    );
    let wrong_id_body = body.replace(r#""id":"run-1""#, r#""id":"run-2""#);
    let wrong_id_port = http(Rec::new(200, &wrong_id_body));
    assert_eq!(
        run(wrong_id_port.get_run("run-1")).expect_err("run id mismatch must fail closed"),
        PeopleError::Unavailable("run id mismatch".to_owned())
    );
    let wrong_id_detail_port = http(Rec::new(200, &wrong_id_body));
    assert_eq!(
        run(wrong_id_detail_port.get_run_detail("run-1"))
            .expect_err("detail id mismatch must fail closed"),
        PeopleError::Unavailable("run id mismatch".to_owned())
    );
    let absent_rec = Rec::new(
        404,
        r#"{"error":{"code":"PAYROLL_RUN_NOT_FOUND","message":"Payroll run not found."}}"#,
    );
    let absent_port = http(absent_rec.clone());
    assert_eq!(
        run(absent_port.get_run_detail("run-9")).expect("scoped read"),
        None
    );
    assert_eq!(
        absent_rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-9"
    );
    let foreign: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            Rec::new(200, body),
        )
        .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context")),
    );
    let foreign_scope = port_scope(&foreign);
    assert_ne!(foreign_scope, scope);
    assert!(matches!(
        scoped_view(paired.as_ref(), foreign_scope),
        View::Wait
    ));
    let foreign_rec = Rec::new(
        404,
        r#"{"error":{"code":"PAYROLL_RUN_NOT_FOUND","message":"Payroll run not found."}}"#,
    );
    let foreign_port = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        foreign_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context"));
    assert_eq!(
        run(foreign_port.get_run_detail("run-1")).expect("scoped read"),
        None
    );
    let foreign_calls = foreign_rec.calls();
    assert_eq!(foreign_calls.len(), 1);
    assert_eq!(
        foreign_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/globex/people/payroll/runs/run-1"
    );
    assert_eq!(
        header_on(&foreign_calls[0], "x-erpx-context-company"),
        Some("co2")
    );
    let own_rec = Rec::new(200, body);
    let own_port = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        own_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("own context"));
    let own_detail = run(own_port.get_run_detail("run-1"))
        .expect("own run detail")
        .expect("some detail");
    assert_eq!(own_detail.id, "run-1");
    assert_eq!(own_detail.mode, "production");
    assert_eq!(own_rec.calls().len(), 1);
}

#[test]
fn http_run_readiness_restores_selected_run_and_denies_missing_grant() {
    let digest = "b".repeat(64);
    let body = r#"{"data":{"runId":"run-1","status":"preview","version":3,"inputDigest":"DIGEST","readyToCalculate":false,"readyToSubmit":false,"readyToApprove":false,"sourceFresh":true,"blockers":[{"code":"PERIOD_OPEN","message":"Payroll preview is available after the work period closes."},{"code":"COMPENSATION_MISSING","message":"Approved compensation is missing for Bea.","href":"/people/person-9"}]}}"#
        .replace("DIGEST", &digest);
    let rec = Rec::new(200, &body);
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((scope, run(port.get_run_readiness("run-1"))));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1/readiness"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    match scoped_view(paired.as_ref(), scope) {
        View::Ready(Some(found)) => {
            assert_eq!(found.run_id, "run-1");
            assert_ne!(found.run_id, "run-9");
            assert_eq!(found.status, "preview");
            assert_eq!(found.version, 3);
            assert_eq!(found.input_digest.as_deref(), Some(digest.as_str()));
            assert!(!found.ready_to_calculate);
            assert!(!found.ready_to_submit);
            assert!(!found.ready_to_approve);
            assert!(found.source_fresh);
            assert_eq!(found.blockers.len(), 2);
            assert_eq!(found.blockers[0].code, "PERIOD_OPEN");
            assert!(found.blockers[0].href.is_none());
            assert_eq!(found.blockers[1].code, "COMPENSATION_MISSING");
            assert_eq!(
                found.blockers[1].href.as_deref(),
                Some("/people/person-9")
            );
        }
        _ => panic!("matching scope must restore the selected run readiness"),
    }
    let foreign: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            Rec::new(200, &body),
        )
        .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context")),
    );
    let foreign_scope = port_scope(&foreign);
    assert_ne!(foreign_scope, scope);
    assert!(matches!(
        scoped_view(paired.as_ref(), foreign_scope),
        View::Wait
    ));
    let wrong_id_body = body.replace(r#""runId":"run-1""#, r#""runId":"run-2""#);
    let wrong_id_port = http(Rec::new(200, &wrong_id_body));
    assert_eq!(
        run(wrong_id_port.get_run_readiness("run-1"))
            .expect_err("readiness run id mismatch must fail closed"),
        PeopleError::Unavailable("readiness run id mismatch".to_owned())
    );
    let absent_rec = Rec::new(
        404,
        r#"{"error":{"code":"PAYROLL_RUN_NOT_FOUND","message":"Payroll run not found."}}"#,
    );
    let absent_port = http(absent_rec.clone());
    assert_eq!(
        run(absent_port.get_run_readiness("run-9")).expect("scoped read"),
        None
    );
    assert_eq!(
        absent_rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-9/readiness"
    );
    let denied_port: Arc<dyn PeoplePort> = Arc::new(http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant payroll read access."}}"#,
    )));
    let denied_scope = port_scope(&denied_port);
    let denied_paired = Some((denied_scope, run(denied_port.get_run_readiness("run-1"))));
    match scoped_view(denied_paired.as_ref(), denied_scope) {
        View::Fail(error) => {
            assert_eq!(
                error,
                &PeopleError::Forbidden(
                    "Your selected role does not grant payroll read access.".to_owned()
                )
            );
            assert_eq!(
                error_line(error),
                "Your selected role does not grant payroll read access."
            );
            assert!(!retryable(error));
        }
        _ => panic!("missing payroll grant must fail closed, not select readiness"),
    }
}

#[test]
fn move_review_access_and_graph_navigation_validate_foreign_targets() {
    assert!(move_review_pair_ok("person", "position"));
    assert!(move_review_pair_ok("position", "department"));
    assert!(move_review_pair_ok("position", "level"));
    assert!(move_review_pair_ok("department", "branch"));
    assert!(move_review_pair_ok(" position ", " level "));
    assert!(!move_review_pair_ok("person", "department"));
    assert!(!move_review_pair_ok("person", "level"));
    assert!(!move_review_pair_ok("person", "branch"));
    assert!(!move_review_pair_ok("position", "branch"));
    assert!(!move_review_pair_ok("position", "position"));
    assert!(!move_review_pair_ok("department", "department"));
    assert!(!move_review_pair_ok("department", "level"));
    assert!(!move_review_pair_ok("department", "position"));
    assert!(!move_review_pair_ok("company", "branch"));
    assert!(!move_review_pair_ok("", "position"));
    assert!(!move_review_pair_ok("position", ""));
    assert!(move_review_supported("position", "level"));
    assert!(move_review_supported("position", "department"));
    assert!(!move_review_supported("person", "position"));
    assert!(!move_review_supported("person", "level"));
    assert!(!move_review_supported("department", "branch"));
    assert!(!move_review_supported("department", "level"));
    assert!(!move_review_supported("position", "branch"));
    let form = move_review_form("position", " pos-1 ", "department", " dept-1")
        .expect("supported move review");
    assert_eq!(form.position_id, "pos-1");
    assert_eq!(form.target_kind, "department");
    assert_eq!(form.target_id, "dept-1");
    assert_eq!(form.timezone, "Asia/Bangkok");
    assert!(move_review_form("person", "pos-1", "position", "dept-1").is_none());
    assert!(move_review_form("person", "person-1", "position", "pos-1").is_none());
    assert!(move_review_form("department", "dept-1", "branch", "main-1").is_none());
    assert!(move_review_form("position", "", "department", "dept-1").is_none());
    assert!(move_review_form("position", "pos-1", "branch", "dept-1").is_none());
    assert!(access_view_ok(""));
    assert!(access_view_ok("users"));
    assert!(access_view_ok(" organizations "));
    assert!(!access_view_ok("foreign"));
    assert_eq!(access_view_kind("users"), Some("person"));
    assert_eq!(access_view_kind("teams"), Some("group"));
    assert_eq!(access_view_kind("organizations"), Some("identity"));
    assert_eq!(access_view_kind("roles"), None);
    assert_eq!(access_view_kind(""), None);
    assert_eq!(graph_kinds(false), vec!["skill"]);
    assert_eq!(graph_kinds(true), vec!["pay", "skill", "work"]);
    assert_eq!(graph_default_kind(false), "skill");
    assert_eq!(graph_default_kind(true), "pay");
    assert!(!graph_kind_ok("pay", false));
    assert!(graph_kind_ok("skill", false));
    assert!(graph_kind_ok(" pay ", true));
    assert!(!graph_kind_ok("foreign", true));
}

#[test]
fn http_users_access_organizations_shows_only_identity_and_rejects_foreign_detail() {
    fn entry(id: &str, kind: &str, label: &str, node: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "kind": kind, "label": label, "email": serde_json::Value::Null,
            "userId": serde_json::Value::Null, "personId": serde_json::Value::Null,
            "connectionId": "conn-1", "externalId": serde_json::Value::Null,
            "source": "ERPX", "status": "active", "account": "Directory object",
            "sync": "Local record", "accessStatus": serde_json::Value::Null,
            "nodes": [node]
        })
    }
    let identity = entry("identity:org-1", "identity", "Partner Org", "company-1");
    let page_body = serde_json::json!({"data": {"items": [
        entry("group:grp-1", "group", "Operators", "company-1"),
        identity.clone(),
        entry("person:person-1", "person", "Ada Lovelace", "company-1")
    ], "total": 3, "nextCursor": serde_json::Value::Null}})
    .to_string();
    let rec = Rec::new(200, &page_body);
    let port = http(rec.clone());
    let page = run(port.list_access_entries("company-1", "", "")).expect("access page");
    assert_eq!(page.items.len(), 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/entries?node=company-1&q="
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    let shown = filter_access_entries(&page.items, "organizations");
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, "identity:org-1");
    assert_eq!(shown[0].kind, "identity");
    assert_eq!(shown[0].label, "Partner Org");
    let detail_body = serde_json::json!({"data": {
        "entry": identity, "assignments": [], "memberships": [], "linked": [],
        "groups": [], "mappings": []
    }})
    .to_string();
    let rec = Rec::new(200, &detail_body);
    let port = http(rec.clone());
    let detail = run(port.get_access_detail("identity:org-1")).expect("identity detail");
    assert_eq!(detail.entry.id, "identity:org-1");
    assert_eq!(detail.entry.kind, "identity");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/objects/identity%3Aorg-1"
    );
    let foreign_body = serde_json::json!({"data": {
        "entry": entry("identity:foreign-1", "identity", "Foreign Org", "company-9"),
        "assignments": [], "memberships": [], "linked": [], "groups": [], "mappings": []
    }})
    .to_string();
    let port = http(Rec::new(200, &foreign_body));
    assert_eq!(
        run(port.get_access_detail("identity:org-1"))
            .expect_err("foreign identity detail must fail closed"),
        PeopleError::Unavailable("malformed access detail".into())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ACCESS_OBJECT_NOT_FOUND","message":"This object is unavailable in your selected work context."}}"#,
    ));
    assert_eq!(
        run(port.get_access_detail("identity:foreign-1"))
            .expect_err("foreign tenant object must not resolve"),
        PeopleError::NotFound
    );
}

#[test]
fn http_save_level_leave_default_scoped_receipt_and_denials() {
    fn req() -> LevelLeaveSave {
        LevelLeaveSave {
            level_id: "lvl-1".to_owned(),
            annual_days: 12.5,
            sick_days: 30.0,
            expected_version: 2,
        }
    }
    let rec = Rec::new(
        201,
        r#"{"data":{"id":"level-leave-wire-key-1","version":3,"policyVersionId":"pol-1"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.save_level_leave_default(&req(), "wire-key-1")).expect("saved");
    assert_eq!(done.id, "level-leave-wire-key-1");
    assert_eq!(done.version, 3);
    assert_eq!(done.policy_version_id, "pol-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/organization/levels/lvl-1/default-leave"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("wire-key-1"));
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["annualDays"], 12.5);
    assert_eq!(body["sickDays"], 30.0);
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body.as_object().map(|value| value.len()), Some(3));
    for body in [
        r#"{"data":{"id":"level-leave-foreign-key","version":3,"policyVersionId":"pol-1"}}"#,
        r#"{"data":{"id":"level-leave-wire-key-1","version":2,"policyVersionId":"pol-1"}}"#,
        r#"{"data":{"id":"level-leave-wire-key-1","version":4,"policyVersionId":"pol-1"}}"#,
    ] {
        let port = http(Rec::new(201, body));
        let err = run(port.save_level_leave_default(&req(), "wire-key-1"))
            .expect_err("mismatched receipt must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.save_level_leave_default(&req(), "wire-key-1")).expect_err("denied save"),
        PeopleError::Forbidden("No access".to_owned())
    );
}

#[test]
fn http_department_explorer_detail_canonicalizes_route_sections() {
    let sections = [
        ("overview", "Overview"),
        ("people", "People"),
        ("positions", "Positions"),
        ("approvals", "Approvals"),
    ];
    for (slug, canonical) in sections {
        let body = format!(
            r#"{{"data":{{"selection":{{"kind":"department","id":"dept-1"}},"tab":"{canonical}","tabs":["Overview","People","Positions","Approvals"]}}}}"#
        );
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let detail = run(port.get_explorer_detail("department", "dept-1", slug))
            .expect("department section");
        assert_eq!(detail.kind, "department");
        assert_eq!(detail.id, "dept-1");
        assert_eq!(detail.tab, canonical);
        assert_eq!(
            detail.tabs,
            ["Overview", "People", "Positions", "Approvals"]
                .iter()
                .map(|tab| tab.to_string())
                .collect::<Vec<String>>()
        );
        assert!(can_open_explorer_tab(&detail, canonical));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with(&format!(
            "/api/v1/holdings/acme/people/explorer-detail?kind=department&id=dept-1&tab={slug}"
        )));
        assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    }
    let body = r#"{"data":{"selection":{"kind":"department","id":"dept-1"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
    let port = http(Rec::new(200, body));
    let detail = run(port.get_explorer_detail("department", "dept-1", "Overview"))
        .expect("department canonical");
    assert_eq!(detail.tab, "Overview");
    let wrong_id = r#"{"data":{"selection":{"kind":"department","id":"dept-9"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
    let port = http(Rec::new(200, wrong_id));
    let err = run(port.get_explorer_detail("department", "dept-1", "overview"))
        .expect_err("id echo must pin");
    assert!(matches!(err, PeopleError::Unavailable(_)));
    let unlisted = r#"{"data":{"selection":{"kind":"department","id":"dept-1"},"tab":"Approvals","tabs":["Overview","People","Positions"]}}"#;
    let port = http(Rec::new(200, unlisted));
    let err = run(port.get_explorer_detail("department", "dept-1", "approvals"))
        .expect_err("approvals must be listed");
    assert!(matches!(err, PeopleError::Unavailable(_)));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_explorer_detail("department", "dept-9", "overview"))
            .expect_err("foreign department must not open"),
        PeopleError::NotFound
    );
}

#[test]
fn http_team_explorer_detail_restores_allowed_record_and_rejects_wrong_tenant_and_id() {
    let data = LifecycleData {
        cases: Vec::new(),
        tasks: Vec::new(),
        positions: Vec::new(),
        nodes: vec![
            LifecycleNode {
                id: "team-1".to_owned(),
                name: "Delivery Crew".to_owned(),
                kind: "team".to_owned(),
            },
            LifecycleNode {
                id: "dept-1".to_owned(),
                name: "Operations".to_owned(),
                kind: "department".to_owned(),
            },
        ],
        roster: Vec::new(),
        clearance_owners: Vec::new(),
        can_prepare: false,
        can_manage: true,
        can_review: false,
        settings: LifecycleSettings::default(),
        purchase: None,
    };
    let teams = explorer_rows(&data, "team");
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].id, "team-1");
    assert_eq!(teams[0].title, "Delivery Crew");
    assert_eq!(teams[0].sub, "team");
    let departments: Vec<String> = explorer_rows(&data, "department")
        .iter()
        .map(|row| row.id.clone())
        .collect();
    assert_eq!(departments, vec!["dept-1".to_owned()]);
    let body = r#"{"data":{"selection":{"kind":"team","id":"team-1"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
    let rec = Rec::new(200, body);
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((
        scope,
        "team".to_owned(),
        "team-1".to_owned(),
        "overview".to_owned(),
        run(port.get_explorer_detail("team", "team-1", "overview")),
    ));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/explorer-detail?kind=team&id=team-1&tab=overview"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    let detail = match explorer_view(&paired, scope, "team", "team-1", "overview") {
        Some(Ok(found)) => found,
        _ => panic!("matching scope must restore the team detail"),
    };
    assert_eq!(detail.kind, "team");
    assert_eq!(detail.id, "team-1");
    assert_eq!(detail.tab, "Overview");
    assert_eq!(
        detail
            .tabs
            .iter()
            .map(|tab| tab.as_str())
            .collect::<Vec<&str>>(),
        vec!["Overview", "People", "Positions", "Approvals"]
    );
    assert!(can_open_explorer_tab(detail, "Overview"));
    assert!(!can_open_explorer_tab(detail, "Settings"));
    let foreign: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            Rec::new(200, body),
        )
        .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context")),
    );
    let foreign_scope = port_scope(&foreign);
    assert_ne!(foreign_scope, scope);
    assert!(explorer_view(&paired, foreign_scope, "team", "team-1", "overview").is_none());
    assert!(explorer_view(&paired, scope, "team", "team-9", "overview").is_none());
    assert!(explorer_view(&paired, scope, "department", "team-1", "overview").is_none());
    assert!(explorer_view(&paired, scope, "team", "team-1", "people").is_none());
    let foreign_rec = Rec::new(
        404,
        r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
    );
    let foreign_http = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        foreign_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context"));
    assert_eq!(
        run(foreign_http.get_explorer_detail("team", "team-1", "overview"))
            .expect_err("team from another holding must not open"),
        PeopleError::NotFound
    );
    let foreign_calls = foreign_rec.calls();
    assert_eq!(foreign_calls.len(), 1);
    assert_eq!(
        foreign_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/globex/people/explorer-detail?kind=team&id=team-1&tab=overview"
    );
    assert_eq!(
        header_on(&foreign_calls[0], "x-erpx-context-company"),
        Some("co2")
    );
    let wrong_id = r#"{"data":{"selection":{"kind":"team","id":"team-9"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
    let port = http(Rec::new(200, wrong_id));
    let err = run(port.get_explorer_detail("team", "team-1", "overview"))
        .expect_err("id echo must pin");
    assert!(matches!(err, PeopleError::Unavailable(_)));
}

#[test]
fn http_position_explorer_detail_restores_allowed_record_and_rejects_wrong_tenant_and_id() {
    let data = LifecycleData {
        cases: Vec::new(),
        tasks: Vec::new(),
        positions: vec![LifecyclePosition {
            id: "pos-1".to_owned(),
            title: "Engineer".to_owned(),
            version: 2,
            package_id: None,
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            level_id: Some("level-1".to_owned()),
            active: true,
        }],
        nodes: Vec::new(),
        roster: Vec::new(),
        clearance_owners: Vec::new(),
        can_prepare: false,
        can_manage: true,
        can_review: false,
        settings: LifecycleSettings::default(),
        purchase: None,
    };
    let positions = explorer_rows(&data, "position");
    assert_eq!(positions.len(), 1);
    assert_eq!(positions[0].id, "pos-1");
    assert_eq!(positions[0].title, "Engineer");
    assert_eq!(positions[0].sub, "level-1");
    let body = r#"{"data":{"selection":{"kind":"position","id":"pos-1"},"tab":"Overview","tabs":["Overview","People","Compensation","History"]}}"#;
    let rec = Rec::new(200, body);
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((
        scope,
        "position".to_owned(),
        "pos-1".to_owned(),
        "overview".to_owned(),
        run(port.get_explorer_detail("position", "pos-1", "overview")),
    ));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/explorer-detail?kind=position&id=pos-1&tab=overview"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    let detail = match explorer_view(&paired, scope, "position", "pos-1", "overview") {
        Some(Ok(found)) => found,
        _ => panic!("matching scope must restore the position detail"),
    };
    assert_eq!(detail.kind, "position");
    assert_eq!(detail.id, "pos-1");
    assert_eq!(detail.tab, "Overview");
    assert_eq!(
        detail
            .tabs
            .iter()
            .map(|tab| tab.as_str())
            .collect::<Vec<&str>>(),
        vec!["Overview", "People", "Compensation", "History"]
    );
    assert!(can_open_explorer_tab(detail, "Compensation"));
    assert!(!can_open_explorer_tab(detail, "Settings"));
    let foreign: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            Rec::new(200, body),
        )
        .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context")),
    );
    let foreign_scope = port_scope(&foreign);
    assert_ne!(foreign_scope, scope);
    assert!(explorer_view(&paired, foreign_scope, "position", "pos-1", "overview").is_none());
    assert!(explorer_view(&paired, scope, "position", "pos-9", "overview").is_none());
    assert!(explorer_view(&paired, scope, "department", "pos-1", "overview").is_none());
    assert!(explorer_view(&paired, scope, "position", "pos-1", "people").is_none());
    let foreign_rec = Rec::new(
        404,
        r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
    );
    let foreign_http = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        foreign_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context"));
    assert_eq!(
        run(foreign_http.get_explorer_detail("position", "pos-1", "overview"))
            .expect_err("position from another holding must not open"),
        PeopleError::NotFound
    );
    let foreign_calls = foreign_rec.calls();
    assert_eq!(foreign_calls.len(), 1);
    assert_eq!(
        foreign_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/globex/people/explorer-detail?kind=position&id=pos-1&tab=overview"
    );
    assert_eq!(
        header_on(&foreign_calls[0], "x-erpx-context-company"),
        Some("co2")
    );
    let wrong_id = r#"{"data":{"selection":{"kind":"position","id":"pos-9"},"tab":"Overview","tabs":["Overview","People","Compensation","History"]}}"#;
    let port = http(Rec::new(200, wrong_id));
    let err = run(port.get_explorer_detail("position", "pos-1", "overview"))
        .expect_err("id echo must pin");
    assert!(matches!(err, PeopleError::Unavailable(_)));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_explorer_detail("position", "pos-9", "overview"))
            .expect_err("foreign position must not open"),
        PeopleError::NotFound
    );
}

#[test]
fn http_company_explorer_detail_restores_allowed_record_and_rejects_wrong_tenant_and_id() {
    let data = LifecycleData {
        cases: Vec::new(),
        tasks: Vec::new(),
        positions: Vec::new(),
        nodes: vec![
            LifecycleNode {
                id: "co-1".to_owned(),
                name: "Acme".to_owned(),
                kind: "company".to_owned(),
            },
            LifecycleNode {
                id: "dept-1".to_owned(),
                name: "Operations".to_owned(),
                kind: "department".to_owned(),
            },
        ],
        roster: Vec::new(),
        clearance_owners: Vec::new(),
        can_prepare: false,
        can_manage: true,
        can_review: false,
        settings: LifecycleSettings::default(),
        purchase: None,
    };
    let companies = explorer_rows(&data, "company");
    assert_eq!(companies.len(), 1);
    assert_eq!(companies[0].id, "co-1");
    assert_eq!(companies[0].title, "Acme");
    assert_eq!(companies[0].sub, "company");
    let departments: Vec<String> = explorer_rows(&data, "department")
        .iter()
        .map(|row| row.id.clone())
        .collect();
    assert_eq!(departments, vec!["dept-1".to_owned()]);
    let body = r#"{"data":{"selection":{"kind":"company","id":"co-1"},"tab":"Overview","tabs":["Overview","People","Positions","Changes","Settings"]}}"#;
    let rec = Rec::new(200, body);
    let port: Arc<dyn PeoplePort> = Arc::new(http(rec.clone()));
    let scope = port_scope(&port);
    let paired = Some((
        scope,
        "company".to_owned(),
        "co-1".to_owned(),
        "overview".to_owned(),
        run(port.get_explorer_detail("company", "co-1", "overview")),
    ));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/explorer-detail?kind=company&id=co-1&tab=overview"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
    let detail = match explorer_view(&paired, scope, "company", "co-1", "overview") {
        Some(Ok(found)) => found,
        _ => panic!("matching scope must restore the company detail"),
    };
    assert_eq!(detail.kind, "company");
    assert_eq!(detail.id, "co-1");
    assert_eq!(detail.tab, "Overview");
    assert_eq!(
        detail
            .tabs
            .iter()
            .map(|tab| tab.as_str())
            .collect::<Vec<&str>>(),
        vec!["Overview", "People", "Positions", "Changes", "Settings"]
    );
    assert!(can_open_explorer_tab(detail, "Changes"));
    assert!(!can_open_explorer_tab(detail, "Approvals"));
    let foreign: Arc<dyn PeoplePort> = Arc::new(
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "globex",
            Vec::new(),
            Rec::new(200, body),
        )
        .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context")),
    );
    let foreign_scope = port_scope(&foreign);
    assert_ne!(foreign_scope, scope);
    assert!(explorer_view(&paired, foreign_scope, "company", "co-1", "overview").is_none());
    assert!(explorer_view(&paired, scope, "company", "co-9", "overview").is_none());
    assert!(explorer_view(&paired, scope, "department", "co-1", "overview").is_none());
    assert!(explorer_view(&paired, scope, "company", "co-1", "people").is_none());
    let foreign_rec = Rec::new(
        404,
        r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
    );
    let foreign_http = HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "globex",
        Vec::new(),
        foreign_rec.clone(),
    )
    .with_context(Context::new("co2", "asg2", 1, 1, None, None).expect("foreign context"));
    assert_eq!(
        run(foreign_http.get_explorer_detail("company", "co-1", "overview"))
            .expect_err("company from another holding must not open"),
        PeopleError::NotFound
    );
    let foreign_calls = foreign_rec.calls();
    assert_eq!(foreign_calls.len(), 1);
    assert_eq!(
        foreign_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/globex/people/explorer-detail?kind=company&id=co-1&tab=overview"
    );
    assert_eq!(
        header_on(&foreign_calls[0], "x-erpx-context-company"),
        Some("co2")
    );
    let wrong_id = r#"{"data":{"selection":{"kind":"company","id":"co-9"},"tab":"Overview","tabs":["Overview","People","Positions","Changes","Settings"]}}"#;
    let port = http(Rec::new(200, wrong_id));
    let err = run(port.get_explorer_detail("company", "co-1", "overview"))
        .expect_err("id echo must pin");
    assert!(matches!(err, PeopleError::Unavailable(_)));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_explorer_detail("company", "co-9", "overview"))
            .expect_err("foreign company must not open"),
        PeopleError::NotFound
    );
}

#[test]
fn http_hr_settings_pay_groups_allowed_record_and_denials() {
    let rec = Rec::queued(vec![
        ok(r#"{"data":{"topics":["levels","pay-groups"]}}"#.to_owned()),
        ok(
            r#"{"data":{"topic":"pay-groups","groups":[{"id":"group-1","name":"Monthly salaries","currency":"THB"},{"id":"group-2","name":"Weekly wages","currency":"THB"}]}}"#
                .to_owned(),
        ),
    ]);
    let port = http(rec.clone());
    let topics = run(port.list_hr_topics()).expect("hr topics");
    assert_eq!(topics, vec!["levels".to_owned(), "pay-groups".to_owned()]);
    assert!(can_open_hr_topic(&topics, "pay-groups"));
    assert!(can_open_hr_topic(&topics, " pay-groups "));
    assert!(!can_open_hr_topic(&topics, "leave"));
    let data = run(port.get_hr_topic("pay-groups")).expect("pay groups");
    assert_eq!(data.topic, "pay-groups");
    assert_eq!(data.rows.len(), 2);
    assert_eq!(data.rows[0].id, "group-1");
    assert_eq!(data.rows[0].label, "Monthly salaries");
    assert_eq!(data.rows[0].sub, "THB");
    assert_eq!(data.rows[1].id, "group-2");
    assert_eq!(data.rows[1].label, "Weekly wages");
    let display = hr_topic_rows(&data);
    let titles: Vec<String> = display.iter().map(|row| row.title.clone()).collect();
    assert_eq!(
        titles,
        vec!["Monthly salaries".to_owned(), "Weekly wages".to_owned()]
    );
    let filtered = filter_hr_rows(&data.rows, "weekly");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "group-2");
    assert_eq!(filter_hr_rows(&data.rows, "group-1").len(), 1);
    assert!(filter_hr_rows(&data.rows, "missing").is_empty());
    assert_eq!(filter_hr_rows(&data.rows, "").len(), 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/hr-settings"
    );
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/hr-settings?topic=pay-groups"
    );
    assert_eq!(header_on(&calls[1], "x-erpx-context-company"), Some("co1"));
    let port = http(Rec::new(
        200,
        r#"{"data":{"topic":"levels","groups":[{"id":"group-1","name":"Monthly salaries","currency":"THB"}]}}"#,
    ));
    let err = run(port.get_hr_topic("pay-groups")).expect_err("foreign topic must not open");
    assert!(
        matches!(err, PeopleError::Unavailable(_)),
        "wrong topic gave {err:?}"
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"topic":"pay-groups","groups":[{"name":"Monthly salaries","currency":"THB"}]}}"#,
    ));
    let err = run(port.get_hr_topic("pay-groups")).expect_err("id-less record must not open");
    assert!(
        matches!(err, PeopleError::Unavailable(_)),
        "missing id gave {err:?}"
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_hr_topic("pay-groups")).expect_err("foreign tenant must not open"),
        PeopleError::Forbidden("No access".to_owned())
    );
}

#[derive(Clone)]
struct RecordPaneProps {
    port: Arc<dyn PeoplePort>,
    slug: String,
    id: String,
    section: String,
}

impl PartialEq for RecordPaneProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port)
            && self.slug == other.slug
            && self.id == other.id
            && self.section == other.section
    }
}

fn record_pane_props(port: Arc<dyn PeoplePort>, id: &str, section: &str) -> RecordPaneProps {
    RecordPaneProps {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    }
}

fn record_pane_plan_section(props: RecordPaneProps) -> Element {
    BenefitPlanRecordPaneSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_plan(props: RecordPaneProps) -> Element {
    BenefitPlanRecordPane(props.port, props.slug, props.id)
}

fn record_pane_clearance_section(props: RecordPaneProps) -> Element {
    ClearanceRecordPaneSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_clearance(props: RecordPaneProps) -> Element {
    ClearanceRecordPane(props.port, props.slug, props.id)
}

fn record_pane_payroll_month_section(props: RecordPaneProps) -> Element {
    PayrollMonthRecordSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_payroll_month(props: RecordPaneProps) -> Element {
    PayrollMonthRecord(props.port, props.slug, props.id)
}

fn record_pane_run_section(props: RecordPaneProps) -> Element {
    RunRecordSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_run(props: RecordPaneProps) -> Element {
    RunRecord(props.port, props.slug, props.id)
}

fn record_pane_person_section(props: RecordPaneProps) -> Element {
    PersonRecordSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_payslip_section(props: RecordPaneProps) -> Element {
    PayslipRecordSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_payslip(props: RecordPaneProps) -> Element {
    PayslipRecordPane(props.port, props.slug, props.id)
}

fn record_pane_payslip_record(props: RecordPaneProps) -> Element {
    PayslipRecord(props.port, props.slug, props.id)
}

fn record_pane_benefit_section(props: RecordPaneProps) -> Element {
    BenefitRecordSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_benefit(props: RecordPaneProps) -> Element {
    BenefitRecordPane(props.port, props.slug, props.id)
}

fn record_pane_benefit_record(props: RecordPaneProps) -> Element {
    BenefitRecord(props.port, props.slug, props.id)
}

fn record_pane_texts<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
) -> Vec<String> {
    fn collect(out: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => out.push(value.clone()),
                _ => {}
            }
        }
    }
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Vec::new();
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

fn pane_has(texts: &[String], needle: &str) {
    assert!(
        texts.iter().any(|text| text.contains(needle)),
        "missing {needle:?} in {:?}",
        texts
            .iter()
            .filter(|text| text.len() <= 160)
            .collect::<Vec<_>>()
    );
}

fn pane_lacks(texts: &[String], needle: &str) {
    assert!(
        !texts.iter().any(|text| text.contains(needle)),
        "unexpected {needle:?} in {:?}",
        texts
            .iter()
            .filter(|text| text.len() <= 160)
            .collect::<Vec<_>>()
    );
}

fn record_pane_lifecycle() -> LifecycleData {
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
        tasks: vec![LifecycleTask {
            id: "task-1".to_owned(),
            position_id: None,
            case_id: Some("case-1".to_owned()),
            clearance_type: Some("payroll".to_owned()),
            title: "Payroll check".to_owned(),
            status: "pending".to_owned(),
            version: 1,
            assignee_id: None,
            due_date: None,
        }],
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

fn record_pane_months() -> Vec<PayrollMonthRow> {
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

struct RecordPanePort {
    reads: Arc<AtomicUsize>,
    error: Option<PeopleError>,
    benefits: BenefitWorkspace,
    lifecycle: LifecycleData,
    months: Vec<PayrollMonthRow>,
    other_payslip: bool,
    other_run: bool,
}

impl RecordPanePort {
    fn sample(reads: Arc<AtomicUsize>) -> Self {
        Self {
            reads,
            error: None,
            benefits: sample_benefits(),
            lifecycle: record_pane_lifecycle(),
            months: record_pane_months(),
            other_payslip: false,
            other_run: false,
        }
    }

    fn failing(reads: Arc<AtomicUsize>, error: PeopleError) -> Self {
        Self {
            error: Some(error),
            ..Self::sample(reads)
        }
    }
}

impl PeoplePort for RecordPanePort {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        Box::pin(async { Ok(PersonPage { items: Vec::new() }) })
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let id = id.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = error {
                return Err(error);
            }
            Ok((id == "person-1").then(|| Person {
                id: "person-1".to_owned(),
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                job_title: "Engineer".to_owned(),
                branch: "Bangkok".to_owned(),
                state: "active".to_owned(),
            }))
        })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        Box::pin(async { Ok(RunPage { items: Vec::new() }) })
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let other_run = self.other_run;
        let id = id.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = error {
                return Err(error);
            }
            if other_run && id == "run-1" {
                return Ok(Some(Run {
                    id: "run-other".to_owned(),
                    pay_group_id: "group-1".to_owned(),
                    period_start: "2026-01-01".to_owned(),
                    period_end: "2026-01-31".to_owned(),
                    pay_date: "2026-02-10".to_owned(),
                    currency: "THB".to_owned(),
                    state: "draft".to_owned(),
                    net_minor: Some(100_000),
                    version: 1,
                }));
            }
            Ok((id == "run-1").then(|| Run {
                id: "run-1".to_owned(),
                pay_group_id: "group-1".to_owned(),
                period_start: "2026-01-01".to_owned(),
                period_end: "2026-01-31".to_owned(),
                pay_date: "2026-02-10".to_owned(),
                currency: "THB".to_owned(),
                state: "draft".to_owned(),
                net_minor: Some(100_000),
                version: 1,
            }))
        })
    }

    fn get_benefits<'a>(&'a self, _personal: bool) -> Fut<'a, BenefitWorkspace> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let benefits = self.benefits.clone();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            match error {
                Some(error) => Err(error),
                None => Ok(benefits),
            }
        })
    }

    fn get_lifecycle<'a>(&'a self) -> Fut<'a, LifecycleData> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let lifecycle = self.lifecycle.clone();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            match error {
                Some(error) => Err(error),
                None => Ok(lifecycle),
            }
        })
    }

    fn get_payroll_month<'a>(&'a self, month: &'a str) -> Fut<'a, Vec<PayrollMonthRow>> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let months = self.months.clone();
        let month = month.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            match error {
                Some(error) => Err(error),
                None => Ok(if month == "2026-01" { months } else { Vec::new() }),
            }
        })
    }

    fn get_run_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RunDetail>> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let id = id.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = error {
                return Err(error);
            }
            Ok((id == "run-1").then(|| RunDetail {
                id: "run-1".to_owned(),
                state: "draft".to_owned(),
                mode: "preview".to_owned(),
                version: 1,
                input_digest: Some("a".repeat(64)),
                submitted_by: None,
                approved_by: None,
                posted_by: None,
                adjustment_of_run_id: None,
                net_minor: None,
            }))
        })
    }

    fn get_payslip<'a>(&'a self, id: &'a str) -> Fut<'a, PayslipDetail> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let other_payslip = self.other_payslip;
        let id = id.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = error {
                return Err(error);
            }
            if other_payslip {
                return Ok(sample_payslip_detail(&sample_payslip(
                    "payslip-other",
                    "run-1",
                    "Other Person",
                    120_000,
                )));
            }
            if id == "payslip-1" {
                Ok(sample_payslip_detail(&sample_payslip(
                    "payslip-1",
                    "run-1",
                    "Ada Lovelace",
                    90_000,
                )))
            } else {
                Err(PeopleError::NotFound)
            }
        })
    }

    fn get_benefit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, BenefitDetail> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let id = id.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = error {
                return Err(error);
            }
            if id == "election-1" {
                Ok(sample_benefit_detail("elected"))
            } else {
                Err(PeopleError::NotFound)
            }
        })
    }

    fn list_hr_topics<'a>(&'a self) -> Fut<'a, Vec<String>> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            match error {
                Some(error) => Err(error),
                None => Ok(vec!["levels".to_owned(), "leave".to_owned()]),
            }
        })
    }

    fn get_hr_topic<'a>(&'a self, topic: &'a str) -> Fut<'a, HrTopicData> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let topic = topic.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            match error {
                Some(error) => Err(error),
                None => Ok(HrTopicData {
                    topic: topic.clone(),
                    rows: vec![HrTopicRow {
                        id: "lvl-1".to_owned(),
                        label: "Level 1".to_owned(),
                        sub: "rank 10".to_owned(),
                    }],
                }),
            }
        })
    }

    fn get_explorer_detail<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        tab: &'a str,
    ) -> Fut<'a, ExplorerDetail> {
        let reads = Arc::clone(&self.reads);
        let error = self.error.clone();
        let kind = kind.to_owned();
        let id = id.to_owned();
        let tab = tab.to_owned();
        Box::pin(async move {
            reads.fetch_add(1, Ordering::SeqCst);
            match error {
                Some(error) => Err(error),
                None => {
                    if matches!(
                        (kind.as_str(), id.as_str()),
                        ("position", "pos-1") | ("person", "person-1") | ("department", "dept-1")
                    ) {
                        Ok(ExplorerDetail {
                            kind: kind.clone(),
                            id: id.clone(),
                            tab: tab.clone(),
                            tabs: vec![tab],
                        })
                    } else {
                        Err(PeopleError::NotFound)
                    }
                }
            }
        })
    }
}

fn record_pane_port(port: &RecordPanePort) -> Arc<dyn PeoplePort> {
    Arc::new(RecordPanePort {
        reads: Arc::clone(&port.reads),
        error: port.error.clone(),
        benefits: port.benefits.clone(),
        lifecycle: port.lifecycle.clone(),
        months: port.months.clone(),
        other_payslip: port.other_payslip,
        other_run: port.other_run,
    })
}

#[test]
fn benefit_plan_record_pane_restores_identity_section_and_fails_closed() {
    assert!(benefit_plan_record_section_ok(""));
    assert!(benefit_plan_record_section_ok("overview"));
    for rejected in ["history", "enrollments", "Overview", " overview"] {
        assert!(!benefit_plan_record_section_ok(rejected), "{rejected} denied");
    }
    assert_eq!(
        benefit_plan_list_path("acme"),
        "/holdings/acme/people-organization/benefits/plans"
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_plan_section,
        record_pane_props(port.clone(), "plan-1", "enrollments"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Benefit plan");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to benefit plans");
    pane_has(
        &denied,
        "/holdings/acme/people-organization/benefits/plans",
    );
    pane_lacks(&denied, "Health Plus");
    pane_lacks(&denied, "Acme Insurance");
    pane_lacks(&denied, "Enrollments in this plan");
    let overview = record_pane_texts(
        record_pane_plan_section,
        record_pane_props(port.clone(), "plan-1", "overview"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&overview, "Benefit plan");
    pane_has(&overview, "Health Plus");
    pane_has(&overview, "Acme Insurance");
    pane_has(&overview, "Enrollments in this plan");
    pane_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let blank = record_pane_texts(
        record_pane_plan_section,
        record_pane_props(port.clone(), "plan-1", ""),
    );
    pane_has(&blank, "Health Plus");
    let plain = record_pane_texts(
        record_pane_plan,
        record_pane_props(port.clone(), "plan-1", ""),
    );
    pane_has(&plain, "Health Plus");
    pane_has(&plain, "Enrollments in this plan");
    let navigated = record_pane_texts(
        record_pane_plan_section,
        record_pane_props(port.clone(), "plan-missing", "overview"),
    );
    pane_has(
        &navigated,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&navigated, "Health Plus");
    pane_lacks(&navigated, "Acme Insurance");
    pane_lacks(&navigated, "Enrollments in this plan");
    let foreign_reads = Arc::new(AtomicUsize::new(0));
    let foreign = record_pane_port(&RecordPanePort {
        benefits: BenefitWorkspace {
            plans: Vec::new(),
            ..sample_benefits()
        },
        ..RecordPanePort::sample(foreign_reads)
    });
    let foreign_seen = record_pane_texts(
        record_pane_plan_section,
        record_pane_props(foreign, "plan-1", "overview"),
    );
    pane_has(
        &foreign_seen,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&foreign_seen, "Health Plus");
    pane_lacks(&foreign_seen, "Acme Insurance");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_plan_section,
        record_pane_props(denied_port, "plan-1", "overview"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Health Plus");
    pane_lacks(&forbidden, "Acme Insurance");
    pane_lacks(&forbidden, "Enrollments in this plan");
}

#[test]
fn clearance_record_pane_restores_identity_section_and_fails_closed() {
    assert!(clearance_record_section_ok(""));
    assert!(clearance_record_section_ok("overview"));
    for rejected in ["history", "tasks", "Overview", " overview"] {
        assert!(!clearance_record_section_ok(rejected), "{rejected} denied");
    }
    assert_eq!(
        clearance_record_list_path("acme"),
        "/holdings/acme/people-organization/people/clearance"
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_clearance_section,
        record_pane_props(port.clone(), "case-1", "tasks"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Retirement clearance");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to retirement clearance");
    pane_has(
        &denied,
        "/holdings/acme/people-organization/people/clearance",
    );
    pane_lacks(&denied, "case-1");
    pane_lacks(&denied, "Payroll check");
    pane_lacks(&denied, "Pat");
    let overview = record_pane_texts(
        record_pane_clearance_section,
        record_pane_props(port.clone(), "case-1", "overview"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&overview, "Retirement clearance");
    pane_has(&overview, "case-1");
    pane_has(&overview, "offboarding · scheduled · version 3");
    pane_has(&overview, "person-1");
    pane_has(&overview, "Payroll check");
    pane_has(&overview, "Pat");
    pane_has(&overview, "Clearance owners");
    pane_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let blank = record_pane_texts(
        record_pane_clearance_section,
        record_pane_props(port.clone(), "case-1", ""),
    );
    pane_has(&blank, "Payroll check");
    let plain = record_pane_texts(
        record_pane_clearance,
        record_pane_props(port.clone(), "case-1", ""),
    );
    pane_has(&plain, "case-1");
    pane_has(&plain, "Payroll check");
    let navigated = record_pane_texts(
        record_pane_clearance_section,
        record_pane_props(port.clone(), "case-missing", "overview"),
    );
    pane_has(&navigated, "Clearance case");
    pane_has(
        &navigated,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&navigated, "Payroll check");
    pane_lacks(&navigated, "person-1");
    pane_lacks(&navigated, "Pat");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_clearance_section,
        record_pane_props(denied_port, "case-1", "overview"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "case-1");
    pane_lacks(&forbidden, "Payroll check");
    pane_lacks(&forbidden, "Pat");
}

#[test]
fn payroll_month_record_section_restores_identity_and_fails_closed() {
    assert!(payroll_month_record_section_ok(""));
    assert!(payroll_month_record_section_ok("overview"));
    for rejected in ["history", "runs", "Overview", " overview"] {
        assert!(
            !payroll_month_record_section_ok(rejected),
            "{rejected} denied"
        );
    }
    assert_eq!(
        payroll_month_record_list_path("acme"),
        "/holdings/acme/people-organization/people/payroll"
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_payroll_month_section,
        record_pane_props(port.clone(), "2026-01", "runs"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Posted payroll");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to payroll");
    pane_has(
        &denied,
        "/holdings/acme/people-organization/people/payroll",
    );
    pane_lacks(&denied, "Gross");
    pane_lacks(&denied, "900.00 THB");
    let overview = record_pane_texts(
        record_pane_payroll_month_section,
        record_pane_props(port.clone(), "2026-01", "overview"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&overview, "Posted payroll");
    pane_has(&overview, "2026-01");
    pane_has(&overview, "THB");
    pane_has(&overview, "1,000.00 THB");
    pane_has(&overview, "900.00 THB");
    pane_has(&overview, "Posted payroll · 2026-01");
    pane_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&overview, "Sign-in required");
    let blank = record_pane_texts(
        record_pane_payroll_month_section,
        record_pane_props(port.clone(), "2026-01", ""),
    );
    pane_has(&blank, "Gross");
    let regular = record_pane_texts(
        record_pane_payroll_month,
        record_pane_props(port.clone(), "2026-01", ""),
    );
    pane_has(&regular, "Posted payroll");
    pane_has(&regular, "2026-01");
    pane_has(&regular, "1,000.00 THB");
    pane_has(&regular, "900.00 THB");
    pane_lacks(
        &regular,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&regular, "Sign-in required");
    let navigated = record_pane_texts(
        record_pane_payroll_month_section,
        record_pane_props(port.clone(), "2026-02", "overview"),
    );
    pane_has(
        &navigated,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&navigated, "Gross");
    pane_lacks(&navigated, "900.00 THB");
    pane_lacks(&navigated, "Posted payroll · 2026-01");
    let malformed = record_pane_texts(
        record_pane_payroll_month_section,
        record_pane_props(port.clone(), "2026-13", "overview"),
    );
    pane_has(
        &malformed,
        "Use a calendar payroll month in YYYY-MM form.",
    );
    pane_lacks(&malformed, "Gross");
    pane_lacks(&malformed, "900.00 THB");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_payroll_month_section,
        record_pane_props(denied_port, "2026-01", "overview"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Gross");
    pane_lacks(&forbidden, "900.00 THB");
    pane_lacks(&forbidden, "Posted payroll · 2026-01");
}

#[test]
fn payroll_run_record_section_restores_identity_and_fails_closed() {
    assert!(run_record_section_ok(""));
    assert!(run_record_section_ok("overview"));
    for rejected in ["history", "payslips", "Overview", " overview"] {
        assert!(!run_record_section_ok(rejected), "{rejected} denied");
    }
    assert_eq!(
        run_record_list_path("acme"),
        "/holdings/acme/people-organization/people/payroll/runs"
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_run_section,
        record_pane_props(port.clone(), "run-1", "payslips"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Payroll run");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to payroll runs");
    pane_has(
        &denied,
        "/holdings/acme/people-organization/people/payroll/runs",
    );
    pane_lacks(&denied, "2026-02-10");
    pane_lacks(&denied, "2026-01-01");
    let overview = record_pane_texts(
        record_pane_run_section,
        record_pane_props(port.clone(), "run-1", "overview"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&overview, "Payroll run");
    pane_has(&overview, "2026-01-01");
    pane_has(&overview, "2026-02-10");
    pane_has(&overview, "draft");
    pane_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let blank = record_pane_texts(
        record_pane_run_section,
        record_pane_props(port.clone(), "run-1", ""),
    );
    pane_has(&blank, "2026-02-10");
    let regular = record_pane_texts(
        record_pane_run,
        record_pane_props(port.clone(), "run-1", ""),
    );
    pane_has(&regular, "Payroll run");
    pane_has(&regular, "2026-01-01");
    pane_has(&regular, "2026-02-10");
    pane_has(&regular, "draft");
    pane_lacks(
        &regular,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&regular, "Sign-in required");
    let other_reads = Arc::new(AtomicUsize::new(0));
    let other_port = record_pane_port(&RecordPanePort {
        other_run: true,
        ..RecordPanePort::sample(other_reads)
    });
    let mismatched = record_pane_texts(
        record_pane_run_section,
        record_pane_props(other_port, "run-1", "overview"),
    );
    pane_has(&mismatched, "Payroll run");
    pane_lacks(&mismatched, "2026-02-10");
    pane_lacks(&mismatched, "2026-01-01");
    let navigated = record_pane_texts(
        record_pane_run_section,
        record_pane_props(port.clone(), "run-missing", "overview"),
    );
    pane_has(&navigated, "Payroll run not found");
    pane_has(
        &navigated,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&navigated, "2026-02-10");
    pane_lacks(&navigated, "2026-01-01");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_run_section,
        record_pane_props(denied_port, "run-1", "overview"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "2026-02-10");
    pane_lacks(&forbidden, "2026-01-01");
}

#[test]
fn person_directory_record_section_restores_identity_and_fails_closed() {
    assert!(person_record_section_ok(""));
    for section in ["profile", "work", "pay", "access"] {
        assert!(person_record_section_ok(section), "{section} visible");
    }
    for rejected in [
        "overview",
        "employment",
        "compensation",
        "history",
        "working-time",
        "Profile",
        " profile",
    ] {
        assert!(!person_record_section_ok(rejected), "{rejected} denied");
    }
    assert_eq!(
        person_record_list_path("acme"),
        "/holdings/acme/people-organization/people/directory"
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_person_section,
        record_pane_props(port.clone(), "person-1", "overview"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Person");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to people");
    pane_has(
        &denied,
        "/holdings/acme/people-organization/people/directory",
    );
    pane_lacks(&denied, "Ada Lovelace");
    pane_lacks(&denied, "ada@example.test");
    let profile = record_pane_texts(
        record_pane_person_section,
        record_pane_props(port.clone(), "person-1", "profile"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&profile, "Person");
    pane_has(&profile, "Ada Lovelace");
    pane_has(&profile, "ada@example.test");
    pane_has(&profile, "Engineer");
    pane_has(&profile, "Bangkok");
    pane_has(&profile, "active");
    pane_lacks(
        &profile,
        "It may belong to another workspace, or it may no longer exist.",
    );
    for section in ["", "work", "pay", "access"] {
        let before = reads.load(Ordering::SeqCst);
        let visible = record_pane_texts(
            record_pane_person_section,
            record_pane_props(port.clone(), "person-1", section),
        );
        assert!(
            reads.load(Ordering::SeqCst) > before,
            "{section} must read the person"
        );
        pane_has(&visible, "Ada Lovelace");
    }
    let navigated = record_pane_texts(
        record_pane_person_section,
        record_pane_props(port.clone(), "person-missing", "profile"),
    );
    pane_has(&navigated, "Person not found");
    pane_has(
        &navigated,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&navigated, "Ada Lovelace");
    pane_lacks(&navigated, "ada@example.test");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_person_section,
        record_pane_props(denied_port, "person-1", "profile"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Ada Lovelace");
    pane_lacks(&forbidden, "ada@example.test");
}

#[test]
fn payslip_record_section_restores_identity_and_fails_closed() {
    assert!(payslip_record_section_ok(""));
    assert!(payslip_record_section_ok("overview"));
    for rejected in ["history", "export", "Overview", " overview"] {
        assert!(!payslip_record_section_ok(rejected), "{rejected} denied");
    }
    assert_eq!(
        payslip_record_list_path("acme"),
        "/holdings/acme/people-organization/people/payslips"
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_payslip_section,
        record_pane_props(port.clone(), "payslip-1", "export"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Issued payslip");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to payslips");
    pane_has(
        &denied,
        "/holdings/acme/people-organization/people/payslips",
    );
    pane_lacks(&denied, "Ada Lovelace");
    pane_lacks(&denied, "900.00 THB");
    pane_lacks(&denied, "cafe1234");
    let overview = record_pane_texts(
        record_pane_payslip_section,
        record_pane_props(port.clone(), "payslip-1", "overview"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&overview, "Issued payslip");
    pane_has(&overview, "Ada Lovelace");
    pane_has(&overview, "Acme Co");
    pane_has(&overview, "2026-01-31");
    pane_has(&overview, "1,000.00 THB");
    pane_has(&overview, "100.00 THB");
    pane_has(&overview, "900.00 THB");
    pane_has(&overview, "cafe1234");
    pane_has(&overview, "journal-1");
    pane_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&overview, "Sign-in required");
    let blank = record_pane_texts(
        record_pane_payslip_section,
        record_pane_props(port.clone(), "payslip-1", ""),
    );
    pane_has(&blank, "Ada Lovelace");
    let plain = record_pane_texts(
        record_pane_payslip,
        record_pane_props(port.clone(), "payslip-1", ""),
    );
    pane_has(&plain, "Ada Lovelace");
    pane_has(&plain, "900.00 THB");
    let regular = record_pane_texts(
        record_pane_payslip_record,
        record_pane_props(port.clone(), "payslip-1", ""),
    );
    pane_has(&regular, "Ada Lovelace");
    pane_has(&regular, "cafe1234");
    let navigated = record_pane_texts(
        record_pane_payslip_section,
        record_pane_props(port.clone(), "payslip-missing", "overview"),
    );
    pane_has(&navigated, "That record was not found.");
    pane_lacks(&navigated, "Ada Lovelace");
    pane_lacks(&navigated, "900.00 THB");
    pane_lacks(&navigated, "cafe1234");
    let other_reads = Arc::new(AtomicUsize::new(0));
    let other_port = record_pane_port(&RecordPanePort {
        other_payslip: true,
        ..RecordPanePort::sample(other_reads)
    });
    let mismatched = record_pane_texts(
        record_pane_payslip,
        record_pane_props(other_port, "payslip-1", ""),
    );
    pane_has(&mismatched, "Issued payslip");
    pane_has(
        &mismatched,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&mismatched, "Back to payslips");
    pane_has(
        &mismatched,
        "/holdings/acme/people-organization/people/payslips",
    );
    pane_lacks(&mismatched, "Other Person");
    pane_lacks(&mismatched, "Ada Lovelace");
    pane_lacks(&mismatched, "900.00 THB");
    pane_lacks(&mismatched, "cafe1234");
    pane_lacks(&mismatched, "Download issued payslip");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_payslip_section,
        record_pane_props(denied_port, "payslip-1", "overview"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Ada Lovelace");
    pane_lacks(&forbidden, "900.00 THB");
    pane_lacks(&forbidden, "cafe1234");
}

#[test]
fn benefit_record_section_and_pane_restore_identity_and_fail_closed() {
    assert!(benefit_record_section_ok(""));
    assert!(benefit_record_section_ok("overview"));
    for rejected in ["history", "plans", "Overview", " overview"] {
        assert!(!benefit_record_section_ok(rejected), "{rejected} denied");
    }
    assert_eq!(
        benefit_record_list_path("acme"),
        "/holdings/acme/people-organization/benefits"
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_benefit_section,
        record_pane_props(port.clone(), "election-1", "history"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Benefit election");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to benefits");
    pane_has(&denied, "/holdings/acme/people-organization/benefits");
    pane_lacks(&denied, "Health Plus");
    pane_lacks(&denied, "Ada Lovelace");
    pane_lacks(&denied, "Plan booklet");
    let overview = record_pane_texts(
        record_pane_benefit_section,
        record_pane_props(port.clone(), "election-1", "overview"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&overview, "Benefit election");
    pane_has(&overview, "Health Plus");
    pane_has(&overview, "Ada Lovelace");
    pane_has(&overview, "elected");
    pane_has(&overview, "Plan booklet");
    pane_has(&overview, "History");
    pane_lacks(
        &overview,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&overview, "Sign-in required");
    let blank = record_pane_texts(
        record_pane_benefit_section,
        record_pane_props(port.clone(), "election-1", ""),
    );
    pane_has(&blank, "Health Plus");
    let plain = record_pane_texts(
        record_pane_benefit,
        record_pane_props(port.clone(), "election-1", ""),
    );
    pane_has(&plain, "Health Plus");
    pane_has(&plain, "Plan booklet");
    let regular = record_pane_texts(
        record_pane_benefit_record,
        record_pane_props(port.clone(), "election-1", ""),
    );
    pane_has(&regular, "Health Plus");
    pane_has(&regular, "Ada Lovelace");
    let navigated = record_pane_texts(
        record_pane_benefit_section,
        record_pane_props(port.clone(), "election-missing", "overview"),
    );
    pane_has(&navigated, "That record was not found.");
    pane_lacks(&navigated, "Health Plus");
    pane_lacks(&navigated, "Ada Lovelace");
    pane_lacks(&navigated, "Plan booklet");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_benefit_section,
        record_pane_props(denied_port, "election-1", "overview"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Health Plus");
    pane_lacks(&forbidden, "Ada Lovelace");
    pane_lacks(&forbidden, "Plan booklet");
}

fn record_pane_benefit_pane_section(props: RecordPaneProps) -> Element {
    BenefitRecordPaneSection(props.port, props.slug, props.id, props.section)
}

fn record_pane_retirement_list(props: RecordPaneProps) -> Element {
    RetirementList(props.port, props.slug)
}

fn record_pane_enrollments_list(props: RecordPaneProps) -> Element {
    BenefitsEnrollmentsList(props.port, props.slug)
}

fn record_pane_my_benefits_list(props: RecordPaneProps) -> Element {
    MyBenefitsList(props.port, props.slug)
}

fn record_pane_hr_section(props: RecordPaneProps) -> Element {
    HrSettingsSection(props.port, props.slug, props.section)
}

fn record_pane_people_move(props: RecordPaneProps) -> Element {
    PeopleMove(props.port, props.slug, props.section, props.id)
}

#[test]
fn retirement_clearance_list_shows_only_retirement_cases_and_fails_closed() {
    let mut data = record_pane_lifecycle();
    data.cases.push(LifecycleCase {
        id: "case-2".to_owned(),
        kind: "offboarding".to_owned(),
        status: "scheduled".to_owned(),
        version: 1,
        person_id: "person-2".to_owned(),
        engagement_id: "eng-2".to_owned(),
        effective_at: 1000,
        departure_reason: Some("resignation".to_owned()),
        cutoff_effective: false,
    });
    data.cases.push(LifecycleCase {
        id: "case-3".to_owned(),
        kind: "onboarding".to_owned(),
        status: "scheduled".to_owned(),
        version: 1,
        person_id: "person-3".to_owned(),
        engagement_id: "eng-3".to_owned(),
        effective_at: 1000,
        departure_reason: Some("retirement".to_owned()),
        cutoff_effective: false,
    });
    let retired = retirement_cases(&data);
    let cases: Vec<&str> = retired.iter().map(|case| case.id.as_str()).collect();
    assert_eq!(cases, vec!["case-1"]);
    let reads = Arc::new(AtomicUsize::new(0));
    let mut sample = RecordPanePort::sample(Arc::clone(&reads));
    sample.lifecycle = data;
    let port = record_pane_port(&sample);
    let shown = record_pane_texts(
        record_pane_retirement_list,
        record_pane_props(port.clone(), "", ""),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&shown, "Retirement clearance");
    pane_has(&shown, "offboarding · scheduled");
    pane_has(&shown, "Person person-1 · version 3");
    pane_has(&shown, "case-1");
    pane_has(&shown, "Payroll check");
    pane_has(&shown, "pending · payroll");
    pane_lacks(&shown, "case-2");
    pane_lacks(&shown, "case-3");
    pane_lacks(&shown, "person-2");
    pane_lacks(&shown, "Sign-in required");
    let mut empty = RecordPanePort::sample(Arc::clone(&reads));
    empty.lifecycle.cases.clear();
    empty.lifecycle.tasks.clear();
    let empty_shown = record_pane_texts(
        record_pane_retirement_list,
        record_pane_props(record_pane_port(&empty), "", ""),
    );
    pane_has(&empty_shown, "No retirement cases");
    pane_lacks(&empty_shown, "case-1");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_retirement_list,
        record_pane_props(denied_port, "", ""),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "case-1");
    pane_lacks(&forbidden, "Payroll check");
    pane_lacks(&forbidden, "person-1");
}

#[test]
fn benefit_enrollments_list_restores_elections_and_fails_closed() {
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let shown = record_pane_texts(
        record_pane_enrollments_list,
        record_pane_props(port, "", ""),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&shown, "Benefit enrollments");
    pane_has(&shown, "2 of 2 enrollments");
    pane_has(&shown, "Health Plus");
    pane_has(&shown, "Ada Lovelace · elected · 2026-02-01");
    pane_has(&shown, "500.00 THB");
    pane_lacks(&shown, "Sign-in required");
    pane_lacks(&shown, "No enrollments yet");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_enrollments_list,
        record_pane_props(denied_port, "", ""),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Health Plus");
    pane_lacks(&forbidden, "2 of 2 enrollments");
}

#[test]
fn my_benefits_list_uses_personal_scope_and_fails_closed() {
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let shown = record_pane_texts(
        record_pane_my_benefits_list,
        record_pane_props(port, "", ""),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&shown, "My benefits");
    pane_has(&shown, "Health Plus");
    pane_has(&shown, "Ada Lovelace");
    pane_lacks(&shown, "Sign-in required");
    let rec = Rec::new(200, &benefits_body());
    let http_port = http(rec.clone());
    let workspace = run(http_port.get_benefits(true)).expect("personal benefits");
    assert_eq!(workspace.elections.len(), 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/benefits"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-benefits-personal"), Some("1"));
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_my_benefits_list,
        record_pane_props(denied_port, "", ""),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Health Plus");
    pane_lacks(&forbidden, "Ada Lovelace");
}

#[test]
fn hr_settings_levels_section_preselects_levels_and_fails_closed() {
    assert!(hr_settings_section_ok("levels"));
    assert!(!hr_settings_section_ok("bogus"));
    assert_eq!(hr_settings_initial_topic("levels"), "levels");
    assert_eq!(hr_settings_initial_topic("bogus"), "");
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let shown = record_pane_texts(
        record_pane_hr_section,
        record_pane_props(port, "", "levels"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 2);
    pane_has(&shown, "HR settings");
    pane_has(&shown, "Level 1");
    pane_has(&shown, "rank 10");
    pane_has(&shown, "1 of 1 records");
    pane_lacks(&shown, "Sign-in required");
    pane_lacks(&shown, "Back to HR settings");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::sample(Arc::clone(
        &denied_reads,
    )));
    let denied = record_pane_texts(
        record_pane_hr_section,
        record_pane_props(denied_port, "", "bogus"),
    );
    assert_eq!(denied_reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Back to HR settings");
    pane_has(
        &denied,
        "/holdings/acme/people-organization/people/hr-settings",
    );
    pane_lacks(&denied, "Level 1");
    let failing_reads = Arc::new(AtomicUsize::new(0));
    let failing_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&failing_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_hr_section,
        record_pane_props(failing_port, "", "levels"),
    );
    assert!(failing_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Level 1");
}

#[test]
fn people_move_accepts_valid_sources_and_fails_closed() {
    for kind in ["person", "position", "department"] {
        assert!(people_move_kind_ok(kind), "{kind} is a legacy move kind");
    }
    assert!(people_move_kind_ok(" position "));
    assert!(!people_move_kind_ok("bogus"));
    assert!(!people_move_kind_ok("company"));
    assert!(!people_move_kind_ok("level"));
    assert!(!people_move_kind_ok(""));
    assert!(people_move_pair_ok("position", "pos-1"));
    assert!(people_move_pair_ok(" position ", " pos-1 "));
    assert!(people_move_pair_ok("position", "pos_1.x:y-2"));
    assert!(people_move_pair_ok("person", "person-1"));
    assert!(people_move_pair_ok("person", "p1"));
    assert!(people_move_pair_ok("department", "dept-1"));
    assert!(people_move_pair_ok(" department ", " dept-1 "));
    assert!(!people_move_pair_ok("company", "co-1"));
    assert!(!people_move_pair_ok("level", "lvl-1"));
    assert!(!people_move_pair_ok("", "pos-1"));
    assert!(!people_move_pair_ok("position", ""));
    assert!(!people_move_pair_ok("person", " "));
    assert!(!people_move_pair_ok("department", "dept 1"));
    assert!(!people_move_pair_ok("position", "bad id!"));
    assert!(!people_move_pair_ok("position", "pos/1"));
    assert!(!people_move_pair_ok("position", "pos%1"));
    assert!(!people_move_pair_ok("person", &"p".repeat(181)));
    assert_eq!(
        people_move_review_path("acme", "position", " pos-1 ", "level", " lvl-1 "),
        Some(
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=level&targetId=lvl-1"
                .to_owned()
        )
    );
    assert_eq!(
        people_move_review_path("acme", "position", "pos-1", "department", "dept-1"),
        Some(
            "/holdings/acme/people-organization/people/move/review?kind=position&id=pos-1&targetKind=department&targetId=dept-1"
                .to_owned()
        )
    );
    assert_eq!(
        people_move_review_path("acme", "person", "person-1", "position", "pos-1"),
        Some(
            "/holdings/acme/people-organization/people/move/review?kind=person&id=person-1&targetKind=position&targetId=pos-1"
                .to_owned()
        )
    );
    assert_eq!(
        people_move_review_path("acme", "department", "dept-1", "branch", "main-1"),
        Some(
            "/holdings/acme/people-organization/people/move/review?kind=department&id=dept-1&targetKind=branch&targetId=main-1"
                .to_owned()
        )
    );
    assert_eq!(
        people_move_review_path("acme", "person", "person-1", "department", "dept-1"),
        None
    );
    assert_eq!(
        people_move_review_path("acme", "position", "pos-1", "branch", "main-1"),
        None
    );
    assert_eq!(
        people_move_review_path("acme", "position", "pos-1", "level", "lvl 1"),
        None
    );
    assert_eq!(
        people_move_review_path("acme", "person", "bad id!", "position", "pos-1"),
        None
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let person_allowed = record_pane_texts(
        record_pane_people_move,
        record_pane_props(port.clone(), "person-1", "person"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&person_allowed, "Move item");
    pane_has(&person_allowed, "Choose a destination");
    pane_has(&person_allowed, "person person-1");
    pane_lacks(&person_allowed, "Sign-in required");
    pane_lacks(
        &person_allowed,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let department_allowed = record_pane_texts(
        record_pane_people_move,
        record_pane_props(port.clone(), "dept-1", "department"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 2);
    pane_has(&department_allowed, "Choose a destination");
    pane_has(&department_allowed, "department dept-1");
    pane_lacks(&department_allowed, "Sign-in required");
    pane_lacks(
        &department_allowed,
        "It may belong to another workspace, or it may no longer exist.",
    );
    let allowed = record_pane_texts(
        record_pane_people_move,
        record_pane_props(port.clone(), "pos-1", "position"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 3);
    pane_has(&allowed, "Choose a destination");
    pane_has(&allowed, "position pos-1");
    pane_has(&allowed, "Choose a destination to continue.");
    pane_lacks(&allowed, "Sign-in required");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::sample(Arc::clone(&denied_reads)));
    let denied = record_pane_texts(
        record_pane_people_move,
        record_pane_props(denied_port, "pos-1", "company"),
    );
    assert_eq!(denied_reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Move item");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&denied, "Choose a destination");
    let missing = record_pane_texts(
        record_pane_people_move,
        record_pane_props(port, "pos-9", "position"),
    );
    pane_has(&missing, "Move item");
    pane_has(
        &missing,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_lacks(&missing, "Choose a destination");
    let failing_reads = Arc::new(AtomicUsize::new(0));
    let failing_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&failing_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_people_move,
        record_pane_props(failing_port, "pos-1", "position"),
    );
    assert!(failing_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Choose a destination");
    pane_lacks(&forbidden, "position pos-1");
}

#[test]
fn benefit_record_pane_section_restores_identity_and_fails_closed() {
    let reads = Arc::new(AtomicUsize::new(0));
    let port = record_pane_port(&RecordPanePort::sample(Arc::clone(&reads)));
    let denied = record_pane_texts(
        record_pane_benefit_pane_section,
        record_pane_props(port.clone(), "election-1", "history"),
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    pane_has(&denied, "Benefit election");
    pane_has(
        &denied,
        "It may belong to another workspace, or it may no longer exist.",
    );
    pane_has(&denied, "Back to benefits");
    pane_has(&denied, "/holdings/acme/people-organization/benefits");
    pane_lacks(&denied, "Health Plus");
    pane_lacks(&denied, "Ada Lovelace");
    let overview = record_pane_texts(
        record_pane_benefit_pane_section,
        record_pane_props(port.clone(), "election-1", "overview"),
    );
    assert!(reads.load(Ordering::SeqCst) >= 1);
    pane_has(&overview, "Benefit election");
    pane_has(&overview, "Health Plus");
    pane_has(&overview, "Ada Lovelace");
    pane_has(&overview, "elected");
    pane_has(&overview, "Plan booklet");
    pane_lacks(&overview, "Sign-in required");
    let navigated = record_pane_texts(
        record_pane_benefit_pane_section,
        record_pane_props(port, "election-missing", "overview"),
    );
    pane_has(&navigated, "That record was not found.");
    pane_lacks(&navigated, "Health Plus");
    pane_lacks(&navigated, "Plan booklet");
    let denied_reads = Arc::new(AtomicUsize::new(0));
    let denied_port = record_pane_port(&RecordPanePort::failing(
        Arc::clone(&denied_reads),
        PeopleError::Unauthorized,
    ));
    let forbidden = record_pane_texts(
        record_pane_benefit_pane_section,
        record_pane_props(denied_port, "election-1", "overview"),
    );
    assert!(denied_reads.load(Ordering::SeqCst) >= 1);
    pane_has(&forbidden, "Sign-in required");
    pane_lacks(&forbidden, "Health Plus");
    pane_lacks(&forbidden, "Plan booklet");
}

#[test]
fn unassigned_directory_rows_and_record_sections_fail_closed() {
    fn roster(person_id: &str, position_id: Option<&str>) -> LifecycleRoster {
        LifecycleRoster {
            person_id: person_id.to_owned(),
            name: "Ada Lovelace".to_owned(),
            engagement_id: Some("eng-1".to_owned()),
            position_id: position_id.map(str::to_owned),
            manager_person_id: None,
            status: "active".to_owned(),
        }
    }
    fn data(roster: Vec<LifecycleRoster>) -> LifecycleData {
        LifecycleData {
            cases: Vec::new(),
            tasks: Vec::new(),
            positions: Vec::new(),
            nodes: vec![
                LifecycleNode {
                    id: "co-1".to_owned(),
                    name: "Acme".to_owned(),
                    kind: "company".to_owned(),
                },
                LifecycleNode {
                    id: "dept-1".to_owned(),
                    name: "Operations".to_owned(),
                    kind: "department".to_owned(),
                },
            ],
            roster,
            clearance_owners: Vec::new(),
            can_prepare: false,
            can_manage: true,
            can_review: false,
            settings: LifecycleSettings::default(),
            purchase: None,
        }
    }
    let open = data(vec![roster("person-1", None), roster("person-2", Some("pos-1"))]);
    let rows = explorer_rows(&open, "unassigned");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "co-1");
    assert_eq!(rows[0].title, "Acme");
    assert_eq!(rows[0].sub, "Without position");
    assert!(explorer_available_kinds(&open).contains(&"unassigned"));
    let assigned = data(vec![roster("person-1", Some("pos-1"))]);
    assert!(explorer_rows(&assigned, "unassigned").is_empty());
    assert!(!explorer_available_kinds(&assigned).contains(&"unassigned"));
    assert!(unassigned_record_section_ok(""));
    assert!(unassigned_record_section_ok("overview"));
    assert!(unassigned_record_section_ok("positions"));
    assert!(!unassigned_record_section_ok("people"));
    assert!(!unassigned_record_section_ok("settings"));
    assert!(!unassigned_record_section_ok(" overview"));
    assert_eq!(unassigned_record_tab(""), Some("Overview"));
    assert_eq!(unassigned_record_tab("overview"), Some("Overview"));
    assert_eq!(unassigned_record_tab("positions"), Some("Positions"));
    assert_eq!(unassigned_record_tab("people"), None);
    assert_eq!(
        unassigned_list_path("acme"),
        "/holdings/acme/people-organization/people/directory/unassigned"
    );
}

#[test]
fn level_directory_rows_dedup_first_position_and_default_tab() {
    fn position(id: &str, title: &str, level_id: Option<&str>) -> LifecyclePosition {
        LifecyclePosition {
            id: id.to_owned(),
            title: title.to_owned(),
            version: 1,
            package_id: None,
            branch_id: None,
            department_id: None,
            level_id: level_id.map(str::to_owned),
            active: true,
        }
    }
    let data = LifecycleData {
        cases: Vec::new(),
        tasks: Vec::new(),
        positions: vec![
            position("pos-1", "Engineer", Some("lvl-1")),
            position("pos-2", "Senior Engineer", Some("lvl-1")),
            position("pos-3", "Floater", None),
            position("pos-4", "Manager", Some("lvl-2")),
        ],
        nodes: Vec::new(),
        roster: Vec::new(),
        clearance_owners: Vec::new(),
        can_prepare: false,
        can_manage: true,
        can_review: false,
        settings: LifecycleSettings::default(),
        purchase: None,
    };
    let rows = explorer_rows(&data, "level");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "lvl-1");
    assert_eq!(rows[0].title, "lvl-1");
    assert_eq!(rows[0].sub, "Engineer");
    assert_eq!(rows[1].id, "lvl-2");
    assert_eq!(rows[1].sub, "Manager");
    assert!(explorer_available_kinds(&data).contains(&"level"));
    assert_eq!(explorer_default_tab("level"), "Overview");
    assert_eq!(explorer_default_tab("person"), "Profile");
}

#[test]
fn payroll_settings_access_denies_only_when_both_sources_unauthorized() {
    let denied = PeopleError::Unauthorized;
    let down = PeopleError::Unavailable("down".to_owned());
    let ready_a = 1;
    let ready_b = 2;
    let ready_a_view: View<i32> = View::Ready(&ready_a);
    let ready_b_view: View<i32> = View::Ready(&ready_b);
    let denied_view: View<i32> = View::Fail(&denied);
    let down_view: View<i32> = View::Fail(&down);
    let missing = PeopleError::NotFound;
    let missing_view: View<i32> = View::Fail(&missing);
    let waiting_view: View<i32> = View::Wait;
    assert_eq!(
        payroll_settings_access(&ready_a_view, &ready_b_view),
        (false, false, false)
    );
    assert_eq!(
        payroll_settings_access(&denied_view, &denied_view),
        (true, true, true)
    );
    assert_eq!(
        payroll_settings_access(&denied_view, &ready_b_view),
        (false, true, false)
    );
    assert_eq!(
        payroll_settings_access(&ready_a_view, &denied_view),
        (false, false, true)
    );
    assert_eq!(
        payroll_settings_access(&down_view, &down_view),
        (false, false, false)
    );
    assert_eq!(
        payroll_settings_access(&missing_view, &ready_b_view),
        (false, false, false)
    );
    assert_eq!(
        payroll_settings_access(&waiting_view, &ready_b_view),
        (false, false, false)
    );
    assert_eq!(
        payroll_settings_access(&ready_a_view, &waiting_view),
        (false, false, false)
    );
    assert_eq!(
        payroll_settings_access(&waiting_view, &denied_view),
        (false, false, false)
    );
}

#[test]
fn evaluation_graph_labels_missing_reasons_and_nonfinite_rows() {
    assert_eq!(graph_kind_label("pay"), "Performance & compensation");
    assert_eq!(graph_kind_label("work"), "Work difficulty & compensation");
    assert_eq!(graph_kind_label("skill"), "Skills & performance");
    assert_eq!(graph_kind_label("foreign"), "Skills & performance");
    assert_eq!(graph_kind_label(" pay "), "Performance & compensation");
    assert_eq!(graph_conclusion_label("unassessed"), "Not assessed");
    assert_eq!(
        graph_conclusion_label("insufficient_evidence"),
        "Insufficient evidence"
    );
    assert_eq!(graph_conclusion_label("meets_role"), "Meets role requirements");
    assert_eq!(graph_conclusion_label("confirmed_gap"), "Confirmed skill gap");
    assert_eq!(graph_conclusion_label("foreign"), "Not assessed");
    fn row(
        key: &str,
        fit: Option<f64>,
        performance: Option<f64>,
        comp_missing: Option<&str>,
    ) -> EvaluationGraphRow {
        EvaluationGraphRow {
            key: key.to_owned(),
            name: format!("Person {key}"),
            job_title: "Engineer".to_owned(),
            department: None,
            status: None,
            fit,
            performance,
            difficulty: Some(2.0),
            responsibility: Some(4.0),
            coverage: 80.0,
            conclusion: "unassessed".to_owned(),
            compa_ratio: Some(110.0),
            comp_missing: comp_missing.map(str::to_owned),
        }
    }
    let workspace = EvaluationGraphWorkspace {
        rows: vec![
            row("eng-1", Some(f64::NAN), Some(4.0), None),
            row("eng-2", Some(90.0), Some(f64::INFINITY), Some("No approved band")),
            row("eng-3", Some(90.0), Some(4.0), Some("No approved band")),
        ],
        can_compensation: true,
    };
    let points = graph_points(&workspace, "skill", false);
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].key, "eng-3");
    assert_eq!(points[0].status, "Not assessed");
    let missing = graph_missing(&workspace, "skill", false);
    assert_eq!(missing.len(), 2);
    assert_eq!(missing[0].0, "Person eng-1");
    assert_eq!(missing[0].1, "Unassessed skill fit, performance or actual work");
    assert_eq!(missing[1].0, "Person eng-2");
    let pay_missing = graph_missing(&workspace, "pay", false);
    assert_eq!(pay_missing.len(), 1);
    assert_eq!(pay_missing[0].0, "Person eng-2");
    assert_eq!(pay_missing[0].1, "No approved band");
}

#[test]
fn users_access_entry_row_and_roles_filter_contract() {
    fn entry(id: &str, kind: &str, access_status: Option<&str>) -> AccessEntry {
        AccessEntry {
            id: id.to_owned(),
            kind: kind.to_owned(),
            label: "Ada Lovelace".to_owned(),
            email: Some("ada@example.test".to_owned()),
            user_id: None,
            person_id: Some("person-1".to_owned()),
            connection_id: Some("conn-1".to_owned()),
            external_id: None,
            source: "ERPX".to_owned(),
            status: "active".to_owned(),
            account: "Directory object".to_owned(),
            sync: "Local record".to_owned(),
            access_status: access_status.map(str::to_owned),
            nodes: vec!["company-1".to_owned()],
        }
    }
    let granted = access_entry_row(&entry("person:1", "person", Some("Granted")));
    assert_eq!(granted.id, "person:1");
    assert_eq!(granted.title, "Ada Lovelace");
    assert_eq!(granted.sub, "person · active · ada@example.test");
    assert_eq!(granted.amount, "Granted");
    let plain = access_entry_row(&entry("group:1", "group", None));
    assert_eq!(plain.amount, "Directory object");
    let items = vec![
        entry("person:1", "person", None),
        entry("group:1", "group", None),
        entry("identity:1", "identity", None),
    ];
    assert_eq!(filter_access_entries(&items, "roles").len(), 3);
    assert_eq!(filter_access_entries(&items, "users").len(), 1);
}
