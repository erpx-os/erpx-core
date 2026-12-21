use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_it_product_ui::ai_admin::{AiActiveRevision, AiConnectionView, AiOverview, AiSelectionView};
use erpx_it_product_ui::approvals::{ApprovalQueue, QueueRow};
use erpx_it_product_ui::directory::{
    DirCase, DirConnection, DirFut, DirJob, DirectoryData,
};
use erpx_it_product_ui::executive::{ExecutiveLibrary, ReportSummary};
use erpx_it_product_ui::notifications::{PushPreferences, PushSettings};
use erpx_it_product_ui::port::{
    AccessPermission, AccessRole, AccessSnapshot, AccessSubject, AccessUnit, AgentAssign,
    AgentCatalog, AgentDetail, AgentInvocation, AgentKind, AgentPage, AgentPool, AgentSession,
    AgentVersion, Assignment, AssignmentPage, Entry, EntryDetail, EntryPage, Fut, ItError, ItPort,
};
use erpx_it_product_ui::readiness::{
    Capability, Check, CompanyAcceptance, Feature, Gate, PlatformHealth, Readiness, ReleaseInputs,
    ReleaseStatus, Scenario,
};
use erpx_it_product_ui::resources::{ResFut, ResOperation, ResPackage, ResourcesData};
use erpx_it_product_ui::screens::{
    AccessSetup, AgentList, AgentRecord, AiAdminSection, ApprovalSection, AssignmentList,
    AssignmentRecord, EntryList, EntryRecord, ExecutiveSection, ItSuite, NotificationsSection,
    PlatformUsageSection, ReadinessSection, UsageSection, it_home,
};
use erpx_it_product_ui::settings::{SetFut, SetGroup, SetMapping, SetNode, SetRole, SettingsData};
use erpx_it_product_ui::usage::{
    BranchUsage, CompanyUsage, HoldingUsage, Meter, UsageReport, UsageScope,
};

#[derive(Clone)]
struct Port(Arc<dyn ItPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    slug: String,
    id: String,
    kind: String,
    month: String,
}

fn home_root(props: RootProps) -> Element {
    it_home(props.port.0, props.slug)
}

fn suite_root(props: RootProps) -> Element {
    ItSuite(props.port.0, props.slug)
}

fn entry_list_root(props: RootProps) -> Element {
    EntryList(props.port.0, props.slug)
}

fn entry_record_root(props: RootProps) -> Element {
    EntryRecord(props.port.0, props.slug, props.id)
}

fn assignment_list_root(props: RootProps) -> Element {
    AssignmentList(props.port.0, props.slug)
}

fn assignment_record_root(props: RootProps) -> Element {
    AssignmentRecord(props.port.0, props.slug, props.id)
}

fn agent_list_root(props: RootProps) -> Element {
    AgentList(props.port.0, props.slug)
}

fn agent_record_root(props: RootProps) -> Element {
    AgentRecord(props.port.0, props.slug, props.kind, props.id)
}

fn access_root(props: RootProps) -> Element {
    AccessSetup(props.port.0, props.slug)
}

fn approval_root(props: RootProps) -> Element {
    ApprovalSection(props.port.0, props.slug)
}

fn ai_root(props: RootProps) -> Element {
    AiAdminSection(props.port.0, props.slug)
}

fn notif_root(props: RootProps) -> Element {
    NotificationsSection(props.port.0, props.slug)
}

fn exec_root(props: RootProps) -> Element {
    ExecutiveSection(props.port.0, props.slug)
}

fn ready_root(props: RootProps) -> Element {
    ReadinessSection(props.port.0, props.slug)
}

fn usage_root(props: RootProps) -> Element {
    UsageSection(props.port.0, props.slug, props.month)
}

fn platform_usage_root(props: RootProps) -> Element {
    PlatformUsageSection(props.port.0, props.month)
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
        slug: "acme".to_owned(),
        id: id.to_owned(),
        kind: String::new(),
        month: "2026-12".to_owned(),
    }
}

fn agent_props(fake: Fake, kind: &str, id: &str) -> RootProps {
    RootProps {
        kind: kind.to_owned(),
        ..props(fake, id)
    }
}

