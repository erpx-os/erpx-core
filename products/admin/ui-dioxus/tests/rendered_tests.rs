use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_admin_product_ui::port::{
    Access, AdminError, AdminPort, Agent, AgentVersion, Assignment, EvidenceWorkspace, Fut,
    GovernanceWorkspace, IamAssignment, IamRole, IamWorkspace, Invocation, Pool, RecordDetail,
    RecordKind, Session,
};
use erpx_admin_product_ui::screens::{
    AgentRecord, AssignmentRecord, EvidenceWorkspaceScreen, GovernanceWorkspaceScreen,
    IamAssignmentRecord, IamWorkspaceScreen, InvocationRecord, PoolRecord, SessionRecord,
    VersionRecord,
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

fn sample_governance() -> GovernanceWorkspace {
    GovernanceWorkspace {
        agents: vec![sample_agent()],
        pools: vec![sample_pool()],
        assignments: vec![sample_assignment()],
        versions: vec![sample_version()],
    }
}

#[derive(Clone)]
struct Fake {
    evidence: Option<EvidenceWorkspace>,
    governance: Option<GovernanceWorkspace>,
    iam: Option<IamWorkspace>,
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
            access: Access {
                read: true,
                manage: true,
                role: Some("admin".to_owned()),
            },
            fail: None,
            pending: false,
        }
    }

    fn view_only() -> Self {
        let mut fake = Self::sample();
        fake.access = Access {
            read: true,
            manage: false,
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
            access: Access {
                read: true,
                manage: true,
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
}
