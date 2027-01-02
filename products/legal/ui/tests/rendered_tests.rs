use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{
    AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId,
};
use dioxus::prelude::*;
use erpx_client::{Transport, TransportResponse};
use erpx_legal_product_ui::port::{
    CreateReceipt, Fut, HttpLegalPort, KnowledgeResult, LEGAL_RELEASE_CRITERIA,
    LEGAL_RELEASE_SCOPE, LawApplicability, LawCheck, LawCorpus, LawImpact, LawRevision, LawSource,
    LegalCitation, LegalCreate, LegalDetail, LegalError, LegalKnowledgeSource, LegalPort,
    LegalRecord, LegalReports, RecordFacts, RecordPage, ReleaseGate, ReleaseInputs, ReleaseStatus,
    ReleaseSubmission, ReportAccess, ReportCost, ReportInvitation, ReportJob, ReportRegister,
    ReportUpcoming, ReportWorkflow, ReportWorkflowRow, RuntimeHealth, RuntimeTask, TemplateDetail,
    TransitionReceipt,
};
use erpx_legal_product_ui::screens::{
    CitationList, CitationRecord, CitationRecordAt, ComplianceSectionRecord, ContractList, ContractRecord, DeadlineList,
    KindCreate, KindList, KindRecord, KindSectionRecord, KnowledgeList, LawsList, LegalHome, LicenseRecord, MatterList, MatterRecord, MineList,
    ReleasesList, ReportsList, RequestList, RequestRecord, RuleRecord, TemplateSectionRecord,
    ThailandList,
};

#[derive(Clone)]
struct Port(Arc<dyn LegalPort>);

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
    kind: &'static str,
}

fn home_root(props: RootProps) -> Element {
    LegalHome(props.port.0, props.holding_slug)
}

fn deadline_root(props: RootProps) -> Element {
    DeadlineList(props.port.0, props.holding_slug)
}

fn mine_root(props: RootProps) -> Element {
    MineList(props.port.0, props.holding_slug)
}

fn citation_record_root(props: RootProps) -> Element {
    CitationRecord(props.port.0, props.holding_slug, props.id)
}

fn citation_list_root(props: RootProps) -> Element {
    CitationList(props.port.0, props.holding_slug)
}

fn knowledge_list_root(props: RootProps) -> Element {
    KnowledgeList(props.port.0, props.holding_slug)
}

fn laws_list_root(props: RootProps) -> Element {
    LawsList(props.port.0, props.holding_slug)
}

fn reports_list_root(props: RootProps) -> Element {
    ReportsList(props.port.0, props.holding_slug)
}

fn request_list_root(props: RootProps) -> Element {
    RequestList(props.port.0, props.holding_slug)
}

fn matter_list_root(props: RootProps) -> Element {
    MatterList(props.port.0, props.holding_slug)
}

fn contract_list_root(props: RootProps) -> Element {
    ContractList(props.port.0, props.holding_slug)
}

fn request_record_root(props: RootProps) -> Element {
    RequestRecord(props.port.0, props.holding_slug, props.id)
}

fn matter_record_root(props: RootProps) -> Element {
    MatterRecord(props.port.0, props.holding_slug, props.id)
}

fn contract_record_root(props: RootProps) -> Element {
    ContractRecord(props.port.0, props.holding_slug, props.id)
}

fn license_record_root(props: RootProps) -> Element {
    LicenseRecord(props.port.0, props.holding_slug, props.id)
}

fn kind_list_root(props: RootProps) -> Element {
    KindList(props.port.0, props.holding_slug, props.kind)
}

fn kind_record_root(props: RootProps) -> Element {
    KindRecord(props.port.0, props.holding_slug, props.kind, props.id)
}

fn rule_record_root(props: RootProps) -> Element {
    RuleRecord(props.port.0, props.holding_slug, props.id)
}

fn thailand_list_root(props: RootProps) -> Element {
    ThailandList(props.port.0, props.holding_slug)
}

fn releases_list_root(props: RootProps) -> Element {
    ReleasesList(props.port.0, props.holding_slug)
}

fn kind_create_root(props: RootProps) -> Element {
    KindCreate(props.port.0, props.holding_slug, props.kind)
}

#[derive(Clone, PartialEq, Props)]
struct SectionProps {
    port: Port,
    holding_slug: String,
    id: String,
    section: String,
}

fn compliance_section_root(props: SectionProps) -> Element {
    ComplianceSectionRecord(props.port.0, props.holding_slug, props.id, props.section)
}

fn matter_section_root(props: SectionProps) -> Element {
    KindSectionRecord(props.port.0, props.holding_slug, "matter", props.id, props.section)
}

fn request_section_root(props: SectionProps) -> Element {
    KindSectionRecord(props.port.0, props.holding_slug, "request", props.id, props.section)
}

fn contract_section_root(props: SectionProps) -> Element {
    KindSectionRecord(props.port.0, props.holding_slug, "contract", props.id, props.section)
}

fn template_section_root(props: SectionProps) -> Element {
    TemplateSectionRecord(props.port.0, props.holding_slug, props.id, props.section)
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

    fn has_exact(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text == needle)
    }

    fn index(&self, needle: &str) -> usize {
        self.texts
            .iter()
            .position(|text| text.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle:?} in texts {:?}", self.short_texts()))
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

fn assert_has_exact(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has_exact(needle),
        "missing exact {needle:?} in texts {:?} tags {:?}",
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
        kind: "obligation",
    }
}

fn props_kind(fake: Fake, kind: &'static str) -> RootProps {
    RootProps {
        kind,
        ..props(fake, "")
    }
}

fn rule_props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        kind: "rule",
        ..props(fake, id)
    }
}

fn license_props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        kind: "license",
        ..props(fake, id)
    }
}

fn counsel_props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        kind: "counsel",
        ..props(fake, id)
    }
}

fn privacy_props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        kind: "privacy",
        ..props(fake, id)
    }
}

fn section_props(fake: Fake, id: &str, section: &str) -> SectionProps {
    SectionProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    }
}

fn draft_matter() -> Fake {
    let mut fake = Fake::sample();
    for record in &mut fake.records {
        if record.id == "m1" {
            record.state = "draft".to_owned();
        }
    }
    fake
}

fn draft_request() -> Fake {
    let mut fake = Fake::sample();
    for record in &mut fake.records {
        if record.id == "r1" {
            record.state = "draft".to_owned();
        }
    }
    fake
}

fn fake_with_compliance() -> Fake {
    let mut fake = Fake::sample();
    fake.records.push(rec(
        "k1",
        "compliance",
        "Compliance review",
        "active",
        "high",
        "2026-04-01",
    ));
    fake
}

fn fake_with_rule() -> Fake {
    let mut fake = Fake::sample();
    fake.records.push(rec(
        "rule1",
        "rule",
        "Labour protection rule",
        "active",
        "high",
        "2026-04-01",
    ));
    fake
}

fn fake_with_license() -> Fake {
    let mut fake = Fake::sample();
    fake.records.push(rec(
        "lic1",
        "license",
        "Operating license",
        "active",
        "normal",
        "2026-04-01",
    ));
    fake
}

fn fake_with_other_owner() -> Fake {
    let mut fake = Fake::sample();
    let mut other = rec(
        "r9",
        "request",
        "Other owner request",
        "active",
        "high",
        "2026-01-31",
    );
    other.owner_id = "u2".to_owned();
    fake.records.push(other);
    fake
}

fn failing_compliance(error: LegalError) -> Fake {
    let mut fake = fake_with_compliance();
    fake.fail = Some(error);
    fake
}

fn fake_with_template() -> Fake {
    let mut fake = Fake::sample();
    fake.records.push(rec(
        "t1",
        "template",
        "NDA template",
        "approved",
        "normal",
        "2026-04-01",
    ));
    fake
}

fn failing_template(error: LegalError) -> Fake {
    let mut fake = fake_with_template();
    fake.fail = Some(error);
    fake
}

fn fake_with_counsel() -> Fake {
    let mut fake = Fake::sample();
    fake.records.push(rec(
        "co1",
        "counsel",
        "Outside counsel",
        "active",
        "high",
        "2026-04-01",
    ));
    fake
}

fn failing_counsel(error: LegalError) -> Fake {
    let mut fake = fake_with_counsel();
    fake.fail = Some(error);
    fake
}

fn failing_license(error: LegalError) -> Fake {
    let mut fake = fake_with_license();
    fake.fail = Some(error);
    fake
}

fn fake_with_privacy() -> Fake {
    let mut fake = Fake::sample();
    fake.records.push(rec(
        "p1",
        "privacy",
        "Privacy review",
        "active",
        "high",
        "2026-04-01",
    ));
    fake
}

fn failing_privacy(error: LegalError) -> Fake {
    let mut fake = fake_with_privacy();
    fake.fail = Some(error);
    fake
}

fn rec(
    id: &str,
    kind: &str,
    title: &str,
    state: &str,
    priority: &str,
    due_date: &str,
) -> LegalRecord {
    LegalRecord {
        id: id.to_owned(),
        kind: kind.to_owned(),
        title: title.to_owned(),
        description: format!("{title} description"),
        classification: "confidential".to_owned(),
        jurisdiction: "TH".to_owned(),
        priority: priority.to_owned(),
        due_date: due_date.to_owned(),
        owner_id: "u1".to_owned(),
        state: state.to_owned(),
    }
}

fn knowledge_source(
    id: &str,
    source_id: &str,
    kind: &str,
    title: &str,
    name: &str,
    revision_label: &str,
    version: i64,
    page: Option<i64>,
    section: &str,
    effective_from: &str,
) -> LegalKnowledgeSource {
    LegalKnowledgeSource {
        id: id.to_owned(),
        source_id: source_id.to_owned(),
        kind: kind.to_owned(),
        item_id: "r1".to_owned(),
        title: title.to_owned(),
        document_id: "d1".to_owned(),
        name: name.to_owned(),
        revision_label: revision_label.to_owned(),
        version,
        checksum: "abc123".to_owned(),
        excerpt: "Reviewed passage excerpt".to_owned(),
        page,
        section: section.to_owned(),
        effective_from: effective_from.to_owned(),
    }
}

fn sample_laws() -> LawCorpus {
    LawCorpus {
        notice: "Official-source changes and extracted text remain pending until independently reviewed.".to_owned(),
        sources: vec![LawSource {
            id: "src1".to_owned(),
            rule_id: "rule1".to_owned(),
            title: "Labour Act official text".to_owned(),
            source_url: "https://example.test/labour-act.pdf".to_owned(),
            state: "active".to_owned(),
            version: 2,
            record_title: "Labour protection rule".to_owned(),
        }],
        revisions: vec![LawRevision {
            id: "rev1".to_owned(),
            rule_id: "rule1".to_owned(),
            source_id: "src1".to_owned(),
            document_id: "d9".to_owned(),
            revision_label: "2024 revision".to_owned(),
            published_on: "2024-01-01".to_owned(),
            effective_from: "2024-02-01".to_owned(),
            effective_until: None,
            state: "pending".to_owned(),
            version: 3,
            record_title: "Labour protection rule".to_owned(),
        }],
        applicability: vec![LawApplicability {
            id: "app1".to_owned(),
            rule_id: "rule1".to_owned(),
            revision_id: "rev1".to_owned(),
            applies: true,
            basis: "All branches in Thailand".to_owned(),
            state: "pending".to_owned(),
            version: 1,
        }],
        checks: vec![LawCheck {
            id: "chk1".to_owned(),
            source_id: "src1".to_owned(),
            rule_id: "rule1".to_owned(),
            check_date: "2024-03-01".to_owned(),
            state: "pending_review".to_owned(),
            attempts: 2,
            error: None,
            record_title: "Labour protection rule".to_owned(),
        }],
        impacts: vec![LawImpact {
            check_id: "chk1".to_owned(),
            item_id: "r9".to_owned(),
            title: "Review Labour Act impact".to_owned(),
            state: "active".to_owned(),
            due_date: "2026-04-01".to_owned(),
            version: 5,
        }],
        text_review_count: 1,
        chunk_count: 1,
    }
}

fn empty_laws() -> LawCorpus {
    LawCorpus {
        notice: "Official-source changes and extracted text remain pending until independently reviewed.".to_owned(),
        sources: Vec::new(),
        revisions: Vec::new(),
        applicability: Vec::new(),
        checks: Vec::new(),
        impacts: Vec::new(),
        text_review_count: 0,
        chunk_count: 0,
    }
}

fn sample_reports() -> LegalReports {
    LegalReports {
        as_of: 1_770_000_000_000,
        registers: vec![ReportRegister {
            kind: "contract".to_owned(),
            state: "active".to_owned(),
            count: 31,
            overdue: 2,
            sla_breached: 1,
        }],
        upcoming: vec![ReportUpcoming {
            id: "c1".to_owned(),
            title: "MSA Acme renewal".to_owned(),
            kind: "contract".to_owned(),
            due_date: "2026-03-31".to_owned(),
            owner_id: "u1".to_owned(),
            state: "active".to_owned(),
        }],
        workflows: vec![
            ReportWorkflow {
                category: "case_event".to_owned(),
                rows: vec![ReportWorkflowRow {
                    state: "open".to_owned(),
                    count: 4,
                    overdue: 1,
                }],
            },
            ReportWorkflow {
                category: "intake".to_owned(),
                rows: Vec::new(),
            },
        ],
        costs: vec![ReportCost {
            currency: "THB".to_owned(),
            budget_minor: 150_000,
            fees_minor: 42_000,
        }],
        access: vec![ReportAccess {
            id: "c1".to_owned(),
            title: "MSA Acme renewal".to_owned(),
            classification: "confidential".to_owned(),
            members: 3,
            external_shares: 1,
        }],
        jobs: vec![ReportJob {
            id: "job1".to_owned(),
            item_id: "c1".to_owned(),
            kind: "extract".to_owned(),
            state: "failed".to_owned(),
            error: Some("Scanner unavailable".to_owned()),
            attempts: 2,
            created_at: "1770000000000".to_owned(),
        }],
        invitations: vec![ReportInvitation {
            id: "inv1".to_owned(),
            item_id: "c1".to_owned(),
            state: "queued".to_owned(),
            error: None,
            attempts: 0,
            created_at: "2026-02-01T00:00:00Z".to_owned(),
        }],
    }
}

fn empty_reports() -> LegalReports {
    LegalReports {
        as_of: 1_770_000_000_000,
        registers: Vec::new(),
        upcoming: Vec::new(),
        workflows: Vec::new(),
        costs: Vec::new(),
        access: Vec::new(),
        jobs: Vec::new(),
        invitations: Vec::new(),
    }
}

fn sample_release() -> ReleaseStatus {
    ReleaseStatus {
        state: "pending".to_owned(),
        inputs: ReleaseInputs {
            scope_version: "scope-2026-01".to_owned(),
            software_version: "1.2.3".to_owned(),
            configuration_revision: 7,
            setup_version: 3,
            setup_accepted: true,
            establishment_count: 2,
            currency_compatible: true,
        },
        release: Some(ReleaseSubmission {
            id: "rel1".to_owned(),
            version: 1,
            requested_by: "u-admin".to_owned(),
            reason: "Initial Company acceptance".to_owned(),
            scope_version: "scope-2026-01".to_owned(),
            software_version: "1.2.3".to_owned(),
            configuration_revision: 7,
            setup_version: 3,
            evidence_sha256: "abc123".to_owned(),
            evidence: Default::default(),
            revoked_at: None,
            created_at: 1_770_000_000_000,
        }),
        gates: vec![ReleaseGate {
            id: "legal-review".to_owned(),
            label: "Legal review".to_owned(),
            owner: "Legal lead".to_owned(),
            permission: "legal.release.review".to_owned(),
            state: "pending".to_owned(),
            reviewer_id: None,
            reason: None,
            reviewed_at: None,
        }],
        blockers: vec!["Legal evidence review is pending.".to_owned()],
    }
}

fn empty_release() -> ReleaseStatus {
    ReleaseStatus {
        state: "pending".to_owned(),
        inputs: ReleaseInputs {
            scope_version: "scope-none".to_owned(),
            software_version: "unbuilt".to_owned(),
            configuration_revision: 0,
            setup_version: 0,
            setup_accepted: false,
            establishment_count: 0,
            currency_compatible: false,
        },
        release: None,
        gates: Vec::new(),
        blockers: Vec::new(),
    }
}

fn sample_health() -> RuntimeHealth {
    RuntimeHealth {
        company_ready: true,
        notice: "Attributed workers reporting.".to_owned(),
        tasks: vec![RuntimeTask {
            task: "evidence_extract".to_owned(),
            stale: false,
            failure_count: 0,
            last_error: None,
        }],
    }
}

fn empty_health() -> RuntimeHealth {
    RuntimeHealth {
        company_ready: false,
        notice: "No worker heartbeat recorded.".to_owned(),
        tasks: Vec::new(),
    }
}

struct CreateGate {
    open: Mutex<bool>,
    waker: Mutex<Option<std::task::Waker>>,
}

impl CreateGate {
    fn new() -> Self {
        Self {
            open: Mutex::new(false),
            waker: Mutex::new(None),
        }
    }

    fn release(&self) {
        *self.open.lock().expect("create gate") = true;
        if let Some(waker) = self.waker.lock().expect("create gate").take() {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let open = self.open.lock().expect("create gate");
            if *open {
                std::task::Poll::Ready(())
            } else {
                *self.waker.lock().expect("create gate") = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        })
        .await;
    }
}