fn sample_entry() -> Entry {
    Entry {
        id: "person:p-1".to_owned(),
        kind: "person".to_owned(),
        label: "Ada".to_owned(),
        email: "ada@example.test".to_owned(),
        user_id: "u-1".to_owned(),
        person_id: "p-1".to_owned(),
        connection_id: String::new(),
        external_id: String::new(),
        source: "ERPX".to_owned(),
        status: "active".to_owned(),
        account: "ERPX account".to_owned(),
        sync: "Local record".to_owned(),
        access_status: "granted".to_owned(),
    }
}

fn sample_group() -> Entry {
    Entry {
        id: "group:c-1:g-1".to_owned(),
        kind: "group".to_owned(),
        label: "Ops".to_owned(),
        email: String::new(),
        user_id: String::new(),
        person_id: String::new(),
        connection_id: "c-1".to_owned(),
        external_id: "g-1".to_owned(),
        source: "Directory".to_owned(),
        status: "Read-only directory group".to_owned(),
        account: "Scoped ERPX mappings".to_owned(),
        sync: "Synced".to_owned(),
        access_status: String::new(),
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "as-1".to_owned(),
        user_id: "u-1".to_owned(),
        role: "role-admin".to_owned(),
        scope_kind: "company".to_owned(),
        source: "manual".to_owned(),
        version: 3,
        active: true,
        company_id: "co-1".to_owned(),
        branch_id: Some("br-1".to_owned()),
        scope_node_id: Some("node-1".to_owned()),
        valid_from: 10,
        valid_until: 99000,
        revoked_at: None,
        person_id: Some("p-1".to_owned()),
        connection_id: Some("conn-1".to_owned()),
        identity_status: Some("active".to_owned()),
        login_policy: Some("directory".to_owned()),
        group_name: Some("Ops directory".to_owned()),
        connection_status: Some("connected".to_owned()),
        directory_enabled: Some(true),
    }
}

fn sample_revoked() -> Assignment {
    Assignment {
        id: "as-2".to_owned(),
        user_id: "u-2".to_owned(),
        role: "role-viewer".to_owned(),
        scope_kind: "branch".to_owned(),
        source: "directory".to_owned(),
        version: 1,
        active: false,
        company_id: "co-1".to_owned(),
        branch_id: None,
        scope_node_id: None,
        valid_from: 10,
        valid_until: 99000,
        revoked_at: Some(55),
        person_id: None,
        connection_id: None,
        identity_status: Some("suspended".to_owned()),
        login_policy: Some("local".to_owned()),
        group_name: None,
        connection_status: None,
        directory_enabled: None,
    }
}

fn sample_agents() -> AgentPage {
    AgentPage {
        catalog: vec![AgentCatalog {
            id: "agent-1".to_owned(),
            name: "Guardrail".to_owned(),
            status: "active".to_owned(),
            version: 1,
            created_at: 10,
            updated_at: 20,
        }],
        versions: vec![AgentVersion {
            id: "av-1".to_owned(),
            agent_id: "agent-1".to_owned(),
            agent_name: "Guardrail".to_owned(),
            version_number: 2,
            status: "active".to_owned(),
            version: 1,
            created_at: 10,
            updated_at: 20,
        }],
        pools: vec![AgentPool {
            id: "pool-1".to_owned(),
            name: "Ops pool".to_owned(),
            status: "active".to_owned(),
            version: 1,
            members: vec!["u-1".to_owned()],
            created_at: 10,
            updated_at: 20,
        }],
        assignments: vec![AgentAssign {
            id: "aa-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            version_number: 2,
            agent_name: "Guardrail".to_owned(),
            pool_id: "pool-1".to_owned(),
            user_id: "u-1".to_owned(),
            scope_path: "acme / Bangkok".to_owned(),
            status: "active".to_owned(),
            effective_status: "active".to_owned(),
            version: 1,
            created_at: 10,
            updated_at: 20,
        }],
        invocations: vec![AgentInvocation {
            id: "inv-1".to_owned(),
            session_id: "ses-1".to_owned(),
            turn_id: "turn-1".to_owned(),
            user_id: "u-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            outcome: "completed".to_owned(),
            input_tokens: Some(120),
            output_tokens: Some(45),
            created_at: 30,
        }],
        sessions: vec![AgentSession {
            id: "ses-1".to_owned(),
            user_id: "u-1".to_owned(),
            assignment_id: "as-1".to_owned(),
            agent_assignment_id: "aa-1".to_owned(),
            conversation_key: "conv-1".to_owned(),
            generation: 1,
            status: "active".to_owned(),
            effective_status: "active".to_owned(),
            expires_at: 99000,
            last_used_at: 40,
            created_at: 10,
            updated_at: 20,
        }],
    }
}

