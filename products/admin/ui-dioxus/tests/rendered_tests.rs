use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_admin_product_ui::port::{
    Access, AccountInvitation, AdminError, AdminPort, Agent, AgentVersion, Assignment,
    BillingAccount, BillingAudit,
    BillingCost, BillingEnrollment, BillingInvoice, BillingJob, BillingPeriod, BillingPlan,
    BillingWorkspace, BrandActive, BrandCategory, BrandDraft, BrandEvent, BrandIdentity,
    BrandLock, BrandMedia, BrandVersion, BrandWorkspace, EvidenceWorkspace, Fut,
    GovernanceWorkspace, IamAssignment, IamRole, IamWorkspace, Invocation, OperationsWorkspace,
    PlatformDeadLetterRow, PlatformHoldingOp, PlatformProvisionRow, PlatformSlot, Pool,
    ReadinessEvidenceEntry, ReadinessEvidenceFile, ReadinessGate, ReadinessInputs,
    ReadinessRelease, ReadinessScope, ReadinessWorkspace, RecordDetail,
    RecordKind, Session, TechnologyApplication, TechnologyOperation, TechnologyWorkspace,
};
use erpx_admin_product_ui::screens::{
    AgentRecord, AssignmentRecord, BillingCostRecord, BillingStatementRecord,
    BillingWorkspaceScreen, BrandDraftRecord, BrandVersionRecord, BrandWorkspaceScreen,
    EvidenceWorkspaceScreen, GovernanceWorkspaceScreen, IamAssignmentRecord, IamWorkspaceScreen,
    InvocationRecord, OperationsWorkspaceScreen, PoolRecord, ReadinessWorkspaceScreen,
    SessionRecord,
    TechnologyWorkspaceScreen, VersionRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn AdminPort>);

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
}

fn invocation_root(props: RootProps) -> Element {
    InvocationRecord(props.port.0, props.holding_slug, props.id)
}

fn session_root(props: RootProps) -> Element {
    SessionRecord(props.port.0, props.holding_slug, props.id)
}

fn evidence_root(props: RootProps) -> Element {
    EvidenceWorkspaceScreen(props.port.0, props.holding_slug)
}

fn pool_root(props: RootProps) -> Element {
    PoolRecord(props.port.0, props.holding_slug, props.id)
}

fn assignment_root(props: RootProps) -> Element {
    AssignmentRecord(props.port.0, props.holding_slug, props.id)
}

fn version_root(props: RootProps) -> Element {
    VersionRecord(props.port.0, props.holding_slug, props.id)
}

fn agent_root(props: RootProps) -> Element {
    AgentRecord(props.port.0, props.holding_slug, props.id)
}

fn governance_root(props: RootProps) -> Element {
    GovernanceWorkspaceScreen(props.port.0, props.holding_slug)
}

fn iam_assignment_root(props: RootProps) -> Element {
    IamAssignmentRecord(props.port.0, props.holding_slug, props.id)
}

fn iam_workspace_root(props: RootProps) -> Element {
    IamWorkspaceScreen(props.port.0, props.holding_slug)
}

fn technology_root(props: RootProps) -> Element {
    TechnologyWorkspaceScreen(props.port.0, props.holding_slug)
}

fn brand_workspace_root(props: RootProps) -> Element {
    BrandWorkspaceScreen(props.port.0, props.holding_slug)
}

fn brand_draft_root(props: RootProps) -> Element {
    BrandDraftRecord(props.port.0, props.holding_slug, props.id)
}

fn brand_version_root(props: RootProps) -> Element {
    BrandVersionRecord(props.port.0, props.holding_slug, props.id)
}

fn billing_workspace_root(props: RootProps) -> Element {
    BillingWorkspaceScreen(props.port.0, props.holding_slug)
}

fn billing_cost_root(props: RootProps) -> Element {
    BillingCostRecord(props.port.0, props.holding_slug, props.id)
}

fn billing_statement_root(props: RootProps) -> Element {
    BillingStatementRecord(props.port.0, props.holding_slug, props.id)
}

fn readiness_root(props: RootProps) -> Element {
    ReadinessWorkspaceScreen(props.port.0, props.holding_slug)
}

fn operations_root(props: RootProps) -> Element {
    OperationsWorkspaceScreen(props.port.0, props.holding_slug)
}