#[derive(Clone)]
struct Fake {
    records: Vec<LegalRecord>,
    sources: Vec<LegalKnowledgeSource>,
    laws: LawCorpus,
    reports: LegalReports,
    release: ReleaseStatus,
    health: RuntimeHealth,
    fail: Option<LegalError>,
    pend: bool,
    create_keys: Arc<Mutex<Vec<String>>>,
    create_gate: Arc<CreateGate>,
    create_unknown: Arc<AtomicBool>,
    trans_keys: Arc<Mutex<Vec<String>>>,
    trans_gate: Arc<CreateGate>,
    trans_error: Option<LegalError>,
    cite_gate: Arc<CreateGate>,
    cite_hold: Arc<AtomicBool>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            records: vec![
                rec(
                    "r1",
                    "request",
                    "Review NDA",
                    "active",
                    "high",
                    "2026-01-31",
                ),
                rec("r2", "request", "Undated request", "draft", "low", ""),
                rec(
                    "m1",
                    "matter",
                    "Matter Alpha",
                    "active",
                    "high",
                    "2026-02-15",
                ),
                rec("c1", "contract", "MSA Acme", "active", "high", "2026-01-15"),
                rec(
                    "o1",
                    "obligation",
                    "Regulatory filing",
                    "active",
                    "normal",
                    "2026-03-01",
                ),
            ],
            sources: vec![
                knowledge_source(
                    "chunk1",
                    "document:chunk1",
                    "document",
                    "Review NDA",
                    "nda.txt",
                    "",
                    3,
                    None,
                    "",
                    "",
                ),
                knowledge_source(
                    "chunk9",
                    "law:chunk9",
                    "law",
                    "Labour Act",
                    "",
                    "2024 revision",
                    2,
                    Some(4),
                    "Section 4",
                    "2024-02-01",
                ),
            ],
            laws: sample_laws(),
            reports: sample_reports(),
            release: sample_release(),
            health: sample_health(),
            fail: None,
            pend: false,
            create_keys: Arc::new(Mutex::new(Vec::new())),
            create_gate: Arc::new(CreateGate::new()),
            create_unknown: Arc::new(AtomicBool::new(false)),
            trans_keys: Arc::new(Mutex::new(Vec::new())),
            trans_gate: Arc::new(CreateGate::new()),
            trans_error: None,
            cite_gate: Arc::new(CreateGate::new()),
            cite_hold: Arc::new(AtomicBool::new(false)),
        }
    }

    fn empty() -> Self {
        Self {
            records: Vec::new(),
            sources: Vec::new(),
            laws: empty_laws(),
            reports: empty_reports(),
            release: empty_release(),
            health: empty_health(),
            fail: None,
            pend: false,
            create_keys: Arc::new(Mutex::new(Vec::new())),
            create_gate: Arc::new(CreateGate::new()),
            create_unknown: Arc::new(AtomicBool::new(false)),
            trans_keys: Arc::new(Mutex::new(Vec::new())),
            trans_gate: Arc::new(CreateGate::new()),
            trans_error: None,
            cite_gate: Arc::new(CreateGate::new()),
            cite_hold: Arc::new(AtomicBool::new(false)),
        }
    }

    fn failing(error: LegalError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn pending() -> Self {
        let mut fake = Self::sample();
        fake.pend = true;
        fake
    }
}