fn sample_snapshot() -> AccessSnapshot {
    AccessSnapshot {
        subjects: vec![AccessSubject {
            id: "u-1".to_owned(),
            name: "Ada".to_owned(),
            email: "ada@example.test".to_owned(),
            kind: "person".to_owned(),
            status: "active".to_owned(),
            has_user: true,
        }],
        roles: vec![AccessRole {
            id: "role-admin".to_owned(),
            name: "Administrator".to_owned(),
            revision: 3,
            built_in: true,
            permissions: vec!["iam.read".to_owned()],
            grantable_permissions: vec!["iam.read".to_owned()],
            scopes: vec!["company".to_owned()],
        }],
        units: vec![AccessUnit {
            id: "bkk".to_owned(),
            name: "Bangkok".to_owned(),
            kind: "branch".to_owned(),
            branch_id: Some("bkk".to_owned()),
        }],
        permissions: vec![AccessPermission {
            id: "iam.read".to_owned(),
            label: "Read access".to_owned(),
        }],
        can_apply: true,
        authorizing_until: 99000,
    }
}

fn sample_queue() -> ApprovalQueue {
    ApprovalQueue {
        evaluated_at: 1700000000000,
        approvals: vec![
            QueueRow {
                id: "apr-1".to_owned(),
                company_id: "co-1".to_owned(),
                branch_id: None,
                department_id: None,
                record_type: "expense".to_owned(),
                record_id: "ex-1".to_owned(),
                state: "pending".to_owned(),
                blocked_reason: None,
                version: 1,
                created_at: 1700000000000,
            },
            QueueRow {
                id: "apr-2".to_owned(),
                company_id: "co-1".to_owned(),
                branch_id: None,
                department_id: None,
                record_type: "leave".to_owned(),
                record_id: "lv-1".to_owned(),
                state: "blocked".to_owned(),
                blocked_reason: Some("Approver unavailable".to_owned()),
                version: 1,
                created_at: 1700000001000,
            },
        ],
    }
}

fn sample_ai() -> AiOverview {
    AiOverview {
        connections: vec![AiConnectionView {
            id: "ai-1".to_owned(),
            name: "Zen".to_owned(),
            version: 4,
            draft_revision: 2,
            active_revision: Some(2),
            disabled: false,
            base_url: "https://opencode.ai/zen/v1".to_owned(),
            auth_mode: "bearer".to_owned(),
            provider_preset: "opencode-zen".to_owned(),
            text_protocol: "responses".to_owned(),
            image_protocol: "responses".to_owned(),
            text_model: "gpt-5".to_owned(),
            image_model: None,
            text_verified: true,
            image_verified: false,
            tested_at: None,
            test_error: None,
            has_key: true,
            active: Some(AiActiveRevision {
                base_url: "https://opencode.ai/zen/v1".to_owned(),
                text_model: "gpt-5".to_owned(),
                image_model: None,
                text_protocol: "responses".to_owned(),
                image_protocol: "responses".to_owned(),
            }),
        }],
        selection: AiSelectionView {
            version: 3,
            mode: "deployment".to_owned(),
            text_connection_id: None,
            image_connection_id: None,
            image_mode: "default".to_owned(),
            home_ai_name: "AI".to_owned(),
        },
        deployment_available: true,
        key_storage_ready: true,
        usage: Vec::new(),
    }
}

fn sample_push() -> PushSettings {
    PushSettings {
        available: true,
        public_key: Some("pubkey".to_owned()),
        preferences: Some(PushPreferences {
            enabled: true,
            work_enabled: true,
            mention_enabled: true,
            system_enabled: true,
            calendar_enabled: false,
            notice_enabled: false,
            quiet_start_minute: None,
            quiet_end_minute: None,
        }),
        device_count: 2,
    }
}

fn sample_exec() -> ExecutiveLibrary {
    ExecutiveLibrary {
        can_create: true,
        eligible: true,
        reports: vec![ReportSummary {
            id: "rep-1".to_owned(),
            title: "Quarterly finance".to_owned(),
            description: "Finance summary".to_owned(),
            theme: "Finance".to_owned(),
            version: 2,
            updated_at: 1700000000000,
            owner: true,
            shared: false,
            widgets: 3,
        }],
    }
}