fn sample_operations_workspace() -> OperationsWorkspace {
    OperationsWorkspace {
        actor_role: "platform_admin".into(),
        generated_at: 1730003000000,
        provision_rows: vec![PlatformProvisionRow {
            id: "prov-1".into(),
            holding_id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "active".into(),
            version: 2,
            error: None,
        }],
        slots: vec![PlatformSlot {
            id: "h005".into(),
            write_binding: "H005_DB".into(),
            read_binding: "H005_READ_DB".into(),
            files_binding: "H005_FILES".into(),
            beta: false,
            internal: false,
        }],
        holdings: vec![PlatformHoldingOp {
            id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "attention".into(),
            pending_events: 2,
            dead_letter_events: 1,
            claimed_events: 0,
            error: None,
            dead_letters: vec![PlatformDeadLetterRow {
                id: "evt-1".into(),
                event_type: "job.retry".into(),
                aggregate_id: "agg-1".into(),
                aggregate_version: 3,
                attempts: 4,
                last_error: Some("boom".into()),
            }],
            migration_track: "holding-write".into(),
            migration_applied: 7,
            migration_pending: Vec::new(),
            migration_latest: Some("0007_x".into()),
            migration_error: None,
        }],
        total_holdings: 1,
        total_pending: 2,
        total_dead: 1,
        total_claimed: 0,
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
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn sample_invocation() -> Invocation {
    Invocation {
        id: "ai-1".into(),
        session_id: "s-1".into(),
        turn_id: "t-1".into(),
        company_id: "co1".into(),
        user_id: "u1".into(),
        agent_version_id: Some("v1".into()),
        question_digest: DIGEST.into(),
        sources_digest: DIGEST.into(),
        outcome: "succeeded".into(),
        input_tokens: Some(120),
        output_tokens: Some(45),
        error: None,
        created_at: 1730000000000,
    }
}

fn sample_session() -> Session {
    Session {
        id: "s-1".into(),
        company_id: "co1".into(),
        user_id: "u1".into(),
        assignment_id: "asg1".into(),
        conversation_key: "conv-1".into(),
        generation: 2,
        created_at: 1730000000000,
        status: "active".into(),
        expires_at: 1730003600000,
        legal_hold: false,
        hold_reason: None,
        version: 3,
        last_used_at: 1730001000000,
        updated_at: 1730001000000,
        effective_status: "active".into(),
    }
}

fn sample_pool() -> Pool {
    Pool {
        id: "pool-1".into(),
        company_id: "co1".into(),
        name: "Support agents".into(),
        status: "active".into(),
        created_by: "u1".into(),
        version: 2,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "asg-1".into(),
        company_id: "co1".into(),
        agent_version_id: "ver-1".into(),
        version_number: 3,
        agent_name: "Desk assistant".into(),
        pool_id: None,
        user_id: Some("u1".into()),
        scope_path: "/finance/invoices".into(),
        status: "active".into(),
        created_by: "u1".into(),
        revoked_by: None,
        version: 1,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_version() -> AgentVersion {
    AgentVersion {
        id: "ver-1".into(),
        agent_id: "agent-1".into(),
        agent_name: "Desk assistant".into(),
        version_number: 3,
        status: "approved".into(),
        created_by: "u1".into(),
        reviewed_by: Some("u2".into()),
        version: 2,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_agent() -> Agent {
    Agent {
        id: "agent-1".into(),
        company_id: "co1".into(),
        name: "Desk assistant".into(),
        purpose: "Answer invoice questions".into(),
        status: "draft".into(),
        created_by: "u1".into(),
        reviewed_by: None,
        version: 1,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_evidence() -> EvidenceWorkspace {
    EvidenceWorkspace {
        now: 1730002000000,
        invocations: vec![sample_invocation()],
        sessions: vec![sample_session()],
    }
}

fn sample_iam_assignment() -> IamAssignment {
    IamAssignment {
        id: "iam-asg-1".into(),
        user_id: "u-target".into(),
        role: "employee".into(),
        company_id: "co1".into(),
        branch_id: None,
        valid_from: 1730000000000,
        valid_until: 1730003600000,
        revoked_at: None,
        version: 1,
        scope_kind: "branch".into(),
        scope_node_id: Some("branch-9".into()),
        source: "manual".into(),
        active: true,
    }
}

fn sample_iam_workspace() -> IamWorkspace {
    IamWorkspace {
        assignments: vec![sample_iam_assignment()],
        roles: vec![IamRole {
            id: "employee".into(),
            name: "Employee".into(),
            status: "active".into(),
            revision: 3,
        }],
        evaluated_at: 1730002000000,
        current_assignment_id: "asg-admin".into(),
        current_user_id: "admin-1".into(),
        scope_kind: "holding".into(),
        scope_node_id: None,
    }
}

fn sample_technology_application() -> TechnologyApplication {
    TechnologyApplication {
        id: "app-1".into(),
        company_id: "co1".into(),
        person_id: "person-1".into(),
        engagement_id: "eng-1".into(),
        position_id: Some("pos-1".into()),
        package_id: "pkg-standard".into(),
        package_revision: 2,
        source_kind: "position".into(),
        valid_from: 1730000000000,
        valid_until: 1733000000000,
        ended_at: None,
        created_at: 1730000000000,
        active: true,
    }
}

fn sample_technology_operation() -> TechnologyOperation {
    TechnologyOperation {
        id: "op-1".into(),
        status: "retry".into(),
        version: 2,
        last_error: Some("FRESH_MFA_REQUIRED".into()),
        created_at: 1730001000000,
        reviews_pending: 1,
    }
}

fn sample_technology_workspace() -> TechnologyWorkspace {
    TechnologyWorkspace {
        applications: vec![sample_technology_application()],
        operations: vec![sample_technology_operation()],
    }
}

fn sample_governance() -> GovernanceWorkspace {
    GovernanceWorkspace {
        agents: vec![sample_agent()],
        pools: vec![sample_pool()],
        assignments: vec![sample_assignment()],
        versions: vec![sample_version()],
    }
}

fn sample_brand_identity(short: &str) -> BrandIdentity {
    BrandIdentity {
        short_name: short.to_owned(),
        tagline: "Approved goods".to_owned(),
        accent_color: "#224488".to_owned(),
        logo_publication_id: None,
    }
}

fn sample_brand_draft() -> BrandDraft {
    BrandDraft {
        id: "bd-1".to_owned(),
        company_id: "co1".to_owned(),
        based_revision: 2,
        identity: BrandIdentity {
            tagline: "Draft tagline".to_owned(),
            accent_color: "#112233".to_owned(),
            logo_publication_id: Some("logo-1".to_owned()),
            ..sample_brand_identity("Acme New")
        },
        status: "draft".to_owned(),
        version: 3,
        created_by: "u2".to_owned(),
        updated_by: "u3".to_owned(),
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_brand_version() -> BrandVersion {
    BrandVersion {
        id: "bv-1".to_owned(),
        company_id: "co1".to_owned(),
        revision: 1,
        identity: sample_brand_identity("Acme"),
        draft_id: "bd-0".to_owned(),
        draft_version: 2,
        created_by: "u2".to_owned(),
        published_by: "u9".to_owned(),
        published_at: 1720000000000,
    }
}

fn sample_brand_workspace() -> BrandWorkspace {
    let active_identity = sample_brand_identity("Acme Two");
    BrandWorkspace {
        drafts: vec![sample_brand_draft()],
        versions: vec![
            BrandVersion {
                id: "bv-2".to_owned(),
                revision: 2,
                identity: active_identity.clone(),
                draft_id: "bd-9".to_owned(),
                draft_version: 3,
                published_at: 1730002000000,
                ..sample_brand_version()
            },
            sample_brand_version(),
        ],
        locks: vec![
            BrandLock {
                company_id: "co1".to_owned(),
                category: BrandCategory::Identity,
                locked: true,
                version: 2,
                updated_by: "owner-1".to_owned(),
                reason: "Protect the approved identity".to_owned(),
                updated_at: 1730000500000,
            },
            BrandLock {
                company_id: "co1".to_owned(),
                category: BrandCategory::Visual,
                locked: false,
                version: 1,
                updated_by: "owner-1".to_owned(),
                reason: "Keep the visual category open".to_owned(),
                updated_at: 1730000500000,
            },
        ],
        history: vec![BrandEvent {
            id: "ev-1".to_owned(),
            company_id: "co1".to_owned(),
            record_id: "bd-1".to_owned(),
            action: "brand.identity.save".to_owned(),
            version: 3,
            actor_id: "u2".to_owned(),
            reason: "Saved the reviewed draft".to_owned(),
            created_at: 1730001000000,
        }],
        active: Some(BrandActive {
            id: "bv-2".to_owned(),
            company_id: "co1".to_owned(),
            revision: 2,
            identity: active_identity.clone(),
            draft_id: "bd-9".to_owned(),
            draft_version: 3,
            created_by: "u2".to_owned(),
            published_by: "u9".to_owned(),
            published_at: 1730002000000,
            active_version: 4,
        }),
        initial: active_identity,
        media: vec![
            BrandMedia {
                id: "logo-1".to_owned(),
                name: Some("Acme logo".to_owned()),
            },
            BrandMedia {
                id: "logo-2".to_owned(),
                name: None,
            },
        ],
        actor_id: "admin-1".to_owned(),
        can_manage: true,
        can_lock: true,
    }
}

fn sample_billing_workspace() -> BillingWorkspace {
    BillingWorkspace {
        now: 1733000000000,
        account: Some(BillingAccount {
            holding_id: "h001".into(),
            version: 7,
            customer_id: Some("cus_1".into()),
            payment_mode: "manual".into(),
            consent_at: Some(1730000000000),
            setup_state: Some("ready".into()),
            card_present: true,
        }),
        enrollment: Some(BillingEnrollment {
            id: "enr-1".into(),
            plan_id: "standard".into(),
            started_at: 1730000000000,
            ended_at: None,
            pending_plan: None,
            pending_end: false,
            effective_at: None,
        }),
        plans: vec![BillingPlan {
            id: "standard".into(),
            revision: 2,
            name: "Standard".into(),
            support_satang: 9900,
            effective_month: "2026-01".into(),
        }],
        periods: vec![BillingPeriod {
            id: "per-1".into(),
            month: "2026-11".into(),
            start_at: 1730000000000,
            end_at: 1733000000000,
            plan_id: "standard".into(),
            plan_revision: 2,
            support_satang: 9900,
            costs_complete: false,
            closed_at: None,
        }],
        costs: vec![
            BillingCost {
                id: "bc-1".into(),
                period_id: "per-1".into(),
                category: "hosting".into(),
                amount_satang: 12500,
                service_start: 1730000000000,
                service_end: 1731000000000,
                note: "November hosting".into(),
                simulated: false,
                evidence_id: Some("ev-1".into()),
                invoice_id: None,
                original_invoice_id: None,
            },
            BillingCost {
                id: "bc-2".into(),
                period_id: "per-1".into(),
                category: "adjustment".into(),
                amount_satang: -500,
                service_start: 1730000000000,
                service_end: 1731000000000,
                note: "Hosting correction".into(),
                simulated: true,
                evidence_id: None,
                invoice_id: Some("inv-1".into()),
                original_invoice_id: Some("inv-1".into()),
            },
        ],
        invoices: vec![BillingInvoice {
            id: "inv-1".into(),
            period_id: "per-1".into(),
            kind: "main".into(),
            status: "open".into(),
            total_satang: 22400,
            line_count: 2,
            stripe_id: Some("in_1".into()),
            has_hosted_url: true,
            has_pdf_url: false,
            due_at: Some(1734000000000),
            payment_state: None,
            created_at: 1732000000000,
            original_invoice_id: None,
        }],
        audit: vec![BillingAudit {
            id: "au-1".into(),
            actor: "admin-1".into(),
            action: "cost".into(),
            reason: "Recorded November hosting".into(),
            created_at: 1731000000000,
        }],
        jobs: vec![BillingJob {
            id: "job-1".into(),
            state: "idle".into(),
            last_error: None,
        }],
        legacy: None,
        can_manage: true,
    }
}

fn sample_readiness_workspace() -> ReadinessWorkspace {
    let sha = "d".repeat(64);
    ReadinessWorkspace {
        state: "pending".into(),
        inputs: ReadinessInputs {
            scope_version: "legal-th-operations-v1".into(),
            software_version: "rel-1".into(),
            configuration_revision: 3,
            setup_version: 2,
            setup_accepted: true,
            establishment_count: 1,
            currency_compatible: true,
        },
        release: Some(ReadinessRelease {
            id: "rel-1".into(),
            version: 2,
            requested_by: "requester-1".into(),
            reason: "Submit the legal release for independent review".into(),
            scope_version: "legal-th-operations-v1".into(),
            software_version: "rel-1".into(),
            configuration_revision: 3,
            setup_version: 2,
            evidence_sha256: sha.clone(),
            evidence: ReadinessScope::Legal
                .criteria()
                .iter()
                .map(|(id, _)| ReadinessEvidenceEntry {
                    criterion_id: (*id).to_owned(),
                    summary: "Reviewed evidence for this criterion".into(),
                    files: vec![ReadinessEvidenceFile {
                        reference: format!("files/{id}.pdf"),
                        sha256: sha.clone(),
                    }],
                })
                .collect(),
            revoked_at: None,
            created_at: 1730000000000,
        }),
        gates: ReadinessScope::Legal
            .criteria()
            .iter()
            .map(|(id, permission)| ReadinessGate {
                id: (*id).to_owned(),
                label: format!("{id} label"),
                owner: "Legal owner".into(),
                permission: (*permission).to_owned(),
                state: "pending".into(),
                reviewer_id: None,
                reason: None,
                reviewed_at: None,
            })
            .collect(),
        blockers: vec!["Legal workflows: independent acceptance pending.".into()],
        can_submit: true,
        permissions: vec!["organization.manage".into(), "legal.manage".into()],
        current_user_id: Some("reviewer-1".into()),
    }
}

fn sample_invitations() -> Vec<AccountInvitation> {
    vec![
        AccountInvitation {
            id: "invite-1".into(),
            person_id: "person-1".into(),
            email: "person1@example.test".into(),
            status: "pending".into(),
            expires_at: 1730600000000,
            delivery_state: Some("failed".into()),
            attempts: Some(2),
            error: Some("SMTP_DOWN".into()),
            sent_at: Some(1730001000000),
        },
        AccountInvitation {
            id: "invite-2".into(),
            person_id: "person-2".into(),
            email: "person2@example.test".into(),
            status: "accepted".into(),
            expires_at: 1730600000000,
            delivery_state: None,
            attempts: None,
            error: None,
            sent_at: None,
        },
    ]
}

#[derive(Clone)]
struct Fake {
    evidence: Option<EvidenceWorkspace>,
    governance: Option<GovernanceWorkspace>,
    iam: Option<IamWorkspace>,
    invitations: Vec<AccountInvitation>,
    technology: Option<TechnologyWorkspace>,
    brand: Option<BrandWorkspace>,
    billing: Option<BillingWorkspace>,
    readiness: Option<ReadinessWorkspace>,
    operations: Option<OperationsWorkspace>,
    access: Access,
    fail: Option<AdminError>,
    pending: bool,
}

impl Fake {
    fn sample() -> Self {
        Self {
            evidence: Some(sample_evidence()),
            governance: Some(sample_governance()),
            iam: Some(sample_iam_workspace()),
            invitations: sample_invitations(),
            technology: Some(sample_technology_workspace()),
            brand: Some(sample_brand_workspace()),
            billing: Some(sample_billing_workspace()),
            readiness: Some(sample_readiness_workspace()),
            operations: Some(sample_operations_workspace()),
            access: Access {
                ai_read: true,
                iam_read: true,
                ai_manage: true,
                iam_manage: true,
                directory_apply: true,
                directory_manage: true,
                iam_roles_manage: true,
                iam_review: true,
                automation_cross_company_manage: false,
                modules: Vec::new(),
                scope_kind: None,
                deployment_edition: None,
                role: Some("admin".to_owned()),
            },
            fail: None,
            pending: false,
        }
    }

    fn view_only() -> Self {
        let mut fake = Self::sample();
        fake.access = Access {
            ai_read: true,
            iam_read: true,
            ai_manage: false,
            iam_manage: false,
            directory_apply: false,
            directory_manage: false,
            iam_roles_manage: false,
            iam_review: false,
            automation_cross_company_manage: false,
            modules: Vec::new(),
            scope_kind: None,
            deployment_edition: None,
            role: Some("viewer".to_owned()),
        };
        fake
    }

    fn failing(error: AdminError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn empty() -> Self {
        Self {
            evidence: Some(EvidenceWorkspace {
                now: 1730002000000,
                invocations: Vec::new(),
                sessions: Vec::new(),
            }),
            governance: Some(GovernanceWorkspace {
                agents: Vec::new(),
                pools: Vec::new(),
                assignments: Vec::new(),
                versions: Vec::new(),
            }),
            iam: Some(IamWorkspace {
                assignments: Vec::new(),
                roles: Vec::new(),
                evaluated_at: 1730002000000,
                current_assignment_id: "asg-admin".into(),
                current_user_id: "admin-1".into(),
                scope_kind: "holding".into(),
                scope_node_id: None,
            }),
            invitations: Vec::new(),
            brand: Some(BrandWorkspace {
                drafts: Vec::new(),
                versions: Vec::new(),
                locks: Vec::new(),
                history: Vec::new(),
                active: None,
                initial: sample_brand_identity("Acme"),
                media: Vec::new(),
                actor_id: "admin-1".into(),
                can_manage: true,
                can_lock: true,
            }),
            billing: Some(BillingWorkspace {
                now: 1733000000000,
                account: None,
                enrollment: None,
                plans: Vec::new(),
                periods: Vec::new(),
                costs: Vec::new(),
                invoices: Vec::new(),
                audit: Vec::new(),
                jobs: Vec::new(),
                legacy: None,
                can_manage: true,
            }),
            technology: Some(TechnologyWorkspace {
                applications: Vec::new(),
                operations: Vec::new(),
            }),
            readiness: Some(sample_readiness_workspace()),
            operations: Some(OperationsWorkspace {
                actor_role: "platform_admin".into(),
                generated_at: 1,
                provision_rows: Vec::new(),
                slots: Vec::new(),
                holdings: Vec::new(),
                total_holdings: 0,
                total_pending: 0,
                total_dead: 0,
                total_claimed: 0,
            }),
            access: Access {
                ai_read: true,
                iam_read: true,
                ai_manage: true,
                iam_manage: true,
                directory_apply: true,
                directory_manage: true,
                iam_roles_manage: true,
                iam_review: true,
                automation_cross_company_manage: false,
                modules: Vec::new(),
                scope_kind: None,
                deployment_edition: None,
                role: Some("admin".to_owned()),
            },
            fail: None,
            pending: false,
        }
    }

    fn hanging() -> Self {
        let mut fake = Self::sample();
        fake.pending = true;
        fake
    }
}

impl AdminPort for Fake {
    fn get_record<'a>(&'a self, kind: RecordKind, id: &'a str) -> Fut<'a, Option<RecordDetail>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        if let Some(error) = &self.fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        let found = match kind {
            RecordKind::AgentInvocation => self
                .evidence
                .as_ref()
                .and_then(|page| page.invocations.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Invocation),
            RecordKind::AgentSession => self
                .evidence
                .as_ref()
                .and_then(|page| page.sessions.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Session),
            RecordKind::AgentPool => self
                .governance
                .as_ref()
                .and_then(|page| page.pools.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Pool),
            RecordKind::AgentAssignment => self
                .governance
                .as_ref()
                .and_then(|page| page.assignments.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Assignment),
            RecordKind::AgentVersion => self
                .governance
                .as_ref()
                .and_then(|page| page.versions.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Version),
            RecordKind::IamAssignment => self
                .iam
                .as_ref()
                .and_then(|page| page.assignments.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::IamAssignment),
            RecordKind::BrandDraft => self
                .brand
                .as_ref()
                .and_then(|page| page.drafts.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BrandDraft),
            RecordKind::BrandVersion => self
                .brand
                .as_ref()
                .and_then(|page| page.versions.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BrandVersion),
            RecordKind::BillingCost => self
                .billing
                .as_ref()
                .and_then(|page| page.costs.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BillingCost),
            RecordKind::BillingStatement => self
                .billing
                .as_ref()
                .and_then(|page| page.invoices.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BillingStatement),
            _ => None,
        };
        let supported = matches!(
            kind,
            RecordKind::AgentInvocation
                | RecordKind::AgentSession
                | RecordKind::AgentPool
                | RecordKind::AgentAssignment
                | RecordKind::AgentVersion
                | RecordKind::IamAssignment
                | RecordKind::BrandDraft
                | RecordKind::BrandVersion
                | RecordKind::BillingCost
                | RecordKind::BillingStatement
        );
        Box::pin(async move {
            if !supported {
                return Err(AdminError::Unavailable(format!(
                    "{} record read is not available in this workspace.",
                    kind.as_str()
                )));
            }
            Ok(found)
        })
    }

    fn get_evidence_workspace<'a>(&'a self) -> Fut<'a, EvidenceWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.evidence.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "agent evidence workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_governance_workspace<'a>(&'a self) -> Fut<'a, GovernanceWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.governance.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "agent governance workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_iam_workspace<'a>(&'a self) -> Fut<'a, IamWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.iam.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "iam assignment workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_account_invitations<'a>(&'a self) -> Fut<'a, Vec<AccountInvitation>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.invitations.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            Ok(found)
        })
    }

    fn get_technology_workspace<'a>(&'a self) -> Fut<'a, TechnologyWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.technology.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "technology workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_operations_workspace<'a>(&'a self) -> Fut<'a, OperationsWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.operations.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "platform operations are not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_readiness_workspace<'a>(&'a self) -> Fut<'a, ReadinessWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.readiness.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "business readiness is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let fail = self.fail.clone();
        let access = self.access.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
            }
        })
    }

    fn get_brand_workspace<'a>(&'a self) -> Fut<'a, BrandWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.brand.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "brand identity workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_billing_workspace<'a>(&'a self) -> Fut<'a, BillingWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.billing.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "billing workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }
}

#[test]
fn evidence_workspace_renders_invocations_and_sessions() {
    let rendered = render(evidence_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Agent evidence");
    assert_has(&rendered, "acme");
    assert_has(&rendered, "Invocations");
    assert_has(&rendered, "ai-1");
    assert_has(&rendered, "succeeded · v1");
    assert_has(&rendered, "165 tok");
    assert_has(&rendered, "Sessions");
    assert_has(&rendered, "s-1");
    assert_has(&rendered, "active · u1");
    assert!(rendered.tags.iter().any(|tag| tag == "li"));
}

#[test]
fn evidence_workspace_empty_shows_empty_states() {
    let rendered = render(evidence_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Agent evidence");
    assert_has(&rendered, "No invocations in this workspace.");
    assert_has(&rendered, "No sessions in this workspace.");
    assert_lacks(&rendered, "165 tok");
    assert_lacks(&rendered, "ai-1");
}

#[test]
fn evidence_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        evidence_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "165 tok");
    assert_lacks(&rendered, "Invocations");
}

#[test]
fn evidence_workspace_pending_shows_loading() {
    let rendered = render(evidence_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Agent evidence");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Invocations");
    assert_lacks(&rendered, "165 tok");
}

#[test]
fn invocation_record_renders_detail() {
    let rendered = render(invocation_root, props(Fake::sample(), "ai-1"));
    assert_has(&rendered, "Agent invocation");
    assert_has(&rendered, "Outcome");
    assert_has(&rendered, "succeeded");
    assert_has(&rendered, "Session");
    assert_has(&rendered, "s-1");
    assert_has(&rendered, "Turn");
    assert_has(&rendered, "t-1");
    assert_has(&rendered, "Agent version");
    assert_has(&rendered, "v1");
    assert_has(&rendered, "165 tok");
    assert!(rendered.tags.iter().any(|tag| tag == "dl"));
}

#[test]
fn invocation_record_not_found_shows_empty_state() {
    let rendered = render(invocation_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent invocation not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "165 tok");
}

#[test]
fn invocation_record_unauthorized_shows_sign_in() {
    let rendered = render(
        invocation_root,
        props(Fake::failing(AdminError::Unauthorized), "ai-1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "165 tok");
}

#[test]
fn session_record_renders_detail_and_actions() {
    let rendered = render(session_root, props(Fake::sample(), "s-1"));
    assert_has(&rendered, "Agent session");
    assert_has(&rendered, "Status");
    assert_has(&rendered, "active");
    assert_has(&rendered, "Conversation");
    assert_has(&rendered, "conv-1");
    assert_has(&rendered, "Generation");
    assert_has(&rendered, "Reason");
    assert_has(&rendered, "Place legal hold");
    assert_has(&rendered, "Release hold");
    assert_has(&rendered, "Expire session");
    assert_has(&rendered, "does not have a legal hold to release");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn session_record_view_only_shows_permission_note() {
    let rendered = render(session_root, props(Fake::view_only(), "s-1"));
    assert_has(&rendered, "Agent session");
    assert_has(&rendered, "conv-1");
    assert_has(&rendered, "Your role can view sessions but cannot change them");
    assert_has(&rendered, "Place legal hold");
}

#[test]
fn session_record_not_found_shows_empty_state() {
    let rendered = render(session_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent session not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Place legal hold");
}

#[test]
fn session_record_forbidden_shows_no_permission() {
    let rendered = render(
        session_root,
        props(Fake::failing(AdminError::Forbidden), "s-1"),
    );
    assert_has(&rendered, "No permission");
    assert_has(&rendered, "You don't have permission to do this in this workspace.");
    assert_lacks(&rendered, "Place legal hold");
}

#[test]
fn session_record_pending_shows_loading() {
    let rendered = render(session_root, props(Fake::hanging(), "s-1"));
    assert_has(&rendered, "Agent session");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Place legal hold");
}

#[test]
fn pool_record_renders_detail_and_actions() {
    let rendered = render(pool_root, props(Fake::sample(), "pool-1"));
    assert_has(&rendered, "Agent pool");
    assert_has(&rendered, "Support agents");
    assert_has(&rendered, "Status");
    assert_has(&rendered, "active");
    assert_has(&rendered, "Pool members");
    assert_has(&rendered, "Retire pool");
    assert_has(&rendered, "Replace members");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn pool_record_not_found_shows_empty_state() {
    let rendered = render(pool_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent pool not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Retire pool");
}

#[test]
fn assignment_record_renders_detail_and_revoke() {
    let rendered = render(assignment_root, props(Fake::sample(), "asg-1"));
    assert_has(&rendered, "Agent assignment");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "Scope");
    assert_has(&rendered, "/finance/invoices");
    assert_has(&rendered, "Revoke assignment");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn assignment_record_not_found_shows_empty_state() {
    let rendered = render(assignment_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent assignment not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Revoke assignment");
}

#[test]
fn version_record_renders_detail_and_actions() {
    let rendered = render(version_root, props(Fake::sample(), "ver-1"));
    assert_has(&rendered, "Agent version");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "v3");
    assert_has(&rendered, "approved");
    assert_has(&rendered, "Approve version");
    assert_has(&rendered, "Reject version");
    assert_has(&rendered, "Retire version");
    assert_has(&rendered, "Only a draft agent version can be approved.");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn version_record_not_found_shows_empty_state() {
    let rendered = render(version_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent version not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Approve version");
}

#[test]
fn agent_record_renders_detail_and_actions() {
    let rendered = render(agent_root, props(Fake::sample(), "agent-1"));
    assert_has(&rendered, "Agent");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "Answer invoice questions");
    assert_has(&rendered, "draft");
    assert_has(&rendered, "Approve agent");
    assert_has(&rendered, "Reject agent");
    assert_has(&rendered, "Retire agent");
    assert_has(&rendered, "Only an approved agent can be retired.");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn agent_record_not_found_shows_empty_state() {
    let rendered = render(agent_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Approve agent");
}

#[test]
fn governance_workspace_renders_lists_and_create_form() {
    let rendered = render(governance_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "Agents");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "draft · agent-1");
    assert_has(&rendered, "Agent pools");
    assert_has(&rendered, "Support agents");
    assert_has(&rendered, "active · pool-1");
    assert_has(&rendered, "Agent assignments");
    assert_has(&rendered, "active · /finance/invoices");
    assert_has(&rendered, "Agent versions");
    assert_has(&rendered, "approved · v3");
    assert_has(&rendered, "New agent");
    assert_has(&rendered, "Name");
    assert_has(&rendered, "Purpose");
    assert_has(&rendered, "Create agent");
    assert_has(&rendered, "New agent pool");
    assert_has(&rendered, "Pool name");
    assert_has(&rendered, "Member user ids");
    assert_has(&rendered, "Create pool");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn governance_workspace_empty_shows_empty_states() {
    let rendered = render(governance_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "No agents in this workspace.");
    assert_has(&rendered, "No agent pools in this workspace.");
    assert_has(&rendered, "No agent assignments in this workspace.");
    assert_has(&rendered, "No agent versions in this workspace.");
    assert_has(&rendered, "New agent");
    assert_lacks(&rendered, "Desk assistant");
}

#[test]
fn governance_workspace_view_only_shows_create_note() {
    let rendered = render(governance_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "Agent creation needs the ai.manage permission.");
    assert_has(&rendered, "Create agent");
    assert_has(&rendered, "Pool creation needs the ai.manage permission.");
    assert_has(&rendered, "Create pool");
}

#[test]
fn governance_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        governance_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "New agent");
    assert_lacks(&rendered, "Desk assistant");
}

#[test]
fn governance_workspace_pending_shows_loading() {
    let rendered = render(governance_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "New agent");
}

#[test]
fn iam_assignment_record_renders_detail_and_revoke() {
    let rendered = render(iam_assignment_root, props(Fake::sample(), "iam-asg-1"));
    assert_has(&rendered, "IAM assignment");
    assert_has(&rendered, "u-target");
    assert_has(&rendered, "employee");
    assert_has(&rendered, "branch · branch-9");
    assert_has(&rendered, "Revoke assignment");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn iam_assignment_record_view_only_shows_permission_note() {
    let rendered = render(iam_assignment_root, props(Fake::view_only(), "iam-asg-1"));
    assert_has(&rendered, "IAM assignment");
    assert_has(&rendered, "iam.manage permission");
    assert_has(&rendered, "Revoke assignment");
}

#[test]
fn iam_assignment_record_not_found_shows_empty_state() {
    let rendered = render(iam_assignment_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "IAM assignment not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Revoke assignment");
}

#[test]
fn iam_workspace_renders_assignments_and_roles() {
    let rendered = render(iam_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "IAM assignments");
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "employee");
    assert_has(&rendered, "active · u-target");
    assert_has(&rendered, "Roles");
    assert_has(&rendered, "Employee");
    assert_has(&rendered, "active · employee");
}

#[test]
fn iam_workspace_empty_shows_empty_states() {
    let rendered = render(iam_workspace_root, props(Fake::empty(), ""));
    assert_has(&rendered, "IAM assignments");
    assert_has(&rendered, "No IAM assignments in this workspace.");
    assert_has(&rendered, "No IAM roles in this workspace.");
    assert_has(&rendered, "No users in this workspace.");
    assert_has(&rendered, "Suspend user");
}

fn iam_platform_admin() -> Fake {
    let mut fake = Fake::sample();
    fake.access.role = Some("platform_admin".to_owned());
    fake
}

#[test]
fn iam_workspace_platform_admin_renders_user_access_form() {
    let rendered = render(iam_workspace_root, props(iam_platform_admin(), ""));
    assert_has(&rendered, "Users");
    assert_has(&rendered, "u-target");
    assert_has(&rendered, "1 assignment");
    assert_has(&rendered, "User ID");
    assert_has(&rendered, "Member version");
    assert_has(&rendered, "Suspend user");
    assert_has(&rendered, "Propose restore");
    assert_has(&rendered, "Revoke company sessions");
    assert_lacks(&rendered, "cannot change user access");
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn iam_workspace_shows_automation_boundary_denied_without_permission() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Cross-company automation");
    assert_has(&rendered, "automation.cross_company.manage");
    assert_has(&rendered, "Not effective");
    assert_has(&rendered, "is not effective for this role");
    assert_lacks(&rendered, "can manage automatic cross-company actions");
}

#[test]
fn iam_workspace_shows_automation_boundary_granted_with_permission_and_module() {
    let mut fake = Fake::sample();
    fake.access.automation_cross_company_manage = true;
    fake.access.modules = vec!["identity_access".to_owned()];
    fake.access.scope_kind = Some("holding".to_owned());
    fake.access.deployment_edition = Some("enterprise".to_owned());
    let rendered = render(iam_workspace_root, props(fake, ""));
    assert_has(&rendered, "Cross-company automation");
    assert_has(&rendered, "Effective");
    assert_has(&rendered, "Available");
    assert_has(&rendered, "holding");
    assert_has(&rendered, "can manage automatic cross-company actions");
    assert_lacks(&rendered, "is not effective for this role");
}

#[test]
fn iam_workspace_viewer_shows_user_access_note() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Users");
    assert_has(&rendered, "cannot change user access");
    assert_has(&rendered, "platform_admin role");
    assert_has(&rendered, "Suspend user");
    assert_has(&rendered, "Revoke company sessions");
}

#[test]
fn iam_workspace_renders_role_and_review_forms() {
    let rendered = render(iam_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Save role");
    assert_has(&rendered, "Role ID (blank for a new role)");
    assert_has(&rendered, "Role name");
    assert_has(&rendered, "Permissions (comma separated)");
    assert_has(&rendered, "Grantable permissions (comma separated)");
    assert_has(&rendered, "Scopes (holding, branch or department)");
    assert_has(&rendered, "Save role for review");
    assert_has(&rendered, "Decide review");
    assert_has(&rendered, "Review ID");
    assert_has(&rendered, "Approve review");
    assert_has(&rendered, "Reject review");
    assert_lacks(&rendered, "cannot save them");
    assert_lacks(&rendered, "cannot decide reviews");
}

#[test]
fn iam_workspace_viewer_shows_role_and_review_notes() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "iam.roles.manage");
    assert_has(&rendered, "cannot save them");
    assert_has(&rendered, "iam.review");
    assert_has(&rendered, "cannot decide reviews");
    assert_has(&rendered, "Save role for review");
    assert_has(&rendered, "Approve review");
}

fn iam_holding_owner() -> Fake {
    let mut fake = Fake::sample();
    fake.access.role = Some("holding_owner".to_owned());
    fake
}

#[test]
fn iam_workspace_owner_renders_account_invitations() {
    let rendered = render(iam_workspace_root, props(iam_holding_owner(), ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "person1@example.test");
    assert_has(&rendered, "pending · failed");
    assert_has(&rendered, "pending");
    assert_has(&rendered, "person2@example.test");
    assert_has(&rendered, "accepted");
    assert_has(&rendered, "Retry delivery");
    assert_has(&rendered, "Revoke invitation");
    assert_has(&rendered, "Person ID");
    assert_has(&rendered, "Business role");
    assert_has(&rendered, "Send invitation");
    assert_lacks(&rendered, "Invitations need the holding owner");
    assert_lacks(&rendered, "iam.manage permission");
}

#[test]
fn iam_workspace_owner_without_manage_shows_manage_note() {
    let mut fake = iam_holding_owner();
    fake.access.iam_manage = false;
    let rendered = render(iam_workspace_root, props(fake, ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "person1@example.test");
    assert_has(&rendered, "iam.manage permission");
    assert_has(&rendered, "Send invitation");
    assert_lacks(&rendered, "Retry delivery");
    assert_lacks(&rendered, "Revoke invitation");
}

#[test]
fn iam_workspace_viewer_shows_invitation_note() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "Invitations need the holding owner");
    assert_lacks(&rendered, "person1@example.test");
    assert_lacks(&rendered, "Send invitation");
    assert_lacks(&rendered, "Retry delivery");
}

#[test]
fn iam_workspace_owner_empty_invitations_shows_empty_state() {
    let mut fake = iam_holding_owner();
    fake.invitations = Vec::new();
    let rendered = render(iam_workspace_root, props(fake, ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "No account invitations yet.");
    assert_has(&rendered, "Send invitation");
}

#[test]
fn technology_workspace_renders_lists_and_form() {
    let rendered = render(technology_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "Applied packages");
    assert_has(&rendered, "pkg-standard");
    assert_has(&rendered, "active · position · rev 2 · person-1");
    assert_has(&rendered, "Provisioning operations");
    assert_has(&rendered, "retry");
    assert_has(&rendered, "Resume operations");
    assert_has(&rendered, "Retry operation");
    assert_has(&rendered, "Preview provisioning");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "select"));
}

#[test]
fn technology_workspace_empty_shows_empty_states() {
    let rendered = render(technology_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "No applied packages in this workspace.");
    assert_has(&rendered, "No provisioning operations in this workspace.");
    assert_has(&rendered, "Preview provisioning");
    assert_lacks(&rendered, "Retry operation");
}

#[test]
fn technology_workspace_view_only_shows_permission_note() {
    let rendered = render(technology_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "iam.directory.apply permission");
    assert_has(&rendered, "Preview provisioning");
}

#[test]
fn technology_workspace_pending_shows_loading() {
    let rendered = render(technology_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Preview provisioning");
}

fn brand_view_only() -> Fake {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.brand {
        page.can_manage = false;
        page.can_lock = false;
    }
    fake
}

#[test]
fn brand_workspace_renders_lists_and_forms() {
    let rendered = render(brand_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "Published identity");
    assert_has(&rendered, "Acme Two");
    assert_has(&rendered, "Drafts");
    assert_has(&rendered, "Acme New");
    assert_has(&rendered, "Published versions");
    assert_has(&rendered, "Category protection");
    assert_has(&rendered, "Unlock identity category");
    assert_has(&rendered, "Lock visual category");
    assert_has(&rendered, "Identity history");
    assert_has(&rendered, "brand.identity.save");
    assert_has(&rendered, "Approved logos");
    assert_has(&rendered, "logo-1");
    assert_has(&rendered, "New Brand draft");
    assert_has(&rendered, "Save draft");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "select"));
}

#[test]
fn brand_workspace_empty_shows_empty_states() {
    let rendered = render(brand_workspace_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "Using the existing profile");
    assert_has(&rendered, "No Brand drafts in this workspace.");
    assert_has(&rendered, "No published Brand versions in this workspace.");
    assert_has(&rendered, "No Brand category locks in this workspace.");
    assert_has(&rendered, "No approved Brand logos in this workspace.");
}

#[test]
fn brand_workspace_view_only_shows_permission_notes() {
    let rendered = render(brand_workspace_root, props(brand_view_only(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "organization.manage permission");
    assert_has(&rendered, "company.owner permission");
    assert_has(&rendered, "Save draft");
}

#[test]
fn brand_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        brand_workspace_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Save draft");
}

#[test]
fn brand_workspace_pending_shows_loading() {
    let rendered = render(brand_workspace_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Save draft");
}

#[test]
fn brand_draft_record_renders_detail_and_actions() {
    let rendered = render(brand_draft_root, props(Fake::sample(), "bd-1"));
    assert_has(&rendered, "Brand draft");
    assert_has(&rendered, "Acme New");
    assert_has(&rendered, "Draft tagline");
    assert_has(&rendered, "Save reviewed changes");
    assert_has(&rendered, "Publish identity");
    assert_has(&rendered, "Cancel draft");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn brand_draft_record_own_draft_shows_independent_note() {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.brand {
        page.actor_id = "u2".to_owned();
    }
    let rendered = render(brand_draft_root, props(fake, "bd-1"));
    assert_has(&rendered, "Brand draft");
    assert_has(&rendered, "A different person must publish this draft");
    assert_has(&rendered, "Cancel draft");
}

#[test]
fn brand_draft_record_view_only_shows_permission_note() {
    let rendered = render(brand_draft_root, props(brand_view_only(), "bd-1"));
    assert_has(&rendered, "Brand draft");
    assert_has(&rendered, "organization.manage permission");
    assert_has(&rendered, "Publish identity");
}

#[test]
fn brand_draft_record_not_found_shows_empty_state() {
    let rendered = render(brand_draft_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Brand draft not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Publish identity");
}

#[test]
fn brand_version_record_renders_detail_and_rollback() {
    let rendered = render(brand_version_root, props(Fake::sample(), "bv-1"));
    assert_has(&rendered, "Brand version");
    assert_has(&rendered, "Acme");
    assert_has(&rendered, "Restore this published version");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn brand_version_record_active_shows_already_published_note() {
    let rendered = render(brand_version_root, props(Fake::sample(), "bv-2"));
    assert_has(&rendered, "Brand version");
    assert_has(&rendered, "already the published identity");
    assert_has(&rendered, "Restore this published version");
}

#[test]
fn brand_version_record_not_found_shows_empty_state() {
    let rendered = render(brand_version_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Brand version not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Restore this published version");
}

fn billing_view_only() -> Fake {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.billing {
        page.can_manage = false;
    }
    fake
}

#[test]
fn billing_workspace_renders_lists_and_forms() {
    let rendered = render(billing_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Billing");
    assert_has(&rendered, "Periods");
    assert_has(&rendered, "2026-11");
    assert_has(&rendered, "hosting");
    assert_has(&rendered, "125.00");
    assert_has(&rendered, "Statements");
    assert_has(&rendered, "224.00");
    assert_has(&rendered, "Record cost");
    assert_has(&rendered, "Save cost review");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn billing_workspace_empty_shows_empty_states() {
    let rendered = render(billing_workspace_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Billing");
    assert_has(&rendered, "not enrolled for Billing yet");
    assert_has(&rendered, "No billing periods in this workspace.");
    assert_has(&rendered, "No billing costs in this workspace.");
    assert_has(&rendered, "Record cost");
}

#[test]
fn billing_workspace_view_only_shows_permission_notes() {
    let rendered = render(billing_workspace_root, props(billing_view_only(), ""));
    assert_has(&rendered, "platform administrator");
    assert_has(&rendered, "Record cost");
}

#[test]
fn billing_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        billing_workspace_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
}

#[test]
fn billing_workspace_pending_shows_loading() {
    let rendered = render(billing_workspace_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Loading…");
}

#[test]
fn billing_cost_record_renders_detail_and_remove() {
    let rendered = render(billing_cost_root, props(Fake::sample(), "bc-1"));
    assert_has(&rendered, "Billing cost");
    assert_has(&rendered, "November hosting");
    assert_has(&rendered, "125.00");
    assert_has(&rendered, "Remove this cost");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn billing_cost_record_issued_shows_frozen_note() {
    let rendered = render(billing_cost_root, props(Fake::sample(), "bc-2"));
    assert_has(&rendered, "Billing cost");
    assert_has(&rendered, "Issued costs cannot be removed.");
    assert_has(&rendered, "Remove this cost");
}

#[test]
fn billing_cost_record_view_only_shows_permission_note() {
    let rendered = render(billing_cost_root, props(billing_view_only(), "bc-1"));
    assert_has(&rendered, "Billing cost");
    assert_has(&rendered, "platform administrator");
    assert_has(&rendered, "Remove this cost");
}

#[test]
fn billing_cost_record_not_found_shows_empty_state() {
    let rendered = render(billing_cost_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Billing cost not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Remove this cost");
}

#[test]
fn billing_statement_record_renders_detail() {
    let rendered = render(billing_statement_root, props(Fake::sample(), "inv-1"));
    assert_has(&rendered, "Billing statement");
    assert_has(&rendered, "224.00");
    assert_has(&rendered, "open");
}

#[test]
fn billing_statement_record_not_found_shows_empty_state() {
    let rendered = render(billing_statement_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Billing statement not found");
    assert_has(&rendered, "That record was not found.");
}

#[test]
fn readiness_workspace_renders_gates_release_and_submit_form() {
    let rendered = render(readiness_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Business readiness");
    assert_has(&rendered, "Release acceptance");
    assert_has(&rendered, "legal_workflows");
    assert_has(&rendered, "legal.manage");
    assert_has(&rendered, "rel-1");
    assert_has(&rendered, "requester-1");
    assert_has(&rendered, "Submit release for independent review");
    assert_has(&rendered, "Record review");
    assert_has(&rendered, "Revoke release");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn readiness_workspace_without_permission_shows_submit_note() {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.readiness {
        page.can_submit = false;
        page.permissions = vec!["records.read".into()];
    }
    let rendered = render(readiness_root, props(fake, ""));
    assert_has(&rendered, "Business readiness");
    assert_has(&rendered, "organization.manage");
}

#[test]
fn readiness_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        readiness_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
}

#[test]
fn readiness_workspace_pending_shows_loading() {
    let rendered = render(readiness_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Loading…");
}

#[test]
fn operations_workspace_renders_holdings_slots_and_forms() {
    let rendered = render(operations_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Platform operations");
    assert_has(&rendered, "Northstar");
    assert_has(&rendered, "h005");
    assert_has(&rendered, "job.retry");
    assert_has(&rendered, "Provision a Holding");
    assert_has(&rendered, "Recover a failed job");
    assert_has(&rendered, "Run a Holding migration");
    assert_has(&rendered, "holding-write");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn operations_workspace_auditor_shows_manage_note() {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.operations {
        page.actor_role = "platform_auditor".into();
    }
    let rendered = render(operations_root, props(fake, ""));
    assert_has(&rendered, "Platform operations");
    assert_has(&rendered, "platform_admin role");
}

#[test]
fn operations_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        operations_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
}

#[test]
fn operations_workspace_pending_shows_loading() {
    let rendered = render(operations_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Loading…");
}
