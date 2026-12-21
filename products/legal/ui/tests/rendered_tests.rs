use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{
    AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId,
};
use dioxus::prelude::*;
use erpx_legal_product_ui::port::{
    CreateReceipt, Fut, KnowledgeResult, LawApplicability, LawCheck, LawCorpus, LawImpact,
    LawRevision, LawSource, LegalCitation, LegalCreate, LegalDetail, LegalError,
    LegalKnowledgeSource, LegalPort, LegalRecord, LegalReports, RecordPage, ReleaseGate,
    ReleaseInputs, ReleaseStatus,
    ReleaseSubmission, ReportAccess, ReportCost, ReportInvitation, ReportJob, ReportRegister,
    ReportUpcoming, ReportWorkflow, ReportWorkflowRow, RuntimeHealth, RuntimeTask,
};
use erpx_legal_product_ui::screens::{
    CitationList, CitationRecord, ComplianceSectionRecord, ContractList, ContractRecord, DeadlineList,
    KindCreate, KindList, KindRecord, KnowledgeList, LawsList, LegalHome, MatterList, MatterRecord, MineList,
    ReleasesList, ReportsList, RequestList, RequestRecord, ThailandList,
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

fn kind_list_root(props: RootProps) -> Element {
    KindList(props.port.0, props.holding_slug, props.kind)
}

fn kind_record_root(props: RootProps) -> Element {
    KindRecord(props.port.0, props.holding_slug, props.kind, props.id)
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

fn section_props(fake: Fake, id: &str, section: &str) -> SectionProps {
    SectionProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    }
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

fn failing_compliance(error: LegalError) -> Fake {
    let mut fake = fake_with_compliance();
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
    create_keys: Arc<Mutex<Vec<String>>>,
    create_gate: Arc<CreateGate>,
    create_unknown: Arc<AtomicBool>,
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
            create_keys: Arc::new(Mutex::new(Vec::new())),
            create_gate: Arc::new(CreateGate::new()),
            create_unknown: Arc::new(AtomicBool::new(false)),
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
            create_keys: Arc::new(Mutex::new(Vec::new())),
            create_gate: Arc::new(CreateGate::new()),
            create_unknown: Arc::new(AtomicBool::new(false)),
        }
    }

    fn failing(error: LegalError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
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
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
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
    assert_lacks(&rendered, "MSA Acme");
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
fn citation_list_renders_lookup_form() {
    let rendered = render(citation_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Citations");
    assert_has(&rendered, "Open a reviewed passage or a law source");
    assert_has(&rendered, "Open citation");
    assert_lacks(&rendered, "Reviewed passage text");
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
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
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
        for _ in 0..48 {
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
        for _ in 0..48 {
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