fn sample_readiness() -> Readiness {
    Readiness {
        scope: "acme".to_owned(),
        company_sign_off: false,
        setup_sign_off: false,
        release_sign_off: false,
        release_acceptance: ReleaseStatus {
            state: "collecting".to_owned(),
            inputs: ReleaseInputs {
                scope_version: "v1".to_owned(),
                software_version: "0.1.0".to_owned(),
                configuration_revision: 1,
                setup_version: 1,
                setup_accepted: false,
                establishment_count: 1,
                currency_compatible: true,
            },
            release: None,
            gates: vec![Gate {
                id: "gate-1".to_owned(),
                label: "Security review".to_owned(),
                owner: "platform".to_owned(),
                permission: "readiness.review".to_owned(),
                state: "pending".to_owned(),
                reviewer_id: None,
                reason: None,
                reviewed_at: None,
            }],
            blockers: vec!["Missing evidence".to_owned()],
        },
        company_acceptance: CompanyAcceptance {
            company_id: "co-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            checks: vec![Check {
                id: "chk-1".to_owned(),
                label: "Setup complete".to_owned(),
                ready: true,
                owner: "admin".to_owned(),
                detail: "Setup finished".to_owned(),
            }],
            blockers: Vec::new(),
            can_submit: true,
            can_review: false,
            can_revoke: false,
            requested_by: None,
            reviewed_by: None,
            reason: None,
            review_reason: None,
            updated_at: None,
            events: Vec::new(),
        },
        evidence_ledger_sha256: "abc123".to_owned(),
        capabilities: vec![Capability {
            id: "cap-finance".to_owned(),
            label: "Finance close".to_owned(),
            owner: "finance".to_owned(),
            package: "finance".to_owned(),
            scenarios: vec!["s1".to_owned()],
            gaps: Vec::new(),
            implementation_status: "implemented".to_owned(),
            implementation_gap: String::new(),
            gates: vec![("gate-1".to_owned(), "pending".to_owned())],
            observations: Vec::new(),
        }],
        scenarios: vec![Scenario {
            id: "s1".to_owned(),
            capability_ids: vec!["cap-finance".to_owned()],
            observation_ids: Vec::new(),
        }],
    }
}

fn sample_features() -> Vec<Feature> {
    vec![Feature {
        id: "finance".to_owned(),
        name: "Finance".to_owned(),
        state: "pilot".to_owned(),
        delivery: "holding".to_owned(),
        rollout: "pilot".to_owned(),
        version: 1,
        setup_ready: true,
        setup_checked: false,
        production_accepted: false,
        business_accepted: false,
        permitted: true,
        environment: "holding".to_owned(),
        reason: None,
        changed_at: None,
    }]
}

fn sample_health() -> PlatformHealth {
    PlatformHealth {
        generated_at: 1700000000000,
        actor_role: "platform-admin".to_owned(),
        control_health: Vec::new(),
        holdings: Vec::new(),
        total_holdings: 0,
        total_pending: 0,
        total_dead_letters: 0,
        total_claimed: 0,
    }
}

fn sample_usage() -> UsageReport {
    let meter = Meter {
        ai_requests: 1234,
        ai_input_tokens: 10000,
        ai_output_tokens: 4000,
        storage_bytes: 2048,
        storage_file_count: 7,
        storage_average_daily_bytes: None,
    };
    let empty = Meter {
        ai_requests: 0,
        ai_input_tokens: 0,
        ai_output_tokens: 0,
        storage_bytes: 0,
        storage_file_count: 0,
        storage_average_daily_bytes: None,
    };
    UsageReport {
        month: "2026-12".to_owned(),
        scope: UsageScope::Holding,
        holdings: vec![HoldingUsage {
            holding_id: "acme".to_owned(),
            holding_slug: "acme".to_owned(),
            holding_name: "Acme Holding".to_owned(),
            companies: vec![CompanyUsage {
                company_id: "co-1".to_owned(),
                company_name: "Acme Co".to_owned(),
                branches: vec![BranchUsage {
                    branch_id: "bkk".to_owned(),
                    branch_name: "Bangkok".to_owned(),
                    totals: meter.clone(),
                }],
                unassigned: empty,
                totals: meter.clone(),
            }],
            totals: meter,
            sandbox_storage_preview: None,
            meter_coverage: None,
            seat_usage: None,
        }],
        items: Vec::new(),
        measured: true,
        coverage: None,
        accounts: Vec::new(),
        unavailable: Vec::new(),
    }
}

