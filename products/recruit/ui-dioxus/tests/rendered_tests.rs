use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_recruit_product_ui::port::{
    Application, ApplicationDetail, ApplicationDocumentContext, ApplicationEvent, ApplicationPage,
    Candidate, CandidatePrivacy, DocumentPage, ERASED_CANDIDATE_LABEL, Fut, HireHandoff,
    HireHandoffDetail,
    HireHandoffQueueRow,
    HirePayGroupOption,
    HirePersonMatch, HireReceipt, HireWorkspace, HireWorkspaceHandoff, Offer, Owner,
    PrivacyEvent, PrivacyPurchase, Proposal, ProposalReceipt, Recommendation, RecruitError,
    RecruitPort, Requisition, RequisitionReceipt,
    RequisitionDetail, RequisitionEvent,
    RequisitionPage, Workspace,
};
use erpx_recruit_product_ui::screens::{
    ApplicationList, ApplicationRecord, ApplicationRecordPane, ApplicationRecordPaneSection,
    ApplicationRecordSection, CandidatePipeline, CandidatePrivacyRecord,
    CandidatePrivacyRecordPane, CandidatePrivacyRecordPaneSection, CandidateRecord,
    CandidateRecordPane, CandidateRecordPaneSection, CandidateRecordSection, HireHandoffQueue,
    HireHandoffRecord, HireHandoffRecordPane, HireHandoffRecordPaneSection, HireHandoffRecordSection,
    RecruitHome,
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
    next_port: Option<Port>,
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

fn hire_handoff_record_section_root(props: RootProps) -> Element {
    HireHandoffRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn switchable_requisition_list_root(props: RootProps) -> Element {
    let mut swapped = use_signal(|| false);
    let use_next = *swapped.read();
    let port = if use_next {
        props.next_port.clone().unwrap_or_else(|| props.port.clone())
    } else {
        props.port.clone()
    };
    let holding_slug = props.holding_slug.clone();
    rsx! {
        button { onclick: move |_| swapped.set(true), "switch-actor-511" }
        { RequisitionList(port.0, holding_slug) }
    }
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
        next_port: None,
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: String::new(),
    }
}

fn switch_props(old: Fake, new: Fake) -> RootProps {
    RootProps {
        port: Port(Arc::new(old)),
        next_port: Some(Port(Arc::new(new))),
        holding_slug: "acme".to_owned(),
        id: String::new(),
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
        candidate_status: Some("active".to_owned()),
        interview_starts_at: None,
        interview_ends_at: None,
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
            created_at: 1730000000000,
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
    req_fail: Option<RecruitError>,
    stale_req_detail: bool,
    proposals: Arc<AtomicUsize>,
    proposal_keys: Arc<Mutex<Vec<String>>>,
    proposal_pending: bool,
    proposal_fail_first: bool,
    doc_context: Option<ApplicationDocumentContext>,
    doc_context_fail: Option<RecruitError>,
    doc_context_fail_first: bool,
    doc_context_calls: Arc<AtomicUsize>,
    detail_fail_first: bool,
    detail_calls: Arc<AtomicUsize>,
    stale_detail: bool,
    stamp: Arc<Mutex<String>>,
    list_held: Arc<AtomicBool>,
    list_wake: Arc<Mutex<Option<Waker>>>,
    list_calls: Arc<Mutex<Vec<String>>>,
    creates: Arc<Mutex<Vec<(String, String)>>>,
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
            req_fail: None,
            stale_req_detail: false,
            proposals: Arc::new(AtomicUsize::new(0)),
            proposal_keys: Arc::new(Mutex::new(Vec::new())),
            proposal_pending: false,
            proposal_fail_first: false,
            doc_context: Some(ApplicationDocumentContext {
                candidate_id: Some("cand1".to_owned()),
                candidate_version: Some(3),
                can_read_documents: Some(true),
                can_manage_documents: Some(true),
                offer_documents_editable: Some(true),
                candidate_settle_existing: None,
                offer_settle_existing: None,
            }),
            doc_context_fail: None,
            doc_context_fail_first: false,
            doc_context_calls: Arc::new(AtomicUsize::new(0)),
            detail_fail_first: false,
            detail_calls: Arc::new(AtomicUsize::new(0)),
            stale_detail: false,
            stamp: Arc::new(Mutex::new(String::new())),
            list_held: Arc::new(AtomicBool::new(false)),
            list_wake: Arc::new(Mutex::new(None)),
            list_calls: Arc::new(Mutex::new(Vec::new())),
            creates: Arc::new(Mutex::new(Vec::new())),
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
        let mut erased_name: Option<String> = None;
        if let Some(workspace) = &mut self.workspace {
            for candidate in &mut workspace.candidates {
                if candidate.id == "cand1" {
                    candidate.status = "erased".to_owned();
                    erased_name = Some(candidate.name.clone());
                }
            }
        }
        if let Some(name) = erased_name {
            for application in &mut self.applications {
                if application.candidate == name {
                    application.candidate = ERASED_CANDIDATE_LABEL.to_owned();
                }
            }
            if let Some(detail) = &mut self.detail {
                if detail.application.candidate == name {
                    detail.application.candidate = ERASED_CANDIDATE_LABEL.to_owned();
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
    fn scope_stamp(&self) -> String {
        self.stamp.lock().expect("stamp").clone()
    }

    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage> {
        self.list_calls
            .lock()
            .expect("list calls")
            .push(self.scope_stamp());
        let page = RequisitionPage {
            items: self.requisitions.clone(),
        };
        let fail = self.req_fail.clone().or_else(|| self.fail.clone());
        let hold = self.list_held.load(Ordering::SeqCst);
        let held = self.list_held.clone();
        let wake = self.list_wake.clone();
        Box::pin(async move {
            if hold {
                std::future::poll_fn(move |cx| {
                    *wake.lock().expect("list wake") = Some(cx.waker().clone());
                    if held.load(Ordering::SeqCst) {
                        Poll::Pending
                    } else {
                        Poll::Ready(())
                    }
                })
                .await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn create_requisition<'a>(
        &'a self,
        title: &'a str,
        _openings: i64,
        _starts: &'a str,
        _description: &'a str,
        key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        self.creates
            .lock()
            .expect("creates")
            .push((self.scope_stamp(), title.to_owned()));
        let key = key.to_owned();
        Box::pin(async move {
            Ok(RequisitionReceipt {
                id: format!("talent-req-{key}"),
                status: "draft".to_owned(),
                version: 1,
            })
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
        let found = if self.stale_req_detail {
            self.requisitions.first().cloned()
        } else {
            self.requisitions.iter().find(|req| req.id == id).cloned()
        };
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
        let call = self.detail_calls.fetch_add(1, Ordering::SeqCst);
        let fail_first = self.detail_fail_first;
        let found = self.detail.as_ref().cloned().filter(|detail| {
            self.stale_detail || detail.application.id == id
        });
        let fail = self.fail.clone();
        Box::pin(async move {
            if fail_first && call == 0 {
                return Err(RecruitError::Unauthorized);
            }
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

    fn create_proposal<'a>(
        &'a self,
        _application_id: &'a str,
        _application_version: i64,
        _recommendation: Recommendation,
        _score_bps: i64,
        _evidence: &'a str,
        key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        let call = self.proposals.fetch_add(1, Ordering::SeqCst);
        self.proposal_keys
            .lock()
            .expect("proposal keys")
            .push(key.to_owned());
        let pending = self.proposal_pending;
        let fail = if self.proposal_fail_first && call == 0 {
            Some(RecruitError::Unavailable(
                "proposal outcome unknown".to_owned(),
            ))
        } else {
            None
        };
        let key = key.to_owned();
        Box::pin(async move {
            if pending {
                std::future::pending::<()>().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(ProposalReceipt {
                    id: format!("talent-proposal-{key}"),
                    status: "submitted".to_owned(),
                    version: 1,
                }),
            }
        })
    }

    fn get_application_document_context<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<ApplicationDocumentContext>> {
        let call = self.doc_context_calls.fetch_add(1, Ordering::SeqCst);
        let ctx = self.doc_context.clone();
        let fail = self.doc_context_fail.clone();
        let fail_first = self.doc_context_fail_first;
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            if fail_first && call == 0 {
                return Err(RecruitError::Unavailable(
                    "document context down".to_owned(),
                ));
            }
            match ctx {
                Some(ctx) => Ok(Some(ctx)),
                None => Err(RecruitError::Unavailable(
                    "Application documents are unavailable here.".to_owned(),
                )),
            }
        })
    }

    fn list_candidate_documents<'a>(
        &'a self,
        _candidate_id: &'a str,
        _purpose: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move { Ok(DocumentPage { items: Vec::new() }) })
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
fn application_record_denied_or_stale_write_hides_sensitive_actions() {
    let mut fake = Fake::sample();
    fake.detail.as_mut().expect("detail").can_write = Some(false);
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_has(&rendered, "View only");
    assert_has(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Change application");
    assert_lacks(&rendered, "Accept proposal");
    assert_lacks(&rendered, "Reject proposal");
    assert_lacks(&rendered, "Withdraw candidate");
    let mut fake = Fake::sample();
    fake.detail.as_mut().expect("detail").can_write = None;
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_has(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "View only");
    assert_lacks(&rendered, "Change application");
    assert_lacks(&rendered, "Accept proposal");
    assert_lacks(&rendered, "Reject proposal");
    assert_lacks(&rendered, "Withdraw candidate");
    let rendered = render(application_record_root, props(Fake::sample(), "app1"));
    assert_has(&rendered, "Change application");
    assert_has(&rendered, "Accept proposal");
    assert_has(&rendered, "Reject proposal");
    assert_has(&rendered, "Withdraw candidate");
    assert_lacks(&rendered, "View only");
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
    assert_has(&rendered, "Revision 1 · Preserve candidate contact · 2024-10-27T03:33:20.000Z");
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
fn application_record_pane_forbidden_shows_access_denied() {
    let rendered = render(
        application_record_pane_root,
        props(Fake::failing(RecruitError::Forbidden), "app1"),
    );
    assert_has(&rendered, "Access denied");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Strong panel evidence");
    assert_lacks(&rendered, "Interview feedback");
    assert_lacks(&rendered, "Accept proposal");
    assert_lacks(&rendered, "Withdraw candidate");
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
fn hire_handoff_queue_missing_hire_context_denial_hides_stale_candidate_identity() {
    let control = render(hire_handoff_queue_root, props(Fake::sample(), ""));
    assert_has(&control, "Jane Doe");
    assert_has(&control, "Engineer · Waiting for People");
    assert_has(&control, "THB 65000.00");
    let rendered = render(
        hire_handoff_queue_root,
        props(
            Fake::failing(RecruitError::Invalid(
                "Company context is required for hire handoffs.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Company context is required for hire handoffs.");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "Engineer · Waiting for People");
    assert_lacks(&rendered, "THB 65000.00");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "No hire handoffs yet");
    assert_lacks(&rendered, "Try again");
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
fn hire_handoff_record_section_overview_renders_and_denied_scope_hides_record() {
    let mut root_props = props(Fake::sample(), "hire1");
    root_props.section = "overview".to_owned();
    let rendered = render(hire_handoff_record_section_root, root_props);
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "2027-03-01");
    assert_has(&rendered, "THB 65000.00");
    assert_lacks(&rendered, "Hire handoff not found");
    assert_lacks(&rendered, "Access denied");
    let mut root_props = props(Fake::sample(), "hire1");
    root_props.section = "history".to_owned();
    let rendered = render(hire_handoff_record_section_root, root_props);
    assert_has(&rendered, "Hire handoff not found");
    assert_lacks(&rendered, "Jane Doe");
    assert_lacks(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "THB 65000.00");
    let mut root_props = props(Fake::failing(RecruitError::Forbidden), "hire1");
    root_props.section = "overview".to_owned();
    let live = Live::start_with(hire_handoff_record_section_root, root_props);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Try again"));
    assert!(!live.showing("Jane Doe"));
    assert!(!live.showing("jane.doe@example.com"));
    assert!(!live.showing("THB 65000.00"));
    assert!(!live.showing("Hire handoff not found"));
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

#[test]
fn candidate_privacy_record_denied_flags_hide_privacy_actions() {
    let rendered = render(privacy_record_root, props(Fake::sample(), "cand1"));
    assert_has(&rendered, "cand1");
    assert_has(&rendered, "Active");
    assert_has(&rendered, "2028-01-01");
    assert_has(&rendered, "Preserve candidate contact");
    assert_has(&rendered, "Withdraw recruitment processing");
    let mut fake = Fake::sample();
    let privacy = fake.privacy.as_mut().expect("privacy");
    privacy.can_hold = Some(false);
    privacy.can_withdraw = Some(false);
    privacy.history.clear();
    let rendered = render(privacy_record_root, props(fake, "cand1"));
    assert_has(&rendered, "cand1");
    assert_has(&rendered, "Active");
    assert_has(&rendered, "2028-01-01");
    assert_lacks(&rendered, "Preserve candidate contact");
    assert_lacks(&rendered, "Withdraw recruitment processing");
    let rendered = render(
        privacy_record_root,
        props(Fake::failing(RecruitError::Forbidden), "cand1"),
    );
    assert_has(&rendered, "Access denied");
    assert_lacks(&rendered, "cand1");
    assert_lacks(&rendered, "Preserve candidate contact");
}

#[test]
fn application_record_embedded_hire_workspace_supported_then_denied_and_stale_clears_forms() {
    let mut fake = Fake::sample().with_hire_workspace(sample_hire_workspace());
    fake.detail.as_mut().expect("detail").handoff = Some(HireHandoff {
        id: "hire1".to_owned(),
        offer_id: "offer1".to_owned(),
        candidate_id: "cand1".to_owned(),
        source_offer_version: 4,
        status: "open".to_owned(),
        created_at: 42,
    });
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_has(&rendered, "Loading hire workspace…");
    assert_has(&rendered, "jane.doe@example.com");
    assert_has(&rendered, "HR onboarding");
    assert_has(&rendered, "Monthly");
    assert_has(&rendered, "Existing matching identity");
    assert_has(&rendered, "Consume accepted hire");
    assert_lacks(&rendered, "Access denied");
    let mut fake = Fake::sample()
        .with_hire_workspace(sample_hire_workspace())
        .hire_workspace_failing(RecruitError::Forbidden);
    fake.detail.as_mut().expect("detail").handoff = Some(HireHandoff {
        id: "hire1".to_owned(),
        offer_id: "offer1".to_owned(),
        candidate_id: "cand1".to_owned(),
        source_offer_version: 4,
        status: "open".to_owned(),
        created_at: 42,
    });
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_has(&rendered, "Access denied");
    assert_has(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Consume accepted hire");
    assert_lacks(&rendered, "Create pay group");
    assert_lacks(&rendered, "Monthly");
    assert_lacks(&rendered, "Existing matching identity");
    let mut fake = Fake::sample().with_hire_workspace(sample_hire_workspace());
    fake.detail.as_mut().expect("detail").handoff = Some(HireHandoff {
        id: "hire-stale".to_owned(),
        offer_id: "offer1".to_owned(),
        candidate_id: "cand1".to_owned(),
        source_offer_version: 4,
        status: "open".to_owned(),
        created_at: 42,
    });
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_has(&rendered, "Loading hire workspace…");
    assert_has(&rendered, "jane.doe@example.com");
    assert_lacks(&rendered, "Access denied");
    assert_lacks(&rendered, "Consume accepted hire");
    assert_lacks(&rendered, "Monthly");
    assert_lacks(&rendered, "Existing matching identity");
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    on: Vec<String>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
            on: Vec::new(),
            kids: Vec::new(),
            parent: None,
        }
    }
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El::blank("")],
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
            on: src.on.clone(),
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
                    let mut el = El::blank(&tag);
                    el.tag = tag;
                    self.els.push(el);
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    let mut el = El::blank("");
                    el.text = value;
                    self.els.push(el);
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
                        let at = self.els[parent]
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
                        let at = self.els[parent]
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
                        let at = self.els[parent]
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
                Mutation::NewEventListener { name } => {
                    let node = self.top();
                    if !self.els[node].on.contains(&name) {
                        self.els[node].on.push(name);
                    }
                }
                Mutation::RemoveEventListener { name } => {
                    let node = self.top();
                    self.els[node].on.retain(|on| *on != name);
                }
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

    fn button_idx(&self, label: &str) -> usize {
        self.live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).trim() == label)
            .expect("button element")
    }

    fn button_id(&self, label: &str) -> ElementId {
        self.id_of(self.button_idx(label))
    }

    fn field_id(&self, html_id: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == html_id)
            })
            .expect("field element");
        self.id_of(node)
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

fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
}

impl Live {
    fn start(fake: Fake) -> Self {
        Self::start_with(application_record_pane_root, props(fake, "app1"))
    }

    fn start_with<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Self {
        install();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props),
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
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn click(&mut self, label: &str) {
        let id = self.tree.button_id(label);
        self.send("click", Box::new(Click), id);
    }

    fn click_containing(&mut self, needle: &str) {
        let live_nodes = self.tree.live();
        let idx = live_nodes
            .into_iter()
            .find(|idx| {
                self.tree.els[*idx].tag == "button" && self.tree.text_of(*idx).contains(needle)
            })
            .expect("button containing text");
        let id = self.tree.id_of(idx);
        self.send("click", Box::new(Click), id);
    }

    fn fill(&mut self, html_id: &str, value: &str) {
        let id = self.tree.field_id(html_id);
        self.send(
            "input",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            id,
        );
    }

    fn press_enter(&mut self, label: &str) {
        let id = self.tree.button_id(label);
        self.send(
            "keydown",
            Box::new(KeyData {
                key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
                code: dioxus::html::Code::Enter,
            }),
            id,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn submit_disabled(&self, label: &str) -> bool {
        let idx = self.tree.button_idx(label);
        self.tree.els[idx]
            .attrs
            .iter()
            .any(|(key, value)| key == "disabled" && value != "false")
    }

    fn submit_listeners(&self, label: &str) -> Vec<String> {
        self.tree.els[self.tree.button_idx(label)].on.clone()
    }
}

fn proposal_fake(pending: bool, fail_first: bool) -> Fake {
    let mut fake = Fake::sample();
    fake.proposal_pending = pending;
    fake.proposal_fail_first = fail_first;
    let detail = fake.detail.as_mut().expect("detail");
    detail.proposal = None;
    detail.proposal_status = None;
    fake
}

fn fill_proposal(live: &mut Live) {
    live.fill("rec-proposal-score", "8750");
    live.fill("rec-proposal-evidence", "Strong panel evidence");
}

#[test]
fn proposal_pending_submit_ignores_repeated_click_and_enter() {
    let fake = proposal_fake(true, false);
    let calls = fake.proposals.clone();
    let keys = fake.proposal_keys.clone();
    let mut live = Live::start(fake);
    assert!(live.showing("Submit interview feedback"));
    fill_proposal(&mut live);
    assert!(!live.submit_disabled("Submit interview feedback"));
    live.click("Submit interview feedback");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("Saving…"));
    assert!(live.submit_disabled("Saving…"));
    assert!(!live
        .submit_listeners("Saving…")
        .iter()
        .any(|name| name == "keydown"));
    live.click("Saving…");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    live.press_enter("Saving…");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(keys.lock().expect("proposal keys").len(), 1);
}

#[test]
fn proposal_unknown_outcome_blocks_resubmit_and_retry_reuses_key() {
    let fake = proposal_fake(false, true);
    let calls = fake.proposals.clone();
    let keys = fake.proposal_keys.clone();
    let mut live = Live::start(fake);
    fill_proposal(&mut live);
    live.click("Submit interview feedback");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("proposal outcome unknown"));
    assert!(live.showing("Try again"));
    assert!(live.showing("Saving…"));
    live.click("Saving…");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    live.press_enter("Saving…");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    live.click("Try again");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let sent = keys.lock().expect("proposal keys").clone();
    assert_eq!(sent.len(), 2);
    assert!(!sent[0].is_empty());
    assert_eq!(sent[0], sent[1]);
    assert!(live.showing("Interview feedback saved"));
    assert!(!live.showing("Submit interview feedback"));
}

#[test]
fn candidate_pipeline_document_context_failure_retry_recovers_documents() {
    let mut fake = Fake::sample();
    fake.doc_context = Some(ApplicationDocumentContext {
        candidate_id: Some("cand1".to_owned()),
        candidate_version: Some(3),
        can_read_documents: Some(true),
        can_manage_documents: Some(true),
        offer_documents_editable: Some(true),
        candidate_settle_existing: None,
        offer_settle_existing: None,
    });
    fake.doc_context_fail_first = true;
    let calls = fake.doc_context_calls.clone();
    let mut live = Live::start_with(pipeline_root, props(fake, ""));
    assert!(live.showing("Candidate pipeline"));
    live.click_containing("Jane Doe");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("Change application"));
    assert!(live.showing("document context down"));
    assert!(live.showing("Try again"));
    assert!(!live.showing("Candidate documents"));
    live.click("Try again");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(!live.showing("document context down"));
    assert!(live.showing("Candidate documents"));
    assert!(live.showing("No documents yet."));
}

#[test]
fn proposal_stale_detail_hides_submit_control() {
    let mut fake = proposal_fake(false, false);
    fake.stale_detail = true;
    let rendered = render(application_record_pane_root, props(fake, "app2"));
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Submit interview feedback");
    assert_lacks(&rendered, "Interview feedback");
    assert_lacks(&rendered, "Jane Doe");
}

fn scoped_requisition(id: &str, title: &str) -> Requisition {
    let mut req = sample_requisitions()[0].clone();
    req.id = id.to_owned();
    req.title = title.to_owned();
    req
}

fn switchable_list_fake(old_error: Option<RecruitError>) -> Fake {
    let mut fake = Fake::sample();
    fake.requisitions = vec![scoped_requisition("req-old-511", "OldScope511")];
    fake.fail = old_error;
    *fake.stamp.lock().expect("stamp") = "actor-old-511".to_owned();
    fake.list_held.store(true, Ordering::SeqCst);
    fake
}

fn new_scope_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.requisitions = vec![scoped_requisition("req-new-511", "NewScope511")];
    *fake.stamp.lock().expect("stamp") = "actor-new-511".to_owned();
    fake
}

fn switch_actor_and_release(
    live: &mut Live,
    held: &Arc<AtomicBool>,
    wake: &Arc<Mutex<Option<Waker>>>,
    never: &str,
) {
    live.click("switch-actor-511");
    assert!(
        !live.showing(never),
        "old actor session presented {never:?}"
    );
    held.store(false, Ordering::SeqCst);
    if let Some(waker) = wake.lock().expect("list wake").take() {
        waker.wake();
    }
    let mut empty = 0;
    for _ in 0..128 {
        live.dom.process_events();
        let mutations = live.dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        live.tree.apply(mutations);
        assert!(
            !live.showing(never),
            "old actor session presented {never:?}"
        );
        if done {
            empty += 1;
            if empty >= 3 {
                break;
            }
        } else {
            empty = 0;
        }
    }
}

fn assert_new_actor_scope(
    live: &mut Live,
    old_calls: &Arc<Mutex<Vec<String>>>,
    new_calls: &Arc<Mutex<Vec<String>>>,
    new_creates: &Arc<Mutex<Vec<(String, String)>>>,
) {
    assert!(live.showing("NewScope511"));
    assert!(!live.showing("OldScope511"));
    let old = old_calls.lock().expect("old list calls").clone();
    assert!(
        !old.is_empty() && old.iter().all(|call| call == "actor-old-511"),
        "{old:?}"
    );
    let new = new_calls.lock().expect("new list calls").clone();
    assert!(
        !new.is_empty() && new.iter().all(|call| call == "actor-new-511"),
        "{new:?}"
    );
    live.fill("rec-requisition-title", "NewScope511 hire");
    live.fill("rec-requisition-openings", "2");
    live.fill("rec-requisition-starts", "2027-05-01");
    live.fill("rec-requisition-description", "New scope description");
    live.click("Draft requisition");
    assert_eq!(
        new_creates.lock().expect("new creates").clone(),
        vec![(
            "actor-new-511".to_owned(),
            "NewScope511 hire".to_owned()
        )]
    );
    assert!(live.showing("Requisition drafted"));
}

#[test]
fn requisition_list_old_actor_inflight_result_never_presented_after_switch() {
    let old_fake = switchable_list_fake(None);
    let old_calls = old_fake.list_calls.clone();
    let old_creates = old_fake.creates.clone();
    let held = old_fake.list_held.clone();
    let wake = old_fake.list_wake.clone();
    let new_fake = new_scope_fake();
    let new_calls = new_fake.list_calls.clone();
    let new_creates = new_fake.creates.clone();
    let mut live = Live::start_with(
        switchable_requisition_list_root,
        switch_props(old_fake, new_fake),
    );
    assert!(!live.showing("OldScope511"));
    assert!(!live.showing("NewScope511"));
    let before = old_calls.lock().expect("old list calls").clone();
    assert!(
        !before.is_empty() && before.iter().all(|call| call == "actor-old-511"),
        "{before:?}"
    );
    switch_actor_and_release(&mut live, &held, &wake, "OldScope511");
    assert_new_actor_scope(&mut live, &old_calls, &new_calls, &new_creates);
    assert!(old_creates.lock().expect("old creates").is_empty());
}

#[test]
fn requisition_list_old_actor_inflight_error_never_presented_after_switch() {
    let old_fake = switchable_list_fake(Some(RecruitError::Unavailable(
        "old-session-failure-511".to_owned(),
    )));
    let old_calls = old_fake.list_calls.clone();
    let old_creates = old_fake.creates.clone();
    let held = old_fake.list_held.clone();
    let wake = old_fake.list_wake.clone();
    let new_fake = new_scope_fake();
    let new_calls = new_fake.list_calls.clone();
    let new_creates = new_fake.creates.clone();
    let mut live = Live::start_with(
        switchable_requisition_list_root,
        switch_props(old_fake, new_fake),
    );
    assert!(!live.showing("old-session-failure-511"));
    assert!(!live.showing("NewScope511"));
    let before = old_calls.lock().expect("old list calls").clone();
    assert!(
        !before.is_empty() && before.iter().all(|call| call == "actor-old-511"),
        "{before:?}"
    );
    switch_actor_and_release(&mut live, &held, &wake, "old-session-failure-511");
    assert_new_actor_scope(&mut live, &old_calls, &new_calls, &new_creates);
    assert!(old_creates.lock().expect("old creates").is_empty());
}

#[test]
fn recruit_home_expired_workspace_blocks_home_but_requisition_failure_shows_retry_section() {
    let blocked = Live::start_with(
        home_root,
        props(Fake::failing(RecruitError::Unauthorized), ""),
    );
    assert!(blocked.showing("Sign-in required"));
    assert!(blocked.showing("session has expired"));
    assert!(!blocked.showing("First page"));
    assert!(!blocked.showing("Jane Doe"));
    assert!(!blocked.showing("Engineer"));
    let mut fake = Fake::sample();
    fake.req_fail = Some(RecruitError::Unavailable(
        "requisitions down".to_owned(),
    ));
    let req_calls = fake.list_calls.clone();
    let mut open = Live::start_with(home_root, props(fake, ""));
    assert!(open.showing("requisitions down"));
    assert!(open.showing("Try again"));
    assert!(open.showing("First page"));
    assert!(open.showing("Jane Doe"));
    assert!(!open.showing("Sign-in required"));
    assert!(!open.showing("Access denied"));
    let before = req_calls.lock().expect("list calls").len();
    open.click("Try again");
    assert!(req_calls.lock().expect("list calls").len() > before);
    assert!(open.showing("requisitions down"));
    assert!(open.showing("Jane Doe"));
}

#[test]
fn requisition_record_stale_detail_shows_loading_and_hides_record() {
    let mut fake = Fake::sample();
    fake.stale_req_detail = true;
    let rendered = render(requisition_record_root, props(fake, "req2"));
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Engineer");
    assert_lacks(&rendered, "Designer");
    assert_lacks(&rendered, "Headcount opened");
    assert_lacks(&rendered, "Approve requisition");
    assert_lacks(&rendered, "Requisition not found");
}

#[test]
fn recruit_home_forbidden_requisitions_shows_access_denied_without_retry() {
    let mut fake = Fake::sample();
    fake.req_fail = Some(RecruitError::Forbidden);
    let rendered = render(home_root, props(fake, ""));
    assert_has(&rendered, "Access denied");
    assert_has(&rendered, "Jane Doe");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Try again");
}

#[test]
fn application_record_document_context_forbidden_hides_panels_without_retry() {
    let mut fake = Fake::sample();
    fake.doc_context_fail = Some(RecruitError::Forbidden);
    let rendered = render(application_record_root, props(fake, "app1"));
    assert_has(&rendered, "Jane Doe");
    assert_has(&rendered, "Change application");
    assert_lacks(&rendered, "Candidate documents");
    assert_lacks(&rendered, "Access denied");
    assert_lacks(&rendered, "Try again");
}

#[test]
fn application_record_document_context_failure_retry_recovers_documents() {
    let mut fake = Fake::sample();
    fake.doc_context_fail_first = true;
    let calls = fake.doc_context_calls.clone();
    let mut live = Live::start_with(application_record_root, props(fake, "app1"));
    assert!(live.showing("Jane Doe"));
    assert!(live.showing("document context down"));
    assert!(live.showing("Try again"));
    assert!(!live.showing("Candidate documents"));
    live.click("Try again");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(!live.showing("document context down"));
    assert!(live.showing("Candidate documents"));
    assert!(live.showing("No documents yet."));
}

#[test]
fn application_record_forbidden_final_dom_hides_record_without_retry() {
    let live = Live::start_with(
        application_record_root,
        props(Fake::failing(RecruitError::Forbidden), "app1"),
    );
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Try again"));
    assert!(!live.showing("Jane Doe"));
    assert!(!live.showing("jane.doe@example.com"));
    assert!(!live.showing("Strong panel evidence"));
    assert!(!live.showing("Interview feedback"));
    assert!(!live.showing("Accept proposal"));
    assert!(!live.showing("Withdraw candidate"));
    assert!(!live.showing("Application not found"));
}

#[test]
fn application_record_section_forbidden_final_dom_hides_record_without_retry() {
    let mut root_props = props(Fake::failing(RecruitError::Forbidden), "app1");
    root_props.section = "overview".to_owned();
    let live = Live::start_with(application_record_section_root, root_props);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Try again"));
    assert!(!live.showing("Jane Doe"));
    assert!(!live.showing("jane.doe@example.com"));
    assert!(!live.showing("Strong panel evidence"));
    assert!(!live.showing("Accept proposal"));
    assert!(!live.showing("Withdraw candidate"));
    assert!(!live.showing("Application not found"));
}

#[test]
fn application_record_pane_section_forbidden_final_dom_hides_record_without_retry() {
    let mut root_props = props(Fake::failing(RecruitError::Forbidden), "app1");
    root_props.section = "overview".to_owned();
    let live = Live::start_with(application_record_pane_section_root, root_props);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Try again"));
    assert!(!live.showing("Jane Doe"));
    assert!(!live.showing("jane.doe@example.com"));
    assert!(!live.showing("Strong panel evidence"));
    assert!(!live.showing("Accept proposal"));
    assert!(!live.showing("Withdraw candidate"));
    assert!(!live.showing("Application not found"));
}

#[test]
fn application_record_pane_section_unauthorized_final_dom_shows_sign_in_recovery() {
    let mut root_props = props(Fake::failing(RecruitError::Unauthorized), "app1");
    root_props.section = "overview".to_owned();
    let live = Live::start_with(application_record_pane_section_root, root_props);
    assert!(live.showing("Sign-in required"));
    assert!(live.showing("session has expired"));
    assert!(live.showing("Try again"));
    assert!(!live.showing("Access denied"));
    assert!(!live.showing("Jane Doe"));
    assert!(!live.showing("jane.doe@example.com"));
    assert!(!live.showing("Strong panel evidence"));
    assert!(!live.showing("Application not found"));
}

#[test]
fn application_record_missing_final_dom_hides_record() {
    let live = Live::start_with(application_record_root, props(Fake::sample(), "gone"));
    assert!(live.showing("Application not found"));
    assert!(!live.showing("Jane Doe"));
    assert!(!live.showing("jane.doe@example.com"));
    assert!(!live.showing("Strong panel evidence"));
    assert!(!live.showing("Access denied"));
    assert!(!live.showing("Sign-in required"));
}

#[test]
fn application_record_unauthorized_retry_recovers_authorized_record() {
    let mut fake = Fake::sample();
    fake.detail_fail_first = true;
    let calls = fake.detail_calls.clone();
    let mut live = Live::start_with(application_record_root, props(fake, "app1"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("Sign-in required"));
    assert!(live.showing("session has expired"));
    assert!(live.showing("Try again"));
    assert!(!live.showing("jane.doe@example.com"));
    assert!(!live.showing("Strong panel evidence"));
    live.click("Try again");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Try again"));
    assert!(live.showing("Jane Doe"));
    assert!(live.showing("jane.doe@example.com"));
    assert!(live.showing("Strong panel evidence"));
    assert!(live.showing("Accept proposal"));
    assert!(live.showing("Withdraw candidate"));
}

#[test]
fn requisition_record_forbidden_final_dom_hides_record_without_retry() {
    let live = Live::start_with(
        requisition_record_root,
        props(Fake::failing(RecruitError::Forbidden), "req2"),
    );
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Try again"));
    assert!(!live.showing("Designer"));
    assert!(!live.showing("Engineer"));
    assert!(!live.showing("Headcount opened"));
    assert!(!live.showing("Approve requisition"));
    assert!(!live.showing("Reject requisition"));
    assert!(!live.showing("Cancel requisition"));
    assert!(!live.showing("Requisition not found"));
}
