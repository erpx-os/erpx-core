use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_legal_product_ui::port::{
    Fut, KnowledgeResult, LawApplicability, LawCheck, LawCorpus, LawImpact, LawRevision,
    LawSource, LegalCitation, LegalDetail, LegalError, LegalKnowledgeSource, LegalPort,
    LegalRecord, LegalReports, RecordPage, ReleaseGate, ReleaseInputs, ReleaseStatus,
    ReleaseSubmission, ReportAccess, ReportCost, ReportInvitation, ReportJob, ReportRegister,
    ReportUpcoming, ReportWorkflow, ReportWorkflowRow, RuntimeHealth, RuntimeTask,
};
use erpx_legal_product_ui::screens::{
    CitationList, CitationRecord, ContractList, ContractRecord, DeadlineList, KindCreate,
    KindList, KindRecord, KnowledgeList, LawsList, LegalHome, MatterList, MatterRecord, MineList,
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

#[derive(Clone)]
struct Fake {
    records: Vec<LegalRecord>,
    sources: Vec<LegalKnowledgeSource>,
    laws: LawCorpus,
    reports: LegalReports,
    release: ReleaseStatus,
    health: RuntimeHealth,
    fail: Option<LegalError>,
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