impl LegalPort for Fake {
    fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        let items: Vec<LegalRecord> = self
            .records
            .iter()
            .filter(|record| record.kind == kind)
            .cloned()
            .collect();
        let total = items.len() as i64;
        let fail = self.fail.clone();
        let pend = self.pend;
        Box::pin(async move {
            if pend {
                std::future::pending::<Result<RecordPage, LegalError>>().await
            } else {
                match fail {
                    Some(error) => Err(error),
                    None => Ok(RecordPage {
                        items,
                        total,
                        page,
                        has_more: false,
                    }),
                }
            }
        })
    }

    fn list_mine<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        let items: Vec<LegalRecord> = self
            .records
            .iter()
            .filter(|record| record.kind == kind && record.owner_id == "u1")
            .cloned()
            .collect();
        let total = items.len() as i64;
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(RecordPage {
                    items,
                    total,
                    page,
                    has_more: false,
                }),
            }
        })
    }

    fn get_citation<'a>(
        &'a self,
        source_id: &'a str,
        as_of: &'a str,
    ) -> Fut<'a, Option<LegalCitation>> {
        let base = LegalCitation {
            kind: "document".to_owned(),
            title: "Review NDA".to_owned(),
            name: "nda.txt".to_owned(),
            item_id: "r1".to_owned(),
            document_id: "d1".to_owned(),
            version: 3,
            checksum: "abc123".to_owned(),
            page: None,
            page_mapping: false,
            section: String::new(),
            text: "Reviewed passage text".to_owned(),
            notice: "Verify the passage.".to_owned(),
            revision_label: String::new(),
            published_on: String::new(),
            effective_from: String::new(),
            effective_until: None,
            source_url: String::new(),
            original_url: String::new(),
            as_of: String::new(),
        };
        let found = match source_id {
            "document:chunk1" => Some(base),
            "law:chunk9" => Some(LegalCitation {
                kind: "law".to_owned(),
                title: "Labour Act".to_owned(),
                name: String::new(),
                item_id: "rule1".to_owned(),
                document_id: "d9".to_owned(),
                version: 2,
                checksum: "def456".to_owned(),
                page: Some(4),
                page_mapping: true,
                section: "Section 4".to_owned(),
                text: "Statutory quotation".to_owned(),
                notice: "Independent review required.".to_owned(),
                revision_label: "2024 revision".to_owned(),
                published_on: "2024-01-01".to_owned(),
                effective_from: "2024-02-01".to_owned(),
                effective_until: None,
                source_url: "https://example.test/law.pdf".to_owned(),
                original_url: "https://example.test/law.pdf#page=4".to_owned(),
                as_of: if as_of.is_empty() {
                    "2024-02-29".to_owned()
                } else {
                    as_of.to_owned()
                },
            }),
            _ => None,
        };
        let mismatched = matches!(source_id, "law:chunk1" | "document:chunk9");
        let fail = self.fail.clone();
        let cite_gate = self.cite_gate.clone();
        let cite_hold = self.cite_hold.clone();
        Box::pin(async move {
            if cite_hold.load(Ordering::Relaxed) {
                cite_gate.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None if mismatched => Err(LegalError::Unavailable(
                    "malformed citation in Legal response".to_owned(),
                )),
                None => Ok(found),
            }
        })
    }

    fn search_knowledge<'a>(
        &'a self,
        query: &'a str,
        as_of: &'a str,
    ) -> Fut<'a, KnowledgeResult> {
        let result = KnowledgeResult {
            query: query.to_owned(),
            as_of: if as_of.is_empty() {
                "2024-02-29".to_owned()
            } else {
                as_of.to_owned()
            },
            notice: "Review each cited immutable version.".to_owned(),
            conflicts: 0,
            sources: self.sources.clone(),
            authored_items: Vec::new(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(result),
            }
        })
    }

    fn list_reports<'a>(&'a self) -> Fut<'a, LegalReports> {
        let reports = self.reports.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(reports),
            }
        })
    }

    fn list_laws<'a>(&'a self, rule_id: &'a str) -> Fut<'a, LawCorpus> {
        let mut corpus = self.laws.clone();
        if !rule_id.is_empty() {
            corpus.sources.retain(|source| source.rule_id == rule_id);
            corpus.revisions.retain(|revision| revision.rule_id == rule_id);
            corpus
                .applicability
                .retain(|entry| entry.rule_id == rule_id);
            corpus.checks.retain(|check| check.rule_id == rule_id);
        }
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(corpus),
            }
        })
    }

    fn release_status<'a>(&'a self) -> Fut<'a, ReleaseStatus> {
        let release = self.release.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(release),
            }
        })
    }

    fn runtime_health<'a>(&'a self) -> Fut<'a, RuntimeHealth> {
        let health = self.health.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(health),
            }
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = self
            .records
            .iter()
            .find(|record| record.kind == kind && record.id == id)
            .map(|record| {
                let (doc_count, event_count, comment_count) = match record.kind.as_str() {
                    "contract" => (0, 1, 3),
                    "matter" => (2, 4, 1),
                    "obligation" => (1, 1, 1),
                    _ => (1, 2, 0),
                };
                LegalDetail {
                    record: record.clone(),
                    doc_count,
                    event_count,
                    comment_count,
                }
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn template_detail<'a>(
        &'a self,
        template_id: &'a str,
    ) -> Fut<'a, Option<TemplateDetail>> {
        let found = self
            .records
            .iter()
            .find(|record| record.kind == "template" && record.id == template_id)
            .map(|record| TemplateDetail {
                record: record.clone(),
                version: 2,
                body: "For {{company}} at {{city}}".to_owned(),
                variables: vec!["company".to_owned(), "city".to_owned()],
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn facts_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<RecordFacts>> {
        let found = self
            .records
            .iter()
            .find(|record| record.kind == kind && record.id == id)
            .map(|record| RecordFacts {
                id: record.id.clone(),
                version: 4,
                state: record.state.clone(),
                can_edit: true,
                can_hold: true,
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn transition_exact<'a>(
        &'a self,
        _kind: &'a str,
        id: &'a str,
        state: &'a str,
        _reason: &'a str,
        expected_version: i64,
        _expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        self.trans_keys
            .lock()
            .expect("transition keys")
            .push(key.to_owned());
        let gate = self.trans_gate.clone();
        let error = self.trans_error.clone();
        let id = id.to_owned();
        let state = state.to_owned();
        Box::pin(async move {
            gate.wait().await;
            match error {
                Some(error) => Err(error),
                None => Ok(TransitionReceipt {
                    id,
                    version: expected_version + 1,
                    state,
                }),
            }
        })
    }

    fn create_exact<'a>(
        &'a self,
        _create: &'a LegalCreate,
        key: &'a str,
    ) -> Fut<'a, CreateReceipt> {
        self.create_keys
            .lock()
            .expect("create keys")
            .push(key.to_owned());
        let gate = self.create_gate.clone();
        let unknown = self.create_unknown.clone();
        let key = key.to_owned();
        Box::pin(async move {
            gate.wait().await;
            if unknown.load(Ordering::Relaxed) {
                Err(LegalError::Unavailable(
                    "Connection broke before an answer arrived.".to_owned(),
                ))
            } else {
                Ok(CreateReceipt {
                    id: key,
                    version: 1,
                })
            }
        })
    }
}

#[test]
fn legal_home_renders_tiles_deadlines_and_matters() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Legal home");
    assert_has(&rendered, "Legal · acme");
    assert_has(&rendered, "Requests");
    assert_has(&rendered, "Contracts");
    assert_has(&rendered, "Matters");
    assert_has_exact(&rendered, "2");
    assert_has(&rendered, "First page");
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Undated request");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn deadline_list_renders_soonest_first_and_skips_undated() {
    let rendered = render(deadline_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Deadlines");
    assert_has(
        &rendered,
        "Soonest due dates across matters, contracts and requests.",
    );
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "Contract · active · high");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Request · active · high");
    assert_has(&rendered, "Matter Alpha");
    assert_has(&rendered, "Matter · active · high");
    assert!(
        rendered.index("MSA Acme") < rendered.index("Review NDA"),
        "contract deadline must precede request deadline in {:?}",
        rendered.short_texts()
    );
    assert!(
        rendered.index("Review NDA") < rendered.index("Matter Alpha"),
        "request deadline must precede matter deadline in {:?}",
        rendered.short_texts()
    );
    assert_has_exact(&rendered, "2026-01-15");
    assert_lacks(&rendered, "Undated request");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn request_list_renders_rows() {
    let rendered = render(request_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Requests");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Undated request");
    assert_has(&rendered, "active · high");
    assert_has(&rendered, "draft · low");
    assert_has_exact(&rendered, "2026-01-31");
    assert_has(&rendered, "With deadline only");
    assert_has(&rendered, "Due soonest first");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn matter_list_renders_rows() {
    let rendered = render(matter_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Matters");
    assert_has(&rendered, "Matter Alpha");
    assert_has(&rendered, "active · high");
    assert_has_exact(&rendered, "2026-02-15");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn contract_list_renders_rows_and_filters() {
    let rendered = render(contract_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Contracts");
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "active · high");
    assert_has_exact(&rendered, "2026-01-15");
    assert_has(&rendered, "All contracts");
    assert_has(&rendered, "Active — renewal watch");
    assert_has(&rendered, "Expired");
    assert_has(&rendered, "Terminated");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn kind_list_renders_obligations() {
    let rendered = render(kind_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Obligations");
    assert_has(&rendered, "Regulatory filing");
    assert_has(&rendered, "active · normal");
    assert_has_exact(&rendered, "2026-03-01");
    assert_has(&rendered, "/holdings/acme/services/legal/obligation/o1");
    assert_has(&rendered, "New Obligation");
    assert_has(&rendered, "Saved views");
    assert_has(&rendered, "Import records");
    assert_lacks(&rendered, "MSA Acme");
    let forbidden = render(
        kind_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_has(&forbidden, "Try again");
    assert_lacks(&forbidden, "Regulatory filing");
    assert_lacks(&forbidden, "No obligations yet");
    assert_lacks(&forbidden, "New Obligation");
    assert_lacks(&forbidden, "Saved views");
    assert_lacks(&forbidden, "Import records");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "MSA Acme");
    let unauthorized = render(
        kind_list_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_has(&unauthorized, "Try again");
    assert_lacks(&unauthorized, "Regulatory filing");
    assert_lacks(&unauthorized, "No obligations yet");
    assert_lacks(&unauthorized, "New Obligation");
    assert_lacks(&unauthorized, "Saved views");
    assert_lacks(&unauthorized, "Import records");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "MSA Acme");
}

#[test]
fn kind_list_obligation_failure_and_empty_show_error_or_empty_state() {
    let failed = render(
        kind_list_root,
        props(
            Fake::failing(LegalError::Unavailable(
                "Legal obligations unavailable".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&failed, "Legal obligations unavailable");
    assert_has(&failed, "Try again");
    assert_lacks(&failed, "Regulatory filing");
    assert_lacks(&failed, "No obligations yet");
    assert_lacks(&failed, "Review NDA");
    assert_lacks(&failed, "MSA Acme");
    let empty = render(kind_list_root, props(Fake::empty(), ""));
    assert_has(&empty, "Obligations");
    assert_has(&empty, "No obligations yet");
    assert_lacks(&empty, "Regulatory filing");
    assert_lacks(&empty, "Legal obligations unavailable");
}

#[test]
fn request_record_renders_detail_and_forms() {
    let rendered = render(request_record_root, props(Fake::sample(), "r1"));
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Review NDA description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "TH");
    assert_has_exact(&rendered, "2026-01-31");
    assert_has_exact(&rendered, "u1");
    assert_has(&rendered, "Title");
    assert_has(&rendered, "Classification");
    assert_has(&rendered, "Jurisdiction");
    assert_has(&rendered, "Change state");
    assert_has(&rendered, "Owner");
    assert_has(&rendered, "Comments");
    assert_has(&rendered, "Links");
    assert_has(&rendered, "Documents");
    assert_has(&rendered, "Preservation hold");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn matter_record_renders_detail() {
    let rendered = render(matter_record_root, props(Fake::sample(), "m1"));
    assert_has(&rendered, "Matter Alpha");
    assert_has(&rendered, "Matter Alpha description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "2026-02-15");
    assert_has(&rendered, "Change state");
    assert_has(&rendered, "Preservation hold");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn matter_record_rejects_wrong_id_wrong_kind_and_denied_without_record_details() {
    let wrong_id = render(matter_record_root, props(Fake::sample(), "gone"));
    assert_has(&wrong_id, "Matter not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Matter Alpha");
    assert_lacks(&wrong_id, "Matter Alpha description");
    assert_lacks(&wrong_id, "confidential");
    assert_lacks(&wrong_id, "Change state");
    assert_lacks(&wrong_id, "Preservation hold");
    assert_lacks(&wrong_id, "Review NDA");
    assert_lacks(&wrong_id, "MSA Acme");
    let wrong_kind = render(matter_record_root, props(Fake::sample(), "r1"));
    assert_has(&wrong_kind, "Matter not found");
    assert_has(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Review NDA description");
    assert_lacks(&wrong_kind, "Matter Alpha");
    assert_lacks(&wrong_kind, "Change state");
    let forbidden = render(
        matter_record_root,
        props(Fake::failing(LegalError::Forbidden), "m1"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Matter Alpha");
    assert_lacks(&forbidden, "Matter Alpha description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Preservation hold");
    assert_lacks(&forbidden, "Review NDA");
}

#[test]
fn matter_detail_overview_versus_explicit_supplement_sections() {
    let overview = render(matter_record_root, props(draft_matter(), "m1"));
    assert_has(&overview, "Matter Alpha");
    assert_has(&overview, "Edit record");
    assert_has(&overview, "Add a document…");
    assert_has(
        &overview,
        "Add a new document version to this draft. Your permission is checked again when it is saved.",
    );
    let explicit_overview = render(
        matter_section_root,
        section_props(draft_matter(), "m1", "overview"),
    );
    assert_has(&explicit_overview, "Matter Alpha");
    assert_has(&explicit_overview, "Edit record");
    assert_lacks(&explicit_overview, "Add a document…");
    assert_lacks(
        &explicit_overview,
        "Add a new document version to this draft. Your permission is checked again when it is saved.",
    );
    assert_lacks(&explicit_overview, "Record section not found");
    let documents = render(
        matter_section_root,
        section_props(draft_matter(), "m1", "documents"),
    );
    assert_has(&documents, "Matter Alpha");
    assert_has(&documents, "Add a document…");
    assert_has(
        &documents,
        "Add a new document version to this draft. Your permission is checked again when it is saved.",
    );
    assert_lacks(&documents, "Edit record");
    assert_lacks(&documents, "Change state");
    assert_lacks(&documents, "Preservation hold");
    assert_lacks(&documents, "Record section not found");
}

#[test]
fn contract_record_renders_detail() {
    let rendered = render(contract_record_root, props(Fake::sample(), "c1"));
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "MSA Acme description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "2026-01-15");
    assert_has(&rendered, "Change state");
    assert_has(&rendered, "Preservation hold");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn kind_record_renders_obligation_detail() {
    let rendered = render(kind_record_root, props(Fake::sample(), "o1"));
    assert_has(&rendered, "Regulatory filing");
    assert_has(&rendered, "Regulatory filing description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "2026-03-01");
    assert_has(&rendered, "Change state");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn kind_record_obligation_rejects_wrong_id_wrong_kind_and_denied_without_record_details() {
    let allowed = render(kind_record_root, props(Fake::sample(), "o1"));
    assert_has(&allowed, "Regulatory filing");
    assert_has(&allowed, "Change state");
    let wrong_id = render(kind_record_root, props(Fake::sample(), "gone"));
    assert_has(&wrong_id, "Obligation not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Regulatory filing");
    assert_lacks(&wrong_id, "Regulatory filing description");
    assert_lacks(&wrong_id, "confidential");
    assert_lacks(&wrong_id, "Change state");
    assert_lacks(&wrong_id, "Review NDA");
    assert_lacks(&wrong_id, "MSA Acme");
    let wrong_kind = render(kind_record_root, props(Fake::sample(), "r1"));
    assert_has(&wrong_kind, "Obligation not found");
    assert_has(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Review NDA description");
    assert_lacks(&wrong_kind, "Regulatory filing");
    assert_lacks(&wrong_kind, "Change state");
    let forbidden = render(
        kind_record_root,
        props(Fake::failing(LegalError::Forbidden), "o1"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Regulatory filing");
    assert_lacks(&forbidden, "Regulatory filing description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Review NDA");
    let unauthorized = render(
        kind_record_root,
        props(Fake::failing(LegalError::Unauthorized), "o1"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Regulatory filing");
    assert_lacks(&unauthorized, "Regulatory filing description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Change state");
    assert_lacks(&unauthorized, "Review NDA");
}

#[test]
fn license_record_allowed_rejects_wrong_id_wrong_kind_and_denied() {
    let allowed = render(license_record_root, license_props(fake_with_license(), "lic1"));
    assert_has(&allowed, "Operating license");
    assert_has(&allowed, "Operating license description");
    assert_has(&allowed, "confidential");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "Back to Licenses");
    assert_lacks(&allowed, "License not found");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    let wrong_id = render(license_record_root, license_props(fake_with_license(), "gone"));
    assert_has(&wrong_id, "License not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Operating license");
    assert_lacks(&wrong_id, "Operating license description");
    assert_lacks(&wrong_id, "confidential");
    assert_lacks(&wrong_id, "Change state");
    assert_lacks(&wrong_id, "Review NDA");
    assert_lacks(&wrong_id, "MSA Acme");
    let wrong_kind = render(license_record_root, license_props(fake_with_license(), "r1"));
    assert_has(&wrong_kind, "License not found");
    assert_has(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Review NDA description");
    assert_lacks(&wrong_kind, "Operating license");
    assert_lacks(&wrong_kind, "Change state");
    let mut denied_fake = fake_with_license();
    denied_fake.fail = Some(LegalError::Forbidden);
    let forbidden = render(license_record_root, license_props(denied_fake, "lic1"));
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Operating license");
    assert_lacks(&forbidden, "Operating license description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Review NDA");
    let mut expired_fake = fake_with_license();
    expired_fake.fail = Some(LegalError::Unauthorized);
    let unauthorized = render(license_record_root, license_props(expired_fake, "lic1"));
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Operating license");
    assert_lacks(&unauthorized, "Operating license description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Change state");
    assert_lacks(&unauthorized, "Review NDA");
}

#[test]
fn rule_record_allowed_rejects_wrong_id_wrong_kind_and_denied() {
    let allowed = render(rule_record_root, rule_props(fake_with_rule(), "rule1"));
    assert_has(&allowed, "Labour protection rule");
    assert_has(&allowed, "Labour protection rule description");
    assert_has(&allowed, "confidential");
    assert_has_exact(&allowed, "TH");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "Change state");
    assert_has(&allowed, "Rule impact");
    assert_has(&allowed, "Preview affected records");
    assert_lacks(&allowed, "Rule not found");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    assert_lacks(&allowed, "Matter Alpha");
    assert_lacks(&allowed, "Regulatory filing");
    let wrong_id = render(rule_record_root, rule_props(fake_with_rule(), "gone"));
    assert_has(&wrong_id, "Rule not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Labour protection rule");
    assert_lacks(&wrong_id, "Labour protection rule description");
    assert_lacks(&wrong_id, "confidential");
    assert_lacks(&wrong_id, "Change state");
    assert_lacks(&wrong_id, "Rule impact");
    assert_lacks(&wrong_id, "Preview affected records");
    assert_lacks(&wrong_id, "Review NDA");
    assert_lacks(&wrong_id, "MSA Acme");
    let wrong_kind = render(rule_record_root, rule_props(fake_with_rule(), "r1"));
    assert_has(&wrong_kind, "Rule not found");
    assert_has(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Review NDA description");
    assert_lacks(&wrong_kind, "Labour protection rule");
    assert_lacks(&wrong_kind, "Change state");
    assert_lacks(&wrong_kind, "Rule impact");
    let mut denied_fake = fake_with_rule();
    denied_fake.fail = Some(LegalError::Forbidden);
    let forbidden = render(rule_record_root, rule_props(denied_fake, "rule1"));
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Labour protection rule");
    assert_lacks(&forbidden, "Labour protection rule description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Rule impact");
    assert_lacks(&forbidden, "Review NDA");
    let mut expired_fake = fake_with_rule();
    expired_fake.fail = Some(LegalError::Unauthorized);
    let unauthorized = render(rule_record_root, rule_props(expired_fake, "rule1"));
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Labour protection rule");
    assert_lacks(&unauthorized, "Labour protection rule description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Change state");
    assert_lacks(&unauthorized, "Rule impact");
    assert_lacks(&unauthorized, "Review NDA");
}

#[test]
fn privacy_record_allowed_rejects_wrong_id_wrong_kind_and_denied() {
    let allowed = render(kind_record_root, privacy_props(fake_with_privacy(), "p1"));
    assert_has(&allowed, "Privacy review");
    assert_has(&allowed, "Privacy review description");
    assert_has(&allowed, "confidential");
    assert_has_exact(&allowed, "TH");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "Back to Privacy");
    assert_has(&allowed, "/holdings/acme/services/legal/privacy");
    assert_lacks(&allowed, "Privacy not found");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    let wrong_id = render(kind_record_root, privacy_props(fake_with_privacy(), "gone"));
    assert_has(&wrong_id, "Privacy not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Privacy review");
    assert_lacks(&wrong_id, "Privacy review description");
    assert_lacks(&wrong_id, "confidential");
    assert_lacks(&wrong_id, "Change state");
    assert_lacks(&wrong_id, "Review NDA");
    assert_lacks(&wrong_id, "MSA Acme");
    let wrong_kind = render(kind_record_root, privacy_props(fake_with_privacy(), "r1"));
    assert_has(&wrong_kind, "Privacy not found");
    assert_has(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Review NDA description");
    assert_lacks(&wrong_kind, "Privacy review");
    assert_lacks(&wrong_kind, "Change state");
    let forbidden = render(
        kind_record_root,
        privacy_props(failing_privacy(LegalError::Forbidden), "p1"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Privacy review");
    assert_lacks(&forbidden, "Privacy review description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Review NDA");
    let unauthorized = render(
        kind_record_root,
        privacy_props(failing_privacy(LegalError::Unauthorized), "p1"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Privacy review");
    assert_lacks(&unauthorized, "Privacy review description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Change state");
    assert_lacks(&unauthorized, "Review NDA");
}

#[test]
fn compliance_section_valid_holds_renders_only_holds_group() {
    let rendered = render(
        compliance_section_root,
        section_props(fake_with_compliance(), "k1", "holds"),
    );
    assert_has(&rendered, "Compliance review");
    assert_has(&rendered, "Compliance review description");
    assert_has(&rendered, "Preservation hold");
    assert_has(&rendered, "Hold release");
    assert_lacks(&rendered, "Edit record");
    assert_lacks(&rendered, "Change state");
    assert_lacks(&rendered, "AI proposals");
    assert_lacks(&rendered, "Record section not found");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn compliance_section_invalid_renders_not_found_without_record_details() {
    let rendered = render(
        compliance_section_root,
        section_props(fake_with_compliance(), "k1", "bogus"),
    );
    assert_has(&rendered, "Record section not found");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/compliance");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/compliance/k1");
    assert_lacks(&rendered, "Compliance review");
    assert_lacks(&rendered, "Compliance review description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Preservation hold");
    assert_lacks(&rendered, "Hold release");
    assert_lacks(&rendered, "Edit record");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn compliance_section_denied_renders_denied_message_without_record_details() {
    let forbidden = render(
        compliance_section_root,
        section_props(failing_compliance(LegalError::Forbidden), "k1", "overview"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Compliance review");
    assert_lacks(&forbidden, "Compliance review description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Preservation hold");
    assert_lacks(&forbidden, "Edit record");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "MSA Acme");
    assert_lacks(&forbidden, "Matter Alpha");
    assert_lacks(&forbidden, "Regulatory filing");
    let unauthorized = render(
        compliance_section_root,
        section_props(
            failing_compliance(LegalError::Unauthorized),
            "k1",
            "overview",
        ),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Compliance review");
    assert_lacks(&unauthorized, "Compliance review description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Preservation hold");
    assert_lacks(&unauthorized, "Edit record");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "MSA Acme");
    assert_lacks(&unauthorized, "Matter Alpha");
    assert_lacks(&unauthorized, "Regulatory filing");
}

#[test]
fn compliance_section_wrong_id_renders_not_found_without_record_details() {
    let rendered = render(
        compliance_section_root,
        section_props(fake_with_compliance(), "k_missing", "overview"),
    );
    assert_has(&rendered, "Compliance not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/compliance");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/compliance/k_missing");
    assert_lacks(&rendered, "Compliance review");
    assert_lacks(&rendered, "Compliance review description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Preservation hold");
    assert_lacks(&rendered, "Hold release");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn contract_section_valid_overview_renders_record_and_links() {
    let rendered = render(
        contract_section_root,
        section_props(Fake::sample(), "c1", "overview"),
    );
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "MSA Acme description");
    assert_has(&rendered, "confidential");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/contract");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/contract/c1");
    assert_lacks(&rendered, "Record section not found");
    assert_lacks(&rendered, "Contract not found");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
    assert_lacks(&rendered, "Compliance review");
}

#[test]
fn contract_section_invalid_renders_not_found_without_record_details() {
    let rendered = render(
        contract_section_root,
        section_props(Fake::sample(), "c1", "bogus"),
    );
    assert_has(&rendered, "Record section not found");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/contract");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/contract/c1");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "MSA Acme description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Change state");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
    assert_lacks(&rendered, "Compliance review");
}

#[test]
fn contract_section_wrong_id_renders_not_found_without_record_details() {
    let rendered = render(
        contract_section_root,
        section_props(Fake::sample(), "c_missing", "overview"),
    );
    assert_has(&rendered, "Contract not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/contract");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/contract/c_missing");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "MSA Acme description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Change state");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn contract_section_denied_renders_denied_message_without_record_details() {
    let forbidden = render(
        contract_section_root,
        section_props(Fake::failing(LegalError::Forbidden), "c1", "overview"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "MSA Acme");
    assert_lacks(&forbidden, "MSA Acme description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "Matter Alpha");
    let unauthorized = render(
        contract_section_root,
        section_props(
            Fake::failing(LegalError::Unauthorized),
            "c1",
            "overview",
        ),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "MSA Acme");
    assert_lacks(&unauthorized, "MSA Acme description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Change state");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "Matter Alpha");
}

#[test]
fn template_section_valid_overview_renders_record_and_content() {
    let rendered = render(
        template_section_root,
        section_props(fake_with_template(), "t1", "overview"),
    );
    assert_has(&rendered, "NDA template");
    assert_has(&rendered, "NDA template description");
    assert_has(&rendered, "Template content");
    assert_has(&rendered, "For {{company}} at {{city}}");
    assert_has(&rendered, "company");
    assert_has(&rendered, "city");
    assert_has(&rendered, "/holdings/acme/services/legal/template/t1");
    assert_lacks(&rendered, "Record section not found");
    assert_lacks(&rendered, "Template not found");
    assert_lacks(&rendered, "Preservation hold");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn template_section_wrong_id_renders_not_found_without_record_details() {
    let rendered = render(
        template_section_root,
        section_props(fake_with_template(), "t_missing", "overview"),
    );
    assert_has(&rendered, "Template not found");
    assert_lacks(&rendered, "NDA template");
    assert_lacks(&rendered, "NDA template description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Template content");
    assert_lacks(&rendered, "For {{company}} at {{city}}");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn template_section_invalid_renders_not_found_without_record_details() {
    let rendered = render(
        template_section_root,
        section_props(fake_with_template(), "t1", "bogus"),
    );
    assert_has(&rendered, "Record section not found");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/template");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/template/t1");
    assert_lacks(&rendered, "NDA template");
    assert_lacks(&rendered, "NDA template description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Template content");
    assert_lacks(&rendered, "For {{company}} at {{city}}");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn template_section_denied_renders_denied_message_without_record_details() {
    let forbidden = render(
        template_section_root,
        section_props(failing_template(LegalError::Forbidden), "t1", "overview"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "NDA template");
    assert_lacks(&forbidden, "NDA template description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Template content");
    assert_lacks(&forbidden, "For {{company}} at {{city}}");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "MSA Acme");
    assert_lacks(&forbidden, "Matter Alpha");
    assert_lacks(&forbidden, "Regulatory filing");
    let unauthorized = render(
        template_section_root,
        section_props(
            failing_template(LegalError::Unauthorized),
            "t1",
            "overview",
        ),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "NDA template");
    assert_lacks(&unauthorized, "NDA template description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Template content");
    assert_lacks(&unauthorized, "For {{company}} at {{city}}");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "MSA Acme");
    assert_lacks(&unauthorized, "Matter Alpha");
    assert_lacks(&unauthorized, "Regulatory filing");
}

#[test]
fn request_section_valid_overview_renders_record_and_tools() {
    let rendered = render(
        request_section_root,
        section_props(Fake::sample(), "r1", "overview"),
    );
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Review NDA description");
    assert_has(&rendered, "confidential");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/request");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/request/r1");
    assert_lacks(&rendered, "Record section not found");
    assert_lacks(&rendered, "Request not found");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
    let documents = render(
        request_section_root,
        section_props(draft_request(), "r1", "documents"),
    );
    assert_has(&documents, "Review NDA");
    assert_has(&documents, "Add a document…");
    assert_has(
        &documents,
        "Add a new document version to this draft. Your permission is checked again when it is saved.",
    );
    assert_lacks(&documents, "Edit record");
    assert_lacks(&documents, "Record section not found");
    assert_lacks(&documents, "MSA Acme");
}

#[test]
fn request_section_invalid_renders_not_found_without_record_details() {
    let rendered = render(
        request_section_root,
        section_props(Fake::sample(), "r1", "bogus"),
    );
    assert_has(&rendered, "Record section not found");
    assert_has(&rendered, "Close record");
    assert_has(&rendered, "/holdings/acme/services/legal/request");
    assert_has(&rendered, "Full view");
    assert_has(&rendered, "/holdings/acme/services/legal/request/r1");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "Review NDA description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Change state");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn request_section_wrong_id_renders_not_found_without_record_details() {
    let rendered = render(
        request_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&rendered, "Request not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "Review NDA description");
    assert_lacks(&rendered, "confidential");
    assert_lacks(&rendered, "Change state");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
}

#[test]
fn request_section_denied_renders_denied_message_without_record_details() {
    let forbidden = render(
        request_section_root,
        section_props(Fake::failing(LegalError::Forbidden), "r1", "overview"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "Review NDA description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Preservation hold");
    assert_lacks(&forbidden, "MSA Acme");
    assert_lacks(&forbidden, "Matter Alpha");
    let unauthorized = render(
        request_section_root,
        section_props(
            Fake::failing(LegalError::Unauthorized),
            "r1",
            "overview",
        ),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "Review NDA description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Change state");
    assert_lacks(&unauthorized, "Preservation hold");
    assert_lacks(&unauthorized, "MSA Acme");
    assert_lacks(&unauthorized, "Matter Alpha");
}

#[test]
fn compliance_list_renders_record_and_denies_without_leak() {
    let allowed = render(
        kind_list_root,
        props_kind(fake_with_compliance(), "compliance"),
    );
    assert_has(&allowed, "Compliance");
    assert_has(&allowed, "Compliance review");
    assert_has(&allowed, "active · high");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "/holdings/acme/services/legal/compliance/k1");
    assert_has(&allowed, "New Compliance");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    assert_lacks(&allowed, "Matter Alpha");
    assert_lacks(&allowed, "Regulatory filing");
    let forbidden = render(
        kind_list_root,
        props_kind(failing_compliance(LegalError::Forbidden), "compliance"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Compliance review");
    assert_lacks(&forbidden, "New Compliance");
    assert_lacks(&forbidden, "Saved views");
    assert_lacks(&forbidden, "Import records");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "MSA Acme");
    let unauthorized = render(
        kind_list_root,
        props_kind(failing_compliance(LegalError::Unauthorized), "compliance"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Compliance review");
    assert_lacks(&unauthorized, "New Compliance");
    assert_lacks(&unauthorized, "Saved views");
    assert_lacks(&unauthorized, "Import records");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "MSA Acme");
}

#[test]
fn counsel_list_renders_record_and_denies_without_leak() {
    let allowed = render(kind_list_root, props_kind(fake_with_counsel(), "counsel"));
    assert_has(&allowed, "Counsel");
    assert_has(&allowed, "Outside counsel");
    assert_has(&allowed, "active · high");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "/holdings/acme/services/legal/counsel/co1");
    assert_has(&allowed, "New Counsel");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    assert_lacks(&allowed, "Matter Alpha");
    assert_lacks(&allowed, "Regulatory filing");
    let forbidden = render(
        kind_list_root,
        props_kind(failing_counsel(LegalError::Forbidden), "counsel"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Outside counsel");
    assert_lacks(&forbidden, "New Counsel");
    assert_lacks(&forbidden, "Saved views");
    assert_lacks(&forbidden, "Import records");
    assert_lacks(&forbidden, "No counsel yet");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "MSA Acme");
    let unauthorized = render(
        kind_list_root,
        props_kind(failing_counsel(LegalError::Unauthorized), "counsel"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Outside counsel");
    assert_lacks(&unauthorized, "New Counsel");
    assert_lacks(&unauthorized, "Saved views");
    assert_lacks(&unauthorized, "Import records");
    assert_lacks(&unauthorized, "No counsel yet");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "MSA Acme");
}

#[test]
fn counsel_record_allowed_rejects_wrong_id_wrong_kind_and_denied() {
    let allowed = render(kind_record_root, counsel_props(fake_with_counsel(), "co1"));
    assert_has(&allowed, "Outside counsel");
    assert_has(&allowed, "Outside counsel description");
    assert_has(&allowed, "confidential");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "Back to Counsel");
    assert_lacks(&allowed, "Counsel not found");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    let wrong_id = render(
        kind_record_root,
        counsel_props(fake_with_counsel(), "gone"),
    );
    assert_has(&wrong_id, "Counsel not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Outside counsel");
    assert_lacks(&wrong_id, "Outside counsel description");
    assert_lacks(&wrong_id, "confidential");
    assert_lacks(&wrong_id, "Change state");
    assert_lacks(&wrong_id, "Review NDA");
    assert_lacks(&wrong_id, "MSA Acme");
    let wrong_kind = render(
        kind_record_root,
        counsel_props(fake_with_counsel(), "r1"),
    );
    assert_has(&wrong_kind, "Counsel not found");
    assert_has(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Review NDA description");
    assert_lacks(&wrong_kind, "Outside counsel");
    assert_lacks(&wrong_kind, "Change state");
    let forbidden = render(
        kind_record_root,
        counsel_props(failing_counsel(LegalError::Forbidden), "co1"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Outside counsel");
    assert_lacks(&forbidden, "Outside counsel description");
    assert_lacks(&forbidden, "confidential");
    assert_lacks(&forbidden, "Change state");
    assert_lacks(&forbidden, "Review NDA");
    let unauthorized = render(
        kind_record_root,
        counsel_props(failing_counsel(LegalError::Unauthorized), "co1"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Outside counsel");
    assert_lacks(&unauthorized, "Outside counsel description");
    assert_lacks(&unauthorized, "confidential");
    assert_lacks(&unauthorized, "Change state");
    assert_lacks(&unauthorized, "Review NDA");
}

#[test]
fn license_list_renders_record_and_denies_without_leak() {
    let allowed = render(kind_list_root, props_kind(fake_with_license(), "license"));
    assert_has(&allowed, "Licenses");
    assert_has(&allowed, "Operating license");
    assert_has(&allowed, "active · normal");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "/holdings/acme/services/legal/license/lic1");
    assert_has(&allowed, "New License");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    assert_lacks(&allowed, "Matter Alpha");
    assert_lacks(&allowed, "Regulatory filing");
    let forbidden = render(
        kind_list_root,
        props_kind(failing_license(LegalError::Forbidden), "license"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "Operating license");
    assert_lacks(&forbidden, "New License");
    assert_lacks(&forbidden, "Saved views");
    assert_lacks(&forbidden, "Import records");
    assert_lacks(&forbidden, "No licenses yet");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "MSA Acme");
    let unauthorized = render(
        kind_list_root,
        props_kind(failing_license(LegalError::Unauthorized), "license"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "Operating license");
    assert_lacks(&unauthorized, "New License");
    assert_lacks(&unauthorized, "Saved views");
    assert_lacks(&unauthorized, "Import records");
    assert_lacks(&unauthorized, "No licenses yet");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "MSA Acme");
}

#[test]
fn template_list_renders_record_and_denies_without_leak() {
    let allowed = render(kind_list_root, props_kind(fake_with_template(), "template"));
    assert_has(&allowed, "Templates");
    assert_has(&allowed, "NDA template");
    assert_has(&allowed, "approved · normal");
    assert_has_exact(&allowed, "2026-04-01");
    assert_has(&allowed, "/holdings/acme/services/legal/template/t1");
    assert_has(&allowed, "New Template");
    assert_lacks(&allowed, "Review NDA");
    assert_lacks(&allowed, "MSA Acme");
    assert_lacks(&allowed, "Matter Alpha");
    assert_lacks(&allowed, "Regulatory filing");
    let forbidden = render(
        kind_list_root,
        props_kind(failing_template(LegalError::Forbidden), "template"),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_lacks(&forbidden, "NDA template");
    assert_lacks(&forbidden, "New Template");
    assert_lacks(&forbidden, "Saved views");
    assert_lacks(&forbidden, "Import records");
    assert_lacks(&forbidden, "No templates yet");
    assert_lacks(&forbidden, "Review NDA");
    assert_lacks(&forbidden, "MSA Acme");
    let unauthorized = render(
        kind_list_root,
        props_kind(failing_template(LegalError::Unauthorized), "template"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_lacks(&unauthorized, "NDA template");
    assert_lacks(&unauthorized, "New Template");
    assert_lacks(&unauthorized, "Saved views");
    assert_lacks(&unauthorized, "Import records");
    assert_lacks(&unauthorized, "No templates yet");
    assert_lacks(&unauthorized, "Review NDA");
    assert_lacks(&unauthorized, "MSA Acme");
}

#[test]
fn request_list_empty_shows_empty_state() {
    let rendered = render(request_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No requests yet");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn deadline_list_empty_shows_empty_state() {
    let rendered = render(deadline_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No deadlines yet");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn request_record_missing_shows_not_found() {
    let rendered = render(request_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Request not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn contract_record_missing_shows_not_found() {
    let rendered = render(contract_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Contract not found");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn request_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        request_list_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn contract_list_forbidden_shows_access_denied_message() {
    let rendered = render(
        contract_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&rendered, "does not include Legal");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn legal_home_unauthorized_shows_sign_in_message() {
    let rendered = render(
        home_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn request_list_denied_hides_create_save_and_import_tools() {
    let forbidden = render(
        request_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&forbidden, "Access denied");
    assert_has(&forbidden, "does not include Legal");
    assert_has(&forbidden, "Try again");
    assert_lacks(&forbidden, "New Request…");
    assert_lacks(&forbidden, "Saved views");
    assert_lacks(&forbidden, "Import records");
    assert_lacks(&forbidden, "No requests yet");
    assert_lacks(&forbidden, "Review NDA");
    let unauthorized = render(
        request_list_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_has(&unauthorized, "Try again");
    assert_lacks(&unauthorized, "New Request…");
    assert_lacks(&unauthorized, "Saved views");
    assert_lacks(&unauthorized, "Import records");
    let ready = render(request_list_root, props(Fake::sample(), ""));
    assert_has(&ready, "Review NDA");
    assert_has(&ready, "New Request…");
    assert_has(&ready, "Saved views");
    assert_has(&ready, "Import records");
}

#[test]
fn request_list_stale_conflict_shows_refresh_guidance_and_retry() {
    let stale = render(
        request_list_root,
        props(
            Fake::failing(LegalError::Conflict("version 4".to_owned())),
            "",
        ),
    );
    assert_has(&stale, "changed since you loaded it");
    assert_has(
        &stale,
        "Refresh the record, review the current version, then try again",
    );
    assert_has(&stale, "(version 4)");
    assert_has(&stale, "Try again");
    assert_lacks(&stale, "Review NDA");
    assert_lacks(&stale, "No requests yet");
    let missing = render(
        request_list_root,
        props(Fake::failing(LegalError::NotFound), ""),
    );
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Try again");
    assert_lacks(&missing, "Review NDA");
}

#[test]
fn legal_home_denied_tiles_show_recovery_without_empty_states() {
    let forbidden = render(
        home_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&forbidden, "does not include Legal");
    assert_has(&forbidden, "Try again");
    assert_lacks(&forbidden, "No deadlines yet");
    assert_lacks(&forbidden, "No matters yet");
    assert_lacks(&forbidden, "Review NDA");
    let unauthorized = render(
        home_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_has(&unauthorized, "session has expired");
    assert_has(&unauthorized, "Try again");
    assert_lacks(&unauthorized, "No deadlines yet");
    assert_lacks(&unauthorized, "No matters yet");
}

#[test]
fn request_list_loading_hides_tools_until_ready() {
    let loading = render(request_list_root, props(Fake::pending(), ""));
    assert_has(&loading, "Loading…");
    assert_lacks(&loading, "New Request…");
    assert_lacks(&loading, "Saved views");
    assert_lacks(&loading, "Import records");
    assert_lacks(&loading, "No requests yet");
    assert_lacks(&loading, "Review NDA");
}

#[test]
fn mine_list_renders_rows() {
    let rendered = render(mine_root, props(Fake::sample(), ""));
    assert_has(&rendered, "My legal work");
    assert_has(&rendered, "Legal records assigned to you, by kind.");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Undated request");
    assert_has(&rendered, "Request · active · high");
    assert_has(&rendered, "Request · draft · low");
    assert_has_exact(&rendered, "2026-01-31");
    assert_lacks(&rendered, "MSA Acme");
    assert_lacks(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "No legal work assigned to you yet");
}

#[test]
fn mine_list_allowed_shows_only_own_records() {
    let rendered = render(mine_root, props(fake_with_other_owner(), ""));
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Undated request");
    assert_has(&rendered, "2 total");
    assert_lacks(&rendered, "Other owner request");
    assert_lacks(&rendered, "No legal work assigned to you yet");
}

#[test]
fn mine_list_empty_shows_empty_state() {
    let rendered = render(mine_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No legal work assigned to you yet");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn mine_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        mine_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn mine_list_forbidden_shows_access_denied_message() {
    let rendered = render(
        mine_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&rendered, "does not include Legal");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn citation_record_renders_document_citation() {
    let rendered = render(
        citation_record_root,
        props(Fake::sample(), "document:chunk1"),
    );
    assert_has(&rendered, "Citation");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "nda.txt");
    assert_has_exact(&rendered, "3");
    assert_has(&rendered, "Reviewed passage text");
    assert_has(&rendered, "Verify the passage.");
    assert_has(&rendered, "SHA-256 abc123");
    assert_lacks(&rendered, "Citation not found");
    assert_lacks(&rendered, "Labour Act");
}

#[test]
fn citation_record_renders_law_citation() {
    let rendered = render(citation_record_root, props(Fake::sample(), "law:chunk9"));
    assert_has(&rendered, "Labour Act");
    assert_has(&rendered, "2024 revision");
    assert_has(&rendered, "2024-02-29");
    assert_has(&rendered, "Statutory quotation");
    assert_has(&rendered, "Official publication");
}

#[test]
fn citation_record_not_found_shows_empty_state() {
    let rendered = render(citation_record_root, props(Fake::sample(), "document:gone"));
    assert_has(&rendered, "Citation not found");
    assert_lacks(&rendered, "Reviewed passage text");
}

#[test]
fn citation_record_unauthorized_shows_sign_in_message() {
    let rendered = render(
        citation_record_root,
        props(Fake::failing(LegalError::Unauthorized), "document:chunk1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Reviewed passage text");
}

#[test]
fn citation_record_forbidden_shows_access_denied_message() {
    let rendered = render(
        citation_record_root,
        props(Fake::failing(LegalError::Forbidden), "document:chunk1"),
    );
    assert_has(&rendered, "does not include Legal");
    assert_lacks(&rendered, "Reviewed passage text");
}

#[test]
fn citation_record_allowed_rejects_wrong_id_and_mismatched_kind_without_citation_details() {
    let allowed = render(
        citation_record_root,
        props(Fake::sample(), "document:chunk1"),
    );
    assert_has(&allowed, "Review NDA");
    assert_has(&allowed, "Reviewed passage text");
    assert_has(&allowed, "SHA-256 abc123");
    assert_lacks(&allowed, "Citation not found");
    let wrong_id = render(
        citation_record_root,
        props(Fake::sample(), "document:gone"),
    );
    assert_has(&wrong_id, "Citation not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Review NDA");
    assert_lacks(&wrong_id, "nda.txt");
    assert_lacks(&wrong_id, "Reviewed passage text");
    assert_lacks(&wrong_id, "Verify the passage.");
    assert_lacks(&wrong_id, "abc123");
    assert_lacks(&wrong_id, "Labour Act");
    assert_lacks(&wrong_id, "Statutory quotation");
    assert_lacks(&wrong_id, "def456");
    let wrong_kind = render(citation_record_root, props(Fake::sample(), "law:chunk1"));
    assert_has(&wrong_kind, "malformed citation in Legal response");
    assert_has(&wrong_kind, "Try again");
    assert_lacks(&wrong_kind, "Citation not found");
    assert_lacks(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Reviewed passage text");
    assert_lacks(&wrong_kind, "abc123");
    assert_lacks(&wrong_kind, "Labour Act");
    assert_lacks(&wrong_kind, "Statutory quotation");
    assert_lacks(&wrong_kind, "def456");
    let wrong_kind = render(
        citation_record_root,
        props(Fake::sample(), "document:chunk9"),
    );
    assert_has(&wrong_kind, "malformed citation in Legal response");
    assert_has(&wrong_kind, "Try again");
    assert_lacks(&wrong_kind, "Citation not found");
    assert_lacks(&wrong_kind, "It may belong to another workspace");
    assert_lacks(&wrong_kind, "Labour Act");
    assert_lacks(&wrong_kind, "Statutory quotation");
    assert_lacks(&wrong_kind, "def456");
    assert_lacks(&wrong_kind, "Review NDA");
    assert_lacks(&wrong_kind, "Reviewed passage text");
    assert_lacks(&wrong_kind, "abc123");
}

#[test]
fn citation_list_renders_lookup_form() {
    let rendered = render(citation_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Citations");
    assert_has(&rendered, "Open a reviewed passage or a law source");
    assert_has(&rendered, "Open citation");
    assert_lacks(&rendered, "Reviewed passage text");
}

#[test]
fn citation_list_denied_port_renders_form_without_citation_details() {
    let forbidden = render(
        citation_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&forbidden, "Citations");
    assert_has(&forbidden, "Open citation");
    assert_lacks(&forbidden, "Reviewed passage text");
    assert_lacks(&forbidden, "Access denied");
    assert_lacks(&forbidden, "Labour Act");
    let failed = render(
        citation_list_root,
        props(
            Fake::failing(LegalError::Unavailable(
                "Legal citations unavailable".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&failed, "Citations");
    assert_has(&failed, "Open citation");
    assert_lacks(&failed, "Reviewed passage text");
    assert_lacks(&failed, "Legal citations unavailable");
    assert_lacks(&failed, "Labour Act");
}

struct CitationLive {
    dom: VirtualDom,
    tree: Tree,
}

impl CitationLive {
    fn start(fake: Fake) -> Self {
        install();
        let mut live = Self {
            dom: VirtualDom::new_with_props(citation_list_root, props(fake, "")),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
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

struct KnowledgeLive {
    dom: VirtualDom,
    tree: Tree,
}

impl KnowledgeLive {
    fn start(fake: Fake) -> Self {
        install();
        let mut live = Self {
            dom: VirtualDom::new_with_props(knowledge_list_root, props(fake, "")),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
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
fn knowledge_list_search_shows_citation_link_for_authorized_sources() {
    let mut live = KnowledgeLive::start(Fake::sample());
    assert!(live.showing("Search term"));
    assert!(!live.showing("Open citation and original"));
    live.type_label("Search term", "nda");
    live.click_submit("Search documents and laws");
    assert!(live.showing("Review NDA"));
    assert!(live.showing("Labour Act"));
    assert!(live.showing("Open citation and original"));
    let mut denied_live = KnowledgeLive::start(Fake::failing(LegalError::Forbidden));
    denied_live.type_label("Search term", "nda");
    denied_live.click_submit("Search documents and laws");
    assert!(denied_live.showing("does not include Legal"));
    assert!(!denied_live.showing("Open citation and original"));
    assert!(!denied_live.showing("Review NDA"));
}

#[test]
fn citation_list_open_allowed_denied_and_failure_gate_citation_details() {
    let mut allowed = CitationLive::start(Fake::sample());
    assert!(allowed.showing("Open citation"));
    assert!(!allowed.showing("Reviewed passage text"));
    allowed.type_label("Citation source", "document:chunk1");
    allowed.click_submit("Open citation");
    assert!(allowed.showing("Review NDA"));
    assert!(allowed.showing("Reviewed passage text"));
    assert!(!allowed.showing("Access denied"));
    let mut denied_live = CitationLive::start(Fake::failing(LegalError::Forbidden));
    denied_live.type_label("Citation source", "document:chunk1");
    denied_live.click_submit("Open citation");
    assert!(denied_live.showing("Access denied"));
    assert!(denied_live.showing("does not include Legal"));
    assert!(!denied_live.showing("Reviewed passage text"));
    assert!(!denied_live.showing("nda.txt"));
    let mut failed_live = CitationLive::start(Fake::failing(LegalError::Unavailable(
        "Legal citations unavailable".to_owned(),
    )));
    failed_live.type_label("Citation source", "document:chunk1");
    failed_live.click_submit("Open citation");
    assert!(failed_live.showing("Legal citations unavailable"));
    assert!(failed_live.showing("Try again"));
    assert!(!failed_live.showing("Reviewed passage text"));
    assert!(!failed_live.showing("nda.txt"));
}

#[derive(Clone)]
struct CitationSwitchProps {
    first: Port,
    second: Port,
    gate: Arc<AtomicU8>,
}

impl PartialEq for CitationSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn citation_switch_root(props: CitationSwitchProps) -> Element {
    let (port, source, as_of): (Port, &'static str, &'static str) =
        match props.gate.load(Ordering::Relaxed) {
            1 => (props.first.clone(), "law:chunk9", "2025-01-31"),
            2 => (props.first.clone(), "document:chunk1", "2025-01-31"),
            3 => (props.second.clone(), "document:chunk1", "2025-01-31"),
            _ => (props.first.clone(), "law:chunk9", "2024-02-29"),
        };
    CitationRecordAt(port.0, "acme".to_owned(), source.to_owned(), as_of.to_owned())
}

struct CitationNavLive {
    dom: VirtualDom,
    tree: Tree,
    gate: Arc<AtomicU8>,
}

impl CitationNavLive {
    fn start(first: Fake, second: Fake) -> Self {
        install();
        let gate = Arc::new(AtomicU8::new(0));
        let props = CitationSwitchProps {
            first: Port(Arc::new(first)),
            second: Port(Arc::new(second)),
            gate: gate.clone(),
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(citation_switch_root, props),
            tree: Tree::new(),
            gate,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn switch(&mut self, next: u8) {
        self.gate.store(next, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
                break;
            }
        }
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn historical_citation_navigation_after_as_of_change_drops_stale_result_and_denial() {
    let mut live = CitationNavLive::start(Fake::sample(), Fake::failing(LegalError::Forbidden));
    assert!(live.showing("Labour Act"), "{}", live.tree.text_of(0));
    assert!(live.showing("Applicable as of"), "{}", live.tree.text_of(0));
    assert!(live.showing("2024-02-29"), "{}", live.tree.text_of(0));
    assert!(live.showing("Statutory quotation"), "{}", live.tree.text_of(0));
    live.switch(1);
    assert!(live.showing("Labour Act"), "{}", live.tree.text_of(0));
    assert!(live.showing("2025-01-31"), "{}", live.tree.text_of(0));
    assert!(!live.showing("2024-02-29"), "{}", live.tree.text_of(0));
    live.switch(2);
    assert!(live.showing("Review NDA"), "{}", live.tree.text_of(0));
    assert!(live.showing("Reviewed passage text"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Labour Act"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Statutory quotation"), "{}", live.tree.text_of(0));
    assert!(!live.showing("def456"), "{}", live.tree.text_of(0));
    live.switch(3);
    assert!(live.showing("Access denied"), "{}", live.tree.text_of(0));
    assert!(live.showing("does not include Legal"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Reviewed passage text"), "{}", live.tree.text_of(0));
    assert!(!live.showing("nda.txt"), "{}", live.tree.text_of(0));
    assert!(!live.showing("abc123"), "{}", live.tree.text_of(0));
    live.switch(2);
    assert!(live.showing("Review NDA"), "{}", live.tree.text_of(0));
    assert!(live.showing("Reviewed passage text"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Access denied"), "{}", live.tree.text_of(0));
}

#[test]
fn historical_citation_in_flight_as_of_change_never_presents_stale_result() {
    let first = Fake::sample();
    first.cite_hold.store(true, Ordering::Relaxed);
    let gate = first.cite_gate.clone();
    let mut live = CitationNavLive::start(first, Fake::failing(LegalError::Forbidden));
    assert!(live.showing("Loading…"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Labour Act"), "{}", live.tree.text_of(0));
    assert!(!live.showing("2024-02-29"), "{}", live.tree.text_of(0));
    live.switch(1);
    assert!(live.showing("Loading…"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Labour Act"), "{}", live.tree.text_of(0));
    assert!(!live.showing("2024-02-29"), "{}", live.tree.text_of(0));
    assert!(!live.showing("2025-01-31"), "{}", live.tree.text_of(0));
    gate.release();
    live.settle();
    assert!(live.showing("Labour Act"), "{}", live.tree.text_of(0));
    assert!(live.showing("2025-01-31"), "{}", live.tree.text_of(0));
    assert!(live.showing("Statutory quotation"), "{}", live.tree.text_of(0));
    assert!(!live.showing("2024-02-29"), "{}", live.tree.text_of(0));
}

#[derive(Clone)]
struct RecordSwitchProps {
    first: Port,
    second: Port,
    gate: Arc<AtomicU8>,
}

impl PartialEq for RecordSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn matter_switch_root(props: RecordSwitchProps) -> Element {
    let port = if props.gate.load(Ordering::Relaxed) == 1 {
        props.second.clone()
    } else {
        props.first.clone()
    };
    MatterRecord(port.0, "acme".to_owned(), "m1".to_owned())
}

struct RecordNavLive {
    dom: VirtualDom,
    tree: Tree,
    gate: Arc<AtomicU8>,
}

impl RecordNavLive {
    fn start(first: Fake, second: Fake) -> Self {
        install();
        let gate = Arc::new(AtomicU8::new(0));
        let props = RecordSwitchProps {
            first: Port(Arc::new(first)),
            second: Port(Arc::new(second)),
            gate: gate.clone(),
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(matter_switch_root, props),
            tree: Tree::new(),
            gate,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn switch(&mut self, next: u8) {
        self.gate.store(next, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
                break;
            }
        }
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn matter_record_denied_port_after_success_clears_record_and_actions_then_recovers() {
    let mut live = RecordNavLive::start(Fake::sample(), Fake::failing(LegalError::Forbidden));
    assert!(live.showing("Matter Alpha"), "{}", live.tree.text_of(0));
    assert!(live.showing("Matter Alpha description"), "{}", live.tree.text_of(0));
    assert!(live.showing("Change state"), "{}", live.tree.text_of(0));
    assert!(live.showing("Preservation hold"), "{}", live.tree.text_of(0));
    live.switch(1);
    assert!(live.showing("Access denied"), "{}", live.tree.text_of(0));
    assert!(live.showing("does not include Legal"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Matter Alpha"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Matter Alpha description"), "{}", live.tree.text_of(0));
    assert!(!live.showing("confidential"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Change state"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Preservation hold"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Review NDA"), "{}", live.tree.text_of(0));
    live.switch(0);
    assert!(live.showing("Matter Alpha"), "{}", live.tree.text_of(0));
    assert!(live.showing("Matter Alpha description"), "{}", live.tree.text_of(0));
    assert!(live.showing("Change state"), "{}", live.tree.text_of(0));
    assert!(live.showing("Preservation hold"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Access denied"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Review NDA"), "{}", live.tree.text_of(0));
}

#[test]
fn knowledge_list_renders_search_form() {
    let rendered = render(knowledge_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Knowledge");
    assert_has(&rendered, "Search term");
    assert_has(&rendered, "Search documents and laws");
    assert_lacks(&rendered, "Reviewed passage excerpt");
}

#[test]
fn knowledge_list_empty_renders_search_form() {
    let rendered = render(knowledge_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Knowledge");
    assert_has(&rendered, "Search documents and laws");
    assert_lacks(&rendered, "No matching sources");
}

#[test]
fn laws_list_renders_corpus_rows() {
    let rendered = render(laws_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Laws");
    assert_has(&rendered, "Official sources");
    assert_has(&rendered, "Labour Act official text");
    assert_has(&rendered, "Labour protection rule");
    assert_has(&rendered, "Official source");
    assert_has(&rendered, "2024 revision");
    assert_has(&rendered, "2024-02-01");
    assert_has(&rendered, "All branches in Thailand");
    assert_has(&rendered, "pending_review");
    assert_has(&rendered, "2024-03-01");
    assert_has(&rendered, "Records needing review");
    assert_has(&rendered, "Review Labour Act impact");
    assert_has(&rendered, "1 text reviews · 1 source chunks pending review");
    assert_lacks(&rendered, "No official law sources yet");
}

#[test]
fn laws_list_empty_shows_empty_state() {
    let rendered = render(laws_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Laws");
    assert_has(&rendered, "No official law sources yet");
    assert_lacks(&rendered, "Labour Act official text");
}

#[test]
fn laws_list_forbidden_shows_access_denied_message() {
    let rendered = render(
        laws_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&rendered, "does not include Legal");
    assert_lacks(&rendered, "Labour Act official text");
}

#[test]
fn reports_list_renders_report_rows() {
    let rendered = render(reports_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Reports");
    assert_has(&rendered, "Refresh reports");
    assert_has(&rendered, "As of 1770000000000");
    assert_has(&rendered, "Register status and SLA");
    assert_has(&rendered, "Due within 90 days");
    assert_has(&rendered, "MSA Acme renewal");
    assert_has(&rendered, "/holdings/acme/services/legal/contract/c1");
    assert_has(&rendered, "2026-03-31");
    assert_has(&rendered, "Workflow status");
    assert_has(&rendered, "case event");
    assert_has(&rendered, "Outside counsel budget and fees");
    assert_has(&rendered, "150000");
    assert_has(&rendered, "42000");
    assert_has(&rendered, "Access review");
    assert_has(&rendered, "confidential");
    assert_has(&rendered, "Document processing");
    assert_has(&rendered, "Scanner unavailable");
    assert_has(&rendered, "External invitations");
    assert_has(&rendered, "2026-02-01T00:00:00Z");
    assert_lacks(&rendered, "No matching records");
    assert_lacks(&rendered, "intake");
}

#[test]
fn reports_list_empty_shows_empty_state() {
    let rendered = render(reports_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Reports");
    assert_has(&rendered, "No matching records");
    assert_lacks(&rendered, "MSA Acme renewal");
    assert_lacks(&rendered, "Register status and SLA");
}

#[test]
fn reports_list_forbidden_shows_access_denied_message() {
    let rendered = render(
        reports_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&rendered, "does not include Legal");
    assert_lacks(&rendered, "MSA Acme renewal");
}

#[test]
fn thailand_list_renders_pack_and_preview_form() {
    let rendered = render(thailand_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Thailand legal resources");
    assert_has(
        &rendered,
        "6 review topics · 4 contract templates · TH-2026-09-19.1",
    );
    assert_has(&rendered, "Review topics");
    assert_has(&rendered, "ตรวจอากรแสตมป์");
    assert_has(&rendered, "ความเป็นส่วนตัว");
    assert_has(&rendered, "Contract templates");
    assert_has(&rendered, "ร่างสัญญาบริการธุรกิจ");
    assert_has(
        &rendered,
        "company, counterparty, services, fee, term, notice",
    );
    assert_has(&rendered, "Reviewer responsible for these Thailand drafts");
    assert_has(&rendered, "Preview Thailand drafts");
    assert_lacks(&rendered, "Import reviewed Thailand drafts");
    assert_lacks(&rendered, "drafts ready");
}

#[test]
fn releases_list_renders_status_gates_and_worker() {
    let rendered = render(releases_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Company release acceptance");
    assert_has(&rendered, "Refresh release status");
    assert_has(&rendered, "Company release pending");
    assert_has(&rendered, "Build");
    assert_has(&rendered, "1.2.3");
    assert_has(&rendered, "Configuration revision");
    assert_has(&rendered, "Independently accepted");
    assert_has(&rendered, "Legal evidence review is pending.");
    assert_has(&rendered, "Submitted by");
    assert_has(&rendered, "u-admin");
    assert_has(&rendered, "Acceptance gates");
    assert_has(&rendered, "Legal review");
    assert_has(&rendered, "Legal lead · pending");
    assert_has(&rendered, "legal.release.review");
    assert_has(&rendered, "Acceptance decision — Legal review");
    assert_has(&rendered, "Record acceptance decision");
    assert_has(&rendered, "Submit evidence for a new Company release");
    assert_has(&rendered, "Submit Company release for independent review");
    assert_has(&rendered, "Close the release gate");
    assert_has(&rendered, "Revoke Company release acceptance");
    assert_has(&rendered, "Legal worker");
    assert_has(&rendered, "Company operations eligible");
    assert_has(&rendered, "Attributed workers reporting.");
    assert_has(&rendered, "evidence extract");
    assert_has(&rendered, "Recent heartbeat");
    assert_lacks(&rendered, "Company release accepted ·");
    assert_lacks(&rendered, "No worker heartbeat recorded yet.");
}

#[test]
fn releases_list_empty_shows_pending_and_gated_worker() {
    let rendered = render(releases_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Company release acceptance");
    assert_has(&rendered, "Company release pending");
    assert_has(&rendered, "Acceptance pending");
    assert_has(&rendered, "unbuilt");
    assert_has(
        &rendered,
        "Release submission opens once the build is an isolated production release and Company setup is accepted.",
    );
    assert_has(&rendered, "Legal worker");
    assert_has(&rendered, "Company operations are gated");
    assert_has(&rendered, "No worker heartbeat recorded yet.");
    assert_lacks(&rendered, "Submit evidence for a new Company release");
    assert_lacks(&rendered, "Legal review");
    assert_lacks(&rendered, "evidence extract");
}

#[test]
fn releases_list_forbidden_shows_access_denied_message() {
    let rendered = render(
        releases_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&rendered, "does not include Legal");
    assert_lacks(&rendered, "Legal review");
    assert_lacks(&rendered, "evidence extract");
}

#[test]
fn releases_list_allowed_rejects_expired_session_and_missing_without_details() {
    let allowed = render(releases_list_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Company release acceptance");
    assert_has(&allowed, "1.2.3");
    assert_has(&allowed, "Legal review");
    assert_has(&allowed, "evidence extract");
    let expired = render(
        releases_list_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&expired, "Sign-in required");
    assert_has(&expired, "session has expired");
    assert_has(&expired, "Try again");
    assert_lacks(&expired, "Company release pending");
    assert_lacks(&expired, "1.2.3");
    assert_lacks(&expired, "u-admin");
    assert_lacks(&expired, "Legal review");
    assert_lacks(&expired, "evidence extract");
    assert_lacks(&expired, "Submit evidence for a new Company release");
    let missing = render(
        releases_list_root,
        props(Fake::failing(LegalError::NotFound), ""),
    );
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Try again");
    assert_lacks(&missing, "Company release pending");
    assert_lacks(&missing, "1.2.3");
    assert_lacks(&missing, "u-admin");
    assert_lacks(&missing, "Legal review");
    assert_lacks(&missing, "evidence extract");
    assert_lacks(&missing, "Submit evidence for a new Company release");
}

#[test]
fn releases_list_failure_shows_error_without_release_details() {
    let failed = render(
        releases_list_root,
        props(
            Fake::failing(LegalError::Unavailable(
                "Legal release service unavailable".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&failed, "Legal release service unavailable");
    assert_has(&failed, "Try again");
    assert_lacks(&failed, "Company release pending");
    assert_lacks(&failed, "1.2.3");
    assert_lacks(&failed, "u-admin");
    assert_lacks(&failed, "Legal review");
    assert_lacks(&failed, "evidence extract");
    assert_lacks(&failed, "Submit evidence for a new Company release");
    assert_lacks(&failed, "Submit Company release for independent review");
}

#[derive(Clone)]
struct WrappedReleases {
    wrap: bool,
    calls: Arc<Mutex<Vec<String>>>,
}

impl WrappedReleases {
    fn new(wrap: bool) -> Self {
        Self {
            wrap,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn enveloped(&self, data: serde_json::Value) -> String {
        if self.wrap {
            serde_json::json!({ "data": data, "context": {} }).to_string()
        } else {
            data.to_string()
        }
    }
}

impl Transport for WrappedReleases {
    fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.calls
            .lock()
            .expect("wrap calls lock")
            .push(url.to_owned());
        let body = if url.ends_with("/legal/release-acceptance") {
            self.enveloped(wrapped_release_data())
        } else if url.ends_with("/legal/runtime-health") {
            self.enveloped(wrapped_health_data())
        } else {
            return Err("unexpected wrapped probe url".to_owned());
        };
        Ok(TransportResponse { status: 200, body })
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("wrapped probe does not post".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("wrapped probe does not patch".to_owned())
    }
}

fn wrapped_release_data() -> serde_json::Value {
    let gates: Vec<serde_json::Value> = LEGAL_RELEASE_CRITERIA
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let passed = index == 0;
            serde_json::json!({
                "id": id,
                "label": format!("Wrap gate {id}"),
                "owner": "legal",
                "permission": "legal.release.review",
                "state": if passed { "passed" } else { "pending" },
                "reviewerId": if passed {
                    serde_json::Value::String("u2".to_owned())
                } else {
                    serde_json::Value::Null
                },
                "reason": if passed {
                    serde_json::Value::String("Evidence reviewed and accepted.".to_owned())
                } else {
                    serde_json::Value::Null
                },
                "reviewedAt": if passed {
                    serde_json::Value::from(123)
                } else {
                    serde_json::Value::Null
                },
            })
        })
        .collect();
    serde_json::json!({
        "state": "pending",
        "inputs": {
            "scopeVersion": LEGAL_RELEASE_SCOPE,
            "softwareVersion": "2.0.0-wrap",
            "configurationRevision": 3,
            "setupVersion": 2,
            "setupAccepted": true,
            "establishmentCount": 1,
            "currencyCompatible": true,
        },
        "release": {
            "id": "rel-wrap-1",
            "version": 1,
            "requestedBy": "u-admin",
            "reason": "Initial Company acceptance",
            "scopeVersion": LEGAL_RELEASE_SCOPE,
            "softwareVersion": "2.0.0-wrap",
            "configurationRevision": 3,
            "setupVersion": 2,
            "evidenceSha256": "a".repeat(64),
            "evidence": [],
            "revokedAt": serde_json::Value::Null,
            "createdAt": 1_770_000_000_000i64,
        },
        "gates": gates,
        "blockers": ["Wrapper probe blocker: independent acceptance pending."],
    })
}

fn wrapped_health_data() -> serde_json::Value {
    serde_json::json!({
        "companyReady": true,
        "notice": "Wrapped probe workers reporting.",
        "tasks": [{
            "task": "legal_worker",
            "failure_count": 0,
            "last_error": serde_json::Value::Null,
            "stale": false,
        }],
    })
}

fn assert_wrapped_rendered(rendered: &Rendered) {
    assert_has(rendered, "Company release acceptance");
    assert_has(rendered, "Company release pending");
    assert_has(rendered, LEGAL_RELEASE_SCOPE);
    assert_has(rendered, "2.0.0-wrap");
    assert_has(rendered, "Configuration revision");
    assert_has(rendered, "Independently accepted");
    assert_has(
        rendered,
        "Wrapper probe blocker: independent acceptance pending.",
    );
    assert_has(rendered, "Submitted by");
    assert_has(rendered, "u-admin");
    assert_has(rendered, "Acceptance gates");
    for id in LEGAL_RELEASE_CRITERIA {
        assert_has(rendered, &format!("Wrap gate {id}"));
    }
    assert_has(rendered, "reviewed by u2");
    assert_has(rendered, "legal.release.review");
    assert_has(rendered, "Legal worker");
    assert_has(rendered, "Company operations eligible");
    assert_has(rendered, "Wrapped probe workers reporting.");
    assert_has(rendered, "legal worker");
    assert_has(rendered, "Recent heartbeat");
    assert_lacks(rendered, "missing data envelope");
    assert_lacks(rendered, "malformed release status");
}

fn wrapped_releases_props(stub: WrappedReleases) -> RootProps {
    RootProps {
        port: Port(Arc::new(HttpLegalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            stub,
        ))),
        holding_slug: "acme".to_owned(),
        id: String::new(),
        kind: "obligation",
    }
}

#[test]
fn releases_list_renders_rows_after_data_context_wrap() {
    let stub = WrappedReleases::new(true);
    let calls = stub.calls.clone();
    let rendered = render(releases_list_root, wrapped_releases_props(stub));
    assert_wrapped_rendered(&rendered);
    let calls = calls.lock().expect("wrap calls lock").clone();
    assert!(
        calls
            .iter()
            .any(|url| url.ends_with("/legal/release-acceptance")),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|url| url.ends_with("/legal/runtime-health")),
        "{calls:?}"
    );
}

#[test]
fn releases_list_renders_rows_from_plain_auxiliary_bodies() {
    let stub = WrappedReleases::new(false);
    let calls = stub.calls.clone();
    let rendered = render(releases_list_root, wrapped_releases_props(stub));
    assert_wrapped_rendered(&rendered);
    let calls = calls.lock().expect("wrap calls lock").clone();
    assert!(
        calls
            .iter()
            .any(|url| url.ends_with("/legal/release-acceptance")),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|url| url.ends_with("/legal/runtime-health")),
        "{calls:?}"
    );
}

#[test]
fn kind_create_renders_request_form() {
    let rendered = render(kind_create_root, props_kind(Fake::sample(), "request"));
    assert_has(&rendered, "Requests");
    assert_has(&rendered, "New Request");
    assert_has(&rendered, "Title");
    assert_has(&rendered, "Owner user ID");
    assert_has(&rendered, "Description");
    assert_has(&rendered, "Classification");
    assert_has(&rendered, "Priority");
    assert_has(&rendered, "Due date");
    assert_has(&rendered, "Request type");
    assert_has(&rendered, "Question / advice requested");
    assert_has(&rendered, "Create Request");
    assert_lacks(&rendered, "created. Open it");
    assert_lacks(&rendered, "Creating…");
}

#[test]
fn request_record_forbidden_hides_actions_and_sensitive_values() {
    let denied = render(
        request_record_root,
        props(Fake::failing(LegalError::Forbidden), "r1"),
    );
    assert_has(&denied, "does not include Legal");
    assert_lacks(&denied, "Review NDA");
    assert_lacks(&denied, "Review NDA description");
    assert_lacks(&denied, "confidential");
    assert_lacks(&denied, "Change state");
    assert_lacks(&denied, "Add a comment…");
    assert_lacks(&denied, "Place a hold…");
    let allowed = render(request_record_root, props(Fake::sample(), "r1"));
    assert_has(&allowed, "Add a comment…");
    assert_has(&allowed, "Place a hold…");
}

#[test]
fn legal_home_knowledge_journey_shows_authorized_citation_and_suppresses_denied() {
    let home = render(home_root, props(Fake::sample(), ""));
    assert_has(&home, "Legal home");
    assert_has(&home, "Knowledge");
    assert_has(&home, "Thailand");
    assert_has(&home, "Releases");
    assert_has(&home, "MSA Acme");
    let form = render(knowledge_list_root, props(Fake::sample(), ""));
    assert_has(&form, "Search term");
    assert_has(&form, "Search documents and laws");
    assert_lacks(&form, "Reviewed passage excerpt");
    let allowed = render(
        citation_record_root,
        props(Fake::sample(), "document:chunk1"),
    );
    assert_has(&allowed, "Reviewed passage text");
    assert_has(&allowed, "SHA-256 abc123");
    assert_has_exact(&allowed, "3");
    let denied_home = render(
        home_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&denied_home, "does not include Legal");
    assert_lacks(&denied_home, "MSA Acme");
    assert_lacks(&denied_home, "Review NDA");
    let denied = render(
        citation_record_root,
        props(Fake::failing(LegalError::Forbidden), "document:chunk1"),
    );
    assert_has(&denied, "does not include Legal");
    assert_lacks(&denied, "Reviewed passage text");
    assert_lacks(&denied, "abc123");
}

#[derive(Clone)]
struct SwitchProps {
    first: Port,
    second: Port,
    gate: Arc<AtomicBool>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn home_switch_root(props: SwitchProps) -> Element {
    let port = if props.gate.load(Ordering::Relaxed) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    LegalHome(port.0, "acme".to_owned())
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
        let mut s = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            s.push_str(&self.text_of(kid));
        }
        s
    }

    fn button_id(&self, needle: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button id")
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut out = Vec::new();
        walk(self, 0, &mut out);
        out
    }

    fn id_of(&self, idx: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }

    fn find_field(&self, idx: usize) -> Option<usize> {
        if matches!(self.els[idx].tag.as_str(), "input" | "textarea") {
            return Some(idx);
        }
        for kid in self.els[idx].kids.clone() {
            if let Some(found) = self.find_field(kid) {
                return Some(found);
            }
        }
        None
    }

    fn field_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "label" && self.text_of(*idx).contains(label))
            .and_then(|idx| self.find_field(idx))
            .expect("field id");
        self.id_of(node)
    }

    fn field_idx(&self, label: &str) -> usize {
        self.live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "label" && self.text_of(*idx).contains(label))
            .and_then(|idx| self.find_field(idx))
            .expect("field")
    }

    fn disabled(&self, idx: usize) -> bool {
        self.els[idx]
            .attrs
            .iter()
            .any(|(name, value)| name == "disabled" && value == "true")
    }

    fn button_disabled(&self, needle: &str) -> bool {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.disabled(node)
    }

    fn field_disabled(&self, label: &str) -> bool {
        self.disabled(self.field_idx(label))
    }

    fn find_select(&self, idx: usize) -> Option<usize> {
        if self.els[idx].tag == "select" {
            return Some(idx);
        }
        for kid in self.els[idx].kids.clone() {
            if let Some(found) = self.find_select(kid) {
                return Some(found);
            }
        }
        None
    }

    fn select_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "label" && self.text_of(*idx).contains(label))
            .and_then(|idx| self.find_select(idx))
            .expect("select id");
        self.id_of(node)
    }

    fn submit_id(&self, needle: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx].tag == "button"
                    && self.text_of(*idx).contains(needle)
                    && self.els[*idx]
                        .attrs
                        .iter()
                        .any(|(name, value)| name == "class" && value == "leg-btn")
            })
            .expect("submit button");
        self.id_of(node)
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
        let data = e.downcast::<FormText>().expect("form events carry text");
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
    gate: Arc<AtomicBool>,
    boot: Rendered,
}

impl Live {
    fn start(first: Fake, second: Fake) -> Self {
        install();
        let gate = Arc::new(AtomicBool::new(false));
        let props = SwitchProps {
            first: Port(Arc::new(first)),
            second: Port(Arc::new(second)),
            gate: gate.clone(),
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(home_switch_root, props),
            tree: Tree::new(),
            gate,
            boot: Rendered::default(),
        };
        let mutations = live.dom.rebuild_to_vec();
        collect(&mut live.boot, &mutations);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
                break;
            }
        }
    }

    fn click(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn legal_home_knowledge_board_opens_search_then_denied_port_clears_it() {
    let mut live = Live::start(Fake::sample(), Fake::failing(LegalError::Forbidden));
    assert_has(&live.boot, "Loading");
    assert!(live.showing("Legal home"));
    assert!(live.showing("MSA Acme"));
    assert!(!live.showing("Search term"));
    live.click("Knowledge");
    assert!(live.showing("Search term"));
    assert!(live.showing("Search documents and laws"));
    assert!(live.showing("Back to Legal home"));
    live.gate.store(true, Ordering::Relaxed);
    live.dom.mark_all_dirty();
    live.settle();
    assert!(live.showing("does not include Legal"));
    assert!(!live.showing("Search term"));
    assert!(!live.showing("Search documents and laws"));
    assert!(!live.showing("MSA Acme"));
    assert!(!live.showing("Review NDA"));
}

struct SubmitLive {
    dom: VirtualDom,
    tree: Tree,
}

impl SubmitLive {
    fn start(fake: Fake) -> Self {
        install();
        let mut live = Self {
            dom: VirtualDom::new_with_props(kind_create_root, props_kind(fake, "request")),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
        self.send(
            "input",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            id,
        );
    }

    fn press_enter(&mut self, id: ElementId) {
        self.send(
            "keydown",
            Box::new(KeyData {
                key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
                code: dioxus::html::Code::Enter,
            }),
            id,
        );
    }

    fn press_enter_label(&mut self, label: &str) {
        let id = self.tree.field_id(label);
        self.press_enter(id);
    }

    fn press_enter_button(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.press_enter(id);
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn kind_create_pending_keyboard_and_unknown_retry_reuse_one_key() {
    let fake = Fake::sample();
    fake.create_unknown.store(true, Ordering::Relaxed);
    let keys = fake.create_keys.clone();
    let gate = fake.create_gate.clone();
    let unknown = fake.create_unknown.clone();
    let mut live = SubmitLive::start(fake);
    assert!(live.showing("Create Request"), "{}", live.tree.text_of(0));
    live.type_label("Title", "Review NDA request");
    live.type_label("Owner user ID", "u1");
    live.type_label("Request type", "advice");
    live.type_label("Question / advice requested", "Which rate applies?");
    live.press_enter_label("Title");
    live.press_enter_button("Create Request");
    assert_eq!(
        keys.lock().expect("create keys").len(),
        0,
        "Enter alone never submits"
    );
    live.click_submit("Create Request");
    assert_eq!(keys.lock().expect("create keys").len(), 1);
    assert!(live.showing("Creating…"), "{}", live.tree.text_of(0));
    assert!(
        live.tree.button_disabled("Creating…"),
        "pending submit must be disabled: {}",
        live.tree.text_of(0)
    );
    assert!(live.tree.button_disabled("Cancel"));
    assert!(live.tree.field_disabled("Title"));
    live.press_enter_label("Title");
    live.press_enter_button("Creating…");
    assert_eq!(
        keys.lock().expect("create keys").len(),
        1,
        "keyboard while pending has no second side effect"
    );
    gate.release();
    live.settle();
    assert!(
        live.showing("Connection broke before an answer arrived."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Try again"), "{}", live.tree.text_of(0));
    assert_eq!(keys.lock().expect("create keys").len(), 1);
    assert!(
        live.tree.button_disabled("Cancel"),
        "abandon must stay blocked while uncertain"
    );
    assert!(live.tree.button_disabled("Start over"));
    assert!(live.tree.field_disabled("Title"));
    live.press_enter_label("Title");
    live.press_enter_button("Try again");
    assert_eq!(
        keys.lock().expect("create keys").len(),
        1,
        "keyboard while uncertain has no second side effect"
    );
    unknown.store(false, Ordering::Relaxed);
    live.click_submit("Try again");
    let held = keys.lock().expect("create keys").clone();
    assert_eq!(held.len(), 2, "unknown retry resubmits once");
    assert_eq!(held[0], held[1], "unknown retry replays the held key");
    assert!(live.showing("Request created"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("(version 1)"),
        "{}",
        live.tree.text_of(0)
    );
}

#[derive(Clone)]
struct CreateSwitchProps {
    first: Port,
    second: Port,
    third: Port,
    gate: Arc<AtomicU8>,
}

impl PartialEq for CreateSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && self.third == other.third
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn kind_create_switch_root(props: CreateSwitchProps) -> Element {
    let port = match props.gate.load(Ordering::Relaxed) {
        1 => props.second.clone(),
        2 => props.third.clone(),
        _ => props.first.clone(),
    };
    KindCreate(port.0, "acme".to_owned(), "request")
}

struct CreateLive {
    dom: VirtualDom,
    tree: Tree,
    gate: Arc<AtomicU8>,
}

impl CreateLive {
    fn start(first: Fake, second: Fake, third: Fake) -> Self {
        install();
        let gate = Arc::new(AtomicU8::new(0));
        let props = CreateSwitchProps {
            first: Port(Arc::new(first)),
            second: Port(Arc::new(second)),
            third: Port(Arc::new(third)),
            gate: gate.clone(),
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(kind_create_switch_root, props),
            tree: Tree::new(),
            gate,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn switch(&mut self, next: u8) {
        self.gate.store(next, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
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

    fn title_value(&self) -> Option<String> {
        let idx = self.tree.field_idx("Title");
        self.tree.els[idx]
            .attrs
            .iter()
            .find(|(name, _)| name == "value")
            .map(|(_, value)| value.clone())
    }

    fn fill_request(&mut self, title: &str, question: &str) {
        self.type_label("Title", title);
        self.type_label("Owner user ID", "u1");
        self.type_label("Request type", "advice");
        self.type_label("Question / advice requested", question);
    }
}

#[test]
fn kind_create_stale_port_deferred_submit_never_presents_old_outcome() {
    let first = Fake::sample();
    let first_keys = first.create_keys.clone();
    let first_gate = first.create_gate.clone();
    let second = Fake::sample();
    second.create_unknown.store(true, Ordering::Relaxed);
    let second_keys = second.create_keys.clone();
    let second_gate = second.create_gate.clone();
    let third = Fake::sample();
    let third_keys = third.create_keys.clone();
    let third_gate = third.create_gate.clone();
    let mut live = CreateLive::start(first, second, third);
    assert!(live.showing("Create Request"), "{}", live.tree.text_of(0));
    live.fill_request("Old session request", "Old session question?");
    live.click_submit("Create Request");
    let first_held = first_keys.lock().expect("create keys").clone();
    assert_eq!(first_held.len(), 1);
    let first_key = first_held[0].clone();
    assert!(live.showing("Creating…"), "{}", live.tree.text_of(0));
    live.switch(1);
    assert!(live.showing("Create Request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Creating…"), "{}", live.tree.text_of(0));
    assert_eq!(live.title_value().as_deref(), Some(""));
    first_gate.release();
    live.settle();
    assert!(!live.showing("Request created"), "{}", live.tree.text_of(0));
    assert!(!live.showing(&first_key), "{}", live.tree.text_of(0));
    assert!(!live.showing("(version 1)"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Creating…"), "{}", live.tree.text_of(0));
    assert!(second_keys.lock().expect("create keys").is_empty());
    assert_eq!(first_keys.lock().expect("create keys").len(), 1);
    live.fill_request("Second session request", "Second session question?");
    live.click_submit("Create Request");
    let second_held = second_keys.lock().expect("create keys").clone();
    assert_eq!(second_held.len(), 1);
    let second_key = second_held[0].clone();
    assert!(live.showing("Creating…"), "{}", live.tree.text_of(0));
    live.switch(2);
    assert!(live.showing("Create Request"), "{}", live.tree.text_of(0));
    assert_eq!(live.title_value().as_deref(), Some(""));
    second_gate.release();
    live.settle();
    assert!(
        !live.showing("Connection broke before an answer arrived."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Request created"), "{}", live.tree.text_of(0));
    assert!(!live.showing(&second_key), "{}", live.tree.text_of(0));
    assert!(third_keys.lock().expect("create keys").is_empty());
    assert_eq!(second_keys.lock().expect("create keys").len(), 1);
    live.fill_request("Third session request", "Third session question?");
    live.click_submit("Create Request");
    let third_held = third_keys.lock().expect("create keys").clone();
    assert_eq!(third_held.len(), 1);
    let third_key = third_held[0].clone();
    assert_ne!(third_key, first_key);
    assert_ne!(third_key, second_key);
    assert_eq!(first_keys.lock().expect("create keys").len(), 1);
    assert_eq!(second_keys.lock().expect("create keys").len(), 1);
    assert!(live.showing("Creating…"), "{}", live.tree.text_of(0));
    third_gate.release();
    live.settle();
    assert!(live.showing("Request created"), "{}", live.tree.text_of(0));
    assert!(live.showing(&third_key), "{}", live.tree.text_of(0));
    assert!(!live.showing(&first_key), "{}", live.tree.text_of(0));
    assert!(!live.showing(&second_key), "{}", live.tree.text_of(0));
}

struct TransLive {
    dom: VirtualDom,
    tree: Tree,
}

impl TransLive {
    fn start(fake: Fake) -> Self {
        install();
        let mut live = Self {
            dom: VirtualDom::new_with_props(request_record_root, props(fake, "r1")),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_button(&mut self, needle: &str) {
        let id = self.tree.button_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn choose_state(&mut self, value: &str) {
        let id = self.tree.select_id("Next state");
        self.send(
            "change",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            id,
        );
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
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

    fn open_transition(&mut self) {
        self.click_button("Change state…");
        self.choose_state("review");
        self.type_label("Reason", "Ready to review");
    }
}

#[test]
fn transition_pending_second_submit_reuses_held_intent() {
    let fake = draft_request();
    let keys = fake.trans_keys.clone();
    let gate = fake.trans_gate.clone();
    let mut live = TransLive::start(fake);
    assert!(live.showing("Review NDA"), "{}", live.tree.text_of(0));
    live.open_transition();
    assert!(
        live.showing("Record state change"),
        "{}",
        live.tree.text_of(0)
    );
    live.click_submit("Record state change");
    assert_eq!(keys.lock().expect("transition keys").len(), 1);
    assert!(live.showing("Recording…"), "{}", live.tree.text_of(0));
    assert!(
        live.tree.button_disabled("Recording…"),
        "pending transition submit must be disabled: {}",
        live.tree.text_of(0)
    );
    assert!(live.tree.button_disabled("Cancel"));
    assert!(live.tree.field_disabled("Reason"));
    live.click_submit("Recording…");
    assert_eq!(
        keys.lock().expect("transition keys").len(),
        1,
        "second activation while pending must not mint a second key"
    );
    gate.release();
    live.settle();
    assert_eq!(keys.lock().expect("transition keys").len(), 1);
    assert!(
        live.showing("State change recorded"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("is now review (version 5)"),
        "{}",
        live.tree.text_of(0)
    );
}

#[test]
fn transition_error_retry_only_when_retryable() {
    let mut denied_fake = draft_request();
    denied_fake.trans_error = Some(LegalError::Forbidden);
    denied_fake.trans_gate.release();
    let mut denied = TransLive::start(denied_fake);
    denied.open_transition();
    denied.click_submit("Record state change");
    assert!(
        denied.showing("does not include Legal"),
        "{}",
        denied.tree.text_of(0)
    );
    assert!(
        denied.showing("Refresh record"),
        "{}",
        denied.tree.text_of(0)
    );
    assert!(
        !denied.showing("Try again"),
        "non-retryable transition error must not offer retry: {}",
        denied.tree.text_of(0)
    );
    assert!(!denied.tree.button_disabled("Record state change"));
    let mut unknown_fake = draft_request();
    unknown_fake.trans_error = Some(LegalError::Unavailable(
        "Connection broke before an answer arrived.".to_owned(),
    ));
    unknown_fake.trans_gate.release();
    let mut unknown = TransLive::start(unknown_fake);
    unknown.open_transition();
    unknown.click_submit("Record state change");
    assert!(
        unknown.showing("Connection broke before an answer arrived."),
        "{}",
        unknown.tree.text_of(0)
    );
    assert!(
        unknown.showing("Try again"),
        "retryable transition error must offer retry: {}",
        unknown.tree.text_of(0)
    );
    assert!(
        unknown.tree.button_disabled("Record state change"),
        "uncertain transition submit must stay locked: {}",
        unknown.tree.text_of(0)
    );
    assert!(unknown.tree.button_disabled("Cancel"));
    assert!(unknown.tree.field_disabled("Reason"));
}

#[derive(Clone)]
struct MatterStore {
    posts: Arc<Mutex<Vec<(String, Vec<(String, String)>, String)>>>,
    gets: Arc<Mutex<Vec<String>>>,
    rows: Arc<Mutex<Vec<serde_json::Value>>>,
}

impl MatterStore {
    fn new() -> Self {
        Self {
            posts: Arc::new(Mutex::new(Vec::new())),
            gets: Arc::new(Mutex::new(Vec::new())),
            rows: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn posts(&self) -> Vec<(String, Vec<(String, String)>, String)> {
        self.posts.lock().expect("post log").clone()
    }

    fn gets(&self) -> Vec<String> {
        self.gets.lock().expect("get log").clone()
    }

    fn rows(&self) -> Vec<serde_json::Value> {
        self.rows.lock().expect("rows").clone()
    }
}

impl Transport for MatterStore {
    fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.gets.lock().expect("get log").push(url.to_owned());
        let rows = self.rows();
        if url.contains("/legal/records?") {
            let page = url
                .split("page=")
                .nth(1)
                .and_then(|tail| tail.split('&').next())
                .and_then(|digits| digits.parse::<i64>().ok())
                .unwrap_or(1);
            let total = rows.len() as i64;
            let body = serde_json::json!({
                "data": {"records": rows, "total": total, "page": page}
            })
            .to_string();
            return Ok(TransportResponse { status: 200, body });
        }
        let Some(tail) = url.rsplit("/legal/records/").next() else {
            return Err("matter store route".to_owned());
        };
        let id = tail.split('?').next().unwrap_or_default();
        if id.is_empty() || id.contains('/') {
            return Err("matter store route".to_owned());
        }
        let Some(row) = rows
            .iter()
            .find(|row| row.get("id").and_then(serde_json::Value::as_str) == Some(id))
            .cloned()
        else {
            let body = serde_json::json!({
                "error": {"code": "LEGAL_NOT_FOUND", "message": "record not found"}
            })
            .to_string();
            return Ok(TransportResponse { status: 404, body });
        };
        let body = serde_json::json!({
            "data": {"item": row, "can_edit": true, "can_hold": true}
        })
        .to_string();
        Ok(TransportResponse { status: 200, body })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.posts.lock().expect("post log").push((
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        let key = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.clone())
            .ok_or_else(|| "missing idempotency key".to_owned())?;
        let sent: serde_json::Value =
            serde_json::from_str(body).map_err(|error| error.to_string())?;
        let item = sent
            .get("item")
            .cloned()
            .ok_or_else(|| "missing item".to_owned())?;
        let text = |field: &str| {
            item.get(field)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let row = serde_json::json!({
            "id": key.clone(),
            "kind": text("kind"),
            "title": text("title"),
            "description": text("description"),
            "classification": text("classification"),
            "jurisdiction": text("jurisdiction"),
            "priority": text("priority"),
            "due_date": item.get("dueDate").cloned().unwrap_or(serde_json::Value::Null),
            "owner_id": text("ownerId"),
            "state": "active",
            "version": 1,
        });
        self.rows.lock().expect("rows").push(row);
        let body = serde_json::json!({"data": {"id": key, "version": 1}}).to_string();
        Ok(TransportResponse { status: 200, body })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("matter store patch route".to_owned())
    }
}

struct MatterLive {
    dom: VirtualDom,
    tree: Tree,
}

impl MatterLive {
    fn start(port: Arc<dyn LegalPort>) -> Self {
        install();
        let props = RootProps {
            port: Port(port),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            kind: "matter",
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(kind_create_root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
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

fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(&waker);
    let mut boxed = Box::pin(future);
    loop {
        match boxed.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[test]
fn kind_create_matter_create_then_v1_reread() {
    let store = MatterStore::new();
    let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), store.clone());
    let mut live = MatterLive::start(Arc::new(http));
    assert!(live.showing("Create Matter"), "{}", live.tree.text_of(0));
    assert!(live.showing("Parties"), "{}", live.tree.text_of(0));
    live.type_label("Title", "Labour dispute");
    live.type_label("Owner user ID", "u2");
    live.type_label("Parties", "Acme v Supplier");
    live.type_label("Exposure (minor currency units)", "125000");
    live.click_submit("Create Matter");
    assert!(live.showing("Matter created"), "{}", live.tree.text_of(0));
    assert!(live.showing("(version 1)"), "{}", live.tree.text_of(0));
    let posts = store.posts();
    assert_eq!(posts.len(), 1, "one create post");
    assert_eq!(
        posts[0].0,
        "http://127.0.0.1:4100/api/v1/holdings/acme/legal/records-write/commands"
    );
    let sent: serde_json::Value = serde_json::from_str(&posts[0].2).expect("sent body");
    assert_eq!(
        sent.get("action").and_then(serde_json::Value::as_str),
        Some("create")
    );
    let item = sent.get("item").expect("sent item");
    assert_eq!(
        item.get("kind").and_then(serde_json::Value::as_str),
        Some("matter")
    );
    assert_eq!(
        item.get("title").and_then(serde_json::Value::as_str),
        Some("Labour dispute")
    );
    assert_eq!(
        item.get("ownerId").and_then(serde_json::Value::as_str),
        Some("u2")
    );
    assert_eq!(
        item.get("classification")
            .and_then(serde_json::Value::as_str),
        Some("confidential")
    );
    assert_eq!(
        item.get("data")
            .and_then(|data| data.get("parties"))
            .and_then(serde_json::Value::as_str),
        Some("Acme v Supplier")
    );
    assert_eq!(
        item.get("data")
            .and_then(|data| data.get("exposure"))
            .and_then(serde_json::Value::as_i64),
        Some(125_000)
    );
    let rows = store.rows();
    assert_eq!(rows.len(), 1, "one persisted row");
    let id = rows[0]
        .get("id")
        .and_then(serde_json::Value::as_str)
        .expect("row id")
        .to_owned();
    assert_eq!(
        posts[0]
            .1
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.as_str()),
        Some(id.as_str())
    );
    assert!(live.showing(&id), "{}", live.tree.text_of(0));
    assert!(store.gets().is_empty(), "create alone reads nothing");
    let reader = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), store.clone());
    let facts = run(reader.facts_kind("matter", &id))
        .expect("independent facts read")
        .expect("facts row");
    assert_eq!(facts.id, id);
    assert_eq!(facts.version, 1);
    assert_eq!(facts.state, "active");
    let page = run(reader.list_kind("matter", 1)).expect("independent list read");
    assert_eq!(page.total, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, id);
    assert_eq!(page.items[0].kind, "matter");
    assert_eq!(page.items[0].title, "Labour dispute");
    assert_eq!(page.items[0].owner_id, "u2");
    assert_eq!(store.gets().len(), 2, "facts read plus list read");
}

struct LiveLease {
    authority: String,
    connect_ip: std::net::IpAddr,
    port: u16,
    host: String,
    headers: Vec<(String, String)>,
    slug: String,
}

pub struct LiveLegalTransport {
    authority: String,
    connect_ip: std::net::IpAddr,
    port: u16,
    host: String,
}

const LIVE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const LIVE_IO_TIMEOUT: Duration = Duration::from_secs(10);
const LIVE_MAX_HEAD: usize = 64 * 1024;
const LIVE_MAX_BODY: usize = 16 * 1024 * 1024;

fn live_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

fn live_visible(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
}

fn live_header_value(value: &str) -> bool {
    value.len() <= 8192 && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

fn live_lease() -> LiveLease {
    let path = std::env::var("ERPX_LEGAL_LEASE_FILE").unwrap_or_default();
    assert!(!path.is_empty(), "live legal lease file is not configured");
    let text = std::fs::read_to_string(&path).expect("live legal lease file is unreadable");
    let value: serde_json::Value =
        serde_json::from_str(&text).expect("live legal lease file is not valid JSON");
    let object = value
        .as_object()
        .expect("live legal lease must be a JSON object");
    let field = |key: &str| object.get(key).and_then(serde_json::Value::as_str);
    let base_url = field("base_url").expect("live legal lease base_url is missing");
    let rest = base_url
        .strip_prefix("http://")
        .expect("live legal lease base_url must be a loopback http origin");
    assert!(
        !rest.is_empty()
            && rest.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
            && !rest.contains('@')
            && !rest.contains('?')
            && !rest.contains('#')
            && !rest.contains('\\'),
        "live legal lease base_url is not a loopback http origin"
    );
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    assert!(
        !authority.is_empty() && !authority.contains('/'),
        "live legal lease base_url is not a loopback http origin"
    );
    let (connect_ip, port) = if let Some(plain) = authority.strip_prefix('[') {
        let (inside, tail) = plain
            .split_once(']')
            .expect("live legal lease base_url authority is malformed");
        assert!(
            inside == "::1",
            "live legal lease base_url host is not loopback"
        );
        let digits = tail
            .strip_prefix(':')
            .expect("live legal lease base_url port is missing");
        (std::net::Ipv6Addr::LOCALHOST.into(), live_port(digits))
    } else {
        let (host, digits) = authority
            .rsplit_once(':')
            .expect("live legal lease base_url port is missing");
        let ip = match host {
            "127.0.0.1" => std::net::IpAddr::from([127, 0, 0, 1]),
            "localhost" => std::net::IpAddr::from([127, 0, 0, 1]),
            _ => panic!("live legal lease base_url host is not loopback"),
        };
        (ip, live_port(digits))
    };
    let host = field("host").expect("live legal lease host is missing");
    assert!(
        live_visible(host, 253) && !host.contains('/'),
        "live legal lease host is invalid"
    );
    let slug = field("slug").expect("live legal lease slug is missing");
    assert!(
        live_visible(slug, 256) && !slug.contains('/') && !slug.contains('\\'),
        "live legal lease slug is invalid"
    );
    let cookie = field("cookie").unwrap_or_default();
    assert!(
        cookie.is_empty() || (live_header_value(cookie) && cookie.trim() == cookie),
        "live legal lease cookie is invalid"
    );
    let mut headers: Vec<(String, String)> = Vec::new();
    if let Some(map) = object.get("headers") {
        let map = map
            .as_object()
            .expect("live legal lease headers must be a JSON object");
        for (name, raw) in map {
            let header_value = raw
                .as_str()
                .expect("live legal lease header values must be strings");
            assert!(live_token(name), "live legal lease header name is invalid");
            assert!(
                live_header_value(header_value),
                "live legal lease header value is invalid"
            );
            if name.eq_ignore_ascii_case("host")
                || name.eq_ignore_ascii_case("content-length")
                || name.eq_ignore_ascii_case("connection")
                || name.eq_ignore_ascii_case("transfer-encoding")
                || (!cookie.is_empty() && name.eq_ignore_ascii_case("cookie"))
            {
                continue;
            }
            headers.push((name.clone(), header_value.to_owned()));
        }
    }
    if !cookie.is_empty() {
        headers.push(("cookie".to_owned(), cookie.to_owned()));
    }
    LiveLease {
        authority: authority.to_owned(),
        connect_ip,
        port,
        host: host.to_owned(),
        headers,
        slug: slug.to_owned(),
    }
}

fn live_port(digits: &str) -> u16 {
    assert!(
        !digits.is_empty() && digits.len() <= 5 && digits.bytes().all(|byte| byte.is_ascii_digit()),
        "live legal lease base_url port is invalid"
    );
    let port: u16 = digits
        .parse()
        .expect("live legal lease base_url port is invalid");
    assert!(port != 0, "live legal lease base_url port is invalid");
    port
}

fn live_slug() -> String {
    live_lease().slug
}

fn live_legal_port() -> HttpLegalPort<LiveLegalTransport> {
    let lease = live_lease();
    let transport = LiveLegalTransport {
        authority: lease.authority.clone(),
        connect_ip: lease.connect_ip,
        port: lease.port,
        host: lease.host.clone(),
    };
    let stamp = |name: &str| {
        lease
            .headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    };
    let context = erpx_client::Context::new(
        stamp("x-erpx-context-company").expect("live legal lease company stamp is missing"),
        stamp("x-erpx-context-assignment").expect("live legal lease assignment stamp is missing"),
        stamp("x-erpx-context-revision")
            .expect("live legal lease revision stamp is missing")
            .parse()
            .expect("live legal lease revision stamp is invalid"),
        stamp("x-erpx-context-assignment-version")
            .expect("live legal lease assignment version stamp is missing")
            .parse()
            .expect("live legal lease assignment version stamp is invalid"),
        None,
        None,
    )
    .expect("live legal lease context is invalid");
    HttpLegalPort::new(
        format!("http://{}", lease.authority),
        lease.slug.clone(),
        lease.headers.clone(),
        transport,
    )
    .with_context(context)
}

struct LiveReader {
    stream: TcpStream,
    buffer: Vec<u8>,
    offset: usize,
}

impl LiveReader {
    fn fill(&mut self) -> Result<bool, String> {
        if self.offset > 0 {
            self.buffer.drain(..self.offset);
            self.offset = 0;
        }
        let mut chunk = [0u8; 8192];
        let read = self
            .stream
            .read(&mut chunk)
            .map_err(|error| error.to_string())?;
        if read == 0 {
            return Ok(false);
        }
        self.buffer.extend_from_slice(&chunk[..read]);
        Ok(true)
    }

    fn head(&mut self) -> Result<(u16, Vec<(String, String)>), String> {
        loop {
            if let Some(end) = find_subslice(&self.buffer[self.offset..], b"\r\n\r\n") {
                let head_end = self.offset + end;
                let text = String::from_utf8(self.buffer[self.offset..head_end].to_vec())
                    .map_err(|error| error.to_string())?;
                self.offset = head_end + 4;
                let mut lines = text.split("\r\n");
                let status_line = lines.next().ok_or("malformed http reply")?;
                let status: u16 = status_line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|token| token.parse().ok())
                    .ok_or("malformed http status")?;
                let mut headers = Vec::new();
                for line in lines {
                    if let Some((name, value)) = line.split_once(':') {
                        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
                    }
                }
                return Ok((status, headers));
            }
            if self.buffer.len() - self.offset > LIVE_MAX_HEAD {
                return Err("http head too large".to_owned());
            }
            if !self.fill()? {
                return Err("malformed http reply".to_owned());
            }
        }
    }

    fn exact(&mut self, count: usize, out: &mut Vec<u8>) -> Result<(), String> {
        let mut remaining = count;
        while remaining > 0 {
            let available = self.buffer.len() - self.offset;
            if available == 0 {
                if !self.fill()? {
                    return Err("truncated http body".to_owned());
                }
                continue;
            }
            let take = available.min(remaining);
            out.extend_from_slice(&self.buffer[self.offset..self.offset + take]);
            self.offset += take;
            remaining -= take;
        }
        Ok(())
    }

    fn line(&mut self) -> Result<String, String> {
        loop {
            if let Some(end) = find_subslice(&self.buffer[self.offset..], b"\n") {
                let stop = self.offset + end + 1;
                let text = String::from_utf8(self.buffer[self.offset..stop].to_vec())
                    .map_err(|error| error.to_string())?;
                self.offset = stop;
                return Ok(text.trim_end_matches(['\r', '\n']).to_owned());
            }
            if self.buffer.len() - self.offset > LIVE_MAX_HEAD {
                return Err("http line too large".to_owned());
            }
            if !self.fill()? {
                return Err("truncated http body".to_owned());
            }
        }
    }

    fn body(&mut self, headers: &[(String, String)]) -> Result<Vec<u8>, String> {
        let chunked = headers.iter().any(|(name, value)| {
            name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked")
        });
        if chunked {
            return self.chunked_body();
        }
        if let Some((_, value)) = headers.iter().find(|(name, _)| name == "content-length") {
            let count: usize = value
                .trim()
                .parse()
                .map_err(|_| "malformed http length".to_owned())?;
            if count > LIVE_MAX_BODY {
                return Err("http body too large".to_owned());
            }
            let mut out = Vec::with_capacity(count);
            self.exact(count, &mut out)?;
            return Ok(out);
        }
        let mut out = Vec::new();
        loop {
            let available = self.buffer.len() - self.offset;
            if available > 0 {
                if out.len() + available > LIVE_MAX_BODY {
                    return Err("http body too large".to_owned());
                }
                out.extend_from_slice(&self.buffer[self.offset..]);
                self.offset = self.buffer.len();
            }
            if !self.fill()? {
                return Ok(out);
            }
        }
    }

    fn chunked_body(&mut self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            let size_line = self.line()?;
            let size_text = size_line.split(';').next().unwrap_or_default().trim();
            let size = usize::from_str_radix(size_text, 16)
                .map_err(|_| "malformed http chunk".to_owned())?;
            if size == 0 {
                loop {
                    if self.line()?.is_empty() {
                        return Ok(out);
                    }
                }
            }
            if out.len() + size > LIVE_MAX_BODY {
                return Err("http body too large".to_owned());
            }
            self.exact(size, &mut out)?;
            let ending = self.line()?;
            if !ending.is_empty() {
                return Err("malformed http chunk".to_owned());
            }
        }
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

impl LiveLegalTransport {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| "live legal url scheme rejected".to_owned())?;
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        if authority != self.authority
            || url.bytes().any(|byte| byte <= 0x20 || byte == 0x7f)
            || path.contains('#')
            || path.contains('\\')
        {
            return Err("live legal url rejected".to_owned());
        }
        let address = SocketAddr::new(self.connect_ip, self.port);
        let mut stream = TcpStream::connect_timeout(&address, LIVE_CONNECT_TIMEOUT)
            .map_err(|error| error.to_string())?;
        stream
            .set_read_timeout(Some(LIVE_IO_TIMEOUT))
            .map_err(|error| error.to_string())?;
        stream
            .set_write_timeout(Some(LIVE_IO_TIMEOUT))
            .map_err(|error| error.to_string())?;
        let mut request: Vec<u8> =
            format!("{method} {path} HTTP/1.1\r\nhost: {}\r\n", self.host).into_bytes();
        for (name, value) in headers {
            if name.eq_ignore_ascii_case("host") {
                continue;
            }
            if name.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                return Err("live legal header rejected".to_owned());
            }
            request.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        request.extend_from_slice(b"connection: close\r\n");
        if let Some(body) = body {
            request.extend_from_slice(format!("content-length: {}\r\n", body.len()).as_bytes());
        }
        request.extend_from_slice(b"\r\n");
        if let Some(body) = body {
            request.extend_from_slice(body.as_bytes());
        }
        stream
            .write_all(&request)
            .map_err(|error| error.to_string())?;
        let mut reader = LiveReader {
            stream,
            buffer: Vec::new(),
            offset: 0,
        };
        let (status, response_headers) = reader.head()?;
        let bytes = reader.body(&response_headers)?;
        let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
        Ok(TransportResponse { status, body: text })
    }
}

impl Transport for LiveLegalTransport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

struct ThailandLive {
    dom: VirtualDom,
    tree: Tree,
}

impl ThailandLive {
    fn start() -> Self {
        install();
        let props = RootProps {
            port: Port(Arc::new(live_legal_port())),
            holding_slug: live_slug(),
            id: String::new(),
            kind: "obligation",
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(thailand_list_root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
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

    fn wait_for(&mut self, needle: &str) -> bool {
        for _ in 0..120 {
            self.settle();
            if self.showing(needle) {
                return true;
            }
        }
        false
    }
}

fn run_thailand_live<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::future::Future as _;
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(&waker);
    let mut boxed = Box::pin(future);
    loop {
        match boxed.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn thailand_live_ids(text: &str) -> Vec<String> {
    let after_import = text.split("Imported ").nth(1).expect("imported line");
    let stated: usize = after_import
        .split_whitespace()
        .next()
        .expect("imported count")
        .parse()
        .expect("imported count number");
    let joined = after_import
        .split("Thailand drafts: ")
        .nth(1)
        .expect("imported ids");
    let joined = joined
        .split("Verified on re-read")
        .next()
        .expect("imported ids end");
    let ids: Vec<String> = joined
        .split(", ")
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
        .collect();
    assert_eq!(ids.len(), stated, "imported ids in {text:?}");
    ids
}

#[test]
#[ignore = "requires the lease578 seeded legal lease through ERPX_LEGAL_LEASE_FILE"]
fn thailand_list_live_preview_commit_relist_counts_match() {
    let owner = "fixture-a";
    let preview_port = live_legal_port();
    let direct =
        run_thailand_live(preview_port.preview_thailand(owner)).expect("live thailand preview");
    let preview_rows = direct
        .rows
        .as_array()
        .map(Vec::len)
        .expect("direct preview rows");
    assert_eq!(direct.count as usize, preview_rows, "direct preview count");
    assert!(
        direct.errors.is_empty(),
        "direct preview errors: {:?}",
        direct.errors
    );
    assert_eq!(direct.digest.len(), 64, "direct preview digest");
    let expected_rule = direct
        .rows
        .as_array()
        .expect("direct preview row array")
        .iter()
        .filter(|row| row.get("kind").and_then(|value| value.as_str()) == Some("rule"))
        .count();
    let expected_template = direct
        .rows
        .as_array()
        .expect("direct preview row array")
        .iter()
        .filter(|row| row.get("kind").and_then(|value| value.as_str()) == Some("template"))
        .count();
    assert_eq!(expected_rule + expected_template, preview_rows);
    let mut live = ThailandLive::start();
    assert!(
        live.showing("Thailand legal resources"),
        "{}",
        live.tree.text_of(0)
    );
    live.type_label("Reviewer responsible for these Thailand drafts", owner);
    live.click_submit("Preview Thailand drafts");
    let ready = format!(
        "{preview_rows} drafts ready · 0 errors · {} rows checked",
        direct.count
    );
    assert!(
        live.wait_for(&ready),
        "missing {ready:?} in {}",
        live.tree.text_of(0)
    );
    live.click_submit("Import reviewed Thailand drafts");
    let verified =
        format!("Verified on re-read: {preview_rows} of {preview_rows} Thailand drafts.");
    assert!(
        live.wait_for(&verified),
        "missing {verified:?} in {}",
        live.tree.text_of(0)
    );
    assert!(
        !live.showing("Open the Rules and Templates lists"),
        "{}",
        live.tree.text_of(0)
    );
    let text = live.tree.text_of(0);
    let ids = thailand_live_ids(&text);
    assert_eq!(ids.len(), preview_rows, "committed ids in {text:?}");
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "committed ids unique in {text:?}");
    let reread_port = live_legal_port();
    let found_count =
        run_thailand_live(reread_port.relist_thailand(&ids)).expect("live thailand relist");
    assert_eq!(found_count, preview_rows, "independent relist count");
    let mut found: Vec<(String, String, String, String)> = Vec::new();
    for kind in ["rule", "template"] {
        let mut page = 1i64;
        let mut seen: Vec<String> = Vec::new();
        loop {
            let listed =
                run_thailand_live(reread_port.list_kind(kind, page)).expect("live thailand list");
            let more = listed.has_more;
            let echoed = listed.page;
            let fresh = listed
                .items
                .iter()
                .filter(|item| !seen.contains(&item.id))
                .count();
            for item in &listed.items {
                if !seen.contains(&item.id) {
                    seen.push(item.id.clone());
                }
                if ids.contains(&item.id) {
                    found.push((
                        item.id.clone(),
                        item.kind.clone(),
                        item.state.clone(),
                        item.owner_id.clone(),
                    ));
                }
            }
            if !more || echoed != page || fresh == 0 || page >= 20 {
                break;
            }
            page += 1;
        }
    }
    assert_eq!(found.len(), preview_rows, "independent list found rows");
    assert_eq!(
        found.iter().filter(|row| row.1 == "rule").count(),
        expected_rule,
        "independent rule drafts"
    );
    assert_eq!(
        found.iter().filter(|row| row.1 == "template").count(),
        expected_template,
        "independent template drafts"
    );
    assert!(
        found.iter().all(|row| row.2 == "draft" && row.3 == owner),
        "found drafts must persist as draft rows owned by {owner}: {found:?}"
    );
}

#[test]
#[ignore = "requires the lease578 seeded legal lease through ERPX_LEGAL_LEASE_FILE"]
fn releases_list_live_lease_renders_seeded_rows() {
    let rendered = render(
        releases_list_root,
        RootProps {
            port: Port(Arc::new(live_legal_port())),
            holding_slug: live_slug(),
            id: String::new(),
            kind: "obligation",
        },
    );
    assert_has(&rendered, "Company release acceptance");
    assert_has(&rendered, "Refresh release status");
    assert!(
        rendered.has("Company release pending") || rendered.has("Company release accepted"),
        "missing release state line in texts {:?}",
        rendered.short_texts()
    );
    assert_has(&rendered, LEGAL_RELEASE_SCOPE);
    assert_has(&rendered, "Build");
    assert_has(&rendered, "Configuration revision");
    assert_has(&rendered, "Company setup");
    assert_has(&rendered, "Submitted by fixture-b");
    assert_has(&rendered, "reviewed by fixture-a");
    assert_has(&rendered, "Acceptance gates");
    for label in [
        "Scoped Legal UAT journeys, independent review and executed copies",
        "Named legal specialist accepts rules, templates, applicability and Company policy",
        "Current assignments, confidential membership and cross-Company denial",
        "Quarantine, scanner, OCR, provenance, private files and legal holds",
        "Company provider policy, citation evaluation, insufficient evidence and provider failure",
        "Lint, typecheck, migration upgrade and isolated production browser acceptance",
        "Jobs, email, off-machine restore (RPO 1h / RTO 4h), rollback and alerts",
    ] {
        assert_has(&rendered, label);
    }
    assert_has(&rendered, "legal.manage");
    assert_has(&rendered, "organization.manage");
    assert_has(&rendered, "Legal worker");
    assert_lacks(&rendered, "missing data envelope");
    assert_lacks(&rendered, "malformed release status");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "does not include Legal");
    assert_lacks(&rendered, "That record was not found.");
}

struct Matter578Live {
    dom: VirtualDom,
    tree: Tree,
}

impl Matter578Live {
    fn start(port: Arc<dyn LegalPort>, slug: String) -> Self {
        install();
        let props = RootProps {
            port: Port(port),
            holding_slug: slug,
            id: String::new(),
            kind: "matter",
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(kind_create_root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut idle = 0;
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            idle = if done { idle + 1 } else { 0 };
            if idle == 3 {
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

    fn click_submit(&mut self, needle: &str) {
        let id = self.tree.submit_id(needle);
        self.send("click", Box::new(Click), id);
    }

    fn type_label(&mut self, label: &str, value: &str) {
        let id = self.tree.field_id(label);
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

fn run_live_matter578<T>(future: impl std::future::Future<Output = T>) -> T {
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(&waker);
    let mut boxed = Box::pin(future);
    loop {
        match boxed.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn live_matter578_id(text: &str) -> String {
    text.split_whitespace()
        .find(|token| token.starts_with("erpx-v1-"))
        .expect("created matter id")
        .to_owned()
}

#[test]
#[ignore]
fn kind_create_matter_live_lease_create_then_v1_reread() {
    let slug = live_slug();
    assert!(!slug.is_empty(), "live matter slug required");
    let mut live = Matter578Live::start(Arc::new(live_legal_port()), slug);
    assert!(live.showing("Create Matter"), "{}", live.tree.text_of(0));
    assert!(live.showing("Parties"), "{}", live.tree.text_of(0));
    live.type_label("Title", "Labour dispute");
    live.type_label("Owner user ID", "fixture-a");
    live.type_label("Due date", "2027-01-31");
    live.type_label("Parties", "Acme v Supplier");
    live.type_label("Exposure (minor currency units)", "125000");
    live.click_submit("Create Matter");
    assert!(live.showing("Matter created"), "{}", live.tree.text_of(0));
    assert!(live.showing("(version 1)"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("does not include Legal"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        !live.showing("Complete the required fields"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    let id = live_matter578_id(&live.tree.text_of(0));
    assert_eq!(id.len(), 72, "created matter id shape");
    let reader = live_legal_port();
    let facts = run_live_matter578(reader.facts_kind("matter", &id))
        .expect("independent facts read")
        .expect("facts row");
    assert_eq!(facts.id, id);
    assert_eq!(facts.version, 1);
    assert_eq!(facts.state, "draft");
    assert!(facts.can_edit, "maker can edit the fresh matter");
    let detail = run_live_matter578(reader.get_kind("matter", &id))
        .expect("independent detail read")
        .expect("detail row");
    assert_eq!(detail.record.id, id);
    assert_eq!(detail.record.kind, "matter");
    assert_eq!(detail.record.title, "Labour dispute");
    assert_eq!(detail.record.description, "");
    assert_eq!(detail.record.classification, "confidential");
    assert_eq!(detail.record.jurisdiction, "Thailand");
    assert_eq!(detail.record.priority, "normal");
    assert_eq!(detail.record.due_date, "2027-01-31");
    assert_eq!(detail.record.owner_id, "fixture-a");
    assert_eq!(detail.record.state, "draft");
    assert_eq!(detail.doc_count, 0);
    let mut found = None;
    for page in 1..=10 {
        let page_data =
            run_live_matter578(reader.list_kind("matter", page)).expect("independent list read");
        if let Some(record) = page_data.items.iter().find(|record| record.id == id) {
            found = Some(record.clone());
            break;
        }
        if !page_data.has_more {
            break;
        }
    }
    let listed = found.expect("listed matter row");
    assert_eq!(listed.kind, "matter");
    assert_eq!(listed.title, "Labour dispute");
    assert_eq!(listed.owner_id, "fixture-a");
    assert_eq!(listed.classification, "confidential");
    assert_eq!(listed.jurisdiction, "Thailand");
    assert_eq!(listed.priority, "normal");
    assert_eq!(listed.due_date, "2027-01-31");
    assert_eq!(listed.state, "draft");
}
