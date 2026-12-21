use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_recruit_product_ui::port::{
    Application, ApplicationDetail, ApplicationEvent, ApplicationPage, Candidate,
    CandidatePrivacy, Fut, HireHandoffDetail, HireHandoffQueueRow, HirePayGroupOption,
    HirePersonMatch, HireReceipt, HireWorkspace, HireWorkspaceHandoff, Offer, Owner,
    PrivacyEvent, PrivacyPurchase, Proposal, RecruitError, RecruitPort, Requisition,
    RequisitionDetail, RequisitionEvent,
    RequisitionPage, Workspace,
};
use erpx_recruit_product_ui::screens::{
    ApplicationList, ApplicationRecord, ApplicationRecordPane, ApplicationRecordPaneSection,
    ApplicationRecordSection, CandidatePipeline, CandidatePrivacyRecord,
    CandidatePrivacyRecordPane, CandidatePrivacyRecordPaneSection, CandidateRecord,
    CandidateRecordPane, CandidateRecordPaneSection, CandidateRecordSection, HireHandoffQueue,
    HireHandoffRecord, HireHandoffRecordPane, HireHandoffRecordPaneSection, RecruitHome,
    RequisitionList, RequisitionRecord, RequisitionRecordPane, RequisitionRecordPaneSection,
    RequisitionRecordSection,
};

#[derive(Clone)]
struct Port(Arc<dyn RecruitPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
    id: String,
    section: String,
}

fn home_root(props: RootProps) -> Element {
    RecruitHome(props.port.0, props.holding_slug)
}

fn requisition_list_root(props: RootProps) -> Element {
    RequisitionList(props.port.0, props.holding_slug)
}

fn requisition_record_root(props: RootProps) -> Element {
    RequisitionRecord(props.port.0, props.holding_slug, props.id)
}

fn pipeline_root(props: RootProps) -> Element {
    CandidatePipeline(props.port.0, props.holding_slug)
}

fn application_list_root(props: RootProps) -> Element {
    ApplicationList(props.port.0, props.holding_slug)
}

fn application_record_root(props: RootProps) -> Element {
    ApplicationRecord(props.port.0, props.holding_slug, props.id)
}