fn sample_directory() -> DirectoryData {
    DirectoryData {
        connections: vec![DirConnection {
            id: "conn-1".to_owned(),
            name: "Main AD".to_owned(),
            provider: "active_directory".to_owned(),
            version: 4,
            write_enabled: true,
            tested_version: Some(4),
            inventory_objects: Some(2),
            mappings: 1,
        }],
        jobs: vec![DirJob {
            id: "job-1".to_owned(),
            connection_id: "conn-1".to_owned(),
            status: "completed".to_owned(),
            version: 2,
            created_at: 1000,
            last_error: None,
            review_id: None,
            approval_mode: None,
        }],
        cases: vec![DirCase {
            id: "case-1".to_owned(),
            name: "Ada".to_owned(),
            kind: "offboarding".to_owned(),
            effective_at: 2000,
            account_ids: vec!["acct-1".to_owned()],
        }],
        can_apply: true,
        can_manage: true,
        can_review: true,
    }
}

fn sample_resources() -> ResourcesData {
    ResourcesData {
        packages: vec![ResPackage {
            id: "app-1".to_owned(),
            person_id: "p-1".to_owned(),
            package_id: "pkg-standard".to_owned(),
            package_revision: 3,
            source_kind: "position".to_owned(),
            active: true,
            created_at: 1700000000000,
            valid_until: Some(1800000000000),
            ended_at: None,
        }],
        operations: vec![ResOperation {
            id: "op-1".to_owned(),
            status: "retry".to_owned(),
            version: 2,
            last_error: Some("PROVISIONING_RETRY_REQUIRED".to_owned()),
            steps: 2,
            reviews_pending: 1,
            created_at: 1700000001000,
        }],
    }
}

fn sample_settings() -> SettingsData {
    SettingsData {
        mappings: vec![SetMapping {
            id: "map-1".to_owned(),
            connection_id: "conn-1".to_owned(),
            group_id: "g-ops".to_owned(),
            role_id: "role-admin".to_owned(),
            scope_kind: "branch".to_owned(),
            scope_node_id: Some("br-1".to_owned()),
            valid_until: 1800000000000,
            version: 2,
            status: "active".to_owned(),
        }],
        groups: vec![SetGroup {
            connection_id: "conn-1".to_owned(),
            external_id: "g-ops".to_owned(),
            name: "Ops".to_owned(),
            preview: false,
        }],
        roles: vec![SetRole {
            id: "role-admin".to_owned(),
            name: "Admin".to_owned(),
            revision: Some(7),
        }],
        nodes: vec![SetNode {
            id: "br-1".to_owned(),
            name: "Main branch".to_owned(),
            kind: "branch".to_owned(),
            branch_id: Some("br-1".to_owned()),
        }],
        can_manage: true,
    }
}