fn application_record_section_root(props: RootProps) -> Element {
    ApplicationRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn application_record_pane_root(props: RootProps) -> Element {
    ApplicationRecordPane(props.port.0, props.holding_slug, props.id)
}

fn application_record_pane_section_root(props: RootProps) -> Element {
    ApplicationRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn privacy_record_root(props: RootProps) -> Element {
    CandidatePrivacyRecord(props.port.0, props.holding_slug, props.id)
}

fn candidate_record_root(props: RootProps) -> Element {
    CandidateRecord(props.port.0, props.holding_slug, props.id)
}

fn candidate_record_section_root(props: RootProps) -> Element {
    CandidateRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn candidate_record_pane_root(props: RootProps) -> Element {
    CandidateRecordPane(props.port.0, props.holding_slug, props.id)
}

fn candidate_record_pane_section_root(props: RootProps) -> Element {
    CandidateRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn requisition_record_section_root(props: RootProps) -> Element {
    RequisitionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn requisition_record_pane_root(props: RootProps) -> Element {
    RequisitionRecordPane(props.port.0, props.holding_slug, props.id)
}

fn requisition_record_pane_section_root(props: RootProps) -> Element {
    RequisitionRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn privacy_record_pane_root(props: RootProps) -> Element {
    CandidatePrivacyRecordPane(props.port.0, props.holding_slug, props.id)
}

fn privacy_record_pane_section_root(props: RootProps) -> Element {
    CandidatePrivacyRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn hire_handoff_queue_root(props: RootProps) -> Element {
    HireHandoffQueue(props.port.0, props.holding_slug)
}

fn hire_handoff_record_root(props: RootProps) -> Element {
    HireHandoffRecord(props.port.0, props.holding_slug, props.id)
}

fn hire_handoff_record_pane_root(props: RootProps) -> Element {
    HireHandoffRecordPane(props.port.0, props.holding_slug, props.id)
}

fn hire_handoff_record_pane_section_root(props: RootProps) -> Element {
    HireHandoffRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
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

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: String::new(),
    }
}

fn sample_requisitions() -> Vec<Requisition> {
    vec![
        Requisition {
            id: "req1".to_owned(),
            title: "Engineer".to_owned(),
            openings: 3,
            starts: "2027-01-15".to_owned(),
            state: "open".to_owned(),
            version: 2,
            created_by: Some("user-1".to_owned()),
            can_approve: Some(false),
            can_reject: Some(false),
            can_open: Some(false),
            can_close: Some(true),
            can_cancel: Some(false),
        },
        Requisition {
            id: "req2".to_owned(),
            title: "Designer".to_owned(),
            openings: 1,
            starts: "2027-02-01".to_owned(),
            state: "draft".to_owned(),
            version: 1,
            created_by: Some("user-1".to_owned()),
            can_approve: Some(true),
            can_reject: Some(true),
            can_open: Some(false),
            can_close: Some(false),
            can_cancel: Some(true),
        },
    ]
}

fn sample_applications() -> Vec<Application> {
    vec![
        Application {
            id: "app1".to_owned(),
            title: "Engineer".to_owned(),
            candidate: "Jane Doe".to_owned(),
            state: "interview".to_owned(),
        },
        Application {
            id: "app2".to_owned(),
            title: "Designer".to_owned(),
            candidate: "John Smith".to_owned(),
            state: "applied".to_owned(),
        },
    ]
}

fn sample_detail() -> ApplicationDetail {
    ApplicationDetail {
        application: sample_applications()[0].clone(),
        requisition_id: Some("req1".to_owned()),
        candidate_email: Some("jane.doe@example.com".to_owned()),
        retention_until: Some("2028-01-01".to_owned()),
        owner_eligible: Some(true),
        version: Some(4),
        can_write: Some(true),
        proposal_status: Some("submitted".to_owned()),
        owners: vec![
            Owner {
                id: "user-1".to_owned(),
                name: "Niran Owner".to_owned(),
            },
            Owner {
                id: "user-2".to_owned(),
                name: "Somsri Reviewer".to_owned(),
            },
        ],
        proposal: Some(Proposal {
            id: "prop1".to_owned(),
            recommendation: "hire".to_owned(),
            score_bps: 8500,
            evidence: "Strong panel evidence".to_owned(),
            status: "submitted".to_owned(),
            submitted_by: Some("user-2".to_owned()),
            application_id: Some("app1".to_owned()),
            version: 1,
        }),
        offer: None::<Offer>,
        can_review: Some(true),
        actor_id: Some("user-1".to_owned()),
        owner_id: Some("user-1".to_owned()),
        created_by: Some("user-9".to_owned()),
        history: vec![ApplicationEvent {
            id: "evt1".to_owned(),
            application_id: Some("app1".to_owned()),
            version: 2,
            action: "interview".to_owned(),
            actor_id: "user-1".to_owned(),
            reason: "Scheduled panel".to_owned(),
            status: "interview".to_owned(),
            created_at: 1730000000,
        }],
        handoff: None,
        purchases: None,
    }
}

fn sample_privacy() -> CandidatePrivacy {
    CandidatePrivacy {
        id: "cand1".to_owned(),
        status: "active".to_owned(),
        version: 3,
        retention_until: "2028-01-01".to_owned(),
        privacy_hold: false,
        can_hold: Some(true),
        can_release: Some(false),
        can_withdraw: Some(true),
        can_erase: Some(false),
        history: vec![PrivacyEvent {
            id: "pev1".to_owned(),
            action: "hold".to_owned(),
            candidate_version: 1,
            created_at: 1730000000,
        }],
        purchase: None,
    }
}

fn sample_handoff_queue() -> Vec<HireHandoffQueueRow> {
    vec![HireHandoffQueueRow {
        id: "hire1".to_owned(),
        offer_id: "offer1".to_owned(),
        application_id: "app1".to_owned(),
        candidate_id: "cand1".to_owned(),
        candidate_version: 3,
        offer_version: 4,
        currency: "THB".to_owned(),
        base_amount_minor: 6500000,
        start_date: "2027-03-01".to_owned(),
        job_title: "Engineer".to_owned(),
        legal_name: "Jane Doe".to_owned(),
        candidate_status: "accepted".to_owned(),
        consumed: false,
        created_at: 42,
    }]
}

fn sample_handoff() -> HireHandoffDetail {
    HireHandoffDetail {
        id: "hire1".to_owned(),
        company_id: "co1".to_owned(),
        branch_id: "br1".to_owned(),
        department_id: None,
        offer_id: "offer1".to_owned(),
        offer_version: 4,
        offer_status: "accepted".to_owned(),
        source_offer_version: 4,
        application_id: "app1".to_owned(),
        candidate_id: "cand1".to_owned(),
        candidate_version: 3,
        candidate_status: "accepted".to_owned(),
        retention_until: "2028-03-01".to_owned(),
        legal_name: "Jane Doe".to_owned(),
        email: "jane.doe@example.com".to_owned(),
        phone: None,
        consent_evidence: "consent-form-1".to_owned(),
        accepted_evidence: Some("signed-offer-1".to_owned()),
        currency: "THB".to_owned(),
        base_amount_minor: 6500000,
        start_date: "2027-03-01".to_owned(),
        job_title: "Engineer".to_owned(),
        status: "open".to_owned(),
        created_at: 42,
    }
}

#[derive(Clone)]
struct Fake {
    requisitions: Vec<Requisition>,
    applications: Vec<Application>,
    detail: Option<ApplicationDetail>,
    privacy: Option<CandidatePrivacy>,
    handoffs: Vec<HireHandoffQueueRow>,
    handoff: Option<HireHandoffDetail>,
    hire_workspace: Option<HireWorkspace>,
    hire_workspace_fail: Option<RecruitError>,
    workspace: Option<Workspace>,
    fail: Option<RecruitError>,
}

impl Fake {
    fn sample() -> Self {
        let requisitions = sample_requisitions();
        Self {
            workspace: Some(Workspace {
                requisitions: requisitions.clone(),
                candidates: vec![Candidate {
                    id: "cand1".to_owned(),
                    name: "Jane Doe".to_owned(),
                    email: "jane.doe@example.com".to_owned(),
                    phone: Some("081-555-0100".to_owned()),
                    retention_until: "2028-01-01".to_owned(),
                    status: "active".to_owned(),
                    version: 3,
                    updated_at: 5,
                }],
                people: vec![Owner {
                    id: "user-1".to_owned(),
                    name: "Niran Owner".to_owned(),
                }],
                can_write: Some(true),
                purchases_present: false,
                candidate_new_work: true,
                application_new_work: true,
            }),
            requisitions,
            applications: sample_applications(),
            detail: Some(sample_detail()),
            privacy: Some(sample_privacy()),
            handoffs: sample_handoff_queue(),
            handoff: Some(sample_handoff()),
            hire_workspace: None,
            hire_workspace_fail: None,
            fail: None,
        }
    }

    fn with_hire_workspace(mut self, workspace: HireWorkspace) -> Self {
        self.hire_workspace = Some(workspace);
        self
    }

    fn hire_workspace_failing(mut self, error: RecruitError) -> Self {
        self.hire_workspace_fail = Some(error);
        self
    }

    fn failing(error: RecruitError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn without_requisitions() -> Self {
        let mut fake = Self::sample();
        fake.requisitions.clear();
        fake
    }

    fn without_applications() -> Self {
        let mut fake = Self::sample();
        fake.applications.clear();
        fake
    }

    fn with_erased_candidate(mut self) -> Self {
        if let Some(workspace) = &mut self.workspace {
            for candidate in &mut workspace.candidates {
                if candidate.id == "cand1" {
                    candidate.status = "erased".to_owned();
                }
            }
        }
        self
    }

    fn with_erased_handoffs(mut self) -> Self {
        for row in &mut self.handoffs {
            if row.candidate_id == "cand1" {
                row.candidate_status = "erased".to_owned();
            }
        }
        if let Some(handoff) = &mut self.handoff {
            if handoff.candidate_id == "cand1" {
                handoff.candidate_status = "erased".to_owned();
                handoff.phone = Some("081-555-0100".to_owned());
            }
        }
        self
    }
}

impl RecruitPort for Fake {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage> {
        let page = RequisitionPage {
            items: self.requisitions.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>> {
        let found = self.requisitions.iter().find(|req| req.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_requisition_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RequisitionDetail>> {
        let found = self.requisitions.iter().find(|req| req.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|requisition| RequisitionDetail {
                    events: vec![RequisitionEvent {
                        version: 1,
                        action: "create".to_owned(),
                        actor_id: "user-1".to_owned(),
                        reason: "Headcount opened".to_owned(),
                        status: "draft".to_owned(),
                        created_at: 10,
                    }],
                    requisition,
                })),
            }
        })
    }

    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage> {
        let page = ApplicationPage {
            items: self.applications.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>> {
        let found = self.applications.iter().find(|app| app.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_application_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ApplicationDetail>> {
        let found = self
            .detail
            .as_ref()
            .filter(|detail| detail.application.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_candidate_privacy<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CandidatePrivacy>> {
        let found = self
            .privacy
            .as_ref()
            .filter(|view| view.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_hire_handoffs<'a>(&'a self) -> Fut<'a, Vec<HireHandoffQueueRow>> {
        let rows = self.handoffs.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(rows),
            }
        })
    }

    fn get_hire_handoff<'a>(&'a self, id: &'a str) -> Fut<'a, Option<HireHandoffDetail>> {
        let found = self.handoff.as_ref().filter(|h| h.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_hire_workspace<'a>(&'a self, id: &'a str) -> Fut<'a, Option<HireWorkspace>> {
        let found = self
            .hire_workspace
            .clone()
            .filter(|workspace| workspace.handoff.id == id);
        let own_fail = self.hire_workspace_fail.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = own_fail.or(fail) {
                return Err(error);
            }
            Ok(found)
        })
    }

    fn get_workspace<'a>(&'a self) -> Fut<'a, Workspace> {
        let found = self.workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(workspace) => Ok(workspace),
                None => Err(RecruitError::Unavailable(
                    "Recruit workspace is unavailable here.".to_owned(),
                )),
            }
        })
    }
}

#[test]
fn recruit_home_renders_tiles() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Recruit · acme");
    assert_has(&rendered, "Requisitions");
    assert_has(&rendered, "Applications");
    assert_has(&rendered, "2");
    assert_has(&rendered, "First page");
}

#[test]
fn requisition_list_renders_rows() {
    let rendered = render(requisition_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Engineer");
    assert_has(&rendered, "open · 3 openings");
    assert_has(&rendered, "2027-01-15");
    assert_has(&rendered, "Designer");
    assert_has(&rendered, "draft · 1 openings");
    assert_has(&rendered, "2027-02-01");
    assert_has(&rendered, "New requisition");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn requisition_record_renders_detail_and_actions() {
    let rendered = render(requisition_record_root, props(Fake::sample(), "req2"));
    assert_has(&rendered, "Designer");
    assert_has(&rendered, "Draft");
    assert_has(&rendered, "2027-02-01");
    assert_has(&rendered, "user-1");
    assert_has(&rendered, "Approve requisition");
    assert_has(&rendered, "Reject requisition");
    assert_has(&rendered, "Cancel requisition");
}

#[test]
fn candidate_pipeline_renders_board() {
    let rendered = render(pipeline_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Candidate pipeline");
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "John Smith");
    assert_has(&rendered, "Interview · 1");
    assert_has(&rendered, "Applied · 1");
    assert_has(&rendered, "2 of 2 applications");
    assert_has(&rendered, "All stages");
    assert_has(&rendered, "Record candidate consent");
    assert_has(&rendered, "Create application");
}

#[test]
fn application_list_renders_pipeline() {
    let rendered = render(application_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "John Smith");
    assert_has(&rendered, "Interview");
    assert_has(&rendered, "2 of 2 applications");
}

#[test]
fn application_record_renders_detail_proposal_and_review() {
    let rendered = render(application_record_root, props(Fake::sample(), "app1"));
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "2028-01-01");
    assert_has(&rendered, "Record proposal");
    assert_has(&rendered, "Interview feedback");
    assert_has(&rendered, "Hire");
    assert_has(&rendered, "85.00%");
    assert_has(&rendered, "Strong panel evidence");
    assert_has(&rendered, "Submitted");
    assert_has(&rendered, "Review proposal");
    assert_has(&rendered, "Accept proposal");
    assert_has(&rendered, "Reject proposal");
    assert_has(&rendered, "Withdraw candidate");
    assert_has(&rendered, "Version 2 · interview · Scheduled panel");
}

fn buys(new_work: bool, settle_existing: bool) -> PrivacyPurchase {
    PrivacyPurchase {
        new_work,
        settle_existing,
        history: true,
        revision: "rev-1".to_owned(),
    }
}

#[test]
fn application_record_purchase_denial_hides_denied_actions() {
    let mut fake = Fake::sample();
    let detail = fake.detail.as_mut().expect("detail");
    detail.purchases = Some(std::collections::BTreeMap::from([(
        "recruit.applications".to_owned(),
        buys(false, false),
    )]));
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_lacks(&rendered, "Accept proposal");
    assert_lacks(&rendered, "Reject proposal");
    assert_lacks(&rendered, "Withdraw candidate");
    let mut fake = Fake::sample();
    let detail = fake.detail.as_mut().expect("detail");
    detail.purchases = Some(std::collections::BTreeMap::from([(
        "recruit.applications".to_owned(),
        buys(false, true),
    )]));
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_has(&rendered, "Reject proposal");
    assert_lacks(&rendered, "Accept proposal");
    assert_has(&rendered, "Withdraw candidate");
}

#[test]
fn candidate_privacy_record_renders_detail_and_actions() {
    let rendered = render(privacy_record_root, props(Fake::sample(), "cand1"));
    assert_has(&rendered, "cand1");
    assert_has(&rendered, "Active");
    assert_has(&rendered, "2028-01-01");
    assert_has(&rendered, "Released");
    assert_has(&rendered, "Privacy decisions");
    assert_has(&rendered, "Preserve candidate contact");
    assert_has(&rendered, "Withdraw recruitment processing");
    assert_has(&rendered, "Revision 1 · Preserve candidate contact · 1730000000");
}

#[test]
fn requisition_list_empty_shows_empty_state() {
    let rendered = render(
        requisition_list_root,
        props(Fake::without_requisitions(), ""),
    );
    assert_has(&rendered, "No requisitions yet");
    assert_lacks(&rendered, "Engineer");
}

#[test]
fn candidate_pipeline_empty_shows_empty_state() {
    let rendered = render(
        pipeline_root,
        props(Fake::without_applications(), ""),
    );
    assert_has(&rendered, "No applications yet");
    assert_lacks(&rendered, "John Smith");
}

#[test]
fn requisition_list_unauthorized_shows_sign_in() {
    let rendered = render(
        requisition_list_root,
        props(Fake::failing(RecruitError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Engineer");
}

#[test]
fn recruit_home_unavailable_shows_error_tile() {
    let rendered = render(
        home_root,
        props(
            Fake::failing(RecruitError::Unavailable("down".to_owned())),
            "",
        ),
    );
    assert_has(&rendered, "down");
    assert_lacks(&rendered, "First page");
}

#[test]
fn requisition_record_missing_shows_not_found() {
    let rendered = render(requisition_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Requisition not found");
    assert_lacks(&rendered, "Designer");
}

#[test]
fn application_record_missing_shows_not_found() {
    let rendered = render(application_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Application not found");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn candidate_privacy_record_missing_shows_not_found() {
    let rendered = render(privacy_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Candidate not found");
    assert_lacks(&rendered, "Preserve candidate contact");
}

#[test]
fn application_record_unauthorized_shows_sign_in() {
    let rendered = render(
        application_record_root,
        props(Fake::failing(RecruitError::Unauthorized), "app1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn candidate_privacy_record_unauthorized_shows_sign_in() {
    let rendered = render(
        privacy_record_root,
        props(Fake::failing(RecruitError::Unauthorized), "cand1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "2028-01-01");
}

#[test]
fn candidate_record_renders_facts() {
    let rendered = render(candidate_record_root, props(Fake::sample(), "cand1"));
    assert_has(&rendered, "Recruit · acme");
    assert_has(&rendered, "Candidate");
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "081-555-0100");
    assert_has(&rendered, "Active");
    assert_has(&rendered, "2028-01-01");
    assert_lacks(&rendered, "Candidate not found");
}

#[test]
fn candidate_record_erased_hides_contact_details() {
    let rendered = render(
        candidate_record_root,
        props(Fake::sample().with_erased_candidate(), "cand1"),
    );
    assert_has(&rendered, "contact has been erased");
    assert_has(&rendered, "Erased");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "081-555-0100");
    assert_lacks(&rendered, "Candidate not found");
}

#[test]
fn home_erased_candidate_hides_contact_in_lists() {
    let fake = Fake::sample().with_erased_candidate().with_erased_handoffs();
    let rendered = render(home_root, props(fake, ""));
    assert_has(&rendered, "Erased candidate");
    assert_has(&rendered, "Erased");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "081-555-0100");
}

#[test]
fn candidate_record_missing_shows_not_found() {
    let rendered = render(candidate_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Candidate not found");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn candidate_record_unauthorized_shows_sign_in() {
    let rendered = render(
        candidate_record_root,
        props(Fake::failing(RecruitError::Unauthorized), "cand1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn candidate_record_section_overview_renders_facts() {
    let mut root_props = props(Fake::sample(), "cand1");
    root_props.section = "overview".to_owned();
    let rendered = render(candidate_record_section_root, root_props);
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Candidate not found");
}

#[test]
fn candidate_record_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "cand1");
    root_props.section = "history".to_owned();
    let rendered = render(candidate_record_section_root, root_props);
    assert_has(&rendered, "Candidate not found");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn requisition_record_renders_history() {
    let rendered = render(requisition_record_root, props(Fake::sample(), "req2"));
    assert_has(&rendered, "Designer");
    assert_has(&rendered, "Requisition history");
    assert_has(&rendered, "Headcount opened");
    assert_has(&rendered, "create");
    assert_lacks(&rendered, "No requisition history has been recorded.");
    assert_lacks(&rendered, "Requisition not found");
}

#[test]
fn requisition_record_section_overview_renders_facts() {
    let mut root_props = props(Fake::sample(), "req2");
    root_props.section = "overview".to_owned();
    let rendered = render(requisition_record_section_root, root_props);
    assert_has(&rendered, "Designer");
    assert_has(&rendered, "Headcount opened");
    assert_lacks(&rendered, "Requisition not found");
}

#[test]
fn requisition_record_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "req2");
    root_props.section = "history".to_owned();
    let rendered = render(requisition_record_section_root, root_props);
    assert_has(&rendered, "Requisition not found");
    assert_lacks(&rendered, "Designer");
    assert_lacks(&rendered, "Headcount opened");
}

#[test]
fn requisition_record_unauthorized_shows_sign_in() {
    let rendered = render(
        requisition_record_root,
        props(Fake::failing(RecruitError::Unauthorized), "req2"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Designer");
    assert_lacks(&rendered, "Headcount opened");
}

#[test]
fn application_record_section_overview_renders_facts() {
    let mut root_props = props(Fake::sample(), "app1");
    root_props.section = "overview".to_owned();
    let rendered = render(application_record_section_root, root_props);
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "Strong panel evidence");
    assert_lacks(&rendered, "Application not found");
}

#[test]
fn application_record_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "app1");
    root_props.section = "history".to_owned();
    let rendered = render(application_record_section_root, root_props);
    assert_has(&rendered, "Application not found");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Strong panel evidence");
}

#[test]
fn application_record_pane_renders_detail_and_writes() {
    let rendered = render(application_record_pane_root, props(Fake::sample(), "app1"));
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "2028-01-01");
    assert_has(&rendered, "Interview feedback");
    assert_has(&rendered, "Strong panel evidence");
    assert_has(&rendered, "Accept proposal");
    assert_has(&rendered, "Withdraw candidate");
    assert_has(&rendered, "Version 2 · interview · Scheduled panel");
    assert_lacks(&rendered, "Application not found");
}

#[test]
fn application_record_pane_missing_shows_not_found() {
    let rendered = render(application_record_pane_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Application not found");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Strong panel evidence");
}

#[test]
fn application_record_pane_unauthorized_shows_sign_in() {
    let rendered = render(
        application_record_pane_root,
        props(Fake::failing(RecruitError::Unauthorized), "app1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Strong panel evidence");
}

#[test]
fn application_record_pane_section_overview_renders_facts() {
    let mut root_props = props(Fake::sample(), "app1");
    root_props.section = "overview".to_owned();
    let rendered = render(application_record_pane_section_root, root_props);
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "Strong panel evidence");
    assert_lacks(&rendered, "Application not found");
}

#[test]
fn application_record_pane_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "app1");
    root_props.section = "documents".to_owned();
    let rendered = render(application_record_pane_section_root, root_props);
    assert_has(&rendered, "Application not found");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Strong panel evidence");
}

#[test]
fn candidate_record_pane_renders_facts() {
    let rendered = render(candidate_record_pane_root, props(Fake::sample(), "cand1"));
    assert_has(&rendered, "Recruit · acme");
    assert_has(&rendered, "Candidate");
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "081-555-0100");
    assert_has(&rendered, "Active");
    assert_has(&rendered, "2028-01-01");
    assert_lacks(&rendered, "Candidate not found");
}

#[test]
fn candidate_record_pane_missing_shows_not_found() {
    let rendered = render(candidate_record_pane_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Candidate not found");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn candidate_record_pane_unauthorized_shows_sign_in() {
    let rendered = render(
        candidate_record_pane_root,
        props(Fake::failing(RecruitError::Unauthorized), "cand1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn candidate_record_pane_section_overview_renders_facts() {
    let mut root_props = props(Fake::sample(), "cand1");
    root_props.section = "overview".to_owned();
    let rendered = render(candidate_record_pane_section_root, root_props);
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Candidate not found");
}

#[test]
fn candidate_record_pane_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "cand1");
    root_props.section = "privacy".to_owned();
    let rendered = render(candidate_record_pane_section_root, root_props);
    assert_has(&rendered, "Candidate not found");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn requisition_record_pane_renders_detail_and_writes() {
    let rendered = render(requisition_record_pane_root, props(Fake::sample(), "req2"));
    assert_has(&rendered, "Recruit · acme");
    assert_has(&rendered, "Designer");
    assert_has(&rendered, "2027-02-01");
    assert_has(&rendered, "Draft");
    assert_has(&rendered, "Requisition history");
    assert_has(&rendered, "Headcount opened");
    assert_has(&rendered, "Approve requisition");
    assert_has(&rendered, "Reject requisition");
    assert_lacks(&rendered, "Requisition not found");
}

#[test]
fn requisition_record_pane_missing_shows_not_found() {
    let rendered = render(requisition_record_pane_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Requisition not found");
    assert_lacks(&rendered, "Designer");
    assert_lacks(&rendered, "Headcount opened");
}

#[test]
fn requisition_record_pane_unauthorized_shows_sign_in() {
    let rendered = render(
        requisition_record_pane_root,
        props(Fake::failing(RecruitError::Unauthorized), "req2"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Designer");
    assert_lacks(&rendered, "Headcount opened");
}

#[test]
fn requisition_record_pane_forbidden_shows_access_denied() {
    let rendered = render(
        requisition_record_pane_root,
        props(Fake::failing(RecruitError::Forbidden), "req2"),
    );
    assert_has(&rendered, "Access denied");
    assert_lacks(&rendered, "Designer");
    assert_lacks(&rendered, "Headcount opened");
}

#[test]
fn requisition_record_pane_section_overview_renders_facts() {
    let mut root_props = props(Fake::sample(), "req2");
    root_props.section = "overview".to_owned();
    let rendered = render(requisition_record_pane_section_root, root_props);
    assert_has(&rendered, "Designer");
    assert_has(&rendered, "Headcount opened");
    assert_lacks(&rendered, "Requisition not found");
}

#[test]
fn requisition_record_pane_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "req2");
    root_props.section = "history".to_owned();
    let rendered = render(requisition_record_pane_section_root, root_props);
    assert_has(&rendered, "Requisition not found");
    assert_lacks(&rendered, "Designer");
    assert_lacks(&rendered, "Headcount opened");
}

#[test]
fn hire_handoff_queue_renders_rows() {
    let rendered = render(hire_handoff_queue_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Recruit · acme");
    assert_has(&rendered, "Hire handoffs");
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "Engineer · Waiting for People");
    assert_has(&rendered, "THB 65000.00");
    assert_lacks(&rendered, "No hire handoffs yet");
}

#[test]
fn hire_handoff_queue_unauthorized_shows_sign_in() {
    let rendered = render(
        hire_handoff_queue_root,
        props(Fake::failing(RecruitError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Jane Doe");
}

#[test]
fn hire_handoff_queue_forbidden_shows_access_denied() {
    let rendered = render(
        hire_handoff_queue_root,
        props(Fake::failing(RecruitError::Forbidden), ""),
    );
    assert_has(&rendered, "Access denied");
    assert_lacks(&rendered, "Jane Doe");
}

#[test]
fn hire_handoff_record_renders_detail() {
    let rendered = render(hire_handoff_record_root, props(Fake::sample(), "hire1"));
    assert_has(&rendered, "Recruit · acme");
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "2027-03-01");
    assert_has(&rendered, "THB 65000.00");
    assert_has(&rendered, "Open");
    assert_has(&rendered, "Company HR completes onboarding in People.");
    assert_lacks(&rendered, "Hire handoff not found");
}

#[test]
fn hire_handoff_record_erased_hides_contact_details() {
    let rendered = render(
        hire_handoff_record_root,
        props(Fake::sample().with_erased_handoffs(), "hire1"),
    );
    assert_has(&rendered, "contact has been erased");
    assert_has(&rendered, "Engineer");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "081-555-0100");
    assert_lacks(&rendered, "Hire handoff not found");
}

#[test]
fn hire_handoff_queue_erased_hides_candidate_name() {
    let rendered = render(
        hire_handoff_queue_root,
        props(Fake::sample().with_erased_handoffs(), ""),
    );
    assert_has(&rendered, "Erased candidate");
    assert_lacks(&rendered, "Jane Doe");
}

#[test]
fn hire_handoff_record_missing_shows_not_found() {
    let rendered = render(hire_handoff_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Hire handoff not found");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn hire_handoff_record_unauthorized_shows_sign_in() {
    let rendered = render(
        hire_handoff_record_root,
        props(Fake::failing(RecruitError::Unauthorized), "hire1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn hire_handoff_record_forbidden_shows_access_denied() {
    let rendered = render(
        hire_handoff_record_root,
        props(Fake::failing(RecruitError::Forbidden), "hire1"),
    );
    assert_has(&rendered, "Access denied");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn hire_handoff_record_pane_section_overview_renders_facts() {
    let mut root_props = props(Fake::sample(), "hire1");
    root_props.section = "overview".to_owned();
    let rendered = render(hire_handoff_record_pane_section_root, root_props);
    assert_has(&rendered, "Jane Doe");
    assert_lacks(&rendered, "Hire handoff not found");
    let pane = render(hire_handoff_record_pane_root, props(Fake::sample(), "hire1"));
    assert_has(&pane, "jane.doe@example.com");
}

#[test]
fn hire_handoff_record_pane_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "hire1");
    root_props.section = "history".to_owned();
    let rendered = render(hire_handoff_record_pane_section_root, root_props);
    assert_has(&rendered, "Hire handoff not found");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
}

#[test]
fn candidate_privacy_record_pane_renders_detail_and_actions() {
    let rendered = render(privacy_record_pane_root, props(Fake::sample(), "cand1"));
    assert_has(&rendered, "Candidate privacy");
    assert_has(&rendered, "cand1");
    assert_lacks(&rendered, "Candidate not found");
}

#[test]
fn candidate_privacy_record_pane_section_unknown_hides_record() {
    let mut root_props = props(Fake::sample(), "cand1");
    root_props.section = "history".to_owned();
    let rendered = render(privacy_record_pane_section_root, root_props);
    assert_has(&rendered, "Candidate not found");
    assert_lacks(&rendered, "cand1");
}

fn sample_hire_workspace() -> HireWorkspace {
    HireWorkspace {
        company_id: "co1".to_owned(),
        handoff: HireWorkspaceHandoff {
            id: "hire1".to_owned(),
            application_id: Some("app1".to_owned()),
            offer_version: 4,
            candidate_version: 3,
            legal_name: "Jane Doe".to_owned(),
            email: "jane.doe@example.com".to_owned(),
            job_title: "Engineer".to_owned(),
            currency: "THB".to_owned(),
            base_amount_minor: 6_500_000,
            start_date: "2027-03-01".to_owned(),
        },
        receipt: None,
        pay_groups: vec![HirePayGroupOption {
            id: "pg-1".to_owned(),
            name: "Monthly".to_owned(),
            currency: "THB".to_owned(),
            frequency: "monthly".to_owned(),
        }],
        people: vec![HirePersonMatch {
            id: "person-1".to_owned(),
            legal_name: "Jane Doe".to_owned(),
            version: 2,
            status: "active".to_owned(),
            merged_into_id: None,
        }],
        can_consume: true,
        can_create_pay_group: Some(false),
        purchase: None,
    }
}

#[test]
fn hire_handoff_record_renders_pay_group_form() {
    let mut workspace = sample_hire_workspace();
    workspace.pay_groups.clear();
    workspace.people.clear();
    workspace.can_consume = false;
    workspace.can_create_pay_group = Some(true);
    let fake = Fake::sample().with_hire_workspace(workspace);
    let rendered = render(hire_handoff_record_root, props(fake, "hire1"));
    assert_has(&rendered, "HR onboarding");
    assert_has(&rendered, "Pay group name");
    assert_has(&rendered, "Create pay group");
    assert_has(&rendered, "An active same-currency Company pay group is required.");
    assert_lacks(&rendered, "Consume accepted hire");
}

#[test]
fn hire_handoff_record_renders_consume_form_with_reconcile() {
    let fake = Fake::sample().with_hire_workspace(sample_hire_workspace());
    let rendered = render(hire_handoff_record_root, props(fake, "hire1"));
    assert_has(&rendered, "HR onboarding");
    assert_has(&rendered, "Monthly");
    assert_has(&rendered, "Company pay group");
    assert_has(&rendered, "Existing matching identity");
    assert_has(&rendered, "HR intake evidence");
    assert_has(&rendered, "Consume accepted hire");
    assert_lacks(&rendered, "Create pay group");
}

#[test]
fn hire_handoff_record_onboarding_denied_hides_both_forms() {
    let mut workspace = sample_hire_workspace();
    workspace.can_consume = false;
    let fake = Fake::sample().with_hire_workspace(workspace);
    let rendered = render(hire_handoff_record_root, props(fake, "hire1"));
    assert_has(&rendered, "HR onboarding");
    assert_has(&rendered, "Review the accepted offer revision");
    assert_lacks(&rendered, "Create pay group");
    assert_lacks(&rendered, "Pay group name");
    assert_lacks(&rendered, "Consume accepted hire");
    assert_lacks(&rendered, "Company pay group");
}

#[test]
fn hire_handoff_record_consumed_shows_receipt() {
    let mut workspace = sample_hire_workspace();
    workspace.can_consume = false;
    workspace.receipt = Some(HireReceipt {
        id: "rcpt1".to_owned(),
        person_id: "person-1".to_owned(),
        engagement_id: "eng-1".to_owned(),
        compensation_id: "comp-1".to_owned(),
        source_offer_version: 4,
        source_candidate_version: 3,
        created_at: 99,
    });
    let fake = Fake::sample().with_hire_workspace(workspace);
    let rendered = render(hire_handoff_record_root, props(fake, "hire1"));
    assert_has(&rendered, "HR onboarding");
    assert_has(&rendered, "Consumed");
    assert_has(&rendered, "rcpt1");
    assert_has(&rendered, "eng-1");
    assert_lacks(&rendered, "Create pay group");
    assert_lacks(&rendered, "Consume accepted hire");
}

#[test]
fn hire_handoff_record_workspace_forbidden_shows_access_denied() {
    let fake = Fake::sample().hire_workspace_failing(RecruitError::Forbidden);
    let rendered = render(hire_handoff_record_root, props(fake, "hire1"));
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "Access denied");
    assert_lacks(&rendered, "Create pay group");
    assert_lacks(&rendered, "Consume accepted hire");
}