#[derive(Clone)]
struct Fake {
    entries: Vec<Entry>,
    assignments: Vec<Assignment>,
    agents: AgentPage,
    snapshot: AccessSnapshot,
    queue: ApprovalQueue,
    ai: AiOverview,
    push: PushSettings,
    exec: ExecutiveLibrary,
    readiness: Readiness,
    directory: DirectoryData,
    resources: ResourcesData,
    settings: SettingsData,
    features: Vec<Feature>,
    health: PlatformHealth,
    usage: UsageReport,
    fail: Option<ItError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            entries: vec![sample_entry(), sample_group()],
            assignments: vec![sample_assignment(), sample_revoked()],
            agents: sample_agents(),
            snapshot: sample_snapshot(),
            queue: sample_queue(),
            ai: sample_ai(),
            push: sample_push(),
            exec: sample_exec(),
            readiness: sample_readiness(),
            directory: sample_directory(),
            resources: sample_resources(),
            settings: sample_settings(),
            features: sample_features(),
            health: sample_health(),
            usage: sample_usage(),
            fail: None,
        }
    }

    fn empty() -> Self {
        Self {
            entries: Vec::new(),
            assignments: Vec::new(),
            agents: AgentPage {
                catalog: Vec::new(),
                versions: Vec::new(),
                pools: Vec::new(),
                assignments: Vec::new(),
                invocations: Vec::new(),
                sessions: Vec::new(),
            },
            snapshot: sample_snapshot(),
            queue: ApprovalQueue {
                evaluated_at: 1700000000000,
                approvals: Vec::new(),
            },
            ai: AiOverview {
                connections: Vec::new(),
                selection: AiSelectionView {
                    version: 1,
                    mode: "deployment".to_owned(),
                    text_connection_id: None,
                    image_connection_id: None,
                    image_mode: "default".to_owned(),
                    home_ai_name: "AI".to_owned(),
                },
                deployment_available: false,
                key_storage_ready: false,
                usage: Vec::new(),
            },
            push: sample_push(),
            exec: ExecutiveLibrary {
                can_create: false,
                eligible: false,
                reports: Vec::new(),
            },
            readiness: sample_readiness(),
            directory: DirectoryData {
                connections: Vec::new(),
                jobs: Vec::new(),
                cases: Vec::new(),
                can_apply: false,
                can_manage: false,
                can_review: false,
            },
            resources: ResourcesData {
                packages: Vec::new(),
                operations: Vec::new(),
            },
            settings: SettingsData {
                mappings: Vec::new(),
                groups: Vec::new(),
                roles: Vec::new(),
                nodes: Vec::new(),
                can_manage: false,
            },
            features: Vec::new(),
            health: sample_health(),
            usage: sample_usage(),
            fail: None,
        }
    }

    fn failing(error: ItError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

fn ok<T>(fail: &Option<ItError>, value: T) -> Result<T, ItError> {
    match fail {
        Some(error) => Err(error.clone()),
        None => Ok(value),
    }
}

impl ItPort for Fake {
    fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        let page = EntryPage {
            items: self.entries.clone(),
            total: self.entries.len() as i64,
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, page) })
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        let found = self.entries.iter().find(|entry| entry.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            let entry = match ok(&fail, found)? {
                Some(entry) => entry,
                None => return Ok(None),
            };
            let mine = entry.id == "person:p-1";
            Ok(Some(EntryDetail {
                assignments: if mine {
                    vec![sample_assignment()]
                } else {
                    Vec::new()
                },
                linked: if mine {
                    vec![sample_group()]
                } else {
                    Vec::new()
                },
                entry,
            }))
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        let page = AssignmentPage {
            items: self.assignments.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, page) })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        let found = self
            .assignments
            .iter()
            .find(|item| item.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, found) })
    }

    fn get_access_snapshot<'a>(&'a self) -> Fut<'a, AccessSnapshot> {
        let value = self.snapshot.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_agents<'a>(&'a self) -> Fut<'a, AgentPage> {
        let page = self.agents.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, page) })
    }

    fn get_agent_record<'a>(
        &'a self,
        kind: AgentKind,
        id: &'a str,
    ) -> Fut<'a, Option<AgentDetail>> {
        let page = self.agents.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            let found = match kind {
                AgentKind::Version => page
                    .versions
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Version),
                AgentKind::Pool => page
                    .pools
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Pool),
                AgentKind::Assignment => page
                    .assignments
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Assignment),
                AgentKind::Invocation => page
                    .invocations
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Invocation),
                AgentKind::Session => page
                    .sessions
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Session),
            };
            ok(&fail, found)
        })
    }

    fn list_approvals<'a>(&'a self) -> Fut<'a, ApprovalQueue> {
        let value = self.queue.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn ai_overview<'a>(&'a self) -> Fut<'a, AiOverview> {
        let value = self.ai.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_notification_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        let value = self.push.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary> {
        let value = self.exec.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        let value = self.readiness.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_pilot_features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        let value = self.features.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        let value = self.health.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_usage<'a>(&'a self, _month: &'a str) -> Fut<'a, UsageReport> {
        let value = self.usage.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        let value = self.directory.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData> {
        let value = self.resources.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData> {
        let value = self.settings.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_platform_usage<'a>(
        &'a self,
        _month: &'a str,
        _holding_id: Option<&'a str>,
    ) -> Fut<'a, UsageReport> {
        let value = self.usage.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }
}

#[test]
fn entry_list_renders_rows() {
    let rendered = render(entry_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Access entries");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "person · active");
    assert_has(&rendered, "Ops");
    assert_has(&rendered, "Showing 2 of 2 entries");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn entry_record_renders_detail() {
    let rendered = render(entry_record_root, props(Fake::sample(), "person:p-1"));
    assert_has(&rendered, "Access entry record");
    assert_has(&rendered, "ada@example.test");
    assert_has(&rendered, "granted");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "Linked records");
}

#[test]
fn entry_record_missing_shows_not_found() {
    let rendered = render(entry_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Entry not found");
    assert_lacks(&rendered, "ada@example.test");
}

#[test]
fn entry_list_empty_shows_empty_state() {
    let rendered = render(entry_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No access entries yet");
    assert_has(&rendered, "Showing 0 of 0 entries");
}

#[test]
fn entry_list_unauthorized_shows_sign_in() {
    let rendered = render(
        entry_list_root,
        props(Fake::failing(ItError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Ada");
}

#[test]
fn entry_list_denied_shows_permission_message_without_sign_in() {
    let rendered = render(
        entry_list_root,
        props(
            Fake::failing(ItError::Denied(
                "This module is unavailable for the current role.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "This module is unavailable for the current role.");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
    assert_lacks(&rendered, "Ada");
}

#[test]
fn approval_list_denied_shows_permission_message_without_sign_in() {
    let rendered = render(
        approval_root,
        props(
            Fake::failing(ItError::Denied(
                "This module is unavailable for the current role.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "This module is unavailable for the current role.");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
}

#[test]
fn assignment_list_conflict_shows_reload_message_with_retry() {
    let rendered = render(
        assignment_list_root,
        props(
            Fake::failing(ItError::Conflict(
                "Your current identity or selected role changed. Reload before retrying."
                    .to_owned(),
            )),
            "",
        ),
    );
    assert_has(
        &rendered,
        "Your current identity or selected role changed. Reload before retrying.",
    );
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "role-admin");
}

#[test]
fn notifications_denied_shows_server_message_without_sign_in() {
    let rendered = render(
        notif_root,
        props(
            Fake::failing(ItError::Denied(
                "Your current authority changed. Reload before retrying.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(
        &rendered,
        "Your current authority changed. Reload before retrying.",
    );
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
}

#[test]
fn entry_record_unavailable_shows_error() {
    let rendered = render(
        entry_record_root,
        props(
            Fake::failing(ItError::Unavailable("entry service down".to_owned())),
            "person:p-1",
        ),
    );
    assert_has(&rendered, "entry service down");
    assert_lacks(&rendered, "ada@example.test");
}

#[test]
fn assignment_list_renders_rows() {
    let rendered = render(assignment_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "u-1 · company");
    assert_has(&rendered, "role-viewer");
    assert_has(&rendered, "inactive");
}

#[test]
fn assignment_record_renders_detail_and_revoke() {
    let rendered = render(assignment_record_root, props(Fake::sample(), "as-1"));
    assert_has(&rendered, "Assignment record");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "Revoke assignment");
    assert_has(&rendered, "Revoke reason");
}

#[test]
fn assignment_record_inactive_shows_no_action() {
    let rendered = render(assignment_record_root, props(Fake::sample(), "as-2"));
    assert_has(&rendered, "role-viewer");
    assert_has(&rendered, "already inactive");
    assert_lacks(&rendered, "Revoke assignment");
}

#[test]
fn assignment_record_missing_shows_not_found() {
    let rendered = render(
        assignment_record_root,
        props(Fake::sample(), "gone"),
    );
    assert_has(&rendered, "Assignment not found");
    assert_lacks(&rendered, "role-admin");
}

#[test]
fn assignment_list_empty_shows_empty_state() {
    let rendered = render(assignment_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No assignments yet");
}

#[test]
fn agent_list_renders_versions() {
    let rendered = render(agent_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Admin agents");
    assert_has(&rendered, "Guardrail");
    assert_has(&rendered, "Version 2");
    assert_has(&rendered, "agent versions (1)");
}

#[test]
fn agent_record_renders_version_detail() {
    let rendered = render(
        agent_record_root,
        agent_props(Fake::sample(), "agent_version", "av-1"),
    );
    assert_has(&rendered, "Version av-1");
    assert_has(&rendered, "Guardrail");
    assert_has(&rendered, "Prompt content is not shown.");
}

#[test]
fn agent_record_invalid_kind_shows_choose() {
    let rendered = render(
        agent_record_root,
        agent_props(Fake::sample(), "bogus", "av-1"),
    );
    assert_has(&rendered, "Choose a valid agent record");
    assert_lacks(&rendered, "Guardrail");
}

#[test]
fn agent_list_empty_shows_empty_state() {
    let rendered = render(agent_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No agent versions yet");
}

#[test]
fn access_setup_renders_sections() {
    let rendered = render(access_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Access setup");
    assert_has(&rendered, "Role settings");
    assert_has(&rendered, "Access request");
    assert_has(&rendered, "Create person");
    assert_has(&rendered, "Invite person");
}

#[test]
fn access_setup_unauthorized_shows_sign_in() {
    let rendered = render(
        access_root,
        props(Fake::failing(ItError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Role settings");
}

#[test]
fn approval_section_renders_rows() {
    let rendered = render(approval_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Approval issues");
    assert_has(&rendered, "Expense claim · ex-1");
    assert_has(&rendered, "Leave request · lv-1");
    assert_has(&rendered, "Open approvals");
}

#[test]
fn ai_admin_section_renders_connections() {
    let rendered = render(ai_root, props(Fake::sample(), ""));
    assert_has(&rendered, "AI connections");
    assert_has(&rendered, "Connections (1)");
    assert_has(&rendered, "Zen");
}

#[test]
fn notifications_section_renders_preferences() {
    let rendered = render(notif_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Notification preferences");
    assert_has(&rendered, "Work assigned to me");
    assert_has(&rendered, "Save preferences");
}

#[test]
fn executive_section_renders_library() {
    let rendered = render(exec_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Executive report library");
    assert_has(&rendered, "Quarterly finance");
    assert_has(&rendered, "Finance · 3 widget(s) · version 2");
    assert_has(&rendered, "Owned");
}

#[test]
fn readiness_section_renders_summary() {
    let rendered = render(ready_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Company acceptance");
    assert_has(&rendered, "Release acceptance");
    assert_has(&rendered, "Missing evidence");
    assert_has(&rendered, "Security review");
    assert_has(&rendered, "Finance close");
}

#[test]
fn usage_section_renders_totals() {
    let rendered = render(usage_root, props(Fake::sample(), ""));
    assert_has(&rendered, "AI requests");
    assert_has(&rendered, "1,234");
    assert_has(&rendered, "Acme Holding");
    assert_has(&rendered, "Company and branch breakdown");
}

#[test]
fn platform_usage_renders_customer_holdings() {
    let rendered = render(platform_usage_root, props(Fake::sample(), ""));
    assert_has(&rendered, "AI requests");
    assert_has(&rendered, "Acme Holding");
    assert_has(&rendered, "Customer holdings");
}

struct DirectoryOnly;

impl ItPort for DirectoryOnly {
    fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        Box::pin(async { Err(ItError::Unauthorized) })
    }

    fn get_entry<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        Box::pin(async { Ok(None) })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async { Err(ItError::Unauthorized) })
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async { Ok(None) })
    }

    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        Box::pin(async { Ok(sample_directory()) })
    }
}

#[test]
fn it_home_renders_tiles_and_sections() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Technology home");
    assert_has(&rendered, "Access entries");
    assert_has(&rendered, "Open approvals");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "Main AD");
}

#[test]
fn it_home_directory_only_is_not_reported_as_none_open() {
    let directory_props = RootProps {
        port: Port(Arc::new(DirectoryOnly)),
        slug: "acme".to_owned(),
        id: String::new(),
        kind: String::new(),
        month: "2026-12".to_owned(),
    };
    let rendered = render(home_root, directory_props);
    assert_has(&rendered, "Main AD");
    assert_lacks(&rendered, "No Technology sections are open to your access");
    assert_lacks(&rendered, "Access entries");
}

#[test]
fn it_home_denied_shows_no_sections_open() {
    let rendered = render(
        home_root,
        props(Fake::failing(ItError::Unauthorized), ""),
    );
    assert_has(&rendered, "No Technology sections are open to your access");
    assert_lacks(&rendered, "Access entries");
}

#[test]
fn it_suite_renders_tabs() {
    let rendered = render(suite_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Home");
    assert_has(&rendered, "People & access");
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "Agents");
    assert_has(&rendered, "Access setup");
    assert_has(&rendered, "Approvals");
    assert_has(&rendered, "AI providers");
    assert_has(&rendered, "Notifications");
    assert_has(&rendered, "Executive reports");
    assert_has(&rendered, "Readiness");
    assert_has(&rendered, "Usage");
    assert_has(&rendered, "Technology home");
}
